//! Files and Git of a machine through `/api/v2/machines/{id}/files|git/...` (M08 slice S14;
//! contract client_sync_api FILES AND GIT, docs/HUB-ARCHITECTURE.md "Files and Git").
//!
//! Every request goes to the machine that owns the files, never to the Hub's own disk:
//! - a **connector** machine (a desktop): the crate's `files.*` / `git.*` ops over its link; the
//!   connector checks its local policy (`files`, `git`, the roots) and confines every path
//!   natively (TM-19). A machine whose policy turned them off answers `403 capability_disabled`.
//! - a **Hub-core** or **Hub-SSH** machine: the M07 scripts of [`crate::workspace`] (the desktop's
//!   REMOTE Files script and the hardened git wrapper) inside the roots of `REA_GW_ROOTS` for
//!   that machine, run through the Hub core's `machine.exec` (`on: <alias>` for Hub-SSH). Roots
//!   get stable ids here (`m07-` + 16 hex of the machine and path). Uploads, downloads, stat,
//!   branch listings and new worktrees exist only on connector machines (`501 not_available`
//!   here); list entries carry no `mtime_ms` and a preview no `size` or `mtime_ms` there. A
//!   listing, a status or a diff the core cut at 8 MB says `truncated` (S14 review round 2).
//!
//! Paths are relative to a root and follow the crate's one rule set
//! ([`rea_protocol::paths::check_path`]) on every route; a write's paths also the denylist
//! [`rea_protocol::paths::check_protected_path`] (S14 narrowing 2026-11-28: no dotfile or
//! dot-folder, `git~1` or 8.3 short name: `422 protected_path`) and
//! [`rea_protocol::paths::check_write_path`] (never into `.git`: S14 review, TM-19). Git writes
//! (stage, unstage, commit, new worktrees) need the desktop's `git_write` capability, and on
//! Hub-owned machines the Hub's `REA_GW_GIT_WRITE` naming that machine (`403
//! capability_disabled` otherwise; S14 narrowing); `files/roots` answers `git_write`. Reads are
//! owner GETs. Every write is a POST through the change guard (exact Origin, CSRF token) with an
//! `op_id` and an `issued_at`: the op log answers a repeat with the stored answer and never runs
//! it twice (a commit included); an op whose reply is lost answers `202 {status:'unknown',
//! op_id}` and is never retried, on every route: on Hub-owned machines too, when the Hub core's
//! reply is lost or the script ran out of time (`503 machine_offline` only when the core said
//! the machine is unreachable, so nothing ran). Writes are audited (`file_changed`,
//! `git_changed`: the op_id and the op, never a path or a content).

// Guards return the finished error Response for an early return (as in api_v2.rs).
#![allow(clippy::result_large_err)]

use crate::api_v2::{fail, owner, parse};
use crate::db::{self, Audit};
use crate::endpoint::{self, LocalEndpoint, Route};
use crate::import::CoreCalls;
use crate::link::{Link, LinkError};
use crate::workspace_ops::{OpState, op_begin, op_finish, read_body, route_err};
use crate::{AppState, config, proxy, workspace};
use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::{ConnectInfo, Path, Query, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::{IntoResponse, Response};
use rea_protocol::wire_connector::ClientRef;
use rea_protocol::{ids, limits, paths};
use serde::Deserialize;
use serde_json::{Value, json};
use std::net::SocketAddr;
use std::sync::Arc;

type R<T> = Result<T, Response>;

/// An upload chunk's request body: 256 KiB of data as base64url plus the envelope.
pub const UPLOAD_BODY_MAX: usize = 512 * 1024;

/// The ops `POST .../files/change` takes.
pub const CHANGE_OPS: [&str; 6] = ["mkdir", "create", "rename", "move", "duplicate", "trash"];

/// Where a machine's files are.
enum Target {
    Desk(Arc<Link>),
    Hub(LocalEndpoint),
}

async fn target(st: &AppState, id: &str) -> R<Target> {
    match endpoint::resolve_route(st, id).await {
        Ok(Route::Connector(l)) => Ok(Target::Desk(l)),
        Ok(Route::Local(ep)) => Ok(Target::Hub(ep)),
        Err(e) => Err(route_err(e)),
    }
}

fn invalid(m: impl Into<String>) -> Response {
    fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", m, Value::Null)
}

fn not_available(what: &str) -> Response {
    fail(StatusCode::NOT_IMPLEMENTED, "not_available", format!("{what} is available on desktops reached through their connector, not on machines the Hub reaches itself"), Value::Null)
}

/// A finished answer as (status, body), to store it in the op log.
async fn pair(r: Response) -> (StatusCode, Value) {
    let status = r.status();
    let b = axum::body::to_bytes(r.into_body(), 64 * 1024).await.ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or(Value::Null);
    (status, b)
}

fn link_err(e: &LinkError) -> Response {
    let (s, b) = e.body();
    (s, Json(b)).into_response()
}

/// A root id and a relative path as a client sends them.
fn checked(root: &str, path: &str) -> R<()> {
    if !ids::is_doc_id(root) {
        return Err(invalid("root is not a root id"));
    }
    paths::check_path(path, false).map_err(invalid)
}

/// A path a write names: first the denylist (S14 narrowing 2026-11-28: no dotfile or dot-folder,
/// `git~1` or 8.3 short name: `422 protected_path`), then the crate's rules (never `.git`, `HEAD`,
/// `commondir`, a temporary mark: `422 invalid`).
fn write_path(path: &str) -> R<()> {
    paths::check_protected_path(path).map_err(|e| fail(StatusCode::UNPROCESSABLE_ENTITY, "protected_path", format!("refused: {e}"), Value::Null))?;
    paths::check_write_path(path).map_err(|e| fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", format!("refused: {e}"), Value::Null))
}

/// The answer to a git write on a Hub-owned machine whose git writes are off (S14 narrowing).
fn git_write_off(machine: Option<&str>) -> (StatusCode, Value) {
    (StatusCode::FORBIDDEN, json!({"error": {"code": "capability_disabled", "message": config::Config::git_write_off_message(machine)}}))
}

/// The stable id of an `REA_GW_ROOTS` root.
pub fn hub_root_id(machine: Option<&str>, path: &str) -> String {
    format!("m07-{}", &ids::sha256_hex(format!("{}\n{}", machine.unwrap_or(""), path).as_bytes())[..16])
}

/// The `REA_GW_ROOTS` roots of a Hub-owned machine.
fn hub_roots<'a>(st: &'a AppState, ep: &LocalEndpoint) -> Vec<&'a config::Root> {
    st.cfg.roots.iter().filter(|r| r.machine.as_deref() == ep.on.as_deref()).collect()
}

fn hub_root(st: &AppState, ep: &LocalEndpoint, id: &str) -> R<config::Root> {
    hub_roots(st, ep).into_iter().find(|r| hub_root_id(r.machine.as_deref(), &r.path) == id).cloned().ok_or_else(|| fail(StatusCode::NOT_FOUND, "not_found", "no such shared folder on this machine", Value::Null))
}

/// `<root>/<rel>` for the M07 scripts (absolute, `/`-separated).
fn hub_abs(root: &config::Root, rel: &str) -> String {
    let comps: Vec<&str> = rel.split(['/', '\\']).filter(|c| !c.is_empty() && *c != ".").collect();
    if comps.is_empty() {
        return root.path.clone();
    }
    format!("{}/{}", root.path.trim_end_matches('/'), comps.join("/"))
}

/// An absolute path the scripts answered, relative to the root again.
fn hub_rel(root: &config::Root, abs: &str) -> String {
    let base = root.path.trim_end_matches('/');
    abs.strip_prefix(base).map(|r| r.trim_start_matches('/').to_owned()).unwrap_or_else(|| abs.to_owned())
}

/// A failure of the M07 scripts: shown as they say it (a refused path, a git message). A root
/// that is not a repository answers as a desktop's does (404 not_found).
fn refused(e: anyhow::Error) -> Response {
    let m = format!("{e}");
    if e.downcast_ref::<workspace::Protected>().is_some() {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "protected_path", m, Value::Null);
    }
    if m.contains("not a git repository") {
        return fail(StatusCode::NOT_FOUND, "not_found", m, Value::Null);
    }
    fail(StatusCode::UNPROCESSABLE_ENTITY, "refused", m, Value::Null)
}

/// The core said the machine cannot be reached (nothing ran there).
fn machine_unreachable(e: &anyhow::Error) -> bool {
    matches!(rea_protocol::hc::error_kind(e), Some("unavailable" | "machine_unknown" | "needs_update"))
}

/// A failure of a read on the M07 scripts or of the Hub core that runs them (a read is safe to
/// ask again: a lost reply is a failed read).
fn script_err(e: anyhow::Error) -> Response {
    if e.downcast_ref::<rea_protocol::hc::Unavailable>().is_some() || machine_unreachable(&e) {
        return hub_down(e);
    }
    if e.downcast_ref::<workspace::OutcomeUnknown>().is_some() {
        return fail(StatusCode::GATEWAY_TIMEOUT, "unknown", "The machine did not answer in time", Value::Null);
    }
    refused(e)
}

fn hub_down(e: anyhow::Error) -> Response {
    tracing::warn!("files/git on the Hub core: {e:#}");
    fail(StatusCode::SERVICE_UNAVAILABLE, "machine_offline", "The machine is not reachable now; nothing was queued", Value::Null)
}

/// A failed write on a Hub-owned machine (S14 review), as the op log stores it: the Hub core's
/// reply lost or late (`hc::Unavailable` comes after the request was sent too), or the script
/// ran out of time or was ended: `202 {status:'unknown', op_id}` (it may have run; never
/// retried). The core saying the machine is unreachable: `503 machine_offline` (nothing ran).
/// Otherwise the script's own refusal.
pub fn hub_write_err(e: anyhow::Error, op_id: &str) -> (StatusCode, Value) {
    if e.downcast_ref::<rea_protocol::hc::Unavailable>().is_some() || e.downcast_ref::<workspace::OutcomeUnknown>().is_some() {
        tracing::warn!("files/git write {op_id} on the Hub core: outcome unknown: {e:#}");
        return (StatusCode::ACCEPTED, json!({"status": "unknown", "op_id": op_id}));
    }
    if machine_unreachable(&e) {
        tracing::warn!("files/git write {op_id} on the Hub core: {e:#}");
        return (StatusCode::SERVICE_UNAVAILABLE, json!({"error": {"code": "machine_offline", "message": "The machine is not reachable now; nothing was queued"}}));
    }
    let m = format!("{e}");
    if e.downcast_ref::<workspace::Protected>().is_some() {
        return (StatusCode::UNPROCESSABLE_ENTITY, json!({"error": {"code": "protected_path", "message": m}}));
    }
    if m.contains("not a git repository") {
        return (StatusCode::NOT_FOUND, json!({"error": {"code": "not_found", "message": m}}));
    }
    (StatusCode::UNPROCESSABLE_ENTITY, json!({"error": {"code": "refused", "message": m}}))
}

fn client(st: &AppState, headers: &HeaderMap) -> R<(crate::auth::Session, ClientRef)> {
    let s = owner(st, headers)?;
    let c = crate::link::owner_client(&s.id, &crate::ws::client_label(headers, false));
    Ok((s, c))
}

/// A read on a connector machine (no op_id; an unknown outcome is simply a failed read).
async fn desk_read(link: &Link, c: &ClientRef, op: &str, params: Value) -> Response {
    match link.request(op, None, db::now_ms(), c, params).await {
        Ok(v) => Json(v).into_response(),
        Err(e) => link_err(&e),
    }
}

// ---- reads ---------------------------------------------------------------------------------------

#[derive(Deserialize)]
pub struct PathQ {
    root: String,
    #[serde(default)]
    path: String,
    #[serde(default)]
    staged: Option<bool>,
}

#[derive(Deserialize)]
pub struct RootQ {
    root: String,
}

/// `GET .../files/roots`: `{roots:[{id, label, read_only?}], files, git, git_write, route}`
/// (`read_only`: why no Files write goes into that shared folder, S14 narrowing review F9).
pub async fn roots(State(st): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(r) = owner(&st, &headers) {
        return r;
    }
    match target(&st, &id).await {
        Ok(Target::Desk(link)) => {
            let p = link.policy();
            // S14 narrowing review F9: a shared folder the desktop keeps read-only says why.
            let roots: Vec<Value> = p
                .roots
                .iter()
                .map(|r| match p.read_only.get(&r.id) {
                    Some(why) => json!({"id": r.id, "label": r.label, "read_only": why}),
                    None => json!({"id": r.id, "label": r.label}),
                })
                .collect();
            // S14 narrowing: `git_write` (stage, unstage, commit, new worktrees) apart from `git`.
            let git = p.remote_access && p.capabilities.git;
            Json(json!({"roots": roots, "files": p.remote_access && p.capabilities.files, "git": git, "git_write": git && p.capabilities.git_write, "route": "connector"})).into_response()
        }
        Ok(Target::Hub(ep)) => {
            let roots: Vec<Value> = hub_roots(&st, &ep).iter().map(|r| json!({"id": hub_root_id(r.machine.as_deref(), &r.path), "label": r.path})).collect();
            let git_write = st.cfg.git_write_allowed(ep.on.as_deref());
            Json(json!({"roots": roots, "files": true, "git": true, "git_write": git_write, "route": if ep.on.is_some() { "hub-ssh" } else { "hub-core" }})).into_response()
        }
        Err(r) => r,
    }
}

/// `GET .../files/list?root&path`.
pub async fn list(State(st): State<AppState>, headers: HeaderMap, Path(id): Path<String>, Query(q): Query<PathQ>) -> Response {
    read(&st, &headers, &id, &q, "list").await
}

/// `GET .../files/stat?root&path` (connector machines).
pub async fn stat(State(st): State<AppState>, headers: HeaderMap, Path(id): Path<String>, Query(q): Query<PathQ>) -> Response {
    read(&st, &headers, &id, &q, "stat").await
}

/// `GET .../files/preview?root&path`: `{path, size, binary, truncated, text}` (1 MiB or less).
pub async fn preview(State(st): State<AppState>, headers: HeaderMap, Path(id): Path<String>, Query(q): Query<PathQ>) -> Response {
    read(&st, &headers, &id, &q, "preview").await
}

async fn read(st: &AppState, headers: &HeaderMap, id: &str, q: &PathQ, op: &str) -> Response {
    let (_, c) = match client(st, headers) {
        Ok(x) => x,
        Err(r) => return r,
    };
    if let Err(r) = checked(&q.root, &q.path) {
        return r;
    }
    match target(st, id).await {
        Ok(Target::Desk(link)) => desk_read(&link, &c, &format!("files.{op}"), json!({"root": q.root, "path": q.path})).await,
        Ok(Target::Hub(ep)) => {
            let root = match hub_root(st, &ep, &q.root) {
                Ok(r) => r,
                Err(r) => return r,
            };
            let abs = hub_abs(&root, &q.path);
            match hub_files_read(&*ep.core, &root, &abs, op).await {
                Some(Ok(v)) => Json(v).into_response(),
                Some(Err(e)) => script_err(e),
                None => not_available("This"),
            }
        }
        Err(r) => r,
    }
}

/// A files read on a Hub-owned machine through the M07 scripts, as the route answers it (None:
/// not available there). A listing the core cut says `truncated` (S14 review round 2).
async fn hub_files_read<C: CoreCalls>(core: &C, root: &config::Root, abs: &str, op: &str) -> Option<anyhow::Result<Value>> {
    Some(match op {
        "list" => workspace::list(core, root, abs).await.map(|(entries, truncated)| json!({"path": hub_rel(root, abs), "entries": entries, "truncated": truncated, "skipped": 0})),
        "preview" => workspace::preview(core, root, abs).await.map(|bytes| {
            let binary = bytes.iter().take(8192).any(|b| *b == 0);
            let truncated = bytes.len() >= workspace::PREVIEW_MAX;
            // Text only, as data: the browser renders it as text, never as HTML.
            json!({"path": hub_rel(root, abs), "binary": binary, "truncated": truncated, "text": if binary { Value::Null } else { json!(String::from_utf8_lossy(&bytes)) }})
        }),
        _ => return None,
    })
}

/// `GET .../files/download?root&path`: the file's bytes (100 MiB or less), read in 256 KiB chunks
/// from the desktop and streamed on. A file that changes size or time while it is read ends the
/// stream (the browser sees a failed download, never a mixed file).
pub async fn download(State(st): State<AppState>, headers: HeaderMap, Path(id): Path<String>, Query(q): Query<PathQ>) -> Response {
    let (_, c) = match client(&st, &headers) {
        Ok(x) => x,
        Err(r) => return r,
    };
    if let Err(r) = checked(&q.root, &q.path) {
        return r;
    }
    let link = match target(&st, &id).await {
        Ok(Target::Desk(l)) => l,
        Ok(Target::Hub(_)) => return not_available("Downloading"),
        Err(r) => return r,
    };
    let chunk = |offset: u64| {
        let (link, c, root, path) = (link.clone(), c.clone(), q.root.clone(), q.path.clone());
        async move { fetch_chunk(&link, &c, &root, &path, offset).await }
    };
    let first = match chunk(0).await {
        Ok(f) => f,
        Err(r) => return r,
    };
    let name = q.path.rsplit(['/', '\\']).next().filter(|n| !n.is_empty()).unwrap_or("download").to_owned();
    let (size, mtime) = (first.size, first.mtime_ms);
    let state = (Some(first), 0u64, link, c, q.root.clone(), q.path.clone());
    let stream = futures_util::stream::unfold(state, move |(pending, offset, link, c, root, path)| async move {
        if offset >= size && pending.is_none() {
            return None;
        }
        let ch = match pending {
            Some(ch) => ch,
            None => match fetch_chunk(&link, &c, &root, &path, offset).await {
                Ok(ch) if ch.size == size && ch.mtime_ms == mtime => ch,
                _ => return Some((Err(std::io::Error::other("the file changed or could not be read while it was downloaded")), (None, u64::MAX, link, c, root, path))),
            },
        };
        let next = offset + ch.data.len() as u64;
        if ch.data.is_empty() && !ch.eof {
            return Some((Err(std::io::Error::other("the desktop sent an empty chunk")), (None, u64::MAX, link, c, root, path)));
        }
        let next = if ch.eof { size.max(next) } else { next };
        Some((Ok::<Bytes, std::io::Error>(Bytes::from(ch.data)), (None, next, link, c, root, path)))
    });
    let mut res = Body::from_stream(stream).into_response();
    let h = res.headers_mut();
    h.insert(header::CONTENT_TYPE, HeaderValue::from_static("application/octet-stream"));
    h.insert(header::CONTENT_LENGTH, HeaderValue::from(size));
    h.insert(header::CACHE_CONTROL, HeaderValue::from_static("no-store"));
    h.insert("x-content-type-options", HeaderValue::from_static("nosniff"));
    if let Ok(v) = HeaderValue::from_str(&content_disposition(&name)) {
        h.insert(header::CONTENT_DISPOSITION, v);
    }
    res
}

/// `attachment` with an ASCII fallback name and the UTF-8 name (RFC 6266 / 5987).
pub fn content_disposition(name: &str) -> String {
    let ascii: String = name.chars().map(|c| if c.is_ascii_graphic() && !matches!(c, '"' | '\\' | ';' | '%') || c == ' ' { c } else { '_' }).collect();
    let mut pct = String::new();
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'.' | b'_' | b'~') {
            pct.push(b as char);
        } else {
            pct.push_str(&format!("%{b:02X}"));
        }
    }
    format!("attachment; filename=\"{ascii}\"; filename*=UTF-8''{pct}")
}

struct Chunk {
    size: u64,
    mtime_ms: u64,
    data: Vec<u8>,
    eof: bool,
}

/// One `files.read_chunk` (busy links are waited out: a read is safe to ask again).
async fn fetch_chunk(link: &Link, c: &ClientRef, root: &str, path: &str, offset: u64) -> R<Chunk> {
    let mut tries = 0;
    let v = loop {
        match link.request("files.read_chunk", None, db::now_ms(), c, json!({"root": root, "path": path, "offset": offset})).await {
            Ok(v) => break v,
            Err(LinkError::Busy) if tries < 40 => {
                tries += 1;
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
            Err(e) => return Err(link_err(&e)),
        }
    };
    let size = v.get("size").and_then(Value::as_u64).ok_or_else(|| crate::api_v2::internal("read_chunk without a size"))?;
    let data = v.get("data").and_then(Value::as_str).and_then(ids::b64u_decode).ok_or_else(|| crate::api_v2::internal("read_chunk without data"))?;
    if size > limits::DOWNLOAD_MAX as u64 || data.len() > limits::TRANSFER_CHUNK {
        return Err(fail(StatusCode::PAYLOAD_TOO_LARGE, "too_large", "Downloads are 100 MiB or less", Value::Null));
    }
    Ok(Chunk { size, mtime_ms: v.get("mtime_ms").and_then(Value::as_u64).unwrap_or(0), data, eof: v.get("eof").and_then(Value::as_bool).unwrap_or(false) })
}

// ---- writes ------------------------------------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChangeReq {
    op_id: String,
    issued_at: u64,
    op: String,
    root: String,
    path: String,
    #[serde(default)]
    to: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct UploadReq {
    op_id: String,
    issued_at: u64,
    /// `begin`, `chunk`, `finish` or `abort`.
    step: String,
    root: String,
    path: String,
    #[serde(default)]
    transfer: Option<String>,
    #[serde(default)]
    offset: Option<u64>,
    #[serde(default)]
    data: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct GitReq {
    op_id: String,
    issued_at: u64,
    root: String,
    #[serde(default)]
    paths: Option<Vec<String>>,
    #[serde(default)]
    message: Option<String>,
    #[serde(default)]
    name: Option<String>,
    #[serde(default)]
    base: Option<String>,
}

/// What every write shares: the change guard, the body, the op log.
struct Write {
    st: AppState,
    client: ClientRef,
    ip: String,
    machine: String,
}

impl Write {
    fn finish(&self, op_id: &str, status: StatusCode, body: Value) -> Response {
        op_finish(&self.st, op_id, status, &body);
        (status, Json(body)).into_response()
    }

    /// The row names the machine only when the registry has it (forgotten ones included): a
    /// well-formed id no machine has is not recorded as one (S11-S14 integration review).
    fn audit(&self, event: &str, detail: &str) {
        let conn = self.st.db.lock();
        let known = crate::machines::get(&conn, &self.machine).ok().flatten().is_some();
        let _ = db::audit(&conn, &Audit { event, detail, actor: "owner", machine_id: known.then_some(self.machine.as_str()), ip: &self.ip });
    }

    /// A connector op with its op_id: the answer stored; a lost reply `202 unknown`.
    async fn desk(&self, link: &Link, op: &str, op_id: &str, issued_at: u64, params: Value) -> (StatusCode, Value) {
        match link.request(op, Some(op_id), issued_at, &self.client, params).await {
            Ok(v) => (StatusCode::OK, v),
            Err(LinkError::Timeout | LinkError::Lost) => (StatusCode::ACCEPTED, json!({"status": "unknown", "op_id": op_id})),
            Err(e) => {
                let (s, b) = e.body();
                (s, b)
            }
        }
    }
}

/// A write request's op_id and issued_at.
trait Interactive {
    fn op(&self) -> (&str, u64);
}

impl Interactive for ChangeReq {
    fn op(&self) -> (&str, u64) {
        (&self.op_id, self.issued_at)
    }
}

impl Interactive for UploadReq {
    fn op(&self) -> (&str, u64) {
        (&self.op_id, self.issued_at)
    }
}

impl Interactive for GitReq {
    fn op(&self) -> (&str, u64) {
        (&self.op_id, self.issued_at)
    }
}

/// The guard, the body and the op log: `Ok(Err(stored))` is a repeat's stored answer. A path
/// segment that is no machine id is `404 not_found` before the body is read: nothing is stored in
/// the op log or the audit under an owner-chosen string (S11-S14 integration review).
async fn begin_write<T: serde::de::DeserializeOwned + Interactive>(st: &AppState, peer: SocketAddr, headers: &HeaderMap, id: &str, body: Body, max: usize, kind: &str) -> R<(Write, T, Result<(), Response>)> {
    let s = crate::api_v2::change(st, headers)?;
    crate::workspace_ops::machine_path(id)?;
    let body = read_body(headers, body, max).await?;
    let req: T = parse(&body)?;
    let (op_id, issued_at) = req.op();
    let w = Write { st: st.clone(), client: crate::link::owner_client(&s.id, &crate::ws::client_label(headers, false)), ip: proxy::of(&st.cfg, peer, headers).to_string(), machine: id.to_owned() };
    let state = match op_begin(st, op_id, "owner", id, kind, &body, issued_at)? {
        OpState::Run => Ok(()),
        OpState::Done(code, v) => Err((code, Json(v)).into_response()),
    };
    Ok((w, req, state))
}

/// `POST .../files/change {op_id, issued_at, op, root, path, to?}`; op is `mkdir`, `create`,
/// `rename`, `move`, `duplicate` or `trash` (never a permanent delete).
pub async fn change(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>, body: Body) -> Response {
    let (w, req, state) = match begin_write::<ChangeReq>(&st, peer, &headers, &id, body, crate::api::MAX_BODY, "files.change").await {
        Ok(x) => x,
        Err(r) => return r,
    };
    if let Err(stored) = state {
        return stored;
    }
    let bad = |m: String| w.finish(&req.op_id, StatusCode::UNPROCESSABLE_ENTITY, json!({"error": {"code": "invalid", "message": m}}));
    if !CHANGE_OPS.contains(&req.op.as_str()) {
        return bad(format!("op is one of {}", CHANGE_OPS.join(", ")));
    }
    // A write never names `.git` (S14 review): refused here for every machine, before anything
    // is sent (the connector and the M07 script refuse it again).
    if let Err(r) = checked(&req.root, &req.path).and_then(|_| write_path(&req.path)).and_then(|_| req.to.as_deref().map_or(Ok(()), write_path)) {
        let (status, b) = pair(r).await;
        return w.finish(&req.op_id, status, b);
    }
    if matches!(req.op.as_str(), "rename" | "move") && req.to.as_deref().is_none_or(str::is_empty) {
        return bad("to is required".into());
    }
    let (status, body) = match target(&st, &id).await {
        Ok(Target::Desk(link)) => {
            let mut params = json!({"root": req.root, "path": req.path});
            if let Some(t) = &req.to {
                params["to"] = json!(t);
            }
            w.desk(&link, &format!("files.{}", req.op), &req.op_id, req.issued_at, params).await
        }
        Ok(Target::Hub(ep)) => match hub_root(&st, &ep, &req.root) {
            Ok(root) => hub_change(&*ep.core, &root, &st.cfg.roots, &req).await,
            Err(r) => pair(r).await,
        },
        Err(r) => pair(r).await,
    };
    w.audit("file_changed", &format!("{} files.{} {}", req.op_id, req.op, status.as_u16()));
    w.finish(&req.op_id, status, body)
}

/// A change on a Hub-owned machine through the desktop's REMOTE script behind the guard (any
/// [`CoreCalls`]: the tests script a core that drops or times out); `roots`: every configured
/// root (the machine's are never moved).
async fn hub_change<C: CoreCalls>(core: &C, root: &config::Root, roots: &[config::Root], req: &ChangeReq) -> (StatusCode, Value) {
    let abs = hub_abs(root, &req.path);
    if abs == root.path {
        return (StatusCode::UNPROCESSABLE_ENTITY, json!({"error": {"code": "invalid", "message": "refused: the shared folder itself"}}));
    }
    let to = req.to.as_deref().map(|t| hub_abs(root, t));
    let m07 = match req.op.as_str() {
        "mkdir" => "new-folder",
        "create" => "new-file",
        "trash" => "delete",
        other => other,
    };
    match workspace::change(core, root, roots, m07, &abs, to.as_deref()).await {
        Ok(path) => (StatusCode::OK, json!({"path": hub_rel(root, &path), "from": hub_rel(root, &abs)})),
        Err(e) => hub_write_err(e, &req.op_id),
    }
}

/// `POST .../files/upload {op_id, issued_at, step, root, path, transfer?, offset?, data?}`: `begin`
/// answers `{transfer}`, then `chunk`s of 256 KiB or less (base64url, in order), then `finish`
/// (the file appears only if its name is still free) or `abort`. Connector machines only.
pub async fn upload(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>, body: Body) -> Response {
    let (w, req, state) = match begin_write::<UploadReq>(&st, peer, &headers, &id, body, UPLOAD_BODY_MAX, "files.upload").await {
        Ok(x) => x,
        Err(r) => return r,
    };
    if let Err(stored) = state {
        return stored;
    }
    let op = match req.step.as_str() {
        "begin" => "files.write_begin",
        "chunk" => "files.write_chunk",
        "finish" => "files.write_finish",
        "abort" => "files.write_abort",
        _ => return w.finish(&req.op_id, StatusCode::UNPROCESSABLE_ENTITY, json!({"error": {"code": "invalid", "message": "step is begin, chunk, finish or abort"}})),
    };
    if checked(&req.root, &req.path).is_err() {
        return w.finish(&req.op_id, StatusCode::UNPROCESSABLE_ENTITY, json!({"error": {"code": "invalid", "message": "the root or the path is not valid"}}));
    }
    if let Err(r) = write_path(&req.path) {
        let (status, b) = pair(r).await;
        return w.finish(&req.op_id, status, b);
    }
    if let Some(d) = &req.data {
        match ids::b64u_decode(d) {
            None => return w.finish(&req.op_id, StatusCode::UNPROCESSABLE_ENTITY, json!({"error": {"code": "invalid", "message": "data is base64url without padding"}})),
            Some(b) if b.len() > limits::TRANSFER_CHUNK => return w.finish(&req.op_id, StatusCode::PAYLOAD_TOO_LARGE, json!({"error": {"code": "too_large", "message": "a chunk is 256 KiB or less"}})),
            Some(_) => {}
        }
    }
    let link = match target(&st, &id).await {
        Ok(Target::Desk(l)) => l,
        Ok(Target::Hub(_)) => {
            let (status, b) = pair(not_available("Uploading")).await;
            return w.finish(&req.op_id, status, b);
        }
        Err(r) => {
            let (status, b) = pair(r).await;
            return w.finish(&req.op_id, status, b);
        }
    };
    let mut params = json!({"root": req.root, "path": req.path});
    for (k, v) in [("transfer", req.transfer.as_ref().map(|t| json!(t))), ("offset", req.offset.map(|o| json!(o))), ("data", req.data.as_ref().map(|d| json!(d)))] {
        if let Some(v) = v {
            params[k] = v;
        }
    }
    let (status, body) = w.desk(&link, op, &req.op_id, req.issued_at, params).await;
    if req.step != "chunk" {
        w.audit("file_changed", &format!("{} {} {}", req.op_id, op, status.as_u16()));
    }
    w.finish(&req.op_id, status, body)
}

// ---- git ------------------------------------------------------------------------------------------

/// `GET .../git/status?root`: `{branch, files:[{path, index, worktree, unmerged?, from?}]}`.
pub async fn git_status(State(st): State<AppState>, headers: HeaderMap, Path(id): Path<String>, Query(q): Query<RootQ>) -> Response {
    git_read(&st, &headers, &id, &q.root, "status", json!({"root": q.root}), None).await
}

/// `GET .../git/diff?root&path&staged`: `{diff, truncated}` (no textconv, no external diff).
pub async fn git_diff(State(st): State<AppState>, headers: HeaderMap, Path(id): Path<String>, Query(q): Query<PathQ>) -> Response {
    if let Err(r) = paths::check_path(&q.path, false).map_err(invalid) {
        return r;
    }
    let mut params = json!({"root": q.root, "staged": q.staged.unwrap_or(false)});
    if !q.path.is_empty() {
        params["path"] = json!(q.path);
    }
    git_read(&st, &headers, &id, &q.root, "diff", params, Some((q.path.clone(), q.staged.unwrap_or(false)))).await
}

/// `GET .../git/branches?root` (connector machines).
pub async fn git_branches(State(st): State<AppState>, headers: HeaderMap, Path(id): Path<String>, Query(q): Query<RootQ>) -> Response {
    git_read(&st, &headers, &id, &q.root, "branch", json!({"root": q.root}), None).await
}

/// `GET .../git/worktrees?root`: `{worktrees:[{path, head, branch, ...}]}`.
pub async fn git_worktrees(State(st): State<AppState>, headers: HeaderMap, Path(id): Path<String>, Query(q): Query<RootQ>) -> Response {
    git_read(&st, &headers, &id, &q.root, "worktree_list", json!({"root": q.root}), None).await
}

async fn git_read(st: &AppState, headers: &HeaderMap, id: &str, root_id: &str, op: &str, params: Value, diff: Option<(String, bool)>) -> Response {
    let (_, c) = match client(st, headers) {
        Ok(x) => x,
        Err(r) => return r,
    };
    if let Err(r) = checked(root_id, "") {
        return r;
    }
    match target(st, id).await {
        Ok(Target::Desk(link)) => desk_read(&link, &c, &format!("git.{op}"), params).await,
        Ok(Target::Hub(ep)) => {
            let root = match hub_root(st, &ep, root_id) {
                Ok(r) => r,
                Err(r) => return r,
            };
            if op == "diff" && diff.as_ref().is_none_or(|(p, _)| p.is_empty()) {
                return invalid("path is required on this machine");
            }
            match hub_git_read(&*ep.core, &root, &st.cfg.roots, op, diff).await {
                Some(Ok(v)) => Json(v).into_response(),
                Some(Err(e)) => script_err(e),
                None => not_available("Listing branches"),
            }
        }
        Err(r) => r,
    }
}

/// A git read on a Hub-owned machine through the hardened wrapper, as the route answers it (None:
/// not available there). A status or diff the core cut says `truncated` (S14 review round 2).
async fn hub_git_read<C: CoreCalls>(core: &C, root: &config::Root, roots: &[config::Root], op: &str, diff: Option<(String, bool)>) -> Option<anyhow::Result<Value>> {
    Some(match op {
        "status" => workspace::git_status(core, root, roots).await,
        "worktree_list" => workspace::worktrees(core, root, roots).await.map(|w| json!({"worktrees": w})),
        "diff" => {
            let (path, staged) = diff.unwrap_or_default();
            workspace::git_diff(core, root, roots, &path, staged).await.map(|(d, cut)| json!({"path": path, "staged": staged, "diff": d, "truncated": cut}))
        }
        _ => return None,
    })
}

/// `POST .../git/stage`.
pub async fn git_stage(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>, body: Body) -> Response {
    git_write(st, peer, headers, id, body, "stage").await
}

/// `POST .../git/unstage`.
pub async fn git_unstage(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>, body: Body) -> Response {
    git_write(st, peer, headers, id, body, "unstage").await
}

/// `POST .../git/commit {op_id, issued_at, root, message}`: what is staged, only on this request
/// (a repeat of its op_id gets the stored answer and never commits again). Never pushes.
pub async fn git_commit(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>, body: Body) -> Response {
    git_write(st, peer, headers, id, body, "commit").await
}

/// `POST .../git/worktrees {op_id, issued_at, root, name, base?}` (connector machines).
pub async fn git_worktree_add(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>, body: Body) -> Response {
    git_write(st, peer, headers, id, body, "worktree_add").await
}

async fn git_write(st: AppState, peer: SocketAddr, headers: HeaderMap, id: String, body: Body, op: &str) -> Response {
    let (w, req, state) = match begin_write::<GitReq>(&st, peer, &headers, &id, body, crate::api::MAX_BODY, &format!("git.{op}")).await {
        Ok(x) => x,
        Err(r) => return r,
    };
    if let Err(stored) = state {
        return stored;
    }
    let bad = |m: &str| w.finish(&req.op_id, StatusCode::UNPROCESSABLE_ENTITY, json!({"error": {"code": "invalid", "message": m}}));
    if !ids::is_doc_id(&req.root) {
        return bad("root is not a root id");
    }
    let paths = req.paths.clone().unwrap_or_default();
    if matches!(op, "stage" | "unstage") && (paths.is_empty() || paths.len() > 256 || paths.iter().any(|p| p.is_empty() || paths::check_path(p, false).is_err())) {
        return bad("name 1 to 256 paths inside the repository");
    }
    if op == "commit" && req.message.as_deref().is_none_or(|m| m.trim().is_empty()) {
        return bad("Type a commit message");
    }
    let mut params = json!({"root": req.root});
    match op {
        "stage" | "unstage" => params["paths"] = json!(paths),
        "commit" => params["message"] = json!(req.message),
        _ => {
            params["name"] = json!(req.name);
            if let Some(b) = &req.base {
                params["base"] = json!(b);
            }
        }
    }
    let (status, body) = match target(&st, &id).await {
        // S14 narrowing review B7: a desktop whose reported policy has git_write off is answered
        // here; nothing is sent (its connector would refuse too, and one from before the
        // narrowing would not).
        Ok(Target::Desk(link)) if !link.policy().capabilities.git_write => desk_git_write_off(),
        Ok(Target::Desk(link)) => w.desk(&link, &format!("git.{op}"), &req.op_id, req.issued_at, params).await,
        Ok(Target::Hub(ep)) => hub_git_route(&st.cfg, ep.on.as_deref(), &*ep.core, &req, op, &paths).await,
        Err(r) => pair(r).await,
    };
    w.audit("git_changed", &format!("{} git.{op} {}", req.op_id, status.as_u16()));
    w.finish(&req.op_id, status, body)
}

/// The answer to a git write for a desktop whose reported policy has `git_write` off (S14
/// narrowing review B7): `403 capability_disabled`, the connector's own words.
fn desk_git_write_off() -> (StatusCode, Value) {
    (StatusCode::FORBIDDEN, json!({"error": {"code": "capability_disabled", "message": rea_protocol::wire_connector::GIT_WRITE_OFF}}))
}

/// The Hub-owned arm of the git write routes (S14 narrowing): Git is read-only on a Hub-owned
/// machine unless `REA_GW_GIT_WRITE` names it (`on`: its Hub-SSH alias, None the Hub core's own
/// machine), and then nothing reaches the machine; otherwise the write runs through the hardened
/// wrapper on `core`. Its own function so the route's guard is tested with a scripted core (review
/// F8).
async fn hub_git_route<C: CoreCalls>(cfg: &config::Config, on: Option<&str>, core: &C, req: &GitReq, op: &str, paths: &[String]) -> (StatusCode, Value) {
    if !cfg.git_write_allowed(on) {
        return git_write_off(on);
    }
    let root = cfg.roots.iter().filter(|r| r.machine.as_deref() == on).find(|r| hub_root_id(r.machine.as_deref(), &r.path) == req.root).cloned();
    match root {
        Some(root) => hub_git_write(core, &root, &cfg.roots, req, op, paths).await,
        None => pair(fail(StatusCode::NOT_FOUND, "not_found", "no such shared folder on this machine", Value::Null)).await,
    }
}

/// A git write on a Hub-owned machine through the hardened wrapper (any [`CoreCalls`]). A reply
/// lost, a time-out or a signal on any step is `202 unknown` (a stage of several paths may have
/// staged some); a commit that ran but whose hash could not be read is `200 {commit: null}`.
async fn hub_git_write<C: CoreCalls>(core: &C, root: &config::Root, roots: &[config::Root], req: &GitReq, op: &str, paths: &[String]) -> (StatusCode, Value) {
    let r = match op {
        "stage" | "unstage" => {
            let mut done = Vec::new();
            for p in paths {
                let rel = hub_rel(root, &hub_abs(root, p));
                if let Err(e) = workspace::git_stage(core, root, roots, &rel, op == "stage").await {
                    return hub_write_err(e, &req.op_id);
                }
                done.push(rel);
            }
            Ok(json!({if op == "stage" { "staged" } else { "unstaged" }: done}))
        }
        "commit" => workspace::git_commit(core, root, roots, req.message.as_deref().unwrap_or("")).await.map(|c| json!({"commit": c})),
        _ => return pair(not_available("Adding worktrees")).await,
    };
    match r {
        Ok(v) => (StatusCode::OK, v),
        Err(e) => hub_write_err(e, &req.op_id),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hub_paths_map_both_ways() {
        let root = config::Root { machine: None, path: "/srv/work".into() };
        assert_eq!(hub_abs(&root, ""), "/srv/work");
        assert_eq!(hub_abs(&root, "a/./b"), "/srv/work/a/b");
        assert_eq!(hub_rel(&root, "/srv/work/a/b copy.txt"), "a/b copy.txt");
        assert_eq!(hub_rel(&root, "/srv/work"), "");
        assert_ne!(hub_root_id(None, "/srv/work"), hub_root_id(Some("box"), "/srv/work"));
        assert!(ids::is_doc_id(&hub_root_id(None, "/srv/work")));
    }

    use crate::workspace_ops::tests::desk;
    use rea_protocol::wire_connector::{ErrorCode, Response as Res};
    use rusqlite::params;

    fn op() -> String {
        ids::new_id(ids::IdKind::Op)
    }

    /// Reads pass through to the connector as the crate's ops; a path the crate refuses never
    /// leaves the Hub; the desktop's refusal (files off there) is 403 capability_disabled.
    #[tokio::test]
    async fn reads_go_to_the_desktop_and_bad_paths_never_leave_the_hub() {
        let mut d = desk("files-read");
        let base = format!("/api/v2/machines/{}", d.mid);
        let mut p = d.link.policy();
        p.capabilities.files = true;
        p.roots = vec![rea_protocol::wire_connector::Root { id: "r1".into(), label: "Work".into(), path: "/home/u/work".into() }];
        d.link.set_policy_for_tests(p);
        let (status, _, v) = d.send("GET", format!("{base}/files/roots"), vec![], None).await.unwrap();
        assert_eq!((status, v["roots"][0]["id"].as_str(), v["files"].as_bool(), v["git"].as_bool()), (StatusCode::OK, Some("r1"), Some(true), Some(false)), "{v}");
        assert!(v["roots"][0].get("path").is_none(), "the desktop's local path stays on the Hub");
        let call = d.send("GET", format!("{base}/files/list?root=r1&path=src"), vec![], None);
        let r = d.next().await;
        assert_eq!((r.op.as_str(), r.params.clone()), ("files.list", json!({"root": "r1", "path": "src"})));
        d.link.answer_for_tests(Res::ok(r.id, json!({"path": "src", "entries": [{"name": "a.rs", "kind": "file", "size": 3, "mtime_ms": 1}], "truncated": false, "skipped": 0})));
        let (status, _, v) = call.await.unwrap();
        assert_eq!((status, v["entries"][0]["name"].as_str()), (StatusCode::OK, Some("a.rs")));
        for bad in ["../etc", "/etc/passwd", "a%3Aads", "CON", "%5C%5C%3F%5CC%3A%5Cx"] {
            let (status, _, v) = d.send("GET", format!("{base}/files/preview?root=r1&path={bad}"), vec![], None).await.unwrap();
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid")), "{bad}: {v}");
        }
        let (status, _, _) = d.send("GET", format!("{base}/git/status?root=..%2F"), vec![], None).await.unwrap();
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(d.nothing_sent(), "nothing refused reached the desktop");
        let call = d.send("GET", format!("{base}/git/status?root=r1"), vec![], None);
        let r = d.next().await;
        assert_eq!(r.op, "git.status");
        d.link.answer_for_tests(Res::err(r.id, ErrorCode::CapabilityDisabled, "Git is off on this machine"));
        let (status, _, v) = call.await.unwrap();
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("capability_disabled")));
        let _ = std::fs::remove_dir_all(&d.dir);
    }

    /// S11-S14 integration review finding 4: a write whose path segment is no machine id is `404
    /// not_found` before anything is stored (no op_log row, no audit row under that string); a
    /// well-formed id no machine has is answered by the route and audited without a machine.
    #[tokio::test]
    async fn writes_to_a_path_that_names_no_machine_store_nothing_under_it() {
        let d = desk("files-noid");
        // Each request its own op_id (one op_id names one request).
        let bodies = || {
            [
                ("files/change", json!({"op_id": op(), "issued_at": db::now_ms(), "op": "mkdir", "root": "r1", "path": "x"})),
                ("files/upload", json!({"op_id": op(), "issued_at": db::now_ms(), "step": "begin", "root": "r1", "path": "x"})),
                ("git/stage", json!({"op_id": op(), "issued_at": db::now_ms(), "root": "r1", "paths": ["x"]})),
                ("git/commit", json!({"op_id": op(), "issued_at": db::now_ms(), "root": "r1", "message": "m"})),
            ]
        };
        // S14 review round 4: the workspace ops and terminal start routes too (answered before
        // their body is read, so any body).
        let others = || [("workspace/ops", json!({"op_id": op(), "issued_at": db::now_ms(), "base_version": null, "edits": []})), ("terminals", json!({"op_id": op(), "issued_at": db::now_ms()}))];
        let ops_before: i64 = d.st.db.lock().query_row("SELECT COUNT(*) FROM op_log", [], |r| r.get(0)).unwrap();
        for bad in ["evil%20name", "mc_short", "MC_00000000000000000000000000", "dv_00000000000000000000000000"] {
            for (route, body) in bodies().into_iter().chain(others()) {
                let (status, _, v) = d.send("POST", format!("/api/v2/machines/{bad}/{route}"), vec![], Some(body)).await.unwrap();
                assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")), "{bad} {route}: {v}");
            }
        }
        let ops_after: i64 = d.st.db.lock().query_row("SELECT COUNT(*) FROM op_log", [], |r| r.get(0)).unwrap();
        assert_eq!(ops_after, ops_before, "no op_log row for a non-id");
        let rows: Vec<(String, Option<String>)> = d.st.db.lock().prepare("SELECT detail, machine_id FROM audit WHERE event IN ('file_changed', 'git_changed')").unwrap().query_map(params![], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
        assert!(rows.is_empty(), "nothing audited under a non-id: {rows:?}");
        // A well-formed id of no machine: the route's own 404, audited with no machine named.
        let ghost = ids::new_id(ids::IdKind::Machine);
        for (route, body) in bodies() {
            let (status, _, v) = d.send("POST", format!("/api/v2/machines/{ghost}/{route}"), vec![], Some(body)).await.unwrap();
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")), "{route}: {v}");
        }
        let rows: Vec<(String, Option<String>)> = d.st.db.lock().prepare("SELECT detail, machine_id FROM audit WHERE event IN ('file_changed', 'git_changed')").unwrap().query_map(params![], |r| Ok((r.get(0)?, r.get(1)?))).unwrap().map(Result::unwrap).collect();
        // files/change, git/stage and git/commit audit a route's refusal; an upload step only once
        // it reached the desktop.
        assert_eq!(rows.len(), 3, "{rows:?}");
        assert!(rows.iter().all(|(_, m)| m.is_none()), "{rows:?}");
        // The real machine is still named.
        let call = d.send("POST", format!("/api/v2/machines/{}/files/change", d.mid), vec![], Some(json!({"op_id": op(), "issued_at": db::now_ms(), "op": "mkdir", "root": "r1", "path": "x"})));
        let mut d = d;
        let r = d.next().await;
        d.link.answer_for_tests(Res::ok(r.id, json!({"path": "x"})));
        assert_eq!(call.await.unwrap().0, StatusCode::OK);
        let named: Option<String> = d.st.db.lock().query_row("SELECT machine_id FROM audit WHERE event = 'file_changed' ORDER BY rowid DESC LIMIT 1", [], |r| r.get(0)).unwrap();
        assert_eq!(named.as_deref(), Some(d.mid.as_str()));
        let _ = std::fs::remove_dir_all(&d.dir);
    }

    /// A commit runs only for the request that asks for it: a repeat of its op_id gets the stored
    /// answer (nothing reaches the desktop again), a lost reply is 202 unknown and is never
    /// retried, a stale issued_at is refused before anything runs; writes are audited without
    /// paths.
    #[tokio::test]
    async fn a_commit_is_never_replayed_or_retried() {
        let mut d = desk("files-commit");
        // S14 narrowing review B7: the Hub forwards git writes only while the desktop reports
        // git_write on.
        let mut p = d.link.policy();
        p.capabilities.git = true;
        p.capabilities.git_write = true;
        d.link.set_policy_for_tests(p);
        let path = format!("/api/v2/machines/{}/git/commit", d.mid);
        let o = op();
        let body = json!({"op_id": o, "issued_at": db::now_ms(), "root": "r1", "message": "fix it"});
        let call = d.send("POST", path.clone(), vec![], Some(body.clone()));
        let r = d.next().await;
        assert_eq!((r.op.as_str(), r.op_id.as_deref(), r.params["message"].as_str()), ("git.commit", Some(o.as_str()), Some("fix it")));
        d.link.answer_for_tests(Res::ok(r.id, json!({"commit": "abc1234"})));
        let (status, _, v) = call.await.unwrap();
        assert_eq!((status, v["commit"].as_str()), (StatusCode::OK, Some("abc1234")));
        let (status, _, v) = d.send("POST", path.clone(), vec![], Some(body)).await.unwrap();
        assert_eq!((status, v["commit"].as_str()), (StatusCode::OK, Some("abc1234")), "the stored answer");
        assert!(d.nothing_sent(), "never committed twice");
        // A reply that never comes (the op ran past its deadline there): 202 unknown, stored.
        let o2 = op();
        let body = json!({"op_id": o2, "issued_at": db::now_ms(), "root": "r1", "message": "second"});
        let call = d.send("POST", path.clone(), vec![], Some(body.clone()));
        let r = d.next().await;
        d.link.answer_for_tests(Res::err(r.id, ErrorCode::OutcomeUnknown, "test"));
        let (status, _, v) = call.await.unwrap();
        assert_eq!((status, v["status"].as_str()), (StatusCode::ACCEPTED, Some("unknown")), "{v}");
        let (status, _, _) = d.send("POST", path.clone(), vec![], Some(body)).await.unwrap();
        assert_eq!(status, StatusCode::ACCEPTED);
        assert!(d.nothing_sent(), "never retried");
        // Stale, empty message, no op_id: refused before anything is sent.
        let (status, _, v) = d.send("POST", path.clone(), vec![], Some(json!({"op_id": op(), "issued_at": db::now_ms() - 60_000, "root": "r1", "message": "late"}))).await.unwrap();
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("expired")));
        let (status, _, _) = d.send("POST", path.clone(), vec![], Some(json!({"op_id": op(), "issued_at": db::now_ms(), "root": "r1", "message": "  "}))).await.unwrap();
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        let (status, _, _) = d.send("POST", path.clone(), vec![], Some(json!({"issued_at": db::now_ms(), "root": "r1", "message": "x"}))).await.unwrap();
        assert_eq!(status, StatusCode::BAD_REQUEST);
        assert!(d.nothing_sent());
        // Without the CSRF token: 403, nothing run.
        let st = d.st.clone();
        let h: Vec<(&str, String)> = d.h.iter().filter(|(k, _)| *k != "x-csrf-token").cloned().collect();
        let res = {
            use tower::ServiceExt;
            let mut req = axum::http::Request::builder().method("POST").uri(path.clone());
            for (k, v) in &h {
                req = req.header(*k, v.as_str());
            }
            let mut req = req.body(Body::from(json!({"op_id": op(), "issued_at": db::now_ms(), "root": "r1", "message": "x"}).to_string())).unwrap();
            req.extensions_mut().insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))));
            crate::app(st).oneshot(req).await.unwrap()
        };
        assert_eq!(res.status(), StatusCode::FORBIDDEN);
        assert!(d.nothing_sent());
        let audits: Vec<String> = d.st.db.lock().prepare("SELECT detail FROM audit WHERE event = 'git_changed'").unwrap().query_map(params![], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert_eq!(audits.len(), 2, "{audits:?}");
        assert!(audits.iter().all(|a| a.contains("git.commit") && !a.contains("fix it")), "{audits:?}");
        let _ = std::fs::remove_dir_all(&d.dir);
    }

    /// Changes and uploads carry their op_id to the desktop; a chunk the crate refuses (over
    /// 256 KiB) never leaves the Hub; a download streams the chunks in order.
    #[tokio::test]
    async fn changes_uploads_and_downloads_go_through_the_link() {
        let mut d = desk("files-xfer");
        let base = format!("/api/v2/machines/{}", d.mid);
        let o = op();
        let call = d.send("POST", format!("{base}/files/change"), vec![], Some(json!({"op_id": o, "issued_at": db::now_ms(), "op": "rename", "root": "r1", "path": "a.txt", "to": "b.txt"})));
        let r = d.next().await;
        assert_eq!((r.op.as_str(), r.op_id.as_deref(), r.params.clone()), ("files.rename", Some(o.as_str()), json!({"root": "r1", "path": "a.txt", "to": "b.txt"})));
        d.link.answer_for_tests(Res::ok(r.id, json!({"path": "b.txt", "from": "a.txt"})));
        assert_eq!(call.await.unwrap().0, StatusCode::OK);
        for (op_name, extra) in [("delete", json!({})), ("exec", json!({})), ("rename", json!({}))] {
            let mut b = json!({"op_id": op(), "issued_at": db::now_ms(), "op": op_name, "root": "r1", "path": "a.txt"});
            if let (Some(m), Value::Object(x)) = (b.as_object_mut(), extra) {
                m.extend(x);
            }
            let (status, _, _) = d.send("POST", format!("{base}/files/change"), vec![], Some(b)).await.unwrap();
            assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "{op_name}");
        }
        assert!(d.nothing_sent());
        let call = d.send("POST", format!("{base}/files/upload"), vec![], Some(json!({"op_id": op(), "issued_at": db::now_ms(), "step": "begin", "root": "r1", "path": "up.bin"})));
        let r = d.next().await;
        assert_eq!(r.op, "files.write_begin");
        d.link.answer_for_tests(Res::ok(r.id, json!({"path": "up.bin", "transfer": "tr_1"})));
        assert_eq!(call.await.unwrap().2["transfer"], "tr_1");
        let big = ids::b64u_encode(&vec![7u8; limits::TRANSFER_CHUNK + 1]);
        let (status, _, _) = d.send("POST", format!("{base}/files/upload"), vec![], Some(json!({"op_id": op(), "issued_at": db::now_ms(), "step": "chunk", "root": "r1", "path": "up.bin", "transfer": "tr_1", "offset": 0, "data": big}))).await.unwrap();
        assert_eq!(status, StatusCode::PAYLOAD_TOO_LARGE);
        assert!(d.nothing_sent(), "an oversized chunk never leaves the Hub");
        // A download of two chunks.
        let (a, b) = (vec![1u8; limits::TRANSFER_CHUNK], vec![2u8; 10]);
        let st = d.st.clone();
        let h = d.h.clone();
        let uri = format!("{base}/files/download?root=r1&path=dir%2Fna%C3%AFve.bin");
        let call = tokio::spawn(async move {
            use tower::ServiceExt;
            let mut req = axum::http::Request::builder().method("GET").uri(uri);
            for (k, v) in &h {
                req = req.header(*k, v.as_str());
            }
            let mut req = req.body(Body::empty()).unwrap();
            req.extensions_mut().insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))));
            let res = crate::app(st).oneshot(req).await.unwrap();
            let cd = res.headers().get(header::CONTENT_DISPOSITION).map(|v| v.to_str().unwrap().to_owned());
            let len = res.headers().get(header::CONTENT_LENGTH).map(|v| v.to_str().unwrap().to_owned());
            (res.status(), cd, len, axum::body::to_bytes(res.into_body(), 1 << 20).await.unwrap())
        });
        let size = (a.len() + b.len()) as u64;
        let r = d.next().await;
        assert_eq!((r.op.as_str(), r.params["offset"].as_u64()), ("files.read_chunk", Some(0)));
        d.link.answer_for_tests(Res::ok(r.id, json!({"path": "dir/naïve.bin", "size": size, "mtime_ms": 5, "offset": 0, "data": ids::b64u_encode(&a), "eof": false})));
        let r = d.next().await;
        assert_eq!(r.params["offset"].as_u64(), Some(a.len() as u64));
        d.link.answer_for_tests(Res::ok(r.id, json!({"path": "dir/naïve.bin", "size": size, "mtime_ms": 5, "offset": a.len(), "data": ids::b64u_encode(&b), "eof": true})));
        let (status, cd, len, bytes) = call.await.unwrap();
        assert_eq!(status, StatusCode::OK);
        assert_eq!(len.as_deref(), Some(size.to_string().as_str()));
        assert!(cd.unwrap().contains("filename*=UTF-8''na%C3%AFve.bin"));
        assert_eq!(bytes.len() as u64, size);
        assert_eq!(&bytes[..a.len()], &a[..]);
        assert_eq!(&bytes[a.len()..], &b[..]);
        let _ = std::fs::remove_dir_all(&d.dir);
    }

    /// A Hub core that answers each `machine.exec` with the next scripted answer.
    #[derive(Default)]
    struct ScriptedCore {
        answers: std::sync::Mutex<std::collections::VecDeque<anyhow::Result<Value>>>,
        calls: std::sync::Mutex<Vec<Value>>,
    }

    impl ScriptedCore {
        fn with(answers: Vec<anyhow::Result<Value>>) -> ScriptedCore {
            ScriptedCore { answers: std::sync::Mutex::new(answers.into()), calls: Default::default() }
        }
    }

    impl CoreCalls for ScriptedCore {
        fn rpc(&self, method: &str, params: Value, _timeout: std::time::Duration) -> impl std::future::Future<Output = anyhow::Result<Value>> + Send {
            assert_eq!(method, "machine.exec");
            self.calls.lock().unwrap().push(params);
            let a = self.answers.lock().unwrap().pop_front().unwrap_or_else(|| Err(anyhow::anyhow!("nothing scripted")));
            async move { a }
        }
    }

    fn exited(code: i64, stdout: &str) -> anyhow::Result<Value> {
        use base64::Engine;
        Ok(json!({"code": code, "stdout": base64::engine::general_purpose::STANDARD.encode(stdout), "stderr": "", "truncated": false, "timed_out": false, "ms": 1}))
    }

    fn lost() -> anyhow::Result<Value> {
        Err(rea_protocol::hc::Unavailable("machine.exec: no reply from the core".into()).into())
    }

    fn timed_out() -> anyhow::Result<Value> {
        Ok(json!({"code": null, "stdout": "", "stderr": "", "truncated": false, "timed_out": true, "ms": 60000}))
    }

    fn core_err(kind: &str) -> anyhow::Result<Value> {
        Err(rea_protocol::hc::CoreError(json!({"code": -32000, "message": kind, "data": {"kind": kind}})).into())
    }

    /// S14 review: on Hub-core and Hub-SSH machines a write whose reply was lost (the Hub core's
    /// `Unavailable` comes after the request was sent too), that ran out of time or was ended is
    /// `202 unknown` (it may have run), never "nothing was queued"; only the core saying the
    /// machine is unreachable is 503; a commit that ran but whose hash could not be read is
    /// done (`commit: null`), never a failure.
    #[tokio::test]
    async fn hub_writes_whose_outcome_is_unknown_are_202_never_a_failure() {
        let root = config::Root { machine: None, path: "/srv/work".into() };
        let roots = vec![root.clone()];
        let change = |op: &str, path: &str| ChangeReq { op_id: "op_1".into(), issued_at: 1, op: op.into(), root: "m07-x".into(), path: path.into(), to: None };
        let git_req = |message: Option<&str>| GitReq { op_id: "op_2".into(), issued_at: 1, root: "m07-x".into(), paths: Some(vec!["a.txt".into()]), message: message.map(str::to_owned), name: None, base: None };
        // A time-out the core reports with an exit code (killed, 124) is unknown too.
        let timed_out_code = || -> anyhow::Result<Value> { Ok(json!({"code": 124, "stdout": "", "stderr": "", "truncated": false, "timed_out": true, "ms": 60000})) };
        for (answer, want) in [(lost(), 202), (timed_out(), 202), (timed_out_code(), 202), (core_err("machine_unknown"), 503), (core_err("unavailable"), 503), (core_err("needs_update"), 503), (exited(0, ""), 200)] {
            let core = ScriptedCore::with(vec![answer]);
            let (status, body) = hub_change(&core, &root, &roots, &change("create", "new.txt")).await;
            assert_eq!(status.as_u16(), want, "{body}");
            if want == 202 {
                assert_eq!(body, json!({"status": "unknown", "op_id": "op_1"}));
            }
            if want == 503 {
                assert_eq!(body["error"]["code"], "machine_offline");
            }
        }
        // A script refusal stays a refusal.
        let core = ScriptedCore::with(vec![Ok(json!({"code": 3, "stdout": "", "stderr": "cmVmdXNlZDogb3V0c2lkZQ==", "truncated": false, "timed_out": false, "ms": 1}))]);
        let (status, body) = hub_change(&core, &root, &roots, &change("create", "x")).await;
        assert_eq!((status.as_u16(), body["error"]["code"].as_str()), (422, Some("refused")), "{body}");
        // `.git` never reaches the machine.
        let core = ScriptedCore::with(vec![]);
        let (status, _) = hub_change(&core, &root, &roots, &change("create", ".git/config")).await;
        assert_eq!(status.as_u16(), 422);
        assert!(core.calls.lock().unwrap().is_empty());
        // Stage and commit: a lost reply is unknown; the commit whose rev-parse was lost is done.
        for (answers, op, want) in [
            (vec![lost()], "stage", 202),
            (vec![timed_out()], "stage", 202),
            // S14 narrowing review B4: the stage's `ls-files` step answered, its `add` lost.
            (vec![exited(0, ""), lost()], "stage", 202),
            (vec![exited(0, ""), timed_out()], "stage", 202),
            (vec![lost()], "commit", 202),
            (vec![timed_out()], "commit", 202),
            (vec![core_err("machine_unknown")], "commit", 503),
            (vec![exited(0, ""), lost()], "commit", 200),
            (vec![exited(0, ""), exited(0, "abc1234\n")], "commit", 200),
        ] {
            let core = ScriptedCore::with(answers);
            let req = git_req((op == "commit").then_some("msg"));
            let (status, body) = hub_git_write(&core, &root, &roots, &req, op, &["a.txt".to_owned()]).await;
            assert_eq!(status.as_u16(), want, "{op}: {body}");
            if want == 202 {
                assert_eq!(body["status"], "unknown");
            }
            if op == "commit" && want == 200 {
                assert!(body.get("commit").is_some(), "{body}");
            }
        }
        // B4: a path that is (or holds) a submodule (a mode-160000 entry) is refused; `add` never runs.
        let core = ScriptedCore::with(vec![exited(0, "160000 0123456789abcdef0123456789abcdef01234567 0\tsub\0"), exited(0, "")]);
        let (status, body) = hub_git_write(&core, &root, &roots, &git_req(None), "stage", &["sub".to_owned()]).await;
        assert_eq!((status.as_u16(), body["error"]["code"].as_str()), (422, Some("refused")), "{body}");
        assert!(body["error"]["message"].as_str().unwrap().contains("submodule"), "{body}");
        assert_eq!(core.calls.lock().unwrap().len(), 1, "only ls-files ran");
        let core = ScriptedCore::with(vec![exited(0, ""), lost()]);
        let (_, body) = hub_git_write(&core, &root, &roots, &git_req(Some("m")), "commit", &[]).await;
        assert_eq!(body, json!({"commit": null}), "committed; its hash unknown");
        let core = ScriptedCore::with(vec![exited(0, ""), exited(0, "abc1234\n")]);
        let (_, body) = hub_git_write(&core, &root, &roots, &git_req(Some("m")), "commit", &[]).await;
        assert_eq!(body, json!({"commit": "abc1234"}));
        // The wrapper gets the machine's roots (a linked worktree's repository must be under one).
        let argv = core.calls.lock().unwrap()[0]["argv"].clone();
        assert_eq!((argv[4].as_str(), argv[5].as_str(), argv[6].as_str(), argv[7].as_str()), (Some("/srv/work"), Some("rw"), Some("1"), Some("/srv/work")), "{argv}");
    }

    /// S14 review round 2: on Hub-owned machines a listing, a status or a diff the core cut at
    /// 8 MB says `truncated` (and its last, possibly cut, record is dropped); a complete one says
    /// it is complete.
    #[tokio::test]
    async fn hub_reads_the_core_cut_say_truncated() {
        use base64::Engine;
        let root = config::Root { machine: None, path: "/srv/work".into() };
        let roots = vec![root.clone()];
        let cut = |stdout: &[u8], truncated: bool| -> anyhow::Result<Value> { Ok(json!({"code": 0, "stdout": base64::engine::general_purpose::STANDARD.encode(stdout), "stderr": "", "truncated": truncated, "timed_out": false, "ms": 1})) };
        let core = ScriptedCore::with(vec![cut(b"f\t1\ta.txt\0f\t2\tpart", true), cut(b"f\t1\ta.txt\0", false)]);
        let v = hub_files_read(&core, &root, "/srv/work", "list").await.unwrap().unwrap();
        assert_eq!((v["truncated"].as_bool(), v["entries"].as_array().unwrap().len()), (Some(true), 1), "{v}");
        let v = hub_files_read(&core, &root, "/srv/work", "list").await.unwrap().unwrap();
        assert_eq!((v["truncated"].as_bool(), v["entries"].as_array().unwrap().len()), (Some(false), 1), "{v}");
        let core = ScriptedCore::with(vec![cut(b"# branch.head main\0? a.txt\0? b-cu", true), cut(b"diff --git a/a b/a\n-one", true), cut(b"diff --git a/a b/a\n", false)]);
        let v = hub_git_read(&core, &root, &roots, "status", None).await.unwrap().unwrap();
        assert_eq!((v["truncated"].as_bool(), v["files"].as_array().unwrap().len()), (Some(true), 1), "{v}");
        let v = hub_git_read(&core, &root, &roots, "diff", Some(("a".into(), false))).await.unwrap().unwrap();
        assert_eq!(v["truncated"], true, "{v}");
        let v = hub_git_read(&core, &root, &roots, "diff", Some(("a".into(), false))).await.unwrap().unwrap();
        assert_eq!(v["truncated"], false, "{v}");
        assert!(hub_git_read(&core, &root, &roots, "branch", None).await.is_none(), "not available there");
    }

    /// S14 review round 2: on Hub-owned machines a change never names `HEAD` or an upload's
    /// temporary name, and the change runs behind the guard with the machine's roots.
    #[tokio::test]
    async fn hub_changes_never_name_head_and_run_behind_the_guard() {
        let root = config::Root { machine: None, path: "/srv/work".into() };
        let roots = vec![root.clone(), config::Root { machine: None, path: "/srv/work/inner".into() }, config::Root { machine: Some("box".into()), path: "/srv/work".into() }];
        let change = |op: &str, path: &str, to: Option<&str>| ChangeReq { op_id: "op_1".into(), issued_at: 1, op: op.into(), root: "m07-x".into(), path: path.into(), to: to.map(str::to_owned) };
        for (op, path, to) in [("create", "HEAD", None), ("mkdir", "sub/head", None), ("rename", "a.txt", Some("HEAD")), ("move", "a.txt", Some("x/.a.rea-upload-tr_1"))] {
            let core = ScriptedCore::with(vec![]);
            let (status, body) = hub_change(&core, &root, &roots, &change(op, path, to)).await;
            assert_eq!(status.as_u16(), 422, "{op} {path}: {body}");
            assert!(core.calls.lock().unwrap().is_empty(), "nothing reached the machine");
        }
        let core = ScriptedCore::with(vec![exited(0, "")]);
        let (status, _) = hub_change(&core, &root, &roots, &change("rename", "a.txt", Some("b.txt"))).await;
        assert_eq!(status.as_u16(), 200);
        let argv = core.calls.lock().unwrap()[0]["argv"].clone();
        let argv: Vec<&str> = argv.as_array().unwrap().iter().map(|a| a.as_str().unwrap()).collect();
        assert!(argv[2].contains("gmark") && argv[2].contains("pwd -P"), "the guard runs first, in the same script");
        assert_eq!(&argv[4..], &["rename", "/srv/work", "/srv/work/a.txt", "/srv/work/b.txt", "/srv/work/a.txt", "2", "/srv/work", "/srv/work/inner"], "this machine's roots follow");
    }

    /// S14 review: writes never name `.git` on any route, before anything is sent.
    #[tokio::test]
    async fn writes_into_the_git_folder_never_leave_the_hub() {
        let mut d = desk("files-dotgit");
        let base = format!("/api/v2/machines/{}", d.mid);
        for (op, path, to) in [("create", ".git/config", None), ("mkdir", ".GIT", None), ("rename", "a.txt", Some(".git/a.txt")), ("move", ".git/config", Some("c")), ("trash", ".git", None), ("duplicate", "sub/.git", None), ("create", "git~1/x", None)] {
            let mut b = json!({"op_id": op_(), "issued_at": db::now_ms(), "op": op, "root": "r1", "path": path});
            if let Some(t) = to {
                b["to"] = json!(t);
            }
            let (status, _, v) = d.send("POST", format!("{base}/files/change"), vec![], Some(b)).await.unwrap();
            // S14 narrowing: `.git` is a dot name, refused first as a protected path.
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("protected_path")), "{op} {path}: {v}");
        }
        let (status, _, _) = d.send("POST", format!("{base}/files/upload"), vec![], Some(json!({"op_id": op_(), "issued_at": db::now_ms(), "step": "begin", "root": "r1", "path": ".git/hooks/pre-commit"}))).await.unwrap();
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY);
        assert!(d.nothing_sent(), "nothing reached the desktop");
        // Reads may name it.
        let call = d.send("GET", format!("{base}/files/list?root=r1&path=.git"), vec![], None);
        let r = d.next().await;
        assert_eq!(r.op, "files.list");
        d.link.answer_for_tests(Res::ok(r.id, json!({"path": ".git", "entries": [], "truncated": false, "skipped": 0})));
        assert_eq!(call.await.unwrap().0, StatusCode::OK);
        let _ = std::fs::remove_dir_all(&d.dir);
    }

    fn op_() -> String {
        op()
    }

    /// S14 narrowing (2026-11-28) on the v2 routes: a write naming a dotfile, a dot-folder, `git~1`
    /// or an 8.3 short name (change by path and `to`, upload begin) is `422 protected_path` before
    /// anything is sent, and stored in the op log (a repeat gets that answer); reads may name them;
    /// the desktop's own `protected_path` (a duplicate of a folder holding one) and its
    /// `capability_disabled` for git writes pass through; the roots answer says `git_write`.
    #[tokio::test]
    async fn protected_writes_never_leave_the_hub_and_git_write_is_its_own_switch() {
        let mut d = desk("files-prot");
        let base = format!("/api/v2/machines/{}", d.mid);
        for (kind, path, to) in [
            ("create", ".gitattributes", None),
            ("create", "sub/.gitmodules", None),
            ("mkdir", ".config", None),
            ("mkdir", "a/.hidden/b", None),
            ("rename", "a.txt", Some(".bashrc")),
            ("move", ".ssh/authorized_keys", Some("k")),
            ("move", "a.txt", Some("x/.profile")),
            ("duplicate", "sub/.envrc", None),
            ("trash", ".gitignore", None),
            ("create", "GITIGN~1", None),
            ("trash", "git~1", None),
        ] {
            let mut b = json!({"op_id": op(), "issued_at": db::now_ms(), "op": kind, "root": "r1", "path": path});
            if let Some(t) = to {
                b["to"] = json!(t);
            }
            let (status, _, v) = d.send("POST", format!("{base}/files/change"), vec![], Some(b.clone())).await.unwrap();
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("protected_path")), "{kind} {path}: {v}");
            let (status, _, again) = d.send("POST", format!("{base}/files/change"), vec![], Some(b)).await.unwrap();
            assert_eq!((status, again), (StatusCode::UNPROCESSABLE_ENTITY, v), "the stored answer");
        }
        let (status, _, v) = d.send("POST", format!("{base}/files/upload"), vec![], Some(json!({"op_id": op(), "issued_at": db::now_ms(), "step": "begin", "root": "r1", "path": ".config/fish/config.fish"}))).await.unwrap();
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("protected_path")), "{v}");
        assert!(d.nothing_sent(), "nothing protected reached the desktop");
        // The desktop's own protected_path (a folder holding a dotfile) passes through.
        let call = d.send("POST", format!("{base}/files/change"), vec![], Some(json!({"op_id": op(), "issued_at": db::now_ms(), "op": "duplicate", "root": "r1", "path": "holds"})));
        let r = d.next().await;
        assert_eq!(r.op, "files.duplicate");
        d.link.answer_for_tests(Res::err(r.id, ErrorCode::ProtectedPath, "refused: the folder holds a name starting with '.'"));
        let (status, _, v) = call.await.unwrap();
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("protected_path")), "{v}");
        // Reads may name them.
        let call = d.send("GET", format!("{base}/files/preview?root=r1&path=.gitattributes"), vec![], None);
        let r = d.next().await;
        assert_eq!(r.op, "files.preview");
        d.link.answer_for_tests(Res::ok(r.id, json!({"path": ".gitattributes", "size": 1, "mtime_ms": 1, "binary": false, "truncated": false, "text": "x"})));
        assert_eq!(call.await.unwrap().0, StatusCode::OK);
        // The roots answer: git_write is its own switch (off by default).
        let mut p = d.link.policy();
        p.capabilities.files = true;
        p.capabilities.git = true;
        d.link.set_policy_for_tests(p.clone());
        let (_, _, v) = d.send("GET", format!("{base}/files/roots"), vec![], None).await.unwrap();
        assert_eq!((v["git"].as_bool(), v["git_write"].as_bool()), (Some(true), Some(false)), "{v}");
        p.capabilities.git_write = true;
        d.link.set_policy_for_tests(p);
        let (_, _, v) = d.send("GET", format!("{base}/files/roots"), vec![], None).await.unwrap();
        assert_eq!((v["git"].as_bool(), v["git_write"].as_bool()), (Some(true), Some(true)), "{v}");
        // The desktop's refusal of a git write (git_write off there): 403 capability_disabled.
        let call = d.send("POST", format!("{base}/git/stage"), vec![], Some(json!({"op_id": op(), "issued_at": db::now_ms(), "root": "r1", "paths": ["a.txt"]})));
        let r = d.next().await;
        d.link.answer_for_tests(Res::err(r.id, ErrorCode::CapabilityDisabled, rea_protocol::wire_connector::GIT_WRITE_OFF));
        let (status, _, v) = call.await.unwrap();
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("capability_disabled")), "{v}");
        assert!(v["error"]["message"].as_str().unwrap().starts_with("Commits are off"));
        let _ = std::fs::remove_dir_all(&d.dir);
    }

    /// S14 narrowing on Hub-owned machines: a protected path never reaches the machine (422
    /// protected_path), the guard's own protected refusal (exit 4: a link into a dot-folder, a
    /// folder holding a dotfile, a dotfile's link target) keeps that code, its other refusals stay
    /// `refused`; git writes are off unless REA_GW_GIT_WRITE names the machine.
    #[tokio::test]
    async fn hub_changes_refuse_protected_paths_and_git_writes_are_off_by_default() {
        use base64::Engine;
        let root = config::Root { machine: None, path: "/srv/work".into() };
        let roots = vec![root.clone()];
        let change = |op: &str, path: &str, to: Option<&str>| ChangeReq { op_id: "op_1".into(), issued_at: 1, op: op.into(), root: "m07-x".into(), path: path.into(), to: to.map(str::to_owned) };
        for (op, path, to) in [("create", ".bashrc", None), ("mkdir", "a/.config", None), ("rename", "a.txt", Some(".gitattributes")), ("move", ".ssh", Some("k")), ("duplicate", ".git", None), ("trash", "BASHRC~1", None)] {
            let core = ScriptedCore::with(vec![]);
            let (status, body) = hub_change(&core, &root, &roots, &change(op, path, to)).await;
            assert_eq!((status.as_u16(), body["error"]["code"].as_str()), (422, Some("protected_path")), "{op} {path}: {body}");
            assert!(core.calls.lock().unwrap().is_empty(), "nothing reached the machine");
        }
        let exit = |code: i64, msg: &str| -> anyhow::Result<Value> { Ok(json!({"code": code, "stdout": "", "stderr": base64::engine::general_purpose::STANDARD.encode(msg), "truncated": false, "timed_out": false, "ms": 1})) };
        let core = ScriptedCore::with(vec![exit(4, "refused: names starting with '.' (dotfiles and dot-folders) are never created\n")]);
        let (status, body) = hub_change(&core, &root, &roots, &change("create", "linked/x.txt", None)).await;
        assert_eq!((status.as_u16(), body["error"]["code"].as_str()), (422, Some("protected_path")), "{body}");
        assert!(body["error"]["message"].as_str().unwrap().starts_with("refused: names starting with '.'"), "{body}");
        let core = ScriptedCore::with(vec![exit(3, "refused: outside\n")]);
        let (_, body) = hub_change(&core, &root, &roots, &change("create", "x.txt", None)).await;
        assert_eq!(body["error"]["code"], "refused");
        let (status, body) = git_write_off(Some("box-1"));
        assert_eq!((status, body["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("capability_disabled")));
        assert!(body["error"]["message"].as_str().unwrap().contains("REA_GW_GIT_WRITE") && body["error"]["message"].as_str().unwrap().contains("box-1"));
        let cfg_off = config::parse_git_write("").unwrap();
        assert!(cfg_off.is_empty());
    }

    /// S14 narrowing review B7 (and F9): a desktop whose reported policy has `git_write` off gets
    /// `403 capability_disabled` (the connector's own `GIT_WRITE_OFF`) from the Hub on every git
    /// write route, and nothing is sent (a connector from before the narrowing would not refuse);
    /// `files/roots` names a read-only shared folder with why. The control: with `git_write` on,
    /// the stage goes to the desktop.
    #[tokio::test]
    async fn git_writes_to_a_desktop_with_git_write_off_never_leave_the_hub() {
        let mut d = desk("files-gwoff");
        let base = format!("/api/v2/machines/{}", d.mid);
        let mut p = d.link.policy();
        p.capabilities.files = true;
        p.capabilities.git = true;
        p.roots = vec![
            rea_protocol::wire_connector::Root { id: "r1".into(), label: "Work".into(), path: "/home/u/work".into() },
            rea_protocol::wire_connector::Root { id: "r2".into(), label: "Cfg".into(), path: "/home/u/.config/x".into() },
        ];
        p.read_only.insert("r2".into(), "this shared folder is or lies in a dot-folder of the home folder".into());
        d.link.set_policy_for_tests(p.clone());
        for (route, body) in [
            ("git/stage", json!({"op_id": op(), "issued_at": db::now_ms(), "root": "r1", "paths": ["a.txt"]})),
            ("git/unstage", json!({"op_id": op(), "issued_at": db::now_ms(), "root": "r1", "paths": ["a.txt"]})),
            ("git/commit", json!({"op_id": op(), "issued_at": db::now_ms(), "root": "r1", "message": "m"})),
            ("git/worktrees", json!({"op_id": op(), "issued_at": db::now_ms(), "root": "r1", "name": "feature"})),
        ] {
            let (status, _, v) = d.send("POST", format!("{base}/{route}"), vec![], Some(body)).await.unwrap();
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("capability_disabled")), "{route}: {v}");
            assert_eq!(v["error"]["message"].as_str(), Some(rea_protocol::wire_connector::GIT_WRITE_OFF), "{route}");
        }
        assert!(d.nothing_sent(), "no git write reached the desktop");
        let (_, _, v) = d.send("GET", format!("{base}/files/roots"), vec![], None).await.unwrap();
        assert!(v["roots"][0].get("read_only").is_none() && v["roots"][1]["read_only"].as_str().is_some_and(|w| w.contains("dot-folder")), "{v}");
        assert_eq!(v["git_write"], false, "{v}");
        // The control: git_write on, the stage goes to the desktop.
        p.capabilities.git_write = true;
        d.link.set_policy_for_tests(p);
        let call = d.send("POST", format!("{base}/git/stage"), vec![], Some(json!({"op_id": op(), "issued_at": db::now_ms(), "root": "r1", "paths": ["a.txt"]})));
        let r = d.next().await;
        assert_eq!(r.op, "git.stage");
        d.link.answer_for_tests(Res::ok(r.id, json!({"staged": ["a.txt"]})));
        assert_eq!(call.await.unwrap().0, StatusCode::OK);
        let _ = std::fs::remove_dir_all(&d.dir);
    }

    /// S14 narrowing review F8: the Hub-owned arm of the git write routes ([`hub_git_route`], what
    /// `git_write` calls for a Hub core or Hub-SSH machine): with `REA_GW_GIT_WRITE` not naming the
    /// machine, stage, unstage and commit are `403 capability_disabled` and the core is never
    /// called; named, the write runs there; a Hub-SSH alias not named stays off. Without the guard
    /// this test fails (the scripted core would be called).
    #[tokio::test]
    async fn the_hub_git_write_route_guard_keeps_writes_off_unless_named() {
        let roots = vec![config::Root { machine: None, path: "/srv/work".into() }, config::Root { machine: Some("box-1".into()), path: "/home/rea/work".into() }];
        let req = |machine: Option<&str>, path: &str, message: Option<&str>| GitReq {
            op_id: "op_3".into(),
            issued_at: 1,
            root: hub_root_id(machine, path),
            paths: Some(vec!["a.txt".into()]),
            message: message.map(str::to_owned),
            name: None,
            base: None,
        };
        let exit0 = || -> anyhow::Result<Value> { Ok(json!({"code": 0, "stdout": "", "stderr": "", "truncated": false, "timed_out": false, "ms": 1})) };
        let dir = crate::db::tests::temp("hub-gw-off");
        let off = crate::State::for_tests_with(&dir, false, |c| c.roots = roots.clone());
        for (op, message) in [("stage", None), ("unstage", None), ("commit", Some("m"))] {
            for (machine, path) in [(None, "/srv/work"), (Some("box-1"), "/home/rea/work")] {
                let core = ScriptedCore::with(vec![exit0(), exit0(), exit0()]);
                let (status, body) = hub_git_route(&off.cfg, machine, &core, &req(machine, path, message), op, &["a.txt".to_owned()]).await;
                assert_eq!((status, body["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("capability_disabled")), "{op} {machine:?}: {body}");
                assert!(body["error"]["message"].as_str().unwrap().contains("REA_GW_GIT_WRITE"), "{body}");
                assert!(core.calls.lock().unwrap().is_empty(), "{op} {machine:?}: nothing reached the machine");
            }
        }
        // Named (@hub): the Hub core's writes run there; box-1 not named stays off.
        let dir2 = crate::db::tests::temp("hub-gw-on");
        let on = crate::State::for_tests_with(&dir2, false, |c| {
            c.roots = roots.clone();
            c.git_write = vec![None];
        });
        let core = ScriptedCore::with(vec![exit0(), exit0(), exit0()]);
        let (status, body) = hub_git_route(&on.cfg, None, &core, &req(None, "/srv/work", None), "stage", &["a.txt".to_owned()]).await;
        assert_eq!(status, StatusCode::OK, "{body}");
        assert!(!core.calls.lock().unwrap().is_empty(), "the control: named, the stage reached the core");
        let core = ScriptedCore::with(vec![exit0()]);
        let (status, _) = hub_git_route(&on.cfg, Some("box-1"), &core, &req(Some("box-1"), "/home/rea/work", None), "stage", &["a.txt".to_owned()]).await;
        assert_eq!(status, StatusCode::FORBIDDEN);
        assert!(core.calls.lock().unwrap().is_empty());
        // A root of another machine is no root here.
        let core = ScriptedCore::with(vec![exit0()]);
        let (status, _) = hub_git_route(&on.cfg, None, &core, &req(Some("box-1"), "/home/rea/work", None), "stage", &["a.txt".to_owned()]).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        assert!(core.calls.lock().unwrap().is_empty());
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(dir2);
    }

    #[test]
    fn download_names_are_safe_headers() {
        let d = content_disposition("naïve \"report\";.txt");
        assert!(HeaderValue::from_str(&d).is_ok(), "{d}");
        assert!(d.starts_with("attachment; filename=\"na_ve _report__.txt\"; filename*=UTF-8''na%C3%AFve%20%22report%22%3B.txt"), "{d}");
    }
}
