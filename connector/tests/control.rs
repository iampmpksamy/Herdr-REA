//! Control streams and the lease arbiter at the connector (M08 slice S10, contract
//! controller_lease): grants by the auto rule, takes, releases, desktop takes, in-place promotion
//! and demotion on the same stream id, input and resize gated on the current lease, fit=keep,
//! the spike obs-1 hand-over (a channel that lost control keeps sizing the PTY until someone else
//! does) and kept channels across a reload.

mod common;

use common::*;
use futures_util::SinkExt;
use rea_protocol::lease::ControlDoc;
use rea_protocol::wire_connector::{ClientRef, ConnectorMsg, HubMsg, LocalPolicy, ModeReason, StreamMode, StreamOpened, StreamRef, StreamResize, encode_data};
use serde_json::{Value, json};
use std::time::Duration;
use tokio_tungstenite::tungstenite::Message;

fn policy() -> LocalPolicy {
    let mut p = LocalPolicy::default();
    p.capabilities.control = true;
    p
}

fn browser(n: u8, label: &str) -> ClientRef {
    let id = rea_protocol::ids::encode_id(rea_protocol::ids::IdKind::Client, [n; 16]);
    ClientRef { client_id: id, session: "0011aabb".into(), device_id: None, label: label.into() }
}

fn open(stream_id: u32, want: &str, epoch: Option<u64>, resumed: bool) -> Value {
    json!({"stream_id": stream_id, "address": "t2", "cols": 120, "rows": 40, "want": want, "fit": "keep", "history": 100, "resumed": resumed, "epoch": epoch})
}

async fn opened(conn: &mut HubConn, id: u64) -> StreamOpened {
    let r = conn.res(id).await;
    assert!(r.ok, "{r:?}");
    serde_json::from_value(r.result.unwrap()).unwrap()
}

/// Every stream.mode message within `wait` (other messages skipped).
async fn modes(conn: &mut HubConn, wait: Duration) -> Vec<rea_protocol::wire_connector::StreamModeMsg> {
    let mut out = Vec::new();
    let end = tokio::time::Instant::now() + wait;
    while let Ok(Some(Ok(m))) = tokio::time::timeout(end.saturating_duration_since(tokio::time::Instant::now()), futures_util::StreamExt::next(&mut conn.ws)).await {
        if let Message::Text(t) = m
            && let Ok(ConnectorMsg::StreamMode(s)) = serde_json::from_str::<ConnectorMsg>(&t)
        {
            out.push(s);
        }
    }
    out
}

/// The reply to `id` and the stream.mode messages that came before it.
async fn res_and_modes(conn: &mut HubConn, id: u64) -> (rea_protocol::wire_connector::Response, Vec<rea_protocol::wire_connector::StreamModeMsg>) {
    let msgs = conn.until(10, |m| matches!(m, ConnectorMsg::Res(r) if r.id == id)).await;
    let mut modes = Vec::new();
    let mut res = None;
    for m in msgs {
        match m {
            ConnectorMsg::StreamMode(s) => modes.push(s),
            ConnectorMsg::Res(r) if r.id == id => res = Some(r),
            _ => {}
        }
    }
    (res.expect("the reply"), modes)
}

fn control_doc(env: &Env) -> ControlDoc {
    ControlDoc::parse(&env.core.doc("rea.control").0).unwrap()
}

fn attaches(env: &Env) -> Vec<Value> {
    env.core.calls().into_iter().filter(|(m, _)| m == "terminal.attach").map(|(_, p)| p).collect()
}

async fn input(conn: &mut HubConn, stream_id: u32, bytes: &[u8]) {
    conn.ws.send(Message::Binary(encode_data(stream_id, bytes).unwrap().into())).await.unwrap();
}

async fn settle() {
    tokio::time::sleep(Duration::from_millis(300)).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_control_stream_types_resizes_and_a_take_demotes_it_in_place() {
    let mut env = start(policy(), "ctl-take").await;
    env.core.add_terminal("t2", json!({}));
    let (mut conn, hello, _) = env.online().await;
    assert!(hello.desktop_lease_support);
    let (a, b) = (browser(0xa1, "Firefox A"), browser(0xb2, "Phone B"));

    // Not in the desktop's layout (no herdr-app at all): the auto rule grants it.
    conn.request_as(a.clone(), 1, "stream.open", open(7, "control", None, false), None, now()).await;
    let o = opened(&mut conn, 1).await;
    assert_eq!((o.mode, o.holder.as_ref().map(|h| h.label.as_str())), (StreamMode::Control, Some("Firefox A")));
    let ea = o.epoch.expect("a grant has an epoch");
    let doc = control_doc(&env);
    assert_eq!(doc.entry("t2").map(|e| (e.holder.client.as_str(), e.epoch)), Some((a.client_id.as_str(), ea)), "written to rea.control");
    // fit=keep: attached without observe at the PTY's own size (80x24), not the browser's 120x40.
    assert_eq!(attaches(&env)[0], json!({"terminal": "t2", "cols": 80, "rows": 24, "history": 100, "observe": false, "resumed": false, "resize_notifications": true}));

    // Its input and resize reach the core (channel 100), in order.
    input(&mut conn, 7, b"echo one\r").await;
    input(&mut conn, 7, b"echo two\r").await;
    conn.send(&HubMsg::StreamResize(StreamResize { stream_id: 7, cols: 100, rows: 30 })).await;
    settle().await;
    assert_eq!(*env.core.inputs.lock().unwrap(), vec![(100, b"echo one\r".to_vec()), (100, b"echo two\r".to_vec())]);
    assert_eq!(*env.core.resizes.lock().unwrap(), vec![(100, 100, 30)]);

    // A second browser watches: its input never reaches the core.
    conn.request_as(b.clone(), 2, "stream.open", open(8, "control", None, false), None, now()).await;
    let ob = opened(&mut conn, 2).await;
    assert_eq!((ob.mode, ob.epoch, ob.holder.map(|h| h.label)), (StreamMode::Observe, Some(ea), Some("Firefox A".to_owned())), "held by A: B observes");
    assert_eq!(attaches(&env)[1]["observe"], json!(true));
    input(&mut conn, 8, b"rm -rf ~\r").await;
    conn.send(&HubMsg::StreamResize(StreamResize { stream_id: 8, cols: 50, rows: 20 })).await;
    settle().await;
    assert_eq!(env.core.inputs.lock().unwrap().len(), 2, "observer input dropped");
    assert_eq!(env.core.resizes.lock().unwrap().len(), 1, "observer resize dropped");

    // B takes: a new epoch; B's stream is re-attached without observe first, then A's demoted.
    let op = op_id();
    conn.request_as(b.clone(), 3, "lease.take", json!({"address": "t2"}), Some(&op), now()).await;
    let (r, mut seen) = res_and_modes(&mut conn, 3).await;
    let eb = r.result.as_ref().and_then(|v| v["epoch"].as_u64()).expect("taken");
    assert!(eb > ea, "epochs only increase");
    seen.extend(modes(&mut conn, Duration::from_millis(800)).await);
    let to_a: Vec<_> = seen.iter().filter(|m| m.stream_id == 7).collect();
    let to_b: Vec<_> = seen.iter().filter(|m| m.stream_id == 8).collect();
    assert!(to_a.iter().any(|m| m.mode == StreamMode::Observe && m.reason == ModeReason::Taken && m.epoch == Some(eb) && m.holder.as_ref().map(|h| h.label.as_str()) == Some("Phone B")), "{seen:?}");
    assert!(to_b.iter().any(|m| m.mode == StreamMode::Control && m.reason == ModeReason::Granted && m.epoch == Some(eb)), "{seen:?}");
    let att = attaches(&env);
    let promote = att.iter().position(|p| p["observe"] == json!(false) && p["resumed"] == json!(true)).expect("B promoted in place");
    let demote = att.iter().position(|p| p["observe"] == json!(true) && p["resumed"] == json!(true)).expect("A demoted in place");
    assert!(promote < demote, "the new controller attaches first (spike obs-1): {att:?}");
    assert_eq!((att[promote]["history"].clone(), att[demote]["history"].clone()), (json!(0), json!(0)));
    assert_eq!(att[promote]["cols"], json!(80), "fit=keep: the PTY's size");
    assert!(env.core.detached.lock().unwrap().contains(&100), "A's controlling channel is gone");

    // Now only B types (on its new channel); A's input is dropped.
    let before = env.core.inputs.lock().unwrap().len();
    input(&mut conn, 7, b"stale\r").await;
    input(&mut conn, 8, b"fresh\r").await;
    settle().await;
    let inputs = env.core.inputs.lock().unwrap().clone();
    assert_eq!(inputs.len(), before + 1);
    assert_eq!(inputs.last().unwrap().1, b"fresh\r");
    assert_ne!(inputs.last().unwrap().0, 100);
    assert!(env.audit().iter().any(|l| l["kind"] == "lease_taken" && l["client_id"] == b.client_id.as_str()));

    // B releases: control goes back to the desktop (no entry).
    conn.request_as(a.clone(), 4, "lease.release", json!({"address": "t2", "epoch": eb}), None, now()).await;
    assert_eq!(conn.res(4).await.error.map(|e| e.code.as_str().to_owned()), Some("not_holder".into()), "only the holder releases");
    conn.request_as(b.clone(), 5, "lease.release", json!({"address": "t2", "epoch": eb}), None, now()).await;
    let (r, mut seen) = res_and_modes(&mut conn, 5).await;
    assert!(r.ok);
    seen.extend(modes(&mut conn, Duration::from_millis(400)).await);
    assert!(seen.iter().any(|m| m.stream_id == 8 && m.mode == StreamMode::Observe && m.reason == ModeReason::Released), "{seen:?}");
    assert!(control_doc(&env).entry("t2").is_none());
    env.stop().await;
}

/// A desktop "Take control" (it removes the entry) demotes the remote stream at once (input
/// refused, `local_take`); its channel keeps sizing the PTY until the desktop has re-attached.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_desktop_take_demotes_the_web_at_once_and_hands_the_pty_back_after_the_wait() {
    let mut env = start(policy(), "ctl-desk").await;
    env.core.add_terminal("t2", json!({}));
    let (mut conn, _, _) = env.online().await;
    let a = browser(0xa1, "Firefox A");
    conn.request_as(a.clone(), 1, "stream.open", open(7, "control", None, false), None, now()).await;
    let o = opened(&mut conn, 1).await;
    assert_eq!(o.mode, StreamMode::Control);
    // The desktop's CAS removes the entry; the core tells every subscriber.
    let mut doc = control_doc(&env);
    doc.terminals.remove("t2");
    env.core.set_doc("rea.control", doc.to_value());
    let version = env.core.doc("rea.control").1;
    env.core.event(json!({"type": "doc", "seq": 50, "data": {"name": "rea.control", "version": version}}));
    let seen = modes(&mut conn, Duration::from_millis(500)).await;
    assert!(seen.iter().any(|m| m.stream_id == 7 && m.mode == StreamMode::Observe && m.reason == ModeReason::LocalTake && m.holder.is_none()), "{seen:?}");
    input(&mut conn, 7, b"late\r").await;
    settle().await;
    assert!(env.core.inputs.lock().unwrap().is_empty(), "refused from the moment it lost control");
    assert_eq!(attaches(&env).len(), 1, "the channel still sizes the PTY (the desktop re-attaches first)");
    tokio::time::sleep(Duration::from_millis(herdr_rea_connector::leases::HANDBACK_MS + 300)).await;
    let att = attaches(&env);
    assert_eq!(att.len(), 2);
    assert_eq!((att[1]["observe"].clone(), att[1]["resumed"].clone(), att[1]["history"].clone()), (json!(true), json!(true), json!(0)), "then re-attached as an observer");
    assert!(env.core.detached.lock().unwrap().contains(&100));
    env.stop().await;
}

/// The auto rule on a desktop core: a terminal the desktop shows is watched (no write); one it
/// does not show is granted; an explicit take always writes.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_auto_rule_watches_terminals_the_desktop_shows() {
    let mut env = start(policy(), "ctl-auto").await;
    env.core.add_terminal("t2", json!({}));
    env.core.set_doc("herdr-app", json!({"v": 1, "spaces": [{"id": "sp1", "name": "Work", "folder": "", "tabs": [{"id": "tb1", "name": "", "root": {"id": "tb1", "type": "row", "children": [{"id": "p1", "type": "block", "content": {"terminal": "t2"}}]}}]}]}));
    let (mut conn, _, _) = env.online().await;
    let a = browser(0xa1, "Firefox A");
    conn.request_as(a.clone(), 1, "stream.open", open(7, "control", None, false), None, now()).await;
    let o = opened(&mut conn, 1).await;
    assert_eq!((o.mode, o.epoch, o.holder), (StreamMode::Observe, None, None), "the desktop controls what it shows");
    assert!(env.core.doc("rea.control").0.is_null(), "nothing written");
    // An explicit take, then the stream (mode=take as the Hub relays it: lease.take, then
    // stream.open with that epoch): control with no second write.
    let op = op_id();
    conn.request_as(a.clone(), 2, "lease.take", json!({"address": "t2"}), Some(&op), now()).await;
    let e = conn.res(2).await.result.unwrap()["epoch"].as_u64().unwrap();
    let v = env.core.doc("rea.control").1;
    conn.request_as(a.clone(), 3, "stream.open", open(9, "control", Some(e), false), None, now()).await;
    let o = opened(&mut conn, 3).await;
    assert_eq!((o.mode, o.epoch), (StreamMode::Control, Some(e)));
    assert_eq!(env.core.doc("rea.control").1, v, "no write for the taken epoch");
    // A third client's take with a stale epoch on open is not control.
    let c = browser(0xc3, "Tablet C");
    conn.request_as(c, 4, "stream.open", open(10, "control", Some(e), false), None, now()).await;
    assert_eq!(opened(&mut conn, 4).await.mode, StreamMode::Observe, "another client's epoch grants nothing");
    env.stop().await;
}

/// A reload (the browser's socket closes, it comes back with resumed=1 and its epoch within 30 s):
/// the lease is kept with no write, and the PTY keeps the holder's size meanwhile (its channel is
/// kept by the arbiter and detached only once the new one attached).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_reload_keeps_the_lease_and_the_pty_size_until_the_holder_is_back() {
    let mut env = start(policy(), "ctl-reload").await;
    env.core.add_terminal("t2", json!({}));
    let (mut conn, _, _) = env.online().await;
    let a = browser(0xa1, "Firefox A");
    conn.request_as(a.clone(), 1, "stream.open", open(7, "control", None, false), None, now()).await;
    let e = opened(&mut conn, 1).await.epoch.unwrap();
    let v = env.core.doc("rea.control").1;
    conn.send(&HubMsg::StreamClose(StreamRef { stream_id: 7 })).await;
    settle().await;
    assert!(!env.core.detached.lock().unwrap().contains(&100), "kept: the PTY does not reflow to the headless size");
    assert!(env.audit().iter().any(|l| l["kind"] == "lease_kept"));
    conn.request_as(a.clone(), 2, "stream.open", open(8, "control", Some(e), true), None, now()).await;
    let o = opened(&mut conn, 2).await;
    assert_eq!((o.mode, o.epoch), (StreamMode::Control, Some(e)), "resumed with the current epoch");
    assert_eq!(env.core.doc("rea.control").1, v, "no write");
    tokio::time::sleep(Duration::from_millis(herdr_rea_connector::leases::TICK_MS * 3)).await;
    assert!(env.core.detached.lock().unwrap().contains(&100), "the kept channel goes once the new one is attached");
    // Another client resuming with that epoch observes.
    conn.request_as(browser(0xb2, "B"), 3, "stream.open", open(9, "control", Some(e), true), None, now()).await;
    assert_eq!(opened(&mut conn, 3).await.mode, StreamMode::Observe);
    env.stop().await;
}

/// The take race through the connector: two browsers take the same terminal at once, 20 rounds;
/// both takes write (serialized), each round ends with exactly one holder (the last writer), its
/// stream in control and the other's observing, epochs strictly increasing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn concurrent_takes_leave_exactly_one_holder_each_round() {
    let mut env = start(policy(), "ctl-race").await;
    env.core.add_terminal("t2", json!({}));
    env.core.set_doc("herdr-app", json!({"v": 1, "spaces": [{"id": "sp1", "name": "Work", "folder": "", "tabs": [{"id": "tb1", "name": "", "root": {"id": "tb1", "type": "row", "children": [{"id": "p1", "type": "block", "content": {"terminal": "t2"}}]}}]}]}));
    let (mut conn, _, _) = env.online().await;
    let (a, b) = (browser(0xa1, "A"), browser(0xb2, "B"));
    conn.request_as(a.clone(), 1, "stream.open", open(7, "observe", None, false), None, now()).await;
    opened(&mut conn, 1).await;
    conn.request_as(b.clone(), 2, "stream.open", open(8, "observe", None, false), None, now()).await;
    opened(&mut conn, 2).await;
    let mut mode = std::collections::HashMap::from([(7u32, StreamMode::Observe), (8u32, StreamMode::Observe)]);
    let mut last = 0u64;
    for round in 0..20u64 {
        let (oa, ob) = (op_id(), op_id());
        let id = 100 + round * 2;
        conn.request_as(a.clone(), id, "lease.take", json!({"address": "t2"}), Some(&oa), now()).await;
        conn.request_as(b.clone(), id + 1, "lease.take", json!({"address": "t2"}), Some(&ob), now()).await;
        let mut epochs = Vec::new();
        let mut got = 0;
        while got < 2 {
            let Some(m) = conn.recv(5).await else { break };
            match m {
                ConnectorMsg::Res(r) if r.id == id || r.id == id + 1 => {
                    assert!(r.ok, "{r:?}");
                    epochs.push(r.result.unwrap()["epoch"].as_u64().unwrap());
                    got += 1;
                }
                ConnectorMsg::StreamMode(s) => {
                    mode.insert(s.stream_id, s.mode);
                }
                _ => {}
            }
        }
        assert_eq!(epochs.len(), 2, "both takes wrote");
        assert!(epochs.iter().all(|e| *e > last), "round {round}: {epochs:?} after {last}");
        last = *epochs.iter().max().unwrap();
        for s in modes(&mut conn, Duration::from_millis(400)).await {
            mode.insert(s.stream_id, s.mode);
        }
        let doc = control_doc(&env);
        let holder = doc.entry("t2").unwrap();
        assert_eq!(holder.epoch, last, "the last writer holds it");
        let (hs, other) = if holder.holder.client == a.client_id { (7, 8) } else { (8, 7) };
        assert_eq!((mode[&hs], mode[&other]), (StreamMode::Control, StreamMode::Observe), "round {round}: exactly one controlling stream");
    }
    env.stop().await;
}

/// Spike obs-1: a stream that just lost control (a release, back to the desktop) and is closed
/// during the hand-back keeps sizing the PTY until the hand-back wait passed, then is detached.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_stream_closed_during_its_hand_back_keeps_the_pty_until_the_wait_passed() {
    let mut env = start(policy(), "ctl-handback").await;
    env.core.add_terminal("t2", json!({}));
    let (mut conn, _, _) = env.online().await;
    let a = browser(0xa1, "Firefox A");
    conn.request_as(a.clone(), 1, "stream.open", open(7, "control", None, false), None, now()).await;
    let e = opened(&mut conn, 1).await.epoch.unwrap();
    conn.request_as(a.clone(), 2, "lease.release", json!({"address": "t2", "epoch": e}), None, now()).await;
    assert!(res_and_modes(&mut conn, 2).await.0.ok);
    conn.send(&HubMsg::StreamClose(StreamRef { stream_id: 7 })).await;
    settle().await;
    assert!(!env.core.detached.lock().unwrap().contains(&100), "still sizing the PTY during the hand-back");
    tokio::time::sleep(Duration::from_millis(herdr_rea_connector::leases::HANDBACK_MS + 500)).await;
    assert!(env.core.detached.lock().unwrap().contains(&100), "detached after the hand-back");
    assert!(env.audit().iter().any(|l| l["kind"] == "lease_kept" && l["result"] == "handback"));
    env.stop().await;
}

/// Channels attached without observe that are still attached (the fake numbers channels 100 + n
/// in attach order).
fn live_controllers(env: &Env) -> usize {
    let detached = env.core.detached.lock().unwrap().clone();
    attaches(env).iter().enumerate().filter(|(_, p)| p["observe"] == json!(false)).filter(|(i, _)| !detached.contains(&(100 + *i as u32))).count()
}

/// Review S10 (high): turning capability `control` off refuses input and resize at once, whatever
/// the lease document still says, demotes the control stream in place, and the clear of
/// `rea.control` is retried until it lands (here the first try meets CAS conflicts until it is
/// exhausted).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn control_off_refuses_input_at_once_and_the_clear_is_retried() {
    let mut env = start(policy(), "ctl-off").await;
    env.core.add_terminal("t2", json!({}));
    let (mut conn, _, _) = env.online().await;
    let a = browser(0xa1, "Firefox A");
    conn.request_as(a.clone(), 1, "stream.open", open(7, "control", None, false), None, now()).await;
    let o = opened(&mut conn, 1).await;
    assert_eq!(o.mode, StreamMode::Control);
    input(&mut conn, 7, b"before\r").await;
    settle().await;
    assert_eq!(env.core.inputs.lock().unwrap().len(), 1);

    // Every write of rea.control conflicts for one whole CAS round: the first clear fails.
    env.core.race_control_sets.store(rea_protocol::limits::LEASE_CAS_ATTEMPTS as u32, std::sync::atomic::Ordering::SeqCst);
    let mut off = policy();
    off.capabilities.control = false;
    herdr_rea_connector::policy::save(&env.home, &off).unwrap();
    env.ctl.send(herdr_rea_connector::link::Control::Policy(Box::new(off))).await.unwrap();
    let mut seen: Vec<_> = conn
        .until(5, |m| matches!(m, ConnectorMsg::PolicyChanged(_)))
        .await
        .into_iter()
        .filter_map(|m| if let ConnectorMsg::StreamMode(s) = m { Some(s) } else { None })
        .collect();
    // Input and resize sent right after the policy change never reach the core (the clear has
    // not landed: the document still names this stream's client).
    assert!(control_doc(&env).entry("t2").is_some());
    input(&mut conn, 7, b"after\r").await;
    conn.send(&HubMsg::StreamResize(StreamResize { stream_id: 7, cols: 90, rows: 30 })).await;
    seen.extend(modes(&mut conn, Duration::from_millis(500)).await);
    assert_eq!(env.core.inputs.lock().unwrap().len(), 1, "refused from the policy change on");
    assert!(env.core.resizes.lock().unwrap().is_empty(), "resize refused too");
    assert!(seen.iter().any(|m| m.stream_id == 7 && m.mode == StreamMode::Observe && m.reason == ModeReason::Released), "demoted in place: {seen:?}");

    // The clear lands on a later try (the ticker retries it).
    let deadline = tokio::time::Instant::now() + Duration::from_secs(6);
    while control_doc(&env).entry("t2").is_some() && tokio::time::Instant::now() < deadline {
        tokio::time::sleep(Duration::from_millis(100)).await;
    }
    assert!(control_doc(&env).entry("t2").is_none(), "rea.control cleared after the conflicts");
    assert_eq!(env.core.race_control_sets.load(std::sync::atomic::Ordering::SeqCst), 0, "the first clear met every conflict");
    assert!(env.audit().iter().any(|l| l["kind"] == "lease_cleared" && l["result"] == "control_off"));
    input(&mut conn, 7, b"later\r").await;
    settle().await;
    assert_eq!(env.core.inputs.lock().unwrap().len(), 1, "still refused");
    // The channel was handed back to the desktop (re-attached as an observer).
    tokio::time::sleep(Duration::from_millis(herdr_rea_connector::leases::HANDBACK_MS)).await;
    assert_eq!(live_controllers(&env), 0, "{:?}", attaches(&env));
    env.stop().await;
}

/// Review S10: a client's observe stream promoted after its take, and a second socket of the same
/// client opening with the taken epoch: only one controller is left (the older one is demoted in
/// place), and only it takes input.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_second_controller_of_the_same_client_demotes_the_first() {
    let mut env = start(policy(), "ctl-twin").await;
    env.core.add_terminal("t2", json!({}));
    env.core.set_doc("herdr-app", json!({"v": 1, "spaces": [{"id": "sp1", "name": "Work", "folder": "", "tabs": [{"id": "tb1", "name": "", "root": {"id": "tb1", "type": "row", "children": [{"id": "p1", "type": "block", "content": {"terminal": "t2"}}]}}]}]}));
    let (mut conn, _, _) = env.online().await;
    let a = browser(0xa1, "Firefox A");
    conn.request_as(a.clone(), 1, "stream.open", open(7, "control", None, false), None, now()).await;
    assert_eq!(opened(&mut conn, 1).await.mode, StreamMode::Observe, "the desktop shows it");
    let op = op_id();
    conn.request_as(a.clone(), 2, "lease.take", json!({"address": "t2"}), Some(&op), now()).await;
    let (r, mut seen) = res_and_modes(&mut conn, 2).await;
    let e = r.result.unwrap()["epoch"].as_u64().unwrap();
    seen.extend(modes(&mut conn, Duration::from_millis(400)).await);
    assert!(seen.iter().any(|m| m.stream_id == 7 && m.mode == StreamMode::Control && m.reason == ModeReason::Granted), "promoted: {seen:?}");
    // The Hub's mode=take socket opens with the taken epoch.
    conn.request_as(a.clone(), 3, "stream.open", open(9, "control", Some(e), false), None, now()).await;
    let (r, mut seen) = res_and_modes(&mut conn, 3).await;
    assert!(r.ok);
    seen.extend(modes(&mut conn, Duration::from_millis(600)).await);
    assert!(seen.iter().any(|m| m.stream_id == 7 && m.mode == StreamMode::Observe), "the older one demoted: {seen:?}");
    assert_eq!(live_controllers(&env), 1, "one non-observe channel: {:?}", attaches(&env));
    let before = env.core.inputs.lock().unwrap().len();
    input(&mut conn, 7, b"old\r").await;
    input(&mut conn, 9, b"new\r").await;
    settle().await;
    let inputs = env.core.inputs.lock().unwrap().clone();
    assert_eq!(inputs.len(), before + 1);
    assert_eq!(inputs.last().unwrap().1, b"new\r");
    // Closing the demoted one keeps nothing; the controller still holds.
    conn.send(&HubMsg::StreamClose(StreamRef { stream_id: 7 })).await;
    settle().await;
    assert_eq!(live_controllers(&env), 1);
    env.stop().await;
}
