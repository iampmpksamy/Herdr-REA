//! The connector against the real herdr-core 0.1.22 in an M08 sandbox device, with the in-process
//! fake Hub (the real Hub runs in S7). Ignored by default:
//!
//! ```sh
//! M08_SANDBOX_ROOT=.tools/m08/s6 scripts/m08-sandbox.sh exec s6 c1 \
//!   cargo test --manifest-path connector/Cargo.toml --test sandbox_core -- --ignored --test-threads=1 --nocapture
//! M08_SANDBOX_ROOT=.tools/m08/s6 scripts/m08-sandbox.sh core-stop s6 c1
//! ```
//!
//! It refuses to run unless HC_SESSION is `rea-m08-*`, XDG_RUNTIME_DIR and XDG_STATE_HOME are
//! inside `<repo>/.tools/m08/`, and the device's `bin/hc` is the vendored core. It connects,
//! snapshots, projects events, applies a workspace edit with CAS, and checks the kill switch
//! (within 2 s, leases cleared, the terminal still running with the same pid).

mod common;

use common::*;
use herdr_rea_connector::audit::Audit;
use herdr_rea_connector::core_link::HcConnector;
use herdr_rea_connector::status::{State, Status, StatusWriter};
use rea_protocol::hc::{ConnectOptions, Core};
use rea_protocol::wire_connector::{ConnectorMsg, EvKind, LocalPolicy};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::{Duration, Instant};

fn sandbox() -> (PathBuf, String) {
    let session = std::env::var("HC_SESSION").unwrap_or_default();
    assert!(session.starts_with("rea-m08-"), "refusing: HC_SESSION {session:?} is not a rea-m08-* sandbox session");
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..").canonicalize().unwrap();
    let m08 = repo.join(".tools/m08");
    for var in ["XDG_RUNTIME_DIR", "XDG_STATE_HOME"] {
        let p = PathBuf::from(std::env::var(var).unwrap_or_default());
        let p = p.canonicalize().unwrap_or(p);
        assert!(p.starts_with(&m08), "refusing: {var}={} is outside {}", p.display(), m08.display());
    }
    assert!(std::env::var_os("HC_SOCKET").is_none() && std::env::var_os("HC_TERMINAL_ID").is_none());
    let hc = PathBuf::from(std::env::var("M08_DEVICE_DIR").expect("run inside m08-sandbox.sh exec")).join("bin/hc");
    assert_eq!(hc.canonicalize().unwrap(), repo.join(".tools/vendor-core-linux/0.1.22/herdr-core").canonicalize().unwrap(), "refusing a core other than the vendored 0.1.22");
    (hc, session)
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "needs an M08 sandbox device (scripts/m08-sandbox.sh exec)"]
async fn connect_snapshot_events_edit_and_kill_switch_on_the_real_core() {
    let (hc, session) = sandbox();
    let started = herdr_rea_connector::paths::now_ms();
    // The test's own core connection: it makes the terminal and the documents.
    let own = Core::connect(&hc, &session, &ConnectOptions::CONNECTOR).await.expect("the sandbox core");
    let core_id = own.core_id().to_owned();
    let run = own
        .call("terminal.run", json!({"argv": ["sh", "-c", "while :; do date +%s; sleep 1; done"], "keep": true, "size": {"cols": 80, "rows": 24}, "labels": {"rea.client": "hub"}}), Duration::from_secs(15))
        .await
        .unwrap();
    let t = run["address"].as_str().unwrap().to_owned();
    let pid = run["pid"].as_u64().unwrap();
    let doc = json!({"spaces": [{"id": "sp1", "name": "Build", "folder": "", "tabs": [{"id": "tb1", "name": "", "root": {"id": "tb1", "type": "row", "children": [{"id": "p1", "type": "block", "content": {"terminal": t}}]}}], "x_newer": 1}]});
    let (_, v0) = own.doc_get("herdr-app", None).await.unwrap();
    own.doc_set("herdr-app", None, v0, &doc).await.unwrap();
    let (_, c0) = own.doc_get("rea.control", None).await.unwrap();
    let control = json!({"v": 1, "epoch": 7, "terminals": {t.clone(): {"holder": {"kind": "remote", "client": "cl_01hzx4mmq2k7d9f3b8c6v5n4r2", "session": "0011aabb", "device": null, "label": "phone"}, "epoch": 7, "since_ms": 1}}});
    own.doc_set("rea.control", None, c0, &control).await.unwrap();

    // The connector daemon on this core, with the fake Hub.
    let hub = FakeHub::new().await;
    let (home, device_pubkey, _) = paired_home(&hub, &LocalPolicy::default(), "real").await;
    let (ctl, mut rx) = tokio::sync::mpsc::channel(64);
    tokio::spawn(herdr_rea_connector::daemon::watch_files(home.clone(), ctl.clone()));
    let (h, s, hc2) = (home.clone(), session.clone(), hc.clone());
    let daemon = tokio::spawn(async move {
        let audit = Arc::new(Audit::new(&h));
        let mut status = StatusWriter::new(&h, Status::new(State::Local));
        herdr_rea_connector::daemon::paired(Arc::new(HcConnector { hc: hc2, session: s.clone() }), &s, &h, &audit, &mut status, &mut rx).await
    });
    let mut conn = hub.accept().await;
    let t_connect = Instant::now();
    let hello = conn.handshake(&hub, &device_pubkey).await;
    assert_eq!(hello.core.id, core_id);
    assert_eq!(hello.core.version, "0.1.22");
    assert_eq!(hello.core.session, session);
    let snap = conn.snapshot().await;
    let connect_ms = t_connect.elapsed().as_millis();
    let facts: Vec<_> = snap.iter().filter_map(|m| if let ConnectorMsg::Terminals(t) = m { Some(t.terminals.clone()) } else { None }).flatten().collect();
    let ours = facts.iter().find(|f| f.address == t).expect("our terminal in the snapshot");
    assert_eq!(ours.pid.map(u64::from), Some(pid));
    let docs: Vec<_> = snap.iter().filter_map(|m| if let ConnectorMsg::Doc(d) = m { Some(d.clone()) } else { None }).collect();
    assert_eq!(docs.len(), 2);
    assert_eq!(docs[0].value["spaces"][0]["name"], "Build");
    assert_eq!(docs[1].value["epoch"], 7);

    // Events: a label change and a new terminal reach the Hub, projected.
    own.label(&t, &rea_protocol::labels::Labels::from([("herdr.pinned".into(), "1".into()), ("secret.x".into(), "y".into())])).await.unwrap();
    let msgs = conn.until(10, |m| matches!(m, ConnectorMsg::Ev(e) if e.kind == EvKind::Labels && e.address == t)).await;
    let ConnectorMsg::Ev(ev) = msgs.last().unwrap() else { panic!() };
    assert_eq!(ev.data["labels"]["herdr.pinned"], "1");
    assert!(ev.data["labels"].get("secret.x").is_none(), "labels allow-listed");
    let second = own.call("terminal.run", json!({"argv": ["sh"], "keep": true, "size": {"cols": 80, "rows": 24}}), Duration::from_secs(15)).await.unwrap();
    let t2 = second["address"].as_str().unwrap().to_owned();
    let msgs = conn.until(10, |m| matches!(m, ConnectorMsg::Ev(e) if e.kind == EvKind::Created && e.address == t2)).await;
    let ConnectorMsg::Ev(created) = msgs.last().unwrap() else { panic!() };
    assert_eq!(created.data["pid"], second["pid"]);

    // A workspace edit with CAS: the base is stale (the test wrote the document again), the
    // connector re-reads and re-applies the intent, then forwards the new document.
    let (cur, v1) = own.doc_get("herdr-app", None).await.unwrap();
    let mut bumped = cur.clone();
    bumped["spaces"][0]["x_newer"] = json!(2);
    let v2 = own.doc_set("herdr-app", None, v1, &bumped).await.unwrap();
    let t_edit = Instant::now();
    conn.request(1, "workspace.edit", json!({"base_version": v1, "edits": [{"op": "space.rename", "space_id": "sp1", "name": "Release", "expect_name": "Build"}]}), None, now()).await;
    let r = conn.res(1).await;
    let edit_ms = t_edit.elapsed().as_millis();
    assert!(r.ok, "{r:?}");
    let written = r.result.unwrap()["version"].as_u64().unwrap();
    assert_eq!(written, v2 + 1, "written at the fresh version");
    let (after, _) = own.doc_get("herdr-app", None).await.unwrap();
    assert_eq!(after["spaces"][0]["name"], "Release");
    assert_eq!(after["spaces"][0]["x_newer"], 2, "the other writer's change and unknown fields survive");
    let msgs = conn.until(10, |m| matches!(m, ConnectorMsg::Doc(d) if d.name == "herdr-app" && d.version == written)).await;
    assert!(!msgs.is_empty());
    conn.request(2, "workspace.edit", json!({"base_version": written, "edits": [{"op": "space.rename", "space_id": "sp1", "name": "X", "expect_name": "Build"}]}), None, now()).await;
    assert_eq!(conn.res(2).await.error.unwrap().code.as_str(), "name_changed");

    // The kill switch: remote access off → bye, leases cleared, close 1000, within 2 s.
    let mut p = herdr_rea_connector::policy::effective(&home);
    p.remote_access = false;
    let t_kill = Instant::now();
    herdr_rea_connector::policy::save(&home, &p).unwrap();
    let _ = conn.until(5, |m| matches!(m, ConnectorMsg::Bye(_))).await;
    let code = conn.close_code(3).await;
    let kill_ms = t_kill.elapsed().as_millis();
    assert_eq!(code, Some(1000));
    assert!(kill_ms <= 2000, "kill switch took {kill_ms} ms");
    assert_eq!(tokio::time::timeout(Duration::from_secs(5), daemon).await.unwrap().unwrap(), 0);
    let (ctl_doc, _) = own.doc_get("rea.control", None).await.unwrap();
    assert_eq!(ctl_doc["terminals"], json!({}), "remote leases cleared");
    assert_eq!(ctl_doc["epoch"], 7);
    let still = own.get(&t).await.unwrap();
    assert_eq!((still["state"].as_str(), still["pid"].as_u64()), (Some("live"), Some(pid)), "the terminal was never killed");
    let st: Value = herdr_rea_connector::paths::read_json(&home.status_json(), 1 << 20).unwrap().unwrap();
    assert_eq!(st["state"], "disabled");

    // Clean up the test's own terminals and documents.
    for a in [&t, &t2] {
        let _ = own.kill(a).await;
    }
    let (_, v) = own.doc_get("herdr-app", None).await.unwrap();
    let _ = own.doc_set("herdr-app", None, v, &Value::Null).await;
    let _ = std::fs::remove_dir_all(&home.app_home);
    println!(
        "S6-EVIDENCE {}",
        json!({"connect_to_snapshot_end_ms": connect_ms, "workspace_edit_ms": edit_ms, "kill_switch_ms": kill_ms, "core_version": hello.core.version,
               "started_ms": started, "terminal_pid_unchanged": true, "leases_cleared": true, "cas_written_version": written, "cas_base_version": v1})
    );
}
