//! Mobile devices (M10, ADR-21): phones, tablets and watches as clients of the Hub.
//!
//! - A mobile device has an ECDSA P-256 key that never leaves it (Android Keystore). The database
//!   holds its public key only, in `mobile_devices`: never in `devices`, so no connector code
//!   path can meet a mobile key and no mobile code path a desktop key.
//! - It pairs through the owner's pairing window on its own device routes ([`submit`], [`poll`]);
//!   pairing.rs `approve` creates the device ([`insert_approved`]) and no machine.
//! - Every request it makes carries `Authorization: Rea-Mobile ...`, a signature over the method,
//!   the path and query, the body's hash, a timestamp and a nonce. [`guard`], one middleware on
//!   `/api/v2`, verifies it and admits it only to the routes in [`ALLOWED`]; everything else is
//!   `403 mobile_not_allowed`. A verified request runs with a task-local [`Ctx`], which api.rs
//!   `session` and `change_guard` accept in place of the owner's cookie session. Outside such a
//!   request the scheme is refused like every device credential.
//! - No cookie, no bearer and no token: nothing a mobile device sends can be used twice (nonces
//!   are stored until they can no longer pass the 120 s time check).
//!
//! Times are Unix ms. Decisions take `now` as an argument so tests can move the clock.

// Guards return the finished error Response for an early return; its size does not matter here.
#![allow(clippy::result_large_err)]

use crate::auth::Session;
use crate::db::{self, Audit, Db};
use crate::devices::{DeviceError, Notice};
use crate::pairing::{self, PairError, Pairing};
use crate::{AppState, api_v2, proxy};
use anyhow::Result;
use axum::Json;
use axum::body::{Body, Bytes};
use axum::extract::rejection::BytesRejection;
use axum::extract::{ConnectInfo, MatchedPath, OriginalUri, Path, Request, State};
use axum::http::{HeaderMap, HeaderName, HeaderValue, StatusCode, header};
use axum::middleware::Next;
use axum::response::{IntoResponse, Response};
use rea_protocol::auth::KeyPair;
use rea_protocol::ids::{self, IdKind};
use rea_protocol::wire_mobile::{Credential, MobileHello, MobileHelloAnswer, MobilePairPoll, MobilePairRequest, MobilePollAnswer, MobileSelfRevoke, SCOPE};
use rea_protocol::wire_pairing::PairCreated;
use rea_protocol::wire_sync::Device;
use rea_protocol::{auth, auth_mobile, limits, sanitize};
use rusqlite::{Connection, OptionalExtension, Row, TransactionBehavior, params};
use serde::Deserialize;
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet};
use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

/// The routes a mobile device may call, as `(method, route under /api/v2, largest body)`.
/// Deny by default: a signed request to any other route is `403 mobile_not_allowed`. Adding a
/// line here is a security decision (ADR-21); the handlers themselves need no change, because
/// they take the task-local [`Ctx`] through api.rs `session` / `change_guard`.
///
/// Not here on purpose: pairing windows, approve and deny, settings, devices, adding or changing
/// machines, files and Git, the password and browser sessions.
pub const ALLOWED: &[(&str, &str, usize)] = &[
    // What the Hub knows (read only).
    ("GET", "/machines", 0),
    ("GET", "/machines/{id}", 0),
    ("GET", "/machines/{id}/workspace", 0),
    ("GET", "/terminals", 0),
    ("GET", "/terminals/{id}/{address}", 0),
    ("GET", "/agents", 0),
    ("GET", "/inbox", 0),
    ("GET", "/prefs", 0),
    // The two sockets: events, and a terminal (observe; typing only while holding the lease).
    ("GET", "/events", 0),
    ("GET", "/attach/{id}/{*address}", 0),
    // Needs You: "Mark seen" raises a terminal's seen mark to its turn (a label; never lowered,
    // nothing typed). Answers (Approve/Deny) are not here: a phone answers in the terminal,
    // after taking control.
    ("POST", "/inbox/{id}/seen", limits::PAIRING_BODY_MAX),
    // The device's own routes.
    ("POST", "/mobile/hello", limits::PAIRING_BODY_MAX),
    ("POST", "/mobile/reauth", limits::PAIRING_BODY_MAX),
];

/// Set by [`guard`] on a verified request so that a socket's later re-checks and its lease label
/// know the device without another signature. A client's own copy is removed first.
const LABEL_HEADER: HeaderName = HeaderName::from_static("x-rea-mobile-label");

/// A verified mobile request, for the handlers it reaches.
#[derive(Clone, Debug)]
pub struct Ctx {
    pub device_id: String,
    pub name: String,
    /// Step-up valid until (Unix ms); 0 when not stepped up.
    pub reauth_until: u64,
}

tokio::task_local! {
    static CTX: Ctx;
}

/// The verified mobile device this request runs for, if any. Only [`guard`] sets it, only for a
/// route in [`ALLOWED`], and only for the handler's own future.
pub fn current() -> Option<Ctx> {
    CTX.try_with(Clone::clone).ok()
}

/// The id a mobile device's requests and sockets carry where a browser's carry its session id
/// (lease holder tags, the socket cap): 64 hex, stable per device, never a real session's id.
pub fn session_id(device_id: &str) -> String {
    ids::sha256_hex(format!("rea-mobile-session\n{device_id}").as_bytes())
}

impl Ctx {
    /// What api.rs hands the handlers instead of the owner's cookie session. There is no CSRF
    /// token: a signed request is not ambient authority (and `guard` refused any cookie).
    pub fn session(&self) -> Session {
        Session { id: session_id(&self.device_id), username: self.name.clone(), csrf: String::new(), reauth_until: self.reauth_until }
    }
}

#[derive(Clone, Debug)]
pub struct MobileRow {
    pub id: String,
    pub form: String,
    pub name: String,
    pub os: String,
    pub os_version: String,
    pub model: String,
    pub app_version: String,
    pub pubkey: Vec<u8>,
    pub pubkey_fpr: String,
    pub key_store: String,
    pub scopes: String,
    pub created: u64,
    pub approved: u64,
    pub expires: u64,
    pub last_seen: Option<u64>,
    pub last_ip: String,
    pub reauth_until: u64,
    pub revoked: Option<u64>,
    pub revoked_reason: Option<String>,
    pub rev: u64,
}

const COLUMNS: &str = "id, form, name, os, os_version, model, app_version, pubkey, pubkey_fpr, key_store, scopes, created, approved, expires, last_seen, last_ip, reauth_until, revoked, revoked_reason, rev";

fn u(r: &Row<'_>, i: usize) -> rusqlite::Result<u64> {
    Ok(r.get::<_, i64>(i)?.max(0) as u64)
}

fn opt_u(r: &Row<'_>, i: usize) -> rusqlite::Result<Option<u64>> {
    Ok(r.get::<_, Option<i64>>(i)?.map(|v| v.max(0) as u64))
}

impl MobileRow {
    fn from_row(r: &Row<'_>) -> rusqlite::Result<MobileRow> {
        Ok(MobileRow {
            id: r.get(0)?,
            form: r.get(1)?,
            name: r.get(2)?,
            os: r.get(3)?,
            os_version: r.get(4)?,
            model: r.get(5)?,
            app_version: r.get(6)?,
            pubkey: r.get(7)?,
            pubkey_fpr: r.get(8)?,
            key_store: r.get(9)?,
            scopes: r.get(10)?,
            created: u(r, 11)?,
            approved: u(r, 12)?,
            expires: u(r, 13)?,
            last_seen: opt_u(r, 14)?,
            last_ip: r.get(15)?,
            reauth_until: u(r, 16)?,
            revoked: opt_u(r, 17)?,
            revoked_reason: r.get(18)?,
            rev: u(r, 19)?,
        })
    }

    /// The device as the owner's lists show it: kind `mobile`, no connector and no machine.
    pub fn view(&self, online: bool) -> Device {
        Device {
            device_id: self.id.clone(),
            kind: pairing::MOBILE_KIND.to_owned(),
            name: self.name.clone(),
            os: format!("{} {}", self.os, self.os_version),
            arch: String::new(),
            app_version: self.app_version.clone(),
            connector_version: String::new(),
            key_store: self.key_store.clone(),
            pubkey_fpr: self.pubkey_fpr.clone(),
            scopes: serde_json::from_str(&self.scopes).unwrap_or_default(),
            created: self.created,
            approved: self.approved,
            last_seen: self.last_seen,
            last_ip: self.last_ip.clone(),
            online: online && self.revoked.is_none(),
            expires: self.expires,
            key_rotated: None,
            revoked: self.revoked,
            revoked_reason: self.revoked_reason.clone(),
            machine_id: None,
            rev: self.rev,
            form: Some(self.form.clone()),
            model: Some(self.model.clone()),
        }
    }

    /// Not revoked and not lapsed.
    pub fn check_live(&self, now: u64) -> Result<(), DeviceError> {
        if self.revoked.is_some() {
            return Err(DeviceError::Revoked);
        }
        if now >= self.expires {
            return Err(DeviceError::Expired);
        }
        Ok(())
    }
}

pub fn get(db: &Connection, id: &str) -> Result<Option<MobileRow>> {
    Ok(db.query_row(&format!("SELECT {COLUMNS} FROM mobile_devices WHERE id = ?1"), params![id], MobileRow::from_row).optional()?)
}

/// pairing.rs `approve`, inside its transaction: the device row of an approved mobile request.
/// The request's own fields were checked when it arrived ([`submit`]).
pub fn insert_approved(tx: &Connection, r: &pairing::RequestRow, name: &str, session_id: &str, now: u64) -> Result<String, PairError> {
    let meta: Value = r.mobile.as_deref().and_then(|m| serde_json::from_str(m).ok()).unwrap_or(Value::Null);
    let text = |key: &str| meta.get(key).and_then(Value::as_str).unwrap_or("").to_owned();
    let form = text("form");
    if !matches!(form.as_str(), "phone" | "tablet" | "watch") || r.pubkey.len() != limits::MOBILE_PUBKEY_BYTES {
        return Err(PairError::Invalid("not a mobile pairing request".into()));
    }
    let device_id = ids::new_id(IdKind::Device);
    tx.execute(
        "INSERT INTO mobile_devices (id, form, name, os, os_version, model, app_version, alg, pubkey, pubkey_fpr, key_store, scopes,
                                     created, approved, approved_by_session, expires, last_ip, rev)
         VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, 'p256', ?8, ?9, ?10, ?11, ?12, ?12, ?13, ?14, ?15, 1)",
        params![
            device_id,
            form,
            name,
            r.os,
            text("os_version"),
            text("model"),
            r.app_version,
            r.pubkey,
            r.pubkey_fpr,
            r.key_store,
            json!([SCOPE]).to_string(),
            now as i64,
            session_id,
            (now + limits::CREDENTIAL_LIFETIME_MS) as i64,
            r.source_ip
        ],
    )?;
    Ok(device_id)
}

/// Why a signed request was refused (the HTTP answer of [`guard`]).
#[derive(Debug, PartialEq, Eq)]
pub enum Refusal {
    Stale,
    UnknownDevice,
    RateLimited,
    BadSignature,
    Revoked,
    Expired,
    NonceSeen,
    Internal(String),
}

impl Refusal {
    fn response(&self, now: u64) -> Response {
        let (status, code, message) = match self {
            Refusal::Stale => (StatusCode::UNAUTHORIZED, "stale_timestamp", "The request's time is more than 120 s from the Hub's: check the device's clock"),
            Refusal::UnknownDevice => (StatusCode::UNAUTHORIZED, "unknown_device", "This device is not paired with this Hub"),
            Refusal::RateLimited => (StatusCode::TOO_MANY_REQUESTS, "rate_limited", "Too many requests; slow down"),
            Refusal::BadSignature => (StatusCode::UNAUTHORIZED, "bad_signature", "The signature does not verify"),
            Refusal::Revoked => (StatusCode::FORBIDDEN, "revoked", "This device was removed from the Hub"),
            Refusal::Expired => (StatusCode::UNAUTHORIZED, "credential_expired", "This device was not used for 90 days; pair it again"),
            Refusal::NonceSeen => (StatusCode::CONFLICT, "nonce_seen", "This request was already received"),
            Refusal::Internal(e) => return api_v2::internal(e),
        };
        // The Hub's time lets the app tell a wrong clock from a wrong key.
        let extra = if *self == Refusal::Stale { json!({"server_time_ms": now}) } else { Value::Null };
        api_v2::fail(status, code, message, extra)
    }
}

/// Hub times of audited refusals: per address, and overall.
type Refusals = (HashMap<IpAddr, Vec<u64>>, Vec<u64>);

/// A token bucket of one device's signed requests.
struct Bucket {
    tokens: f64,
    at: u64,
}

pub struct Mobile {
    db: Arc<Db>,
    notices: broadcast::Sender<Notice>,
    buckets: Mutex<HashMap<String, Bucket>>,
    /// Hub time of each device's last verified request or socket re-check (memory only): a
    /// device is shown online for a minute after it.
    active: Mutex<HashMap<String, u64>>,
    /// Hub time of the last purge of lapsed nonces.
    purged: Mutex<u64>,
    /// Hub times of the audited refusals (bad signatures, unknown devices): per address (an IPv6
    /// /64), and overall.
    bad: Mutex<Refusals>,
    /// Devices revoked since this process started (memory only; a socket opened before its
    /// device was revoked asks this on every message, without touching the database).
    cut: Mutex<HashSet<String>>,
    /// Bumped by every revocation and when phones and tablets are turned off: open mobile sockets
    /// wait on it and re-check themselves at once instead of at their next 30 s tick.
    changes: tokio::sync::watch::Sender<u64>,
}

const TEN_MIN_MS: u64 = 600_000;

/// A device counts as online this long after its last verified request or socket re-check
/// (sockets are re-checked every 30 s).
const ONLINE_MS: u64 = 60_000;
/// Lapsed nonces are deleted at most this often.
const PURGE_EVERY_MS: u64 = 30_000;

impl Mobile {
    pub fn new(db: Arc<Db>, notices: broadcast::Sender<Notice>) -> Mobile {
        Mobile {
            db,
            notices,
            buckets: Mutex::new(HashMap::new()),
            active: Mutex::new(HashMap::new()),
            purged: Mutex::new(0),
            bad: Mutex::new((HashMap::new(), Vec::new())),
            cut: Mutex::new(HashSet::new()),
            changes: tokio::sync::watch::channel(0).0,
        }
    }

    fn notify(&self, n: Notice) {
        let _ = self.notices.send(n);
    }

    fn is_online(&self, id: &str, now: u64) -> bool {
        self.active.lock().unwrap_or_else(|p| p.into_inner()).get(id).is_some_and(|t| now < t + ONLINE_MS)
    }

    fn mark_active(&self, id: &str, now: u64) {
        let mut a = self.active.lock().unwrap_or_else(|p| p.into_inner());
        if a.len() > 10_000 {
            a.retain(|_, t| now < *t + ONLINE_MS);
        }
        a.insert(id.to_owned(), now);
    }

    pub fn get(&self, id: &str) -> Result<Option<MobileRow>> {
        get(&self.db.lock(), id)
    }

    pub fn view(&self, id: &str, now: u64) -> Result<Option<Device>> {
        Ok(self.get(id)?.map(|d| d.view(self.is_online(id, now))))
    }

    pub fn list(&self, now: u64) -> Result<Vec<Device>> {
        let rows: Vec<MobileRow> = {
            let db = self.db.lock();
            db.prepare(&format!("SELECT {COLUMNS} FROM mobile_devices ORDER BY created"))?.query_map([], MobileRow::from_row)?.collect::<rusqlite::Result<_>>()?
        };
        Ok(rows.iter().map(|d| d.view(self.is_online(&d.id, now))).collect())
    }

    /// Owner rename, compare-and-set on `rev` (as for desktops).
    pub fn rename(&self, id: &str, name: &str, base_rev: u64, ip: &str, now: u64) -> Result<Device, DeviceError> {
        let name = name.trim();
        if name.is_empty() || name.chars().count() > limits::DEVICE_NAME_MAX_CHARS || sanitize::has_controls(name) {
            return Err(DeviceError::Invalid("a device name is 1 to 64 printable characters".into()));
        }
        let db = self.db.lock();
        let d = get(&db, id)?.ok_or(DeviceError::NotFound)?;
        if d.rev != base_rev {
            return Err(DeviceError::RevMismatch(Box::new(d.view(self.is_online(id, now)))));
        }
        db.execute("UPDATE mobile_devices SET name = ?1, rev = rev + 1 WHERE id = ?2 AND rev = ?3", params![name, id, base_rev as i64])?;
        db::audit(&db, &Audit { event: "device_renamed", detail: id, actor: "owner", machine_id: None, ip })?;
        let d = get(&db, id)?.ok_or(DeviceError::NotFound)?;
        drop(db);
        self.notify(Notice::Device(id.to_owned()));
        Ok(d.view(self.is_online(id, now)))
    }

    /// Revokes a mobile device (the owner, or the device itself). Its next request answers
    /// `403 revoked` and its sockets close at their next re-check (30 s or less). False when it
    /// was already revoked.
    pub fn revoke(&self, id: &str, reason: &str, actor: &str, ip: &str, now: u64) -> Result<bool, DeviceError> {
        let db = self.db.lock();
        let d = get(&db, id)?.ok_or(DeviceError::NotFound)?;
        if d.revoked.is_some() {
            return Ok(false);
        }
        db.execute("UPDATE mobile_devices SET revoked = ?1, revoked_reason = ?2, reauth_until = 0, rev = rev + 1 WHERE id = ?3", params![now as i64, reason, id])?;
        db.execute("DELETE FROM mobile_nonces WHERE device_id = ?1", params![id])?;
        db::audit(&db, &Audit { event: "device_revoked", detail: &format!("{id} {reason} mobile"), actor, machine_id: None, ip })?;
        drop(db);
        self.active.lock().unwrap_or_else(|p| p.into_inner()).remove(id);
        // Its open sockets: nothing more is taken from them, and they close now.
        self.cut.lock().unwrap_or_else(|p| p.into_inner()).insert(id.to_owned());
        self.bump();
        self.notify(Notice::Revoked(id.to_owned()));
        Ok(true)
    }

    /// Whether this device was revoked while this process ran.
    pub fn is_cut(&self, id: &str) -> bool {
        self.cut.lock().unwrap_or_else(|p| p.into_inner()).contains(id)
    }

    /// Tells every open mobile socket to re-check itself now.
    pub fn bump(&self) {
        self.changes.send_modify(|g| *g += 1);
    }

    /// For an open mobile socket: resolves (`changed()`) when a device was revoked or phones and
    /// tablets were turned off.
    pub fn changes(&self) -> tokio::sync::watch::Receiver<u64> {
        self.changes.subscribe()
    }

    /// `POST /api/v2/mobile/self/revoke` ("Forget this Hub"): signed by the device's key. A
    /// lapsed device may still revoke itself.
    pub fn self_revoke(&self, hub_id: &str, body: &MobileSelfRevoke, ip: &str, now: u64) -> Result<bool, DeviceError> {
        if !ids::is_id(IdKind::Device, &body.device_id) {
            return Err(DeviceError::Invalid("not a device id".into()));
        }
        // An unknown device answers like a bad signature: the route does not say which ids exist.
        let d = self.get(&body.device_id)?.ok_or(DeviceError::BadSignature)?;
        body.verify(&ids::b64u_encode(&d.pubkey), hub_id, now).map_err(|e| if e == auth::AuthError::Stale { DeviceError::Stale } else { DeviceError::BadSignature })?;
        self.revoke(&body.device_id, "self", &format!("device:{}", body.device_id), ip, now)
    }

    /// `POST /api/v2/mobile/pairing/requests` (public; the caller checked that mobile devices
    /// are on, the body size, and that no cookie or Origin came with it). The window, the rate
    /// limits, the wrong-code count and the nonce are the desktop pairing's own (pairing.rs).
    pub fn submit(&self, pairing: &Pairing, hub_id: &str, hub_pubkey: &str, req: &MobilePairRequest, ip: IpAddr, now: u64) -> Result<PairCreated, PairError> {
        let ip_s = ip.to_string();
        let window = pairing.current(now)?.ok_or(PairError::NotFound)?;
        if !pairing.admit(ip, now) {
            return Err(PairError::RateLimited);
        }
        req.check().map_err(PairError::Invalid)?;
        let normalized = ids::normalize_pairing_code(&req.code).ok_or_else(|| PairError::Invalid("code".into()))?;
        // check() validated every part of the signed string; then the signature by the request's
        // own P-256 key for this Hub, and the 120 s window.
        req.verify(hub_id, now).map_err(pairing::auth_err)?;
        let pubkey = auth_mobile::public_bytes(&req.pubkey).ok_or_else(|| PairError::Invalid("pubkey".into()))?;
        let mut db = self.db.lock();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let window = pairing::window_row(&tx, "id = ?1 AND closed IS NULL AND expires > ?2", params![window.id, now as i64])?.ok_or(PairError::NotFound)?;
        if !crate::auth::same(&ids::pairing_code_hash(&normalized), &window.code_hash) {
            let closed = pairing::count_wrong_code(&tx, &window, &ip_s, now)?;
            tx.commit()?;
            drop(db);
            if closed {
                pairing.notify(Notice::Pairing);
            }
            return Err(PairError::BadCode);
        }
        let seen: i64 = tx.query_row("SELECT COUNT(*) FROM pairing_requests WHERE nonce = ?1", params![req.nonce], |r| r.get(0))?;
        if seen > 0 {
            db::audit(&tx, &Audit { event: "pairing_replay", detail: &window.id, actor: "system", machine_id: None, ip: &ip_s })?;
            tx.commit()?;
            return Err(PairError::NonceSeen);
        }
        if pairing::key_is_a_device_key(&tx, &pubkey)? {
            return Err(PairError::KeyInUse);
        }
        let id = ids::new_id(IdKind::PairingRequest);
        let fpr = ids::fingerprint(&pubkey);
        let expires = now + limits::PAIRING_REQUEST_MS;
        let meta = json!({"form": req.form.name(), "os_version": req.os_version, "model": req.model}).to_string();
        tx.execute(
            "INSERT INTO pairing_requests (id, window_id, pubkey, pubkey_fpr, nonce, name, kind, os, arch, app_version, connector_version, key_store,
                                           core_id, core_name, core_version, source_ip, created, expires, state, mobile)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, '', ?9, '', ?10, '', '', '', ?11, ?12, ?13, 'pending', ?14)",
            params![id, window.id, pubkey.to_vec(), fpr, req.nonce, req.name.trim(), pairing::MOBILE_KIND, req.os.name(), req.app_version, req.key_store.name(), ip_s, now as i64, expires as i64, meta],
        )?;
        db::audit(&tx, &Audit { event: "pairing_requested", detail: &format!("{id} {fpr} mobile"), actor: "system", machine_id: None, ip: &ip_s })?;
        tx.commit()?;
        drop(db);
        pairing.notify(Notice::Pairing);
        Ok(PairCreated { request_id: id, fingerprint: fpr, expires_at: expires, hub_id: hub_id.to_owned(), hub_pubkey: hub_pubkey.to_owned() })
    }

    /// `POST /api/v2/mobile/pairing/requests/{id}/poll` (public, device-signed): the desktop
    /// poll's states and limits, with the mobile key type and answer. Every answer but `pending`
    /// carries the Hub's signature.
    #[allow(clippy::too_many_arguments)]
    pub fn poll(&self, pairing: &Pairing, hub_key: &KeyPair, hub_id: &str, request_id: &str, body: &MobilePairPoll, ip: &str, now: u64) -> Result<(StatusCode, MobilePollAnswer, Option<String>), PairError> {
        if !ids::is_id(IdKind::PairingRequest, request_id) {
            return Err(PairError::NotFound);
        }
        let r = {
            let db = self.db.lock();
            pairing::request_row(&db, request_id)?.ok_or(PairError::NotFound)?
        };
        // A desktop's request is polled on the desktop route with a desktop key.
        if r.kind != pairing::MOBILE_KIND {
            return Err(PairError::NotFound);
        }
        let pubkey = ids::b64u_encode(&r.pubkey);
        body.verify(&pubkey, hub_id, request_id, now).map_err(pairing::auth_err)?;
        pairing.poll_gate(request_id, body.ts, ip, now)?;
        let db = self.db.lock();
        pairing::expire_requests(&db, now)?;
        let r = pairing::request_row(&db, request_id)?.ok_or(PairError::NotFound)?;
        let approved = |d: &MobileRow| MobilePollAnswer::Approved { device_id: d.id.clone(), scopes: serde_json::from_str(&d.scopes).unwrap_or_default(), expires_at: d.expires, hub_sig: None };
        let device = r.mobile_device_id.as_deref().map(|d| get(&db, d)).transpose()?.flatten();
        let (status, answer, reason) = match r.state.as_str() {
            "pending" => (StatusCode::OK, MobilePollAnswer::Pending {}, None),
            "approved" => {
                // approved → claimed exactly once.
                let n = db.execute("UPDATE pairing_requests SET state = 'claimed' WHERE id = ?1 AND state = 'approved'", params![request_id])?;
                match device {
                    Some(d) if n == 1 => (StatusCode::OK, approved(&d), None),
                    _ => (StatusCode::GONE, MobilePollAnswer::Claimed { hub_sig: None }, None),
                }
            }
            "denied" => (StatusCode::GONE, MobilePollAnswer::Denied { hub_sig: None }, r.deny_reason.clone()),
            "expired" => (StatusCode::GONE, MobilePollAnswer::Expired { hub_sig: None }, None),
            // claimed: the same answer again while its device is live with this request's key
            // (a lost answer is retried; only that key can sign the poll).
            _ => match device {
                Some(d) if d.check_live(now).is_ok() && d.pubkey == r.pubkey => (StatusCode::OK, approved(&d), None),
                _ => (StatusCode::GONE, MobilePollAnswer::Claimed { hub_sig: None }, None),
            },
        };
        Ok((status, answer.signed(hub_key, hub_id, request_id, &pubkey), reason))
    }

    /// A refused request (a bad signature, an unknown device) from `ip`: true when it gets an
    /// audit row. At most 30 per address and 300 overall in ten minutes are audited; the rest
    /// are refused without one, so a flood cannot grow the audit table. Nothing is blocked: a
    /// request that verifies is served whatever its address sent before (an address shared by
    /// several phones, or one a proxy hides, cannot be locked out by one sender).
    pub fn audit_refusal(&self, ip: Option<IpAddr>, now: u64) -> bool {
        let mut bad = self.bad.lock().unwrap_or_else(|p| p.into_inner());
        let (per_ip, all) = &mut *bad;
        all.retain(|t| now < *t + TEN_MIN_MS);
        if all.len() >= limits::MOBILE_BAD_AUDIT_PER_10MIN as usize {
            return false;
        }
        if let Some(ip) = ip {
            if per_ip.len() >= 10_000 {
                per_ip.retain(|_, v| v.iter().any(|t| now < *t + TEN_MIN_MS));
            }
            let mine = per_ip.entry(proxy::rate_key(ip)).or_default();
            mine.retain(|t| now < *t + TEN_MIN_MS);
            if mine.len() >= limits::MOBILE_BAD_AUDIT_PER_IP_PER_10MIN as usize {
                return false;
            }
            mine.push(now);
        }
        all.push(now);
        true
    }

    /// Whether one more signed request of this device is allowed now.
    fn admit(&self, device_id: &str, now: u64) -> bool {
        let mut b = self.buckets.lock().unwrap_or_else(|p| p.into_inner());
        if b.len() > 10_000 {
            b.retain(|_, x| now < x.at + 60_000);
        }
        let burst = limits::MOBILE_REQS_BURST as f64;
        let x = b.entry(device_id.to_owned()).or_insert(Bucket { tokens: burst, at: now });
        x.tokens = (x.tokens + now.saturating_sub(x.at) as f64 / 1000.0 * limits::MOBILE_REQS_PER_SEC as f64).min(burst);
        x.at = now;
        if x.tokens < 1.0 {
            return false;
        }
        x.tokens -= 1.0;
        true
    }

    /// Verifies one signed request: the time window, the device, the signature over exactly this
    /// method, target and body, the device's state, the nonce (accepted once) and its rate.
    /// On success the device's `last_seen` and lifetime are refreshed. The order matters: nothing
    /// about a device's state is said before its signature verified.
    #[allow(clippy::too_many_arguments)]
    pub fn authenticate(&self, hub_id: &str, cred: &Credential, method: &str, target: &str, body: &[u8], ip: &str, now: u64) -> Result<MobileRow, Refusal> {
        let internal = |e: anyhow::Error| Refusal::Internal(format!("{e:#}"));
        if auth::check_ts(cred.ts, now, limits::AUTH_SKEW_MS).is_err() {
            return Err(Refusal::Stale);
        }
        let d = self.get(&cred.device_id).map_err(internal)?.ok_or(Refusal::UnknownDevice)?;
        cred.verify(&ids::b64u_encode(&d.pubkey), hub_id, method, target, &ids::sha256_hex(body)).map_err(|_| Refusal::BadSignature)?;
        match d.check_live(now) {
            Err(DeviceError::Revoked) => return Err(Refusal::Revoked),
            Err(_) => return Err(Refusal::Expired),
            Ok(()) => {}
        }
        let db = self.db.lock();
        let sql = |e: rusqlite::Error| Refusal::Internal(e.to_string());
        // A request seen before is refused before it costs the device anything: only a new
        // request signed by the device's own key spends its budget. Someone who knows a device
        // id, or replays a recorded request, cannot use the budget up.
        let seen: Option<i64> = db.query_row("SELECT 1 FROM mobile_nonces WHERE device_id = ?1 AND nonce = ?2", params![d.id, cred.nonce], |r| r.get(0)).optional().map_err(sql)?;
        if seen.is_some() {
            return Err(Refusal::NonceSeen);
        }
        if !self.admit(&d.id, now) {
            return Err(Refusal::RateLimited);
        }
        {
            let mut purged = self.purged.lock().unwrap_or_else(|p| p.into_inner());
            if now >= *purged + PURGE_EVERY_MS {
                db.execute("DELETE FROM mobile_nonces WHERE expires <= ?1", params![now as i64]).map_err(sql)?;
                *purged = now;
            }
        }
        // A nonce can pass the time check until its `ts` + 120 s: it is kept that long (a second
        // more), so a Hub restart does not let a recorded request in again.
        let keep_until = cred.ts + limits::AUTH_SKEW_MS + 1_000;
        let fresh = db.execute("INSERT OR IGNORE INTO mobile_nonces (device_id, nonce, expires) VALUES (?1, ?2, ?3)", params![d.id, cred.nonce, keep_until as i64]).map_err(sql)?;
        if fresh != 1 {
            return Err(Refusal::NonceSeen);
        }
        // Checked again under the lock: a revoke may have landed since the row was read.
        let live: Option<i64> = db.query_row("SELECT 1 FROM mobile_devices WHERE id = ?1 AND revoked IS NULL", params![d.id], |r| r.get(0)).optional().map_err(sql)?;
        if live.is_none() {
            return Err(Refusal::Revoked);
        }
        let seen_due = d.last_seen.is_none_or(|t| now >= t + limits::MOBILE_SEEN_EVERY_MS) || d.last_ip != ip;
        let extend = d.expires.saturating_sub(now) < limits::MOBILE_EXTEND_BELOW_MS;
        if seen_due || extend {
            let expires = if extend { now + limits::CREDENTIAL_LIFETIME_MS } else { d.expires };
            db.execute("UPDATE mobile_devices SET last_seen = ?1, last_ip = ?2, expires = ?3 WHERE id = ?4", params![now as i64, ip, expires as i64, d.id]).map_err(sql)?;
        }
        drop(db);
        self.mark_active(&d.id, now);
        Ok(d)
    }
}

/// `REA_HUB_MOBILE=1` and the owner toggle.
pub fn active(st: &AppState) -> bool {
    st.cfg.hub_mobile && st.hub.mobile_enabled()
}

/// The mobile credential of a request, as a header value: `Ok(None)` when no `Authorization`
/// header uses the scheme; `Err` when one does but it is not text or not the only one.
fn credential_header(headers: &HeaderMap) -> Result<Option<&str>, ()> {
    let mut all = headers.get_all(header::AUTHORIZATION).iter();
    let Some(first) = all.next() else { return Ok(None) };
    let rest: Vec<&HeaderValue> = all.collect();
    let is_mobile = |v: &HeaderValue| v.to_str().is_ok_and(Credential::is_scheme);
    if !is_mobile(first) && !rest.iter().any(|v| is_mobile(v)) {
        return Ok(None);
    }
    if !rest.is_empty() {
        return Err(());
    }
    first.to_str().map(Some).map_err(|_| ())
}

/// Whether a request carries the mobile scheme (api.rs refuses it outside a verified request).
pub fn has_scheme(headers: &HeaderMap) -> bool {
    !matches!(credential_header(headers), Ok(None))
}

fn allowed(method: &str, route: &str) -> Option<usize> {
    let route = route.strip_prefix("/api/v2").unwrap_or(route);
    ALLOWED.iter().find(|(m, r, _)| *m == method && *r == route).map(|(_, _, max)| *max)
}

/// The middleware on `/api/v2`. A request without the mobile scheme passes through untouched
/// (cookie routes, device routes, public routes behave as before). A request with it is either
/// fully verified and run with a [`Ctx`], or answered here.
pub async fn guard(State(st): State<AppState>, req: Request, next: Next) -> Response {
    let value = match credential_header(req.headers()) {
        Ok(None) => return next.run(req).await,
        Ok(Some(v)) => v.to_owned(),
        Err(()) => return api_v2::fail(StatusCode::UNAUTHORIZED, "bad_credential", "One Authorization header with the Rea-Mobile scheme", Value::Null),
    };
    if !active(&st) {
        return api_v2::fail(StatusCode::FORBIDDEN, "mobile_disabled", "Phones and tablets are turned off on this Hub", Value::Null);
    }
    // A browser can never use the scheme (nor mix it with the owner's cookie).
    if req.headers().contains_key(header::COOKIE) {
        return api_v2::fail(StatusCode::FORBIDDEN, "cookie_refused", "A signed request takes no browser cookie", Value::Null);
    }
    if req.headers().contains_key(header::ORIGIN) {
        return api_v2::fail(StatusCode::FORBIDDEN, "origin_refused", "Signed requests are not for browsers", Value::Null);
    }
    let Some(cred) = Credential::parse(&value) else {
        return api_v2::fail(StatusCode::UNAUTHORIZED, "bad_credential", "Not a Rea-Mobile credential", Value::Null);
    };
    let method = req.method().as_str().to_owned();
    let route = req.extensions().get::<MatchedPath>().map(|m| m.as_str().to_owned()).unwrap_or_default();
    let Some(max_body) = allowed(&method, &route) else {
        return api_v2::fail(StatusCode::FORBIDDEN, "mobile_not_allowed", "This route is not open to phones and tablets", Value::Null);
    };
    // What the device signed: the path and query as sent (the full path, before `/api/v2` was
    // stripped for this router).
    let uri = req.extensions().get::<OriginalUri>().map(|o| o.0.clone()).unwrap_or_else(|| req.uri().clone());
    let target = uri.path_and_query().map(|p| p.as_str().to_owned()).unwrap_or_else(|| uri.path().to_owned());
    let peer = req.extensions().get::<ConnectInfo<SocketAddr>>().map(|c| c.0);
    let addr = peer.map(|p| proxy::of(&st.cfg, p, req.headers()));
    let ip = addr.map(|a| a.to_string()).unwrap_or_default();
    let (mut parts, body) = req.into_parts();
    let body = match crate::workspace_ops::read_body(&parts.headers, body, max_body).await {
        Ok(b) => b,
        Err(r) => return r,
    };
    let now = db::now_ms();
    let d = match st.mobile.authenticate(&st.hub.id, &cred, &method, &target, &body, &ip, now) {
        Ok(d) => d,
        Err(e) => {
            // Audited, but only so often (a flood of them must not grow the audit table).
            if matches!(e, Refusal::BadSignature | Refusal::UnknownDevice) && st.mobile.audit_refusal(addr, now) {
                let event = if e == Refusal::BadSignature { "mobile_bad_signature" } else { "mobile_unknown_device" };
                let _ = db::audit(&st.db.lock(), &Audit { event, detail: &cred.device_id, actor: "system", machine_id: None, ip: &ip });
            }
            return e.response(now);
        }
    };
    // The lease label of this device's sockets (ws.rs `client_label`); the client's own copy of
    // the header never survives.
    parts.headers.remove(&LABEL_HEADER);
    if let Ok(v) = HeaderValue::from_bytes(sanitize::holder_label(&format!("{} · {}", d.name, d.form)).as_bytes()) {
        parts.headers.insert(LABEL_HEADER, v);
    }
    let ctx = Ctx { device_id: d.id.clone(), name: d.name.clone(), reauth_until: d.reauth_until };
    CTX.scope(ctx, next.run(Request::from_parts(parts, Body::from(body)))).await
}

/// The device of a mobile socket, from the headers of its (verified) upgrade; None for any other
/// socket. For sync_ws.rs, which keeps the owner's device list and pairing state off it.
pub fn socket_device(headers: &HeaderMap) -> Option<String> {
    if !has_scheme(headers) {
        return None;
    }
    // A header that carries the scheme but does not parse never passed `guard`; an id that names
    // no device filters everything out.
    Some(credential_header(headers).ok().flatten().and_then(Credential::parse).map(|c| c.device_id).unwrap_or_default())
}

/// For ws.rs `client_label`: the label [`guard`] set on a verified mobile request.
pub fn label(headers: &HeaderMap) -> Option<String> {
    if !has_scheme(headers) {
        return None;
    }
    headers.get(&LABEL_HEADER).and_then(|v| std::str::from_utf8(v.as_bytes()).ok()).map(sanitize::holder_label)
}

/// For the socket loops, on every message a client sends: true when `device` (a mobile socket's)
/// was revoked or phones and tablets were turned off. In memory, so it costs nothing per
/// keystroke, and it does not wait for a timer: a revoked phone types nothing more.
pub fn socket_cut(st: &AppState, device: Option<&str>) -> bool {
    device.is_some_and(|d| !active(st) || st.mobile.is_cut(d))
}

/// For ws.rs `still_valid` (the 30 s re-check of an open socket): `None` when the socket is not
/// a mobile device's; else whether its device may still hold it (mobile devices on, the device
/// live, and the socket's id the device's). The upgrade was verified by [`guard`]; its headers
/// are the socket's, so the device id in them is the verified one.
pub fn socket_still_valid(st: &AppState, headers: &HeaderMap, session: &str) -> Option<bool> {
    if !has_scheme(headers) {
        return None;
    }
    let now = db::now_ms();
    let ok = (|| {
        let cred = Credential::parse(credential_header(headers).ok()??)?;
        if !active(st) || session_id(&cred.device_id) != session {
            return None;
        }
        let d = st.mobile.get(&cred.device_id).ok()??;
        d.check_live(now).ok()?;
        st.mobile.mark_active(&d.id, now);
        Some(())
    })()
    .is_some();
    Some(ok)
}

// ---- routes -----------------------------------------------------------------------------------

/// The mobile device routes (pairing requests and polls, self-revoke): 404 unless mobile devices
/// are on; a browser's cookie or Origin is refused; bodies are 4 KiB or less.
fn device_body(st: &AppState, headers: &HeaderMap, body: Result<Bytes, BytesRejection>) -> Result<Bytes, Response> {
    api_v2::device_route_if(active(st), headers, None)?;
    let body = body.map_err(|e| {
        if e.status() == StatusCode::PAYLOAD_TOO_LARGE {
            api_v2::fail(StatusCode::PAYLOAD_TOO_LARGE, "too_large", "The body is over 4 KiB", Value::Null)
        } else {
            api_v2::fail(StatusCode::BAD_REQUEST, "invalid", "The body could not be read", Value::Null)
        }
    })?;
    api_v2::device_route_if(active(st), headers, Some(&body))?;
    Ok(body)
}

fn pair_err(e: PairError) -> Response {
    if let PairError::Internal(x) = &e {
        return api_v2::internal(x);
    }
    api_v2::fail(e.status(), e.code(), e.message(), Value::Null)
}

/// `POST /api/v2/mobile/pairing/requests` (public, gated, device-signed).
pub async fn submit_route(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, body: Result<Bytes, BytesRejection>) -> Response {
    let body = match device_body(&st, &headers, body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let now = db::now_ms();
    // No window: the route does not exist (whatever the body).
    match st.pairing.current(now) {
        Ok(Some(_)) => {}
        Ok(None) => return api_v2::fail(StatusCode::NOT_FOUND, "not_found", "Not found", Value::Null),
        Err(e) => return api_v2::internal(e),
    }
    let req: MobilePairRequest = match api_v2::parse(&body) {
        Ok(r) => r,
        Err(r) => return r,
    };
    let ip = proxy::of(&st.cfg, peer, &headers);
    let st2 = st.clone();
    match tokio::task::spawn_blocking(move || st2.mobile.submit(&st2.pairing, &st2.hub.id, &st2.hub.key.public_b64u, &req, ip, now)).await {
        Ok(Ok(created)) => (StatusCode::CREATED, Json(created)).into_response(),
        Ok(Err(e)) => pair_err(e),
        Err(e) => api_v2::internal(e),
    }
}

/// `POST /api/v2/mobile/pairing/requests/{id}/poll {ts, sig}` (public, gated, device-signed).
pub async fn poll_route(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, Path(id): Path<String>, body: Result<Bytes, BytesRejection>) -> Response {
    let body = match device_body(&st, &headers, body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let b: MobilePairPoll = match api_v2::parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let ip = proxy::of(&st.cfg, peer, &headers).to_string();
    let st2 = st.clone();
    match tokio::task::spawn_blocking(move || st2.mobile.poll(&st2.pairing, st2.hub.key.pair(), &st2.hub.id, &id, &b, &ip, db::now_ms())).await {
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
        Err(e) => api_v2::internal(e),
    }
}

/// `POST /api/v2/mobile/self/revoke {device_id, ts, sig}` (public, gated, device-signed).
pub async fn self_revoke_route(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, body: Result<Bytes, BytesRejection>) -> Response {
    let body = match device_body(&st, &headers, body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let b: MobileSelfRevoke = match api_v2::parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    let ip = proxy::of(&st.cfg, peer, &headers).to_string();
    match st.mobile.self_revoke(&st.hub.id, &b, &ip, db::now_ms()) {
        Ok(newly) => Json(json!({"revoked": true, "already": !newly})).into_response(),
        Err(e) => api_v2::device_err(e),
    }
}

/// `hello` and `reauth` without a verified mobile request: a browser's cookie or Origin is
/// refused as on the device routes (403), anything else is not signed in (401).
fn not_a_mobile_request(headers: &HeaderMap) -> Response {
    if headers.contains_key(header::COOKIE) {
        return api_v2::fail(StatusCode::FORBIDDEN, "cookie_refused", "Device routes take no browser cookie", Value::Null);
    }
    if headers.contains_key(header::ORIGIN) {
        return api_v2::fail(StatusCode::FORBIDDEN, "origin_refused", "Device routes are not for browsers", Value::Null);
    }
    api_v2::fail(StatusCode::UNAUTHORIZED, "unauthenticated", "This route takes a signed request from a paired phone or tablet", Value::Null)
}

/// `POST /api/v2/mobile/hello {nonce}` (signed): the Hub proves its identity over the device's
/// fresh nonce with the key the app pinned at pairing, and says what the app shows about itself.
pub async fn hello(State(st): State<AppState>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(ctx) = current() else { return not_a_mobile_request(&headers) };
    let b: MobileHello = match api_v2::parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    if !auth::is_nonce(&b.nonce) {
        return api_v2::fail(StatusCode::UNPROCESSABLE_ENTITY, "invalid", "nonce is 32 bytes, b64u", Value::Null);
    }
    let d = match st.mobile.get(&ctx.device_id) {
        Ok(Some(d)) => d,
        Ok(None) => return not_a_mobile_request(&headers),
        Err(e) => return api_v2::internal(e),
    };
    let ts = db::now_ms();
    Json(MobileHelloAnswer {
        hub_id: st.hub.id.clone(),
        hub_name: st.hub.name(),
        hub_version: env!("CARGO_PKG_VERSION").to_owned(),
        device_id: d.id.clone(),
        device_name: d.name,
        ts,
        hub_sig: st.hub.key.sign(&auth_mobile::hello(&st.hub.id, &d.id, &b.nonce, ts)),
        expires_at: d.expires,
        reauth_until: d.reauth_until,
    })
    .into_response()
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct ReauthBody {
    password: String,
}

/// `POST /api/v2/mobile/reauth {password}` (signed): step-up for this device for 10 minutes,
/// rate-limited like a sign-in.
pub async fn reauth(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, headers: HeaderMap, body: Bytes) -> Response {
    let Some(ctx) = current() else { return not_a_mobile_request(&headers) };
    let ip = proxy::of(&st.cfg, peer, &headers);
    if st.auth.rate_limited(ip) {
        return api_v2::fail(StatusCode::TOO_MANY_REQUESTS, "rate_limited", "Too many failed attempts; wait ten minutes", Value::Null);
    }
    let b: ReauthBody = match api_v2::parse(&body) {
        Ok(b) => b,
        Err(r) => return r,
    };
    if b.password.len() > crate::auth::MAX_PASSWORD {
        return api_v2::fail(StatusCode::BAD_REQUEST, "invalid", "Too long", Value::Null);
    }
    let st2 = st.clone();
    match tokio::task::spawn_blocking(move || st2.auth.reauth_mobile(&ctx.device_id, &b.password, ip)).await {
        Ok(Ok(Some(until))) => Json(json!({"reauth_until": until})).into_response(),
        Ok(Ok(None)) => api_v2::fail(StatusCode::UNAUTHORIZED, "bad_credentials", "Wrong password", Value::Null),
        Ok(Err(e)) => api_v2::internal(e),
        Err(e) => api_v2::internal(e),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::api_v2::tests::{call, count, declared_routes, owner_cookie};
    use axum::http::Method;
    use rea_protocol::auth_mobile::MobileKey;
    use rea_protocol::wire_mobile::{Form, MobileKeyStore};
    use rea_protocol::wire_pairing::{PairPoll, PollAnswer};

    const T0: u64 = 1_800_000_000_000;
    const IP: &str = "198.51.100.7";

    fn ip() -> IpAddr {
        IP.parse().unwrap()
    }

    /// A Hub with phones and tablets on (the environment flag and the owner toggle).
    fn hub(name: &str) -> (std::path::PathBuf, AppState) {
        let dir = crate::db::tests::temp(&format!("mobile-{name}"));
        let st = crate::State::for_tests_with(&dir, false, |c| c.hub_mobile = true);
        (dir, st)
    }

    fn pair_request(st: &AppState, key: &MobileKey, code: &str, ts: u64) -> MobilePairRequest {
        let mut r = MobilePairRequest::signed(key, &st.hub.id, code, ts, "Tab A8", Form::Tablet, "14", "SM-X205", "0.10.0", MobileKeyStore::AndroidTee).unwrap();
        r.code = code.into();
        r
    }

    /// Pairs a tablet at `now` and returns its device id.
    fn paired(st: &AppState, key: &MobileKey, now: u64) -> String {
        let w = st.pairing.open_window("sess", IP, now).unwrap();
        let created = st.mobile.submit(&st.pairing, &st.hub.id, &st.hub.key.public_b64u, &pair_request(st, key, &w.code, now), ip(), now).unwrap();
        st.pairing.approve(&created.request_id, "sess", true, None, true, IP, now).unwrap().device_id
    }

    fn cred(st: &AppState, key: &MobileKey, dev: &str, method: &str, target: &str, body: &[u8], ts: u64) -> Credential {
        Credential::signed(key, &st.hub.id, dev, method, target, body, ts)
    }

    #[test]
    fn a_tablet_pairs_through_the_window_and_becomes_a_mobile_device() {
        let (dir, st) = hub("pair");
        let key = MobileKey::generate();
        let w = st.pairing.open_window("sess", IP, T0).unwrap();
        // A wrong code counts against the window, like a desktop's.
        let wrong = pair_request(&st, &key, "AAAAAAAAAA", T0);
        assert!(matches!(st.mobile.submit(&st.pairing, &st.hub.id, &st.hub.key.public_b64u, &wrong, ip(), T0), Err(PairError::BadCode)));
        assert_eq!(st.pairing.current(T0).unwrap().unwrap().failures, 1);
        // A request signed for another Hub, or stale, is refused before the code is looked at.
        let mut other = pair_request(&st, &key, &w.code, T0);
        other.sig = MobileKey::generate().sign("x");
        assert!(matches!(st.mobile.submit(&st.pairing, &st.hub.id, &st.hub.key.public_b64u, &other, ip(), T0), Err(PairError::BadSignature)));
        let old = pair_request(&st, &key, &w.code, T0 - 121_000);
        assert!(matches!(st.mobile.submit(&st.pairing, &st.hub.id, &st.hub.key.public_b64u, &old, ip(), T0), Err(PairError::Stale)));

        let req = pair_request(&st, &key, &w.code, T0);
        let created = st.mobile.submit(&st.pairing, &st.hub.id, &st.hub.key.public_b64u, &req, ip(), T0).unwrap();
        assert_eq!((created.fingerprint.as_str(), created.hub_id.as_str()), (key.fingerprint().as_str(), st.hub.id.as_str()));
        assert!(matches!(st.mobile.submit(&st.pairing, &st.hub.id, &st.hub.key.public_b64u, &req, "198.51.100.8".parse().unwrap(), T0), Err(PairError::NonceSeen)), "the same request again");
        // The owner sees what it is.
        let pending = st.pairing.pending(T0 + 1).unwrap();
        let p = &pending["requests"][0];
        assert_eq!((p["kind"].as_str(), p["form"].as_str(), p["model"].as_str(), p["os"].as_str(), p["os_version"].as_str(), p["key_store"].as_str(), p["fingerprint"].as_str()),
                   (Some("mobile"), Some("tablet"), Some("SM-X205"), Some("android"), Some("14"), Some("android-tee"), Some(key.fingerprint().as_str())));
        // The desktop poll route does not know a mobile request (whatever signs the poll).
        let (ed, _) = KeyPair::generate();
        assert!(matches!(st.pairing.poll(st.hub.key.pair(), &st.hub.id, &created.request_id, &PairPoll::signed(&ed, &st.hub.id, &created.request_id, T0 + 1), IP, T0 + 1), Err(PairError::NotFound)));
        // The mobile poll: pending, then (after approval) approved once, and again while live.
        let poll = |ts: u64| st.mobile.poll(&st.pairing, st.hub.key.pair(), &st.hub.id, &created.request_id, &MobilePairPoll::signed(&key, &st.hub.id, &created.request_id, ts), IP, ts);
        let (status, a, _) = poll(T0 + 2_000).unwrap();
        assert_eq!((status, a.state()), (StatusCode::OK, "pending"));
        assert!(matches!(poll(T0 + 2_000 + 500), Err(PairError::PollTooSoon)));
        let impostor = MobileKey::generate();
        assert!(matches!(st.mobile.poll(&st.pairing, st.hub.key.pair(), &st.hub.id, &created.request_id, &MobilePairPoll::signed(&impostor, &st.hub.id, &created.request_id, T0 + 4_000), IP, T0 + 4_000), Err(PairError::BadSignature)));
        // Phones turned off meanwhile: the approval creates nothing.
        assert!(matches!(st.pairing.approve(&created.request_id, "sess", true, None, false, IP, T0 + 5_000), Err(PairError::NotFound)));
        assert_eq!(count(&st, "mobile_devices"), 0);
        let approved = st.pairing.approve(&created.request_id, "sess", true, Some("Kitchen tablet"), true, IP, T0 + 5_000).unwrap();
        assert!(ids::is_id(IdKind::Device, &approved.device_id) && approved.machine_id.is_empty());
        assert_eq!(serde_json::to_value(&approved).unwrap().get("machine_id"), None, "no machine in the answer");
        assert_eq!((count(&st, "mobile_devices"), count(&st, "devices"), count(&st, "machines")), (1, 0, 0), "a mobile device, no desktop device and no machine");
        assert!(st.pairing.current(T0 + 5_001).unwrap().is_none(), "one device per window");
        let d = st.mobile.get(&approved.device_id).unwrap().unwrap();
        assert_eq!((d.name.as_str(), d.form.as_str(), d.model.as_str(), d.os_version.as_str(), d.key_store.as_str(), d.scopes.as_str(), d.pubkey.as_slice(), d.expires),
                   ("Kitchen tablet", "tablet", "SM-X205", "14", "android-tee", r#"["mobile"]"#, &key.public_bytes()[..], T0 + 5_000 + limits::CREDENTIAL_LIFETIME_MS));
        let view = st.mobile.view(&d.id, T0 + 5_000).unwrap().unwrap();
        assert_eq!((view.kind.as_str(), view.form.as_deref(), view.model.as_deref(), view.machine_id.as_deref(), view.online), ("mobile", Some("tablet"), Some("SM-X205"), None, false));
        for ts in [T0 + 7_000, T0 + 9_000] {
            let (status, a, _) = poll(ts).unwrap();
            assert_eq!(status, StatusCode::OK);
            assert!(matches!(&a, MobilePollAnswer::Approved { device_id, scopes, .. } if *device_id == approved.device_id && scopes == &[SCOPE.to_owned()]), "{a:?}");
            assert!(a.verify(&st.hub.key.public_b64u, &st.hub.id, &created.request_id, &key.public_b64u()).is_ok(), "signed by the Hub");
        }
        // The key now belongs to a device: it cannot pair again, on either route.
        let w2 = st.pairing.open_window("sess", IP, T0 + 10_000).unwrap();
        assert!(matches!(st.mobile.submit(&st.pairing, &st.hub.id, &st.hub.key.public_b64u, &pair_request(&st, &key, &w2.code, T0 + 10_000), ip(), T0 + 10_000), Err(PairError::KeyInUse)));
        // A desktop answer type never comes out of the mobile poll, and the reverse.
        let _: Option<PollAnswer> = None;
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn a_request_is_accepted_once_and_only_as_it_was_signed() {
        let (dir, st) = hub("auth");
        let key = MobileKey::generate();
        let dev = paired(&st, &key, T0);
        let now = T0 + 60_000;
        let (m, target) = ("GET", "/api/v2/machines?x=1");
        let c = cred(&st, &key, &dev, m, target, b"", now);
        let ok = st.mobile.authenticate(&st.hub.id, &c, m, target, b"", IP, now).unwrap();
        assert_eq!(ok.id, dev);
        assert_eq!(st.mobile.authenticate(&st.hub.id, &c, m, target, b"", IP, now + 1).unwrap_err(), Refusal::NonceSeen, "the same request again");
        // The nonce is in the database: a restarted Hub still refuses it.
        let restarted = Mobile::new(st.db.clone(), st.notices.clone());
        assert_eq!(restarted.authenticate(&st.hub.id, &c, m, target, b"", IP, now + 2).unwrap_err(), Refusal::NonceSeen);
        // Anything but the signed method, target and body.
        for (what, mm, tt, bb) in [("method", "POST", target, &b""[..]), ("query", m, "/api/v2/machines?x=2", &b""[..]), ("route", m, "/api/v2/terminals?x=1", &b""[..]), ("body", m, target, &b"{}"[..])] {
            let c = cred(&st, &key, &dev, m, target, b"", now);
            assert_eq!(st.mobile.authenticate(&st.hub.id, &c, mm, tt, bb, IP, now).unwrap_err(), Refusal::BadSignature, "another {what}");
        }
        let other = MobileKey::generate();
        assert_eq!(st.mobile.authenticate(&st.hub.id, &cred(&st, &other, &dev, m, target, b"", now), m, target, b"", IP, now).unwrap_err(), Refusal::BadSignature, "another key");
        let other_hub = ids::encode_id(IdKind::Hub, [9; 16]);
        assert_eq!(st.mobile.authenticate(&st.hub.id, &Credential::signed(&key, &other_hub, &dev, m, target, b"", now), m, target, b"", IP, now).unwrap_err(), Refusal::BadSignature, "signed for another Hub");
        let unknown = ids::encode_id(IdKind::Device, [9; 16]);
        assert_eq!(st.mobile.authenticate(&st.hub.id, &cred(&st, &key, &unknown, m, target, b"", now), m, target, b"", IP, now).unwrap_err(), Refusal::UnknownDevice);
        for ts in [now - limits::AUTH_SKEW_MS - 1, now + limits::AUTH_SKEW_MS + 1] {
            assert_eq!(st.mobile.authenticate(&st.hub.id, &cred(&st, &key, &dev, m, target, b"", ts), m, target, b"", IP, now).unwrap_err(), Refusal::Stale);
        }
        assert!(st.mobile.authenticate(&st.hub.id, &cred(&st, &key, &dev, m, target, b"", now - limits::AUTH_SKEW_MS), m, target, b"", IP, now).is_ok(), "the edge of the window");
        // last_seen and the address are recorded; the device shows online for a minute.
        let d = st.mobile.get(&dev).unwrap().unwrap();
        assert_eq!((d.last_seen, d.last_ip.as_str()), (Some(now), IP));
        assert!(st.mobile.view(&dev, now + 59_000).unwrap().unwrap().online && !st.mobile.view(&dev, now + 61_000).unwrap().unwrap().online);
        // Lapsed nonces are purged (those of `now` can no longer pass the time check 2 minutes on).
        let later = now + 10 * 60_000;
        st.mobile.authenticate(&st.hub.id, &cred(&st, &key, &dev, m, target, b"", later), m, target, b"", IP, later).unwrap();
        assert_eq!(count(&st, "mobile_nonces"), 1);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn lifetime_rate_and_revocation() {
        let (dir, st) = hub("life");
        let key = MobileKey::generate();
        let dev = paired(&st, &key, T0);
        let (m, target) = ("GET", "/api/v2/machines");
        let go = |now: u64| st.mobile.authenticate(&st.hub.id, &cred(&st, &key, &dev, m, target, b"", now), m, target, b"", IP, now);
        let day = 24 * 3600 * 1000;
        // Used with more than 60 days left: the expiry stays. With less: 90 days from that use.
        go(T0 + 29 * day).unwrap();
        assert_eq!(st.mobile.get(&dev).unwrap().unwrap().expires, T0 + limits::CREDENTIAL_LIFETIME_MS);
        go(T0 + 31 * day).unwrap();
        assert_eq!(st.mobile.get(&dev).unwrap().unwrap().expires, T0 + 31 * day + limits::CREDENTIAL_LIFETIME_MS);
        // Not used for 90 days: lapsed (said only to a valid signature).
        let lapsed = T0 + 31 * day + limits::CREDENTIAL_LIFETIME_MS;
        assert_eq!(go(lapsed).unwrap_err(), Refusal::Expired);
        assert_eq!(st.mobile.authenticate(&st.hub.id, &cred(&st, &MobileKey::generate(), &dev, m, target, b"", lapsed), m, target, b"", IP, lapsed).unwrap_err(), Refusal::BadSignature);
        // A burst is 60 requests; then 20 a second.
        let key2 = MobileKey::generate();
        let dev2 = paired(&st, &key2, T0 + 1_000);
        let at = T0 + 2_000;
        let go2 = |now: u64| st.mobile.authenticate(&st.hub.id, &cred(&st, &key2, &dev2, m, target, b"", now), m, target, b"", IP, now);
        for i in 0..limits::MOBILE_REQS_BURST {
            assert!(go2(at).is_ok(), "request {i}");
        }
        assert_eq!(go2(at).unwrap_err(), Refusal::RateLimited);
        assert!(go2(at + 1_000).is_ok(), "a second later");
        // Revoked by the owner: 403 revoked to its own signature, nothing to another's.
        assert!(st.mobile.revoke(&dev2, "owner", "owner", IP, at + 2_000).unwrap());
        assert!(!st.mobile.revoke(&dev2, "owner", "owner", IP, at + 2_001).unwrap(), "already revoked");
        assert!(st.mobile.is_cut(&dev2) && !st.mobile.is_cut(&dev), "its open sockets are cut now");
        assert_eq!(go2(at + 3_000).unwrap_err(), Refusal::Revoked);
        assert_eq!(count(&st, "mobile_nonces"), st.db.lock().query_row("SELECT COUNT(*) FROM mobile_nonces WHERE device_id != ?1", params![dev2], |r| r.get::<_, i64>(0)).unwrap(), "its nonces are gone");
        let v = st.mobile.view(&dev2, at + 3_000).unwrap().unwrap();
        assert!(v.revoked.is_some() && v.revoked_reason.as_deref() == Some("owner") && !v.online);
        // Forget this Hub: signed by the device; another key cannot revoke it.
        let key3 = MobileKey::generate();
        let dev3 = paired(&st, &key3, T0 + 5_000);
        let t = T0 + 6_000;
        assert!(matches!(st.mobile.self_revoke(&st.hub.id, &MobileSelfRevoke::signed(&key2, &st.hub.id, &dev3, t), IP, t), Err(DeviceError::BadSignature)));
        let nobody = ids::new_id(IdKind::Device);
        assert!(matches!(st.mobile.self_revoke(&st.hub.id, &MobileSelfRevoke::signed(&key3, &st.hub.id, &nobody, t), IP, t), Err(DeviceError::BadSignature)), "an unknown device answers like a bad signature");
        assert!(matches!(st.mobile.self_revoke(&st.hub.id, &MobileSelfRevoke::signed(&key3, &st.hub.id, &dev3, t - 121_000), IP, t), Err(DeviceError::Stale)));
        assert!(st.mobile.self_revoke(&st.hub.id, &MobileSelfRevoke::signed(&key3, &st.hub.id, &dev3, t), IP, t).unwrap());
        assert_eq!(st.mobile.get(&dev3).unwrap().unwrap().revoked_reason.as_deref(), Some("self"));
        // A rename is a compare-and-set on rev.
        let key4 = MobileKey::generate();
        let dev4 = paired(&st, &key4, T0 + 7_000);
        assert!(matches!(st.mobile.rename(&dev4, "Mine", 7, IP, t), Err(DeviceError::RevMismatch(_))));
        assert_eq!(st.mobile.rename(&dev4, " Mine ", 1, IP, t).unwrap().name, "Mine");
        let _ = std::fs::remove_dir_all(dir);
    }

    fn signed_headers(st: &AppState, key: &MobileKey, dev: &str, method: &str, target: &str, body: &[u8]) -> String {
        cred(st, key, dev, method, target, body, db::now_ms()).to_header()
    }

    /// The whole router: a signed request reaches the routes on the list and nothing else.
    #[tokio::test]
    async fn a_signed_request_reaches_only_the_listed_routes() {
        let (dir, st) = hub("routes");
        let cookie = owner_cookie(&st);
        let key = MobileKey::generate();
        let dev = paired(&st, &key, db::now_ms());
        let fill = |path: &str| format!("/api/v2{}", path.replace("{id}", "mc_0000000000000000000000000a").replace("{*address}", "t1").replace("{address}", "t1"));
        let routes = declared_routes();
        assert!(routes.len() >= 60, "the route list parsed: {}", routes.len());
        let (mut open, mut closed) = (0, 0);
        for (method, path) in &routes {
            let uri = fill(path);
            let body: &[u8] = if *method == Method::GET { b"" } else { b"{}" };
            let h = signed_headers(&st, &key, &dev, method.as_str(), &uri, body);
            let (status, v) = call(&st, method.clone(), &uri, &[("authorization", &h), ("content-type", "application/json")], Body::from(body.to_vec())).await;
            let code = v["error"]["code"].as_str().unwrap_or("");
            if ALLOWED.iter().any(|(m, r, _)| *m == method.as_str() && *r == path.as_str()) {
                // Past the guard: whatever the handler says, it is not an authentication answer.
                assert!(!matches!(code, "mobile_not_allowed" | "bad_signature" | "unauthenticated" | "device_credential_refused" | "bad_origin" | "bad_csrf"), "{method} {path}: {status} {v}");
                open += 1;
            } else {
                assert_eq!((status, code), (StatusCode::FORBIDDEN, "mobile_not_allowed"), "{method} {path}: {v}");
                closed += 1;
            }
        }
        assert_eq!(open, ALLOWED.len(), "every listed route exists");
        assert!(closed >= 50, "{closed} routes are closed to phones");
        // Nothing a refused request named happened.
        assert_eq!((count(&st, "pairing_windows"), count(&st, "mobile_devices"), count(&st, "machines"), st.hub.mobile_enabled()), (1, 1, 0, true));
        // The lists it may read answer.
        let get = |uri: &'static str| {
            let h = signed_headers(&st, &key, &dev, "GET", uri, b"");
            let st = st.clone();
            async move { call(&st, Method::GET, uri, &[("authorization", &h)], Body::empty()).await }
        };
        let (status, v) = get("/api/v2/machines").await;
        assert_eq!((status, v.as_array().map(Vec::len)), (StatusCode::OK, Some(0)), "{v}");
        assert_eq!(get("/api/v2/terminals").await.0, StatusCode::OK);
        assert_eq!(get("/api/v2/inbox").await.0, StatusCode::OK);
        // /api/v1 never takes the scheme; nor does a route outside the middleware.
        let h = signed_headers(&st, &key, &dev, "GET", "/api/v1/machines", b"");
        let (status, v) = call(&st, Method::GET, "/api/v1/machines", &[("authorization", &h)], Body::empty()).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNAUTHORIZED, Some("device_credential_refused")));
        // The owner's cookie still works beside it, and is never mixed with it.
        let (status, v) = call(&st, Method::GET, "/api/v2/devices", &[("origin", "http://127.0.0.1:8787"), ("cookie", &cookie)], Body::empty()).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!((v[0]["kind"].as_str(), v[0]["form"].as_str(), v[0]["online"].as_bool()), (Some("mobile"), Some("tablet"), Some(true)), "the owner's device list shows the tablet: {v}");
        let h = signed_headers(&st, &key, &dev, "GET", "/api/v2/machines", b"");
        let (status, v) = call(&st, Method::GET, "/api/v2/machines", &[("authorization", &h), ("cookie", &cookie)], Body::empty()).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("cookie_refused")));
        let h = signed_headers(&st, &key, &dev, "GET", "/api/v2/machines", b"");
        let (status, v) = call(&st, Method::GET, "/api/v2/machines", &[("authorization", &h), ("origin", "http://127.0.0.1:8787")], Body::empty()).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("origin_refused")));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn the_guard_refuses_what_is_not_exactly_one_fresh_signed_request() {
        let (dir, st) = hub("guard");
        owner_cookie(&st);
        let key = MobileKey::generate();
        let dev = paired(&st, &key, db::now_ms());
        let uri = "/api/v2/machines";
        let get = |headers: Vec<(&'static str, String)>| {
            let st = st.clone();
            async move {
                let h: Vec<(&str, &str)> = headers.iter().map(|(k, v)| (*k, v.as_str())).collect();
                let (status, v) = call(&st, Method::GET, uri, &h, Body::empty()).await;
                (status, v["error"]["code"].as_str().unwrap_or("").to_owned(), v)
            }
        };
        let good = || signed_headers(&st, &key, &dev, "GET", uri, b"");
        assert_eq!(get(vec![("authorization", good())]).await.0, StatusCode::OK);
        // Replayed, as sent.
        let once = good();
        assert_eq!(get(vec![("authorization", once.clone())]).await.0, StatusCode::OK);
        let (status, code, _) = get(vec![("authorization", once)]).await;
        assert_eq!((status, code.as_str()), (StatusCode::CONFLICT, "nonce_seen"));
        // Signed for another route or query.
        let (status, code, _) = get(vec![("authorization", signed_headers(&st, &key, &dev, "GET", "/api/v2/terminals", b""))]).await;
        assert_eq!((status, code.as_str()), (StatusCode::UNAUTHORIZED, "bad_signature"));
        let (status, code, _) = get(vec![("authorization", signed_headers(&st, &key, &dev, "GET", "/api/v2/machines?all=1", b""))]).await;
        assert_eq!((status, code.as_str()), (StatusCode::UNAUTHORIZED, "bad_signature"));
        assert!(count(&st, "audit") > 0 && st.db.lock().query_row("SELECT COUNT(*) FROM audit WHERE event = 'mobile_bad_signature'", [], |r| r.get::<_, i64>(0)).unwrap() == 2);
        // Malformed, doubled, or beside another scheme.
        for bad in [good().replacen("v=1", "v=9", 1), "Rea-Mobile".to_owned(), "rea-mobile x".to_owned(), format!("{},x=1", good())] {
            let (status, code, v) = get(vec![("authorization", bad)]).await;
            assert_eq!((status, code.as_str()), (StatusCode::UNAUTHORIZED, "bad_credential"), "{v}");
        }
        let (status, code, _) = get(vec![("authorization", good()), ("authorization", good())]).await;
        assert_eq!((status, code.as_str()), (StatusCode::UNAUTHORIZED, "bad_credential"), "two credentials");
        let (status, code, _) = get(vec![("authorization", "Bearer abc".to_owned()), ("authorization", good())]).await;
        assert_eq!((status, code.as_str()), (StatusCode::UNAUTHORIZED, "bad_credential"), "beside a bearer");
        // A stale clock is told the Hub's time.
        let old = cred(&st, &key, &dev, "GET", uri, b"", db::now_ms() - 10 * 60_000).to_header();
        let (status, code, v) = get(vec![("authorization", old)]).await;
        assert_eq!((status, code.as_str()), (StatusCode::UNAUTHORIZED, "stale_timestamp"));
        assert!(v["server_time_ms"].as_u64().is_some_and(|t| t.abs_diff(db::now_ms()) < 60_000));
        // An unknown device, and a desktop device's id and key (Ed25519 never verifies here).
        let (ed, _) = KeyPair::generate();
        let desktop = ids::encode_id(IdKind::Device, [1; 16]);
        crate::devices::tests::insert_device(&st.db.lock(), &desktop, &ed, db::now_ms());
        let c = Credential { device_id: desktop.clone(), ts: db::now_ms(), nonce: auth::new_nonce(), sig: ids::b64u_encode(&[7u8; 64]) };
        let (status, code, _) = get(vec![("authorization", c.to_header())]).await;
        assert_eq!((status, code.as_str()), (StatusCode::UNAUTHORIZED, "unknown_device"), "a desktop device is not a mobile device");
        // Turned off by the owner: the credential is refused as such.
        st.hub.set_mobile_enabled(false);
        let (status, code, _) = get(vec![("authorization", good())]).await;
        assert_eq!((status, code.as_str()), (StatusCode::FORBIDDEN, "mobile_disabled"));
        let (status, v) = call(&st, Method::POST, "/api/v2/mobile/pairing/requests", &[], Body::from("{}")).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::NOT_FOUND, Some("not_found")), "the device routes are gone");
        st.hub.set_mobile_enabled(true);
        // Revoked: said to its own signature.
        st.mobile.revoke(&dev, "owner", "owner", IP, db::now_ms()).unwrap();
        let (status, code, _) = get(vec![("authorization", good())]).await;
        assert_eq!((status, code.as_str()), (StatusCode::FORBIDDEN, "revoked"));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[tokio::test]
    async fn hello_proves_the_hub_and_reauth_steps_up() {
        let (dir, st) = hub("hello");
        owner_cookie(&st);
        let key = MobileKey::generate();
        let dev = paired(&st, &key, db::now_ms());
        let post = |uri: &'static str, body: String, signed_body: Option<String>| {
            let st = st.clone();
            let h = signed_headers(&st, &key, &dev, "POST", uri, signed_body.as_deref().unwrap_or(&body).as_bytes());
            async move { call(&st, Method::POST, uri, &[("authorization", &h), ("content-type", "application/json")], Body::from(body)).await }
        };
        let nonce = auth::new_nonce();
        let (status, v) = post("/api/v2/mobile/hello", json!({"nonce": nonce}).to_string(), None).await;
        assert_eq!(status, StatusCode::OK, "{v}");
        let a: MobileHelloAnswer = serde_json::from_value(v).unwrap();
        assert!(a.verify(&st.hub.key.public_b64u, &st.hub.id, &dev, &nonce).is_ok(), "signed by the Hub's key over this nonce");
        assert!(a.verify(&st.hub.key.public_b64u, &st.hub.id, &dev, &auth::new_nonce()).is_err());
        assert_eq!((a.device_name.as_str(), a.reauth_until), ("Tab A8", 0));
        // The body is part of what was signed.
        let (status, v) = post("/api/v2/mobile/hello", json!({"nonce": auth::new_nonce()}).to_string(), Some(json!({"nonce": nonce}).to_string())).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNAUTHORIZED, Some("bad_signature")));
        let (status, v) = post("/api/v2/mobile/hello", json!({"nonce": "short"}).to_string(), None).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNPROCESSABLE_ENTITY, Some("invalid")));
        let (status, v) = post("/api/v2/mobile/hello", format!(r#"{{"nonce":"{}","pad":"{}"}}"#, nonce, "x".repeat(limits::PAIRING_BODY_MAX)), None).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("too_large")));
        // Without a signed request: a browser is refused, anything else is not signed in.
        let (status, v) = call(&st, Method::POST, "/api/v2/mobile/hello", &[("cookie", "rea_session=x")], Body::from("{}")).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("cookie_refused")));
        let (status, v) = call(&st, Method::POST, "/api/v2/mobile/reauth", &[], Body::from("{}")).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNAUTHORIZED, Some("unauthenticated")));
        // Step-up: the owner's password, counted like a sign-in.
        let (status, v) = post("/api/v2/mobile/reauth", json!({"password": "wrong horse battery"}).to_string(), None).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNAUTHORIZED, Some("bad_credentials")));
        assert_eq!(st.mobile.get(&dev).unwrap().unwrap().reauth_until, 0);
        let (status, v) = post("/api/v2/mobile/reauth", json!({"password": "correct horse battery"}).to_string(), None).await;
        assert_eq!(status, StatusCode::OK, "{v}");
        let until = v["reauth_until"].as_u64().unwrap();
        assert!(until > db::now_ms() && st.mobile.get(&dev).unwrap().unwrap().reauth_until == until);
        let (_, v) = post("/api/v2/mobile/hello", json!({"nonce": nonce}).to_string(), None).await;
        assert_eq!(v["reauth_until"].as_u64(), Some(until));
        let actor: String = st.db.lock().query_row("SELECT actor FROM audit WHERE event = 'reauth' ORDER BY rowid DESC LIMIT 1", [], |r| r.get(0)).unwrap();
        assert_eq!(actor, format!("device:{dev}"));
        // Five wrong passwords lock this address out, as at sign-in.
        for _ in 0..5 {
            post("/api/v2/mobile/reauth", json!({"password": "wrong horse battery"}).to_string(), None).await;
        }
        let (status, v) = post("/api/v2/mobile/reauth", json!({"password": "correct horse battery"}).to_string(), None).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::TOO_MANY_REQUESTS, Some("rate_limited")));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The 30 s re-check of an open socket, and the lease label.
    #[tokio::test]
    async fn a_mobile_socket_lives_while_its_device_does() {
        let (dir, st) = hub("socket");
        let key = MobileKey::generate();
        let dev = paired(&st, &key, db::now_ms());
        let mut h = HeaderMap::new();
        h.insert(header::AUTHORIZATION, HeaderValue::from_str(&signed_headers(&st, &key, &dev, "GET", "/api/v2/events", b"")).unwrap());
        let sid = session_id(&dev);
        assert_eq!(socket_still_valid(&st, &h, &sid), Some(true));
        assert!(crate::ws::still_valid(&st, &h, &sid, false) && crate::ws::still_valid(&st, &h, &sid, true));
        assert_eq!(socket_still_valid(&st, &h, &session_id("dv_other")), Some(false), "another device's socket id");
        assert_eq!(socket_still_valid(&st, &HeaderMap::new(), &sid), None, "not a mobile socket");
        assert_eq!((socket_device(&h).as_deref(), socket_device(&HeaderMap::new())), (Some(dev.as_str()), None));
        // The label is the one the guard set, never one the scheme does not vouch for.
        assert_eq!(label(&h), None);
        h.insert(LABEL_HEADER, HeaderValue::from_bytes("Küche · tablet".as_bytes()).unwrap());
        assert_eq!(crate::ws::client_label(&h, false), "Küche · tablet");
        let mut browser = HeaderMap::new();
        browser.insert(LABEL_HEADER, HeaderValue::from_static("Spoofed"));
        assert_ne!(crate::ws::client_label(&browser, false), "Spoofed");
        // Outside a verified request the scheme is a device credential like any other.
        assert!(crate::api::device_credential(&h));
        assert!(crate::api::session(&st, &h).is_err() && crate::api::change_guard(&st, &h).is_err());
        // What a socket asks on every message, and what wakes it: the toggle and a revocation.
        let woken = st.mobile.changes();
        assert!(!socket_cut(&st, Some(&dev)) && !socket_cut(&st, None) && !woken.has_changed().unwrap());
        st.hub.set_mobile_enabled(false);
        assert_eq!(socket_still_valid(&st, &h, &sid), Some(false), "phones turned off");
        assert!(socket_cut(&st, Some(&dev)) && !socket_cut(&st, None), "a browser's socket is never cut by it");
        st.hub.set_mobile_enabled(true);
        assert!(!socket_cut(&st, Some(&dev)));
        st.mobile.revoke(&dev, "owner", "owner", IP, db::now_ms()).unwrap();
        assert!(socket_cut(&st, Some(&dev)) && woken.has_changed().unwrap(), "cut and woken by the revocation");
        assert_eq!(socket_still_valid(&st, &h, &sid), Some(false), "revoked");
        assert!(!crate::ws::still_valid(&st, &h, &sid, true));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Review finding (S3): knowing a device id, or replaying a recorded request, must not lock a
    /// phone out, and a flood of refused requests must not grow the audit table.
    #[tokio::test]
    async fn a_flood_of_refused_requests_locks_nobody_out_and_is_audited_only_so_often() {
        let (dir, st) = hub("flood");
        owner_cookie(&st);
        let key = MobileKey::generate();
        let dev = paired(&st, &key, db::now_ms());
        let other = MobileKey::generate();
        let uri = "/api/v2/machines";
        let audited = |event: &str| st.db.lock().query_row("SELECT COUNT(*) FROM audit WHERE event = ?1", params![event], |r| r.get::<_, i64>(0)).unwrap();
        // More bad signatures for a known device than a burst, and unknown devices, from one address.
        for i in 0..(limits::MOBILE_REQS_BURST + 20) {
            let h = signed_headers(&st, &other, &dev, "GET", uri, b"");
            let (status, v) = call(&st, Method::GET, uri, &[("authorization", &h)], Body::empty()).await;
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::UNAUTHORIZED, Some("bad_signature")), "attempt {i}");
        }
        for _ in 0..10 {
            let h = signed_headers(&st, &other, &ids::new_id(IdKind::Device), "GET", uri, b"");
            assert_eq!(call(&st, Method::GET, uri, &[("authorization", &h)], Body::empty()).await.0, StatusCode::UNAUTHORIZED);
        }
        assert_eq!(audited("mobile_bad_signature") + audited("mobile_unknown_device"), limits::MOBILE_BAD_AUDIT_PER_IP_PER_10MIN as i64, "audited up to the cap, then refused without a row");
        // The device's own key is served at once: neither its budget nor its address is used up.
        let once = signed_headers(&st, &key, &dev, "GET", uri, b"");
        assert_eq!(call(&st, Method::GET, uri, &[("authorization", &once)], Body::empty()).await.0, StatusCode::OK);
        // A recorded request replayed over and over is refused each time and costs the device nothing.
        for _ in 0..(limits::MOBILE_REQS_BURST + 20) {
            let (status, v) = call(&st, Method::GET, uri, &[("authorization", &once)], Body::empty()).await;
            assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("nonce_seen")));
        }
        for i in 0..(limits::MOBILE_REQS_BURST - 1) {
            let h = signed_headers(&st, &key, &dev, "GET", uri, b"");
            assert_eq!(call(&st, Method::GET, uri, &[("authorization", &h)], Body::empty()).await.0, StatusCode::OK, "the whole burst is still there: {i}");
        }
        // The audit cap is per address and overall, for ten minutes.
        let now = db::now_ms();
        assert!(!st.mobile.audit_refusal(Some("127.0.0.1".parse().unwrap()), now) && st.mobile.audit_refusal(Some("198.51.100.9".parse().unwrap()), now));
        assert!(st.mobile.audit_refusal(Some("127.0.0.1".parse().unwrap()), now + TEN_MIN_MS + 1));
        let fresh = Mobile::new(st.db.clone(), st.notices.clone());
        let granted = (0..1000u32).filter(|i| fresh.audit_refusal(Some(IpAddr::from([10, 0, (i >> 8) as u8, *i as u8])), now)).count();
        assert_eq!(granted, limits::MOBILE_BAD_AUDIT_PER_10MIN as usize, "many addresses share one overall cap");
        // Sign-in is a different table: nothing above counted against it.
        assert!(!st.auth.rate_limited("127.0.0.1".parse().unwrap()));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// The owner's side over the router: the toggle, the window, approve, rename and revoke.
    #[tokio::test]
    async fn the_owner_turns_phones_on_pairs_one_and_revokes_it() {
        let dir = crate::db::tests::temp("mobile-owner");
        let st = crate::State::for_tests_with(&dir, false, |c| c.hub_mobile = true);
        st.hub.set_mobile_enabled(false);
        let t = std::fs::read_to_string(st.auth.ensure_setup_token().unwrap().unwrap()).unwrap();
        st.auth.setup(t.trim(), "owner", "correct horse battery").unwrap();
        let (token, s) = st.auth.login("owner", "correct horse battery", "127.0.0.1".parse().unwrap(), "test").unwrap().unwrap();
        st.auth.reauth(&s.id, "correct horse battery", "127.0.0.1".parse().unwrap()).unwrap().unwrap();
        let cookie = format!("{}={token}", st.cfg.cookie_name());
        let h = [("origin", "http://127.0.0.1:8787"), ("cookie", cookie.as_str()), ("x-csrf-token", s.csrf.as_str()), ("content-type", "application/json")];
        let (status, v) = call(&st, Method::GET, "/api/v2/hub", &[], Body::empty()).await;
        assert_eq!((status, v["mobile_enabled"].as_bool()), (StatusCode::OK, Some(false)));
        assert!(v["protocols"].as_array().unwrap().iter().any(|p| p == "rea-mobile.v1"));
        // Neither desktops nor phones are on: no window.
        let (status, v) = call(&st, Method::POST, "/api/v2/pairing/windows", &h, Body::empty()).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::CONFLICT, Some("connectors_disabled")));
        let (status, v) = call(&st, Method::PUT, "/api/v2/settings/ecosystem", &h, Body::from(r#"{"mobile_enabled":true}"#)).await;
        assert_eq!((status, v["mobile_active"].as_bool(), v["connectors_active"].as_bool()), (StatusCode::OK, Some(true), Some(false)), "{v}");
        let (status, w) = call(&st, Method::POST, "/api/v2/pairing/windows", &h, Body::empty()).await;
        assert_eq!(status, StatusCode::CREATED, "{w}");
        // The desktop request route stays closed (desktop connections are off); the mobile one is open.
        let (status, _) = call(&st, Method::POST, "/api/v2/pairing/requests", &[], Body::from("{}")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        let key = MobileKey::generate();
        let req = pair_request(&st, &key, w["code"].as_str().unwrap(), db::now_ms());
        let (status, v) = call(&st, Method::POST, "/api/v2/mobile/pairing/requests", &[("cookie", "rea_session=x")], Body::from(serde_json::to_string(&req).unwrap())).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("cookie_refused")));
        let (status, v) = call(&st, Method::POST, "/api/v2/mobile/pairing/requests", &[], Body::from(vec![b'x'; limits::PAIRING_BODY_MAX + 1])).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::PAYLOAD_TOO_LARGE, Some("too_large")));
        let (status, created) = call(&st, Method::POST, "/api/v2/mobile/pairing/requests", &[("content-type", "application/json")], Body::from(serde_json::to_string(&req).unwrap())).await;
        assert_eq!(status, StatusCode::CREATED, "{created}");
        let id = created["request_id"].as_str().unwrap().to_owned();
        let (_, pending) = call(&st, Method::GET, "/api/v2/pairing/requests", &h, Body::empty()).await;
        assert_eq!((pending["requests"][0]["kind"].as_str(), pending["requests"][0]["model"].as_str()), (Some("mobile"), Some("SM-X205")));
        let (status, a) = call(&st, Method::POST, &format!("/api/v2/pairing/requests/{id}/approve"), &h, Body::from(r#"{"fingerprint_confirmed":true}"#)).await;
        assert_eq!(status, StatusCode::OK, "{a}");
        let dev = a["device_id"].as_str().unwrap().to_owned();
        let poll = MobilePairPoll::signed(&key, &st.hub.id, &id, db::now_ms());
        let (status, v) = call(&st, Method::POST, &format!("/api/v2/mobile/pairing/requests/{id}/poll"), &[], Body::from(serde_json::to_string(&poll).unwrap())).await;
        assert_eq!((status, v["state"].as_str(), v["device_id"].as_str()), (StatusCode::OK, Some("approved"), Some(dev.as_str())), "{v}");
        // The desktop poll route answers 404 for it (desktop connections are off anyway).
        let (status, _) = call(&st, Method::POST, &format!("/api/v2/pairing/requests/{id}/poll"), &[], Body::from("{}")).await;
        assert_eq!(status, StatusCode::NOT_FOUND);
        // Rename and revoke through the owner's device routes.
        let (status, v) = call(&st, Method::PATCH, &format!("/api/v2/devices/{dev}"), &h, Body::from(r#"{"name":"Kitchen","base_rev":1}"#)).await;
        assert_eq!((status, v["name"].as_str(), v["kind"].as_str(), v["rev"].as_u64()), (StatusCode::OK, Some("Kitchen"), Some("mobile"), Some(2)), "{v}");
        let auth_h = signed_headers(&st, &key, &dev, "GET", "/api/v2/machines", b"");
        assert_eq!(call(&st, Method::GET, "/api/v2/machines", &[("authorization", &auth_h)], Body::empty()).await.0, StatusCode::OK);
        let (status, v) = call(&st, Method::POST, &format!("/api/v2/devices/{dev}/revoke"), &h, Body::empty()).await;
        assert_eq!((status, v["revoked"].as_bool(), v["already"].as_bool()), (StatusCode::OK, Some(true), Some(false)));
        let auth_h = signed_headers(&st, &key, &dev, "GET", "/api/v2/machines", b"");
        let (status, v) = call(&st, Method::GET, "/api/v2/machines", &[("authorization", &auth_h)], Body::empty()).await;
        assert_eq!((status, v["error"]["code"].as_str()), (StatusCode::FORBIDDEN, Some("revoked")));
        // Forget this Hub over the device route (already revoked: idempotent).
        let body = serde_json::to_string(&MobileSelfRevoke::signed(&key, &st.hub.id, &dev, db::now_ms())).unwrap();
        let (status, v) = call(&st, Method::POST, "/api/v2/mobile/self/revoke", &[], Body::from(body)).await;
        assert_eq!((status, v["already"].as_bool()), (StatusCode::OK, Some(true)), "{v}");
        // Turning phones off closes an open window.
        let (status, _) = call(&st, Method::POST, "/api/v2/pairing/windows", &h, Body::empty()).await;
        assert_eq!(status, StatusCode::CREATED);
        let (status, v) = call(&st, Method::PUT, "/api/v2/settings/ecosystem", &h, Body::from(r#"{"mobile_enabled":false}"#)).await;
        assert_eq!((status, v["mobile_active"].as_bool()), (StatusCode::OK, Some(false)));
        assert!(st.pairing.current(db::now_ms()).unwrap().is_none());
        let on: i64 = st.db.lock().query_row("SELECT mobile_enabled FROM hub", [], |r| r.get(0)).unwrap();
        assert_eq!(on, 0, "the toggle is stored");
        let _ = std::fs::remove_dir_all(dir);
    }
}
