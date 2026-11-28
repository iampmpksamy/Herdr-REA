//! The Secret Service key store, inside a private sandbox keyring only (ignored by default):
//!
//! ```sh
//! M08_SANDBOX_ROOT=.tools/m08/s6 scripts/m08-sandbox.sh keyring s6 k1 \
//!   cargo test --manifest-path connector/Cargo.toml --test keystore -- --ignored --test-threads=1
//! ```
//!
//! It refuses to run unless the session bus is the device's private one (inside
//! M08_DEVICE_DIR) and HC_SESSION is `rea-m08-*`: the person's login keyring is never touched.
#![cfg(target_os = "linux")]

mod common;

use common::*;
use herdr_rea_connector::audit::Audit;
use herdr_rea_connector::keystore::{CfAccess, Keys, Slot};
use herdr_rea_connector::status::{State, Status, StatusWriter};
use rea_protocol::auth::KeyPair;
use rea_protocol::wire_connector::{KeyStore, LocalPolicy};
use std::sync::Arc;
use std::time::Duration;

fn sandbox_bus() {
    let session = std::env::var("HC_SESSION").unwrap_or_default();
    assert!(session.starts_with("rea-m08-"), "refusing: HC_SESSION {session:?} is not a sandbox session");
    let dev = std::env::var("M08_DEVICE_DIR").expect("run inside m08-sandbox.sh keyring");
    let bus = std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap_or_default();
    assert!(bus.contains(&format!("path={dev}/dbus-")), "refusing: the session bus {bus:?} is not the device's private bus");
}

#[tokio::test]
#[ignore = "needs scripts/m08-sandbox.sh keyring (private dbus + gnome-keyring)"]
async fn secret_service_slots_round_trip_per_home() {
    sandbox_bus();
    let hub_id = rea_protocol::ids::new_id(rea_protocol::ids::IdKind::Hub);
    let a = tmp_home("ks-a");
    let b = tmp_home("ks-b");
    let ka = Keys::new(KeyStore::SecretService, &hub_id, &a);
    let kb = Keys::new(KeyStore::SecretService, &hub_id, &b);
    ka.check_available().await.expect("the sandbox Secret Service answers");
    let (key, seed) = KeyPair::generate();
    ka.put(Slot::Pending, &seed).await.unwrap();
    ka.promote(Slot::Pending, Slot::Current).await.unwrap();
    assert!(ka.get(Slot::Pending).await.unwrap().is_none());
    assert_eq!(ka.key(Slot::Current).await.unwrap().unwrap().public_b64u(), key.public_b64u());
    assert!(kb.get(Slot::Current).await.unwrap().is_none(), "another home's tag sees nothing");
    let (_, seed2) = KeyPair::generate();
    ka.put(Slot::Next, &seed2).await.unwrap();
    ka.put(Slot::Next, &seed2).await.unwrap();
    assert_eq!(ka.get(Slot::Next).await.unwrap().unwrap().as_slice(), &seed2, "replace, not duplicate");
    let token = serde_json::to_vec(&CfAccess { client_id: "id.access".into(), client_secret: "s".into() }).unwrap();
    ka.put(Slot::CfAccess, &token).await.unwrap();
    assert_eq!(CfAccess::load(&ka).await.unwrap().client_id, "id.access");
    // delete_all is one search over this Hub and home: another home's item stays.
    kb.put(Slot::Current, &seed).await.unwrap();
    ka.delete_all().await.unwrap();
    for s in Slot::ALL {
        assert!(ka.get(s).await.unwrap().is_none(), "{s:?}");
    }
    assert!(kb.get(Slot::Current).await.unwrap().is_some(), "another home's key is not deleted");
    kb.delete_all().await.unwrap();
    assert!(kb.get(Slot::Current).await.unwrap().is_none());
    let _ = std::fs::remove_dir_all(&a.app_home);
    let _ = std::fs::remove_dir_all(&b.app_home);
}

/// Threat model: device.json copied into another sandbox without the key store item cannot
/// authenticate (the copy finds no key and never dials).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs scripts/m08-sandbox.sh keyring (private dbus + gnome-keyring)"]
async fn a_copied_device_json_cannot_authenticate() {
    sandbox_bus();
    let hub = FakeHub::new().await;
    let (home_a, _, seed) = paired_home(&hub, &LocalPolicy::default(), "ks-orig").await;
    // Move A's key from the file store to the Secret Service, as a real pairing would store it.
    let file_keys = Keys::new(KeyStore::File, &hub.hub_id, &home_a);
    let ss_a = Keys::new(KeyStore::SecretService, &hub.hub_id, &home_a);
    ss_a.put(Slot::Current, &seed).await.unwrap();
    file_keys.delete_all().await.unwrap();
    let mut d = herdr_rea_connector::state::DeviceFile::load(&home_a).unwrap().unwrap();
    d.key_store = KeyStore::SecretService;
    d.save(&home_a).unwrap();
    // The copy: same device.json and policy in another home.
    let home_b = tmp_home("ks-copy");
    std::fs::copy(home_a.device_json(), home_b.device_json()).unwrap();
    std::fs::copy(home_a.policy_json(), home_b.policy_json()).unwrap();
    let core = FakeCore::new();
    let (_ctl, mut rx) = tokio::sync::mpsc::channel(4);
    let audit = Arc::new(Audit::new(&home_b));
    let mut status = StatusWriter::new(&home_b, Status::new(State::Local));
    let code = herdr_rea_connector::daemon::paired(Arc::new(FakeConnector(core.clone())), "rea-m08-s6-k1", &home_b, &audit, &mut status, &mut rx).await;
    assert_eq!(code, herdr_rea_connector::daemon::EXIT_STOPPED, "stopped on purpose: autostart must not restart it");
    let st: serde_json::Value = herdr_rea_connector::paths::read_json(&home_b.status_json(), 1 << 20).unwrap().unwrap();
    assert_eq!((st["state"].as_str(), st["error"]["code"].as_str()), (Some("auth_required"), Some("no_key")));
    assert!(tokio::time::timeout(Duration::from_secs(2), hub.listener.accept()).await.is_err(), "never dialed");
    assert_eq!(core.call_count(), 0);
    // The original still has its key.
    assert!(ss_a.key(Slot::Current).await.unwrap().is_some());
    ss_a.delete_all().await.unwrap();
    let _ = std::fs::remove_dir_all(&home_a.app_home);
    let _ = std::fs::remove_dir_all(&home_b.app_home);
}
