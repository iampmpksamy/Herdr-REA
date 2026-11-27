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
        .route("/sync/status", get(sync_status))
        // S5: realtime, terminals, machines and workspaces of Hub-owned cores.
        .route("/events", get(crate::sync_ws::events))
        .route("/attach/{id}/{*address}", get(crate::attach_v2::attach))
        .route("/machines", get(list_machines))
        .route("/machines/{id}", get(get_machine).patch(patch_machine))
        .route("/machines/{id}/review", post(review_machine))
        .route("/machines/{id}/rebind", post(rebind_machine))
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
    if !connectors_active(st) {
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

fn device_err(e: DeviceError) -> Response {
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
    let pairing_open = connectors_active(st) && st.pairing.current(db::now_ms()).map_err(internal)?.is_some();
    Ok(HubIdentity {
        hub_id: st.hub.id.clone(),
        name: st.hub.name(),
        version: env!("CARGO_PKG_VERSION").to_owned(),
        hub_pubkey: st.hub.key.public_b64u.clone(),
        hub_fpr: st.hub.key.fingerprint.clone(),
        protocols: PROTOCOLS.iter().map(|p| p.to_string()).collect(),
        connectors_enabled: connectors_active(st),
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
    hub_name: Option<String>,
}

/// `PUT /api/v2/settings/ecosystem {connectors_enabled?, hub_name?}` (step-up; audited).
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
    // Turning desktop connections off also ends an open pairing window and its pending requests,
    // so turning them on later never revives an old code.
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
    if !connectors_active(&st) {
        return fail(StatusCode::CONFLICT, "connectors_disabled", "Turn on desktop connections first (REA_HUB_CONNECTORS=1 and Settings > Ecosystem)", Value::Null);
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
    match st.pairing.approve(&id, &s.id, b.fingerprint_confirmed, b.name.as_deref(), &ip, db::now_ms()) {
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
    match st.devices.list() {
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
    let r = crate::machines::review(&st.db.lock(), &id, &ip, db::now_ms());
    match r {
        Ok(Some(m)) => {
            crate::corewatch::publish_machine(&st, &id);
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
    let r = crate::machines::rebind(&mut st.db.lock(), &id, &b.core_id, &ip, db::now_ms());
    match r {
        Ok(m) => {
            // The retired core leaves the sync state (its terminals and leases were the old core's).
            if let Some(old) = before.filter(|o| *o != b.core_id) {
                let refs: Vec<(String, String)> = st.watch.terminal_refs().into_iter().filter(|(c, _)| *c == old).collect();
                if st.watch.forget_connector_core(&old) {
                    for (c, a) in refs {
                        crate::corewatch::publish_removed(&st, &c, &a);
                    }
                }
            }
            crate::corewatch::publish_machine(&st, &id);
            if let Some(l) = st.links.machine(&id).filter(|l| l.core_id == b.core_id) {
                l.resume();
            }
            Json(m.view()).into_response()
        }
        Err(crate::machines::RebindError::NotFound) => fail(StatusCode::NOT_FOUND, "not_found", "No such machine", Value::Null),
        Err(crate::machines::RebindError::NotHeld) => fail(StatusCode::CONFLICT, "not_held", "This machine does not wait for that core id", Value::Null),
        Err(crate::machines::RebindError::Conflict(other)) => fail(StatusCode::CONFLICT, "identity_conflict", "Another machine holds that core id", json!({"machine_id": other})),
        Err(crate::machines::RebindError::Revoked) => fail(StatusCode::CONFLICT, "revoked", "This machine's device was revoked; pair the desktop again", Value::Null),
        Err(crate::machines::RebindError::Internal(e)) => internal(e),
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
mod tests {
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
    fn declared_routes() -> Vec<(Method, String)> {
        let src = include_str!("api_v2.rs");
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

    async fn call(st: &AppState, method: Method, path: &str, headers: &[(&str, &str)], body: Body) -> (StatusCode, Value) {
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

    fn owner_cookie(st: &AppState) -> String {
        let t = std::fs::read_to_string(st.auth.ensure_setup_token().unwrap().unwrap()).unwrap();
        st.auth.setup(t.trim(), "owner", "correct horse battery").unwrap();
        let (token, _) = st.auth.login("owner", "correct horse battery", "127.0.0.1".parse().unwrap(), "test").unwrap().unwrap();
        format!("{}={token}", st.cfg.cookie_name())
    }

    fn count(st: &AppState, table: &str) -> i64 {
        st.db.lock().query_row(&format!("SELECT COUNT(*) FROM {table}"), [], |r| r.get(0)).unwrap()
    }

    /// TM-14 over the real router: every non-GET route `routes()` declares, called with the
    /// owner's valid cookie and the allowed Origin but no `x-csrf-token`, is refused before it
    /// does anything: `403 bad_csrf` (owner routes, `change_guard`) or `403 cookie_refused`
    /// (device routes, `device_route`). Nothing is written.
    #[tokio::test]
    async fn every_declared_mutation_refuses_a_cookie_without_csrf() {
        let dir = crate::db::tests::temp("v2-tm14");
        let st = crate::State::for_tests(&dir, true);
        let cookie = owner_cookie(&st);
        let routes = declared_routes();
        assert!(routes.len() >= 15, "the route list parsed: {routes:?}");
        let (audit, windows, devices, toggles) = (count(&st, "audit"), count(&st, "pairing_windows"), count(&st, "devices"), st.hub.connectors_enabled());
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
        assert_eq!((count(&st, "audit"), count(&st, "pairing_windows"), count(&st, "devices"), st.hub.connectors_enabled()), (audit, windows, devices, toggles), "nothing changed");
        // The parse itself: the known routes are all there.
        for (m, p) in [(Method::POST, "/auth/reauth"), (Method::PUT, "/settings/ecosystem"), (Method::DELETE, "/pairing/windows/current"), (Method::PATCH, "/devices/{id}"), (Method::POST, "/pairing/requests")] {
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
