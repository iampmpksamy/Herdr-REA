//! `/api/v1`: explicit, validated operations only. Reads need a session; every change also needs
//! an allowed `Origin` and the session's CSRF token (header `x-csrf-token`). Errors are JSON
//! `{"error": {"code", "message"}}`; the response carries `x-request-id`.

use crate::auth::{self, Session};
use crate::config::valid_name;
use crate::{AppState, registry, workspace};
use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::time::Duration;

pub const MAX_BODY: usize = 256 * 1024;

pub struct ApiError(StatusCode, &'static str, String);

impl IntoResponse for ApiError {
    fn into_response(self) -> Response {
        (self.0, Json(json!({"error": {"code": self.1, "message": self.2}}))).into_response()
    }
}

pub fn err(status: StatusCode, code: &'static str, message: impl Into<String>) -> ApiError {
    ApiError(status, code, message.into())
}
fn bad(message: impl Into<String>) -> ApiError {
    err(StatusCode::BAD_REQUEST, "bad_request", message)
}
/// Internal failures are logged with detail but answered without it (no paths or core internals).
fn internal(e: anyhow::Error) -> ApiError {
    tracing::warn!("request failed: {e:#}");
    err(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Something went wrong on the gateway")
}
/// Failures the person should read (a refused path, a git message): shown as they are.
fn refused(e: anyhow::Error) -> ApiError {
    // S14 narrowing: a dotfile or dot-folder write keeps its own code.
    if e.downcast_ref::<workspace::Protected>().is_some() {
        return err(StatusCode::UNPROCESSABLE_ENTITY, "protected_path", format!("{e}"));
    }
    err(StatusCode::UNPROCESSABLE_ENTITY, "refused", format!("{e}"))
}

/// S14 narrowing: git writes on a Hub-owned machine only when `REA_GW_GIT_WRITE` names it.
fn git_write_on(st: &AppState, machine: &Option<String>) -> R<()> {
    let m = machine_of(machine);
    if st.cfg.git_write_allowed(m) { Ok(()) } else { Err(err(StatusCode::FORBIDDEN, "capability_disabled", crate::config::Config::git_write_off_message(m))) }
}
fn core_down(e: anyhow::Error) -> ApiError {
    tracing::warn!("core unavailable: {e:#}");
    err(StatusCode::SERVICE_UNAVAILABLE, "core_unavailable", "herdr-core is not reachable")
}

type R<T> = Result<T, ApiError>;

pub fn routes() -> Router<AppState> {
    Router::new()
        .route("/health", get(health))
        .route("/ready", get(ready))
        .route("/setup", get(setup_status).post(setup))
        .route("/auth/login", post(login))
        .route("/auth/logout", post(logout))
        .route("/auth/me", get(me))
        .route("/auth/password", post(password))
        .route("/sessions", get(sessions))
        .route("/sessions/{id}", delete(revoke))
        .route("/admin/info", get(admin_info))
        .route("/machines", get(machines).post(add_machine))
        .route("/machines/{name}/connect", post(connect_machine))
        .route("/machines/{name}", delete(remove_machine))
        .route("/terminals", get(terminals).post(start_terminal))
        .route("/terminals/{*address}", delete(kill_terminal))
        .route("/attach/{*address}", get(crate::ws::attach))
        .route("/agents", get(agents))
        .route("/files/roots", get(roots))
        .route("/files/list", get(list))
        .route("/files/preview", get(preview))
        .route("/files/change", post(change))
        .route("/git/status", get(git_status))
        .route("/git/diff", get(git_diff))
        .route("/git/stage", post(git_stage))
        .route("/git/commit", post(git_commit))
        .route("/git/worktrees", get(git_worktrees))
}

// ---- guards ---------------------------------------------------------------------------------

fn cookie<'a>(headers: &'a HeaderMap, name: &str) -> Option<&'a str> {
    headers.get_all(header::COOKIE).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(';')).find_map(|c| {
        let (k, v) = c.trim().split_once('=')?;
        (k == name).then_some(v)
    })
}

/// A browser sends `Origin` on every cross-site-capable request; it must be one we serve.
pub fn origin_ok(st: &AppState, headers: &HeaderMap) -> bool {
    headers.get(header::ORIGIN).and_then(|o| o.to_str().ok()).is_some_and(|o| st.cfg.origins.iter().any(|a| a == o))
}

fn auth_scheme(v: &HeaderValue) -> Option<String> {
    v.to_str().ok().map(|v| v.split_whitespace().next().unwrap_or("").to_ascii_lowercase())
}

/// A device credential on a client API (M08, TM-10): an `x-rea-device*` header, or an
/// `Authorization` header with a device scheme (`Rea-Device`, `Signature`, `Ed25519`, and M10's
/// `Rea-Mobile`). Client APIs take the owner's cookie session only. Refused on every cookie
/// route of `/api/v1` and `/api/v2`. (`Basic` and, on `/api/v1`, `Bearer` headers that a reverse
/// proxy or forward-auth layer passes upstream are left alone, as in 0.7.0.)
///
/// M10 (ADR-21): the one exception is a `Rea-Mobile` request that mobile.rs `guard` verified for
/// a route on its list. The guards below take that request's task-local context before they
/// look at any header, so they never reach this check for it. Anywhere else (`/api/v1`, a route
/// the middleware does not cover, a socket's re-check) the scheme is refused here.
pub fn device_credential(headers: &HeaderMap) -> bool {
    headers.keys().any(|k| k.as_str().starts_with("x-rea-device"))
        || headers.get_all(header::AUTHORIZATION).iter().any(|v| auth_scheme(v).is_some_and(|s| matches!(s.as_str(), "rea-device" | "signature" | "ed25519" | "rea-mobile")))
}

/// `/api/v2` only: a `Bearer` scheme (reserved there for future mobile clients) or an
/// `Authorization` header that is not text. `/api/v1` keeps 0.7.0's behaviour for these (a
/// forward-auth proxy such as oauth2-proxy may pass a bearer token upstream).
pub fn bearer_credential(headers: &HeaderMap) -> bool {
    headers.get_all(header::AUTHORIZATION).iter().any(|v| auth_scheme(v).is_none_or(|s| s == "bearer"))
}

/// The answer to a refused device (or, on `/api/v2`, bearer) credential.
pub fn device_credential_refused() -> ApiError {
    err(StatusCode::UNAUTHORIZED, "device_credential_refused", "Device credentials are not accepted here; sign in as the owner")
}

pub fn session(st: &AppState, headers: &HeaderMap) -> R<Session> {
    // M10: a verified mobile request (mobile.rs `guard`, listed routes only).
    if let Some(m) = crate::mobile::current() {
        return Ok(m.session());
    }
    if device_credential(headers) {
        return Err(device_credential_refused());
    }
    let token = cookie(headers, st.cfg.cookie_name()).ok_or_else(|| err(StatusCode::UNAUTHORIZED, "unauthenticated", "Sign in first"))?;
    st.auth.session(token).map_err(internal)?.ok_or_else(|| err(StatusCode::UNAUTHORIZED, "unauthenticated", "Your session ended; sign in again"))
}

/// [`session`] without refreshing the session's idle clock (M08 S5, TM-12): the 30 s re-check of
/// open sockets, so an open page by itself never keeps a session alive.
pub fn session_peek(st: &AppState, headers: &HeaderMap) -> R<Session> {
    if let Some(m) = crate::mobile::current() {
        return Ok(m.session());
    }
    if device_credential(headers) {
        return Err(device_credential_refused());
    }
    let token = cookie(headers, st.cfg.cookie_name()).ok_or_else(|| err(StatusCode::UNAUTHORIZED, "unauthenticated", "Sign in first"))?;
    st.auth.session_peek(token).map_err(internal)?.ok_or_else(|| err(StatusCode::UNAUTHORIZED, "unauthenticated", "Your session ended; sign in again"))
}

/// For changes: a session, an allowed Origin, and that session's CSRF token.
pub fn change_guard(st: &AppState, headers: &HeaderMap) -> R<Session> {
    // M10: a verified mobile request needs no Origin and no CSRF token: its signature covers the
    // method, the route and the body, and mobile.rs `guard` refused any cookie or Origin.
    if let Some(m) = crate::mobile::current() {
        return Ok(m.session());
    }
    // M08: a device credential is refused as such (401) before the Origin check.
    if device_credential(headers) {
        return Err(device_credential_refused());
    }
    if !origin_ok(st, headers) {
        return Err(err(StatusCode::FORBIDDEN, "bad_origin", "Request from an origin this gateway does not serve"));
    }
    let s = session(st, headers)?;
    let sent = headers.get("x-csrf-token").and_then(|v| v.to_str().ok()).unwrap_or("");
    if !auth::same(sent, &s.csrf) {
        return Err(err(StatusCode::FORBIDDEN, "bad_csrf", "Missing or wrong CSRF token"));
    }
    Ok(s)
}

fn set_cookie(st: &AppState, value: &str, max_age: u64) -> HeaderValue {
    let secure = if st.cfg.cookie_secure { "; Secure" } else { "" };
    HeaderValue::from_str(&format!("{}={value}; Path=/; HttpOnly; SameSite=Strict; Max-Age={max_age}{secure}", st.cfg.cookie_name())).unwrap()
}

// ---- health, setup, auth --------------------------------------------------------------------

async fn health() -> Json<Value> {
    Json(json!({"status": "ok"}))
}

async fn ready(State(st): State<AppState>) -> Response {
    let ok = st.core.get().await.is_ok();
    let code = if ok { StatusCode::OK } else { StatusCode::SERVICE_UNAVAILABLE };
    (code, Json(json!({"ready": ok}))).into_response()
}

async fn setup_status(State(st): State<AppState>) -> R<Json<Value>> {
    Ok(Json(json!({"needs_setup": st.auth.needs_setup().map_err(internal)?})))
}

#[derive(Deserialize)]
struct SetupBody {
    token: String,
    username: String,
    password: String,
}

async fn setup(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Json(b): Json<SetupBody>) -> R<Json<Value>> {
    if !origin_ok(&st, &headers) {
        return Err(err(StatusCode::FORBIDDEN, "bad_origin", "Request from an origin this gateway does not serve"));
    }
    // M08: the real client behind a trusted proxy (REA_GW_TRUSTED_PROXIES), else the peer.
    if st.auth.rate_limited(crate::proxy::of(&st.cfg, peer, &headers)) {
        return Err(err(StatusCode::TOO_MANY_REQUESTS, "rate_limited", "Too many attempts; wait ten minutes"));
    }
    if !valid_name(&b.username) {
        return Err(bad("Use letters, digits, - _ or . for the name (up to 64)"));
    }
    if let Some(p) = auth::password_problem(&b.password) {
        return Err(bad(p));
    }
    let (token, user, pw) = (b.token, b.username, b.password);
    let st2 = st.clone();
    tokio::task::spawn_blocking(move || st2.auth.setup(&token, &user, &pw))
        .await
        .map_err(|e| internal(e.into()))?
        .map_err(|_| err(StatusCode::FORBIDDEN, "setup_refused", "Wrong setup token, or the gateway is already set up"))?;
    Ok(Json(json!({"ok": true})))
}

#[derive(Deserialize)]
struct LoginBody {
    username: String,
    password: String,
}

async fn login(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Json(b): Json<LoginBody>) -> R<Response> {
    if !origin_ok(&st, &headers) {
        return Err(err(StatusCode::FORBIDDEN, "bad_origin", "Request from an origin this gateway does not serve"));
    }
    // M08: the real client behind a trusted proxy, so one address's failures never lock out
    // everyone behind the same tunnel (TM-28).
    let ip = crate::proxy::of(&st.cfg, peer, &headers);
    if st.auth.rate_limited(ip) {
        return Err(err(StatusCode::TOO_MANY_REQUESTS, "rate_limited", "Too many failed sign-ins; wait ten minutes"));
    }
    if b.password.len() > auth::MAX_PASSWORD || b.username.len() > 64 {
        return Err(bad("Too long"));
    }
    let ua = headers.get(header::USER_AGENT).and_then(|v| v.to_str().ok()).unwrap_or("").to_owned();
    let st2 = st.clone();
    let result = tokio::task::spawn_blocking(move || st2.auth.login(&b.username, &b.password, ip, &ua)).await.map_err(|e| internal(e.into()))?.map_err(internal)?;
    let Some((token, s)) = result else {
        return Err(err(StatusCode::UNAUTHORIZED, "bad_credentials", "Wrong name or password"));
    };
    let mut res = Json(json!({"username": s.username, "csrf": s.csrf})).into_response();
    res.headers_mut().insert(header::SET_COOKIE, set_cookie(&st, &token, st.cfg.session_max));
    Ok(res)
}

async fn logout(State(st): State<AppState>, headers: HeaderMap) -> R<Response> {
    let s = change_guard(&st, &headers)?;
    st.auth.revoke(&s.id).map_err(internal)?;
    let mut res = Json(json!({"ok": true})).into_response();
    res.headers_mut().insert(header::SET_COOKIE, set_cookie(&st, "", 0));
    Ok(res)
}

async fn me(State(st): State<AppState>, headers: HeaderMap) -> R<Json<Value>> {
    let s = session(&st, &headers)?;
    Ok(Json(json!({"username": s.username, "csrf": s.csrf})))
}

#[derive(Deserialize)]
struct PasswordBody {
    current: String,
    new: String,
}

async fn password(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Json(b): Json<PasswordBody>) -> R<Json<Value>> {
    let s = change_guard(&st, &headers)?;
    // M08 (review finding): a wrong current password counts like a failed sign-in for this
    // address, so a stolen or unattended session cannot guess the password without limit.
    let ip = crate::proxy::of(&st.cfg, peer, &headers);
    if st.auth.rate_limited(ip) {
        return Err(err(StatusCode::TOO_MANY_REQUESTS, "rate_limited", "Too many wrong passwords; wait ten minutes"));
    }
    if b.current.len() > auth::MAX_PASSWORD {
        return Err(bad("Too long"));
    }
    if let Some(p) = auth::password_problem(&b.new) {
        return Err(bad(p));
    }
    let st2 = st.clone();
    let ok = tokio::task::spawn_blocking(move || st2.auth.change_password(&s.id, &b.current, &b.new, ip)).await.map_err(|e| internal(e.into()))?.map_err(internal)?;
    if !ok {
        return Err(err(StatusCode::FORBIDDEN, "bad_credentials", "The current password is wrong"));
    }
    Ok(Json(json!({"ok": true, "other_sessions": "revoked"})))
}

async fn sessions(State(st): State<AppState>, headers: HeaderMap) -> R<Json<Value>> {
    let s = session(&st, &headers)?;
    Ok(Json(json!({"sessions": st.auth.sessions(&s.id).map_err(internal)?})))
}

async fn revoke(State(st): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> R<Json<Value>> {
    change_guard(&st, &headers)?;
    if id.len() != 64 || !id.bytes().all(|b| b.is_ascii_hexdigit()) {
        return Err(bad("Not a session id"));
    }
    let done = st.auth.revoke(&id).map_err(internal)?;
    // Its terminals' WebSockets notice within their next session check.
    Ok(Json(json!({"revoked": done})))
}

async fn admin_info(State(st): State<AppState>, headers: HeaderMap) -> R<Json<Value>> {
    session(&st, &headers)?;
    let core = match st.core.get().await {
        Ok(c) => {
            let status = c.call("server.status", json!({}), Duration::from_secs(10)).await.unwrap_or(Value::Null);
            json!({"connected": true, "version": c.hello["version"], "generation": c.hello["generation"],
                   "session": st.core.session(), "live": status["live"], "uptime_ms": status["uptime_ms"]})
        }
        Err(_) => json!({"connected": false, "session": st.core.session()}),
    };
    let audit: Vec<Value> = st.auth.audit_tail(20).map_err(internal)?.into_iter().map(|(ts, e, d)| json!({"ts": ts, "event": e, "detail": d})).collect();
    Ok(Json(json!({
        "gateway": env!("CARGO_PKG_VERSION"),
        "core": core,
        "origins": st.cfg.origins,
        "roots": st.cfg.roots.iter().map(|r| json!({"machine": r.machine, "path": r.path})).collect::<Vec<_>>(),
        "cookie_secure": st.cfg.cookie_secure,
        "terminal_connections": st.terminals.in_use(),
        "audit": audit,
    })))
}

// ---- machines, terminals, agents ------------------------------------------------------------

async fn machines(State(st): State<AppState>, headers: HeaderMap) -> R<Json<Value>> {
    session(&st, &headers)?;
    let c = st.core.get().await.map_err(core_down)?;
    let list = c.call("machine.list", json!({}), Duration::from_secs(15)).await.map_err(internal)?;
    Ok(Json(json!({"local": {"name": null, "label": "This computer"}, "machines": list["machines"]})))
}

/// An ssh target as herdr-core takes it: `alias`, `user@host` or `user@host:port`. Never an
/// option (`-o…`), a path, spaces or shell characters; OpenSSH still checks the host key.
pub fn valid_target(t: &str) -> bool {
    !t.is_empty() && t.len() <= 255 && !t.starts_with('-') && t.chars().all(|c| c.is_ascii_alphanumeric() || "._-@:[]".contains(c))
}

#[derive(Deserialize)]
struct AddMachine {
    target: String,
    name: Option<String>,
}

/// Adds a machine through herdr-core (system OpenSSH, its config, keys and known_hosts). An
/// unknown or changed host key is refused; the browser cannot accept a key.
async fn add_machine(State(st): State<AppState>, headers: HeaderMap, Json(b): Json<AddMachine>) -> R<Json<Value>> {
    change_guard(&st, &headers)?;
    if !valid_target(&b.target) {
        return Err(bad("Use an ssh alias, user@host or user@host:port"));
    }
    let name = b.name.filter(|n| !n.is_empty());
    if name.as_deref().is_some_and(|n| !valid_name(n)) {
        return Err(bad("Use letters, digits, - _ or . for the name"));
    }
    let c = st.core.get().await.map_err(core_down)?;
    let r = c.call("machine.add", json!({"target": b.target, "name": name}), Duration::from_secs(60)).await.map_err(refused)?;
    Ok(Json(json!({"machine": r})))
}

async fn connect_machine(State(st): State<AppState>, headers: HeaderMap, Path(name): Path<String>) -> R<Json<Value>> {
    change_guard(&st, &headers)?;
    if !valid_name(&name) {
        return Err(bad("Unknown machine"));
    }
    let c = st.core.get().await.map_err(core_down)?;
    let r = c.call("machine.connect", json!({"machine": name}), Duration::from_secs(60)).await.map_err(refused)?;
    Ok(Json(json!({"result": r})))
}

/// Forgets a machine (its terminals keep running there). Needs `?confirm=remove`.
async fn remove_machine(State(st): State<AppState>, headers: HeaderMap, Path(name): Path<String>, Query(q): Query<Confirm>) -> R<Json<Value>> {
    change_guard(&st, &headers)?;
    if !valid_name(&name) {
        return Err(bad("Unknown machine"));
    }
    if q.confirm.as_deref() != Some("remove") {
        return Err(bad("Removing a machine needs ?confirm=remove"));
    }
    let c = st.core.get().await.map_err(core_down)?;
    c.call("machine.rm", json!({"machine": name}), Duration::from_secs(30)).await.map_err(refused)?;
    Ok(Json(json!({"removed": name})))
}

async fn terminals(State(st): State<AppState>, headers: HeaderMap) -> R<Json<Value>> {
    session(&st, &headers)?;
    let c = st.core.get().await.map_err(core_down)?;
    let list = c.call("terminal.list", json!({}), Duration::from_secs(15)).await.map_err(internal)?;
    // What the browser needs; never the environment or full records.
    let terms: Vec<Value> = list["terminals"]
        .as_array()
        .into_iter()
        .flatten()
        .map(|t| {
            json!({"address": t["address"], "name": t["name"], "cwd": t["cwd"], "state": t["state"], "status": t["status"],
                   "title": t["title"], "argv0": t["argv"].get(0), "foreground": t["foreground"].get("name"),
                   "labels": t["labels"], "created_ms": t["created_ms"], "pid": t["pid"]})
        })
        .collect();
    Ok(Json(json!({"terminals": terms, "machines": list["machines"]})))
}

pub fn valid_address(a: &str) -> bool {
    !a.is_empty() && a.len() <= 128 && !a.starts_with('-') && a.split('/').all(|p| !p.is_empty() && p != "." && p != "..") && a.chars().all(|c| c.is_ascii_alphanumeric() || "-_./".contains(c))
}

#[derive(Deserialize)]
struct StartBody {
    /// "shell" or "agent".
    kind: String,
    agent: Option<String>,
    task: Option<String>,
    machine: Option<String>,
    cwd: Option<String>,
    name: Option<String>,
    cols: Option<u16>,
    rows: Option<u16>,
}

async fn start_terminal(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Json(b): Json<StartBody>) -> R<Json<Value>> {
    change_guard(&st, &headers)?;
    let machine = b.machine.filter(|m| !m.is_empty());
    if machine.as_deref().is_some_and(|m| !valid_name(m)) {
        return Err(bad("Unknown machine"));
    }
    if let Some(cwd) = &b.cwd
        && (!cwd.starts_with('/') || cwd.contains('\0') || cwd.len() > 4096)
    {
        return Err(bad("The folder must be an absolute path"));
    }
    let name = b.name.filter(|n| !n.trim().is_empty());
    if name.as_deref().is_some_and(|n| n.len() > 80 || n.chars().any(char::is_control)) {
        return Err(bad("Bad terminal name"));
    }
    // TM-25 (S11-S14 integration review): the task rules of /api/v2 and the connector (4 KiB or
    // less, never a leading '-', no control characters but newline and tab), and for an agent
    // without a task flag never one word; a refused agent start is audited
    // (`terminal_start_refused`, detail `v1 <agent_id|-> <why>`, never the task).
    let ip = crate::proxy::of(&st.cfg, peer, &headers).to_string();
    let is_agent = b.kind == "agent";
    let refuse = |why: &str, m: String| {
        if is_agent {
            crate::workspace_ops::audit_refused_agent(&st, &ip, "v1", b.agent.as_deref(), why);
        }
        bad(m)
    };
    if let Some(t) = b.task.as_deref()
        && let Err(m) = rea_protocol::wire_connector::check_task(t)
    {
        return Err(refuse(if t.trim_start().starts_with('-') { "task flag" } else { "invalid request" }, format!("The first message: {m}")));
    }
    // The argv comes only from the registry: a client never names an executable.
    let argv: Option<Vec<String>> = match b.kind.as_str() {
        "shell" => None,
        "agent" => {
            let a = b.agent.as_deref().ok_or_else(|| refuse("unknown agent", "Unknown agent".into()))?;
            // In that machine's own shell, as the desktop does (finds ~/.local/bin, nvm, ...).
            Some(crate::workspace_ops::agent_argv(a, b.task.as_deref()).map_err(|(m, why)| refuse(why, m.into()))?)
        }
        _ => return Err(bad("kind must be shell or agent")),
    };
    // A machine the registry holds is never started on (as /api/v2 through endpoint::resolve).
    v1_machine(&st, machine.as_deref()).1?;
    let c = st.core.get().await.map_err(core_down)?;
    let mut params = json!({
        "cwd": b.cwd, "on": machine, "keep": true, "name": name,
        "env": {"TERM": "xterm-256color", "COLORTERM": "truecolor", "TERM_PROGRAM": "herdr-rea-web"},
        "labels": {"rea.client": "web"},
        "size": {"cols": b.cols.unwrap_or(120).clamp(10, 500), "rows": b.rows.unwrap_or(32).clamp(4, 300)},
    });
    if let Some(argv) = argv {
        params["argv"] = json!(argv);
    }
    let r = c.call("terminal.run", params, Duration::from_secs(60)).await.map_err(refused)?;
    Ok(Json(json!({"address": r["address"], "state": r["state"], "pid": r["pid"]})))
}

/// The registry machine an `/api/v1` request names (a Hub-core alias, or none for the Hub's own
/// core): its id when the registry has one (for the audit), and the hold `/api/v2` answers when
/// the registry holds it (S11-S14 integration review; [`crate::endpoint::alias_route`]). S14
/// review round 4: the reads (files list and preview, git status, diff and worktrees, the agents
/// check that runs the machine's login shell) check it too, before anything runs there.
fn v1_machine(st: &AppState, machine: Option<&str>) -> (Option<String>, R<()>) {
    match machine {
        None => (st.watch.hub().map(|(_, m)| m), Ok(())),
        Some(alias) => match crate::endpoint::alias_route(st, alias) {
            Ok(id) => (id, Ok(())),
            Err(e) => {
                let id = crate::machines::hub_ssh_by_alias(&st.db.lock(), alias).ok().flatten().map(|r| r.id);
                (id, Err(err(e.status(), e.code(), e.message())))
            }
        },
    }
}

/// The M07 write routes are audited as their `/api/v2` counterparts are (S11-S14 integration
/// review, TM-27): `file_changed` / `git_changed`, detail `v1 <op> <status>` (the route has no
/// op_id), never a path, a name or a message. A request the hold refused is audited too.
fn audit_v1<T>(st: &AppState, ip: &str, event: &'static str, machine_id: Option<&str>, op: &str, r: &R<T>) {
    let status = match r {
        Ok(_) => StatusCode::OK,
        Err(e) => e.0,
    };
    let _ = crate::db::audit(&st.db.lock(), &crate::db::Audit { event, detail: &format!("v1 {op} {}", status.as_u16()), actor: "owner", machine_id, ip });
}

/// The ops `POST /api/v1/files/change` takes (the desktop's REMOTE script), for the audit.
const V1_FILE_OPS: [&str; 6] = ["new-file", "new-folder", "rename", "move", "duplicate", "delete"];

#[derive(Deserialize)]
struct Confirm {
    confirm: Option<String>,
}

/// Ends a program: only on explicit request with `?confirm=end`, never on browser close.
async fn kill_terminal(State(st): State<AppState>, headers: HeaderMap, Path(address): Path<String>, Query(q): Query<Confirm>) -> R<Json<Value>> {
    change_guard(&st, &headers)?;
    if !valid_address(&address) {
        return Err(bad("Not a terminal address"));
    }
    if q.confirm.as_deref() != Some("end") {
        return Err(bad("Ending a terminal needs ?confirm=end"));
    }
    let c = st.core.get().await.map_err(core_down)?;
    let r = c.call("terminal.kill", json!({"terminal": address}), Duration::from_secs(30)).await.map_err(refused)?;
    Ok(Json(json!({"result": r})))
}

#[derive(Deserialize)]
struct MachineQ {
    machine: Option<String>,
}

/// The registry, each marked installed only when the selected machine's shell finds it.
async fn agents(State(st): State<AppState>, headers: HeaderMap, Query(q): Query<MachineQ>) -> R<Json<Value>> {
    session(&st, &headers)?;
    let machine = q.machine.filter(|m| !m.is_empty());
    if machine.as_deref().is_some_and(|m| !valid_name(m)) {
        return Err(bad("Unknown machine"));
    }
    // S14 review round 4: a held machine's login shell is never run (as the writes).
    v1_machine(&st, machine.as_deref()).1?;
    let c = st.core.get().await.map_err(core_down)?;
    let cmds: Vec<&str> = registry::AGENTS.iter().map(|a| a.run[0].as_str()).collect();
    // The desktop's check: that machine's login+interactive shell; names are arguments, not code.
    let argv = registry::check(cmds.iter().map(|s| s.to_string()).collect());
    let (found, checked) = match workspace::exec(&c, machine.as_deref(), argv, None, 20).await {
        Ok((0, out, _)) => {
            let text = String::from_utf8_lossy(&out).into_owned();
            let complete = text.contains("herdr-check-complete");
            (text.lines().filter_map(|l| l.strip_prefix("herdr-has:")).map(str::to_owned).collect::<Vec<_>>(), complete)
        }
        _ => (Vec::new(), false),
    };
    let list: Vec<Value> = registry::AGENTS
        .iter()
        .map(|a| json!({"id": a.id, "name": a.name, "installed": checked.then(|| found.contains(&a.run[0])), "first_message_flag": a.task_flag.first()}))
        .collect();
    Ok(Json(json!({"machine": machine, "checked": checked, "agents": list})))
}

// ---- files and git --------------------------------------------------------------------------

async fn roots(State(st): State<AppState>, headers: HeaderMap) -> R<Json<Value>> {
    session(&st, &headers)?;
    Ok(Json(json!({"roots": st.cfg.roots.iter().map(|r| json!({"machine": r.machine, "path": r.path})).collect::<Vec<_>>()})))
}

#[derive(Deserialize)]
struct PathQ {
    machine: Option<String>,
    path: String,
    staged: Option<bool>,
    file: Option<String>,
}

fn machine_of(m: &Option<String>) -> Option<&str> {
    m.as_deref().filter(|m| !m.is_empty())
}

async fn list(State(st): State<AppState>, headers: HeaderMap, Query(q): Query<PathQ>) -> R<Json<Value>> {
    session(&st, &headers)?;
    v1_machine(&st, machine_of(&q.machine)).1?;
    let root = workspace::root_for(&st.cfg.roots, machine_of(&q.machine), &q.path).map_err(refused)?.clone();
    let c = st.core.get().await.map_err(core_down)?;
    let (entries, truncated) = workspace::list(&c, &root, &q.path).await.map_err(refused)?;
    Ok(Json(json!({"path": q.path, "entries": entries, "truncated": truncated})))
}

async fn preview(State(st): State<AppState>, headers: HeaderMap, Query(q): Query<PathQ>) -> R<Json<Value>> {
    session(&st, &headers)?;
    v1_machine(&st, machine_of(&q.machine)).1?;
    let root = workspace::root_for(&st.cfg.roots, machine_of(&q.machine), &q.path).map_err(refused)?.clone();
    let c = st.core.get().await.map_err(core_down)?;
    let bytes = workspace::preview(&c, &root, &q.path).await.map_err(refused)?;
    let binary = bytes.iter().take(8192).any(|b| *b == 0);
    Ok(Json(json!({
        "path": q.path, "binary": binary, "truncated": bytes.len() >= workspace::PREVIEW_MAX,
        // Text only, as data: the browser renders it as text, never as HTML.
        "text": if binary { Value::Null } else { json!(String::from_utf8_lossy(&bytes)) },
    })))
}

#[derive(Deserialize)]
struct ChangeBody {
    machine: Option<String>,
    op: String,
    path: String,
    to: Option<String>,
}

async fn change(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Json(b): Json<ChangeBody>) -> R<Json<Value>> {
    change_guard(&st, &headers)?;
    let ip = crate::proxy::of(&st.cfg, peer, &headers).to_string();
    let (machine_id, held) = v1_machine(&st, machine_of(&b.machine));
    let r = match held {
        Ok(()) => {
            async {
                let root = workspace::root_for(&st.cfg.roots, machine_of(&b.machine), &b.path).map_err(refused)?.clone();
                // S14 narrowing: a dotfile or dot-folder is refused before the core is asked
                // (`workspace::change` checks again).
                workspace::check_write(&root, &b.path).map_err(refused)?;
                if let Some(t) = b.to.as_deref().filter(|t| workspace::root_for(std::slice::from_ref(&root), root.machine.as_deref(), t).is_ok()) {
                    workspace::check_write(&root, t).map_err(refused)?;
                }
                let c = st.core.get().await.map_err(core_down)?;
                let path = workspace::change(&c, &root, &st.cfg.roots, &b.op, &b.path, b.to.as_deref()).await.map_err(refused)?;
                Ok::<_, ApiError>(Json(json!({"path": path})))
            }
            .await
        }
        Err(e) => Err(e),
    };
    let op = if V1_FILE_OPS.contains(&b.op.as_str()) { b.op.as_str() } else { "invalid" };
    audit_v1(&st, &ip, "file_changed", machine_id.as_deref(), &format!("files.{op}"), &r);
    r
}

async fn git_status(State(st): State<AppState>, headers: HeaderMap, Query(q): Query<PathQ>) -> R<Json<Value>> {
    session(&st, &headers)?;
    v1_machine(&st, machine_of(&q.machine)).1?;
    let root = git_root(&st, &q.machine, &q.path)?;
    let c = st.core.get().await.map_err(core_down)?;
    Ok(Json(workspace::git_status(&c, &root, &st.cfg.roots).await.map_err(refused)?))
}

/// Git runs in a configured root itself (`path` = the root), so `-C` is never client-chosen.
fn git_root(st: &AppState, machine: &Option<String>, path: &str) -> R<crate::config::Root> {
    let root = workspace::root_for(&st.cfg.roots, machine_of(machine), path).map_err(refused)?;
    if root.path != path {
        return Err(bad("Use the workspace folder itself for Git"));
    }
    Ok(root.clone())
}

async fn git_diff(State(st): State<AppState>, headers: HeaderMap, Query(q): Query<PathQ>) -> R<Json<Value>> {
    session(&st, &headers)?;
    v1_machine(&st, machine_of(&q.machine)).1?;
    let root = git_root(&st, &q.machine, &q.path)?;
    let file = q.file.ok_or_else(|| bad("Which file?"))?;
    let c = st.core.get().await.map_err(core_down)?;
    let (diff, _) = workspace::git_diff(&c, &root, &st.cfg.roots, &file, q.staged.unwrap_or(false)).await.map_err(refused)?;
    Ok(Json(json!({"diff": diff})))
}

#[derive(Deserialize)]
struct StageBody {
    machine: Option<String>,
    root: String,
    file: String,
    stage: bool,
}

async fn git_stage(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Json(b): Json<StageBody>) -> R<Json<Value>> {
    change_guard(&st, &headers)?;
    let ip = crate::proxy::of(&st.cfg, peer, &headers).to_string();
    let (machine_id, held) = v1_machine(&st, machine_of(&b.machine));
    let r = match held {
        Ok(()) => {
            async {
                git_write_on(&st, &b.machine)?;
                let root = git_root(&st, &b.machine, &b.root)?;
                let c = st.core.get().await.map_err(core_down)?;
                workspace::git_stage(&c, &root, &st.cfg.roots, &b.file, b.stage).await.map_err(refused)?;
                Ok::<_, ApiError>(Json(json!({"ok": true})))
            }
            .await
        }
        Err(e) => Err(e),
    };
    audit_v1(&st, &ip, "git_changed", machine_id.as_deref(), if b.stage { "git.stage" } else { "git.unstage" }, &r);
    r
}

#[derive(Deserialize)]
struct CommitBody {
    machine: Option<String>,
    root: String,
    message: String,
}

async fn git_commit(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Json(b): Json<CommitBody>) -> R<Json<Value>> {
    change_guard(&st, &headers)?;
    let ip = crate::proxy::of(&st.cfg, peer, &headers).to_string();
    let (machine_id, held) = v1_machine(&st, machine_of(&b.machine));
    let r = match held {
        Ok(()) => {
            async {
                git_write_on(&st, &b.machine)?;
                let root = git_root(&st, &b.machine, &b.root)?;
                let c = st.core.get().await.map_err(core_down)?;
                let commit = workspace::git_commit(&c, &root, &st.cfg.roots, &b.message).await.map_err(refused)?;
                Ok::<_, ApiError>(Json(json!({"commit": commit})))
            }
            .await
        }
        Err(e) => Err(e),
    };
    audit_v1(&st, &ip, "git_changed", machine_id.as_deref(), "git.commit", &r);
    r
}

async fn git_worktrees(State(st): State<AppState>, headers: HeaderMap, Query(q): Query<PathQ>) -> R<Json<Value>> {
    session(&st, &headers)?;
    v1_machine(&st, machine_of(&q.machine)).1?;
    let root = git_root(&st, &q.machine, &q.path)?;
    let c = st.core.get().await.map_err(core_down)?;
    Ok(Json(json!({"worktrees": workspace::worktrees(&c, &root, &st.cfg.roots).await.map_err(refused)?})))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn terminal_addresses_are_names_not_paths_or_options() {
        for ok in ["t1", "t12b", "rea-m07-a/t3"] {
            assert!(valid_address(ok), "{ok}");
        }
        for bad in ["", "-t1", "../t1", "t1/..", "a//b", "t1;rm", "t 1"] {
            assert!(!valid_address(bad), "{bad}");
        }
    }

    #[test]
    fn ssh_targets_cannot_be_options_or_shell() {
        for ok in ["vps", "rea@127.0.0.1:2222", "box-1.lan", "u@[::1]:22"] {
            assert!(valid_target(ok), "{ok}");
        }
        for bad in ["-oProxyCommand=sh", "a b", "a;b", "$(x)", "a|b", "/path", ""] {
            assert!(!valid_target(bad), "{bad}");
        }
    }

    #[test]
    fn device_credentials_are_recognised_and_proxy_basic_auth_is_not() {
        let mut h = HeaderMap::new();
        assert!(!device_credential(&h) && !bearer_credential(&h));
        h.insert(header::AUTHORIZATION, HeaderValue::from_static("Basic dXNlcjpwYXNz"));
        assert!(!device_credential(&h) && !bearer_credential(&h), "a reverse proxy's basic auth passes through");
        for v in ["Rea-Device dv_x sig", "Signature keyId=x", "ed25519 x"] {
            h.insert(header::AUTHORIZATION, HeaderValue::from_static(v));
            assert!(device_credential(&h), "{v}");
        }
        // Bearer: refused on /api/v2 only; /api/v1 keeps 0.7.0's behaviour (forward-auth proxies).
        for v in ["Bearer abc", "bearer abc"] {
            h.insert(header::AUTHORIZATION, HeaderValue::from_static(v));
            assert!(!device_credential(&h) && bearer_credential(&h), "{v}");
        }
        h.insert(header::AUTHORIZATION, HeaderValue::from_bytes(b"\xffbinary").unwrap());
        assert!(!device_credential(&h) && bearer_credential(&h), "not text: refused on /api/v2 only");
        let mut h = HeaderMap::new();
        h.insert("x-rea-device-id", HeaderValue::from_static("dv_x"));
        assert!(device_credential(&h));
    }

    #[test]
    fn cookies_are_found_by_exact_name() {
        let mut h = HeaderMap::new();
        h.insert(header::COOKIE, HeaderValue::from_static("x_rea_session=evil; __Host-rea_session=good; other=1"));
        assert_eq!(cookie(&h, "__Host-rea_session"), Some("good"));
        assert_eq!(cookie(&h, "rea_session"), None);
    }

    // ---- S11-S14 integration review: TM-25, the registry's holds and the audit on /api/v1 -------

    fn owner(st: &AppState) -> (String, String) {
        let t = std::fs::read_to_string(st.auth.ensure_setup_token().unwrap().unwrap()).unwrap();
        st.auth.setup(t.trim(), "owner", "correct horse battery").unwrap();
        let (token, s) = st.auth.login("owner", "correct horse battery", "127.0.0.1".parse().unwrap(), "test").unwrap().unwrap();
        (format!("{}={token}", st.cfg.cookie_name()), s.csrf)
    }

    async fn post(st: &AppState, cookie: &str, csrf: &str, path: &str, body: Value) -> (StatusCode, Value) {
        use tower::ServiceExt;
        let mut req = axum::http::Request::builder()
            .method("POST")
            .uri(path)
            .header("origin", "http://127.0.0.1:8787")
            .header("cookie", cookie)
            .header("x-csrf-token", csrf)
            .header("content-type", "application/json")
            .body(axum::body::Body::from(body.to_string()))
            .unwrap();
        req.extensions_mut().insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))));
        let res = crate::app(st.clone()).oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    fn audit_rows(st: &AppState, event: &str) -> Vec<(String, Option<String>)> {
        st.db.lock().prepare("SELECT detail, machine_id FROM audit WHERE event = ?1").unwrap().query_map([event], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect()
    }

    /// TM-25 on the M07 start route (S11-S14 integration review finding 1): the task rules of
    /// `/api/v2` and the connector (4 KiB, no leading '-', no control characters), no one-word task
    /// for an agent without a task flag, and each refusal audited (`terminal_start_refused`,
    /// `v1 <agent> <why>`) without the task. Nothing refused reaches the core.
    #[tokio::test]
    async fn the_m07_start_refuses_task_flags_and_one_word_tasks_and_audits_them() {
        let dir = crate::db::tests::temp("v1-start");
        let st = crate::State::for_tests(&dir, false);
        let (cookie, csrf) = owner(&st);
        let long = "a ".repeat(2100);
        let cases = [
            (json!({"kind": "agent", "agent": "claude", "task": "--dangerously-skip-permissions"}), "v1 claude task flag"),
            (json!({"kind": "agent", "agent": "claude", "task": "--x"}), "v1 claude task flag"),
            (json!({"kind": "agent", "agent": "claude", "task": "update"}), "v1 claude one-word task"),
            (json!({"kind": "agent", "agent": "codex", "task": " login\n"}), "v1 codex one-word task"),
            (json!({"kind": "agent", "agent": "claude", "task": long}), "v1 claude invalid request"),
            (json!({"kind": "agent", "agent": "claude", "task": "hi\u{1b}[2J"}), "v1 claude invalid request"),
            (json!({"kind": "agent", "agent": "claude", "task": "a\u{202E}b"}), "v1 claude invalid request"),
            (json!({"kind": "agent", "agent": "/bin/sh"}), "v1 - unknown agent"),
            (json!({"kind": "agent"}), "v1 - unknown agent"),
        ];
        for (body, row) in &cases {
            let (status, v) = post(&st, &cookie, &csrf, "/api/v1/terminals", body.clone()).await;
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::BAD_REQUEST, Some("bad_request")), "{body}: {v}");
            assert_eq!(audit_rows(&st, "terminal_start_refused").last().map(|r| r.0.clone()).as_deref(), Some(*row), "{body}");
        }
        let rows = audit_rows(&st, "terminal_start_refused");
        assert_eq!(rows.len(), cases.len());
        assert!(rows.iter().all(|(d, _)| !d.contains("dangerously") && !d.contains("update") && !d.contains("login") && !d.contains('\u{1b}') && !d.contains("/bin/sh")), "never the task: {rows:?}");
        // What passes the checks goes on to the core (none in unit tests: 503), and is not a
        // refusal: a one-word task behind a flag, a sentence, a shell.
        for body in [json!({"kind": "agent", "agent": "opencode", "task": "update"}), json!({"kind": "agent", "agent": "claude", "task": "update the README"}), json!({"kind": "shell"})] {
            let (status, v) = post(&st, &cookie, &csrf, "/api/v1/terminals", body.clone()).await;
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("core_unavailable")), "{body}: {v}");
        }
        assert_eq!(audit_rows(&st, "terminal_start_refused").len(), cases.len());
        let _ = std::fs::remove_dir_all(dir);
    }

    async fn get(st: &AppState, cookie: &str, path: &str) -> (StatusCode, Value) {
        use tower::ServiceExt;
        let mut req = axum::http::Request::builder().method("GET").uri(path).header("cookie", cookie).body(axum::body::Body::empty()).unwrap();
        req.extensions_mut().insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))));
        let res = crate::app(st.clone()).oneshot(req).await.unwrap();
        let status = res.status();
        let bytes = axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap();
        (status, serde_json::from_slice(&bytes).unwrap_or(Value::Null))
    }

    /// The registry's holds on the M07 routes (S11-S14 integration review findings 1 and 3; S14
    /// review round 4): a Hub-SSH machine held for review, revoked, not reviewed or in an identity
    /// conflict (through its own alias, and through a second alias of its core that the Hub core
    /// lists but the watcher never applies), an alias that answers with another core, an alias the
    /// Hub could not remove again, and an alias whose core is a desktop's (the watcher only records
    /// it as a sighting) are never started on, read or written to through `/api/v1`: every route,
    /// the reads and the agents check included, answers 409 before anything runs. Every write
    /// request is audited (`file_changed`, `git_changed`: `v1 <op> <status>`, the machine when the
    /// registry has it), never with its path, name or message. The lines come from the watcher
    /// itself (`corewatch::apply_lines`), as on a running Hub.
    #[tokio::test]
    async fn the_m07_routes_honour_the_registrys_holds_and_audit_their_writes() {
        use crate::machines::{SshLine, SshUpsert, upsert_hub_ssh};
        const C2: &str = "22222222222222222222222222222222";
        const C3: &str = "33333333333333333333333333333333";
        const C4: &str = "44444444444444444444444444444444";
        let dir = crate::db::tests::temp("v1-holds");
        let st = crate::State::for_tests(&dir, false);
        let (cookie, csrf) = owner(&st);
        let line = |alias: &str, core: &str| SshLine { alias: alias.into(), core_id: core.into(), host: alias.into(), target: format!("rea@{alias}"), version: "0.1.22".into(), state: "connected".into(), why: None };
        let SshUpsert::Row(id, _) = upsert_hub_ssh(&mut st.db.lock(), &line("nas", C2), 1).unwrap() else { panic!() };
        st.watch.set_core(C2, &id, Some("nas"), false);
        // A desktop's machine (its connector route) whose core the Hub core also lists as `dk`.
        let SshUpsert::Row(desk, _) = upsert_hub_ssh(&mut st.db.lock(), &line("deskline", C4), 1).unwrap() else { panic!() };
        st.db.lock().execute("UPDATE machines SET route = 'connector', hub_alias = NULL WHERE id = ?1", [&desk]).unwrap();
        // The Hub core's machine.list: nas, a second alias of nas's core, and the desktop's core.
        let listed = || [line("nas", C2), line("nas2", C2), line("dk", C4)];
        let writes = |m: &str| {
            [
                ("/api/v1/terminals", json!({"kind": "shell", "machine": m})),
                ("/api/v1/terminals", json!({"kind": "agent", "agent": "claude", "task": "update the README", "machine": m})),
                ("/api/v1/files/change", json!({"machine": m, "op": "delete", "path": "/srv/secret-name.txt"})),
                ("/api/v1/git/stage", json!({"machine": m, "root": "/srv", "file": "secret-name.txt", "stage": true})),
                ("/api/v1/git/commit", json!({"machine": m, "root": "/srv", "message": "secret message"})),
            ]
        };
        let reads = |m: &str| {
            [
                format!("/api/v1/files/list?machine={m}&path=/srv"),
                format!("/api/v1/files/preview?machine={m}&path=/srv/secret-name.txt"),
                format!("/api/v1/git/status?machine={m}&path=/srv"),
                format!("/api/v1/git/diff?machine={m}&path=/srv&file=secret-name.txt"),
                format!("/api/v1/git/worktrees?machine={m}&path=/srv"),
                format!("/api/v1/agents?machine={m}"),
            ]
        };
        let all_answer = |alias: &'static str, code: &'static str| {
            let (st, cookie, csrf) = (st.clone(), cookie.clone(), csrf.clone());
            async move {
                for (path, body) in writes(alias) {
                    let (status, v) = post(&st, &cookie, &csrf, path, body).await;
                    assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some(code)), "{alias} {path}: {v}");
                }
                for path in reads(alias) {
                    let (status, v) = get(&st, &cookie, &path).await;
                    assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some(code)), "{alias} {path}: {v}");
                }
            }
        };
        let mut now = 10;
        for (state, reviewed, code) in [("pending_review", 1, "pending_review"), ("revoked", 1, "pending_review"), ("online", 0, "pending_review"), ("identity_conflict", 1, "identity_conflict")] {
            // The watcher's poll, then the hold (a poll in which nas's own core answers would end an
            // identity conflict that names no other core).
            now += 1;
            crate::corewatch::apply_lines(&st, &listed(), now, true);
            assert_eq!(st.watch.alias_core("nas2"), None, "the watcher never applies a second alias of one core");
            st.db.lock().execute("UPDATE machines SET state = ?1, reviewed = ?2 WHERE id = ?3", rusqlite::params![state, reviewed, id]).unwrap();
            all_answer("nas", code).await;
            all_answer("nas2", code).await;
        }
        // Accepted: the hold no longer applies (the route goes on: no core or root in unit tests),
        // through either alias of its core.
        st.db.lock().execute("UPDATE machines SET state = 'online', reviewed = 1 WHERE id = ?1", [&id]).unwrap();
        now += 1;
        crate::corewatch::apply_lines(&st, &listed(), now, true);
        for m in ["nas", "nas2"] {
            let (status, v) = post(&st, &cookie, &csrf, "/api/v1/terminals", json!({"kind": "shell", "machine": m})).await;
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("core_unavailable")), "{m}: {v}");
            let (status, v) = get(&st, &cookie, &format!("/api/v1/files/list?machine={m}&path=/srv")).await;
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("refused")), "no such root here: {m} {v}");
        }
        let (status, v) = post(&st, &cookie, &csrf, "/api/v1/files/change", json!({"machine": "nas", "op": "delete", "path": "/srv/secret-name.txt"})).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("refused")), "no such root here: {v}");
        // The alias answers with another core than its row's: identity_conflict at once, before the
        // watcher's next poll holds the row.
        st.watch.set_core(C3, &id, Some("nas"), false);
        all_answer("nas", "identity_conflict").await;
        st.watch.set_core(C2, &id, Some("nas"), false);
        // An alias the Hub could not remove again (alias_left), held in memory only.
        st.watch.hold_alias("left");
        all_answer("left", "pending_review").await;
        // An alias on the Hub core that leads to a desktop's core (its own hc session added as a
        // machine): the watcher records a sighting only, and a desktop is reached through its
        // connector alone.
        assert_eq!(st.watch.alias_core("dk"), None, "never applied");
        all_answer("dk", "identity_conflict").await;
        // An alias the Hub core has not listed: the M07 behaviour (on to the core).
        let (status, v) = post(&st, &cookie, &csrf, "/api/v1/terminals", json!({"kind": "shell", "machine": "fresh"})).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("core_unavailable")), "{v}");
        // The audit: one row per write request, refused ones included, without paths or messages.
        let files = audit_rows(&st, "file_changed");
        let git = audit_rows(&st, "git_changed");
        // Holds: 4 states x 2 aliases; accepted: 1; another core: 1; alias_left: 1; desktop: 1.
        assert_eq!(files.len(), 8 + 1 + 1 + 1 + 1, "{files:?}");
        assert_eq!(git.len(), 2 * (8 + 1 + 1 + 1), "{git:?}");
        assert!(files.iter().filter(|(d, _)| d == "v1 files.delete 409").count() == 11 && files.iter().any(|(d, _)| d == "v1 files.delete 422"), "{files:?}");
        assert!(git.iter().any(|(d, _)| d == "v1 git.stage 409") && git.iter().any(|(d, _)| d == "v1 git.commit 409"), "{git:?}");
        assert!(files.iter().chain(&git).all(|(d, _)| !d.contains("secret") && !d.contains("/srv")), "never a path or a message");
        // nas's own requests name it; nas2 (a second alias, no row of its own) names none.
        assert!(files.iter().step_by(2).take(4).all(|(_, m)| m.as_deref() == Some(id.as_str())), "the registry machine is named: {files:?}");
        assert!(files.iter().skip(10).all(|(_, m)| m.is_none()), "an alias without a Hub-SSH row names no machine: {files:?}");
        // An op outside the M07 list is audited as invalid, never as the string sent.
        let (status, _) = post(&st, &cookie, &csrf, "/api/v1/files/change", json!({"op": "rm -rf", "path": "/srv/x"})).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert_eq!(audit_rows(&st, "file_changed").last().map(|r| r.0.clone()).as_deref(), Some("v1 files.invalid 422"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// S14 narrowing (2026-11-28) on the M07 routes: Git is read-only on Hub-owned machines unless
    /// `REA_GW_GIT_WRITE` names them (stage and commit answer 403 capability_disabled before the
    /// core is asked), and a Files change naming a dotfile, a dot-folder or a short name below a
    /// root answers 422 protected_path before the core is asked; the controls go on to the core.
    #[tokio::test]
    async fn v1_git_writes_are_off_by_default_and_dotfile_changes_are_protected() {
        let roots = || vec![crate::config::Root { machine: None, path: "/srv/work".into() }];
        let dir = crate::db::tests::temp("v1-narrow");
        let st = crate::State::for_tests_with(&dir, false, |c| c.roots = roots());
        let (cookie, csrf) = owner(&st);
        for (path, body) in [("/api/v1/git/stage", json!({"root": "/srv/work", "file": "a.txt", "stage": true})), ("/api/v1/git/stage", json!({"root": "/srv/work", "file": "a.txt", "stage": false})), ("/api/v1/git/commit", json!({"root": "/srv/work", "message": "m"}))] {
            let (status, v) = post(&st, &cookie, &csrf, path, body).await;
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("capability_disabled")), "{path}: {v}");
            assert!(v["error"]["message"].as_str().unwrap().contains("REA_GW_GIT_WRITE"), "{v}");
        }
        for (op, path, to) in [
            ("new-file", "/srv/work/.bashrc", None),
            ("new-folder", "/srv/work/.config", None),
            ("new-file", "/srv/work/sub/.gitattributes", None),
            ("rename", "/srv/work/a.txt", Some("/srv/work/.gitmodules")),
            ("move", "/srv/work/.ssh", Some("/srv/work/keys")),
            ("duplicate", "/srv/work/.git", None),
            ("delete", "/srv/work/GITIGN~1", None),
        ] {
            let mut b = json!({"op": op, "path": path});
            if let Some(t) = to {
                b["to"] = json!(t);
            }
            let (status, v) = post(&st, &cookie, &csrf, "/api/v1/files/change", b).await;
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("protected_path")), "{op} {path}: {v}");
        }
        // The controls: a plain name and a read go on to the core (none in unit tests).
        let (status, v) = post(&st, &cookie, &csrf, "/api/v1/files/change", json!({"op": "new-file", "path": "/srv/work/notes.txt"})).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("core_unavailable")), "{v}");
        let (status, _) = get(&st, &cookie, "/api/v1/git/status?path=/srv/work").await;
        assert_eq!(status, StatusCode::SERVICE_UNAVAILABLE, "reads are not gated");
        let git = audit_rows(&st, "git_changed");
        assert!(git.iter().filter(|(d, _)| d.ends_with(" 403")).count() == 3, "{git:?}");
        let files = audit_rows(&st, "file_changed");
        assert_eq!(files.iter().filter(|(d, _)| d.ends_with(" 422")).count(), 7, "{files:?}");
        // Named in REA_GW_GIT_WRITE (`@hub`): stage and commit pass the gate (on to the core).
        let dir2 = crate::db::tests::temp("v1-narrow-on");
        let st = crate::State::for_tests_with(&dir2, false, |c| {
            c.roots = roots();
            c.git_write = vec![None];
        });
        let (cookie, csrf) = owner(&st);
        for (path, body) in [("/api/v1/git/stage", json!({"root": "/srv/work", "file": "a.txt", "stage": true})), ("/api/v1/git/commit", json!({"root": "/srv/work", "message": "m"}))] {
            let (status, v) = post(&st, &cookie, &csrf, path, body).await;
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::SERVICE_UNAVAILABLE, Some("core_unavailable")), "{path}: {v}");
        }
        // A Hub-SSH alias not named stays off.
        let (status, v) = post(&st, &cookie, &csrf, "/api/v1/git/commit", json!({"machine": "box-1", "root": "/srv/work", "message": "m"})).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("capability_disabled")), "{v}");
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(dir2);
    }
}
