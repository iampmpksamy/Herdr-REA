//! Two-phase key rotation (contract pairing_flow 8; threat "A compromised credential that never
//! rotates", TM-06): both signatures, promotion only after rotate.ack, and crash recovery that
//! tries 'next' first and falls back to 'current' without ever losing the key the Hub holds.

mod common;

use common::*;
use herdr_rea_connector::keystore::{Keys, Slot};
use herdr_rea_connector::link::Control;
use herdr_rea_connector::state::DeviceFile;
use rea_protocol::auth::{self, KeyPair};
use rea_protocol::wire_connector::{ConnectorMsg, HubMsg, KeyStore, LocalPolicy};

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn rotation_promotes_the_new_key_only_after_the_ack() {
    let mut env = start(LocalPolicy::default(), "rotate").await;
    let (mut conn, _, _) = env.online().await;
    let keys = Keys::new(KeyStore::File, &env.hub.hub_id, &env.home);
    let before = DeviceFile::load(&env.home).unwrap().unwrap().key_created_at;
    env.ctl.send(Control::Rotate).await.unwrap();
    let msgs = conn.until(10, |m| matches!(m, ConnectorMsg::DeviceRotate(_))).await;
    let ConnectorMsg::DeviceRotate(r) = msgs.last().unwrap().clone() else { panic!() };
    let signed = auth::rotate(&env.hub.hub_id, &env.hub.device_id, &r.new_pubkey, r.ts);
    auth::verify(&env.device_pubkey, &signed, &r.sig_old).expect("signed by the old key");
    auth::verify(&r.new_pubkey, &signed, &r.sig_new).expect("signed by the new key");
    // Before the ack the old key is still current and the new one waits in 'next'.
    assert_eq!(keys.key(Slot::Current).await.unwrap().unwrap().public_b64u(), env.device_pubkey);
    assert_eq!(keys.key(Slot::Next).await.unwrap().unwrap().public_b64u(), r.new_pubkey);
    conn.send(&HubMsg::RotateAck(Default::default())).await;
    conn.until(10, |m| matches!(m, ConnectorMsg::RotateDone(_))).await;
    assert_eq!(keys.key(Slot::Current).await.unwrap().unwrap().public_b64u(), r.new_pubkey);
    assert!(keys.get(Slot::Next).await.unwrap().is_none());
    assert_ne!(DeviceFile::load(&env.home).unwrap().unwrap().key_created_at, before);
    // The next session authenticates with the new key.
    let _ = conn.ws.close(None).await;
    let mut conn = env.hub.accept().await;
    conn.handshake(&env.hub, &r.new_pubkey).await;
    conn.snapshot().await;
    assert!(env.audit().iter().any(|l| l["kind"] == "device_rotated"));
    env.stop().await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn after_a_crash_between_steps_next_is_tried_first_then_current() {
    // A crash after storing 'next' but before the Hub took it: the Hub still knows only 'current'.
    let hub = FakeHub::new().await;
    let core = FakeCore::new();
    let (home, current_pub, _) = paired_home(&hub, &LocalPolicy::default(), "crash").await;
    let keys = Keys::new(KeyStore::File, &hub.hub_id, &home);
    let (stray, seed) = KeyPair::generate();
    keys.put(Slot::Next, &seed).await.unwrap();
    let (ctl, mut rx) = tokio::sync::mpsc::channel(16);
    let (h, c) = (home.clone(), core.clone());
    let daemon = tokio::spawn(async move {
        let audit = std::sync::Arc::new(herdr_rea_connector::audit::Audit::new(&h));
        let mut status = herdr_rea_connector::status::StatusWriter::new(&h, herdr_rea_connector::status::Status::new(herdr_rea_connector::status::State::Local));
        herdr_rea_connector::daemon::paired(std::sync::Arc::new(FakeConnector(c)), "rea-m08-test-x", &h, &audit, &mut status, &mut rx).await
    });
    // First connection: the proof is signed by 'next', which the Hub does not know: 4401.
    let mut conn = hub.accept().await;
    let ch = conn.challenge(&hub.key, &hub.hub_id, now()).await;
    let Some(ConnectorMsg::AuthProof(p)) = conn.recv(10).await else { panic!() };
    assert!(auth::verify_proof(&stray.public_b64u(), &hub.hub_id, &ch.hub_nonce, &p, now()).is_ok(), "next first");
    let _ = conn.ws.close(Some(tokio_tungstenite::tungstenite::protocol::CloseFrame { code: 4401u16.into(), reason: "bad_signature".into() })).await;
    // At once (no backoff), the connector authenticates with 'current' and keeps 'next' (a
    // refusal before the welcome proves nothing): it offers 'next' again with device.rotate.
    let t0 = std::time::Instant::now();
    let mut conn = hub.accept().await;
    assert!(t0.elapsed() < std::time::Duration::from_millis(900));
    conn.handshake(&hub, &current_pub).await;
    let msgs = conn.until(10, |m| matches!(m, ConnectorMsg::DeviceRotate(_))).await;
    let Some(ConnectorMsg::DeviceRotate(r)) = msgs.last() else { panic!() };
    assert_eq!(r.new_pubkey, stray.public_b64u(), "the waiting key is offered, not a new one");
    let signed = auth::rotate(&hub.hub_id, &hub.device_id, &r.new_pubkey, r.ts);
    auth::verify(&current_pub, &signed, &r.sig_old).expect("signed by 'current'");
    assert_eq!(keys.key(Slot::Next).await.unwrap().unwrap().public_b64u(), stray.public_b64u());
    // The Hub takes it: 'next' becomes 'current'.
    conn.send(&HubMsg::RotateAck(Default::default())).await;
    conn.until(10, |m| matches!(m, ConnectorMsg::RotateDone(_))).await;
    assert_eq!(keys.key(Slot::Current).await.unwrap().unwrap().public_b64u(), stray.public_b64u());
    assert!(keys.get(Slot::Next).await.unwrap().is_none());
    let _ = ctl.send(Control::Shutdown("stop")).await;
    assert_eq!(tokio::time::timeout(std::time::Duration::from_secs(5), daemon).await.unwrap().unwrap(), 0);
    let _ = std::fs::remove_dir_all(&home.app_home);
}

/// TM-06, "crash injected between ack and promote": the Hub took K1 but the rotate.ack was lost,
/// so K1 waits in 'next' and the 30-day clock is stale. The connector authenticates with K1,
/// promotes it at once (rotate.done, a fresh clock), starts no second rotation, and after a drop
/// authenticates with K1 again: the key the Hub holds is never overwritten or lost.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_lost_ack_is_recovered_without_losing_the_hubs_key() {
    let hub = FakeHub::new().await;
    let core = FakeCore::new();
    let (home, k0_pub, _) = paired_home(&hub, &LocalPolicy::default(), "lostack").await;
    let keys = Keys::new(KeyStore::File, &hub.hub_id, &home);
    let (k1, seed) = KeyPair::generate();
    keys.put(Slot::Next, &seed).await.unwrap();
    let mut d = DeviceFile::load(&home).unwrap().unwrap();
    d.key_created_at = Some(now() - 31 * 24 * 3600 * 1000);
    d.save(&home).unwrap();
    let (ctl, mut rx) = tokio::sync::mpsc::channel(16);
    let (h, c) = (home.clone(), core.clone());
    let daemon = tokio::spawn(async move {
        let audit = std::sync::Arc::new(herdr_rea_connector::audit::Audit::new(&h));
        let mut status = herdr_rea_connector::status::StatusWriter::new(&h, herdr_rea_connector::status::Status::new(herdr_rea_connector::status::State::Local));
        herdr_rea_connector::daemon::paired(std::sync::Arc::new(FakeConnector(c)), "rea-m08-test-x", &h, &audit, &mut status, &mut rx).await
    });
    // The Hub holds K1: the proof is K1's.
    let mut conn = hub.accept().await;
    conn.handshake(&hub, &k1.public_b64u()).await;
    // Promoted right after the welcome, before anything else can happen.
    assert_eq!(keys.key(Slot::Current).await.unwrap().unwrap().public_b64u(), k1.public_b64u());
    assert!(keys.get(Slot::Next).await.unwrap().is_none());
    let fresh = DeviceFile::load(&home).unwrap().unwrap().key_created_at.unwrap();
    assert!(fresh + 60_000 > now(), "the rotation clock restarts");
    let msgs = conn.until(10, |m| matches!(m, ConnectorMsg::SnapshotEnd(_))).await;
    assert!(matches!(msgs.first(), Some(ConnectorMsg::RotateDone(_))), "rotate.done first: {:?}", msgs.first());
    // No second rotation in this session (it would come before the pong).
    conn.send(&HubMsg::Ping(rea_protocol::wire_connector::Ts { ts: 1 })).await;
    let later = conn.until(5, |m| matches!(m, ConnectorMsg::Pong(_))).await;
    assert!(later.iter().all(|m| !matches!(m, ConnectorMsg::DeviceRotate(_))), "no rotation started");
    // The link drops after hello: the next proof is K1's again, and K0 is not used.
    let _ = conn.ws.close(Some(tokio_tungstenite::tungstenite::protocol::CloseFrame { code: 1001u16.into(), reason: "restart".into() })).await;
    let mut conn = hub.accept().await;
    let ch = conn.challenge(&hub.key, &hub.hub_id, now()).await;
    let Some(ConnectorMsg::AuthProof(p)) = conn.recv(10).await else { panic!() };
    assert!(auth::verify_proof(&k1.public_b64u(), &hub.hub_id, &ch.hub_nonce, &p, now()).is_ok(), "K1, the Hub's key");
    assert!(auth::verify_proof(&k0_pub, &hub.hub_id, &ch.hub_nonce, &p, now()).is_err());
    assert!(herdr_rea_connector::audit::Audit::new(&home).tail(100).iter().any(|l| l["kind"] == "device_rotated" && l["detail"] == "recovered"));
    let _ = ctl.send(Control::Shutdown("stop")).await;
    assert_eq!(tokio::time::timeout(std::time::Duration::from_secs(5), daemon).await.unwrap().unwrap(), 0);
    let _ = std::fs::remove_dir_all(&home.app_home);
}
