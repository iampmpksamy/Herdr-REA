//! Agents and Needs You (M08 slice S11; contract client_sync_api AGENTS, INBOX; decision 18,
//! ADR-18; threat TM-24).
//!
//! - `GET /api/v2/agents?machine=<id>`: which registry agents are installed there (a connector
//!   machine answers `agents.detect` in its user's login shell; a Hub-owned machine runs the
//!   desktop's check in its login shell, as `/api/v1/agents` does) and its running agents: live
//!   terminals with a 7501 report, or running a registry agent program that never reported one
//!   (`reported:false`, shown as "no status").
//! - `GET /api/v2/inbox`: the derived items (a blocked prompt with its kind, an error, a `done`
//!   turn nobody has seen: `herdr.seen` < turn), newest first. The same list is the sync
//!   snapshot's `inbox` and the `inbox` topic, rebuilt in memory from terminal facts (never
//!   stored). Only live terminals have items.
//! - Mark seen: `POST /api/v2/inbox/{id}/seen` and `POST /api/v2/terminals/{core}/{tN}/seen
//!   {turn}` raise `herdr.seen` through the owning endpoint (the connector's `terminal.mark`, or
//!   `terminal.label` on a Hub-owned core): only ever raised, never above the terminal's turn. The
//!   desktop reads the same label, so its "done" attention clears too; the desktop's own label
//!   write (it marks what the person looks at) reaches the Hub as a `labels` event and clears the
//!   item here. `.../pin {pinned}` sets `herdr.pinned` the same way.
//! - `POST /api/v2/inbox/{id}/answer`: Approve/Deny, only where the item lists them (a connector
//!   machine whose policy allows answers and whose verified adapter matches the 7501 report;
//!   release connectors have none, Hub-owned cores have none). Bound to the (turn, status_ms) the
//!   person saw and the lease epoch, written once by the connector on the asking browser tab's own
//!   control stream of that terminal (the connector checks that this client holds the lease at
//!   that epoch and that the stream controls). Never queued: a machine that is not reachable
//!   answers `503 machine_offline` and nothing is stored or kept for later; a changed prompt
//!   `409 stale_prompt`; an `issued_at` more than 15 s from Hub time `409 expired`; a tab without
//!   control `403 not_holder`. Only a request that went out to the connector is kept in `op_log`
//!   (a repeat of its op_id gets that answer and is never sent twice). There is no "Always".

// Guards return the finished error Response for an early return (as in api_v2.rs).
#![allow(clippy::result_large_err)]

use crate::api_v2::{change, fail, owner, parse};
use crate::db::{self, Audit};
use crate::endpoint::{self, Route};
use crate::link::LinkError;
use crate::workspace_ops::{OpState, fresh, op_begin, op_finish, read_body, route_err};
use crate::{AppState, proxy, registry, workspace};
use axum::Json;
use axum::body::Body;
use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::{HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use rea_protocol::wire_sync::{InboxAnswerRequest, TerminalView};
use rea_protocol::{ids, labels};
use rusqlite::{OptionalExtension, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::net::SocketAddr;

/// Bodies of these routes are small.
const BODY_MAX: usize = 4096;

fn not_found() -> Response {
    fail(StatusCode::NOT_FOUND, "not_found", "No such terminal", Value::Null)
}

fn stale() -> Response {
    fail(StatusCode::CONFLICT, "stale_prompt", "The prompt changed or is gone: look at the terminal again; nothing was sent", Value::Null)
}

fn link_err(e: LinkError) -> Response {
    let (status, body) = e.body();
    (status, Json(body)).into_response()
}

// ---- GET /agents --------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct MachineQ {
    machine: Option<String>,
}

/// The program name of an argv0 or foreground process (`/usr/bin/claude` → `claude`).
fn program(s: &str) -> &str {
    let base = s.rsplit(['/', '\\']).next().unwrap_or(s);
    base.strip_suffix(".exe").unwrap_or(base)
}

/// A terminal that runs a registry agent program (its own argv0 or the foreground process).
fn known_agent(v: &TerminalView) -> bool {
    let names: Vec<&str> = v.argv0.iter().map(String::as_str).chain(v.foreground.as_ref().map(|f| f.name.as_str())).map(program).collect();
    registry::AGENTS.iter().any(|a| names.contains(&a.run[0].as_str()))
}

/// The running agents of one core: live terminals with a 7501 report, or running a known agent.
fn running(st: &AppState, core_id: &str) -> Vec<TerminalView> {
    let mut out: Vec<TerminalView> = st
        .watch
        .terminal_refs()
        .into_iter()
        .filter(|(c, _)| c == core_id)
        .filter_map(|(c, a)| st.watch.view(&c, &a, st.leases.info(&c, &a).0))
        .filter(|v| v.state == "live" && (v.status.is_some() || known_agent(v)))
        .collect();
    out.sort_by(|a, b| b.status_ms.unwrap_or(b.created_ms).cmp(&a.status_ms.unwrap_or(a.created_ms)).then_with(|| a.address.cmp(&b.address)));
    out
}

/// `GET /api/v2/agents?machine=<id>` → `{installed:{id: bool|null}, running:[TerminalView]}`.
pub async fn agents(State(st): State<AppState>, headers: HeaderMap, Query(q): Query<MachineQ>) -> Response {
    let s = match owner(&st, &headers) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let Some(machine) = q.machine.filter(|m| !m.is_empty()) else {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", "Name a machine: ?machine=<machine id>", Value::Null);
    };
    let (installed, core_id): (BTreeMap<String, Option<bool>>, String) = match endpoint::resolve_route(&st, &machine).await {
        Ok(Route::Connector(link)) => {
            let client = crate::link::owner_client(&s.id, &crate::ws::client_label(&headers, false));
            match link.request("agents.detect", None, db::now_ms(), &client, json!({})).await {
                Ok(v) => (serde_json::from_value(v.get("installed").cloned().unwrap_or(Value::Null)).unwrap_or_default(), link.core_id.clone()),
                Err(e) => return link_err(e),
            }
        }
        Ok(Route::Local(ep)) => {
            // The desktop's check in that machine's login shell; the names are arguments.
            let cmds: Vec<String> = registry::AGENTS.iter().map(|a| a.run[0].clone()).collect();
            let (found, checked) = match workspace::exec(&ep.core, ep.on.as_deref(), registry::check(cmds), None, 20).await {
                Ok((0, out, _)) => {
                    let text = String::from_utf8_lossy(&out).into_owned();
                    (text.lines().filter_map(|l| l.strip_prefix("herdr-has:")).map(str::to_owned).collect::<Vec<_>>(), text.contains("herdr-check-complete"))
                }
                _ => (Vec::new(), false),
            };
            (registry::AGENTS.iter().map(|a| (a.id.clone(), checked.then(|| found.contains(&a.run[0])))).collect(), ep.core_id.clone())
        }
        Err(e) => return route_err(e),
    };
    Json(json!({"installed": installed, "running": running(&st, &core_id)})).into_response()
}

// ---- GET /inbox ---------------------------------------------------------------------------------

/// `GET /api/v2/inbox`: every current item, newest first.
pub async fn inbox(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = owner(&st, &headers) {
        return r;
    }
    let mut items = st.watch.inbox();
    items.sort_by(|a, b| b.since.cmp(&a.since).then_with(|| a.id.cmp(&b.id)));
    Json(items).into_response()
}

// ---- mark seen / pin ----------------------------------------------------------------------------

/// Raises `herdr.seen` (never above the terminal's turn) and/or sets `herdr.pinned` through the
/// owning endpoint.
async fn mark(st: &AppState, session_id: &str, headers: &HeaderMap, core_id: &str, address: &str, seen: Option<u64>, pinned: Option<bool>) -> Response {
    if !ids::is_terminal_address(address) {
        return not_found();
    }
    if let Some(route) = endpoint::connector_for_core(st, core_id) {
        let link = match route {
            Ok(l) => l,
            Err(e) => return route_err(e),
        };
        let client = crate::link::owner_client(session_id, &crate::ws::client_label(headers, false));
        let mut params = json!({"address": address});
        if let Some(t) = seen {
            params["seen"] = json!(t);
        }
        if let Some(p) = pinned {
            params["pinned"] = json!(p);
        }
        return match link.request("terminal.mark", None, db::now_ms(), &client, params).await {
            Ok(_) => Json(json!({})).into_response(),
            Err(e) => link_err(e),
        };
    }
    let ep = match endpoint::resolve_core(st, core_id).await {
        Ok(ep) => ep,
        Err(e) => return route_err(e),
    };
    let rec = match ep.get(address).await {
        Ok(r) => r,
        Err(e) if rea_protocol::hc::error_kind(&e) == Some("not_found") => return not_found(),
        Err(e) => return fail(StatusCode::SERVICE_UNAVAILABLE, "machine_offline", format!("The terminal could not be read: {e}"), Value::Null),
    };
    let turn = rec.get("turn").and_then(Value::as_u64).unwrap_or(0);
    let change = labels::mark(&labels::from_record(&rec), turn, seen, pinned);
    if !change.is_empty()
        && let Err(e) = ep.core.label(&ep.target(address), &change).await
    {
        return fail(StatusCode::SERVICE_UNAVAILABLE, "machine_offline", format!("The label could not be written: {e}"), Value::Null);
    }
    Json(json!({})).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct SeenBody {
    turn: u64,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PinBody {
    pinned: bool,
}

/// `POST /api/v2/terminals/{core_id}/{address}/seen {turn}`.
pub async fn terminal_seen(State(st): State<AppState>, headers: HeaderMap, Path((core_id, address)): Path<(String, String)>, body: Body) -> Response {
    let s = match change(&st, &headers) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let b: SeenBody = match read_body(&headers, body, BODY_MAX).await.and_then(|b| parse(&b)) {
        Ok(b) => b,
        Err(r) => return r,
    };
    mark(&st, &s.id, &headers, &core_id, &address, Some(b.turn), None).await
}

/// `POST /api/v2/terminals/{core_id}/{address}/pin {pinned}`.
pub async fn terminal_pin(State(st): State<AppState>, headers: HeaderMap, Path((core_id, address)): Path<(String, String)>, body: Body) -> Response {
    let s = match change(&st, &headers) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let b: PinBody = match read_body(&headers, body, BODY_MAX).await.and_then(|b| parse(&b)) {
        Ok(b) => b,
        Err(r) => return r,
    };
    mark(&st, &s.id, &headers, &core_id, &address, None, Some(b.pinned)).await
}

/// `POST /api/v2/inbox/{id}/seen`: `herdr.seen` = the item's turn (the body is ignored; the web
/// sends `{}`).
pub async fn inbox_seen(State(st): State<AppState>, headers: HeaderMap, Path(id): Path<String>, body: Body) -> Response {
    let s = match change(&st, &headers) {
        Ok(s) => s,
        Err(r) => return r,
    };
    if let Err(r) = read_body(&headers, body, BODY_MAX).await {
        return r;
    }
    let Some((core_id, address)) = st.watch.inbox_ref(&id) else {
        if st.watch.offline_item(&id).is_some() {
            return offline();
        }
        return fail(StatusCode::NOT_FOUND, "not_found", "No such item: it was seen or changed already", Value::Null);
    };
    let Some(f) = st.watch.facts(&core_id, &address) else { return not_found() };
    mark(&st, &s.id, &headers, &core_id, &address, Some(f.turn), None).await
}

// ---- answer -------------------------------------------------------------------------------------

/// Whether `op_id` is in the op log (a repeat gets its stored answer, never a second send).
fn op_known(st: &AppState, op_id: &str) -> bool {
    st.db.lock().query_row("SELECT 1 FROM op_log WHERE op_id = ?1", params![op_id], |_| Ok(())).optional().ok().flatten().is_some()
}

/// Forgets the op log row of an answer that never left the Hub: nothing is kept for an answer
/// that was not sent.
fn op_forget(st: &AppState, op_id: &str) {
    let _ = st.db.lock().execute("DELETE FROM op_log WHERE op_id = ?1 AND status = 'running'", params![op_id]);
}

fn offline() -> Response {
    fail(StatusCode::SERVICE_UNAVAILABLE, "machine_offline", "The machine is not reachable now; nothing was sent or queued", Value::Null)
}

/// `POST /api/v2/inbox/{id}/answer {op_id, issued_at, client_id, action, epoch, turn, status_ms}`.
pub async fn inbox_answer(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>, body: Body) -> Response {
    let s = match change(&st, &headers) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let raw = match read_body(&headers, body, BODY_MAX).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    // `action` is approve or deny: anything else (an "always") is refused here as invalid.
    let req: InboxAnswerRequest = match parse(&raw) {
        Ok(r) => r,
        Err(r) => return r,
    };
    if !ids::is_id(ids::IdKind::Client, &req.client_id) {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", "client_id is cl_ + 26", Value::Null);
    }
    if !ids::is_op_id(&req.op_id) {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", "op_id is op_ + 26 or a UUID", Value::Null);
    }
    // A repeat of an op_id that went out gets its stored answer, whatever happened since.
    if op_known(&st, &req.op_id) {
        return match op_begin(&st, &req.op_id, "owner", "", "agent.answer", &raw, req.issued_at) {
            Ok(OpState::Done(code, v)) => (code, Json(v)).into_response(),
            Ok(OpState::Run) => {
                // The row was forgotten meanwhile (it never went out): nothing to answer with.
                op_forget(&st, &req.op_id);
                offline()
            }
            Err(r) => r,
        };
    }
    // Nothing below is stored until the answer goes out: a refusal here sent nothing.
    if let Err(r) = fresh(req.issued_at) {
        return r;
    }
    // An item whose machine's link is gone: offline, never "changed" (nothing is kept to send).
    let Some((core_id, address)) = st.watch.inbox_ref(&id) else {
        return if st.watch.offline_item(&id).is_some() { offline() } else { stale() };
    };
    let Some(f) = st.watch.facts(&core_id, &address) else { return stale() };
    let blocked = f.state == "live" && f.status.as_ref().is_some_and(|x| x.state == "blocked");
    if !blocked || f.turn != req.turn || f.status_ms != Some(req.status_ms) {
        return stale();
    }
    let link = match endpoint::connector_for_core(&st, &core_id) {
        // A Hub-owned core: no verified adapter runs there.
        None => return fail(StatusCode::FORBIDDEN, "capability_disabled", "No verified answer adapter on this machine: answer it in its terminal", Value::Null),
        Some(Err(e)) => return route_err(e),
        Some(Ok(l)) => l,
    };
    if !link.is_open() {
        return offline();
    }
    if !crate::link::answers_allowed(&link.policy()) {
        return fail(StatusCode::FORBIDDEN, "capability_disabled", "Answers from other devices are off on this machine: answer it in its terminal", Value::Null);
    }
    if !st.watch.core(&core_id).is_some_and(|c| c.answerable(&f)) {
        return fail(StatusCode::FORBIDDEN, "capability_disabled", "No verified answer adapter for this agent: answer it in its terminal", Value::Null);
    }
    // The answer goes on this tab's own stream of that terminal (the connector checks that it
    // controls it and holds the lease at `epoch`).
    let session = ids::session_tag(&s.id);
    let Some(stream_id) = link.client_stream(&req.client_id, &session, &address) else {
        return fail(StatusCode::FORBIDDEN, "not_holder", "Only the tab in control answers: open the terminal and take control first", Value::Null);
    };
    match op_begin(&st, &req.op_id, "owner", &link.machine_id, "agent.answer", &raw, req.issued_at) {
        Ok(OpState::Run) => {}
        Ok(OpState::Done(code, v)) => return (code, Json(v)).into_response(),
        Err(r) => return r,
    }
    let client = crate::link::client_ref(&req.client_id, &s.id, &crate::ws::client_label(&headers, false));
    let action = serde_json::to_value(req.action).unwrap_or(Value::Null);
    let params = json!({"address": address, "turn": req.turn, "status_ms": req.status_ms, "action": action, "epoch": req.epoch, "stream_id": stream_id});
    let (status, out) = match link.request("agent.answer", Some(&req.op_id), req.issued_at, &client, params).await {
        Ok(_) => (StatusCode::OK, json!({"sent": true})),
        // Never left the Hub (the link ended or is not reading): nothing stored or kept.
        Err(LinkError::Offline(_)) => {
            op_forget(&st, &req.op_id);
            return offline();
        }
        Err(LinkError::Busy) => {
            op_forget(&st, &req.op_id);
            return fail(StatusCode::TOO_MANY_REQUESTS, "busy", "The machine is busy; nothing was sent", Value::Null);
        }
        // Sent, no reply: it may have been delivered. Kept as unknown, never sent again.
        Err(LinkError::Timeout | LinkError::Lost) => (StatusCode::ACCEPTED, json!({"status": "unknown", "op_id": req.op_id})),
        Err(e) => e.body(),
    };
    op_finish(&st, &req.op_id, status, &out);
    if status == StatusCode::OK {
        let ip = proxy::of(&st.cfg, peer, &headers).to_string();
        let what = format!("{} {} {core_id}/{address}", req.op_id, action.as_str().unwrap_or(""));
        let _ = db::audit(&st.db.lock(), &Audit { event: "answer_sent", detail: &what, actor: "owner", machine_id: Some(&link.machine_id), ip: &ip });
    }
    (status, Json(out)).into_response()
}

#[cfg(test)]
mod tests {
    use crate::workspace_ops::tests::{Desk, desk};
    use rea_protocol::wire_connector::{Adapter, ErrorCode, Response as Res, Status, TerminalFacts};
    use crate::db::now_ms as db_free_now;
    use rea_protocol::ids;
    use axum::http::StatusCode;
    use rusqlite::params;
    use serde_json::{Value, json};

    const APP: &str = "rea-fake-agent";

    fn facts(address: &str, state: &str, kind: Option<&str>, turn: u64, status_ms: u64, seen: Option<&str>) -> TerminalFacts {
        let mut labels = rea_protocol::labels::Labels::new();
        if let Some(s) = seen {
            labels.insert("herdr.seen".into(), s.into());
        }
        TerminalFacts {
            address: address.into(),
            name: None,
            state: "live".into(),
            pid: Some(1),
            created_ms: 1,
            cwd: "/w".into(),
            title: "agent".into(),
            argv0: Some("node".into()),
            foreground: None,
            status: Some(Status { state: state.into(), kind: kind.map(Into::into), app: Some(APP.into()), msg: None, title: None, progress: None }),
            status_ms: Some(status_ms),
            turn,
            reported: true,
            keep: true,
            cols: 80,
            rows: 24,
            reason: None,
            exit_code: None,
            labels,
        }
    }

    /// The desk's core is a connector core with the fake agent's adapter (as a `test-adapters`
    /// connector's hello lists it) and answers allowed; `t2` is blocked on a permission prompt.
    fn answerable_desk(name: &str) -> Desk {
        let d = desk(name);
        let mut p = d.link.policy();
        p.remote_access = true;
        p.capabilities.control = true;
        p.capabilities.agent_answer = true;
        d.link.set_policy_for_tests(p);
        let adapters = [Adapter { app: APP.into(), versions: "*".into(), kinds: vec!["permission".into(), "question".into()] }];
        let _ = d.st.watch.set_connector_core(&d.core, &d.mid, true, true, &adapters, true);
        d.st.watch.set_online(&d.core, true);
        d.st.watch.replace_terminals(&d.core, vec![facts("t2", "blocked", Some("permission"), 3, 1_795_000_000_777, None)]);
        crate::corewatch::publish_terminal(&d.st, &d.core, "t2");
        d
    }

    fn item(d: &Desk) -> Value {
        serde_json::to_value(d.st.watch.inbox().into_iter().find(|i| i.terminal_ref.ends_with("/t2")).expect("an item")).unwrap()
    }

    fn answer_body(op: &str, client: &str, issued_at: u64, action: &str) -> Value {
        json!({"op_id": op, "issued_at": issued_at, "client_id": client, "action": action, "epoch": 5, "turn": 3, "status_ms": 1_795_000_000_777u64})
    }

    fn op_rows(d: &Desk, op: &str) -> i64 {
        d.st.db.lock().query_row("SELECT COUNT(*) FROM op_log WHERE op_id = ?1", params![op], |r| r.get(0)).unwrap()
    }

    /// ADR-18: Approve/Deny are listed only for a connector core whose policy allows answers and
    /// whose adapter matches; the answer goes once, on the tab's own stream, bound to the prompt
    /// and the epoch; a repeat of the op_id gets the stored answer and is not sent again.
    #[tokio::test]
    async fn an_answer_goes_once_on_the_tabs_own_stream() {
        let mut d = answerable_desk("ag-once");
        let it = item(&d);
        assert_eq!(it["actions"], json!(["open", "approve", "deny"]), "{it}");
        let id = it["id"].as_str().unwrap().to_owned();
        let client = ids::new_id(ids::IdKind::Client);
        let session = d.sid.clone();
        let tag = ids::session_tag(&session);
        // No stream of this tab on t2: not the holder, nothing sent or stored.
        let op = ids::new_id(ids::IdKind::Op);
        let (status, _, v) = d.send("POST", format!("/api/v2/inbox/{id}/answer"), vec![], Some(answer_body(&op, &client, db_free_now(), "approve"))).await.unwrap();
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("not_holder")), "{v}");
        assert!(d.nothing_sent());
        assert_eq!(op_rows(&d, &op), 0);
        // Its stream (and another client's newer one) exists: the answer names its own.
        let _rx1 = d.link.add_stream_for_tests(4, &client, &tag, "t2");
        let _rx2 = d.link.add_stream_for_tests(9, &ids::new_id(ids::IdKind::Client), &tag, "t2");
        let op = ids::new_id(ids::IdKind::Op);
        let body = answer_body(&op, &client, db_free_now(), "approve");
        let call = d.send("POST", format!("/api/v2/inbox/{id}/answer"), vec![], Some(body.clone()));
        let r = d.next().await;
        assert_eq!((r.op.as_str(), r.op_id.as_deref()), ("agent.answer", Some(op.as_str())));
        assert_eq!(r.params, json!({"address": "t2", "turn": 3, "status_ms": 1_795_000_000_777u64, "action": "approve", "epoch": 5, "stream_id": 4}));
        assert_eq!(r.client.client_id, client);
        d.link.answer_for_tests(Res::ok(r.id, json!({"sent": true})));
        let (status, _, v) = call.await.unwrap();
        assert_eq!((status, v.clone()), (StatusCode::OK, json!({"sent": true})));
        // The same op_id again: the stored answer, nothing sent.
        let (status, _, v) = d.send("POST", format!("/api/v2/inbox/{id}/answer"), vec![], Some(body)).await.unwrap();
        assert_eq!((status, v), (StatusCode::OK, json!({"sent": true})));
        assert!(d.nothing_sent(), "never sent twice");
        assert!(d.st.db.lock().query_row("SELECT COUNT(*) FROM audit WHERE event = 'answer_sent'", [], |r| r.get::<_, i64>(0)).unwrap() == 1);
        let _ = std::fs::remove_dir_all(&d.dir);
    }

    /// Refusals before anything goes out store nothing: a stale prompt (another turn or
    /// status_ms, or an item that is gone), an issued_at 20 s old, an "always" action, a Hub-owned
    /// core, answers turned off, and a connector that is gone (503, nothing queued).
    #[tokio::test]
    async fn refusals_send_and_store_nothing() {
        let mut d = answerable_desk("ag-refuse");
        let id = item(&d)["id"].as_str().unwrap().to_owned();
        let client = ids::new_id(ids::IdKind::Client);
        let session = d.sid.clone();
        let _rx = d.link.add_stream_for_tests(4, &client, &ids::session_tag(&session), "t2");
        let url = format!("/api/v2/inbox/{id}/answer");
        let send = |d: &Desk, body: Value| d.send("POST", url.clone(), vec![], Some(body));
        let check = |got: (StatusCode, Option<String>, Value), status: StatusCode, code: &str| {
            assert_eq!((got.0, got.2["error"]["code"].as_str()), (status, Some(code)), "{}", got.2);
        };
        // Another turn, another status_ms.
        let mut b = answer_body(&ids::new_id(ids::IdKind::Op), &client, db_free_now(), "approve");
        b["turn"] = json!(2);
        check(send(&d, b).await.unwrap(), StatusCode::CONFLICT, "stale_prompt");
        let mut b = answer_body(&ids::new_id(ids::IdKind::Op), &client, db_free_now(), "deny");
        b["status_ms"] = json!(1);
        check(send(&d, b).await.unwrap(), StatusCode::CONFLICT, "stale_prompt");
        // issued_at 20 s old.
        let op = ids::new_id(ids::IdKind::Op);
        check(send(&d, answer_body(&op, &client, db_free_now() - 20_000, "approve")).await.unwrap(), StatusCode::CONFLICT, "expired");
        assert_eq!(op_rows(&d, &op), 0);
        // There is no "always".
        let (status, _, _) = send(&d, answer_body(&ids::new_id(ids::IdKind::Op), &client, db_free_now(), "always")).await.unwrap();
        assert_eq!(status, StatusCode::BAD_REQUEST);
        // Answers off on the desktop: not listed any more, and refused.
        let mut p = d.link.policy();
        p.capabilities.agent_answer = false;
        d.link.set_policy_for_tests(p.clone());
        assert!(d.st.watch.set_answers(&d.core, false));
        crate::corewatch::publish_terminal(&d.st, &d.core, "t2");
        assert_eq!(item(&d)["actions"], json!(["open"]));
        check(send(&d, answer_body(&ids::new_id(ids::IdKind::Op), &client, db_free_now(), "approve")).await.unwrap(), StatusCode::FORBIDDEN, "capability_disabled");
        p.capabilities.agent_answer = true;
        d.link.set_policy_for_tests(p);
        d.st.watch.set_answers(&d.core, true);
        crate::corewatch::publish_terminal(&d.st, &d.core, "t2");
        // The prompt changed (the agent asked again): the old item id is gone.
        d.st.watch.update_terminal(&d.core, "t2", |f| f.status_ms = Some(1_795_000_000_999));
        crate::corewatch::publish_terminal(&d.st, &d.core, "t2");
        check(send(&d, answer_body(&ids::new_id(ids::IdKind::Op), &client, db_free_now(), "approve")).await.unwrap(), StatusCode::CONFLICT, "stale_prompt");
        let id2 = item(&d)["id"].as_str().unwrap().to_owned();
        assert_ne!(id, id2);
        // The link is gone: 503, nothing sent or kept. Its terminals leave the sync state (as
        // link.rs unbind does), and the item is still answered as offline, not as changed.
        d.st.watch.inbox_offline(&d.core);
        d.st.watch.replace_terminals(&d.core, Vec::new());
        crate::corewatch::publish_removed(&d.st, &d.core, "t2");
        assert!(d.st.watch.inbox().is_empty());
        let op = ids::new_id(ids::IdKind::Op);
        let mut b = answer_body(&op, &client, db_free_now(), "approve");
        b["status_ms"] = json!(1_795_000_000_999u64);
        let got = d.send("POST", format!("/api/v2/inbox/{id2}/answer"), vec![], Some(b)).await.unwrap();
        check(got, StatusCode::SERVICE_UNAVAILABLE, "machine_offline");
        let got = d.send("POST", format!("/api/v2/inbox/{id2}/seen"), vec![], Some(json!({}))).await.unwrap();
        check(got, StatusCode::SERVICE_UNAVAILABLE, "machine_offline");
        assert_eq!(op_rows(&d, &op), 0, "nothing stored for later");
        // Back (a new bind): the remembered item is forgotten; the item comes back with the snapshot.
        let _ = d.st.watch.set_connector_core(&d.core, &d.mid, true, true, &[], true);
        assert!(d.st.watch.offline_item(&id2).is_none());
        d.st.watch.replace_terminals(&d.core, vec![facts("t2", "blocked", Some("permission"), 3, 1_795_000_000_999, None)]);
        crate::corewatch::publish_terminal(&d.st, &d.core, "t2");
        d.link.end_for_tests();
        let op = ids::new_id(ids::IdKind::Op);
        let mut b = answer_body(&op, &client, db_free_now(), "approve");
        b["status_ms"] = json!(1_795_000_000_999u64);
        let got = d.send("POST", format!("/api/v2/inbox/{id2}/answer"), vec![], Some(b)).await.unwrap();
        check(got, StatusCode::SERVICE_UNAVAILABLE, "machine_offline");
        assert_eq!(op_rows(&d, &op), 0, "nothing stored for later");
        assert!(d.nothing_sent());
        let _ = std::fs::remove_dir_all(&d.dir);
    }

    /// The connector's refusals come back as the contract's REST codes and are kept for the op_id;
    /// a reply lost after it went out (a timeout, `outcome_unknown`, the link dropping) is 202
    /// unknown, kept, and never sent again.
    #[tokio::test]
    async fn connector_refusals_and_lost_replies() {
        let mut d = answerable_desk("ag-remote");
        let id = item(&d)["id"].as_str().unwrap().to_owned();
        let client = ids::new_id(ids::IdKind::Client);
        let session = d.sid.clone();
        let _rx = d.link.add_stream_for_tests(4, &client, &ids::session_tag(&session), "t2");
        for (code, status, rest) in [(ErrorCode::NotHolder, StatusCode::FORBIDDEN, "not_holder"), (ErrorCode::StalePrompt, StatusCode::CONFLICT, "stale_prompt"), (ErrorCode::CapabilityDisabled, StatusCode::FORBIDDEN, "capability_disabled")] {
            let op = ids::new_id(ids::IdKind::Op);
            let call = d.send("POST", format!("/api/v2/inbox/{id}/answer"), vec![], Some(answer_body(&op, &client, db_free_now(), "deny")));
            let r = d.next().await;
            d.link.answer_for_tests(Res::err(r.id, code, "test"));
            let (s, _, v) = call.await.unwrap();
            assert_eq!((s, v["error"]["code"].as_str()), (status, Some(rest)), "{v}");
            assert_eq!(op_rows(&d, &op), 1, "it went out: kept for its op_id");
        }
        // Review S11 (TM-24): sent, then no reply. The connector's deadline passed
        // (outcome_unknown, as a link timeout) or the link dropped after the request went out
        // (Lost): 202 {status:'unknown', op_id}, kept for the op_id; a repeat of that op_id gets the
        // stored 202 and nothing is sent again; no answer_sent audit row (it may not have landed).
        for lost in [false, true] {
            let op = ids::new_id(ids::IdKind::Op);
            let body = answer_body(&op, &client, db_free_now(), "approve");
            let call = d.send("POST", format!("/api/v2/inbox/{id}/answer"), vec![], Some(body.clone()));
            let r = d.next().await;
            assert_eq!((r.op.as_str(), r.op_id.as_deref()), ("agent.answer", Some(op.as_str())));
            if lost {
                d.link.end_for_tests();
            } else {
                d.link.answer_for_tests(Res::err(r.id, ErrorCode::OutcomeUnknown, "the op ran past its deadline"));
            }
            let (s, _, v) = call.await.unwrap();
            assert_eq!((s, v.clone()), (StatusCode::ACCEPTED, json!({"status": "unknown", "op_id": op})), "lost={lost}");
            assert_eq!(op_rows(&d, &op), 1, "lost={lost}: kept for its op_id");
            let (s2, _, v2) = d.send("POST", format!("/api/v2/inbox/{id}/answer"), vec![], Some(body)).await.unwrap();
            assert_eq!((s2, v2), (StatusCode::ACCEPTED, v), "lost={lost}: the stored answer");
            assert!(d.nothing_sent(), "lost={lost}: never sent twice");
        }
        assert_eq!(d.st.db.lock().query_row("SELECT COUNT(*) FROM audit WHERE event = 'answer_sent'", [], |r| r.get::<_, i64>(0)).unwrap(), 0);
        let _ = std::fs::remove_dir_all(&d.dir);
    }

    /// Mark seen goes through the connector's terminal.mark with the item's turn; a done turn
    /// nobody saw is an item, and the desktop's own label write (a labels event) clears it.
    #[tokio::test]
    async fn mark_seen_goes_to_the_connector_and_a_seen_turn_clears_the_item() {
        let mut d = answerable_desk("ag-seen");
        d.st.watch.upsert_terminal(&d.core, facts("t3", "done", None, 4, 1_795_000_001_000, Some("3")));
        crate::corewatch::publish_terminal(&d.st, &d.core, "t3");
        let done = d.st.watch.inbox().into_iter().find(|i| i.terminal_ref.ends_with("/t3")).expect("done, not seen");
        assert_eq!(done.actions, vec!["open", "mark_seen"]);
        let call = d.send("POST", format!("/api/v2/inbox/{}/seen", done.id), vec![], Some(json!({})));
        let r = d.next().await;
        assert_eq!((r.op.as_str(), r.params.clone()), ("terminal.mark", json!({"address": "t3", "seen": 4})));
        d.link.answer_for_tests(Res::ok(r.id, json!({})));
        assert_eq!(call.await.unwrap().0, StatusCode::OK);
        // The terminal route with an explicit turn.
        let call = d.send("POST", format!("/api/v2/terminals/{}/t3/seen", d.core), vec![], Some(json!({"turn": 4})));
        let r = d.next().await;
        assert_eq!(r.params, json!({"address": "t3", "seen": 4}));
        d.link.answer_for_tests(Res::ok(r.id, json!({})));
        assert_eq!(call.await.unwrap().0, StatusCode::OK);
        let (s, _, _) = d.send("POST", format!("/api/v2/terminals/{}/t3/seen", d.core), vec![], Some(json!({"turn": 4, "extra": 1}))).await.unwrap();
        assert_eq!(s, StatusCode::BAD_REQUEST, "unknown fields refused");
        // The labels event of the write: the item is gone.
        d.st.watch.update_terminal(&d.core, "t3", |f| {
            f.labels.insert("herdr.seen".into(), "4".into());
        });
        crate::corewatch::publish_terminal(&d.st, &d.core, "t3");
        assert!(d.st.watch.inbox().iter().all(|i| !i.terminal_ref.ends_with("/t3")));
        let (s, _, v) = d.send("POST", format!("/api/v2/inbox/{}/seen", done.id), vec![], Some(json!({}))).await.unwrap();
        assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")));
        // Pin.
        let call = d.send("POST", format!("/api/v2/terminals/{}/t3/pin", d.core), vec![], Some(json!({"pinned": true})));
        let r = d.next().await;
        assert_eq!(r.params, json!({"address": "t3", "pinned": true}));
        d.link.answer_for_tests(Res::ok(r.id, json!({})));
        assert_eq!(call.await.unwrap().0, StatusCode::OK);
        let _ = std::fs::remove_dir_all(&d.dir);
    }

    /// GET /agents asks the connector (agents.detect) and lists the running agents; GET /inbox
    /// lists every item newest first.
    #[tokio::test]
    async fn agents_and_inbox_read_routes() {
        let mut d = answerable_desk("ag-read");
        let mut unreported = facts("t5", "working", None, 0, 1, None);
        unreported.status = None;
        unreported.status_ms = None;
        unreported.reported = false;
        unreported.argv0 = Some("/home/u/.local/bin/claude".into());
        d.st.watch.upsert_terminal(&d.core, unreported);
        let mut shell = facts("t6", "working", None, 0, 1, None);
        shell.status = None;
        shell.argv0 = Some("bash".into());
        d.st.watch.upsert_terminal(&d.core, shell);
        let call = d.send("GET", format!("/api/v2/agents?machine={}", d.mid), vec![], None);
        let r = d.next().await;
        assert_eq!((r.op.as_str(), r.params.clone()), ("agents.detect", json!({})));
        d.link.answer_for_tests(Res::ok(r.id, json!({"installed": {"claude": true, "codex": null}})));
        let (s, _, v) = call.await.unwrap();
        assert_eq!(s, StatusCode::OK, "{v}");
        assert_eq!(v["installed"], json!({"claude": true, "codex": null}));
        let running: Vec<&str> = v["running"].as_array().unwrap().iter().map(|t| t["address"].as_str().unwrap()).collect();
        assert!(running.contains(&"t2") && running.contains(&"t5") && !running.contains(&"t6"), "{running:?}");
        let (s, _, v) = d.send("GET", "/api/v2/agents".into(), vec![], None).await.unwrap();
        assert_eq!((s, v["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid")));
        d.st.watch.upsert_terminal(&d.core, facts("t7", "error", None, 2, 1_795_000_002_000, None));
        crate::corewatch::publish_terminal(&d.st, &d.core, "t7");
        let (s, _, v) = d.send("GET", "/api/v2/inbox".into(), vec![], None).await.unwrap();
        assert_eq!(s, StatusCode::OK);
        let kinds: Vec<&str> = v.as_array().unwrap().iter().map(|i| i["kind"].as_str().unwrap()).collect();
        assert_eq!(kinds, vec!["error", "permission"], "newest first");
        let _ = std::fs::remove_dir_all(&d.dir);
    }
}
