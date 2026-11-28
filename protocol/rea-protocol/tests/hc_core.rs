//! The `hc` client against a real sandbox herdr-core 0.1.22 (feature `hc`; ignored by default).
//!
//! Run it only inside an M08 sandbox device, never against the person's cores:
//!
//! ```sh
//! M08_SANDBOX_ROOT=.tools/m08/s3 scripts/m08-sandbox.sh exec s3 hc \
//!   cargo test --manifest-path protocol/rea-protocol/Cargo.toml --features hc,crypto --test hc_core -- --ignored --test-threads=1
//! scripts/m08-sandbox.sh core-stop s3 hc
//! ```
//!
//! The test refuses to run unless HC_SESSION is `rea-m08-*` and XDG_RUNTIME_DIR and
//! XDG_STATE_HOME are inside `<repo>/.tools/m08/`; the core binary is the device's `bin/hc`
//! (a link to .tools/vendor-core-linux/0.1.22/herdr-core).
#![cfg(feature = "hc")]

use rea_protocol::edits::{self, Outcome, Place, WorkspaceEdit};
use rea_protocol::hc::{AttachOpts, ConnectOptions, Core, CoreDoc, CoreTerminals, EventItem, Stream, error_kind};
use rea_protocol::lease::{self, ControlDoc, Holder};
use rea_protocol::wire_connector::{CoreEvent, CoreLine, TerminalFacts, project_event};
use rea_protocol::{CasStep, HERDR_APP_DOC, REA_CONTROL_DOC, cas_update, herdr_app, labels};
use serde_json::{Value, json};
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;

fn sandbox() -> (PathBuf, String) {
    let session = std::env::var("HC_SESSION").unwrap_or_default();
    assert!(session.starts_with("rea-m08-"), "refusing: HC_SESSION {session:?} is not a rea-m08-* sandbox session");
    let repo = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..").canonicalize().unwrap();
    let m08 = repo.join(".tools/m08");
    for var in ["XDG_RUNTIME_DIR", "XDG_STATE_HOME"] {
        let p = PathBuf::from(std::env::var(var).unwrap_or_default());
        let p = p.canonicalize().unwrap_or(p);
        assert!(p.starts_with(&m08), "refusing: {var}={} is outside {}", p.display(), m08.display());
    }
    assert!(std::env::var_os("HC_SOCKET").is_none() && std::env::var_os("HC_TERMINAL_ID").is_none());
    let hc = PathBuf::from(std::env::var("M08_DEVICE_DIR").expect("run inside m08-sandbox.sh exec")).join("bin/hc");
    let real = hc.canonicalize().unwrap();
    assert_eq!(real, repo.join(".tools/vendor-core-linux/0.1.22/herdr-core").canonicalize().unwrap(), "refusing a core other than the vendored 0.1.22");
    (hc, session)
}

async fn next_matching(ev: &mut rea_protocol::hc::EventStream, secs: u64, mut pred: impl FnMut(&Value) -> bool) -> Value {
    tokio::time::timeout(Duration::from_secs(secs), async {
        loop {
            match ev.next().await {
                Some(EventItem::Line(CoreLine::Event(p))) if pred(&p) => return p,
                Some(EventItem::Line(_)) => {}
                other => panic!("subscription ended: {other:?}"),
            }
        }
    })
    .await
    .expect("event within the deadline")
}

async fn read_screen(core: &Core, address: &str) -> String {
    let r = core.call("terminal.read", json!({"terminal": address, "lines": 40}), Duration::from_secs(10)).await.unwrap();
    r.get("text").and_then(Value::as_str).map(str::to_owned).unwrap_or_else(|| r.to_string())
}

#[tokio::test]
#[ignore = "needs a sandbox herdr-core 0.1.22 (run inside scripts/m08-sandbox.sh exec)"]
async fn hello_subscribe_doc_cas_attach_observe_against_a_real_core() {
    let (hc, session) = sandbox();
    // The guard refuses reserved sessions even with a real binary at hand.
    assert!(Core::connect(&hc, "herdr-rea", &ConnectOptions::CONNECTOR).await.is_err());
    assert!(Core::connect(&hc, "default", &ConnectOptions::CONNECTOR).await.is_err());
    assert!(Core::connect(&hc, "", &ConnectOptions::CONNECTOR).await.is_err());

    // hello
    let core: Arc<Core> = Core::connect(&hc, &session, &ConnectOptions::CONNECTOR).await.expect("connect");
    assert_eq!(core.hello["generation"], 1);
    assert_eq!(core.hello["version"], "0.1.22");
    assert!(rea_protocol::ids::is_core_id(core.core_id()), "core id {:?}", core.core_id());
    eprintln!("hello ok: version {} methods {}", core.hello["version"], core.hello["methods"].as_array().map_or(0, Vec::len));

    // subscribe (unfiltered): snapshot, then a doc event for rea.control
    let (_ch, mut events, snapshot) = core.subscribe(json!({})).await.expect("subscribe");
    assert!(snapshot.get("seq").and_then(Value::as_u64).is_some() && snapshot["terminals"].is_array());
    let start_seq = events.seq();

    // doc.set CAS on rea.control: write, stale write → conflict, lease transitions through CoreDoc
    let (v0, ver0) = core.doc_get(REA_CONTROL_DOC, None).await.unwrap();
    let parsed = ControlDoc::parse(&v0).expect("rea.control parses");
    let ver1 = core.doc_set(REA_CONTROL_DOC, None, ver0, &parsed.to_value()).await.unwrap();
    assert_eq!(ver1, ver0 + 1);
    let stale = core.doc_set(REA_CONTROL_DOC, None, ver0, &parsed.to_value()).await.unwrap_err();
    assert_eq!(error_kind(&stale), Some("conflict"), "{stale:#}");
    let doc_ev = next_matching(&mut events, 10, |p| p["type"] == "doc" && p["data"]["name"] == REA_CONTROL_DOC).await;
    assert_eq!(project_event(&doc_ev), CoreEvent::Doc { name: REA_CONTROL_DOC.into(), version: ver1 });
    assert!(events.seq() > start_seq);

    // a terminal to watch
    let run = core
        .call("terminal.run", json!({"argv": ["sh", "-c", "echo READY; while IFS= read -r l; do echo \"GOT:$l\"; done"], "keep": false, "size": {"cols": 80, "rows": 24},
            "labels": labels::start("op_01hzx4p0a8m3k6r9t2w5y7z1c8", "cl_01hzx4mmq2k7d9f3b8c6v5n4r2")}), Duration::from_secs(30))
        .await
        .expect("terminal.run");
    let address = run["address"].as_str().unwrap().to_owned();
    assert!(rea_protocol::ids::is_terminal_address(&address), "{address}");
    let created = next_matching(&mut events, 10, |p| p["type"] == "created" && p["terminal"] == address.as_str()).await;
    let CoreEvent::Terminal(ev) = project_event(&created) else { panic!("created not projected: {created}") };
    let facts: TerminalFacts = serde_json::from_value(ev.data).unwrap();
    assert_eq!(facts.labels.get(labels::REA_BY).map(String::as_str), Some("cl_01hzx4mmq2k7d9f3b8c6v5n4r2"));

    // OSC 7501 status: the core's status event has no status_ms or turn; terminal.get stamps them.
    let st = core
        .call("terminal.run", json!({"argv": ["sh", "-c", "sleep 1; printf '\\033]7501;state=blocked:kind=permission:app=x\\033\\\\'; sleep 30"], "keep": false, "size": {"cols": 80, "rows": 24}}), Duration::from_secs(30))
        .await
        .expect("terminal.run (status)");
    let st_addr = st["address"].as_str().unwrap().to_owned();
    let status = next_matching(&mut events, 15, |p| p["type"] == "status" && p["terminal"] == st_addr.as_str() && p["data"]["status"]["state"] == "blocked").await;
    assert!(status["data"].get("status_ms").is_none(), "0.1.22 status events carry no status_ms: {status}");
    let CoreEvent::Status(mut sev) = project_event(&status) else { panic!("status not projected for stamping: {status}") };
    assert!(sev.stamp(&core.get(&st_addr).await.unwrap()), "stamped from terminal.get");
    let sd = sev.status_data().unwrap();
    assert!(sd.status_ms.is_some() && sd.turn.is_some(), "{sd:?}");
    assert_eq!(sd.status.unwrap().state, "blocked");
    core.kill(&st_addr).await.expect("kill the status terminal");
    eprintln!("status ok: {st_addr} stamped status_ms {:?} turn {:?}", sd.status_ms, sd.turn);

    // lease: take through the CAS store, then read it back
    let mut store = CoreDoc { core: core.clone(), name: REA_CONTROL_DOC.into(), on: None };
    let holder = Holder::remote("cl_01hzx4mmq2k7d9f3b8c6v5n4r2", "5be1a0c2", None, "Sandbox browser");
    let addr = address.clone();
    let (_, epoch) = cas_update(&mut store, rea_protocol::limits::LEASE_CAS_ATTEMPTS, |v, _| {
        let d = ControlDoc::parse(v).map_err(|e| e.to_string())?;
        let g = lease::take(&d, &addr, holder.clone(), 1_764_000_000_000, |_| true).map_err(|e| e.to_string())?;
        Ok::<_, String>(CasStep::Write(g.doc.to_value(), g.epoch))
    })
    .await
    .expect("lease take");
    let (after, _) = core.doc_get(REA_CONTROL_DOC, None).await.unwrap();
    assert!(ControlDoc::parse(&after).unwrap().is_current(&address, "cl_01hzx4mmq2k7d9f3b8c6v5n4r2", epoch));

    // herdr-app: place the terminal through the CAS store, then rename the space
    let mut app = CoreDoc { core: core.clone(), name: HERDR_APP_DOC.into(), on: None };
    let ids = |p: &str, b: &str| format!("{p}{}", b.repeat(16));
    let place = Place::NewSpace { space_id: ids("sp", "e1"), name: "sandbox".into(), folder: "/tmp".into(), tab_id: ids("tb", "e2"), tab_name: "".into(), pane_id: ids("p", "e3") };
    let (_, placed) = edits::place_with_retries(&mut app, &place, &address).await.expect("place");
    assert_eq!(placed, Outcome::Applied);
    let rename: WorkspaceEdit = serde_json::from_value(json!({"op": "space.rename", "space_id": ids("sp", "e1"), "name": "renamed", "expect_name": "sandbox"})).unwrap();
    let mut terms = CoreTerminals { core: core.clone() };
    let done = edits::edit_with_retries(&mut app, &mut terms, &[rename]).await.expect("edit");
    assert!(done.applied.changed && done.after_failed.is_empty());
    let (layout, _) = core.doc_get(HERDR_APP_DOC, None).await.unwrap();
    herdr_app::validate(&layout).expect("the written layout validates");
    assert_eq!(herdr_app::locate_terminal(&layout, &address).map(|l| l.space_id), Some(ids("sp", "e1")));
    assert_eq!(herdr_app::spaces(&layout)[0]["name"], "renamed");
    core.label(&address, &labels::place(&ids("sp", "e1"), &ids("tb", "e2"))).await.unwrap();
    let labelled = next_matching(&mut events, 10, |p| p["type"] == "labels" && p["terminal"] == address.as_str()).await;
    let CoreEvent::Terminal(lev) = project_event(&labelled) else { panic!() };
    assert_eq!(lev.data["labels"]["herdr.space"], ids("sp", "e1"));

    // attach: a controller types, an observer's input is dropped, the observer gets RESIZE frames
    let mut ctl = core.attach(&address, 80, 24, AttachOpts { history: 200, ..Default::default() }).await.expect("controller attach");
    let mut obs = core.attach(&address, 50, 20, AttachOpts { observe: true, resize_notifications: true, history: 0, resumed: false }).await.expect("observer attach");
    assert_eq!(obs.result["resize_notifications"], true);
    assert_eq!(ctl.result["terminal"]["address"], address.as_str());
    let first_resize = tokio::time::timeout(Duration::from_secs(10), async {
        loop {
            match obs.stream.recv().await {
                Some(Stream::Resize { cols, rows }) => return (cols, rows),
                Some(Stream::Data(d)) => core.credit(obs.channel, d.len()).await,
                other => panic!("observer stream: {other:?}"),
            }
        }
    })
    .await
    .expect("a RESIZE frame for the observer");
    assert_eq!(first_resize, (80, 24), "the observer learns the real PTY size, not its own 50x20");
    core.input(obs.channel, b"OBSERVER\r").await;
    core.input(ctl.channel, b"CONTROLLER\r").await;
    let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
    let mut screen = String::new();
    while tokio::time::Instant::now() < deadline {
        while let Ok(item) = ctl.stream.try_recv() {
            if let Stream::Data(d) = item {
                core.credit(ctl.channel, d.len()).await;
            }
        }
        while let Ok(item) = obs.stream.try_recv() {
            if let Stream::Data(d) = item {
                core.credit(obs.channel, d.len()).await;
            }
        }
        screen = read_screen(&core, &address).await;
        if screen.contains("GOT:CONTROLLER") {
            break;
        }
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(screen.contains("GOT:CONTROLLER"), "controller input arrives: {screen}");
    assert!(!screen.contains("OBSERVER"), "observer input is dropped: {screen}");
    eprintln!("attach ok: observer resize {first_resize:?}, controller echoed, observer dropped");

    // release the lease, remove the space with Park first, then end the terminal and detach
    core.detach(obs.channel).await;
    core.detach(ctl.channel).await;
    let addr = address.clone();
    cas_update(&mut store, 5, |v, _| {
        let d = ControlDoc::parse(v).map_err(|e| e.to_string())?;
        match lease::release(&d, &addr, "cl_01hzx4mmq2k7d9f3b8c6v5n4r2", epoch).map_err(|e| e.to_string())? {
            Some(next) => Ok::<_, String>(CasStep::Write(next.to_value(), ())),
            None => Ok(CasStep::Done(())),
        }
    })
    .await
    .expect("release");
    core.keep(&address, true).await.expect("keep");
    let remove: WorkspaceEdit = serde_json::from_value(json!({"op": "space.remove", "space_id": ids("sp", "e1"), "terminals": "detach"})).unwrap();
    // The edit loop parks it: labels cleared before the write, keep=false after it.
    let done = edits::edit_with_retries(&mut app, &mut terms, &[remove]).await.expect("remove");
    assert!(done.after_failed.is_empty(), "{:?}", done.after_failed);
    let parked = core.get(&address).await.unwrap();
    assert!(labels::from_record(&parked).get(labels::SPACE).is_none_or(|s| s.is_empty()), "{parked}");
    assert_eq!(parked["keep"], false);
    let (gone, _) = core.doc_get(HERDR_APP_DOC, None).await.unwrap();
    assert!(herdr_app::locate_terminal(&gone, &address).is_none());
    core.kill(&address).await.expect("kill");
    let (cleared, _) = core.doc_get(REA_CONTROL_DOC, None).await.unwrap();
    assert!(ControlDoc::parse(&cleared).unwrap().entry(&address).is_none());
    eprintln!("cleanup ok: lease released, space removed, {address} ended");
}
