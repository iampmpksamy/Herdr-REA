//! `/api/v2` (M08 slice S4): the Hub identity, step-up, ecosystem settings, pairing and devices.
//! Slice S5 adds the realtime socket (`/events`, sync_ws.rs), the terminal stream (`/attach`,
//! attach_v2.rs), machines, workspaces and terminals of Hub-owned cores (machines.rs,
//! workspace_ops.rs) and the lease route. Later slices add the connector link here.
//!
//! Three kinds of routes:
//! - public: `GET /hub` (always);
//! - owner: the M07 cookie session; every POST/PUT/PATCH/DELETE also passes `change_guard`
//!   (exact Origin + `x-csrf-token`), and sensitive ones need a step-up of 10 minutes or less
//!   (`403 reauth_required`). Device credentials (api.rs `session`) and, here only, `Bearer`
//!   tokens (reserved for future mobile clients) are refused;
//! - device (pairing requests and polls, self-revoke, the connector socket): 404 unless
//!   `REA_HUB_CONNECTORS=1` and the owner toggle is on; any `Cookie` or `Origin` header is refused
//!   (403), so a browser can never act on them; bodies are 4 KiB or less, a limit applied while
//!   the body is read (route layer), before any check of its content.
//!
//! Errors keep the v1 shape `{error:{code, message}}`.

// Guards return the finished error Response for an early return; its size does not matter here.
#![allow(clippy::result_large_err)]

use crate::api;
use crate::auth::Session;
use crate::db::{self, Audit};
use crate::devices::{DeviceError, Notice};
use crate::pairing::PairError;
use crate::{AppState, config, proxy};
use axum::body::Bytes;
use axum::extract::rejection::BytesRejection;
use axum::extract::{ConnectInfo, DefaultBodyLimit, Path, State};
use axum::http::{HeaderMap, StatusCode, header};
use axum::response::{IntoResponse, Response};
use axum::routing::{delete, get, post};
use axum::{Json, Router};
use rea_protocol::wire_pairing::{HubIdentity, PairPoll, PairRequest, SelfRevoke};
use rea_protocol::{PROTOCOLS, limits};
use serde::Deserialize;
use serde::de::DeserializeOwned;
use serde_json::{Value, json};
use std::net::{IpAddr, SocketAddr};

type R<T> = Result<T, Response>;

pub fn routes() -> Router<AppState> {
    // Device bodies are read with a 4 KiB limit (TM-20), not the global 256 KiB.
    let device_limit = || DefaultBodyLimit::max(limits::PAIRING_BODY_MAX);
    Router::new()
        .route("/hub", get(hub))
        .route("/auth/reauth", post(reauth))
        .route("/settings/ecosystem", get(settings).put(put_settings))
        .route("/pairing/windows", post(open_window))
        .route("/pairing/windows/current", delete(close_window))
        .route("/pairing/requests", get(pending).post(submit).layer(device_limit()))
        .route("/pairing/requests/{id}/approve", post(approve))
        .route("/pairing/requests/{id}/deny", post(deny))
        .route("/pairing/requests/{id}/poll", post(poll).layer(device_limit()))
        .route("/device/self/revoke", post(self_revoke).layer(device_limit()))
        .route("/devices", get(devices))
        .route("/devices/{id}", axum::routing::patch(rename_device))
        .route("/devices/{id}/revoke", post(revoke_device))
        .route("/connector", get(crate::link::endpoint))
        // M10 (ADR-21): phones and tablets. Device routes (no cookie, no Origin, 4 KiB) for
        // pairing and self-revoke; `hello` and `reauth` take a signed request (mobile.rs `guard`).
        .route("/mobile/pairing/requests", post(crate::mobile::submit_route).layer(device_limit()))
        .route("/mobile/pairing/requests/{id}/poll", post(crate::mobile::poll_route).layer(device_limit()))
        .route("/mobile/self/revoke", post(crate::mobile::self_revoke_route).layer(device_limit()))
        .route("/mobile/hello", post(crate::mobile::hello))
        .route("/mobile/reauth", post(crate::mobile::reauth))
        .route("/sync/status", get(sync_status))
        // S5: realtime, terminals, machines and workspaces of Hub-owned cores.
        .route("/events", get(crate::sync_ws::events))
        .route("/attach/{id}/{*address}", get(crate::attach_v2::attach))
        .route("/machines", get(list_machines).post(add_machine))
        .route("/machines/{id}", get(get_machine).patch(patch_machine).delete(forget_machine))
        .route("/machines/{id}/review", post(review_machine))
        .route("/machines/{id}/rebind", post(rebind_machine))
        // S13: import, duplicates, merge, forget, the review preview and SSH machines with
        // their host keys confirmed.
        .route("/machines/host-key", post(host_key))
        .route("/machines/sightings", get(list_sightings))
        .route("/machines/import/preview", get(import_preview))
        .route("/machines/import/commit", post(import_commit))
        .route("/machines/{id}/connect", post(connect_machine))
        .route("/machines/{id}/review-preview", get(review_preview))
        .route("/machines/{id}/merge-preview", get(merge_preview))
        .route("/machines/{id}/merge", post(merge_machine))
        .route("/machines/{id}/workspace", get(crate::workspace_ops::get_workspace))
        .route("/machines/{id}/workspace/ops", post(crate::workspace_ops::workspace_ops).layer(DefaultBodyLimit::max(limits::WORKSPACE_OPS_BODY_MAX)))
        .route("/machines/{id}/terminals", post(crate::workspace_ops::start_terminal))
        .route("/terminals", get(list_terminals))
        .route("/terminals/{id}/{address}", get(get_terminal))
        .route("/terminals/{id}/{address}/lease", post(lease))
        // S11: agents and Needs You.
        .route("/terminals/{id}/{address}/seen", post(crate::agents::terminal_seen))
        .route("/terminals/{id}/{address}/pin", post(crate::agents::terminal_pin))
        .route("/agents", get(crate::agents::agents))
        .route("/inbox", get(crate::agents::inbox))
        .route("/inbox/{id}/seen", post(crate::agents::inbox_seen))
        .route("/inbox/{id}/answer", post(crate::agents::inbox_answer))
        // S12: shared preferences.
        .route("/prefs", get(crate::prefs::get_prefs).patch(crate::prefs::patch_prefs))
        // S14: Files and Git on the machine that owns them (files_v2.rs).
        .route("/machines/{id}/files/roots", get(crate::files_v2::roots))
        .route("/machines/{id}/files/list", get(crate::files_v2::list))
        .route("/machines/{id}/files/stat", get(crate::files_v2::stat))
        .route("/machines/{id}/files/preview", get(crate::files_v2::preview))
        .route("/machines/{id}/files/download", get(crate::files_v2::download))
        .route("/machines/{id}/files/change", post(crate::files_v2::change))
        .route("/machines/{id}/files/upload", post(crate::files_v2::upload).layer(DefaultBodyLimit::max(crate::files_v2::UPLOAD_BODY_MAX)))
        .route("/machines/{id}/git/status", get(crate::files_v2::git_status))
        .route("/machines/{id}/git/diff", get(crate::files_v2::git_diff))
        .route("/machines/{id}/git/branches", get(crate::files_v2::git_branches))
        .route("/machines/{id}/git/stage", post(crate::files_v2::git_stage))
        .route("/machines/{id}/git/unstage", post(crate::files_v2::git_unstage))
        .route("/machines/{id}/git/commit", post(crate::files_v2::git_commit))
        .route("/machines/{id}/git/worktrees", get(crate::files_v2::git_worktrees).post(crate::files_v2::git_worktree_add))
        // Every other body here is 256 KiB or less (the global limit allows the 1.25 MiB route).
        .layer(DefaultBodyLimit::max(crate::api::MAX_BODY))
}

// ---- helpers ----------------------------------------------------------------------------------

pub(crate) fn fail(status: StatusCode, code: &str, message: impl Into<String>, extra: Value) -> Response {
    let mut body = json!({"error": {"code": code, "message": message.into()}});
    if let (Some(b), Value::Object(x)) = (body.as_object_mut(), extra) {
        b.extend(x);
    }
    (status, Json(body)).into_response()
}

pub(crate) fn internal(e: impl std::fmt::Display) -> Response {
    tracing::warn!("request failed: {e:#}");
    fail(StatusCode::INTERNAL_SERVER_ERROR, "internal", "Something went wrong on the Hub", Value::Null)
}

fn client_ip(st: &AppState, peer: SocketAddr, headers: &HeaderMap) -> IpAddr {
    proxy::of(&st.cfg, peer, headers)
}

/// `/api/v2` reserves `Bearer` for future mobile clients: refused here (401
/// `device_credential_refused`), while `/api/v1` keeps 0.7.0's behaviour.
fn no_bearer(headers: &HeaderMap) -> R<()> {
    if api::bearer_credential(headers) {
        return Err(api::device_credential_refused().into_response());
    }
    Ok(())
}

pub(crate) fn owner(st: &AppState, headers: &HeaderMap) -> R<Session> {
    no_bearer(headers)?;
    api::session(st, headers).map_err(IntoResponse::into_response)
}

pub(crate) fn change(st: &AppState, headers: &HeaderMap) -> R<Session> {
    no_bearer(headers)?;
    api::change_guard(st, headers).map_err(IntoResponse::into_response)
}

/// A sensitive action: a change from an allowed origin with the CSRF token, and a step-up of
/// 10 minutes or less (`POST /api/v2/auth/reauth`).
fn stepped_up(st: &AppState, headers: &HeaderMap) -> R<Session> {
    let s = change(st, headers)?;
    if !s.stepped_up(db::now_ms()) {
        return Err(fail(StatusCode::FORBIDDEN, "reauth_required", "Confirm your password first (step-up, valid 10 minutes)", Value::Null));
    }
    Ok(s)
}

pub(crate) fn parse<T: DeserializeOwned>(body: &[u8]) -> R<T> {
    serde_json::from_slice(body).map_err(|e| fail(StatusCode::BAD_REQUEST, "invalid", format!("Bad request body: {e}"), Value::Null))
}

/// `REA_HUB_CONNECTORS=1` and the owner toggle.
pub fn connectors_active(st: &AppState) -> bool {
    st.cfg.hub_connectors && st.hub.connectors_enabled()
}

/// Device routes: 404 unless connectors are active; a browser's cookie or Origin is refused;
/// bodies are 4 KiB or less.
pub(crate) fn device_route(st: &AppState, headers: &HeaderMap, body: Option<&[u8]>) -> R<()> {
    device_route_if(connectors_active(st), headers, body)
}

/// [`device_route`] for a route family that is on when `active` (M10: the mobile device routes
/// follow `REA_HUB_MOBILE` and their own owner toggle).
pub(crate) fn device_route_if(active: bool, headers: &HeaderMap, body: Option<&[u8]>) -> R<()> {
    if !active {
        return Err(fail(StatusCode::NOT_FOUND, "not_found", "Not found", Value::Null));
    }
    if headers.contains_key(header::COOKIE) {
        return Err(fail(StatusCode::FORBIDDEN, "cookie_refused", "Device routes take no browser cookie", Value::Null));
    }
    if headers.contains_key(header::ORIGIN) {
        return Err(fail(StatusCode::FORBIDDEN, "origin_refused", "Device routes are not for browsers", Value::Null));
    }
    if body.is_some_and(|b| b.len() > limits::PAIRING_BODY_MAX) {
        return Err(too_large());
    }
    Ok(())
}

fn too_large() -> Response {
    fail(StatusCode::PAYLOAD_TOO_LARGE, "too_large", "The body is over 4 KiB", Value::Null)
}

/// A device route's body: the route checks first (404, 403), then the body as read under the
/// route's 4 KiB limit (`413 too_large` when it was cut off), then its length again.
fn device_body(st: &AppState, headers: &HeaderMap, body: Result<Bytes, BytesRejection>) -> R<Bytes> {
    device_route(st, headers, None)?;
    let body = body.map_err(|e| {
        if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
            too_large()
        } else {
            fail(StatusCode::BAD_REQUEST, "invalid", "The body could not be read", Value::Null)
        }
    })?;
    device_route(st, headers, Some(&body))?;
    Ok(body)
}

fn pair_err(e: PairError) -> Response {
    if let PairError::Internal(x) = &e {
        return internal(x);
    }
    let extra = match &e {
        PairError::NotPending(state) => json!({"state": state}),
        _ => Value::Null,
    };
    fail(e.status(), e.code(), e.message(), extra)
}

pub(crate) fn device_err(e: DeviceError) -> Response {
    match e {
        DeviceError::Internal(x) => internal(x),
        DeviceError::RevMismatch(cur) => fail(StatusCode::CONFLICT, "rev_mismatch", "The device changed meanwhile", json!({"current": cur})),
        DeviceError::Invalid(m) => fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", m, Value::Null),
        e => {
            let msg = match &e {
                DeviceError::NotFound => "No such device",
                DeviceError::Revoked => "The device is revoked",
                DeviceError::Expired => "The device credential expired",
                DeviceError::BadSignature => "The signature does not verify",
                DeviceError::Stale => "The request's time is more than 120 s from the Hub's",
                DeviceError::KeyInUse => "This key belongs to another device",
                _ => "Refused",
            };
            fail(e.status(), e.code(), msg, Value::Null)
        }
    }
}

async fn blocking<T: Send + 'static>(f: impl FnOnce() -> T + Send + 'static) -> R<T> {
    tokio::task::spawn_blocking(f).await.map_err(internal)
}

// ---- Hub identity, step-up, settings ---------------------------------------------------------

pub fn identity(st: &AppState) -> R<HubIdentity> {
    let pairing_open = (connectors_active(st) || crate::mobile::active(st)) && st.pairing.current(db::now_ms()).map_err(internal)?.is_some();
    Ok(HubIdentity {
        hub_id: st.hub.id.clone(),
        name: st.hub.name(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        hub_pubkey: st.hub.key.public_b64u.clone(),
        hub_fpr: st.hub.key.fingerprint.clone(),
        protocols: PROTOCOLS.iter().map(|p| p.to_string()).collect(),
        connectors_enabled: connectors_active(st),
        mobile_enabled: crate::mobile::active(st),
        pairing_open,
        server_time_ms: db::now_ms(),
    })
}

/// `GET /api/v2/hub`: public and always available, so a connector can probe and pin the Hub.
async fn hub(State(st): State<AppState>) -> Response {
    match identity(&st) {
        Ok(h) => Json(h).into_response(),
        Err(r) => r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReauthBody {
    password: String,
}

/// `POST /api/v2/auth/reauth {password}`: step-up for 10 minutes, rate-limited like login.
async fn reauth(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, body: Bytes) -> Response {
    let s = match change(&st, &headers) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let ip = client_ip(&st, peer, &headers);
    if st.auth.rate_limited(ip) {
        return fail(StatusCode::TOO_MANY_REQUESTS, "rate_limited", "Too many failed attempts; wait ten minutes", Value::Null);
    }
    let b: ReauthBody = match parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    if b.password.len() > crate::auth::MAX_PASSWORD {
        return fail(StatusCode::BAD_REQUEST, "invalid", "Too long", Value::Null);
    }
    let st2 = st.clone();
    match blocking(move || st2.auth.reauth(&s.id, &b.password, ip)).await {
        Ok(Ok(Some(until))) => Json(json!({"reauth_until": until})).into_response(),
        Ok(Ok(None)) => fail(StatusCode::UNAUTHORIZED, "bad_credentials", "Wrong password", Value::Null),
        Ok(Err(e)) => internal(e),
        Err(r) => r,
    }
}

fn settings_view(st: &AppState) -> Value {
    json!({
        "connectors_env": st.cfg.hub_connectors,
        "connectors_enabled": st.hub.connectors_enabled(),
        "connectors_active": connectors_active(st),
        "mobile_env": st.cfg.hub_mobile,
        "mobile_enabled": st.hub.mobile_enabled(),
        "mobile_active": crate::mobile::active(st),
        "hub_name": st.hub.name(),
        "hub_name_from_env": st.cfg.hub_name.is_some(),
        "hub_id": st.hub.id,
        "hub_fpr": st.hub.key.fingerprint,
        "version": env!("CARGO_PKG_VERSION"),
    })
}

async fn settings(State(st): State<AppState>, headers: HeaderMap) -> Response {
    match owner(&st, &headers) {
        Ok(_) => Json(settings_view(&st)).into_response(),
        Err(r) => r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct SettingsBody {
    connectors_enabled: Option<bool>,
    /// M10: phones and tablets.
    mobile_enabled: Option<bool>,
    hub_name: Option<String>,
}

/// `PUT /api/v2/settings/ecosystem {connectors_enabled?, mobile_enabled?, hub_name?}` (step-up;
/// audited).
async fn put_settings(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, body: Bytes) -> Response {
    if let Err(r) = stepped_up(&st, &headers) {
        return r;
    }
    let ip = client_ip(&st, peer, &headers).to_string();
    let b: SettingsBody = match parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let name = match b.hub_name.as_deref() {
        None => None,
        Some(_) if st.cfg.hub_name.is_some() => return fail(StatusCode::CONFLICT, "set_by_environment", "REA_HUB_NAME sets the Hub's name", Value::Null),
        Some(n) => match config::parse_hub_name(n) {
            Ok(n) => Some(n),
            Err(e) => return fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", e.to_string(), Value::Null),
        },
    };
    let mut turned_off = false;
    {
        let db = st.db.lock();
        let res = (|| -> anyhow::Result<()> {
            if let Some(on) = b.connectors_enabled
                && on != st.hub.connectors_enabled()
            {
                turned_off = !on;
                db.execute("UPDATE hub SET connectors_enabled = ?1, rev = rev + 1 WHERE id = 1", rusqlite::params![on as i64])?;
                db::audit(&db, &Audit { event: "connectors_enabled", detail: if on { "on" } else { "off" }, actor: "owner", machine_id: None, ip: &ip })?;
                st.hub.set_connectors_enabled(on);
            }
            if let Some(on) = b.mobile_enabled
                && on != st.hub.mobile_enabled()
            {
                turned_off |= !on;
                db.execute("UPDATE hub SET mobile_enabled = ?1, rev = rev + 1 WHERE id = 1", rusqlite::params![on as i64])?;
                db::audit(&db, &Audit { event: "mobile_enabled", detail: if on { "on" } else { "off" }, actor: "owner", machine_id: None, ip: &ip })?;
                st.hub.set_mobile_enabled(on);
                // Off: open mobile sockets re-check themselves now and close.
                st.mobile.bump();
            }
            if let Some(n) = &name
                && *n != st.hub.name()
            {
                db.execute("UPDATE hub SET name = ?1, rev = rev + 1 WHERE id = 1", rusqlite::params![n])?;
                db::audit(&db, &Audit { event: "hub_renamed", detail: "", actor: "owner", machine_id: None, ip: &ip })?;
                st.hub.set_name(n);
            }
            Ok(())
        })();
        if let Err(e) = res {
            return internal(e);
        }
    }
    // Turning desktop connections (or phones and tablets) off also ends an open pairing window
    // and its pending requests, so turning them on later never revives an old code.
    if turned_off && let Err(e) = st.pairing.close_window("connectors_off", &ip, db::now_ms()) {
        return internal(e);
    }
    let _ = st.notices.send(Notice::Hub);
    Json(settings_view(&st)).into_response()
}

// ---- pairing ------------------------------------------------------------------------------------

/// `POST /api/v2/pairing/windows` (step-up): `{window_id, code, expires_at}`; the code is shown
/// once. Refused while connectors are off (a desktop could not reach the request route).
async fn open_window(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap) -> Response {
    let s = match stepped_up(&st, &headers) {
        Ok(s) => s,
        Err(r) => return r,
    };
    // M10: a window serves desktops and phones alike; one of the two must be on.
    if !connectors_active(&st) && !crate::mobile::active(&st) {
        return fail(StatusCode::CONFLICT, "connectors_disabled", "Turn on desktop connections or phones and tablets first (Settings > Ecosystem)", Value::Null);
    }
    let ip = client_ip(&st, peer, &headers).to_string();
    match st.pairing.open_window(&s.id, &ip, db::now_ms()) {
        Ok(w) => (StatusCode::CREATED, Json(json!({"window_id": w.window_id, "code": w.code, "expires_at": w.expires_at, "hub_fpr": st.hub.key.fingerprint}))).into_response(),
        Err(e) => internal(e),
    }
}

async fn close_window(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap) -> Response {
    if let Err(r) = change(&st, &headers) {
        return r;
    }
    let ip = client_ip(&st, peer, &headers).to_string();
    match st.pairing.close_window("owner", &ip, db::now_ms()) {
        Ok(closed) => Json(json!({"closed": closed})).into_response(),
        Err(e) => internal(e),
    }
}

async fn pending(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = owner(&st, &headers) {
        return r;
    }
    match st.pairing.pending(db::now_ms()) {
        Ok(mut v) => {
            v["hub_fpr"] = json!(st.hub.key.fingerprint);
            Json(v).into_response()
        }
        Err(e) => internal(e),
    }
}

/// `POST /api/v2/pairing/requests` (public, gated, device-signed).
async fn submit(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, body: Result<Bytes, BytesRejection>) -> Response {
    let body = match device_body(&st, &headers, body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let now = db::now_ms();
    // No window: the route does not exist (whatever the body).
    match st.pairing.current(now) {
        Ok(Some(_)) => {}
        Ok(None) => return fail(StatusCode::NOT_FOUND, "not_found", "Not found", Value::Null),
        Err(e) => return internal(e),
    }
    let req: PairRequest = match parse(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let ip = client_ip(&st, peer, &headers);
    let st2 = st.clone();
    match blocking(move || st2.pairing.submit(&st2.hub.id, &st2.hub.key.public_b64u, &req, ip, now)).await {
        Ok(Ok(created)) => (StatusCode::CREATED, Json(created)).into_response(),
        Ok(Err(e)) => pair_err(e),
        Err(r) => r,
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ApproveBody {
    fingerprint_confirmed: bool,
    name: Option<String>,
}

/// `POST /api/v2/pairing/requests/{id}/approve {fingerprint_confirmed:true, name?}` (step-up).
async fn approve(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>, body: Bytes) -> Response {
    let s = match stepped_up(&st, &headers) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let b: ApproveBody = match parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let ip = client_ip(&st, peer, &headers).to_string();
    match st.pairing.approve(&id, &s.id, b.fingerprint_confirmed, b.name.as_deref(), crate::mobile::active(&st), &ip, db::now_ms()) {
        Ok(a) => Json(a).into_response(),
        Err(e) => pair_err(e),
    }
}

async fn deny(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(r) = change(&st, &headers) {
        return r;
    }
    let ip = client_ip(&st, peer, &headers).to_string();
    match st.pairing.deny(&id, &ip, db::now_ms()) {
        Ok(()) => Json(json!({"request_id": id, "state": "denied"})).into_response(),
        Err(e) => pair_err(e),
    }
}

/// `POST /api/v2/pairing/requests/{id}/poll {ts, sig}` (public, gated, device-signed).
async fn poll(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>, body: Result<Bytes, BytesRejection>) -> Response {
    let body = match device_body(&st, &headers, body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let b: PairPoll = match parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let ip = client_ip(&st, peer, &headers).to_string();
    let st2 = st.clone();
    match blocking(move || st2.pairing.poll(st2.hub.key.pair(), &st2.hub.id, &id, &b, &ip, db::now_ms())).await {
        Ok(Ok((StatusCode::OK, a, _))) => Json(a).into_response(),
        Ok(Ok((status, a, reason))) => {
            // 410 {state, reason?}: the final states, also as the usual error shape.
            let mut v = serde_json::to_value(&a).unwrap_or(Value::Null);
            let state = v["state"].as_str().unwrap_or("gone").to_owned();
            if let Some(r) = reason {
                v["reason"] = json!(r);
            }
            v["error"] = json!({"code": state, "message": format!("The pairing request is {state}")});
            (status, Json(v)).into_response()
        }
        Ok(Err(e)) => pair_err(e),
        Err(r) => r,
    }
}

// ---- devices ------------------------------------------------------------------------------------

/// `POST /api/v2/device/self/revoke {device_id, ts, sig}` (public, gated, device-signed).
async fn self_revoke(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, body: Result<Bytes, BytesRejection>) -> Response {
    let body = match device_body(&st, &headers, body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let b: SelfRevoke = match parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let ip = client_ip(&st, peer, &headers).to_string();
    let st2 = st.clone();
    match blocking(move || st2.devices.self_revoke(&st2.hub.id, &b.device_id, b.ts, &b.sig, &ip, db::now_ms())).await {
        Ok(Ok(newly)) => Json(json!({"revoked": true, "already": !newly})).into_response(),
        Ok(Err(e)) => device_err(e),
        Err(r) => r,
    }
}

/// `GET /api/v2/devices`: every paired device (browser sessions stay on /api/v1/sessions).
async fn devices(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = owner(&st, &headers) {
        return r;
    }
    // M10: phones and tablets follow the desktops (kind `mobile`, with `form` and `model`).
    match st.devices.list().and_then(|mut list| {
        list.extend(st.mobile.list(db::now_ms())?);
        Ok(list)
    }) {
        Ok(list) => Json(list).into_response(),
        Err(e) => internal(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RenameBody {
    name: String,
    base_rev: u64,
}

/// `PATCH /api/v2/devices/{id} {name, base_rev}` (step-up; 409 with the current record).
async fn rename_device(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>, body: Bytes) -> Response {
    if let Err(r) = stepped_up(&st, &headers) {
        return r;
    }
    let b: RenameBody = match parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let ip = client_ip(&st, peer, &headers).to_string();
    if matches!(st.mobile.get(&id), Ok(Some(_))) {
        return match st.mobile.rename(&id, &b.name, b.base_rev, &ip, db::now_ms()) {
            Ok(d) => Json(d).into_response(),
            Err(e) => device_err(e),
        };
    }
    match st.devices.rename(&id, &b.name, b.base_rev, &ip) {
        Ok(d) => Json(d).into_response(),
        Err(e) => device_err(e),
    }
}

/// `POST /api/v2/devices/{id}/revoke` (step-up). The device's terminals keep running; its live
/// link is told and closed (S7 subscribes to the revocation notice).
async fn revoke_device(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(r) = stepped_up(&st, &headers) {
        return r;
    }
    let ip = client_ip(&st, peer, &headers).to_string();
    if matches!(st.mobile.get(&id), Ok(Some(_))) {
        return match st.mobile.revoke(&id, "owner", "owner", &ip, db::now_ms()) {
            Ok(newly) => Json(json!({"device_id": id, "revoked": true, "already": !newly})).into_response(),
            Err(e) => device_err(e),
        };
    }
    match st.devices.revoke(&id, "owner", "owner", &ip, db::now_ms()) {
        Ok(newly) => Json(json!({"device_id": id, "revoked": true, "already": !newly})).into_response(),
        Err(e) => device_err(e),
    }
}

/// `GET /api/v2/sync/status`: sync health per machine (route, state, link figures).
async fn sync_status(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = owner(&st, &headers) {
        return r;
    }
    Json(crate::link::sync_status(&st)).into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReviewBody {
    accept: bool,
}

/// `POST /api/v2/machines/{id}/review {accept:true}`: the owner accepts a machine (a newly paired
/// desktop is held until then: MACHINE-REGISTRY.md "Migration review"). The preview itself is S13.
async fn review_machine(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>, body: Bytes) -> Response {
    if let Err(r) = change(&st, &headers) {
        return r;
    }
    let b: ReviewBody = match parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    if !b.accept {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", "Only {accept:true} is defined", Value::Null);
    }
    let ip = client_ip(&st, peer, &headers).to_string();
    if matches!(crate::machines::get(&st.db.lock(), &id), Ok(Some(m)) if m.deleted.is_some()) {
        return gone();
    }
    let r = crate::machines::review(&st.db.lock(), &id, &ip, db::now_ms());
    match r {
        Ok(Some(m)) => {
            crate::corewatch::publish_machine(&st, &id);
            // A Hub-SSH line held for the review is bound at the next poll (S13: now).
            st.watch.poll_soon();
            // A connector machine whose link waited for the review is routed now.
            if let Some(l) = st.links.machine(&id) {
                crate::link::reviewed(&st, &l);
            }
            Json(m.view()).into_response()
        }
        Ok(None) => fail(StatusCode::NOT_FOUND, "not_found", "No such machine", Value::Null),
        Err(e) => internal(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct RebindBody {
    core_id: String,
}

/// `POST /api/v2/machines/{id}/rebind {core_id}` (step-up): the held machine's new core is the
/// same machine (a wiped or reinstalled core). Its link resumes with a fresh snapshot.
async fn rebind_machine(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>, body: Bytes) -> Response {
    if let Err(r) = stepped_up(&st, &headers) {
        return r;
    }
    let b: RebindBody = match parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let ip = client_ip(&st, peer, &headers).to_string();
    let before = crate::machines::get(&st.db.lock(), &id).ok().flatten().and_then(|m| m.core_id);
    // S13: every registry check first (the Hub core untouched on a refusal); a Hub-SSH machine's
    // alias is then added again on the Hub core (its core refuses a changed core behind a line).
    let r = match crate::import::rebind(&st, &id, &b.core_id, &ip).await {
        Ok(m) => Ok(m),
        Err(crate::import::RebindFail::Registry(e)) => Err(e),
        Err(crate::import::RebindFail::Core(e)) => return add_err(e),
    };
    match r {
        Ok(m) => {
            // The retired core leaves the sync state (its terminals and leases were the old core's).
            if let Some(old) = before.filter(|o| *o != b.core_id) {
                let refs: Vec<(String, String)> = st.watch.terminal_refs().into_iter().filter(|(c, _)| *c == old).collect();
                // S13: a Hub-SSH machine's old core too (its alias now leads to the new one).
                if st.watch.forget_core(&old) {
                    for (c, a) in refs {
                        crate::corewatch::publish_removed(&st, &c, &a);
                    }
                }
            }
            crate::corewatch::publish_machine(&st, &id);
            if let Some(l) = st.links.machine(&id).filter(|l| l.core_id == b.core_id) {
                l.resume();
            }
            st.watch.poll_soon();
            Json(m.view()).into_response()
        }
        Err(crate::machines::RebindError::NotFound) => fail(StatusCode::NOT_FOUND, "not_found", "No such machine", Value::Null),
        Err(crate::machines::RebindError::Gone) => gone(),
        Err(crate::machines::RebindError::NotHeld) => fail(StatusCode::CONFLICT, "not_held", "This machine does not wait for that core id", Value::Null),
        Err(crate::machines::RebindError::Conflict(other)) => fail(StatusCode::CONFLICT, "identity_conflict", "Another machine holds that core id", json!({"machine_id": other})),
        Err(crate::machines::RebindError::Revoked) => fail(StatusCode::CONFLICT, "revoked", "This machine's device was revoked; pair the desktop again", Value::Null),
        Err(crate::machines::RebindError::Internal(e)) => internal(e),
    }
}

// ---- S13: import, duplicates, merge, forget, review preview, SSH machines ----------------------

fn gone() -> Response {
    fail(StatusCode::GONE, "gone", "This machine was forgotten", Value::Null)
}

fn registry_err(e: crate::machines::RegistryError) -> Response {
    use crate::machines::RegistryError as E;
    match e {
        E::NotFound => fail(StatusCode::NOT_FOUND, "not_found", "No such machine", Value::Null),
        E::Gone => gone(),
        E::RevMismatch(cur) => fail(StatusCode::CONFLICT, "rev_mismatch", "The machine changed meanwhile", json!({"current": cur})),
        E::Refused(code, msg) => fail(if matches!(code, "invalid" | "not_allowed") { StatusCode::UNPROCESSABLE_ENTITY } else { StatusCode::CONFLICT }, code, msg, Value::Null),
        E::Internal(e) => internal(e),
    }
}

fn add_err(e: crate::import::AddError) -> Response {
    fail(e.status, &e.code, e.message, e.extra)
}

/// A POST body of the S13 routes, read after the guard (contract amendment S5: 401 before the
/// body is read, JSON 413 `too_large`).
async fn small_body<T: DeserializeOwned>(headers: &HeaderMap, body: axum::body::Body) -> R<T> {
    let b = crate::workspace_ops::read_body(headers, body, crate::api::MAX_BODY).await?;
    parse(&b)
}

/// The live row of `{id}`: 404, or 410 for a forgotten one.
fn live_machine(st: &AppState, id: &str) -> R<crate::machines::MachineRow> {
    match crate::machines::get(&st.db.lock(), id) {
        Ok(Some(m)) if m.deleted.is_none() => Ok(m),
        Ok(Some(_)) => Err(gone()),
        Ok(None) => Err(fail(StatusCode::NOT_FOUND, "not_found", "No such machine", Value::Null)),
        Err(e) => Err(internal(e)),
    }
}

/// Removes a Hub-SSH alias from the Hub core (`machine.rm`; its terminals keep running there)
/// before its record is forgotten or merged: 503 when the Hub core is down (nothing changes).
async fn remove_alias(st: &AppState, alias: &str) -> R<()> {
    let core = st.core.get().await.map_err(|_| fail(StatusCode::SERVICE_UNAVAILABLE, "core_unavailable", "herdr-core is not reachable; nothing was changed", Value::Null))?;
    match core.call("machine.rm", json!({"machine": alias}), std::time::Duration::from_secs(30)).await {
        Ok(_) => Ok(()),
        Err(e) if rea_protocol::hc::error_kind(&e) == Some("machine_unknown") => Ok(()),
        Err(e) => {
            tracing::warn!("machine.rm {alias}: {e:#}");
            Err(fail(StatusCode::BAD_GATEWAY, "refused", "The Hub core could not remove the machine; nothing was changed", Value::Null))
        }
    }
}

/// `POST /api/v2/machines/host-key {target}` (owner, CSRF; it changes nothing): the host key the
/// machine shows now, as the Hub's own ssh would see it (open item 12; hostkey.rs).
async fn host_key(State(st): State<AppState>, headers: HeaderMap, body: axum::body::Body) -> Response {
    if let Err(r) = change(&st, &headers) {
        return r;
    }
    let b: rea_protocol::wire_sync::HostKeyRequest = match small_body(&headers, body).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    match crate::hostkey::preview(&b.target).await {
        Ok(p) => Json(p).into_response(),
        Err(e) => fail(e.status(), e.code(), e.message(), e.extra()),
    }
}

/// `POST /api/v2/machines {name?, target, host_key_fpr_confirmed}` (step-up): an SSH machine on
/// the Hub core (`machine.add`) and its `hub-ssh` row, only with the `SHA256:` fingerprint of the
/// key it shows confirmed (422 `fingerprint_required` without it; TM-18).
async fn add_machine(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, body: axum::body::Body) -> Response {
    if let Err(r) = stepped_up(&st, &headers) {
        return r;
    }
    let b: rea_protocol::wire_sync::AddMachineRequest = match small_body(&headers, body).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let ip = client_ip(&st, peer, &headers).to_string();
    let name = b.name.as_deref().map(str::trim).filter(|n| !n.is_empty());
    match crate::import::add_to_hub_core(&st, b.target.trim(), name, b.fingerprint(), None, &ip).await {
        Ok(a) => match crate::machines::get(&st.db.lock(), &a.machine_id) {
            Ok(Some(m)) => Json(m.view()).into_response(),
            Ok(None) => fail(StatusCode::NOT_FOUND, "not_found", "No such machine", Value::Null),
            Err(e) => internal(e),
        },
        Err(e) => add_err(e),
    }
}

/// `POST /api/v2/machines/{id}/connect`: a Hub-SSH machine is dialled now (`machine.connect`).
async fn connect_machine(State(st): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(r) = change(&st, &headers) {
        return r;
    }
    let m = match live_machine(&st, &id) {
        Ok(m) => m,
        Err(r) => return r,
    };
    let Some(alias) = m.hub_alias.clone().filter(|_| m.route == "hub-ssh") else {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", "Only a machine the Hub reaches over SSH reconnects from here", Value::Null);
    };
    match m.state.as_str() {
        "identity_conflict" => return fail(StatusCode::CONFLICT, "identity_conflict", "The machine's core changed; confirm the rebind first", Value::Null),
        "pending_review" | "revoked" => return fail(StatusCode::CONFLICT, "pending_review", "This machine waits for you to review it in the machine list; nothing was run", Value::Null),
        _ => {}
    }
    let core = match st.core.get().await {
        Ok(c) => c,
        Err(_) => return fail(StatusCode::SERVICE_UNAVAILABLE, "core_unavailable", "herdr-core is not reachable", Value::Null),
    };
    match core.call("machine.connect", json!({"machine": alias}), std::time::Duration::from_secs(60)).await {
        Ok(v) => {
            st.watch.poll_soon();
            Json(json!({"machine_id": id, "state": crate::machines::state_str(crate::machines::line_state(v.get("state").and_then(Value::as_str).unwrap_or(""))),
                        "why": v.get("why").and_then(Value::as_str).map(|w| rea_protocol::sanitize::display(w, limits::STATUS_MSG_MAX_CHARS))}))
            .into_response()
        }
        Err(e) if rea_protocol::hc::error_kind(&e) == Some("machine_unknown") => fail(StatusCode::CONFLICT, "no_route", "The Hub core no longer has this machine", Value::Null),
        Err(e) => fail(StatusCode::BAD_GATEWAY, "refused", rea_protocol::sanitize::display(&format!("{e:#}"), limits::STATUS_MSG_MAX_CHARS), Value::Null),
    }
}

#[derive(Deserialize)]
struct ForgetQuery {
    confirm: Option<String>,
}

/// `DELETE /api/v2/machines/{id}?confirm=forget` (step-up): a tombstone (30 days). A Hub-SSH
/// machine leaves the Hub core first (`machine.rm`); a connector machine's link closes (its
/// desktop, still paired, brings it back as `pending_review`). Nothing on the machine changes.
async fn forget_machine(
    State(st): State<AppState>,
    ConnectInfo(peer): ConnectInfo<SocketAddr>,
    headers: HeaderMap,
    Path(id): Path<String>,
    axum::extract::Query(q): axum::extract::Query<ForgetQuery>,
) -> Response {
    if let Err(r) = stepped_up(&st, &headers) {
        return r;
    }
    if q.confirm.as_deref() != Some("forget") {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", "Forgetting a machine needs ?confirm=forget", Value::Null);
    }
    let m = match live_machine(&st, &id) {
        Ok(m) => m,
        Err(r) => return r,
    };
    if m.route == "hub-core" {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "not_allowed", "The Hub's own core is never forgotten", Value::Null);
    }
    let alias = m.hub_alias.clone().filter(|_| m.route == "hub-ssh");
    // S13 review round 2: one alias change from before `machine.rm` until the route ended (a poll
    // that still listed the alias never makes a row of it); held to the end of this handler.
    let _work = match &alias {
        Some(_) => Some(crate::import::alias_work(&st).await),
        None => None,
    };
    if let Some(a) = &alias
        && let Err(r) = remove_alias(&st, a).await
    {
        return r;
    }
    let ip = client_ip(&st, peer, &headers).to_string();
    let r = crate::machines::forget(&mut st.db.lock(), &id, &ip, db::now_ms());
    let row = match r {
        Ok(row) => row,
        Err(e) => return registry_err(e),
    };
    crate::import::end_route(&st, &row).await;
    let returns = row.route == "connector" && crate::machines::device_paired(&st.db.lock(), &row).unwrap_or(false);
    Json(rea_protocol::wire_sync::ForgetResult { machine_id: id, forgotten: true, alias_removed: alias, returns_on_connect: returns }).into_response()
}

/// `GET /api/v2/machines/{id}/review-preview`: what accepting the machine brings in (its spaces,
/// live terminals, possible duplicates, space names other machines use, preferences it sets
/// otherwise). Reading it changes nothing.
async fn review_preview(State(st): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(r) = owner(&st, &headers) {
        return r;
    }
    match live_machine(&st, &id) {
        Ok(m) => Json(crate::import::review_preview(&st, &m).await).into_response(),
        Err(r) => r,
    }
}

/// `GET /api/v2/machines/sightings`: what each machine's core lists (every status).
async fn list_sightings(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = owner(&st, &headers) {
        return r;
    }
    match crate::import::sightings(&st.db.lock()) {
        Ok(rows) => Json(rows.iter().map(crate::import::sighting_view).collect::<Vec<_>>()).into_response(),
        Err(e) => internal(e),
    }
}

/// `GET /api/v2/machines/import/preview`: every online desktop is asked for its machine list
/// first (5 s at most), then the new sightings are classified.
async fn import_preview(State(st): State<AppState>, headers: HeaderMap) -> Response {
    let s = match owner(&st, &headers) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let (asked, answered) = crate::import::refresh(&st, &s.id).await;
    match crate::import::candidates(&st.db.lock()) {
        Ok(candidates) => Json(rea_protocol::wire_sync::ImportPreview { candidates, asked, answered }).into_response(),
        Err(e) => internal(e),
    }
}

/// `POST /api/v2/machines/import/commit {items}` (step-up). The whole batch is checked first (422
/// with `sighting_id`, nothing done): a sighting that is gone or done, `link` of a sighting that
/// is not `certain`, `add_to_hub` of a `certain` one, of a target the Hub cannot dial or without a
/// confirmed fingerprint, or (S13 review round 2) without the `target` the owner checked; and `409
/// sighting_changed` when the sighting names another target or core by now than the item (a
/// desktop's machine list changed since the preview). Then each item runs (an `add_to_hub` adds
/// exactly the item's target and expects its core); an add that fails is reported in its result.
async fn import_commit(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, body: axum::body::Body) -> Response {
    use rea_protocol::wire_sync::{Classification, ImportAction, ImportCommit, ImportCommitResult, ImportOutcome};
    if let Err(r) = stepped_up(&st, &headers) {
        return r;
    }
    let b: ImportCommit = match small_body(&headers, body).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let refuse = |code: &str, msg: &str, sg: &str| fail(StatusCode::UNPROCESSABLE_ENTITY, code, msg, json!({"sighting_id": sg}));
    if b.items.is_empty() || b.items.len() > 100 {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", "1 to 100 items", Value::Null);
    }
    let mut plan = Vec::new();
    {
        let db = st.db.lock();
        let live = match crate::machines::list(&db) {
            Ok(l) => l,
            Err(e) => return internal(e),
        };
        let mut seen = std::collections::BTreeSet::new();
        for item in &b.items {
            if !seen.insert(item.sighting_id.clone()) {
                return refuse("invalid", "A sighting is named twice", &item.sighting_id);
            }
            let s = match crate::import::sighting(&db, &item.sighting_id) {
                Ok(Some(s)) => s,
                Ok(None) => return refuse("not_found", "No such sighting (its machine stopped listing it?)", &item.sighting_id),
                Err(e) => return internal(e),
            };
            if s.status != "new" {
                return refuse("already_done", "This sighting was linked, imported or ignored already", &item.sighting_id);
            }
            let (class, matched, _) = crate::import::classify(&s, &live);
            match item.action {
                ImportAction::Link if class != Classification::Certain => {
                    return refuse("not_certain", "Only a machine with the same core id is linked; a host name match is never enough", &item.sighting_id);
                }
                ImportAction::AddToHub if class == Classification::Certain => {
                    return refuse("already_known", "This machine is in the registry already (same core id): link it instead", &item.sighting_id);
                }
                ImportAction::AddToHub if crate::hostkey::normalize_target(&s.target).is_none() => return refuse("invalid", "Its target is not an ssh target the Hub can dial", &item.sighting_id),
                ImportAction::AddToHub if item.fingerprint().is_none() => {
                    return refuse("fingerprint_required", "Check the machine's host key first and confirm the fingerprint it shows", &item.sighting_id);
                }
                ImportAction::AddToHub if item.name.as_deref().is_some_and(|n| !n.is_empty() && !rea_protocol::ids::is_machine_alias(n)) => {
                    return refuse("invalid", "A name is 1 to 32 of a-z, 0-9, '.', '_' or '-'", &item.sighting_id);
                }
                ImportAction::AddToHub if item.target.is_none() => {
                    return refuse("invalid", "Name the target whose host key you checked (and its core id as the preview showed it)", &item.sighting_id);
                }
                // S13 review round 2: the destination is the one the owner checked, never what the
                // sighting says by now.
                ImportAction::AddToHub if item.target.as_deref().and_then(crate::hostkey::normalize_target) != crate::hostkey::normalize_target(&s.target) || item.core_id != s.core_id => {
                    return fail(
                        StatusCode::CONFLICT,
                        "sighting_changed",
                        "This machine's entry changed since the preview (another target or core): check its host key again",
                        json!({"sighting_id": item.sighting_id, "target": s.target, "core_id": s.core_id}),
                    );
                }
                _ => {}
            }
            plan.push((item.clone(), s, matched));
        }
    }
    let ip = client_ip(&st, peer, &headers).to_string();
    let mut results = Vec::new();
    for (item, s, matched) in plan {
        let audit = |detail: &str, mid: Option<&str>| {
            let _ = db::audit(&st.db.lock(), &Audit { event: "machine_imported", detail, actor: "owner", machine_id: mid, ip: &ip });
        };
        let out = match item.action {
            ImportAction::Link => {
                let mid = matched.unwrap_or_default();
                let marked = crate::import::mark(&st.db.lock(), &s.id, "linked", Some(&mid));
                match marked {
                    Ok(()) => {
                        audit(&format!("link {} {}", s.id, s.alias), Some(&mid));
                        ImportOutcome { sighting_id: s.id, ok: true, machine_id: Some(mid), error: None }
                    }
                    Err(e) => return internal(e),
                }
            }
            ImportAction::Ignore => {
                let marked = crate::import::mark(&st.db.lock(), &s.id, "ignored", None);
                match marked {
                    Ok(()) => {
                        audit(&format!("ignore {} {}", s.id, s.alias), None);
                        ImportOutcome { sighting_id: s.id, ok: true, machine_id: None, error: None }
                    }
                    Err(e) => return internal(e),
                }
            }
            ImportAction::AddToHub => {
                let name = item.name.as_deref().map(str::trim).filter(|n| !n.is_empty());
                // The target and core the owner checked (equal to the sighting's when checked above).
                let target = item.target.as_deref().unwrap_or_default();
                match crate::import::add_to_hub_core(&st, target, name, item.fingerprint(), item.core_id.as_deref(), &ip).await {
                    Ok(a) => {
                        let _ = crate::import::mark(&st.db.lock(), &s.id, "imported", Some(&a.machine_id));
                        audit(&format!("add_to_hub {} {}", s.id, a.alias), Some(&a.machine_id));
                        ImportOutcome { sighting_id: s.id, ok: true, machine_id: Some(a.machine_id), error: None }
                    }
                    Err(e) => ImportOutcome { sighting_id: s.id, ok: false, machine_id: None, error: Some(e.as_code_message()) },
                }
            }
        };
        results.push(out);
    }
    Json(ImportCommitResult { results }).into_response()
}

#[derive(Deserialize)]
struct MergeQuery {
    into: String,
}

/// `GET /api/v2/machines/{id}/merge-preview?into=`: what merging the stale record `{id}` into the
/// live machine `into` does, and whether it may (machines.rs `merge_plan`).
async fn merge_preview(State(st): State<AppState>, headers: HeaderMap, Path(id): Path<String>, axum::extract::Query(q): axum::extract::Query<MergeQuery>) -> Response {
    if let Err(r) = owner(&st, &headers) {
        return r;
    }
    let live_link = st.links.machine(&id).is_some_and(|l| l.is_open());
    let plan = crate::machines::merge_plan(&st.db.lock(), &id, &q.into, live_link);
    match plan {
        Ok(p) => Json(rea_protocol::wire_sync::MergePreview {
            machine: p.source.view(),
            into: p.into.view(),
            allowed: p.refused.is_none(),
            refused: p.refused.map(|(code, message)| rea_protocol::wire_sync::CodeMessage { code: code.into(), message }),
            cores_moved: p.cores,
            alias_removed: p.alias,
            sightings_dropped: p.sightings_dropped,
            sightings_relinked: p.sightings_relinked,
        })
        .into_response(),
        Err(e) => registry_err(e),
    }
}

/// `POST /api/v2/machines/{id}/merge {into, base_rev}` (step-up): the stale record `{id}` is folded
/// into `into` (its core history moves there, it is forgotten; a Hub-SSH alias leaves the Hub core
/// first). Audited `machine_merged`.
async fn merge_machine(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>, body: axum::body::Body) -> Response {
    if let Err(r) = stepped_up(&st, &headers) {
        return r;
    }
    let b: rea_protocol::wire_sync::MergeRequest = match small_body(&headers, body).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let live_link = st.links.machine(&id).is_some_and(|l| l.is_open());
    // Checked first (the alias is removed before the database changes).
    let plan = crate::machines::merge_plan(&st.db.lock(), &id, &b.into, live_link);
    let plan = match plan {
        Ok(p) => p,
        Err(e) => return registry_err(e),
    };
    if let Some((code, msg)) = plan.refused {
        return registry_err(crate::machines::RegistryError::Refused(code, msg));
    }
    if plan.source.rev != b.base_rev {
        return registry_err(crate::machines::RegistryError::RevMismatch(Box::new(plan.source.view())));
    }
    // S13 review round 2: as forget (the source's core moves into `into`'s history: a poll that
    // still listed its alias would otherwise make a row that takes it away from there again).
    let _work = match &plan.alias {
        Some(_) => Some(crate::import::alias_work(&st).await),
        None => None,
    };
    if let Some(a) = &plan.alias
        && let Err(r) = remove_alias(&st, a).await
    {
        return r;
    }
    let ip = client_ip(&st, peer, &headers).to_string();
    let r = crate::machines::merge(&mut st.db.lock(), &id, &b.into, b.base_rev, live_link, &ip, db::now_ms());
    match r {
        Ok((plan, after)) => {
            crate::import::end_route(&st, &plan.source).await;
            crate::corewatch::publish_machine(&st, &after.id);
            Json(after.view()).into_response()
        }
        Err(e) => registry_err(e),
    }
}

// ---- S5: machines, terminals and leases of Hub-owned cores -------------------------------------

/// `GET /api/v2/machines`: every registry row (forgotten ones excepted).
async fn list_machines(State(st): State<AppState>, headers: HeaderMap) -> Response {
    if let Err(r) = owner(&st, &headers) {
        return r;
    }
    match crate::machines::list(&st.db.lock()) {
        Ok(rows) => Json(rows.iter().map(crate::machines::MachineRow::view).collect::<Vec<_>>()).into_response(),
        Err(e) => internal(e),
    }
}

/// `GET /api/v2/machines/{id}`.
async fn get_machine(State(st): State<AppState>, headers: HeaderMap, Path(id): Path<String>) -> Response {
    if let Err(r) = owner(&st, &headers) {
        return r;
    }
    match crate::machines::get(&st.db.lock(), &id) {
        Ok(Some(m)) if m.deleted.is_none() => Json(m.view()).into_response(),
        Ok(Some(_)) => fail(StatusCode::GONE, "gone", "This machine was forgotten", Value::Null),
        Ok(None) => fail(StatusCode::NOT_FOUND, "not_found", "No such machine", Value::Null),
        Err(e) => internal(e),
    }
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct MachinePatch {
    #[serde(default)]
    display_name: Option<String>,
    #[serde(default)]
    role: Option<rea_protocol::wire_sync::Role>,
    base_rev: u64,
}

/// `PATCH /api/v2/machines/{id} {display_name?, role?, base_rev}` (409 `rev_mismatch` with
/// `current`).
async fn patch_machine(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>, body: Bytes) -> Response {
    if let Err(r) = change(&st, &headers) {
        return r;
    }
    let b: MachinePatch = match parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let ip = client_ip(&st, peer, &headers).to_string();
    match crate::machines::patch(&st.db, &id, b.display_name.as_deref(), b.role, b.base_rev, &ip) {
        Ok(m) => {
            crate::corewatch::publish_machine(&st, &id);
            Json(m).into_response()
        }
        Err(crate::machines::PatchError::NotFound) => fail(StatusCode::NOT_FOUND, "not_found", "No such machine", Value::Null),
        Err(crate::machines::PatchError::Gone) => gone(),
        Err(crate::machines::PatchError::Invalid(m)) => fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", m, Value::Null),
        Err(crate::machines::PatchError::RevMismatch(cur)) => fail(StatusCode::CONFLICT, "rev_mismatch", "The machine changed meanwhile", json!({"current": cur})),
        Err(crate::machines::PatchError::Internal(e)) => internal(e),
    }
}

#[derive(Deserialize)]
struct TerminalsQuery {
    machine: Option<String>,
}

/// The views of Hub-owned terminals (connector machines' terminals arrive with S7), `you` for
/// this session.
fn terminal_views(st: &AppState, tag: &str, filter: impl Fn(&str, &str) -> bool) -> Vec<rea_protocol::wire_sync::TerminalView> {
    let mut out = Vec::new();
    for (core_id, address) in st.watch.terminal_refs().into_iter().filter(|(c, a)| filter(c, a)) {
        let (mut info, holder) = st.leases.info(&core_id, &address);
        if let Some(h) = info.holder.as_mut() {
            h.you = holder.as_deref() == Some(tag);
        }
        if let Some(v) = st.watch.view(&core_id, &address, info) {
            out.push(v);
        }
    }
    out
}

/// `GET /api/v2/terminals?machine=<id>`.
async fn list_terminals(State(st): State<AppState>, headers: HeaderMap, axum::extract::Query(q): axum::extract::Query<TerminalsQuery>) -> Response {
    let s = match owner(&st, &headers) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let tag = rea_protocol::ids::session_tag(&s.id);
    let views = terminal_views(&st, &tag, |core, _| q.machine.as_deref().is_none_or(|m| st.watch.route(core).is_some_and(|(mid, _)| mid == m)));
    Json(views).into_response()
}

/// `GET /api/v2/terminals/{core_id}/{address}`.
async fn get_terminal(State(st): State<AppState>, headers: HeaderMap, Path((core_id, address)): Path<(String, String)>) -> Response {
    let s = match owner(&st, &headers) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let tag = rea_protocol::ids::session_tag(&s.id);
    match terminal_views(&st, &tag, |c, a| c == core_id && a == address).pop() {
        Some(v) => Json(v).into_response(),
        None => fail(StatusCode::NOT_FOUND, "not_found", "No such terminal", Value::Null),
    }
}

/// `POST /api/v2/terminals/{core_id}/{address}/lease {action:'take'|'release', client_id, op_id,
/// issued_at, epoch?}` → `{epoch|null}`. A take writes a new epoch; that client's observing
/// stream (if any) is promoted in place and then announces the take (the holder demotes after
/// the taker controls). With no stream of that client the take is announced after 2 s (the PTY
/// may then reflow to the core's headless size until someone controls). A release needs the
/// holder's epoch (403 `not_holder`). The body is read after the session check.
async fn lease(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path((core_id, address)): Path<(String, String)>, body: axum::body::Body) -> Response {
    use rea_protocol::wire_sync::{LeaseAction, LeaseRequest};
    let s = match change(&st, &headers) {
        Ok(s) => s,
        Err(r) => return r,
    };
    let body = match crate::workspace_ops::read_body(&headers, body, crate::api::MAX_BODY).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let req: LeaseRequest = match parse(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    if !rea_protocol::ids::is_id(rea_protocol::ids::IdKind::Client, &req.client_id) {
        return fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", "client_id is cl_ + 26", Value::Null);
    }
    let kind = match req.action {
        LeaseAction::Take => "lease.take",
        LeaseAction::Release => "lease.release",
    };
    // The op log first (a retry gets its stored answer), then `issued_at` for a new op_id.
    match crate::workspace_ops::op_begin(&st, &req.op_id, "owner", &core_id, kind, &body, req.issued_at) {
        Ok(crate::workspace_ops::OpState::Run) => {}
        Ok(crate::workspace_ops::OpState::Done(code, v)) => return (code, Json(v)).into_response(),
        Err(r) => return r,
    }
    if let Some(route) = crate::endpoint::connector_for_core(&st, &core_id) {
        let (status, out) = match route {
            Err(e) => (e.status(), json!({"error": {"code": e.code(), "message": e.message()}})),
            Ok(_) if !rea_protocol::ids::is_terminal_address(&address) => (StatusCode::NOT_FOUND, json!({"error": {"code": "not_found", "message": "No such terminal"}})),
            Ok(link) => {
                let client = crate::link::client_ref(&req.client_id, &s.id, &crate::ws::client_label(&headers, false));
                let r = match (req.action, req.epoch) {
                    (LeaseAction::Take, _) => link.request("lease.take", Some(&req.op_id), req.issued_at, &client, json!({"address": address})).await,
                    (LeaseAction::Release, None) => Err(crate::link::LinkError::Remote(rea_protocol::wire_connector::ErrorBody::new(rea_protocol::wire_connector::ErrorCode::Invalid, "A release names the holder's epoch"))),
                    (LeaseAction::Release, Some(epoch)) => link.request("lease.release", Some(&req.op_id), req.issued_at, &client, json!({"address": address, "epoch": epoch})).await,
                };
                match r {
                    Ok(v) => (StatusCode::OK, json!({"epoch": v.get("epoch").cloned().unwrap_or(Value::Null)})),
                    // No reply in time, or the link dropped after the request went out: the
                    // take or release may have run on the desktop. Like every relayed
                    // interactive op: 202 unknown, stored for the op_id; the client reads the
                    // lease before it acts again.
                    Err(crate::link::LinkError::Timeout | crate::link::LinkError::Lost) => (StatusCode::ACCEPTED, json!({"status": "unknown", "op_id": req.op_id})),
                    Err(e) => e.body(),
                }
            }
        };
        crate::workspace_ops::op_finish(&st, &req.op_id, status, &out);
        return (status, Json(out)).into_response();
    }
    let (status, out) = match crate::attach_v2::resolve(&st, &core_id, &address).await {
        Err((code, err, msg)) => {
            let status = if code == rea_protocol::wire_terminal::close::NO_TERMINAL { StatusCode::NOT_FOUND } else { StatusCode::SERVICE_UNAVAILABLE };
            (status, json!({"error": {"code": err, "message": msg}}))
        }
        Ok(t) => {
            let ip = client_ip(&st, peer, &headers).to_string();
            let who = crate::leases::ClientIdent { client: req.client_id.clone(), session: rea_protocol::ids::session_tag(&s.id), label: crate::ws::client_label(&headers, false), v1: false, ip };
            match (req.action, req.epoch) {
                (LeaseAction::Take, _) => match st.leases.take(&t.leases, &t.address, &who).await {
                    Ok(epoch) => {
                        // Not announced here: that client's observing stream claims the grant,
                        // controls, then announces it (or the ticker does after 2 s).
                        st.leases.nudge(&t.leases);
                        (StatusCode::OK, json!({"epoch": epoch}))
                    }
                    Err(e) => (StatusCode::SERVICE_UNAVAILABLE, json!({"error": {"code": e.code(), "message": e.to_string()}})),
                },
                (LeaseAction::Release, None) => (StatusCode::UNPROCESSABLE_ENTITY, json!({"error": {"code": "invalid", "message": "A release names the holder's epoch"}})),
                (LeaseAction::Release, Some(epoch)) => match st.leases.release(&t.leases, &t.address, &who, epoch).await {
                    Ok(_) => (StatusCode::OK, json!({"epoch": null})),
                    Err(crate::leases::LeaseFail::Lease(rea_protocol::lease::LeaseError::NotHolder)) => (StatusCode::FORBIDDEN, json!({"error": {"code": "not_holder", "message": "Only the holder releases"}})),
                    Err(e) => (StatusCode::SERVICE_UNAVAILABLE, json!({"error": {"code": e.code(), "message": e.to_string()}})),
                },
            }
        }
    };
    crate::workspace_ops::op_finish(&st, &req.op_id, status, &out);
    (status, Json(out)).into_response()
}

#[cfg(test)]
pub(crate) mod tests {
    use crate::AppState;
    use axum::body::Body;
    use axum::extract::ConnectInfo;
    use axum::http::{Method, Request, StatusCode};
    use serde_json::Value;
    use std::net::SocketAddr;
    use tower::ServiceExt;

    const ORIGIN: &str = "http://127.0.0.1:8787";

    /// Every `(method, path)` that `routes()` declares, read from its source, so a route added
    /// there is covered without editing this test.
    pub(crate) fn declared_routes() -> Vec<(Method, String)> {
        // A Windows checkout has CRLF line ends (the Hub's unit tests also run on the Windows
        // runner, reported only): the parsing below looks for "\n}\n" and ")\n".
        let src = include_str!("api_v2.rs").replace("\r\n", "\n");
        let start = src.find("pub fn routes()").unwrap();
        let body = &src[start..start + src[start..].find("\n}\n").unwrap()];
        let mut out = Vec::new();
        for chunk in body.split(".route(\"").skip(1) {
            let (path, rest) = chunk.split_once('"').unwrap();
            let handlers = &rest[..rest.find(")\n").unwrap_or(rest.len())];
            for (name, method) in [("get", Method::GET), ("post", Method::POST), ("put", Method::PUT), ("patch", Method::PATCH), ("delete", Method::DELETE)] {
                let hit = handlers.match_indices(&format!("{name}(")).any(|(i, _)| i == 0 || !handlers.as_bytes()[i - 1].is_ascii_alphanumeric() && handlers.as_bytes()[i - 1] != b'_');
                if hit {
                    out.push((method, path.to_owned()));
                }
            }
        }
        out
    }

    pub(crate) async fn call(st: &AppState, method: Method, path: &str, headers: &[(&str, &str)], body: Body) -> (StatusCode, Value) {
        let mut req = Request::builder().method(method).uri(path);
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

    pub(crate) fn owner_cookie(st: &AppState) -> String {
        let t = std::fs::read_to_string(st.auth.ensure_setup_token().unwrap().unwrap()).unwrap();
        st.auth.setup(t.trim(), "owner", "correct horse battery").unwrap();
        let (token, _) = st.auth.login("owner", "correct horse battery", "127.0.0.1".parse().unwrap(), "test").unwrap().unwrap();
        format!("{}={token}", st.cfg.cookie_name())
    }

    pub(crate) fn count(st: &AppState, table: &str) -> i64 {
        st.db.lock().query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap()
    }

    /// TM-14 over the real router: every non-GET route `routes()` declares, called with the
    /// owner's valid cookie and the allowed Origin but no `x-csrf-token`, is refused before it
    /// does anything: `403 bad_csrf` (owner routes, `change_guard`) or `403 cookie_refused`
    /// (device routes, `device_route`; M10: the mobile device routes too). Nothing is written.
    #[tokio::test]
    async fn every_declared_mutation_refuses_a_cookie_without_csrf() {
        let dir = crate::db::tests::temp("v2-tm14");
        let st = crate::State::for_tests_with(&dir, true, |c| c.hub_mobile = true);
        let cookie = owner_cookie(&st);
        let routes = declared_routes();
        assert!(routes.len() >= 15, "the route list parsed: {routes:?}");
        let (audit, windows, devices, toggles) = (count(&st, "audit"), count(&st, "pairing_windows"), count(&st, "devices") + count(&st, "mobile_devices"), (st.hub.connectors_enabled(), st.hub.mobile_enabled()));
        let mut covered = 0;
        for (method, path) in routes.iter().filter(|(m, _)| *m != Method::GET) {
            // S5 routes add `{address}` and `{*address}` segments (a terminal address).
            let uri = format!("/api/v2{}", path.replace("{id}", "pr_0000000000000000000000000a").replace("{*address}", "t1").replace("{address}", "t1"));
            let body = Body::from(r#"{"password":"correct horse battery","connectors_enabled":false,"fingerprint_confirmed":true,"name":"x","base_rev":1}"#);
            let (status, v) = call(&st, method.clone(), &uri, &[("origin", ORIGIN), ("cookie", &cookie), ("content-type", "application/json")], body).await;
            let code = v["error"]["code"].as_str().unwrap_or("");
            assert!(status == StatusCode::FORBIDDEN && (code == "bad_csrf" || code == "cookie_refused"), "{method} {path}: {status} {v}");
            covered += 1;
        }
        assert!(covered >= 11, "{covered} mutations covered");
        assert_eq!((count(&st, "audit"), count(&st, "pairing_windows"), count(&st, "devices") + count(&st, "mobile_devices"), (st.hub.connectors_enabled(), st.hub.mobile_enabled())), (audit, windows, devices, toggles), "nothing changed");
        // The parse itself: the known routes are all there.
        for (m, p) in [(Method::POST, "/auth/reauth"), (Method::PUT, "/settings/ecosystem"), (Method::DELETE, "/pairing/windows/current"), (Method::PATCH, "/devices/{id}"), (Method::POST, "/pairing/requests"), (Method::POST, "/mobile/pairing/requests"), (Method::POST, "/mobile/hello"), (Method::POST, "/mobile/reauth")] {
            assert!(routes.iter().any(|(rm, rp)| *rm == m && rp == p), "{m} {p}");
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// TM-20: device bodies are read with a 4 KiB limit (also when the length is not announced),
    /// and the route's own checks come first.
    #[tokio::test]
    async fn device_routes_read_at_most_4_kib() {
        let dir = crate::db::tests::temp("v2-body");
        let st = crate::State::for_tests(&dir, true);
        let big = vec![b'x'; rea_protocol::limits::PAIRING_BODY_MAX + 1];
        for path in ["/api/v2/pairing/requests", "/api/v2/pairing/requests/pr_0000000000000000000000000a/poll", "/api/v2/device/self/revoke"] {
            let (status, v) = call(&st, Method::POST, path, &[("content-type", "application/json")], Body::from(big.clone())).await;
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("too_large")), "{path}");
            // A streamed body (no Content-Length) is cut off at the same limit.
            let chunks = futures_util::stream::iter((0..64).map(|_| Ok::<_, std::io::Error>(vec![b'y'; 1024])));
            let (status, v) = call(&st, Method::POST, path, &[("content-type", "application/json")], Body::from_stream(chunks)).await;
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("too_large")), "{path} streamed");
            // A browser's cookie is refused before the body matters.
            let (status, v) = call(&st, Method::POST, path, &[("cookie", "rea_session=x")], Body::from(big.clone())).await;
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("cookie_refused")), "{path} cookie");
        }
        // Connectors off: 404 whatever the body.
        let off = crate::State::for_tests(&crate::db::tests::temp("v2-body-off"), false);
        let (status, _) = call(&off, Method::POST, "/api/v2/pairing/requests", &[], Body::from(big)).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let _ = std::fs::remove_dir_all(dir);
        let _ = std::fs::remove_dir_all(&off.cfg.data_dir);
    }

    /// Review S7: a lease take on a desktop whose link drops after the request went out answers
    /// `202 {status:'unknown', op_id}` (it may have run there), stored for the op_id: a retry
    /// gets the same answer, never `machine_offline` (which means nothing ran).
    #[tokio::test]
    async fn a_lease_with_an_unknown_outcome_answers_202_unknown() {
        let dir = crate::db::tests::temp("v2-lease-unknown");
        let st = crate::State::for_tests(&dir, true);
        let t = std::fs::read_to_string(st.auth.ensure_setup_token().unwrap().unwrap()).unwrap();
        st.auth.setup(t.trim(), "owner", "correct horse battery").unwrap();
        let (token, s) = st.auth.login("owner", "correct horse battery", "127.0.0.1".parse().unwrap(), "test").unwrap().unwrap();
        let cookie = format!("{}={token}", st.cfg.cookie_name());
        let (key, _) = rea_protocol::auth::KeyPair::generate();
        let dev = rea_protocol::ids::encode_id(rea_protocol::ids::IdKind::Device, [1; 16]);
        crate::devices::tests::insert_device(&st.db.lock(), &dev, &key, crate::db::now_ms());
        let mid = crate::devices::machine_of(&st.db.lock(), &dev).unwrap().unwrap();
        let core = crate::machines::get(&st.db.lock(), &mid).unwrap().unwrap().core_id.unwrap();
        st.db.lock().execute("UPDATE machines SET reviewed = 1, state = 'online' WHERE id = ?1", rusqlite::params![mid]).unwrap();
        let (link, mut out, _cmd) = crate::link::tests::test_link(&dev, &mid, &core, 64, None);
        st.links.register_for_tests(link.clone());
        let op = rea_protocol::ids::new_id(rea_protocol::ids::IdKind::Op);
        let body = serde_json::json!({"action": "take", "client_id": rea_protocol::ids::new_id(rea_protocol::ids::IdKind::Client), "op_id": op, "issued_at": crate::db::now_ms()}).to_string();
        let path = format!("/api/v2/terminals/{core}/t1/lease");
        let h = [("origin", ORIGIN), ("cookie", cookie.as_str()), ("x-csrf-token", s.csrf.as_str()), ("content-type", "application/json")];
        let (st2, p2, b2, h2) = (st.clone(), path.clone(), body.clone(), h.map(|(k, v)| (k, v.to_owned())));
        let call1 = tokio::spawn(async move {
            let h: Vec<(&str, &str)> = h2.iter().map(|(k, v)| (*k, v.as_str())).collect();
            call(&st2, Method::POST, &p2, &h, Body::from(b2)).await
        });
        assert!(tokio::time::timeout(std::time::Duration::from_secs(5), out.recv()).await.unwrap().is_some(), "lease.take went out");
        link.end_for_tests();
        let (status, v) = call1.await.unwrap();
        assert_eq!((status, v["status"].as_str(), v["op_id"].as_str()), (StatusCode::ACCEPTED, Some("unknown"), Some(op.as_str())), "{v}");
        let (status, v) = call(&st, Method::POST, &path, &h, Body::from(body)).await;
        assert_eq!((status, v["status"].as_str()), (StatusCode::ACCEPTED, Some("unknown")), "the stored answer: {v}");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// S12 over the real router: `PATCH /api/v2/prefs` refuses a key that is not shared (a
    /// device-local one too) or a bad value with 422 and writes nothing; otherwise a CAS per key,
    /// stored for the op_id; a stale base keeps the Hub's value; a link and the bus hear of it.
    #[tokio::test]
    async fn prefs_patch_is_a_cas_per_key_and_refuses_unshared_keys() {
        let dir = crate::db::tests::temp("v2-prefs");
        let st = crate::State::for_tests(&dir, true);
        let t = std::fs::read_to_string(st.auth.ensure_setup_token().unwrap().unwrap()).unwrap();
        st.auth.setup(t.trim(), "owner", "correct horse battery").unwrap();
        let (token, s) = st.auth.login("owner", "correct horse battery", "127.0.0.1".parse().unwrap(), "test").unwrap().unwrap();
        let cookie = format!("{}={token}", st.cfg.cookie_name());
        let h = [("origin", ORIGIN), ("cookie", cookie.as_str()), ("x-csrf-token", s.csrf.as_str()), ("content-type", "application/json")];
        let (link, mut out, mut cmd) = crate::link::tests::test_link("dv_a", "mc_a", &"a".repeat(32), 64, None);
        let lc = link.clone();
        st.links.register_for_tests(link);
        let patch = |changes: serde_json::Value, op: &str| serde_json::json!({"op_id": op, "changes": changes}).to_string();
        let op = || rea_protocol::ids::new_id(rea_protocol::ids::IdKind::Op);
        let rows = |st: &AppState| count(st, "prefs");
        for (bad, key) in [
            (serde_json::json!([{"key": "zoom", "value": 1.5, "base_rev": 0}]), "zoom"),
            (serde_json::json!([{"key": "theme", "value": "ink", "base_rev": 0}, {"key": "font_size", "value": 14, "base_rev": 0}]), "font_size"),
            (serde_json::json!([{"key": "keys.json", "value": {}, "base_rev": 0}]), "keys.json"),
            (serde_json::json!([{"key": "nonsense", "value": 1, "base_rev": 0}]), "nonsense"),
            (serde_json::json!([{"key": "theme", "value": "../x", "base_rev": 0}]), "theme"),
            (serde_json::json!([{"key": "font_weight", "value": 1200, "base_rev": 0}]), "font_weight"),
        ] {
            let (status, v) = call(&st, Method::PATCH, "/api/v2/prefs", &h, Body::from(patch(bad, &op()))).await;
            assert_eq!((status, v["error"]["code"].as_str(), v["key"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid"), Some(key)), "{v}");
        }
        assert_eq!(rows(&st), 0, "nothing written");
        assert!(out.try_recv().is_err() && cmd.try_recv().is_err(), "nothing pushed");
        let (status, _) = call(&st, Method::PATCH, "/api/v2/prefs", &h, Body::from(r#"{"op_id":"op_x","changes":[{"key":"theme","value":"ink","base_rev":0,"extra":1}]}"#)).await;
        assert_eq!(status, StatusCode::BAD_REQUEST, "unknown fields are refused");
        let (_seq, mut bus) = st.bus.subscribe();
        let first = op();
        let body = patch(serde_json::json!([{"key": "theme", "value": "ink", "base_rev": 0}, {"key": "font_ligatures", "value": true, "base_rev": 0}]), &first);
        let (status, v) = call(&st, Method::PATCH, "/api/v2/prefs", &h, Body::from(body.clone())).await;
        assert_eq!(status, StatusCode::OK, "{v}");
        assert_eq!(v["results"], serde_json::json!([{"key": "theme", "ok": true, "rev": 1}, {"key": "font_ligatures", "ok": true, "rev": 1}]));
        // The link's actor sends the push (S12 review: never before its hello.ack).
        assert_eq!(crate::link::tests::deliver_for_tests(&st, &lc, &mut cmd), 1);
        let crate::link::Out::Text(pushed) = out.try_recv().expect("pushed to the link") else { panic!() };
        assert!(pushed.contains(r#""t":"prefs""#) && pushed.contains(r#""theme":"ink""#), "{pushed}");
        assert_eq!(bus.try_recv().map(|e| e.topic), Ok(rea_protocol::wire_sync::Topic::Prefs));
        // A stale base: the Hub keeps its value and says what it is.
        let (status, stale) = call(&st, Method::PATCH, "/api/v2/prefs", &h, Body::from(patch(serde_json::json!([{"key": "theme", "value": "moss", "base_rev": 0}]), &op()))).await;
        assert_eq!((status, &stale["results"][0]), (StatusCode::OK, &serde_json::json!({"key": "theme", "ok": false, "rev": 1, "current": "ink"})));
        // A newer change of the theme (rev 2), then the first op_id again: the stored answer (rev
        // 1 for both), nothing written or audited, the newer value stays. Without the op_log the
        // replay would be a stale base against rev 2 and answer ok:false (review S12 round 2: the
        // replay used to come right after the first write, where the same-value rule answered it
        // the same way with or without the op_log).
        let (status, newer) = call(&st, Method::PATCH, "/api/v2/prefs", &h, Body::from(patch(serde_json::json!([{"key": "theme", "value": "moss", "base_rev": 1}]), &op()))).await;
        assert_eq!((status, &newer["results"][0]), (StatusCode::OK, &serde_json::json!({"key": "theme", "ok": true, "rev": 2})));
        assert_eq!(crate::link::tests::deliver_for_tests(&st, &lc, &mut cmd), 1);
        while out.try_recv().is_ok() {}
        while bus.try_recv().is_ok() {}
        let audits = |st: &AppState| -> i64 { st.db.lock().query_row("SELECT COUNT(*) FROM audit WHERE event = 'prefs_changed'", [], |r| r.get(0)).unwrap() };
        let audited = audits(&st);
        let (status, again) = call(&st, Method::PATCH, "/api/v2/prefs", &h, Body::from(body)).await;
        assert_eq!((status, &again), (StatusCode::OK, &v), "the stored answer");
        assert_eq!(again["results"], serde_json::json!([{"key": "theme", "ok": true, "rev": 1}, {"key": "font_ligatures", "ok": true, "rev": 1}]));
        assert_eq!(audits(&st), audited, "nothing audited");
        assert!(cmd.try_recv().is_err() && out.try_recv().is_err() && bus.try_recv().is_err(), "nothing pushed or published");
        let (status, v) = call(&st, Method::GET, "/api/v2/prefs", &[("cookie", cookie.as_str())], Body::empty()).await;
        assert_eq!((status, &v), (StatusCode::OK, &serde_json::json!({"values": {"font_ligatures": true, "theme": "moss"}, "revs": {"font_ligatures": 1, "theme": 2}})));
        let (status, _) = call(&st, Method::GET, "/api/v2/prefs", &[], Body::empty()).await;
        assert_eq!(status, StatusCode::UNAUTHORIZED);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// S13 over the real router: adding an SSH machine, forgetting, merging and committing an
    /// import need a step-up; adding without a confirmed `SHA256:` fingerprint is 422 before
    /// anything is dialled (TM-18); an import's `link` of a host-name match, an `add_to_hub` of a
    /// known core or without a fingerprint refuse the whole batch (nothing marked); a forgotten
    /// machine answers 410 everywhere and its live link closes; a stale record merges into the
    /// live one with a CAS on its rev. No route here reaches a core.
    #[tokio::test]
    async fn machine_import_add_forget_and_merge_over_the_router() {
        use crate::machines::tests_support::insert_machine;
        use serde_json::json;
        const FPR: &str = "SHA256:FsVT/wXdkTDnosKVBCs/A8NrGGKRnxkiSTM688/RPIk";
        let dir = crate::db::tests::temp("v2-s13");
        let st = crate::State::for_tests(&dir, true);
        let t = std::fs::read_to_string(st.auth.ensure_setup_token().unwrap().unwrap()).unwrap();
        st.auth.setup(t.trim(), "owner", "correct horse battery").unwrap();
        let (token, s) = st.auth.login("owner", "correct horse battery", "127.0.0.1".parse().unwrap(), "test").unwrap().unwrap();
        let cookie = format!("{}={token}", st.cfg.cookie_name());
        let h = [("origin", ORIGIN), ("cookie", cookie.as_str()), ("x-csrf-token", s.csrf.as_str()), ("content-type", "application/json")];
        let get = [("cookie", cookie.as_str())];
        let body = |v: Value| Body::from(v.to_string());
        let code = |v: &Value| v["error"]["code"].as_str().map(str::to_owned);
        let (c1, c2, c3, c4) = ("1".repeat(32), "2".repeat(32), "3".repeat(32), "4".repeat(32));
        let (hub, _) = crate::machines::ensure_hub_container(&mut st.db.lock(), &crate::machines::HubCoreFacts { core_id: "a".repeat(32), core_name: "hub".into(), core_version: "0.1.22".into(), hostname: "hub".into() }, "Hub", 1).unwrap().unwrap();
        let desk = insert_machine(&st.db.lock(), "desk", "desktop", "connector", Some(&c1), Some("laptop"), None);
        let nas = insert_machine(&st.db.lock(), "nas", "ssh-server", "hub-ssh", Some(&c2), Some("nas-box"), Some("nas"));
        // Without a step-up: 403 reauth_required, nothing done.
        for (m, path, b) in [
            (Method::POST, "/api/v2/machines".to_owned(), json!({"target": "rea@127.0.0.1:2222", "host_key_fpr_confirmed": FPR})),
            (Method::DELETE, format!("/api/v2/machines/{desk}?confirm=forget"), Value::Null),
            (Method::POST, "/api/v2/machines/import/commit".to_owned(), json!({"items": [{"sighting_id": "sg_x", "action": "ignore"}]})),
            (Method::POST, format!("/api/v2/machines/{desk}/merge"), json!({"into": nas, "base_rev": 1})),
        ] {
            let (status, v) = call(&st, m.clone(), &path, &h, body(b)).await;
            assert_eq!((status, code(&v).as_deref()), (StatusCode::FORBIDDEN, Some("reauth_required")), "{m} {path}");
        }
        let (status, _) = call(&st, Method::POST, "/api/v2/auth/reauth", &h, body(json!({"password": "correct horse battery"}))).await;
        assert_eq!(status, StatusCode::OK);
        // TM-18: no fingerprint, or `true`, is no confirmation; a bad target is refused too.
        for (b, want) in [
            (json!({"target": "rea@127.0.0.1:2222"}), "fingerprint_required"),
            (json!({"target": "rea@127.0.0.1:2222", "host_key_fpr_confirmed": true}), "fingerprint_required"),
            (json!({"target": "rea@127.0.0.1:2222", "host_key_fpr_confirmed": "SHA256:short"}), "fingerprint_required"),
            (json!({"target": "-oProxyCommand=touch /tmp/x", "host_key_fpr_confirmed": FPR}), "invalid"),
            (json!({"target": "rea@127.0.0.1:2222", "name": "Bad Name", "host_key_fpr_confirmed": FPR}), "invalid"),
        ] {
            let (status, v) = call(&st, Method::POST, "/api/v2/machines", &h, body(b.clone())).await;
            assert_eq!((status, code(&v).as_deref()), (StatusCode::UNPROCESSABLE_ENTITY, Some(want)), "{b}");
        }
        let (status, _) = call(&st, Method::POST, "/api/v2/machines/host-key", &h, body(json!({"target": "a;b"}))).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "the host key check takes ssh targets only");
        // The import preview: the desktop's machine list, classified.
        let list = [("same", Some(c2.as_str()), "nas-box"), ("other", Some(c3.as_str()), "NAS-BOX"), ("vps", None, "vps.example")]
            .map(|(a, c, host)| rea_protocol::wire_connector::Sighting { alias: a.into(), core_id: c.map(str::to_owned), host: host.into(), target: format!("rea@{host}"), version: String::new(), state: "connected".into(), since_ms: None, why: None });
        crate::import::record_sightings(&mut st.db.lock(), &desk, &list, 5).unwrap();
        let (status, p) = call(&st, Method::GET, "/api/v2/machines/import/preview", &get, Body::empty()).await;
        assert_eq!((status, p["asked"].as_u64()), (StatusCode::OK, Some(0)));
        let class = |p: &Value, a: &str| p["candidates"].as_array().unwrap().iter().find(|c| c["alias"] == a).map(|c| (c["classification"].as_str().unwrap().to_owned(), c["sighting_id"].as_str().unwrap().to_owned(), c["match_machine_id"].as_str().map(str::to_owned)));
        let (cls, same, m) = class(&p, "same").unwrap();
        assert_eq!((cls.as_str(), m.as_deref()), ("certain", Some(nas.as_str())));
        let (cls, other, m) = class(&p, "other").unwrap();
        assert_eq!((cls.as_str(), m.as_deref()), ("possible", Some(nas.as_str())), "same host name, another core: only possible");
        let (cls, vps, _) = class(&p, "vps").unwrap();
        assert_eq!(cls, "new");
        for (items, want) in [
            (json!([{"sighting_id": other, "action": "link"}]), "not_certain"),
            (json!([{"sighting_id": vps, "action": "ignore"}, {"sighting_id": vps, "action": "add_to_hub", "host_key_fpr_confirmed": FPR}]), "invalid"),
            (json!([{"sighting_id": vps, "action": "add_to_hub"}]), "fingerprint_required"),
            (json!([{"sighting_id": vps, "action": "add_to_hub", "host_key_fpr_confirmed": true}]), "fingerprint_required"),
            (json!([{"sighting_id": same, "action": "add_to_hub", "host_key_fpr_confirmed": FPR}]), "already_known"),
            (json!([{"sighting_id": "sg_00000000000000000000000000", "action": "ignore"}]), "not_found"),
        ] {
            let (status, v) = call(&st, Method::POST, "/api/v2/machines/import/commit", &h, body(json!({"items": items}))).await;
            assert_eq!((status, code(&v).as_deref()), (StatusCode::UNPROCESSABLE_ENTITY, Some(want)), "{items}");
        }
        let (_, p) = call(&st, Method::GET, "/api/v2/machines/import/preview", &get, Body::empty()).await;
        assert_eq!(p["candidates"].as_array().unwrap().len(), 3, "nothing was marked by a refused batch");
        // S13 review round 2 (finding 1): an add_to_hub names the target and core the owner
        // checked. The desktop lists another target (and core) under that alias between the
        // preview and the commit: 409 sighting_changed with what it names now, nothing done.
        let vps_target = p["candidates"].as_array().unwrap().iter().find(|c| c["alias"] == "vps").unwrap()["target"].as_str().unwrap().to_owned();
        let add_vps = |target: &str, core: Value| json!({"items": [{"sighting_id": vps, "action": "add_to_hub", "host_key_fpr_confirmed": FPR, "target": target, "core_id": core}]});
        let (status, v) = call(&st, Method::POST, "/api/v2/machines/import/commit", &h, body(json!({"items": [{"sighting_id": vps, "action": "add_to_hub", "host_key_fpr_confirmed": FPR}]}))).await;
        assert_eq!((status, code(&v).as_deref()), (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid")), "no target named: {v}");
        let c7 = "7".repeat(32);
        let moved = |target: &str, core: Option<&str>| {
            let mut l = list.clone();
            l[2].target = target.into();
            l[2].core_id = core.map(str::to_owned);
            crate::import::record_sightings(&mut st.db.lock(), &desk, &l, 6).unwrap();
        };
        moved("rea@elsewhere.example:2222", None);
        let (status, v) = call(&st, Method::POST, "/api/v2/machines/import/commit", &h, body(add_vps(&vps_target, Value::Null))).await;
        assert_eq!((status, code(&v).as_deref(), v["sighting_id"].as_str(), v["target"].as_str()), (StatusCode::CONFLICT, Some("sighting_changed"), Some(vps.as_str()), Some("rea@elsewhere.example:2222")), "{v}");
        moved(&vps_target, Some(&c7));
        let (status, v) = call(&st, Method::POST, "/api/v2/machines/import/commit", &h, body(add_vps(&vps_target, Value::Null))).await;
        assert_eq!((status, code(&v).as_deref()), (StatusCode::CONFLICT, Some("sighting_changed")), "core changed: {v}");
        // What it names now passes the check (and reaches the add: no core in this test, 503).
        let (status, v) = call(&st, Method::POST, "/api/v2/machines/import/commit", &h, body(add_vps(&format!("ssh://{vps_target}"), json!(c7)))).await;
        assert_eq!((status, v["results"][0]["ok"].as_bool(), v["results"][0]["error"]["code"].as_str()), (StatusCode::OK, Some(false), Some("core_unavailable")), "{v}");
        moved(&vps_target, None);
        let (_, p) = call(&st, Method::GET, "/api/v2/machines/import/preview", &get, Body::empty()).await;
        assert_eq!(p["candidates"].as_array().unwrap().len(), 3, "nothing was marked");
        let (status, r) = call(&st, Method::POST, "/api/v2/machines/import/commit", &h, body(json!({"items": [{"sighting_id": same, "action": "link"}, {"sighting_id": vps, "action": "ignore"}]}))).await;
        assert_eq!(status, StatusCode::OK, "{r}");
        assert_eq!(r["results"], json!([{"sighting_id": same, "ok": true, "machine_id": nas}, {"sighting_id": vps, "ok": true}]));
        let (_, p) = call(&st, Method::GET, "/api/v2/machines/import/preview", &get, Body::empty()).await;
        assert_eq!(p["candidates"].as_array().unwrap().iter().map(|c| c["alias"].as_str().unwrap()).collect::<Vec<_>>(), vec!["other"], "the possible duplicate stays for the owner");
        let (_, all) = call(&st, Method::GET, "/api/v2/machines/sightings", &get, Body::empty()).await;
        let status_of = |a: &str| all.as_array().unwrap().iter().find(|x| x["alias"] == a).unwrap()["status"].as_str().unwrap().to_owned();
        assert_eq!((status_of("same"), status_of("vps"), status_of("other")), ("linked".into(), "ignored".into(), "new".into()));
        assert_eq!(crate::machines::list(&st.db.lock()).unwrap().len(), 3, "never merged automatically");
        // Forget: the Hub's own core never; a connector machine with a live link: 410 afterwards.
        let (status, v) = call(&st, Method::DELETE, &format!("/api/v2/machines/{hub}?confirm=forget"), &h, Body::empty()).await;
        assert_eq!((status, code(&v).as_deref()), (StatusCode::UNPROCESSABLE_ENTITY, Some("not_allowed")));
        let (status, _) = call(&st, Method::DELETE, &format!("/api/v2/machines/{desk}"), &h, Body::empty()).await;
        assert_eq!(status, StatusCode::UNPROCESSABLE_ENTITY, "needs ?confirm=forget");
        let (link, _out, mut cmd) = crate::link::tests::test_link("dv_s13", &desk, &c1, 64, None);
        st.links.register_for_tests(link);
        let (status, v) = call(&st, Method::DELETE, &format!("/api/v2/machines/{desk}?confirm=forget"), &h, Body::empty()).await;
        assert_eq!((status, v["forgotten"].as_bool(), v["returns_on_connect"].as_bool()), (StatusCode::OK, Some(true), Some(false)), "{v}");
        assert!(matches!(cmd.try_recv(), Ok(crate::link::Cmd::Close(code, _)) if code == rea_protocol::wire_connector::close::RESTART), "its link is closed");
        for (m, path, b) in [
            (Method::GET, format!("/api/v2/machines/{desk}"), Value::Null),
            (Method::PATCH, format!("/api/v2/machines/{desk}"), json!({"display_name": "x", "base_rev": 1})),
            (Method::POST, format!("/api/v2/machines/{desk}/review"), json!({"accept": true})),
            (Method::DELETE, format!("/api/v2/machines/{desk}?confirm=forget"), Value::Null),
            (Method::GET, format!("/api/v2/machines/{desk}/review-preview"), Value::Null),
            // S13 review (finding 7): rebind too.
            (Method::POST, format!("/api/v2/machines/{desk}/rebind"), json!({"core_id": c3})),
        ] {
            let (status, v) = call(&st, m.clone(), &path, &h, if b.is_null() { Body::empty() } else { body(b) }).await;
            assert_eq!((status, code(&v).as_deref()), (StatusCode::GONE, Some("gone")), "{m} {path}");
        }
        // S13 review (finding 1): a Hub-SSH rebind to a core another machine holds is refused
        // before the Hub core is touched (409 identity_conflict, not the 503 of a core this test
        // has none of); so is one to a core it does not wait for, and one of an unknown machine.
        let (c5, c6) = ("5".repeat(32), "6".repeat(32));
        let rb = insert_machine(&st.db.lock(), "rb", "ssh-server", "hub-ssh", Some(&c5), Some("rb-box"), Some("rb"));
        let refused = crate::machines::SshLine { alias: "rb".into(), core_id: c5.clone(), host: "rb-box".into(), target: String::new(), version: String::new(), state: "unreachable".into(), why: Some(format!("a different core answers there (\"{c6}\")")) };
        crate::machines::upsert_hub_ssh(&mut st.db.lock(), &refused, 50).unwrap();
        let holder = insert_machine(&st.db.lock(), "holder", "desktop", "connector", Some(&c6), None, None);
        let before = crate::machines::get(&st.db.lock(), &rb).unwrap().unwrap();
        for (core, want, st_code) in [(c6.as_str(), "identity_conflict", StatusCode::CONFLICT), (c4.as_str(), "not_held", StatusCode::CONFLICT)] {
            let (status, v) = call(&st, Method::POST, &format!("/api/v2/machines/{rb}/rebind"), &h, body(json!({"core_id": core}))).await;
            assert_eq!((status, code(&v).as_deref()), (st_code, Some(want)), "{v}");
            if want == "identity_conflict" {
                assert_eq!(v["machine_id"].as_str(), Some(holder.as_str()));
            }
        }
        let (status, v) = call(&st, Method::POST, "/api/v2/machines/mc_0000000000000000000000000a/rebind", &h, body(json!({"core_id": c6}))).await;
        assert_eq!((status, code(&v).as_deref()), (StatusCode::NOT_FOUND, Some("not_found")));
        assert_eq!(crate::machines::get(&st.db.lock(), &rb).unwrap().unwrap(), before, "nothing changed");
        // S13 review round 2 (finding 3): forgetting or merging a Hub-SSH machine is one alias
        // change from before its machine.rm (here the Hub core is down: 503, nothing changed).
        let fs = insert_machine(&st.db.lock(), "fs", "ssh-server", "hub-ssh", Some(&"8".repeat(32)), Some("fs-box"), Some("fs"));
        let epoch = st.watch.alias_epoch();
        let (status, v) = call(&st, Method::DELETE, &format!("/api/v2/machines/{fs}?confirm=forget"), &h, Body::empty()).await;
        assert_eq!((status, code(&v).as_deref()), (StatusCode::SERVICE_UNAVAILABLE, Some("core_unavailable")), "{v}");
        assert!(!st.watch.aliases_settled(epoch), "the forget was an alias change");
        let epoch = st.watch.alias_epoch();
        let rev = crate::machines::get(&st.db.lock(), &fs).unwrap().unwrap().rev;
        let (status, v) = call(&st, Method::POST, &format!("/api/v2/machines/{fs}/merge"), &h, body(json!({"into": nas, "base_rev": rev}))).await;
        assert_eq!((status, code(&v).as_deref()), (StatusCode::SERVICE_UNAVAILABLE, Some("core_unavailable")), "{v}");
        assert!(!st.watch.aliases_settled(epoch), "the merge was an alias change");
        assert!(st.watch.aliases_settled(st.watch.alias_epoch()), "and ended");
        assert!(crate::machines::get(&st.db.lock(), &fs).unwrap().unwrap().deleted.is_none(), "nothing changed");
        // Merge: a stale metadata-only record of the NAS into the live one.
        let stale = insert_machine(&st.db.lock(), "old-nas", "server", "none", Some(&c4), Some("nas-box"), None);
        let (status, mp) = call(&st, Method::GET, &format!("/api/v2/machines/{stale}/merge-preview?into={nas}"), &get, Body::empty()).await;
        assert_eq!((status, mp["allowed"].as_bool(), mp["cores_moved"].clone()), (StatusCode::OK, Some(true), json!([c4])), "{mp}");
        let (_, refused) = call(&st, Method::GET, &format!("/api/v2/machines/{hub}/merge-preview?into={nas}"), &get, Body::empty()).await;
        assert_eq!((refused["allowed"].as_bool(), refused["refused"]["code"].as_str()), (Some(false), Some("not_allowed")));
        let rev = mp["machine"]["rev"].as_u64().unwrap();
        let (status, v) = call(&st, Method::POST, &format!("/api/v2/machines/{stale}/merge"), &h, body(json!({"into": nas, "base_rev": rev + 1}))).await;
        assert_eq!((status, code(&v).as_deref()), (StatusCode::CONFLICT, Some("rev_mismatch")));
        let (status, v) = call(&st, Method::POST, &format!("/api/v2/machines/{stale}/merge"), &h, body(json!({"into": nas, "base_rev": rev}))).await;
        assert_eq!((status, v["machine_id"].as_str()), (StatusCode::OK, Some(nas.as_str())), "{v}");
        let (status, _) = call(&st, Method::GET, &format!("/api/v2/machines/{stale}"), &get, Body::empty()).await;
        assert_eq!(status, StatusCode::GONE);
        let audits = |e: &str| -> i64 { st.db.lock().query_row("SELECT COUNT(*) FROM audit WHERE event = ?1", rusqlite::params![e], |r| r.get(0)).unwrap() };
        assert_eq!((audits("machine_merged"), audits("machine_forgotten"), audits("machine_imported")), (1, 1, 2));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// `Bearer` is refused on `/api/v2` (reserved for mobile) but not on `/api/v1`, where 0.7.0
    /// accepted it next to the cookie (forward-auth proxies pass one upstream).
    #[tokio::test]
    async fn bearer_is_refused_on_v2_only() {
        let dir = crate::db::tests::temp("v2-bearer");
        let st = crate::State::for_tests(&dir, false);
        let cookie = owner_cookie(&st);
        let h = [("cookie", cookie.as_str()), ("authorization", "Bearer upstream-token")];
        let (status, _) = call(&st, Method::GET, "/api/v1/auth/me", &h, Body::empty()).await;
        assert_eq!(status, StatusCode::OK, "v1 as in 0.7.0");
        let (status, v) = call(&st, Method::GET, "/api/v2/devices", &h, Body::empty()).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNAUTHORIZED, Some("device_credential_refused")));
        let (status, v) = call(&st, Method::GET, "/api/v1/auth/me", &[("cookie", cookie.as_str()), ("authorization", "Rea-Device dv_x sig")], Body::empty()).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNAUTHORIZED, Some("device_credential_refused")), "device schemes stay refused on v1");
        let _ = std::fs::remove_dir_all(dir);
    }
}
