//! Workspaces and new terminals on Hub-owned machines (M08 slice S5; contract client_sync_api
//! WORKSPACES and `POST /machines/{id}/terminals`, docs/SESSION-CONTINUITY.md "Starting a terminal
//! from the web").
//!
//! The owning core is the authority: every edit is the crate's `edit_with_retries` (CAS on
//! `herdr-app`, at most 3 attempts, the intent re-applied to the fresh value, removals parked or
//! ended only after the write) and every placement is `place_with_retries`. Routes `hub-core` and
//! `hub-ssh` (`on: <alias>`) run here through [`LocalEndpoint`]; a connector machine's request is
//! relayed over its link (S7: `workspace.get`, `workspace.edit`, `terminal.start`, then
//! `terminal.find` when a start's reply is lost), after the same op log and freshness checks; the
//! connector checks them again with its own clock offset and op_id log.
//!
//! Interactive requests carry an `op_id` (deduplicated in `op_log` for 24 h: a repeat gets the
//! stored answer and nothing runs twice, however late it comes) and an `issued_at` within 15 s of
//! Hub time (`409 expired`; checked only for an `op_id` the Hub has not seen). A start whose reply
//! is lost answers `202 {status:'unknown', op_id}` and is never retried by the Hub; an op left
//! running by an earlier Hub process (or for over 2 minutes) answers the same.
//!
//! The session, Origin and CSRF token are checked before the body is read (TM-20: no
//! unauthenticated request makes the Hub buffer a body). On a phone (`x-rea-client-class: phone`)
//! ending terminals (`terminals:'end'`) needs a step-up of 10 minutes or less (`403
//! reauth_required`). Audit rows carry the client's address (trusted-proxy aware).

// Guards return the finished error Response for an early return (as in api_v2.rs).
#![allow(clippy::result_large_err)]

use crate::api_v2::{change, fail, internal, owner, parse};
use crate::db::{self, Audit};
use crate::endpoint::{self, LocalEndpoint, Route, RouteError};
use crate::link::{Link, LinkError};
use crate::{AppState, proxy, registry};
use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, Path, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::Json;
use rea_protocol::edits::{self, EditErrorCode, EditFailure, Place};
use rea_protocol::wire_sync::{TerminalStartRequest, WorkspaceOpsRequest, WorkspaceOpsResult, WorkspaceResponse, WorkspaceSource};
use rea_protocol::{HERDR_APP_DOC, StoreError, herdr_app, ids, labels, limits};
use rusqlite::{OptionalExtension, params};
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::LazyLock;
use std::time::Duration;

type R<T> = Result<T, Response>;

/// When this Hub process ran its first op: a `running` op older than that was cut short by a
/// restart.
static PROCESS_START: LazyLock<u64> = LazyLock::new(db::now_ms);
/// A `running` op older than this lost its request (dropped future): its outcome is unknown.
const OP_RUNNING_STALE_MS: u64 = 120_000;

// ---- bodies ---------------------------------------------------------------------------------------

fn too_large(max: usize) -> Response {
    let what = if max >= 1024 * 1024 { format!("{:.2} MiB", max as f64 / (1024.0 * 1024.0)) } else { format!("{} KiB", max / 1024) };
    fail(StatusCode::PAYLOAD_TOO_LARGE, "too_large", format!("The body is over {what}"), Value::Null)
}

/// Reads a request body of at most `max` bytes. Callers check the session, Origin and CSRF token
/// first, so an unauthenticated request never makes the Hub buffer anything (TM-20).
pub(crate) async fn read_body(headers: &HeaderMap, body: Body, max: usize) -> R<Bytes> {
    let announced = headers.get(header::CONTENT_LENGTH).and_then(|v| v.to_str().ok()).and_then(|v| v.parse::<u64>().ok());
    if announced.is_some_and(|n| n > max as u64) {
        return Err(too_large(max));
    }
    axum::body::to_bytes(body, max).await.map_err(|e| {
        let mut cur: Option<&dyn std::error::Error> = Some(&e);
        while let Some(x) = cur {
            if x.to_string().contains("length limit exceeded") {
                return too_large(max);
            }
            cur = x.source();
        }
        fail(StatusCode::BAD_REQUEST, "invalid", "The body could not be read", Value::Null)
    })
}

/// The client says it is a phone (`x-rea-client-class: phone`, contract client_sync_api).
fn phone(headers: &HeaderMap) -> bool {
    headers.get("x-rea-client-class").and_then(|v| v.to_str().ok()).is_some_and(|v| v.trim().eq_ignore_ascii_case("phone"))
}

pub(crate) fn route_err(e: RouteError) -> Response {
    fail(e.status(), e.code(), e.message(), Value::Null)
}

// ---- op_log ---------------------------------------------------------------------------------------

/// What the op log says about an `op_id`.
pub enum OpState {
    /// New: run it (a row is now held for it).
    Run,
    /// Done before: this is its stored answer.
    Done(StatusCode, Value),
}

/// Starts an interactive op. The op log is asked first: a repeat of a finished op gets its stored
/// answer (however long after `issued_at`), a repeat of one still running `409 busy`, one cut
/// short by a restart (or running for over 2 minutes) `202 {status:'unknown', op_id}`, the same
/// id with another body `422 invalid`. Only an op_id the Hub has not seen is checked for
/// freshness (`issued_at` within 15 s: `409 expired`) and then run.
pub fn op_begin(st: &AppState, op_id: &str, actor: &str, machine_id: &str, kind: &str, body: &[u8], issued_at: u64) -> R<OpState> {
    if !ids::is_op_id(op_id) {
        return Err(fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", "op_id is op_ + 26 or a UUID", Value::Null));
    }
    let started = *PROCESS_START;
    let sha = ids::sha256_hex(body);
    let now = db::now_ms();
    let db = st.db.lock();
    let _ = db.execute("DELETE FROM op_log WHERE created < ?1", params![now.saturating_sub(limits::OP_DEDUPE_MS) as i64]);
    let row: Option<(String, Option<String>, String, i64)> = db
        .query_row("SELECT status, result, payload_sha256, created FROM op_log WHERE op_id = ?1", params![op_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .optional()
        .map_err(internal)?;
    match row {
        None => {
            fresh(issued_at)?;
            db.execute(
                "INSERT INTO op_log (op_id, actor, machine_id, kind, created, status, result, payload_sha256) VALUES (?1, ?2, ?3, ?4, ?5, 'running', NULL, ?6)",
                params![op_id, actor, machine_id, kind, now as i64, sha],
            )
            .map_err(internal)?;
            Ok(OpState::Run)
        }
        Some((_, _, s, _)) if s != sha => Err(fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", "This op_id was used for another request", Value::Null)),
        Some((status, _, _, created)) if status == "running" => {
            let created = created.max(0) as u64;
            if created < started || now.saturating_sub(created) > OP_RUNNING_STALE_MS {
                // Its request ended without an answer (a Hub restart, a dropped request): the
                // outcome is unknown and nothing is retried; the client looks before it acts again.
                let body = json!({"status": "unknown", "op_id": op_id});
                db.execute("UPDATE op_log SET status = '202', result = ?1 WHERE op_id = ?2", params![body.to_string(), op_id]).map_err(internal)?;
                return Ok(OpState::Done(StatusCode::ACCEPTED, body));
            }
            Err(fail(StatusCode::CONFLICT, "busy", "This op is still running", Value::Null))
        }
        Some((status, result, _, _)) => {
            let code = status.parse::<u16>().ok().and_then(|c| StatusCode::from_u16(c).ok()).unwrap_or(StatusCode::OK);
            Ok(OpState::Done(code, result.and_then(|r| serde_json::from_str(&r).ok()).unwrap_or(Value::Null)))
        }
    }
}

/// Stores an op's answer (`op_log` never stores request payloads, only answers of ids and
/// versions).
pub fn op_finish(st: &AppState, op_id: &str, status: StatusCode, result: &Value) {
    let r = st.db.lock().execute("UPDATE op_log SET status = ?1, result = ?2 WHERE op_id = ?3", params![status.as_u16().to_string(), result.to_string(), op_id]);
    if let Err(e) = r {
        tracing::warn!("op_log: {e}");
    }
}

/// `issued_at` within 15 s of Hub time.
pub fn fresh(issued_at: u64) -> R<()> {
    if db::now_ms().abs_diff(issued_at) > limits::ISSUED_AT_SKEW_MS {
        return Err(fail(StatusCode::CONFLICT, "expired", "The request was issued more than 15 s from Hub time; nothing ran", Value::Null));
    }
    Ok(())
}

fn finish(st: &AppState, op_id: &str, status: StatusCode, body: Value) -> Response {
    op_finish(st, op_id, status, &body);
    (status, Json(body)).into_response()
}

fn stored(code: StatusCode, body: Value) -> Response {
    (code, Json(body)).into_response()
}

// ---- folders --------------------------------------------------------------------------------------

/// A folder a client may name on a Hub-owned machine: absolute, no `.`/`..`, no NUL, and under
/// one of that machine's configured roots (`REA_GW_ROOTS`; the Hub's `start_roots`). Empty means
/// "none" (the desktop names the space after its number).
fn folder_allowed(st: &AppState, ep: &LocalEndpoint, folder: &str) -> bool {
    if folder.is_empty() {
        return true;
    }
    if !folder.starts_with('/') || folder.contains('\0') || folder.len() > limits::FOLDER_MAX_BYTES || folder.split('/').any(|c| c == "." || c == "..") {
        return false;
    }
    st.cfg.roots.iter().filter(|r| r.machine.as_deref() == ep.on.as_deref()).any(|r| r.path == "/" || folder == r.path || folder.starts_with(&format!("{}/", r.path)))
}

// ---- GET workspace ------------------------------------------------------------------------------

/// `GET /api/v2/machines/{id}/workspace`: the live document of a Hub-owned machine (ETag
/// `"<core_id>:<version>"`, plus the source and read-only reason when it is not live and
/// editable; `If-None-Match` gives 304), or its last cached copy (read-only, stale) when it is
/// not reachable.
pub async fn get_workspace(State(st): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    let s = match owner(&st, &headers) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let resp = match endpoint::resolve_route(&st, &id).await {
        Ok(Route::Connector(link)) => {
            let client = crate::link::owner_client(&s.id, &crate::ws::client_label(&headers, false));
            let got = link.request("workspace.get", None, db::now_ms(), &client, json!({})).await.and_then(|v| {
                serde_json::from_value::<rea_protocol::wire_connector::WorkspaceDoc>(v).map_err(|e| LinkError::Remote(rea_protocol::wire_connector::ErrorBody::new(rea_protocol::wire_connector::ErrorCode::Internal, e.to_string())))
            });
            match got {
                Ok(d) => {
                    // A document this build cannot fully validate is read-only; so is a desktop
                    // whose policy turns layout edits off (contract client_sync_api).
                    let p = link.policy();
                    let reason = herdr_app::validate(&d.value).err().map(|e| e.code().to_owned()).or_else(|| (!(p.remote_access && p.capabilities.layout_edit)).then(|| "capability_disabled".to_owned()));
                    WorkspaceResponse {
                        machine_id: link.machine_id.clone(),
                        core_id: link.core_id.clone(),
                        doc: HERDR_APP_DOC.into(),
                        version: d.version,
                        value: d.value,
                        editable: reason.is_none(),
                        read_only_reason: reason,
                        source: WorkspaceSource::Live,
                        stale: false,
                        fetched_ms: db::now_ms(),
                    }
                }
                // Only a machine that cannot be reached is served from the cache. A desktop that
                // refused (`capability_disabled`: view consent turned off there) is answered as
                // it said, never with the copy it no longer shares (review S8).
                Err(e) => match cache_fallback(&e).then(|| cached(&st, &id)).flatten() {
                    Some(c) => c,
                    None => {
                        let (status, body) = e.body();
                        return (status, Json(body)).into_response();
                    }
                },
            }
        }
        Ok(Route::Local(ep)) => match ep.core.doc_get(HERDR_APP_DOC, ep.on.as_deref()).await {
            Ok((value, version)) => {
                let reason = herdr_app::validate(&value).err().map(|e| e.code().to_owned());
                WorkspaceResponse {
                    machine_id: ep.machine_id.clone(),
                    core_id: ep.core_id.clone(),
                    doc: HERDR_APP_DOC.into(),
                    version,
                    value,
                    editable: reason.is_none(),
                    read_only_reason: reason,
                    source: WorkspaceSource::Live,
                    stale: false,
                    fetched_ms: db::now_ms(),
                }
            }
            Err(e) => match cached(&st, &id) {
                Some(c) => c,
                None => return fail(StatusCode::SERVICE_UNAVAILABLE, "machine_offline", format!("The layout could not be read: {e}"), Value::Null),
            },
        },
        Err(e @ (RouteError::NotFound | RouteError::Gone)) => return route_err(e),
        Err(e) => match cached(&st, &id) {
            Some(c) => c,
            None => return route_err(e),
        },
    };
    let etag = resp.etag();
    let matches = headers.get(header::IF_NONE_MATCH).and_then(|v| v.to_str().ok()).is_some_and(|v| v.split(',').any(|t| t.trim() == etag || t.trim() == "*"));
    let mut r = if matches { StatusCode::NOT_MODIFIED.into_response() } else { Json(&resp).into_response() };
    if let Ok(v) = HeaderValue::from_str(&etag) {
        r.headers_mut().insert(header::ETAG, v);
    }
    r
}

/// The link errors a cached copy may stand in for: the desktop is not reachable or its core is
/// not, not one that answered with a refusal.
fn cache_fallback(e: &LinkError) -> bool {
    match e {
        LinkError::Offline(_) | LinkError::Lost | LinkError::Timeout => true,
        LinkError::Remote(b) => b.code == rea_protocol::wire_connector::ErrorCode::CoreUnavailable,
        LinkError::Busy | LinkError::Held(_) => false,
    }
}

fn cached(st: &AppState, machine_id: &str) -> Option<WorkspaceResponse> {
    let row: Option<(String, i64, String, i64)> = st
        .db
        .lock()
        .query_row("SELECT core_id, version, value, fetched FROM workspace_cache WHERE machine_id = ?1", params![machine_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?)))
        .optional()
        .ok()
        .flatten();
    let (core_id, version, value, fetched) = row?;
    Some(WorkspaceResponse {
        machine_id: machine_id.to_owned(),
        core_id,
        doc: HERDR_APP_DOC.into(),
        version: version.max(0) as u64,
        value: serde_json::from_str(&value).ok()?,
        editable: false,
        read_only_reason: Some("machine_offline".into()),
        source: WorkspaceSource::Cache,
        stale: true,
        fetched_ms: fetched.max(0) as u64,
    })
}

// ---- POST workspace/ops ---------------------------------------------------------------------------

fn edit_failure(e: &EditFailure) -> (StatusCode, Value) {
    let mut err = json!({"code": e.code(), "message": e.to_string()});
    if let Some(v) = e.current_version() {
        err["current_version"] = json!(v);
    }
    if let Some(i) = e.failing_edit() {
        err["failing_edit"] = json!(i);
    }
    let status = match e {
        EditFailure::Edit { error, .. } => match error.code {
            EditErrorCode::ReadOnly => StatusCode::LOCKED,
            EditErrorCode::Invalid => StatusCode::UNPROCESSABLE_ENTITY,
            _ => StatusCode::CONFLICT,
        },
        EditFailure::ConflictExhausted { .. } => {
            // REST names three conflicting writes 'conflict' (contract-amendment PR-11).
            err["code"] = json!("conflict");
            StatusCode::CONFLICT
        }
        EditFailure::Store(StoreError::Unavailable(_)) => {
            err = json!({"code": "machine_offline", "message": "The machine is not reachable now; nothing was queued"});
            StatusCode::SERVICE_UNAVAILABLE
        }
        EditFailure::Store(_) => {
            err = json!({"code": "internal", "message": "The core refused the write"});
            StatusCode::INTERNAL_SERVER_ERROR
        }
    };
    (status, json!({"error": err}))
}

/// The `{id}` of a `/api/v2/machines/{id}/...` write route: a path segment that is no machine id is
/// `404 not_found` before the body is read, so nothing is stored in the op log or the audit under
/// an owner-chosen string (S11-S14 integration review finding 4; S14 review round 4 for the
/// workspace ops and terminal start routes; `files_v2` checks the same).
pub fn machine_path(id: &str) -> Result<(), Response> {
    if ids::is_id(ids::IdKind::Machine, id) { Ok(()) } else { Err(fail(StatusCode::NOT_FOUND, "not_found", "No such machine", Value::Null)) }
}

/// `POST /api/v2/machines/{id}/workspace/ops {op_id, issued_at, base_version|null, edits}` on a
/// Hub-owned machine (body 1.25 MiB or less on this route, read after the session checks).
pub async fn workspace_ops(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>, body: Body) -> Response {
    let s = match change(&st, &headers) {
        Ok(s) => s,
        Err(r) => return r,
    };
    if let Err(r) = machine_path(&id) {
        return r;
    }
    let body = match read_body(&headers, body, limits::WORKSPACE_OPS_BODY_MAX).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let req: WorkspaceOpsRequest = match parse(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    if req.edits.is_empty() || req.edits.len() > edits::MAX_EDITS {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", format!("1 to {} edits per batch", edits::MAX_EDITS), Value::Null);
    }
    for (i, e) in req.edits.iter().enumerate() {
        if let Err(m) = e.check() {
            return fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", m, json!({"failing_edit": i}));
        }
    }
    // Ending terminals from a phone needs a step-up (contract client_sync_api, HUB-ARCHITECTURE).
    if phone(&headers) && req.edits.iter().any(|e| e.terminals() == Some(edits::Terminals::End)) && !s.stepped_up(db::now_ms()) {
        return fail(StatusCode::FORBIDDEN, "reauth_required", "Ending terminals from a phone needs your password first (step-up, valid 10 minutes)", Value::Null);
    }
    let ip = proxy::of(&st.cfg, peer, &headers).to_string();
    match op_begin(&st, &req.op_id, "owner", &id, "workspace.edit", &body, req.issued_at) {
        Ok(OpState::Run) => {}
        Ok(OpState::Done(code, v)) => return stored(code, v),
        Err(r) => return r,
    }
    let ep = match endpoint::resolve_route(&st, &id).await {
        Ok(Route::Local(ep)) => ep,
        Ok(Route::Connector(link)) => {
            let client = crate::link::owner_client(&s.id, &crate::ws::client_label(&headers, false));
            return connector_edit(&st, &link, &client, &req, &ip).await;
        }
        Err(e) => {
            let body = json!({"error": {"code": e.code(), "message": e.message()}});
            return finish(&st, &req.op_id, e.status(), body);
        }
    };
    for (i, f) in edits::folders(&req.edits).enumerate() {
        if !folder_allowed(&st, &ep, f) {
            let body = json!({"error": {"code": "capability_disabled", "message": "A space folder must be under one of this machine's workspace roots", "failing_edit": i}});
            return finish(&st, &req.op_id, StatusCode::FORBIDDEN, body);
        }
    }
    let mut store = ep.doc(HERDR_APP_DOC);
    let mut ops = ep.terminals();
    let kinds: Vec<&str> = req.edits.iter().map(|e| e.kind()).collect();
    match edits::edit_with_retries(&mut store, &mut ops, &req.edits).await {
        Ok(done) => {
            for (step, err) in &done.after_failed {
                tracing::warn!("workspace op {}: {} on {} failed after the write: {err}", req.op_id, step.core_call().0, step.address());
            }
            let _ = db::audit(&st.db.lock(), &Audit { event: "workspace_op", detail: &format!("{} {}", req.op_id, kinds.join(",")), actor: "owner", machine_id: Some(&ep.machine_id), ip: &ip });
            let body = serde_json::to_value(WorkspaceOpsResult { applied_version: done.version, results: done.applied.results }).expect("serializable");
            finish(&st, &req.op_id, StatusCode::OK, body)
        }
        Err(e) => {
            let (status, body) = edit_failure(&e);
            finish(&st, &req.op_id, status, body)
        }
    }
}

// ---- POST terminals -------------------------------------------------------------------------------

/// `POST /api/v2/machines/{id}/terminals` on a Hub-owned machine: `terminal.run` (labels
/// `rea.client=hub`, `rea.op`, `rea.by`, `herdr.seen=0`; never `herdr.space`/`herdr.tab`), then the
/// CAS placement in `herdr-app`, then the placement labels.
pub async fn start_terminal(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>, body: Body) -> Response {
    let s = match change(&st, &headers) {
        Ok(s) => s,
        Err(r) => return r,
    };
    if let Err(r) = machine_path(&id) {
        return r;
    }
    let body = match read_body(&headers, body, crate::api::MAX_BODY).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let req: TerminalStartRequest = match parse(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let bad = |m: &str| fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", m, Value::Null);
    if !ids::is_id(ids::IdKind::Client, &req.client_id) {
        return bad("client_id is cl_ + 26");
    }
    let ip = proxy::of(&st.cfg, peer, &headers).to_string();
    // The same checks the connector path makes (TM-25): size, placement, kind/agent/task (no
    // control characters but newline and tab, never a leading '-'), cwd (absolute, no ':' or
    // controls), name (a terminal name, never address-shaped). A refused agent start is audited.
    if let Err(m) = req.params().check() {
        audit_refused_start(&st, &ip, &req, if req.task.as_deref().is_some_and(|t| t.trim_start().starts_with('-')) { "task flag" } else { "invalid request" });
        return bad(&m);
    }
    // The route is resolved once: a desktop's terminal goes through its connector (which checks
    // the agent against its own registry and detection, the folder against its start roots,
    // capability `start`, and audits its refusals); a machine with no usable route answers why
    // (pending_review, identity_conflict, machine_offline), stored for the op_id like any answer.
    let ep = match endpoint::resolve_route(&st, &id).await {
        Ok(Route::Connector(link)) => {
            match op_begin(&st, &req.op_id, "owner", &id, "terminal.start", &body, req.issued_at) {
                Ok(OpState::Run) => {}
                Ok(OpState::Done(code, v)) => return stored(code, v),
                Err(r) => return r,
            }
            let client = crate::link::client_ref(&req.client_id, &s.id, &crate::ws::client_label(&headers, false));
            return connector_start(&st, &link, &client, &req, &ip).await;
        }
        Ok(Route::Local(ep)) => ep,
        Err(e) => {
            match op_begin(&st, &req.op_id, "owner", &id, "terminal.start", &body, req.issued_at) {
                Ok(OpState::Run) => {}
                Ok(OpState::Done(code, v)) => return stored(code, v),
                Err(r) => return r,
            }
            return finish(&st, &req.op_id, e.status(), json!({"error": {"code": e.code(), "message": e.message()}}));
        }
    };
    // A Hub-owned machine: the agent comes from the Hub's own registry.
    let argv = match hub_core_argv(&req) {
        Ok(a) => a,
        Err((m, why)) => {
            audit_refused_start(&st, &ip, &req, why);
            return bad(m);
        }
    };
    match op_begin(&st, &req.op_id, "owner", &id, "terminal.start", &body, req.issued_at) {
        Ok(OpState::Run) => {}
        Ok(OpState::Done(code, v)) => return stored(code, v),
        Err(r) => return r,
    }
    let folder = match &req.place {
        Place::NewSpace { folder, .. } => folder.as_str(),
        _ => "",
    };
    if !folder_allowed(&st, &ep, folder) || req.cwd.as_deref().is_some_and(|c| c.is_empty() || !folder_allowed(&st, &ep, c)) {
        let body = json!({"error": {"code": "capability_disabled", "message": "The folder must be under one of this machine's workspace roots"}});
        return finish(&st, &req.op_id, StatusCode::FORBIDDEN, body);
    }
    let mut params = json!({
        "keep": true,
        "env": {"TERM": "xterm-256color", "COLORTERM": "truecolor", "TERM_PROGRAM": "herdr-rea-web"},
        "labels": labels::start(&req.op_id, &req.client_id),
        "size": {"cols": req.cols, "rows": req.rows},
    });
    if let Some(c) = &req.cwd {
        params["cwd"] = json!(c);
    }
    if let Some(n) = req.name.as_deref().filter(|n| !n.trim().is_empty()) {
        params["name"] = json!(n);
    }
    if let Some(a) = &ep.on {
        params["on"] = json!(a);
    }
    if let Some(argv) = argv {
        params["argv"] = json!(argv);
    }
    let run = ep.core.call("terminal.run", params, Duration::from_millis(limits::TIMEOUT_START_MS)).await;
    let r = match run {
        Ok(r) => r,
        Err(e) if e.downcast_ref::<rea_protocol::hc::Unavailable>().is_some() => {
            // Unknown outcome: never retried here; the client asks again with the same op_id,
            // or finds the terminal by its rea.op label.
            tracing::warn!("terminal.start {}: {e:#}", req.op_id);
            return finish(&st, &req.op_id, StatusCode::ACCEPTED, json!({"status": "unknown", "op_id": req.op_id}));
        }
        // The machine answered that it is not reachable: nothing ran.
        Err(e) if matches!(rea_protocol::hc::error_kind(&e), Some("unavailable" | "machine_unknown" | "needs_update")) => {
            return finish(&st, &req.op_id, StatusCode::SERVICE_UNAVAILABLE, json!({"error": {"code": "machine_offline", "message": "The machine is not reachable now; nothing was queued"}}));
        }
        Err(e) => return finish(&st, &req.op_id, StatusCode::UNPROCESSABLE_ENTITY, json!({"error": {"code": "refused", "message": format!("{e}")}})),
    };
    let address = r.get("address").and_then(Value::as_str).and_then(|a| match &ep.on {
        Some(alias) => a.strip_prefix(alias.as_str()).and_then(|x| x.strip_prefix('/')).or(Some(a)),
        None => Some(a),
    });
    let Some(address) = address.filter(|a| ids::is_terminal_address(a)).map(str::to_owned) else {
        return finish(&st, &req.op_id, StatusCode::INTERNAL_SERVER_ERROR, json!({"error": {"code": "internal", "message": "The core answered without a terminal address"}}));
    };
    let pid = r.get("pid").cloned().unwrap_or(Value::Null);
    let created_ms = match r.get("created_ms").and_then(Value::as_u64) {
        Some(c) => json!(c),
        None => ep.get(&address).await.ok().and_then(|t| t.get("created_ms").cloned()).unwrap_or(Value::Null),
    };
    let (mut placed, mut space_id, mut tab_id) = (false, Value::Null, Value::Null);
    if !matches!(req.place, Place::Unplaced {}) {
        let mut store = ep.doc(HERDR_APP_DOC);
        let wrote = match edits::place_with_retries(&mut store, &req.place, &address).await {
            Ok(_) => true,
            Err(e) => {
                tracing::warn!("terminal.start {}: placement failed: {e}", req.op_id);
                false
            }
        };
        // Labelled only where the fresh document holds it: a failed placement (its space was
        // removed meanwhile, its ids taken) leaves only the rea.* labels, so no desktop adopts
        // the terminal into a space that does not exist (review S8).
        let doc = if wrote { ep.core.doc_get(HERDR_APP_DOC, ep.on.as_deref()).await.ok().map(|(d, _)| d) } else { None };
        if let Some((s, t)) = placement_target(wrote, doc.as_ref(), &address) {
            if let Err(e) = ep.core.label(&ep.target(&address), &labels::place(&s, &t)).await {
                tracing::warn!("terminal.start {}: placement labels: {e:#}", req.op_id);
            }
            placed = true;
            space_id = json!(s);
            tab_id = json!(t);
        }
    }
    let _ = db::audit(&st.db.lock(), &Audit { event: "terminal_started", detail: &format!("{} {}/{address}", req.op_id, ep.core_id), actor: "owner", machine_id: Some(&ep.machine_id), ip: &ip });
    let body = json!({"ref": format!("{}/{address}", ep.core_id), "pid": pid, "created_ms": created_ms, "placed": placed, "space_id": space_id, "tab_id": tab_id});
    finish(&st, &req.op_id, StatusCode::OK, body)
}

/// The argv of a start on a Hub-owned machine (TM-25): none for a shell; for an agent of the
/// Hub's registry, [`agent_argv`]. A kind that does not match its agent id is refused.
fn hub_core_argv(req: &TerminalStartRequest) -> Result<Option<Vec<String>>, (&'static str, &'static str)> {
    use rea_protocol::wire_connector::StartKind;
    match (req.kind, req.agent_id.as_deref()) {
        (StartKind::Shell, None) => Ok(None),
        (StartKind::Agent, Some(a)) => agent_argv(a, req.task.as_deref()).map(Some),
        _ => Err(("kind shell takes no agent_id; kind agent needs one", "invalid request")),
    }
}

/// The argv of a registry agent on a Hub-owned machine (TM-25), shared by `/api/v2` and the M07
/// `POST /api/v1/terminals` (S11-S14 integration review): that agent of the Hub's registry inside
/// the machine's login shell ([`registry::launch`]). Refused (message, audit reason): an unknown
/// agent, and a one-word task for an agent that takes its task as a bare argument (it could name
/// one of the CLI's own commands, as the connector refuses too; review S11). The task itself must
/// already have passed [`rea_protocol::wire_connector::check_task`].
pub(crate) fn agent_argv(agent_id: &str, task: Option<&str>) -> Result<Vec<String>, (&'static str, &'static str)> {
    use rea_protocol::wire_connector::task_is_one_word;
    let agent = registry::agent(agent_id).ok_or(("Unknown agent", "unknown agent"))?;
    if agent.task_flag.is_empty() && task.is_some_and(task_is_one_word) {
        return Err(("A one-word task could run one of the agent's own commands; describe the task in a few words", "one-word task"));
    }
    Ok(registry::launch(registry::argv(agent, task)))
}

/// TM-25: an agent start the Hub refuses is audited (`terminal_start_refused`: the op_id and the
/// agent id when well-formed, and why; never the task text). A desktop's own refusals are in its
/// connector's audit.
fn audit_refused_start(st: &AppState, ip: &str, req: &TerminalStartRequest, why: &str) {
    if !matches!(req.kind, rea_protocol::wire_connector::StartKind::Agent) {
        return;
    }
    let op = if ids::is_op_id(&req.op_id) { req.op_id.as_str() } else { "-" };
    audit_refused_agent(st, ip, op, req.agent_id.as_deref(), why);
}

/// The `terminal_start_refused` row: detail `<op> <agent_id|-> <why>`, where `op` is the op_id
/// (`-` when malformed) or `v1` for the M07 route, which has none.
pub(crate) fn audit_refused_agent(st: &AppState, ip: &str, op: &str, agent_id: Option<&str>, why: &str) {
    let agent = agent_id.filter(|a| rea_protocol::wire_connector::is_agent_id(a)).unwrap_or("-");
    let _ = db::audit(&st.db.lock(), &Audit { event: "terminal_start_refused", detail: &format!("{op} {agent} {why}"), actor: "owner", machine_id: None, ip });
}

/// Where a just-started terminal is placed, for its `herdr.space`/`herdr.tab` labels and the
/// answer: only after a successful placement write, and only where the fresh document holds it
/// in a pane (never the requested place read from the request).
fn placement_target(wrote: bool, doc: Option<&Value>, address: &str) -> Option<(String, String)> {
    if !wrote {
        return None;
    }
    herdr_app::locate_terminal(doc?, address).map(|l| (l.space_id, l.tab_id))
}

// ---- connector machines (S7) ------------------------------------------------------------------

/// The answer of a relayed interactive op whose outcome is not known (no reply in time, or the
/// link dropped after the request went out): `202 {status:'unknown', op_id}`, never retried.
fn unknown(st: &AppState, op_id: &str) -> Response {
    finish(st, op_id, StatusCode::ACCEPTED, json!({"status": "unknown", "op_id": op_id}))
}

/// `workspace.edit` on a desktop (its connector runs the CAS with the same crate code).
async fn connector_edit(st: &AppState, link: &Link, client: &rea_protocol::wire_connector::ClientRef, req: &WorkspaceOpsRequest, ip: &str) -> Response {
    let params = json!({"base_version": req.base_version, "edits": req.edits});
    match link.request("workspace.edit", Some(&req.op_id), req.issued_at, client, params).await {
        Ok(v) => match serde_json::from_value::<rea_protocol::wire_connector::WorkspaceEdited>(v) {
            Ok(done) => {
                let kinds: Vec<&str> = req.edits.iter().map(|e| e.kind()).collect();
                let _ = db::audit(&st.db.lock(), &Audit { event: "workspace_op", detail: &format!("{} {}", req.op_id, kinds.join(",")), actor: "owner", machine_id: Some(&link.machine_id), ip });
                let body = serde_json::to_value(WorkspaceOpsResult { applied_version: done.version, results: done.results }).expect("serializable");
                finish(st, &req.op_id, StatusCode::OK, body)
            }
            Err(e) => finish(st, &req.op_id, StatusCode::INTERNAL_SERVER_ERROR, json!({"error": {"code": "internal", "message": format!("The desktop answered badly: {e}")}})),
        },
        Err(LinkError::Timeout | LinkError::Lost) => unknown(st, &req.op_id),
        Err(e) => {
            let (status, body) = e.body();
            finish(st, &req.op_id, status, body)
        }
    }
}

/// `terminal.start` on a desktop. A lost reply is never retried: the Hub asks `terminal.find
/// {op_id}` once (the connector's `rea.op` label), else answers `202 unknown`.
async fn connector_start(st: &AppState, link: &Link, client: &rea_protocol::wire_connector::ClientRef, req: &TerminalStartRequest, ip: &str) -> Response {
    let params = serde_json::to_value(req.params()).expect("serializable");
    let started = match link.request("terminal.start", Some(&req.op_id), req.issued_at, client, params).await {
        Ok(v) => serde_json::from_value::<rea_protocol::wire_connector::TerminalStarted>(v).ok(),
        Err(LinkError::Timeout | LinkError::Lost) => {
            let found = link.request("terminal.find", None, db::now_ms(), client, json!({"op_id": req.op_id})).await;
            match found.ok().and_then(|v| serde_json::from_value::<rea_protocol::wire_connector::TerminalFound>(v).ok()).and_then(|f| f.terminal) {
                Some(t) => Some(t),
                None => return unknown(st, &req.op_id),
            }
        }
        Err(e) => {
            let (status, body) = e.body();
            return finish(st, &req.op_id, status, body);
        }
    };
    let Some(t) = started.filter(|t| ids::is_terminal_address(&t.address)) else {
        return finish(st, &req.op_id, StatusCode::INTERNAL_SERVER_ERROR, json!({"error": {"code": "internal", "message": "The desktop answered without a terminal address"}}));
    };
    let _ = db::audit(&st.db.lock(), &Audit { event: "terminal_started", detail: &format!("{} {}/{}", req.op_id, link.core_id, t.address), actor: "owner", machine_id: Some(&link.machine_id), ip });
    let body = json!({"ref": format!("{}/{}", link.core_id, t.address), "pid": t.pid, "created_ms": t.created_ms, "placed": t.placed, "space_id": t.space_id, "tab_id": t.tab_id});
    finish(st, &req.op_id, StatusCode::OK, body)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;

    #[test]
    fn edit_failures_map_to_the_rest_answers() {
        let at = |code| EditFailure::Edit { error: edits::EditError { code, failing_edit: Some(1), message: "x".into() }, current_version: 9 };
        let (s, b) = edit_failure(&at(EditErrorCode::NameChanged));
        assert_eq!((s, b["error"]["code"].as_str(), b["error"]["current_version"].as_u64(), b["error"]["failing_edit"].as_u64()), (StatusCode::CONFLICT, Some("name_changed"), Some(9), Some(1)));
        assert_eq!(edit_failure(&at(EditErrorCode::TargetMissing)).0, StatusCode::CONFLICT);
        assert_eq!(edit_failure(&at(EditErrorCode::IdExistsDifferent)).0, StatusCode::CONFLICT);
        assert_eq!(edit_failure(&at(EditErrorCode::Invalid)).0, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(edit_failure(&at(EditErrorCode::ReadOnly)).0, StatusCode::LOCKED);
        let (s, b) = edit_failure(&EditFailure::ConflictExhausted { current_version: 4 });
        assert_eq!((s, b["error"]["code"].as_str(), b["error"]["current_version"].as_u64()), (StatusCode::CONFLICT, Some("conflict"), Some(4)));
        let (s, b) = edit_failure(&EditFailure::Store(StoreError::Unavailable("x".into())));
        assert_eq!((s, b["error"]["code"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("machine_offline")));
    }

    #[tokio::test]
    async fn op_ids_are_deduplicated_with_their_answer() {
        let dir = crate::db::tests::temp("ws-oplog");
        let st = crate::State::for_tests(&dir, false);
        let op = "op_00000000000000000000000001";
        let now = db::now_ms();
        assert!(matches!(op_begin(&st, op, "owner", "mc_x", "workspace.edit", b"{a}", now), Ok(OpState::Run)));
        assert_eq!(op_begin(&st, op, "owner", "mc_x", "workspace.edit", b"{a}", now).err().map(|r| r.status()), Some(StatusCode::CONFLICT), "still running");
        op_finish(&st, op, StatusCode::OK, &json!({"applied_version": 3}));
        match op_begin(&st, op, "owner", "mc_x", "workspace.edit", b"{a}", now) {
            Ok(OpState::Done(code, v)) => assert_eq!((code, v["applied_version"].as_u64()), (StatusCode::OK, Some(3))),
            _ => panic!("the stored answer"),
        }
        // A retry of a lost reply long after issued_at still gets the stored answer (the body,
        // issued_at included, is the same).
        match op_begin(&st, op, "owner", "mc_x", "workspace.edit", b"{a}", now - 3_600_000) {
            Ok(OpState::Done(code, _)) => assert_eq!(code, StatusCode::OK),
            _ => panic!("the stored answer, not expired"),
        }
        assert_eq!(op_begin(&st, op, "owner", "mc_x", "workspace.edit", b"{b}", now).err().map(|r| r.status()), Some(StatusCode::UNPROCESSABLE_ENTITY), "same id, other body");
        assert!(op_begin(&st, "nope", "owner", "mc_x", "workspace.edit", b"", now).is_err());
        // A new op_id is checked for freshness and nothing is stored for it.
        let late = "op_00000000000000000000000002";
        assert_eq!(op_begin(&st, late, "owner", "mc_x", "workspace.edit", b"{c}", now - 16_000).err().map(|r| r.status()), Some(StatusCode::CONFLICT));
        assert!(matches!(op_begin(&st, late, "owner", "mc_x", "workspace.edit", b"{c}", db::now_ms()), Ok(OpState::Run)), "nothing was stored for the expired one");
        assert!(fresh(db::now_ms()).is_ok() && fresh(db::now_ms() - 16_000).is_err() && fresh(db::now_ms() + 16_000).is_err());
        // An op left running by an earlier process (or for over 2 minutes) is 202 unknown.
        let cut = "op_00000000000000000000000003";
        assert!(matches!(op_begin(&st, cut, "owner", "mc_x", "terminal.start", b"{d}", db::now_ms()), Ok(OpState::Run)));
        st.db.lock().execute("UPDATE op_log SET created = ?1 WHERE op_id = ?2", params![(*PROCESS_START - 1) as i64, cut]).unwrap();
        match op_begin(&st, cut, "owner", "mc_x", "terminal.start", b"{d}", now - 600_000) {
            Ok(OpState::Done(code, v)) => assert_eq!((code, v["status"].as_str(), v["op_id"].as_str()), (StatusCode::ACCEPTED, Some("unknown"), Some(cut))),
            _ => panic!("202 unknown"),
        }
        assert!(matches!(op_begin(&st, cut, "owner", "mc_x", "terminal.start", b"{d}", now), Ok(OpState::Done(StatusCode::ACCEPTED, _))), "and stays so");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn owner(st: &AppState) -> (String, String, String) {
        let t = std::fs::read_to_string(st.auth.ensure_setup_token().unwrap().unwrap()).unwrap();
        st.auth.setup(t.trim(), "owner", "correct horse battery").unwrap();
        let (token, s) = st.auth.login("owner", "correct horse battery", "127.0.0.1".parse().unwrap(), "test").unwrap().unwrap();
        (format!("{}={token}", st.cfg.cookie_name()), s.csrf, s.id)
    }

    async fn post(st: &AppState, path: &str, headers: &[(&str, &str)], body: Body) -> (StatusCode, Value) {
        use tower::ServiceExt;
        let mut req = axum::http::Request::builder().method("POST").uri(path);
        for (k, v) in headers {
            req = req.header(*k, *v);
        }
        let mut req = req.body(body).unwrap();
        req.extensions_mut().insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))));
        let res = crate::app(st.clone()).oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    /// S7 review: a start on a connector machine without a usable route answers why (the
    /// route's own error, stored for the op_id), never the Hub-owned path's "unknown agent" or
    /// "not available on a connector machine".
    #[tokio::test]
    async fn a_start_on_a_connector_machine_without_a_route_answers_why() {
        let dir = crate::db::tests::temp("ws-start-route");
        let st = crate::State::for_tests(&dir, true);
        let (cookie, csrf, _) = owner(&st);
        let h = [("origin", "http://127.0.0.1:8787"), ("cookie", cookie.as_str()), ("x-csrf-token", csrf.as_str()), ("content-type", "application/json")];
        let (key, _) = rea_protocol::auth::KeyPair::generate();
        let dev = ids::encode_id(ids::IdKind::Device, [1; 16]);
        crate::devices::tests::insert_device(&st.db.lock(), &dev, &key, db::now_ms());
        let mid = crate::devices::machine_of(&st.db.lock(), &dev).unwrap().unwrap();
        let path = format!("/api/v2/machines/{mid}/terminals");
        let start = |op: &str, agent: Option<&str>| {
            let mut b = json!({"op_id": op, "issued_at": db::now_ms(), "client_id": ids::new_id(ids::IdKind::Client), "kind": "shell", "cols": 80, "rows": 24, "place": {"none": {}}});
            if let Some(a) = agent {
                b["kind"] = json!("agent");
                b["agent_id"] = json!(a);
            }
            Body::from(b.to_string())
        };
        // Unreviewed: 409 pending_review, for a shell and for an agent only the desktop knows.
        let op = ids::new_id(ids::IdKind::Op);
        let (status, v) = post(&st, &path, &h, start(&op, None)).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("pending_review")), "{v}");
        let (status, v) = post(&st, &path, &h, start(&ids::new_id(ids::IdKind::Op), Some("desktop-only-agent"))).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("pending_review")), "{v}");
        let stored: String = st.db.lock().query_row("SELECT status FROM op_log WHERE op_id = ?1", params![op], |r| r.get(0)).unwrap();
        assert_eq!(stored, "409", "the answer is stored for the op_id");
        // Held for a new core id: 409 identity_conflict.
        st.db.lock().execute("UPDATE machines SET reviewed = 1, state = 'identity_conflict' WHERE id = ?1", params![mid]).unwrap();
        let (status, v) = post(&st, &path, &h, start(&ids::new_id(ids::IdKind::Op), None)).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("identity_conflict")), "{v}");
        // Reviewed, no link: 503 machine_offline, "not reachable now" (not "not available yet").
        st.db.lock().execute("UPDATE machines SET state = 'offline' WHERE id = ?1", params![mid]).unwrap();
        let (status, v) = post(&st, &path, &h, start(&ids::new_id(ids::IdKind::Op), None)).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("machine_offline")), "{v}");
        assert!(v["error"]["message"].as_str().unwrap_or("").contains("not reachable now"), "{v}");
        // Its device revoked (whatever the row says): never routed.
        st.devices.revoke(&dev, "owner", "owner", "127.0.0.1", db::now_ms()).unwrap();
        st.db.lock().execute("UPDATE machines SET state = 'offline' WHERE id = ?1", params![mid]).unwrap();
        let (status, v) = post(&st, &path, &h, start(&ids::new_id(ids::IdKind::Op), None)).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("pending_review")), "{v}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The step-up rule for ending terminals from a phone (client_sync_api), over the router:
    /// refused before anything is logged or resolved; detach and non-phones are not affected.
    #[tokio::test]
    async fn ending_terminals_from_a_phone_needs_a_step_up() {
        let dir = crate::db::tests::temp("ws-phone");
        let st = crate::State::for_tests(&dir, false);
        let (cookie, csrf, sid) = owner(&st);
        let base = [("origin", "http://127.0.0.1:8787"), ("cookie", cookie.as_str()), ("x-csrf-token", csrf.as_str()), ("content-type", "application/json")];
        let body = |terminals: &str| Body::from(json!({"op_id": ids::new_id(ids::IdKind::Op), "issued_at": db::now_ms(), "base_version": null, "edits": [{"op": "space.remove", "space_id": format!("sp{}", "a".repeat(32)), "terminals": terminals}]}).to_string());
        let path = "/api/v2/machines/mc_0000000000000000000000000a/workspace/ops";
        let phone: Vec<(&str, &str)> = base.iter().copied().chain([("x-rea-client-class", "Phone")]).collect();
        let (status, v) = post(&st, path, &phone, body("end")).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("reauth_required")));
        let logged: i64 = st.db.lock().query_row("SELECT COUNT(*) FROM op_log", [], |r| r.get(0)).unwrap();
        assert_eq!(logged, 0, "nothing logged or run");
        // Detach from a phone, and end from a desktop, pass this rule (and fail later: no such machine).
        for (h, t) in [(&phone, "detach"), (&base.to_vec(), "end")] {
            let (status, v) = post(&st, path, h, body(t)).await;
            assert_ne!(v["error"]["code"].as_str(), Some("reauth_required"), "{t}: {status} {v}");
        }
        // After a step-up, the phone may end terminals.
        st.db.lock().execute("UPDATE sessions SET reauth_until = ?1 WHERE id = ?2", params![(db::now_ms() + 60_000) as i64, sid]).unwrap();
        let (_, v) = post(&st, path, &phone, body("end")).await;
        assert_ne!(v["error"]["code"].as_str(), Some("reauth_required"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// TM-20: the S5 POST routes check the session before they read a body, and refuse an
    /// over-limit body with `413 too_large`.
    #[tokio::test]
    async fn bodies_are_read_after_the_session_check_and_capped() {
        let dir = crate::db::tests::temp("ws-body");
        let st = crate::State::for_tests(&dir, false);
        let (cookie, csrf, _) = owner(&st);
        let ok = [("origin", "http://127.0.0.1:8787"), ("cookie", cookie.as_str()), ("x-csrf-token", csrf.as_str()), ("content-type", "application/json")];
        for (path, max) in [("/api/v2/machines/mc_0000000000000000000000000a/workspace/ops", limits::WORKSPACE_OPS_BODY_MAX), ("/api/v2/machines/mc_0000000000000000000000000a/terminals", crate::api::MAX_BODY)] {
            // No session: refused whatever the body (a streamed one is never read).
            let chunks = futures_util::stream::iter((0..64).map(|_| Ok::<_, std::io::Error>(vec![b'y'; 64 * 1024])));
            let (status, _) = post(&st, path, &[("origin", "http://127.0.0.1:8787")], Body::from_stream(chunks)).await;
            assert_eq!(status, StatusCode::UNAUTHORIZED, "{path}");
            // The owner: over the limit is 413 too_large, announced or streamed.
            let (status, v) = post(&st, path, &ok, Body::from(vec![b'x'; max + 1])).await;
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("too_large")), "{path}");
            let chunks = futures_util::stream::iter((0..(max / 1024 + 2)).map(|_| Ok::<_, std::io::Error>(vec![b'y'; 1024])));
            let (status, v) = post(&st, path, &ok, Body::from_stream(chunks)).await;
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("too_large")), "{path} streamed");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// TM-25 parity with the connector path: the crate's TerminalStartParams::check.
    #[tokio::test]
    async fn terminal_start_input_is_checked_like_the_connector_path() {
        let dir = crate::db::tests::temp("ws-start");
        let st = crate::State::for_tests(&dir, false);
        let (cookie, csrf, _) = owner(&st);
        let ok = [("origin", "http://127.0.0.1:8787"), ("cookie", cookie.as_str()), ("x-csrf-token", csrf.as_str()), ("content-type", "application/json")];
        let path = "/api/v2/machines/mc_0000000000000000000000000a/terminals";
        let start = |extra: Value| {
            let mut b = json!({"op_id": ids::new_id(ids::IdKind::Op), "issued_at": db::now_ms(), "client_id": ids::new_id(ids::IdKind::Client), "kind": "shell", "cols": 80, "rows": 24, "place": {"none": {}}});
            for (k, v) in extra.as_object().unwrap() {
                b[k] = v.clone();
            }
            Body::from(b.to_string())
        };
        for (extra, why) in [
            (json!({"kind": "agent", "agent_id": "claude", "task": "hi\u{1b}[2J"}), "an escape in the task"),
            (json!({"kind": "agent", "agent_id": "claude", "task": "a\u{202E}b"}), "a bidi control in the task"),
            (json!({"task": "hello"}), "a task on a shell"),
            (json!({"name": "t5"}), "an address-shaped name"),
            (json!({"name": "nas/t3"}), "a name with a slash"),
            (json!({"cwd": "/tmp/a:b"}), "':' in cwd"),
            (json!({"cwd": "relative"}), "a relative cwd"),
        ] {
            let (status, v) = post(&st, path, &ok, start(extra)).await;
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid")), "{why}: {v}");
        }
        let logged: i64 = st.db.lock().query_row("SELECT COUNT(*) FROM op_log", [], |r| r.get(0)).unwrap();
        assert_eq!(logged, 0);
        // TM-25 (review S11): the task flag is refused and audited, without the task.
        let (status, v) = post(&st, path, &ok, start(json!({"kind": "agent", "agent_id": "claude", "task": "--dangerously-skip-permissions"}))).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid")), "{v}");
        let rows: Vec<String> = st.db.lock().prepare("SELECT detail FROM audit WHERE event = 'terminal_start_refused'").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert!(rows.iter().any(|d| d.ends_with(" claude task flag")), "{rows:?}");
        assert!(rows.iter().all(|d| !d.contains("dangerously") && !d.contains('\u{1b}')), "{rows:?}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// TM-25 on a Hub-owned machine (review S11): only the Hub's registry agents start, inside the
    /// login shell, and a one-word task for an agent without a task flag is refused (it could be
    /// one of the CLI's own commands), as on the connector path; behind a flag it is a prompt.
    #[test]
    fn hub_core_agent_starts_follow_the_connector_rules() {
        let req = |agent: Option<&str>, task: Option<&str>| -> TerminalStartRequest {
            let mut b = json!({"op_id": ids::new_id(ids::IdKind::Op), "issued_at": 1, "client_id": ids::new_id(ids::IdKind::Client), "kind": if agent.is_some() { "agent" } else { "shell" }, "cols": 80, "rows": 24, "place": {"none": {}}});
            if let Some(a) = agent {
                b["agent_id"] = json!(a);
            }
            if let Some(t) = task {
                b["task"] = json!(t);
            }
            serde_json::from_value(b).unwrap()
        };
        assert_eq!(hub_core_argv(&req(None, None)), Ok(None));
        assert_eq!(hub_core_argv(&req(Some("no-such-agent"), None)).unwrap_err().1, "unknown agent");
        for word in ["update", "mcp", " doctor\n", "install@latest"] {
            assert_eq!(hub_core_argv(&req(Some("claude"), Some(word))).unwrap_err().1, "one-word task", "{word:?}");
        }
        let argv = hub_core_argv(&req(Some("claude"), Some("update the README"))).unwrap().unwrap();
        assert_eq!((&argv[..2], &argv[3..]), (&["sh".to_owned(), "-c".to_owned()][..], &["sh".to_owned(), "claude".to_owned(), "update the README".to_owned()][..]));
        assert!(hub_core_argv(&req(Some("opencode"), Some("update"))).unwrap().is_some(), "behind --prompt a word is a prompt");
    }

    /// Review S8: a placement that fails (its space removed meanwhile) labels nothing; a
    /// terminal is labelled only where the fresh document holds it.
    #[test]
    fn a_started_terminal_is_labelled_only_where_the_document_holds_it() {
        let (sp, tb, p) = (format!("sp{}", "1".repeat(32)), format!("tb{}", "2".repeat(32)), format!("p{}", "3".repeat(32)));
        let doc = json!({"spaces": [{"id": sp, "name": "a", "folder": "", "tabs": [{"id": tb, "name": "", "root": {"id": tb, "type": "row", "children": [{"id": p, "type": "block", "content": {"terminal": "t1"}}]}}]}]});
        assert_eq!(placement_target(true, Some(&doc), "t1"), Some((sp.clone(), tb.clone())));
        // A new_tab into a space that is gone: the write fails, so no labels, whatever it asked.
        let missing = Place::NewTab { space_id: format!("sp{}", "9".repeat(32)), tab_id: format!("tb{}", "8".repeat(32)), tab_name: String::new(), pane_id: format!("p{}", "7".repeat(32)) };
        let mut d = doc.clone();
        assert!(edits::apply_place(&mut d, &missing, "t2").is_err());
        assert!(missing.target(&doc).is_some(), "the requested place names a space; it is never used for labels");
        assert_eq!(placement_target(false, Some(&doc), "t2"), None);
        // Written, but the terminal is not in the fresh document (removed meanwhile), or the
        // document could not be read: no labels.
        assert_eq!(placement_target(true, Some(&doc), "t2"), None);
        assert_eq!(placement_target(true, None, "t1"), None);
    }

    /// A reviewed connector machine with a registered test link (no socket): the owner's
    /// headers, the machine id, the link and what it sends to the connector.
    pub(crate) struct Desk {
        pub(crate) st: AppState,
        pub(crate) dir: std::path::PathBuf,
        pub(crate) h: Vec<(&'static str, String)>,
        /// The owner's Hub session id.
        pub(crate) sid: String,
        pub(crate) mid: String,
        pub(crate) core: String,
        pub(crate) link: std::sync::Arc<Link>,
        pub(crate) out: tokio::sync::mpsc::Receiver<crate::link::Out>,
        pub(crate) _cmd: tokio::sync::mpsc::UnboundedReceiver<crate::link::Cmd>,
    }

    pub(crate) fn desk(name: &str) -> Desk {
        let dir = crate::db::tests::temp(name);
        let st = crate::State::for_tests(&dir, true);
        let (cookie, csrf, sid) = owner(&st);
        let (key, _) = rea_protocol::auth::KeyPair::generate();
        let dev = ids::encode_id(ids::IdKind::Device, [1; 16]);
        crate::devices::tests::insert_device(&st.db.lock(), &dev, &key, db::now_ms());
        let mid = crate::devices::machine_of(&st.db.lock(), &dev).unwrap().unwrap();
        let core = crate::machines::get(&st.db.lock(), &mid).unwrap().unwrap().core_id.unwrap();
        st.db.lock().execute("UPDATE machines SET reviewed = 1, state = 'online' WHERE id = ?1", params![mid]).unwrap();
        let (link, out, cmd) = crate::link::tests::test_link(&dev, &mid, &core, 64, None);
        st.links.register_for_tests(link.clone());
        let h = vec![("origin", "http://127.0.0.1:8787".to_owned()), ("cookie", cookie), ("x-csrf-token", csrf), ("content-type", "application/json".to_owned())];
        Desk { st, dir, h, sid, mid, core, link, out, _cmd: cmd }
    }

    impl Desk {
        /// The next request the Hub sent to the connector.
        pub(crate) async fn next(&mut self) -> rea_protocol::wire_connector::Request {
            loop {
                let o = tokio::time::timeout(Duration::from_secs(5), self.out.recv()).await.expect("a request went out").expect("open");
                if let crate::link::Out::Text(t) = o
                    && let Ok(rea_protocol::wire_connector::HubMsg::Req(r)) = serde_json::from_str(&t)
                {
                    return r;
                }
            }
        }

        pub(crate) fn nothing_sent(&mut self) -> bool {
            self.out.try_recv().is_err()
        }

        /// Sends a request through the router in its own task: (status, ETag, body).
        pub(crate) fn send(&self, method: &'static str, path: String, extra: Vec<(&'static str, String)>, body: Option<Value>) -> tokio::task::JoinHandle<(StatusCode, Option<String>, Value)> {
            let st = self.st.clone();
            let mut h = self.h.clone();
            h.extend(extra);
            tokio::spawn(async move {
                use tower::ServiceExt;
                let mut req = axum::http::Request::builder().method(method).uri(path);
                for (k, v) in &h {
                    req = req.header(*k, v.as_str());
                }
                let mut req = req.body(body.map(|b| Body::from(b.to_string())).unwrap_or_else(Body::empty)).unwrap();
                req.extensions_mut().insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))));
                let res = crate::app(st).oneshot(req).await.unwrap();
                let status = res.status();
                let etag = res.headers().get(header::ETAG).and_then(|v| v.to_str().ok()).map(str::to_owned);
                let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
                (status, etag, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
            })
        }
    }

    fn answer_err(link: &Link, id: u64, code: rea_protocol::wire_connector::ErrorCode) {
        link.answer_for_tests(rea_protocol::wire_connector::Response::err(id, code, "test"));
    }

    /// Review S8: the connector answers an op that ran past its deadline with `outcome_unknown`
    /// (it still finishes there). A start then asks `terminal.find` once and answers
    /// `202 {status:'unknown'}`, an edit answers 202 too; neither ever stores a failure a person
    /// would repeat (a second terminal), and a repeat of the op_id gets the stored 202.
    #[tokio::test]
    async fn a_connector_deadline_is_an_unknown_outcome_never_a_stored_failure() {
        use rea_protocol::wire_connector::{ErrorCode, Response as Res};
        let mut d = desk("ws-deadline");
        let path = format!("/api/v2/machines/{}/terminals", d.mid);
        let op = ids::new_id(ids::IdKind::Op);
        let body = json!({"op_id": op, "issued_at": db::now_ms(), "client_id": ids::new_id(ids::IdKind::Client), "kind": "shell", "cols": 80, "rows": 24, "place": {"none": {}}});
        let call = d.send("POST", path.clone(), vec![], Some(body.clone()));
        let r = d.next().await;
        assert_eq!((r.op.as_str(), r.op_id.as_deref()), ("terminal.start", Some(op.as_str())));
        answer_err(&d.link, r.id, ErrorCode::OutcomeUnknown);
        let f = d.next().await;
        assert_eq!((f.op.as_str(), f.params["op_id"].as_str()), ("terminal.find", Some(op.as_str())), "the start is looked up once by its rea.op label");
        d.link.answer_for_tests(Res::ok(f.id, json!({"terminal": null})));
        let (status, _, v) = call.await.unwrap();
        assert_eq!((status, v["status"].as_str(), v["op_id"].as_str()), (StatusCode::ACCEPTED, Some("unknown"), Some(op.as_str())), "{v}");
        let (status, _, v) = d.send("POST", path.clone(), vec![], Some(body)).await.unwrap();
        assert_eq!((status, v["status"].as_str()), (StatusCode::ACCEPTED, Some("unknown")), "the stored answer: {v}");
        assert!(d.nothing_sent(), "a repeat never starts again");
        // Found by its label: the start's answer, 200.
        let op2 = ids::new_id(ids::IdKind::Op);
        let call = d.send("POST", path, vec![], Some(json!({"op_id": op2, "issued_at": db::now_ms(), "client_id": ids::new_id(ids::IdKind::Client), "kind": "shell", "cols": 80, "rows": 24, "place": {"none": {}}})));
        let r = d.next().await;
        answer_err(&d.link, r.id, ErrorCode::OutcomeUnknown);
        let f = d.next().await;
        d.link.answer_for_tests(Res::ok(f.id, json!({"terminal": {"address": "t7", "pid": 42, "created_ms": 5, "placed": false, "space_id": null, "tab_id": null}})));
        let (status, _, v) = call.await.unwrap();
        assert_eq!((status, v["ref"].as_str()), (StatusCode::OK, Some(format!("{}/t7", d.core).as_str())), "{v}");
        // An edit past its deadline: 202 unknown, stored as such (never 500).
        let op3 = ids::new_id(ids::IdKind::Op);
        let path = format!("/api/v2/machines/{}/workspace/ops", d.mid);
        let edit = json!({"op_id": op3, "issued_at": db::now_ms(), "base_version": null, "edits": [{"op": "tab.rename", "tab_id": format!("tb{}", "2".repeat(32)), "name": "x"}]});
        let call = d.send("POST", path, vec![], Some(edit));
        let r = d.next().await;
        assert_eq!(r.op, "workspace.edit");
        answer_err(&d.link, r.id, ErrorCode::OutcomeUnknown);
        let (status, _, v) = call.await.unwrap();
        assert_eq!((status, v["status"].as_str()), (StatusCode::ACCEPTED, Some("unknown")), "{v}");
        let stored: String = d.st.db.lock().query_row("SELECT status FROM op_log WHERE op_id = ?1", params![op3], |r| r.get(0)).unwrap();
        assert_eq!(stored, "202");
        let _ = std::fs::remove_dir_all(&d.dir);
    }

    /// Review S8: the read-only state is part of the ETag. After the desktop turns layout edits
    /// off (same version), a GET with the editable answer's ETag gets 200 editable:false, not
    /// 304. A desktop that refuses the read (view off there) is answered 403, never with the
    /// Hub's cached copy; a desktop whose core is down is answered from the cache.
    #[tokio::test]
    async fn read_only_states_change_the_etag_and_a_refusal_is_not_served_from_the_cache() {
        use rea_protocol::wire_connector::{ErrorCode, Response as Res};
        let mut d = desk("ws-etag");
        let path = format!("/api/v2/machines/{}/workspace", d.mid);
        let doc = json!({"spaces": []});
        let get = |d: &Desk, etag: Option<&str>| d.send("GET", path.clone(), etag.map(|e| vec![("if-none-match", e.to_owned())]).unwrap_or_default(), None);
        let call = get(&d, None);
        let r = d.next().await;
        assert_eq!(r.op, "workspace.get");
        d.link.answer_for_tests(Res::ok(r.id, json!({"version": 3, "value": doc})));
        let (status, live, v) = call.await.unwrap();
        assert_eq!((status, v["editable"].as_bool(), live.as_deref()), (StatusCode::OK, Some(true), Some(format!("\"{}:3\"", d.core).as_str())), "{v}");
        // Same version, policy.changed layout_edit:false.
        let mut p = d.link.policy();
        p.capabilities.layout_edit = false;
        d.link.set_policy_for_tests(p.clone());
        let call = get(&d, live.as_deref());
        let r = d.next().await;
        d.link.answer_for_tests(Res::ok(r.id, json!({"version": 3, "value": doc})));
        let (status, ro, v) = call.await.unwrap();
        assert_eq!((status, v["editable"].as_bool(), v["read_only_reason"].as_str()), (StatusCode::OK, Some(false), Some("capability_disabled")), "{v}");
        assert_ne!(ro, live);
        let call = get(&d, ro.as_deref());
        let r = d.next().await;
        d.link.answer_for_tests(Res::ok(r.id, json!({"version": 3, "value": doc})));
        assert_eq!(call.await.unwrap().0, StatusCode::NOT_MODIFIED, "the read-only answer's own tag still matches");
        // A cached copy exists. The desktop refuses (view off there): 403, not the copy.
        d.st.db.lock().execute("INSERT INTO workspace_cache (machine_id, core_id, version, value, sha256, fetched) VALUES (?1, ?2, 2, '{\"spaces\":[]}', 'x', 1)", params![d.mid, d.core]).unwrap();
        let call = get(&d, None);
        let r = d.next().await;
        answer_err(&d.link, r.id, ErrorCode::CapabilityDisabled);
        let (status, _, v) = call.await.unwrap();
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("capability_disabled")), "{v}");
        // Its core is down: the cached copy, read-only, with its own tag.
        let call = get(&d, live.as_deref());
        let r = d.next().await;
        answer_err(&d.link, r.id, ErrorCode::CoreUnavailable);
        let (status, tag, v) = call.await.unwrap();
        assert_eq!((status, v["source"].as_str(), v["editable"].as_bool(), v["version"].as_u64()), (StatusCode::OK, Some("cache"), Some(false), Some(2)), "{v}");
        assert_eq!(tag, Some(format!("\"{}:2:cache:machine_offline\"", d.core)));
        // View consent withdrawn: the copy is deleted.
        p.capabilities.view = false;
        assert!(crate::link::forget_hidden_cache(&d.st, &d.mid, &p));
        let n: i64 = d.st.db.lock().query_row("SELECT COUNT(*) FROM workspace_cache", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 0);
        p.capabilities.view = true;
        assert!(!crate::link::forget_hidden_cache(&d.st, &d.mid, &p), "nothing to forget while it is shared");
        let _ = std::fs::remove_dir_all(&d.dir);
    }
}
