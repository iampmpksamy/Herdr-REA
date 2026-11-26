//! Pairing against an in-process fake Hub REST API (the real Hub pairing runs in S7): the signed
//! request, pairing.json and status.json without secrets, the daemon's signed polls until approval
//! (device.json, the default policy, the key promoted) or denial (polling stops; an unsigned
//! answer cannot destroy the request, one the pinned Hub signed removes it), an approval the Hub
//! did not sign ignored (S7, open item S6R-11), a newer `pair` taking over, and the signed
//! self-revoke of `forget`.

mod common;

use common::*;
use herdr_rea_connector::audit::Audit;
use herdr_rea_connector::keystore::{Keys, Slot};
use herdr_rea_connector::link::Control;
use herdr_rea_connector::pairing::{self, Collected, PairArgs};
use herdr_rea_connector::paths;
use herdr_rea_connector::state::{DeviceFile, PairingFile};
use herdr_rea_connector::status::{State, Status, StatusWriter};
use rea_protocol::auth::KeyPair;
use rea_protocol::ids::{self, IdKind};
use rea_protocol::wire_connector::KeyStore;
use rea_protocol::wire_pairing::{PairPoll, PairRequest, PollAnswer, SelfRevoke};
use serde_json::{Value, json};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Arc, Mutex};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

struct RestHub {
    key: KeyPair,
    hub_id: String,
    request_id: String,
    device_id: String,
    machine_id: String,
    device_pubkey: Mutex<Option<String>>,
    polls: AtomicU32,
    /// Poll answer after the first pending one: "approved" or "denied" (signed by the Hub key),
    /// "denied_unsigned", or "approved_unsigned_first" (an unsigned approval naming another
    /// device first, then the signed one).
    verdict: &'static str,
    revoked: AtomicU32,
    bodies: Mutex<Vec<String>>,
}

async fn handle(mut s: tokio::net::TcpStream, hub: Arc<RestHub>) {
    let mut buf = Vec::new();
    let mut tmp = [0u8; 4096];
    let (head_end, len) = loop {
        let n = s.read(&mut tmp).await.unwrap_or(0);
        if n == 0 {
            return;
        }
        buf.extend_from_slice(&tmp[..n]);
        if let Some(i) = buf.windows(4).position(|w| w == b"\r\n\r\n") {
            let head = String::from_utf8_lossy(&buf[..i]).to_lowercase();
            assert!(!head.contains("\r\norigin:") && !head.contains("\r\ncookie:"), "no Origin or Cookie");
            let len = head.lines().find_map(|l| l.strip_prefix("content-length:").map(|v| v.trim().parse::<usize>().unwrap())).unwrap_or(0);
            break (i + 4, len);
        }
    };
    while buf.len() < head_end + len {
        let n = s.read(&mut tmp).await.unwrap();
        buf.extend_from_slice(&tmp[..n]);
    }
    let line = String::from_utf8_lossy(&buf[..buf.iter().position(|b| *b == b'\r').unwrap()]).to_string();
    let body = String::from_utf8_lossy(&buf[head_end..head_end + len]).to_string();
    hub.bodies.lock().unwrap().push(body.clone());
    let (status, answer): (u16, Value) = match line.split(' ').take(2).collect::<Vec<_>>()[..] {
        ["GET", "/api/v2/hub"] => (200, json!({"hub_id": hub.hub_id, "name": "Test\u{1b}[2J Hub", "version": "0.8.0", "hub_pubkey": hub.key.public_b64u(), "hub_fpr": hub.key.fingerprint(),
            "protocols": ["rea-connector.v1", "rea-sync.v1", "rea-terminal.v2"], "connectors_enabled": true, "pairing_open": true, "server_time_ms": now()})),
        ["POST", "/api/v2/pairing/requests"] => {
            let r: PairRequest = serde_json::from_str(&body).expect("deny_unknown_fields body");
            r.verify(&hub.hub_id, now()).expect("signed for this Hub");
            assert_eq!(r.code, "K7QP2M9XRD", "sent normalized");
            *hub.device_pubkey.lock().unwrap() = Some(r.pubkey.clone());
            let fpr = ids::fingerprint(&ids::b64u_decode_len::<32>(&r.pubkey).unwrap());
            (201, json!({"request_id": hub.request_id, "fingerprint": fpr, "expires_at": now() + 600_000, "hub_id": hub.hub_id, "hub_pubkey": hub.key.public_b64u()}))
        }
        ["POST", path] if path == format!("/api/v2/pairing/requests/{}/poll", hub.request_id) => {
            let p: PairPoll = serde_json::from_str(&body).unwrap();
            let pk = hub.device_pubkey.lock().unwrap().clone().unwrap();
            if p.verify(&pk, &hub.hub_id, &hub.request_id, now()).is_err() {
                (401, json!({"error": {"code": "bad_signature", "message": "x"}}))
            } else {
                let n = hub.polls.fetch_add(1, Ordering::SeqCst);
                let approved = |device_id: &str| PollAnswer::Approved { device_id: device_id.into(), machine_id: hub.machine_id.clone(), scopes: vec!["connector".into()], expires_at: now() + 1000, hub_sig: None };
                let sign = |a: PollAnswer| a.signed(&hub.key, &hub.hub_id, &hub.request_id, &pk);
                match (n, hub.verdict) {
                    (0, _) => (200, json!({"state": "pending"})),
                    (_, "approved") => (200, serde_json::to_value(sign(approved(&hub.device_id))).unwrap()),
                    (1, "approved_unsigned_first") => (200, serde_json::to_value(approved(&ids::new_id(IdKind::Device))).unwrap()),
                    (_, "approved_unsigned_first") => (200, serde_json::to_value(sign(approved(&hub.device_id))).unwrap()),
                    (_, "denied") => (410, serde_json::to_value(sign(PollAnswer::Denied { hub_sig: None })).unwrap()),
                    (_, _) => (410, json!({"state": "denied"})),
                }
            }
        }
        ["POST", "/api/v2/device/self/revoke"] => {
            let r: SelfRevoke = serde_json::from_str(&body).unwrap();
            let pk = hub.device_pubkey.lock().unwrap().clone().unwrap();
            r.verify(&pk, &hub.hub_id, now()).expect("signed by the device");
            hub.revoked.fetch_add(1, Ordering::SeqCst);
            (200, json!({}))
        }
        _ => (404, json!({"error": {"code": "not_found", "message": "x"}})),
    };
    let text = answer.to_string();
    // Chunked on purpose: the client must decode it.
    let resp = format!("HTTP/1.1 {status} X\r\nContent-Type: application/json\r\nTransfer-Encoding: chunked\r\nConnection: close\r\n\r\n{:x}\r\n{text}\r\n0\r\n\r\n", text.len());
    let _ = s.write_all(resp.as_bytes()).await;
    let _ = s.shutdown().await;
}

async fn rest_hub(verdict: &'static str) -> (Arc<RestHub>, String) {
    let listener = TcpListener::bind("127.0.0.1:0").await.unwrap();
    let url = format!("http://127.0.0.1:{}", listener.local_addr().unwrap().port());
    let (key, _) = KeyPair::generate();
    let hub = Arc::new(RestHub {
        key,
        hub_id: ids::new_id(IdKind::Hub),
        request_id: ids::new_id(IdKind::PairingRequest),
        device_id: ids::new_id(IdKind::Device),
        machine_id: ids::new_id(IdKind::Machine),
        device_pubkey: Mutex::new(None),
        polls: AtomicU32::new(0),
        verdict,
        revoked: AtomicU32::new(0),
        bodies: Mutex::new(Vec::new()),
    });
    let h = hub.clone();
    tokio::spawn(async move {
        loop {
            let (s, _) = listener.accept().await.unwrap();
            tokio::spawn(handle(s, h.clone()));
        }
    });
    (hub, url)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn pair_wait_for_approval_then_forget() {
    let (hub, url) = rest_hub("approved").await;
    let home = tmp_home("pair");
    let core = FakeCore::new();
    let out = pairing::pair(PairArgs { home: &home, url: &url, code: "k7qp2-m9xrd", name: "Work PC\u{202E}", ca_file: None, file_store: true, allow_insecure_loopback: true, connector: FakeConnector(core.clone()) }).await.unwrap();
    assert_eq!(out["request_id"], hub.request_id.as_str());
    let pending = Keys::new(KeyStore::File, &hub.hub_id, &home).key(Slot::Pending).await.unwrap().unwrap();
    assert_eq!(out["fingerprint"], pending.fingerprint());
    let p = PairingFile::load(&home).unwrap().unwrap();
    assert_eq!((p.hub_id.as_str(), p.device_name.as_deref()), (hub.hub_id.as_str(), Some("Work PC")));
    let st: Value = paths::read_json(&home.status_json(), 1 << 20).unwrap().unwrap();
    assert_eq!(st["state"], "pairing_pending");
    assert_eq!(st["fingerprint"], pending.fingerprint());
    assert_eq!(st["hub"]["name"], "Test[2J Hub");
    // The request carried the core identity and nothing secret.
    let req = hub.bodies.lock().unwrap()[1].clone();
    let req: Value = serde_json::from_str(&req).unwrap();
    assert_eq!(req["core"]["id"], CORE_ID);
    assert_eq!(req["key_store"], "file");

    let (_tx, mut rx) = tokio::sync::mpsc::channel::<Control>(4);
    let mut status = StatusWriter::new(&home, Status::new(State::PairingPending));
    let audit = Audit::new(&home);
    let r = tokio::time::timeout(std::time::Duration::from_secs(12), pairing::collect(&home, &mut status, &mut rx, &audit)).await.unwrap();
    assert_eq!(r, Collected::Approved);
    let d = DeviceFile::load(&home).unwrap().unwrap();
    assert_eq!((d.device_id.as_str(), d.machine_id.as_str(), d.hub_pubkey.as_str()), (hub.device_id.as_str(), hub.machine_id.as_str(), hub.key.public_b64u().as_str()));
    assert!(!home.pairing_json().exists());
    let keys = Keys::new(KeyStore::File, &hub.hub_id, &home);
    assert!(keys.get(Slot::Pending).await.unwrap().is_none());
    assert_eq!(keys.key(Slot::Current).await.unwrap().unwrap().public_b64u(), pending.public_b64u());
    let pol = herdr_rea_connector::policy::load(&home).unwrap();
    assert!(pol.remote_access && pol.capabilities.view && pol.capabilities.layout_edit && !pol.capabilities.control && !pol.capabilities.files);
    let device_text = std::fs::read_to_string(home.device_json()).unwrap();
    assert!(!device_text.to_lowercase().contains("seed") && !device_text.contains("K7QP2"), "device.json holds no secret and no code");

    // forget: the Hub gets a signed self-revoke; keys and device.json go.
    let code = pairing::self_revoke(&d, &keys).await.unwrap();
    assert_eq!(code, 200);
    assert_eq!(hub.revoked.load(Ordering::SeqCst), 1);
    let _ = std::fs::remove_dir_all(&home.app_home);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unsigned_denial_stops_polling_and_keeps_the_request_until_it_expires() {
    let (hub, url) = rest_hub("denied_unsigned").await;
    let home = tmp_home("deny");
    pairing::pair(PairArgs { home: &home, url: &url, code: "K7QP2-M9XRD", name: "PC", ca_file: None, file_store: true, allow_insecure_loopback: true, connector: FakeConnector(FakeCore::new()) }).await.unwrap();
    let (_tx, mut rx) = tokio::sync::mpsc::channel::<Control>(4);
    let mut status = StatusWriter::new(&home, Status::new(State::PairingPending));
    let r = tokio::time::timeout(std::time::Duration::from_secs(12), pairing::collect(&home, &mut status, &mut rx, &Audit::new(&home))).await.unwrap();
    assert_eq!(r, Collected::Final(State::Denied));
    // The answer is not signed by the Hub: an impostor could send it. The request stays until it
    // expires (the next start cleans up) or the user pairs again or forgets.
    assert!(home.pairing_json().exists());
    let keys = Keys::new(KeyStore::File, &hub.hub_id, &home);
    assert!(keys.get(Slot::Pending).await.unwrap().is_some());
    let st: Value = paths::read_json(&home.status_json(), 1 << 20).unwrap().unwrap();
    assert_eq!(st["state"], "denied");
    // Once expired, the next wait removes both.
    let mut p = PairingFile::load(&home).unwrap().unwrap();
    p.expires_at = now() - 1;
    p.save(&home).unwrap();
    let r = pairing::collect(&home, &mut status, &mut rx, &Audit::new(&home)).await;
    assert_eq!(r, Collected::Final(State::Expired));
    assert!(!home.pairing_json().exists());
    assert!(keys.get(Slot::Pending).await.unwrap().is_none());
    let _ = std::fs::remove_dir_all(&home.app_home);
}

/// A denial the pinned Hub signed (over this request and this pending key) is final: the pending
/// key and pairing.json go at once.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_signed_denial_removes_the_pending_key_and_pairing_json() {
    let (hub, url) = rest_hub("denied").await;
    let home = tmp_home("sdeny");
    pairing::pair(PairArgs { home: &home, url: &url, code: "K7QP2-M9XRD", name: "PC", ca_file: None, file_store: true, allow_insecure_loopback: true, connector: FakeConnector(FakeCore::new()) }).await.unwrap();
    let (_tx, mut rx) = tokio::sync::mpsc::channel::<Control>(4);
    let mut status = StatusWriter::new(&home, Status::new(State::PairingPending));
    let r = tokio::time::timeout(std::time::Duration::from_secs(12), pairing::collect(&home, &mut status, &mut rx, &Audit::new(&home))).await.unwrap();
    assert_eq!(r, Collected::Final(State::Denied));
    assert!(!home.pairing_json().exists());
    let keys = Keys::new(KeyStore::File, &hub.hub_id, &home);
    assert!(keys.get(Slot::Pending).await.unwrap().is_none());
    let audit = std::fs::read_to_string(home.audit()).unwrap();
    assert!(audit.contains("\"pairing_final\"") && audit.contains("\"signed\""), "{audit}");
    let _ = std::fs::remove_dir_all(&home.app_home);
}

/// An approval the pinned Hub did not sign (here one naming another device) is ignored: polling
/// goes on, and the signed approval that follows is the one collected.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_unsigned_approval_is_ignored_and_the_signed_one_is_collected() {
    let (hub, url) = rest_hub("approved_unsigned_first").await;
    let home = tmp_home("usapp");
    pairing::pair(PairArgs { home: &home, url: &url, code: "K7QP2-M9XRD", name: "PC", ca_file: None, file_store: true, allow_insecure_loopback: true, connector: FakeConnector(FakeCore::new()) }).await.unwrap();
    let (_tx, mut rx) = tokio::sync::mpsc::channel::<Control>(4);
    let mut status = StatusWriter::new(&home, Status::new(State::PairingPending));
    let r = tokio::time::timeout(std::time::Duration::from_secs(15), pairing::collect(&home, &mut status, &mut rx, &Audit::new(&home))).await.unwrap();
    assert_eq!(r, Collected::Approved);
    assert!(hub.polls.load(Ordering::SeqCst) >= 3, "pending, the unsigned approval, the signed one");
    let d = DeviceFile::load(&home).unwrap().unwrap();
    assert_eq!((d.device_id.as_str(), d.machine_id.as_str()), (hub.device_id.as_str(), hub.machine_id.as_str()), "the signed ids, not the forged ones");
    let audit = std::fs::read_to_string(home.audit()).unwrap();
    assert_eq!(audit.matches("pairing_answer_unverified").count(), 1, "{audit}");
    let _ = std::fs::remove_dir_all(&home.app_home);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_newer_pair_ends_the_old_wait_without_touching_the_new_request() {
    let (hub, url) = rest_hub("approved").await;
    let home = tmp_home("repair");
    pairing::pair(PairArgs { home: &home, url: &url, code: "K7QP2-M9XRD", name: "PC", ca_file: None, file_store: true, allow_insecure_loopback: true, connector: FakeConnector(FakeCore::new()) }).await.unwrap();
    let h = home.clone();
    let wait = tokio::spawn(async move {
        let (_tx, mut rx) = tokio::sync::mpsc::channel::<Control>(4);
        let mut status = StatusWriter::new(&h, Status::new(State::PairingPending));
        pairing::collect(&h, &mut status, &mut rx, &Audit::new(&h)).await
    });
    // After the first poll (pending), a second `pair` replaces the request and its key.
    tokio::time::sleep(std::time::Duration::from_millis(700)).await;
    let mut p = PairingFile::load(&home).unwrap().unwrap();
    p.request_id = ids::new_id(IdKind::PairingRequest);
    p.save(&home).unwrap();
    let keys = Keys::new(KeyStore::File, &hub.hub_id, &home);
    let (newer, seed) = KeyPair::generate();
    keys.put(Slot::Pending, &seed).await.unwrap();
    let r = tokio::time::timeout(std::time::Duration::from_secs(10), wait).await.unwrap().unwrap();
    assert_eq!(r, Collected::Stopped);
    assert_eq!(PairingFile::load(&home).unwrap().unwrap().request_id, p.request_id, "the new pairing.json stays");
    assert_eq!(keys.key(Slot::Pending).await.unwrap().unwrap().public_b64u(), newer.public_b64u(), "the new key stays");
    assert!(!home.device_json().exists(), "the old approval was never collected");
    let _ = std::fs::remove_dir_all(&home.app_home);
}

/// The Hub answers 'approved' once. When the key promote failed after device.json was saved, the
/// daemon's next start promotes 'pending' and connects.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_approval_whose_key_promote_failed_is_finished_at_the_next_start() {
    let hub = FakeHub::new().await;
    let (home, pubkey, _) = paired_home(&hub, &rea_protocol::wire_connector::LocalPolicy::default(), "promote").await;
    let keys = Keys::new(KeyStore::File, &hub.hub_id, &home);
    keys.promote(Slot::Current, Slot::Pending).await.unwrap();
    let (ctl, mut rx) = tokio::sync::mpsc::channel(16);
    let h = home.clone();
    let daemon = tokio::spawn(async move {
        let audit = Arc::new(Audit::new(&h));
        let mut status = StatusWriter::new(&h, Status::new(State::Local));
        herdr_rea_connector::daemon::paired(Arc::new(FakeConnector(FakeCore::new())), "rea-m08-test-x", &h, &audit, &mut status, &mut rx).await
    });
    let mut conn = hub.accept().await;
    conn.handshake(&hub, &pubkey).await;
    conn.snapshot().await;
    assert_eq!(keys.key(Slot::Current).await.unwrap().unwrap().public_b64u(), pubkey);
    assert!(keys.get(Slot::Pending).await.unwrap().is_none());
    let _ = ctl.send(Control::Shutdown("stop")).await;
    assert_eq!(tokio::time::timeout(std::time::Duration::from_secs(5), daemon).await.unwrap().unwrap(), 0);
    let _ = std::fs::remove_dir_all(&home.app_home);
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn plain_http_needs_loopback_and_the_flag_and_codes_are_checked() {
    let home = tmp_home("plain");
    let e = pairing::probe("http://127.0.0.1:1", None, false).await.unwrap_err();
    assert_eq!(pairing::code_of(&e), "bad_url");
    let e = pairing::pair(PairArgs { home: &home, url: "https://hub.example", code: "nope", name: "PC", ca_file: None, file_store: true, allow_insecure_loopback: false, connector: FakeConnector(FakeCore::new()) }).await.unwrap_err();
    assert_eq!(pairing::code_of(&e), "bad_code");
    let _ = std::fs::remove_dir_all(&home.app_home);
}

/// Open item 13 / review S8: while pairing waits, status.json says why the Hub cannot be polled
/// (`unreachable` here; `tls`/`tls_failed` come from the same code path, tls::failure_code) and
/// stays pairing_pending; a CA file that went missing between `pair` and approval is `tls`, not
/// `bad_url`.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_pairing_wait_reports_why_the_hub_cannot_be_polled() {
    let (hub, url) = rest_hub("approved").await;
    let home = tmp_home("pairpoll");
    let core = FakeCore::new();
    pairing::pair(PairArgs { home: &home, url: &url, code: "k7qp2-m9xrd", name: "Desk", ca_file: None, file_store: true, allow_insecure_loopback: true, connector: FakeConnector(core.clone()) }).await.unwrap();
    // The Hub moved away (a closed loopback port): polls fail and say so.
    let mut p = PairingFile::load(&home).unwrap().unwrap();
    let closed = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    let dead = format!("http://127.0.0.1:{}", closed.local_addr().unwrap().port());
    drop(closed);
    p.hub_url = dead;
    p.save(&home).unwrap();
    let (_tx, mut rx) = tokio::sync::mpsc::channel::<Control>(4);
    let mut status = StatusWriter::new(&home, Status::new(State::PairingPending));
    let audit = Audit::new(&home);
    let waited = tokio::time::timeout(std::time::Duration::from_secs(3), pairing::collect(&home, &mut status, &mut rx, &audit)).await;
    assert!(waited.is_err(), "it keeps polling");
    let st: Value = paths::read_json(&home.status_json(), 1 << 20).unwrap().unwrap();
    assert_eq!((st["state"].as_str(), st["error"]["code"].as_str()), (Some("pairing_pending"), Some("unreachable")), "{st}");
    assert_eq!(hub.polls.load(Ordering::SeqCst), 0);
    // The CA file named at `pair` is gone: code tls.
    p.ca_file = Some(home.app_home.join("gone-ca.pem").to_string_lossy().into_owned());
    p.save(&home).unwrap();
    let mut status = StatusWriter::new(&home, Status::new(State::PairingPending));
    let r = tokio::time::timeout(std::time::Duration::from_secs(3), pairing::collect(&home, &mut status, &mut rx, &audit)).await.unwrap();
    assert_eq!(r, Collected::Final(State::Error));
    let st: Value = paths::read_json(&home.status_json(), 1 << 20).unwrap().unwrap();
    assert_eq!(st["error"]["code"].as_str(), Some("tls"), "{st}");
    let _ = std::fs::remove_dir_all(&home.app_home);
}
