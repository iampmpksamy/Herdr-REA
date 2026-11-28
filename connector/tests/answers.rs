//! Needs You answers at the connector (M08 slice S11; contract connector_protocol `agent.answer`,
//! decision 18 / ADR-18, threat TM-24): verified adapters only (none in release builds; the fake
//! agent's under the cargo feature `test-adapters`), bound to the blocked prompt's (turn,
//! status_ms), only from the current lease holder on its own control stream, written once, never
//! queued, never an "Always".

mod common;

use common::*;
use rea_protocol::wire_connector::{ClientRef, LocalPolicy, StreamMode, StreamOpened};
use serde_json::{Value, json};
#[cfg(feature = "test-adapters")]
use {
    herdr_rea_connector::answers::KEY_MARGIN,
    herdr_rea_connector::link::Control,
    rea_protocol::limits::TIMEOUT_DOC_MS,
    rea_protocol::wire_connector::ConnectorMsg,
    std::time::{Duration, Instant},
};

fn policy(answers: bool) -> LocalPolicy {
    let mut p = LocalPolicy::default();
    p.capabilities.control = true;
    p.capabilities.agent_answer = answers;
    p
}

fn browser(n: u8, label: &str) -> ClientRef {
    let id = rea_protocol::ids::encode_id(rea_protocol::ids::IdKind::Client, [n; 16]);
    ClientRef { client_id: id, session: "0011aabb".into(), device_id: None, label: label.into() }
}

/// `t2` blocked on a prompt of `app` at (turn 3, `status_ms`).
fn blocked(env: &Env, app: &str, kind: &str, status_ms: u64) {
    env.core.add_terminal("t2", json!({}));
    let mut s = env.core.state.lock().unwrap();
    let t = s.terminals.get_mut("t2").unwrap();
    t["status"] = json!({"state": "blocked", "kind": kind, "app": app, "msg": null, "title": null});
    t["status_ms"] = json!(status_ms);
    t["turn"] = json!(3);
}

fn answer(address: &str, status_ms: u64, epoch: u64, stream_id: u32, action: &str) -> Value {
    json!({"address": address, "turn": 3, "status_ms": status_ms, "action": action, "epoch": epoch, "stream_id": stream_id})
}

async fn open_control(conn: &mut HubConn, who: &ClientRef, id: u64, stream_id: u32) -> StreamOpened {
    let p = json!({"stream_id": stream_id, "address": "t2", "cols": 80, "rows": 24, "want": "control", "fit": "keep", "history": 0, "resumed": false, "epoch": null});
    conn.request_as(who.clone(), id, "stream.open", p, None, now()).await;
    let r = conn.res(id).await;
    assert!(r.ok, "{r:?}");
    serde_json::from_value(r.result.unwrap()).unwrap()
}

fn code(r: &rea_protocol::wire_connector::Response) -> Option<String> {
    r.error.as_ref().map(|e| e.code.as_str().to_owned())
}

fn inputs(env: &Env) -> Vec<(u32, Vec<u8>)> {
    env.core.inputs.lock().unwrap().clone()
}

/// Release builds (no `test-adapters`): the hello lists no adapter and every answer is refused
/// (`capability_disabled`) with nothing written, even from the holder on its control stream.
#[cfg(not(feature = "test-adapters"))]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn release_builds_answer_nothing() {
    let mut env = start(policy(true), "ans-release").await;
    blocked(&env, "rea-fake-agent", "permission", 1_795_100_000_001);
    let (mut conn, hello, _) = env.online().await;
    assert!(hello.adapters.is_empty(), "the registry ships empty");
    let a = browser(0xa1, "Firefox A");
    let o = open_control(&mut conn, &a, 1, 7).await;
    assert_eq!(o.mode, StreamMode::Control);
    conn.request_as(a, 2, "agent.answer", answer("t2", 1_795_100_000_001, o.epoch.unwrap(), 7, "approve"), Some(&op_id()), now()).await;
    assert_eq!(code(&conn.res(2).await).as_deref(), Some("capability_disabled"));
    assert!(inputs(&env).is_empty());
    assert!(env.audit().iter().any(|l| l["kind"] == "answer_refused" && l["result"] == "capability_disabled"));
    env.stop().await;
}

/// With the fake agent's adapter: the holder's answer is written once as its key on its own
/// control channel; a second answer to the same prompt (another op_id), an old prompt, another
/// client, another stream, another epoch, an old issued_at, another agent and "always" write
/// nothing; a replay of the op_id gets the first reply.
#[cfg(feature = "test-adapters")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn the_holder_answers_once_on_its_own_stream() {
    let mut env = start(policy(true), "ans-once").await;
    let ms = 1_795_100_000_101;
    blocked(&env, "rea-fake-agent", "permission", ms);
    let (mut conn, hello, _) = env.online().await;
    assert_eq!(serde_json::to_value(&hello.adapters).unwrap(), json!([{"app": "rea-fake-agent", "versions": "*", "kinds": ["permission", "question"]}]));
    let (a, b) = (browser(0xa1, "Firefox A"), browser(0xb2, "Phone B"));
    let oa = open_control(&mut conn, &a, 1, 7).await;
    let ea = oa.epoch.unwrap();
    let ob = open_control(&mut conn, &b, 2, 8).await;
    assert_eq!(ob.mode, StreamMode::Observe, "A holds it");

    // Not the holder: B (on its own observing stream), A on B's stream, A with another epoch.
    let mut id = 10;
    for (who, p) in [(&b, answer("t2", ms, ea, 8, "approve")), (&a, answer("t2", ms, ea, 8, "approve")), (&a, answer("t2", ms, ea + 1, 7, "approve")), (&a, answer("t2", ms, ea, 99, "approve"))] {
        id += 1;
        conn.request_as(who.clone(), id, "agent.answer", p, Some(&op_id()), now()).await;
        assert_eq!(code(&conn.res(id).await).as_deref(), Some("not_holder"), "request {id}");
    }
    // An old prompt, an old issued_at, an "always".
    conn.request_as(a.clone(), 20, "agent.answer", answer("t2", ms - 1, ea, 7, "approve"), Some(&op_id()), now()).await;
    assert_eq!(code(&conn.res(20).await).as_deref(), Some("stale_prompt"));
    conn.request_as(a.clone(), 21, "agent.answer", answer("t2", ms, ea, 7, "approve"), Some(&op_id()), now() - 20_000).await;
    assert_eq!(code(&conn.res(21).await).as_deref(), Some("expired"));
    conn.request_as(a.clone(), 22, "agent.answer", answer("t2", ms, ea, 7, "always"), Some(&op_id()), now()).await;
    assert_eq!(code(&conn.res(22).await).as_deref(), Some("invalid"));
    conn.request_as(a.clone(), 23, "agent.answer", answer("t2", ms, ea, 7, "approve"), None, now()).await;
    assert_eq!(code(&conn.res(23).await).as_deref(), Some("invalid"), "an answer needs an op_id");
    assert!(inputs(&env).is_empty(), "nothing written by a refusal");

    // The holder on its own stream: one `y`, on its channel.
    let op = op_id();
    conn.request_as(a.clone(), 30, "agent.answer", answer("t2", ms, ea, 7, "approve"), Some(&op), now()).await;
    let r = conn.res(30).await;
    assert!(r.ok, "{r:?}");
    assert_eq!(r.result, Some(json!({"sent": true})));
    assert_eq!(inputs(&env), vec![(100, b"y".to_vec())]);
    // The same op_id again: the first reply, nothing written.
    conn.request_as(a.clone(), 31, "agent.answer", answer("t2", ms, ea, 7, "approve"), Some(&op), now()).await;
    let r = conn.res(31).await;
    assert_eq!(code(&r).as_deref(), Some("duplicate"));
    assert_eq!(r.error.and_then(|e| e.original).map(|o| o["ok"].clone()), Some(json!(true)));
    // Another op_id for the same prompt (a double click, another tab): answered already.
    conn.request_as(a.clone(), 32, "agent.answer", answer("t2", ms, ea, 7, "deny"), Some(&op_id()), now()).await;
    assert_eq!(code(&conn.res(32).await).as_deref(), Some("stale_prompt"));
    assert_eq!(inputs(&env).len(), 1, "delivered once");

    // The agent asks again (a new status_ms): deny is `n`.
    {
        let mut s = env.core.state.lock().unwrap();
        s.terminals.get_mut("t2").unwrap()["status_ms"] = json!(ms + 50);
    }
    conn.request_as(a.clone(), 40, "agent.answer", answer("t2", ms + 50, ea, 7, "deny"), Some(&op_id()), now()).await;
    assert!(conn.res(40).await.ok);
    assert_eq!(inputs(&env), vec![(100, b"y".to_vec()), (100, b"n".to_vec())]);

    // Another agent (no verified adapter) and a kind the adapter does not answer.
    {
        let mut s = env.core.state.lock().unwrap();
        let t = s.terminals.get_mut("t2").unwrap();
        t["status_ms"] = json!(ms + 60);
        t["status"]["app"] = json!("claude");
    }
    conn.request_as(a.clone(), 41, "agent.answer", answer("t2", ms + 60, ea, 7, "approve"), Some(&op_id()), now()).await;
    assert_eq!(code(&conn.res(41).await).as_deref(), Some("capability_disabled"));
    {
        let mut s = env.core.state.lock().unwrap();
        let t = s.terminals.get_mut("t2").unwrap();
        t["status_ms"] = json!(ms + 70);
        t["status"]["app"] = json!("rea-fake-agent");
        t["status"]["kind"] = json!("auth");
    }
    conn.request_as(a.clone(), 42, "agent.answer", answer("t2", ms + 70, ea, 7, "approve"), Some(&op_id()), now()).await;
    assert_eq!(code(&conn.res(42).await).as_deref(), Some("capability_disabled"));
    // Not blocked any more (the agent works again).
    {
        let mut s = env.core.state.lock().unwrap();
        let t = s.terminals.get_mut("t2").unwrap();
        t["status"] = json!({"state": "working", "kind": null, "app": "rea-fake-agent", "msg": null, "title": null});
    }
    conn.request_as(a.clone(), 43, "agent.answer", answer("t2", ms + 70, ea, 7, "approve"), Some(&op_id()), now()).await;
    assert_eq!(code(&conn.res(43).await).as_deref(), Some("stale_prompt"));
    assert_eq!(inputs(&env).len(), 2);
    let audit = env.audit();
    assert_eq!(audit.iter().filter(|l| l["kind"] == "answer_sent").count(), 2, "{audit:?}");
    env.stop().await;
}

/// The policy decides first: without `agent_answer` (or `control`) nothing reaches the core.
#[cfg(feature = "test-adapters")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn answers_off_in_the_policy_are_refused_before_the_core() {
    let mut env = start(policy(false), "ans-off").await;
    let ms = 1_795_100_000_201;
    blocked(&env, "rea-fake-agent", "permission", ms);
    let (mut conn, _, _) = env.online().await;
    let a = browser(0xa1, "Firefox A");
    let o = open_control(&mut conn, &a, 1, 7).await;
    let n = env.core.call_count();
    conn.request_as(a, 2, "agent.answer", answer("t2", ms, o.epoch.unwrap(), 7, "approve"), Some(&op_id()), now()).await;
    assert_eq!(code(&conn.res(2).await).as_deref(), Some("capability_disabled"));
    assert!(env.core.methods_since(n).iter().all(|m| m != "terminal.get"), "refused at the gate");
    assert!(inputs(&env).is_empty());
    env.stop().await;
}

/// Review S11: "answered once" outlives the connector. A prompt the holder answered is refused
/// (`stale_prompt`, nothing written) after the connector restarts while the agent still waits on
/// that same prompt, whatever op_id and stream ask; the record is `connector/answered.json`
/// (0600), written before the key.
#[cfg(feature = "test-adapters")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_prompt_answered_before_a_restart_is_not_answered_again() {
    let mut env = start(policy(true), "ans-restart").await;
    let ms = 1_795_100_000_301;
    blocked(&env, "rea-fake-agent", "permission", ms);
    let (mut conn, _, _) = env.online().await;
    let a = browser(0xa1, "Firefox A");
    let o = open_control(&mut conn, &a, 1, 7).await;
    conn.request_as(a.clone(), 2, "agent.answer", answer("t2", ms, o.epoch.unwrap(), 7, "approve"), Some(&op_id()), now()).await;
    assert!(conn.res(2).await.ok);
    assert_eq!(inputs(&env).len(), 1);
    let kept: Value = serde_json::from_slice(&std::fs::read(env.home.answered_json()).unwrap()).unwrap();
    assert_eq!(kept, json!([{"core": CORE_ID, "address": "t2", "turn": 3, "status_ms": ms}]));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(std::fs::metadata(env.home.answered_json()).unwrap().permissions().mode() & 0o777, 0o600);
    }
    env.restart().await;
    drop(conn);
    let (mut conn, _, _) = env.online().await;
    // Control again (a new stream, a new epoch), the same prompt still waiting: refused.
    let o = open_control(&mut conn, &a, 1, 9).await;
    assert_eq!(o.mode, StreamMode::Control);
    conn.request_as(a.clone(), 2, "agent.answer", answer("t2", ms, o.epoch.unwrap(), 9, "deny"), Some(&op_id()), now()).await;
    assert_eq!(code(&conn.res(2).await).as_deref(), Some("stale_prompt"));
    assert_eq!(inputs(&env).len(), 1, "never a second key for that prompt");
    // The agent asks again: that new prompt is answered.
    {
        let mut s = env.core.state.lock().unwrap();
        s.terminals.get_mut("t2").unwrap()["status_ms"] = json!(ms + 10);
    }
    conn.request_as(a.clone(), 3, "agent.answer", answer("t2", ms + 10, o.epoch.unwrap(), 9, "deny"), Some(&op_id()), now()).await;
    assert!(conn.res(3).await.ok);
    assert_eq!(inputs(&env).len(), 2);
    env.stop().await;
}

/// Waits (5 s at most) until the paused terminal.get is reached: the answer checks the terminal
/// again after its claim.
#[cfg(feature = "test-adapters")]
async fn reached(n: &std::sync::Arc<tokio::sync::Notify>) {
    tokio::time::timeout(std::time::Duration::from_secs(5), n.notified()).await.expect("the answer checked the prompt again after claiming it (review S11 round 2)");
}

/// Review S11 rounds 2 and 3: everything is checked again after the prompt is claimed, right
/// before the key. A new prompt, a core error, or another client's take that lands between the
/// first checks and the key (here: while the answer's second terminal.get waits) is refused
/// (stale_prompt / not_found / not_holder) and no key is written. The claim is then given back
/// (round 3): nothing was sent, so that prompt is still answered once, after the core error by
/// the same tab, after the take by the new holder. A core link that ends while the key is handed
/// over answers outcome_unknown, never "sent", and keeps its claim.
#[cfg(feature = "test-adapters")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn a_change_after_the_claim_stops_the_key() {
    let mut env = start(policy(true), "ans-race").await;
    let ms = 1_795_100_000_401;
    blocked(&env, "rea-fake-agent", "permission", ms);
    let (mut conn, _, _) = env.online().await;
    let (a, b) = (browser(0xa1, "Firefox A"), browser(0xb2, "Phone B"));
    let ea = open_control(&mut conn, &a, 1, 7).await.epoch.unwrap();
    assert_eq!(open_control(&mut conn, &b, 2, 8).await.mode, StreamMode::Observe, "A holds it");
    let set_ms = |env: &Env, v: u64| env.core.state.lock().unwrap().terminals.get_mut("t2").unwrap()["status_ms"] = json!(v);

    // The agent asks again while A's answer is between its checks and the key.
    let (at, go) = env.core.pause_get("t2", 1);
    conn.request_as(a.clone(), 10, "agent.answer", answer("t2", ms, ea, 7, "approve"), Some(&op_id()), now()).await;
    reached(&at).await;
    set_ms(&env, ms + 10);
    go.notify_one();
    assert_eq!(code(&conn.res(10).await).as_deref(), Some("stale_prompt"));
    assert!(inputs(&env).is_empty(), "no key for the newer prompt");

    // The core cannot read the terminal right before the key: refused, given back, and the same
    // tab then answers that prompt after all (never "answered already": nothing went out).
    let (at, go) = env.core.pause_get("t2", 1);
    conn.request_as(a.clone(), 11, "agent.answer", answer("t2", ms + 10, ea, 7, "approve"), Some(&op_id()), now()).await;
    reached(&at).await;
    let kept = env.core.state.lock().unwrap().terminals.remove("t2").expect("t2");
    go.notify_one();
    assert_eq!(code(&conn.res(11).await).as_deref(), Some("not_found"));
    assert!(inputs(&env).is_empty());
    env.core.state.lock().unwrap().terminals.insert("t2".into(), kept);
    conn.request_as(a.clone(), 12, "agent.answer", answer("t2", ms + 10, ea, 7, "approve"), Some(&op_id()), now()).await;
    let r = conn.res(12).await;
    assert_eq!(r.result, Some(json!({"sent": true})), "{r:?}");
    assert_eq!(inputs(&env), vec![(100, b"y".to_vec())]);

    // B takes control while A's answer to the next prompt is between its checks and the key.
    set_ms(&env, ms + 20);
    let (at, go) = env.core.pause_get("t2", 1);
    conn.request_as(a.clone(), 13, "agent.answer", answer("t2", ms + 20, ea, 7, "approve"), Some(&op_id()), now()).await;
    reached(&at).await;
    conn.request_as(b.clone(), 14, "lease.take", json!({"address": "t2"}), Some(&op_id()), now()).await;
    let r = conn.res(14).await;
    let eb = r.result.as_ref().and_then(|v| v["epoch"].as_u64()).unwrap_or_else(|| panic!("B took control: {r:?}"));
    go.notify_one();
    assert_eq!(code(&conn.res(13).await).as_deref(), Some("not_holder"));
    assert_eq!(inputs(&env).len(), 1, "no key on a demoted stream");
    // Nothing was sent for that prompt: the new holder answers it, once.
    conn.request_as(b.clone(), 15, "agent.answer", answer("t2", ms + 20, eb, 8, "deny"), Some(&op_id()), now()).await;
    let r = conn.res(15).await;
    assert_eq!(r.result, Some(json!({"sent": true})), "the new holder answers the prompt A could not: {r:?}");
    conn.request_as(b.clone(), 16, "agent.answer", answer("t2", ms + 20, eb, 8, "deny"), Some(&op_id()), now()).await;
    assert_eq!(code(&conn.res(16).await).as_deref(), Some("stale_prompt"), "and only once");
    assert_eq!(inputs(&env).iter().map(|(_, k)| k.clone()).collect::<Vec<_>>(), vec![b"y".to_vec(), b"n".to_vec()]);

    // A newer prompt: the core link ends while B's key is handed over: outcome_unknown, and the
    // claim stays (the key may have gone out).
    set_ms(&env, ms + 30);
    let (at, go) = env.core.pause_get("t2", 1);
    conn.request_as(b.clone(), 17, "agent.answer", answer("t2", ms + 30, eb, 8, "deny"), Some(&op_id()), now()).await;
    reached(&at).await;
    env.core.alive.store(false, std::sync::atomic::Ordering::SeqCst);
    go.notify_one();
    let r = conn.res(17).await;
    env.core.alive.store(true, std::sync::atomic::Ordering::SeqCst);
    assert_eq!(code(&r).as_deref(), Some("outcome_unknown"), "{r:?}");
    assert_eq!(inputs(&env).len(), 3, "handed over once");
    conn.request_as(b.clone(), 18, "agent.answer", answer("t2", ms + 30, eb, 8, "deny"), Some(&op_id()), now()).await;
    assert_eq!(code(&conn.res(18).await).as_deref(), Some("stale_prompt"), "never a second key for it");

    // The next prompt goes through on B's own stream.
    set_ms(&env, ms + 40);
    conn.request_as(b.clone(), 19, "agent.answer", answer("t2", ms + 40, eb, 8, "approve"), Some(&op_id()), now()).await;
    let r = conn.res(19).await;
    assert_eq!(r.result, Some(json!({"sent": true})), "{r:?}");
    assert_eq!(inputs(&env).len(), 4);
    let audit = env.audit();
    for (kind, result) in [("answer_refused", "stale_prompt"), ("answer_refused", "not_found"), ("answer_refused", "not_holder"), ("answer_sent", "unknown"), ("answer_sent", "ok")] {
        assert!(audit.iter().any(|l| l["kind"] == kind && l["result"] == result), "{kind} {result}: {audit:?}");
    }
    env.stop().await;
}

/// Sends a policy to the running session and waits until the Hub is told of it.
#[cfg(feature = "test-adapters")]
async fn set_policy(env: &Env, conn: &mut HubConn, answers: bool) {
    env.ctl.send(Control::Policy(Box::new(policy(answers)))).await.unwrap();
    conn.until(5, |m| matches!(m, ConnectorMsg::PolicyChanged(p) if p.policy.capabilities.agent_answer == answers)).await;
}

/// Review S11 round 3: turning answers off on this machine stops an answer already on its way
/// (here: between its claim and its key), although the lease and the control stream stay
/// (`control` is still on): `capability_disabled`, nothing written, and the claim is given back,
/// so the prompt is still answered once when answers are on again. Both terminal.get calls of
/// an answer are bounded by the op's deadline less KEY_MARGIN, never the core's default 15 s.
#[cfg(feature = "test-adapters")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn turning_answers_off_stops_an_answer_on_its_way() {
    let mut env = start(policy(true), "ans-off-late").await;
    let ms = 1_795_100_000_501;
    blocked(&env, "rea-fake-agent", "permission", ms);
    let (mut conn, _, _) = env.online().await;
    let a = browser(0xa1, "Firefox A");
    let ea = open_control(&mut conn, &a, 1, 7).await.epoch.unwrap();
    let before = env.core.get_timeouts.lock().unwrap().len();
    let (at, go) = env.core.pause_get("t2", 1);
    conn.request_as(a.clone(), 2, "agent.answer", answer("t2", ms, ea, 7, "approve"), Some(&op_id()), now()).await;
    reached(&at).await;
    set_policy(&env, &mut conn, false).await;
    go.notify_one();
    let r = conn.res(2).await;
    assert_eq!(code(&r).as_deref(), Some("capability_disabled"), "{r:?}");
    assert!(inputs(&env).is_empty(), "no key once answers are off");
    let limits: Vec<Duration> = env.core.get_timeouts.lock().unwrap()[before..].to_vec();
    assert_eq!(limits.len(), 2, "two reads: before and after the claim");
    let most = Duration::from_millis(TIMEOUT_DOC_MS) - KEY_MARGIN;
    assert!(limits.iter().all(|d| !d.is_zero() && *d <= most), "bounded by the op's deadline less the margin ({most:?}): {limits:?}");
    // On again: that prompt is still waiting and nothing went out for it.
    set_policy(&env, &mut conn, true).await;
    conn.request_as(a.clone(), 3, "agent.answer", answer("t2", ms, ea, 7, "approve"), Some(&op_id()), now()).await;
    let r = conn.res(3).await;
    assert_eq!(r.result, Some(json!({"sent": true})), "{r:?}");
    assert_eq!(inputs(&env), vec![(100, b"y".to_vec())]);
    assert!(env.audit().iter().any(|l| l["kind"] == "answer_refused" && l["result"] == "capability_disabled"));
    env.stop().await;
}

/// Review S11 round 3: answers turned off while the session loop itself waits on another step
/// (here: the core read that stamps a status report of another terminal) stop an answer on its way
/// at once, not when that step ends.
#[cfg(feature = "test-adapters")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn answers_turned_off_while_the_session_waits_stop_the_key() {
    let mut env = start(policy(true), "ans-off-held").await;
    let ms = 1_795_100_000_551;
    blocked(&env, "rea-fake-agent", "permission", ms);
    env.core.add_terminal("t5", json!({}));
    let (mut conn, _, _) = env.online().await;
    let a = browser(0xa1, "Firefox A");
    let ea = open_control(&mut conn, &a, 1, 7).await.epoch.unwrap();
    let (at, go) = env.core.pause_get("t2", 1);
    conn.request_as(a.clone(), 2, "agent.answer", answer("t2", ms, ea, 7, "approve"), Some(&op_id()), now()).await;
    reached(&at).await;
    // The session loop now waits on t5's status read.
    let (busy, free) = env.core.pause_get("t5", 0);
    env.core.event(json!({"type": "status", "terminal": "t5", "seq": 7, "data": {"status": {"state": "working", "app": "claude"}, "reported": true}}));
    tokio::time::timeout(Duration::from_secs(5), busy.notified()).await.expect("the session reads t5's status");
    env.ctl.send(Control::Policy(Box::new(policy(false)))).await.unwrap();
    // The answer goes on while the loop still waits (the op runs in its own task).
    tokio::time::sleep(Duration::from_millis(300)).await;
    go.notify_one();
    let until = Instant::now() + Duration::from_secs(5);
    while !env.audit().iter().any(|l| l["kind"] == "answer_refused" && l["result"] == "capability_disabled") {
        assert!(inputs(&env).is_empty(), "a key went out after answers were turned off");
        assert!(Instant::now() < until, "the answer ends as capability_disabled: {:?}", env.audit());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    free.notify_one();
    // The loop goes on: the reply, and the policy it held meanwhile.
    let (mut reply, mut told) = (None, false);
    while reply.is_none() || !told {
        match conn.recv(5).await.expect("the session goes on") {
            ConnectorMsg::Res(r) if r.id == 2 => reply = Some(r),
            ConnectorMsg::PolicyChanged(p) if !p.policy.capabilities.agent_answer => told = true,
            _ => {}
        }
    }
    assert_eq!(code(&reply.unwrap()).as_deref(), Some("capability_disabled"));
    assert!(inputs(&env).is_empty());
    env.stop().await;
}

/// Review S11 round 3: an answer is never written after its op's deadline. The core answers the
/// answer's second terminal.get only after it: the link has told the Hub `outcome_unknown` at the
/// 15 s timeout ("look at the terminal before answering again"), and the op, still running, then
/// writes nothing. Its own result is `expired` (audited, and what a replay of its op_id gets), and
/// the claim is given back, so the person who looks and finds the agent still asking answers it
/// once.
#[cfg(feature = "test-adapters")]
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_answer_is_never_written_after_its_deadline() {
    let mut env = start(policy(true), "ans-late").await;
    let ms = 1_795_100_000_601;
    blocked(&env, "rea-fake-agent", "permission", ms);
    let (mut conn, _, _) = env.online().await;
    let a = browser(0xa1, "Firefox A");
    let ea = open_control(&mut conn, &a, 1, 7).await.epoch.unwrap();
    let (at, go) = env.core.pause_get("t2", 1);
    let op = op_id();
    let asked = Instant::now();
    conn.request_as(a.clone(), 2, "agent.answer", answer("t2", ms, ea, 7, "approve"), Some(&op), now()).await;
    reached(&at).await;
    let seen = conn.until(25, |m| matches!(m, ConnectorMsg::Res(r) if r.id == 2)).await;
    let Some(ConnectorMsg::Res(r)) = seen.last() else { unreachable!() };
    assert_eq!(code(r).as_deref(), Some("outcome_unknown"), "{r:?}");
    assert!(asked.elapsed() >= Duration::from_millis(TIMEOUT_DOC_MS - 1_000), "at the op's deadline: {:?}", asked.elapsed());
    // The core answers now, after the deadline.
    go.notify_one();
    let until = Instant::now() + Duration::from_secs(5);
    while !env.audit().iter().any(|l| l["kind"] == "answer_refused" && l["result"] == "expired") {
        assert!(inputs(&env).is_empty(), "a key went out after the deadline");
        assert!(Instant::now() < until, "the late answer ends as expired: {:?}", env.audit());
        tokio::time::sleep(Duration::from_millis(50)).await;
    }
    assert!(inputs(&env).is_empty(), "no key after the deadline");
    // A replay of its op_id gets that result; nothing is written.
    conn.request_as(a.clone(), 3, "agent.answer", answer("t2", ms, ea, 7, "approve"), Some(&op), now()).await;
    let r = conn.res(3).await;
    assert_eq!(code(&r).as_deref(), Some("duplicate"));
    assert_eq!(r.error.and_then(|e| e.original).map(|o| o["error"]["code"].clone()), Some(json!("expired")));
    // The agent still asks: the person answers it, once.
    conn.request_as(a.clone(), 4, "agent.answer", answer("t2", ms, ea, 7, "approve"), Some(&op_id()), now()).await;
    let r = conn.res(4).await;
    assert_eq!(r.result, Some(json!({"sent": true})), "{r:?}");
    assert_eq!(inputs(&env), vec![(100, b"y".to_vec())]);
    env.stop().await;
}
