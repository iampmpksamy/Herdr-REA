//! An impostor Hub (threat model: "Rogue Hub impostor"): TLS or not, a Hub that cannot sign with
//! the key pinned at pairing gets no proof, no hello, no snapshot and no core call, and the
//! connector stops with auth_required / server_identity_changed. Also: the close codes the Hub
//! uses to refuse a device (4401 retried 3 times, 4403 revoked, 4404 disabled, 4409 conflict),
//! and that a close before the welcome verified (anyone TLS-valid can send one) never deletes a
//! key or device.json.

mod common;

use common::*;
use herdr_rea_connector::daemon::EXIT_STOPPED;
use herdr_rea_connector::keystore::{Keys, Slot};
use rea_protocol::auth::{self, KeyPair};
use rea_protocol::wire_connector::{ConnectorMsg, HubMsg, KeyStore, LocalPolicy, PrefResult, PrefsPush, PrefsResult};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;
use tokio_tungstenite::tungstenite::protocol::CloseFrame;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;

async fn hub_close(conn: &mut HubConn, code: u16, reason: &str) {
    let _ = conn.ws.close(Some(CloseFrame { code: CloseCode::from(code), reason: reason.to_owned().into() })).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_hub_with_another_key_gets_nothing() {
    let mut env = start(LocalPolicy::default(), "impostor").await;
    let mut conn = env.hub.accept().await;
    let (impostor, _) = KeyPair::generate();
    conn.challenge(&impostor, &env.hub.hub_id, now()).await;
    // The connector closes 4401 without sending a proof.
    match conn.frame(10).await {
        Some(Message::Close(f)) => assert_eq!(u16::from(f.unwrap().code), 4401),
        other => panic!("expected a 4401 close, got {other:?}"),
    }
    assert_eq!(env.ended(10).await, EXIT_STOPPED);
    let st = env.status();
    assert_eq!(st["state"], "auth_required");
    assert_eq!(st["error"]["code"], "server_identity_changed");
    assert_eq!(env.core.call_count(), 0, "zero core calls");
    // It does not dial again.
    assert!(tokio::time::timeout(Duration::from_secs(3), env.hub.listener.accept()).await.is_err());
    assert!(env.audit().iter().any(|l| l["kind"] == "hub_identity_refused"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_challenge_for_another_hub_or_stale_is_refused() {
    for (case, hub_id_other, skew) in [("other-hub", true, 0i64), ("stale", false, -121_000)] {
        let mut env = start(LocalPolicy::default(), case).await;
        let mut conn = env.hub.accept().await;
        let hub_id = if hub_id_other { rea_protocol::ids::new_id(rea_protocol::ids::IdKind::Hub) } else { env.hub.hub_id.clone() };
        conn.challenge(&env.hub.key, &hub_id, (now() as i64 + skew) as u64).await;
        assert!(matches!(conn.frame(10).await, Some(Message::Close(Some(f))) if u16::from(f.code) == 4401), "{case}");
        assert_eq!(env.ended(10).await, EXIT_STOPPED);
        assert_eq!(env.status()["error"]["code"], "server_identity_changed", "{case}");
        assert_eq!(env.core.call_count(), 0);
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_welcome_not_bound_to_our_nonce_is_refused() {
    let mut env = start(LocalPolicy::default(), "unbound").await;
    let mut conn = env.hub.accept().await;
    conn.challenge(&env.hub.key, &env.hub.hub_id, now()).await;
    let Some(ConnectorMsg::AuthProof(_)) = conn.recv(10).await else { panic!("no proof") };
    // A recorded welcome: signed by the real Hub key, but for another device nonce.
    conn.welcome(&env.hub, &rea_protocol::auth::new_nonce()).await;
    match conn.frame(10).await {
        Some(Message::Close(f)) => assert_eq!(u16::from(f.unwrap().code), 4401),
        other => panic!("expected a 4401 close, got {other:?}"),
    }
    assert_eq!(env.ended(10).await, EXIT_STOPPED);
    assert_eq!(env.status()["state"], "auth_required");
    assert_eq!(env.core.call_count(), 0, "no hello, no snapshot, no core call");
}

/// TM-10 (S19): each link is bound to this device's own machine. A welcome signed by the pinned
/// Hub key and bound to our nonce, but naming another machine, is refused before the hello: no
/// snapshot, no core call, auth_required / server_identity_changed, and no redial. Ops never
/// carry a machine id, so this binding is what keeps another machine's ops off this core.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_welcome_for_another_machine_is_refused() {
    let mut env = start(LocalPolicy::default(), "other-machine").await;
    let mut conn = env.hub.accept().await;
    conn.challenge(&env.hub.key, &env.hub.hub_id, now()).await;
    let Some(ConnectorMsg::AuthProof(p)) = conn.recv(10).await else { panic!("no proof") };
    let other = rea_protocol::ids::new_id(rea_protocol::ids::IdKind::Machine);
    assert_ne!(other, env.hub.machine_id);
    let session_id = rea_protocol::ids::new_id(rea_protocol::ids::IdKind::ConnectorSession);
    let w = rea_protocol::wire_connector::Welcome {
        session_id: session_id.clone(),
        machine_id: other.clone(),
        hub_epoch: "1".into(),
        server_time_ms: now(),
        heartbeat_ms: 15_000,
        limits: Default::default(),
        hub_sig2: auth::sign_welcome(&env.hub.key, &env.hub.hub_id, &p.device_nonce, &session_id, &other),
    };
    // The welcome itself verifies: only the machine differs.
    auth::verify_welcome(&env.hub.key.public_b64u(), &env.hub.hub_id, &p.device_nonce, &w).expect("a genuine welcome");
    conn.send(&HubMsg::Welcome(w)).await;
    match conn.frame(10).await {
        Some(Message::Close(f)) => assert_eq!(u16::from(f.unwrap().code), 4401),
        other => panic!("expected a 4401 close and no hello, got {other:?}"),
    }
    assert_eq!(env.ended(10).await, EXIT_STOPPED);
    let st = env.status();
    assert_eq!(st["state"], "auth_required");
    assert_eq!(st["error"]["code"], "server_identity_changed");
    assert_eq!(env.core.call_count(), 0, "no hello, no snapshot, no core call");
    assert!(tokio::time::timeout(Duration::from_secs(3), env.hub.listener.accept()).await.is_err(), "no redial");
    assert!(env.audit().iter().any(|l| l["kind"] == "hub_identity_refused"));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_refused_credential_is_retried_three_times_then_auth_required() {
    let mut env = start(LocalPolicy::default(), "auth3").await;
    // The first try and three retries (contract: 4401 retried up to 3 times).
    for _ in 0..4 {
        let mut conn = env.hub.accept().await;
        let c = conn.challenge(&env.hub.key, &env.hub.hub_id, now()).await;
        let _ = c;
        let Some(ConnectorMsg::AuthProof(_)) = conn.recv(10).await else { panic!() };
        hub_close(&mut conn, 4401, "bad_signature").await;
    }
    assert_eq!(env.ended(15).await, EXIT_STOPPED);
    let st = env.status();
    assert_eq!(st["state"], "auth_required");
    assert_eq!(st["error"]["code"], "bad_signature");
    assert_eq!(env.core.call_count(), 0);
    let keys = Keys::new(KeyStore::File, &env.hub.hub_id, &env.home);
    assert!(keys.get(Slot::Current).await.unwrap().is_some(), "a refusal never deletes the key");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_expired_credential_stops_at_once() {
    let mut env = start(LocalPolicy::default(), "expired").await;
    let mut conn = env.hub.accept().await;
    conn.challenge(&env.hub.key, &env.hub.hub_id, now()).await;
    let Some(ConnectorMsg::AuthProof(_)) = conn.recv(10).await else { panic!() };
    hub_close(&mut conn, 4401, "credential_expired").await;
    assert_eq!(env.ended(10).await, EXIT_STOPPED);
    assert_eq!(env.status()["error"]["code"], "credential_expired");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn revocation_detaches_clears_leases_and_deletes_the_keys() {
    // This computer shares its theme and fonts: a conflict, a value the Hub would refuse and an
    // unreadable settings.json are in status.json when the revocation comes (S12 review round 2).
    let mut policy = LocalPolicy::default();
    (policy.sync.prefs, policy.sync.theme, policy.sync.fonts) = (true, true, true);
    let mut env = start_with(FakeHub::new().await, policy, "revoke", Some("{\n  \"theme\": \"moss\",\n  \"font_weight\": 5000\n}\n")).await;
    env.core.add_terminal("t1", serde_json::json!({}));
    env.core.set_doc("rea.control", serde_json::json!({"v": 1, "epoch": 9, "terminals": {"t1": {"holder": {"kind": "remote", "client": "cl_01hzx4mmq2k7d9f3b8c6v5n4r2", "session": "0011aabb", "device": null, "label": "x"}, "epoch": 9, "since_ms": 1}}}));
    let (mut conn, _, _) = env.online().await;
    conn.send(&HubMsg::Prefs(PrefsPush { values: [("theme".to_owned(), serde_json::json!("graphite"))].into_iter().collect(), revs: [("theme".to_owned(), 1)].into_iter().collect() })).await;
    let sent = conn.until(5, |m| matches!(m, ConnectorMsg::PrefsLocal(_))).await;
    assert!(matches!(sent.last(), Some(ConnectorMsg::PrefsLocal(p)) if p.changes.len() == 1 && p.changes[0].key == "theme"), "{sent:?}");
    conn.send(&HubMsg::PrefsResult(PrefsResult { results: vec![PrefResult { key: "theme".into(), ok: false, rev: 2, current: Some(serde_json::json!("ink")) }] })).await;
    let listed = |st: &serde_json::Value| st["conflicts"].as_array().is_some_and(|c| c.len() == 1) && st["prefs_unsupported"] == serde_json::json!(["font_weight"]);
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while !listed(&env.status()) && std::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    std::fs::write(env.home.app_home.join("settings.json"), "{\n  \"theme\": \"moss\",").unwrap();
    let deadline = std::time::Instant::now() + Duration::from_secs(3);
    while env.status()["prefs_error"].is_null() && std::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
    let st = env.status();
    assert!(listed(&st) && st["prefs_error"].is_string(), "{st}");
    // S12 review: the preference revs of this Hub go with a proven revocation.
    conn.send_text(r#"{"t":"revoked"}"#.into()).await;
    hub_close(&mut conn, 4403, "revoked").await;
    assert_eq!(env.ended(10).await, 0);
    let st = env.status();
    assert_eq!(st["state"], "revoked");
    // S12 review round 2: status.json no longer shows that Hub's preferences.
    assert_eq!((st["pending_prefs"].clone(), st["conflicts"].clone(), st.get("prefs_error"), st.get("prefs_unsupported")), (serde_json::json!(0), serde_json::json!([]), None, None), "{st}");
    assert!(!env.home.device_json().exists(), "device.json deleted");
    assert!(!env.home.prefs_applied_json().exists() && !env.home.prefs_pending_json().exists(), "the prefs files deleted");
    let keys = Keys::new(KeyStore::File, &env.hub.hub_id, &env.home);
    assert!(keys.get(Slot::Current).await.unwrap().is_none(), "keys deleted");
    assert_eq!(env.core.doc("rea.control").0["terminals"], serde_json::json!({}));
    assert!(!env.core.calls().iter().any(|(m, _)| m == "terminal.kill"), "no terminal is killed");
    assert_eq!(env.core.state.lock().unwrap().terminals["t1"]["state"], "live");
    assert!(tokio::time::timeout(Duration::from_secs(3), env.hub.listener.accept()).await.is_err(), "no reconnect");
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn conflict_and_upgrade_closes_stop_with_their_state() {
    for (code, reason, state) in [(4409u16, "superseded", "identity_conflict"), (4426, "protocol upgrade required", "update_needed")] {
        let mut env = start(LocalPolicy::default(), "closes").await;
        let (mut conn, _, _) = env.online().await;
        hub_close(&mut conn, code, reason).await;
        assert_eq!(env.ended(10).await, EXIT_STOPPED, "{code}");
        assert_eq!(env.status()["state"], state, "{code}");
    }
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn disabled_connectors_wait_and_other_drops_back_off() {
    let mut env = start(LocalPolicy::default(), "disabled").await;
    let (mut conn, _, _) = env.online().await;
    hub_close(&mut conn, 4404, "disabled").await;
    tokio::time::sleep(Duration::from_millis(500)).await;
    assert_eq!(env.status()["state"], "server_disabled");
    // It waits 5 minutes before the next try: nothing dials within 3 s.
    assert!(tokio::time::timeout(Duration::from_secs(3), env.hub.listener.accept()).await.is_err());
    env.stop().await;

    let mut env = start(LocalPolicy::default(), "goingaway").await;
    let (mut conn, _, _) = env.online().await;
    let t0 = std::time::Instant::now();
    hub_close(&mut conn, 1001, "restart").await;
    let mut conn = env.hub.accept().await;
    let waited = t0.elapsed();
    assert!(waited >= Duration::from_millis(700) && waited <= Duration::from_secs(4), "reconnected after {waited:?}");
    conn.handshake(&env.hub, &env.device_pubkey).await;
    conn.snapshot().await;
    env.stop().await;
}

/// TM-02: a peer that proved nothing (no challenge, or no welcome yet) closes 4403. The
/// connector stops and says so, but keeps its keys and device.json, and calls nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_4403_before_the_welcome_keeps_the_keys_and_device_json() {
    for after_proof in [false, true] {
        let mut env = start(LocalPolicy::default(), "pre4403").await;
        std::fs::write(env.home.prefs_pending_json(), r#"[{"key":"theme","value":"moss","base_rev":2}]"#).unwrap();
        let mut conn = env.hub.accept().await;
        if after_proof {
            conn.challenge(&env.hub.key, &env.hub.hub_id, now()).await;
            let Some(ConnectorMsg::AuthProof(_)) = conn.recv(10).await else { panic!("no proof") };
        }
        hub_close(&mut conn, 4403, "revoked").await;
        assert_eq!(env.ended(10).await, EXIT_STOPPED, "after_proof={after_proof}");
        let st = env.status();
        assert_eq!((st["state"].as_str(), st["error"]["code"].as_str()), (Some("revoked"), Some("revoked_unconfirmed")));
        assert!(env.home.device_json().exists(), "device.json kept");
        assert!(env.home.prefs_pending_json().exists(), "an unproven revocation deletes no prefs file either");
        let keys = Keys::new(KeyStore::File, &env.hub.hub_id, &env.home);
        assert_eq!(keys.key(Slot::Current).await.unwrap().unwrap().public_b64u(), env.device_pubkey, "the key kept");
        assert_eq!(env.core.call_count(), 0);
        assert!(env.audit().iter().any(|l| l["kind"] == "revocation_unconfirmed"));
        assert!(!env.audit().iter().any(|l| l["kind"] == "device_revoked"));
    }
}

/// The real Hub can still revoke during authentication: a `revoked` signed with the pinned key
/// over this handshake's device nonce is proof. An unsigned or replayed one is not.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_signed_revocation_before_the_welcome_deletes_an_unsigned_one_does_not() {
    for signed in [false, true] {
        let mut env = start(LocalPolicy::default(), "prerevoke").await;
        let mut conn = env.hub.accept().await;
        conn.challenge(&env.hub.key, &env.hub.hub_id, now()).await;
        let Some(ConnectorMsg::AuthProof(p)) = conn.recv(10).await else { panic!("no proof") };
        let sig = if signed { auth::sign_revoked(&env.hub.key, &env.hub.hub_id, &env.hub.device_id, &p.device_nonce) } else { auth::sign_revoked(&env.hub.key, &env.hub.hub_id, &env.hub.device_id, &auth::new_nonce()) };
        conn.send_text(serde_json::json!({"t": "revoked", "sig": sig}).to_string()).await;
        hub_close(&mut conn, 4403, "revoked").await;
        let code = env.ended(10).await;
        let keys = Keys::new(KeyStore::File, &env.hub.hub_id, &env.home);
        if signed {
            assert_eq!(code, 0);
            assert_eq!(env.status()["state"], "revoked");
            assert!(!env.home.device_json().exists(), "device.json deleted");
            assert!(keys.get(Slot::Current).await.unwrap().is_none(), "keys deleted");
        } else {
            assert_eq!(code, EXIT_STOPPED);
            assert_eq!(env.status()["error"]["code"], "revoked_unconfirmed");
            assert!(env.home.device_json().exists());
            assert!(keys.get(Slot::Current).await.unwrap().is_some());
        }
    }
}

/// 4401 before any challenge, while authenticating with 'next' (rotation recovery): 'next' is
/// kept, 'current' is tried at once, and the session on 'current' offers 'next' again.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unproven_4401_never_deletes_next() {
    let env = start(LocalPolicy::default(), "pre4401").await;
    // The daemon dials before we can plant 'next': drop the first try, then plant it.
    let conn = env.hub.accept().await;
    let keys = Keys::new(KeyStore::File, &env.hub.hub_id, &env.home);
    let (k1, seed) = KeyPair::generate();
    keys.put(Slot::Next, &seed).await.unwrap();
    drop(conn);
    // The next try uses 'next': refused before any challenge.
    let mut conn = env.hub.accept().await;
    hub_close(&mut conn, 4401, "bad_signature").await;
    // At once, 'current': a full handshake; 'next' is still there and offered for rotation.
    let mut conn = env.hub.accept().await;
    conn.handshake(&env.hub, &env.device_pubkey).await;
    let msgs = conn.until(10, |m| matches!(m, ConnectorMsg::DeviceRotate(_))).await;
    let Some(ConnectorMsg::DeviceRotate(r)) = msgs.last() else { panic!() };
    assert_eq!(r.new_pubkey, k1.public_b64u(), "the waiting key, not a new one");
    assert_eq!(keys.key(Slot::Next).await.unwrap().unwrap().public_b64u(), k1.public_b64u(), "'next' kept");
    env.stop().await;
}

/// 4409 and 4426 before the welcome are unproven: the connector backs off and tries again
/// instead of stopping for good.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn conflict_or_upgrade_before_the_welcome_backs_off() {
    for code in [4409u16, 4426] {
        let env = start(LocalPolicy::default(), "pre4409").await;
        let mut conn = env.hub.accept().await;
        hub_close(&mut conn, code, "x").await;
        let mut conn = env.hub.accept().await;
        conn.handshake(&env.hub, &env.device_pubkey).await;
        conn.snapshot().await;
        assert_eq!(env.status()["state"], "online", "{code}");
        assert!(env.home.device_json().exists());
        env.stop().await;
    }
}
