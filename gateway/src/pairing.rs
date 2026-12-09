//! Device pairing (M08, contract pairing_flow steps 1-5; DEVICE-PAIRING.md; threats TM-04, TM-05).
//!
//! - The owner opens a 10-minute window (step-up); the Hub shows a single-use 10-character code
//!   and stores only SHA-256 of its normalized form. Opening a window closes any older one.
//! - A desktop sends a request signed with its new key and carrying the code. The request route
//!   exists only while connectors are enabled and a window is open (404 otherwise); it is rate
//!   limited (5 per 10 min per client address, 10 per hour overall); 5 wrong codes close the
//!   window; nonces are single use; timestamps must be within 120 s.
//! - The owner approves (fingerprint confirmed, step-up) or denies. Approving creates the device,
//!   creates or links its machine, and consumes the window (one device per window).
//! - The connector collects the result with device-signed polls whose `ts` must increase, at
//!   most one per second per request (`429`). A lost `approved` answer can be collected again:
//!   a poll signed by the request's key for a `claimed` request whose device is still live with
//!   that key gets the same `approved` answer (proposed contract amendment; the state stays
//!   `claimed`).
//!
//! All decisions take `now` (Unix ms) as an argument so tests can move the clock.

use crate::db::{self, Audit, Db};
use crate::devices::Notice;
use anyhow::Result;
use axum::http::StatusCode;
use rea_protocol::ids::{self, IdKind};
use rea_protocol::auth::{AuthError, KeyPair};
use rea_protocol::wire_connector::{KeyStore, Os};
use rea_protocol::wire_pairing::{DeviceKind, PairCreated, PairPoll, PairRequest, PollAnswer};
use rea_protocol::{limits, sanitize};
use rusqlite::{Connection, OptionalExtension, TransactionBehavior, params};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::{Arc, Mutex};
use tokio::sync::broadcast;

const TEN_MIN_MS: u64 = 600_000;
const HOUR_MS: u64 = 3_600_000;
/// Polls of one request closer together than this answer `429` (the connector polls every 3 s,
/// `limits::PAIRING_POLL_MS`). Review finding: polls were unlimited and each replay was audited.
pub const POLL_MIN_INTERVAL_MS: u64 = 1_000;

#[derive(Debug)]
pub enum PairError {
    /// No such route (connectors off, no open window) or no such request.
    NotFound,
    RateLimited,
    Invalid(String),
    Stale,
    BadSignature,
    BadCode,
    NonceSeen,
    KeyInUse,
    /// The request is no longer pending (its state).
    NotPending(String),
    Expired,
    IdentityConflict,
    FingerprintNotConfirmed,
    /// A poll whose `ts` is not newer than the last accepted one.
    Replayed,
    /// A poll less than POLL_MIN_INTERVAL_MS after the previous one of the same request.
    PollTooSoon,
    Internal(anyhow::Error),
}

impl From<anyhow::Error> for PairError {
    fn from(e: anyhow::Error) -> Self {
        PairError::Internal(e)
    }
}

impl From<rusqlite::Error> for PairError {
    fn from(e: rusqlite::Error) -> Self {
        PairError::Internal(e.into())
    }
}

impl PairError {
    pub fn status(&self) -> StatusCode {
        match self {
            PairError::NotFound => StatusCode::NOT_FOUND,
            PairError::RateLimited | PairError::PollTooSoon => StatusCode::TOO_MANY_REQUESTS,
            PairError::Invalid(_) => StatusCode::BAD_REQUEST,
            PairError::Stale | PairError::BadSignature => StatusCode::UNAUTHORIZED,
            PairError::BadCode => StatusCode::FORBIDDEN,
            PairError::NonceSeen | PairError::KeyInUse | PairError::NotPending(_) | PairError::IdentityConflict | PairError::Replayed => StatusCode::CONFLICT,
            PairError::Expired => StatusCode::GONE,
            PairError::FingerprintNotConfirmed => StatusCode::UNPROCESSABLE_ENTITY,
            PairError::Internal(_) => StatusCode::INTERNAL_SERVER_ERROR,
        }
    }

    pub fn code(&self) -> &'static str {
        match self {
            PairError::NotFound => "not_found",
            PairError::RateLimited | PairError::PollTooSoon => "rate_limited",
            PairError::Invalid(_) => "invalid",
            PairError::Stale => "stale_timestamp",
            PairError::BadSignature => "bad_signature",
            PairError::BadCode => "bad_code",
            PairError::NonceSeen => "nonce_seen",
            PairError::KeyInUse => "key_in_use",
            PairError::NotPending(_) => "not_pending",
            PairError::Expired => "expired",
            PairError::IdentityConflict => "identity_conflict",
            PairError::FingerprintNotConfirmed => "fingerprint_not_confirmed",
            PairError::Replayed => "replayed",
            PairError::Internal(_) => "internal",
        }
    }

    pub fn message(&self) -> String {
        match self {
            PairError::NotFound => "Not found".into(),
            PairError::RateLimited => "Too many pairing requests; wait and try again".into(),
            PairError::Invalid(m) => m.clone(),
            PairError::Stale => "The request's time is more than 120 s from the Hub's: check the computer's clock".into(),
            PairError::BadSignature => "The signature does not verify".into(),
            PairError::BadCode => "Wrong pairing code".into(),
            PairError::NonceSeen => "This request was already received".into(),
            PairError::KeyInUse => "This key already belongs to a paired device".into(),
            PairError::NotPending(s) => format!("The request is {s}, not pending"),
            PairError::Expired => "The request expired; pair again".into(),
            PairError::IdentityConflict => "This computer's core is already registered to another paired device".into(),
            PairError::FingerprintNotConfirmed => "Confirm that the fingerprint matches the one shown on the computer".into(),
            PairError::Replayed => "This poll was already received".into(),
            PairError::PollTooSoon => "Polled again too soon; poll every 3 seconds".into(),
            PairError::Internal(_) => "Something went wrong on the Hub".into(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct WindowRow {
    pub id: String,
    pub code_hash: String,
    pub created: u64,
    pub expires: u64,
    pub failures: u32,
    pub closed: Option<u64>,
}

/// `POST /api/v2/pairing/windows`: the code is shown once and never stored.
#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct OpenedWindow {
    pub window_id: String,
    pub code: String,
    pub expires_at: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, serde::Serialize)]
pub struct Approved {
    pub request_id: String,
    pub state: &'static str,
    pub device_id: String,
    /// Empty for a mobile device (it has no machine).
    #[serde(skip_serializing_if = "String::is_empty")]
    pub machine_id: String,
}

#[derive(Default)]
struct Limits {
    per_ip: HashMap<IpAddr, Vec<u64>>,
    global: Vec<u64>,
}

/// What the Hub remembers of one request's polls (in memory: a restart resets it).
#[derive(Clone, Copy, Debug, Default)]
struct PollSeen {
    /// The newest accepted `ts` (a poll must be newer: replays are refused).
    ts: Option<u64>,
    /// Hub time of the last poll that was not refused as too soon.
    at: u64,
    /// A `pairing_replay` audit row was written for this request (at most one).
    replay_audited: bool,
}

pub struct Pairing {
    pub(crate) db: Arc<Db>,
    limits: Mutex<Limits>,
    last_poll: Mutex<HashMap<String, PollSeen>>,
    notices: broadcast::Sender<Notice>,
}

pub(crate) fn window_row(db: &Connection, sql_where: &str, p: impl rusqlite::Params) -> Result<Option<WindowRow>> {
    Ok(db
        .query_row(&format!("SELECT id, code_hash, created, expires, failures, closed FROM pairing_windows WHERE {sql_where}"), p, |r| {
            Ok(WindowRow {
                id: r.get(0)?,
                code_hash: r.get(1)?,
                created: r.get::<_, i64>(2)? as u64,
                expires: r.get::<_, i64>(3)? as u64,
                failures: r.get::<_, i64>(4)? as u32,
                closed: r.get::<_, Option<i64>>(5)?.map(|v| v as u64),
            })
        })
        .optional()?)
}

/// The open window: not closed and not expired.
pub fn current_window(db: &Connection, now: u64) -> Result<Option<WindowRow>> {
    window_row(db, "closed IS NULL AND expires > ?1 ORDER BY created DESC LIMIT 1", params![now as i64])
}

/// The newest window that is not closed, even if expired: its pending requests live 10 minutes
/// from their own creation, so they can outlive it (the owner still sees and decides them).
fn newest_unclosed_window(db: &Connection) -> Result<Option<WindowRow>> {
    window_row(db, "closed IS NULL ORDER BY created DESC LIMIT 1", [])
}

/// Closes every open window and denies their pending requests (`window_closed`).
pub(crate) fn close_open_windows(db: &Connection, now: u64) -> Result<usize> {
    db.execute(
        "UPDATE pairing_requests SET state = 'denied', deny_reason = 'window_closed' WHERE state = 'pending' AND window_id IN (SELECT id FROM pairing_windows WHERE closed IS NULL)",
        [],
    )?;
    Ok(db.execute("UPDATE pairing_windows SET closed = ?1 WHERE closed IS NULL", params![now as i64])?)
}

/// Pending requests past their expiry become `expired`.
pub(crate) fn expire_requests(db: &Connection, now: u64) -> Result<()> {
    db.execute("UPDATE pairing_requests SET state = 'expired' WHERE state = 'pending' AND expires <= ?1", params![now as i64])?;
    Ok(())
}

pub(crate) struct RequestRow {
    pub(crate) id: String,
    pub(crate) window_id: String,
    pub(crate) pubkey: Vec<u8>,
    pub(crate) pubkey_fpr: String,
    pub(crate) name: String,
    /// `desktop`, `server`, or `mobile` (M10: a phone, tablet or watch; see mobile.rs).
    pub(crate) kind: String,
    pub(crate) os: String,
    pub(crate) arch: String,
    pub(crate) app_version: String,
    pub(crate) connector_version: String,
    pub(crate) key_store: String,
    pub(crate) core_id: String,
    pub(crate) core_name: String,
    pub(crate) core_version: String,
    pub(crate) source_ip: String,
    pub(crate) created: u64,
    pub(crate) expires: u64,
    pub(crate) state: String,
    pub(crate) deny_reason: Option<String>,
    pub(crate) device_id: Option<String>,
    pub(crate) machine_id: Option<String>,
    /// A mobile request's `{form, os_version, model}` (JSON), else NULL.
    pub(crate) mobile: Option<String>,
    /// The mobile device an approval created.
    pub(crate) mobile_device_id: Option<String>,
}

/// The kind of a phone's, tablet's or watch's pairing request.
pub(crate) const MOBILE_KIND: &str = "mobile";

const REQUEST_COLUMNS: &str = "id, window_id, pubkey, pubkey_fpr, name, kind, os, arch, app_version, connector_version, key_store, core_id, core_name, core_version, source_ip, created, expires, state, deny_reason, device_id, machine_id, mobile, mobile_device_id";

fn request_rows(db: &Connection, sql_where: &str, p: impl rusqlite::Params) -> Result<Vec<RequestRow>> {
    let mut q = db.prepare(&format!("SELECT {REQUEST_COLUMNS} FROM pairing_requests WHERE {sql_where}"))?;
    let rows = q.query_map(p, |r| {
        Ok(RequestRow {
            id: r.get(0)?,
            window_id: r.get(1)?,
            pubkey: r.get(2)?,
            pubkey_fpr: r.get(3)?,
            name: r.get(4)?,
            kind: r.get(5)?,
            os: r.get(6)?,
            arch: r.get(7)?,
            app_version: r.get(8)?,
            connector_version: r.get(9)?,
            key_store: r.get(10)?,
            core_id: r.get(11)?,
            core_name: r.get(12)?,
            core_version: r.get(13)?,
            source_ip: r.get(14)?,
            created: r.get::<_, i64>(15)? as u64,
            expires: r.get::<_, i64>(16)? as u64,
            state: r.get(17)?,
            deny_reason: r.get(18)?,
            device_id: r.get(19)?,
            machine_id: r.get(20)?,
            mobile: r.get(21)?,
            mobile_device_id: r.get(22)?,
        })
    })?;
    Ok(rows.collect::<rusqlite::Result<_>>()?)
}

pub(crate) fn request_row(db: &Connection, id: &str) -> Result<Option<RequestRow>> {
    Ok(request_rows(db, "id = ?1", params![id])?.into_iter().next())
}

fn kind_name(k: DeviceKind) -> &'static str {
    match k {
        DeviceKind::Desktop => "desktop",
        DeviceKind::Server => "server",
        // Refused by PairRequest::check: a phone or tablet pairs on its own route (mobile.rs).
        DeviceKind::Mobile => "mobile",
    }
}

pub(crate) fn auth_err(e: AuthError) -> PairError {
    if e == AuthError::Stale { PairError::Stale } else { PairError::BadSignature }
}

fn os_name(os: Os) -> &'static str {
    match os {
        Os::Linux => "linux",
        Os::Windows => "windows",
    }
}

/// The `devices.key_store` CHECK values.
fn key_store_name(k: KeyStore) -> &'static str {
    match k {
        KeyStore::Credman => "credman",
        KeyStore::SecretService => "secret-service",
        KeyStore::File => "file",
    }
}

/// The owner acts on a pending request only. An expired one (already marked, or past its time
/// now: it is marked here, and the mark stays even though the owner's action fails) answers
/// `410 expired` however the owner reaches it; any other state `409 not_pending` with that state.
fn expired_or_not_pending(db: &Connection, r: &RequestRow, now: u64) -> Result<(), PairError> {
    if r.state == "expired" {
        return Err(PairError::Expired);
    }
    if r.state == "pending" && r.expires <= now {
        db.execute("UPDATE pairing_requests SET state = 'expired' WHERE id = ?1 AND state = 'pending'", params![r.id])?;
        return Err(PairError::Expired);
    }
    if r.state != "pending" {
        return Err(PairError::NotPending(r.state.clone()));
    }
    Ok(())
}

/// Whether a key already belongs to a paired device: a desktop's current or previous key, or a
/// mobile device's key (M10; the two key types have different lengths, so each can only match
/// its own table).
pub(crate) fn key_is_a_device_key(db: &Connection, pubkey: &[u8]) -> Result<bool> {
    let n: i64 = db.query_row(
        "SELECT (SELECT COUNT(*) FROM devices WHERE pubkey = ?1 OR prev_pubkey = ?1) + (SELECT COUNT(*) FROM mobile_devices WHERE pubkey = ?1)",
        params![pubkey],
        |r| r.get(0),
    )?;
    Ok(n > 0)
}

/// A wrong pairing code: counted on the window and audited; the fifth closes the window (and
/// denies its pending requests). True when it closed.
pub(crate) fn count_wrong_code(tx: &Connection, window: &WindowRow, ip: &str, now: u64) -> Result<bool> {
    let failures = window.failures + 1;
    tx.execute("UPDATE pairing_windows SET failures = ?1 WHERE id = ?2", params![failures as i64, window.id])?;
    db::audit(tx, &Audit { event: "pairing_bad_code", detail: &format!("{} failure {failures}", window.id), actor: "system", machine_id: None, ip })?;
    let closed = failures >= limits::PAIRING_MAX_FAILURES;
    if closed {
        close_open_windows(tx, now)?;
        db::audit(tx, &Audit { event: "pairing_window_closed", detail: &format!("{} {failures} wrong codes", window.id), actor: "system", machine_id: None, ip })?;
    }
    Ok(closed)
}

/// Where a core id is bound already: the machine that holds it now, else the machine its
/// history names (both not deleted).
fn machine_for_core(db: &Connection, core_id: &str) -> Result<Option<(String, String, Option<String>)>> {
    let now = db
        .query_row("SELECT id, route, owner_device FROM machines WHERE core_id = ?1 AND deleted IS NULL", params![core_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)))
        .optional()?;
    if now.is_some() {
        return Ok(now);
    }
    Ok(db
        .query_row(
            "SELECT m.id, m.route, m.owner_device FROM machine_cores c JOIN machines m ON m.id = c.machine_id WHERE c.core_id = ?1 AND m.deleted IS NULL",
            params![core_id],
            |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?)),
        )
        .optional()?)
}

impl Pairing {
    pub fn new(db: Arc<Db>, notices: broadcast::Sender<Notice>) -> Pairing {
        Pairing { db, limits: Mutex::new(Limits::default()), last_poll: Mutex::new(HashMap::new()), notices }
    }

    pub(crate) fn notify(&self, n: Notice) {
        let _ = self.notices.send(n);
    }

    pub fn current(&self, now: u64) -> Result<Option<WindowRow>> {
        current_window(&self.db.lock(), now)
    }

    /// `POST /api/v2/pairing/windows` (owner, step-up): closes any older window, returns the
    /// code once.
    pub fn open_window(&self, session_id: &str, ip: &str, now: u64) -> Result<OpenedWindow> {
        let code = ids::new_pairing_code();
        let normalized = ids::normalize_pairing_code(&code).expect("generated codes normalize");
        let id = ids::new_id(IdKind::PairingWindow);
        let expires = now + limits::PAIRING_WINDOW_MS;
        let mut db = self.db.lock();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        close_open_windows(&tx, now)?;
        tx.execute(
            "INSERT INTO pairing_windows (id, code_hash, created, expires, failures, closed, opened_by_session) VALUES (?1, ?2, ?3, ?4, 0, NULL, ?5)",
            params![id, ids::pairing_code_hash(&normalized), now as i64, expires as i64, session_id],
        )?;
        db::audit(&tx, &Audit { event: "pairing_window_opened", detail: &id, actor: "owner", machine_id: None, ip })?;
        tx.commit()?;
        drop(db);
        self.notify(Notice::Pairing);
        Ok(OpenedWindow { window_id: id, code, expires_at: expires })
    }

    /// `DELETE /api/v2/pairing/windows/current` (`why` = `owner`), and the owner turning desktop
    /// connections off (`connectors_off`): an open window and its pending requests end.
    pub fn close_window(&self, why: &str, ip: &str, now: u64) -> Result<bool> {
        let mut db = self.db.lock();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let n = close_open_windows(&tx, now)?;
        if n > 0 {
            db::audit(&tx, &Audit { event: "pairing_window_closed", detail: why, actor: "owner", machine_id: None, ip })?;
        }
        tx.commit()?;
        drop(db);
        if n > 0 {
            self.notify(Notice::Pairing);
        }
        Ok(n > 0)
    }

    /// Counts one request attempt; false (and nothing counted) when over a limit.
    pub(crate) fn admit(&self, ip: IpAddr, now: u64) -> bool {
        // One IPv6 client holds a /64: count it as one address.
        let ip = crate::proxy::rate_key(ip);
        let mut l = self.limits.lock().unwrap_or_else(|p| p.into_inner());
        l.global.retain(|t| *t + HOUR_MS > now);
        if l.per_ip.len() > 10_000 {
            l.per_ip.retain(|_, v| v.iter().any(|t| *t + TEN_MIN_MS > now));
        }
        let mine = l.per_ip.entry(ip).or_default();
        mine.retain(|t| *t + TEN_MIN_MS > now);
        if mine.len() >= limits::PAIRING_PER_IP_PER_10MIN as usize || l.global.len() >= limits::PAIRING_GLOBAL_PER_HOUR as usize {
            return false;
        }
        l.per_ip.entry(ip).or_default().push(now);
        l.global.push(now);
        true
    }

    /// `POST /api/v2/pairing/requests` (public; the caller has checked that connectors are on,
    /// the body size and that no browser cookie or Origin came with it).
    pub fn submit(&self, hub_id: &str, hub_pubkey: &str, req: &PairRequest, ip: IpAddr, now: u64) -> Result<PairCreated, PairError> {
        let ip_s = ip.to_string();
        // The route exists only while a window is open.
        let window = self.current(now)?.ok_or(PairError::NotFound)?;
        if !self.admit(ip, now) {
            return Err(PairError::RateLimited);
        }
        req.check().map_err(PairError::Invalid)?;
        let normalized = ids::normalize_pairing_code(&req.code).ok_or_else(|| PairError::Invalid("code".into()))?;
        // check() validated every part of the signed string (no field holds a '\n'); then the
        // signature by the request's own key for this Hub, and the 120 s window.
        req.verify(hub_id, now).map_err(auth_err)?;
        let pubkey: [u8; 32] = ids::b64u_decode_len(&req.pubkey).ok_or_else(|| PairError::Invalid("pubkey".into()))?;
        let mut db = self.db.lock();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        // Re-read under the write lock: the window may have closed meanwhile.
        let window = window_row(&tx, "id = ?1 AND closed IS NULL AND expires > ?2", params![window.id, now as i64])?.ok_or(PairError::NotFound)?;
        if !crate::auth::same(&ids::pairing_code_hash(&normalized), &window.code_hash) {
            let closed = count_wrong_code(&tx, &window, &ip_s, now)?;
            tx.commit()?;
            drop(db);
            if closed {
                self.notify(Notice::Pairing);
            }
            return Err(PairError::BadCode);
        }
        let seen: i64 = tx.query_row("SELECT COUNT(*) FROM pairing_requests WHERE nonce = ?1", params![req.nonce], |r| r.get(0))?;
        if seen > 0 {
            db::audit(&tx, &Audit { event: "pairing_replay", detail: &window.id, actor: "system", machine_id: None, ip: &ip_s })?;
            tx.commit()?;
            return Err(PairError::NonceSeen);
        }
        if key_is_a_device_key(&tx, &pubkey)? {
            return Err(PairError::KeyInUse);
        }
        let id = ids::new_id(IdKind::PairingRequest);
        let fpr = ids::fingerprint(&pubkey);
        let expires = now + limits::PAIRING_REQUEST_MS;
        tx.execute(
            "INSERT INTO pairing_requests (id, window_id, pubkey, pubkey_fpr, nonce, name, kind, os, arch, app_version, connector_version, key_store,
                                           core_id, core_name, core_version, source_ip, created, expires, state)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, 'pending')",
            params![
                id,
                window.id,
                pubkey.to_vec(),
                fpr,
                req.nonce,
                req.name.trim(),
                kind_name(req.kind),
                os_name(req.os),
                req.arch,
                req.app_version,
                req.connector_version,
                key_store_name(req.key_store),
                req.core.id,
                sanitize::name(&req.core.name),
                req.core.version,
                ip_s,
                now as i64,
                expires as i64,
            ],
        )?;
        db::audit(&tx, &Audit { event: "pairing_requested", detail: &format!("{id} {fpr}"), actor: "system", machine_id: None, ip: &ip_s })?;
        tx.commit()?;
        drop(db);
        self.notify(Notice::Pairing);
        Ok(PairCreated { request_id: id, fingerprint: fpr, expires_at: expires, hub_id: hub_id.to_owned(), hub_pubkey: hub_pubkey.to_owned() })
    }

    /// `GET /api/v2/pairing/requests`: the open window and its pending requests, with what the
    /// owner compares before approving. After the window's 10 minutes, its requests still pending
    /// (each lives 10 minutes from its own creation, and the device keeps waiting) stay listed
    /// with `window.open: false` and `window_expired: true` until they expire or are decided, so
    /// the owner never loses sight of a request the device is still waiting on.
    ///
    /// Read-only (open item #2): the sync snapshot calls it, so it never writes. A request past
    /// its expiry is simply not listed; it is marked `expired` by the next approve, deny or poll
    /// of it (and by [`Pairing::expire_due`]).
    pub fn pending(&self, now: u64) -> Result<Value> {
        let db = self.db.lock();
        let none = json!({"window": null, "window_expired": false, "requests": []});
        let (w, open) = match current_window(&db, now)? {
            Some(w) => (w, true),
            None => match newest_unclosed_window(&db)? {
                Some(w) => (w, false),
                None => return Ok(none),
            },
        };
        let rows = request_rows(&db, "window_id = ?1 AND state = 'pending' AND expires > ?2 ORDER BY created", params![w.id, now as i64])?;
        if !open && rows.is_empty() {
            return Ok(none);
        }
        let requests: Vec<Value> = rows
            .iter()
            .map(|r| {
                let mut v = json!({"request_id": r.id, "name": r.name, "kind": r.kind, "os": r.os, "arch": r.arch, "app_version": r.app_version,
                       "connector_version": r.connector_version, "key_store": r.key_store, "core_id": r.core_id, "core_id_short": &r.core_id[..8.min(r.core_id.len())],
                       "core_name": r.core_name, "core_version": r.core_version, "source_ip": r.source_ip, "created": r.created,
                       "age_ms": now.saturating_sub(r.created), "expires_at": r.expires, "fingerprint": r.pubkey_fpr, "state": r.state});
                // M10: a phone, tablet or watch says what it is instead of naming a core.
                if let Some(Value::Object(m)) = r.mobile.as_deref().and_then(|m| serde_json::from_str(m).ok()) {
                    for key in ["form", "os_version", "model"] {
                        if let Some(Value::String(s)) = m.get(key) {
                            v[key] = json!(s);
                        }
                    }
                }
                v
            })
            .collect();
        Ok(json!({"window": {"window_id": w.id, "expires_at": w.expires, "failures": w.failures, "open": open}, "window_expired": !open, "requests": requests}))
    }

    /// Marks pending requests past their expiry `expired` (the write [`Pairing::pending`] no
    /// longer makes); true when any changed.
    pub fn expire_due(&self, now: u64) -> Result<bool> {
        let n = self.db.lock().execute("UPDATE pairing_requests SET state = 'expired' WHERE state = 'pending' AND expires <= ?1", params![now as i64])?;
        Ok(n > 0)
    }

    /// `POST /api/v2/pairing/requests/{id}/approve` (owner, step-up, fingerprint confirmed):
    /// one transaction creates the device, creates or links its machine and `machine_cores`,
    /// and consumes the window.
    #[allow(clippy::too_many_arguments)]
    pub fn approve(&self, request_id: &str, session_id: &str, fingerprint_confirmed: bool, name: Option<&str>, mobile_active: bool, ip: &str, now: u64) -> Result<Approved, PairError> {
        if !fingerprint_confirmed {
            return Err(PairError::FingerprintNotConfirmed);
        }
        if !ids::is_id(IdKind::PairingRequest, request_id) {
            return Err(PairError::NotFound);
        }
        let name = match name.map(str::trim).filter(|n| !n.is_empty()) {
            Some(n) if n.chars().count() > limits::DEVICE_NAME_MAX_CHARS || sanitize::has_controls(n) => {
                return Err(PairError::Invalid("a device name is 1 to 64 printable characters".into()));
            }
            other => other.map(str::to_owned),
        };
        let mut db = self.db.lock();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let r = request_row(&tx, request_id)?.ok_or(PairError::NotFound)?;
        if let Err(e) = expired_or_not_pending(&tx, &r, now) {
            // Keeps an `expired` mark (nothing else was written).
            tx.commit()?;
            return Err(e);
        }
        let w = window_row(&tx, "id = ?1", params![r.window_id])?.ok_or(PairError::NotFound)?;
        if w.closed.is_some() {
            return Err(PairError::NotPending("window_closed".into()));
        }
        // M10 (ADR-21): a phone, tablet or watch becomes a mobile device. It has no core and no
        // machine; the window's one-device rule is the same.
        if r.kind == MOBILE_KIND {
            // Phones and tablets were turned off after the request arrived: nothing is created.
            if !mobile_active {
                return Err(PairError::NotFound);
            }
            if key_is_a_device_key(&tx, &r.pubkey)? {
                tx.execute("UPDATE pairing_requests SET state = 'denied', deny_reason = 'key_in_use' WHERE id = ?1", params![r.id])?;
                tx.commit()?;
                return Err(PairError::KeyInUse);
            }
            let name = name.unwrap_or_else(|| r.name.clone());
            let device_id = crate::mobile::insert_approved(&tx, &r, &name, session_id, now)?;
            tx.execute("UPDATE pairing_requests SET state = 'approved', mobile_device_id = ?1 WHERE id = ?2", params![device_id, r.id])?;
            tx.execute("UPDATE pairing_requests SET state = 'denied', deny_reason = 'window_closed' WHERE window_id = ?1 AND state = 'pending'", params![w.id])?;
            tx.execute("UPDATE pairing_windows SET closed = ?1 WHERE id = ?2", params![now as i64, w.id])?;
            db::audit(&tx, &Audit { event: "pairing_approved", detail: &format!("{} {device_id} mobile", r.id), actor: "owner", machine_id: None, ip })?;
            tx.commit()?;
            drop(db);
            self.notify(Notice::Pairing);
            self.notify(Notice::Device(device_id.clone()));
            return Ok(Approved { request_id: r.id, state: "approved", device_id, machine_id: String::new() });
        }
        // A core id belongs to the first live device that registered it (TM-08). Live as in
        // devices::check_live: not revoked and not expired. A device whose 90-day credential
        // expired never connects again, so its computer may pair again ("Pair again", step 9):
        // the expired device is revoked (`replaced`) in this transaction and the machine moves
        // to the new device, so the old key can never come back.
        let mut replaced: Option<String> = None;
        let linked = match machine_for_core(&tx, &r.core_id)? {
            None => None,
            Some((mid, route, owner)) => {
                let owner_state = match &owner {
                    Some(dv) => crate::devices::get(&tx, dv)?.map(|d| (crate::devices::check_live(&d, now).is_ok(), d.revoked.is_none())),
                    None => None,
                };
                let owner_live = owner_state.is_some_and(|(live, _)| live);
                if owner_live || route != "connector" {
                    tx.execute("UPDATE pairing_requests SET state = 'denied', deny_reason = 'identity_conflict' WHERE id = ?1", params![r.id])?;
                    db::audit(&tx, &Audit { event: "pairing_denied", detail: &format!("{} identity_conflict", r.id), actor: "owner", machine_id: Some(&mid), ip })?;
                    tx.commit()?;
                    drop(db);
                    self.notify(Notice::Pairing);
                    return Err(PairError::IdentityConflict);
                }
                if owner_state.is_some_and(|(_, unrevoked)| unrevoked) {
                    replaced = owner.clone();
                }
                Some(mid)
            }
        };
        if key_is_a_device_key(&tx, &r.pubkey)? {
            tx.execute("UPDATE pairing_requests SET state = 'denied', deny_reason = 'key_in_use' WHERE id = ?1", params![r.id])?;
            tx.commit()?;
            return Err(PairError::KeyInUse);
        }
        if let Some(old) = &replaced {
            tx.execute("UPDATE devices SET revoked = ?1, revoked_reason = 'replaced', rev = rev + 1 WHERE id = ?2 AND revoked IS NULL", params![now as i64, old])?;
            let mid = linked.as_deref();
            db::audit(&tx, &Audit { event: "device_revoked", detail: &format!("{old} replaced (expired; {} pairs again)", r.id), actor: "owner", machine_id: mid, ip })?;
        }
        let name = name.unwrap_or_else(|| r.name.clone());
        let device_id = ids::new_id(IdKind::Device);
        tx.execute(
            "INSERT INTO devices (id, kind, name, os, arch, app_version, connector_version, pubkey, pubkey_fpr, key_store, scopes, capabilities,
                                  created, approved, approved_by_session, expires, last_ip, rev)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, '[\"connector\"]', '{}', ?11, ?11, ?12, ?13, ?14, 1)",
            params![
                device_id,
                r.kind,
                name,
                r.os,
                r.arch,
                r.app_version,
                r.connector_version,
                r.pubkey,
                r.pubkey_fpr,
                r.key_store,
                now as i64,
                session_id,
                (now + limits::CREDENTIAL_LIFETIME_MS) as i64,
                r.source_ip
            ],
        )?;
        let machine_id = match linked {
            Some(mid) => {
                tx.execute(
                    "UPDATE machines SET owner_device = ?1, route = 'connector', role = ?2, core_id = ?3, core_name = ?4, core_version = ?5, os = ?6, arch = ?7, app_version = ?8,
                            state = 'offline', state_since = ?9, identity_note = NULL, reviewed = 0, rev = rev + 1 WHERE id = ?10",
                    params![device_id, r.kind, r.core_id, r.core_name, r.core_version, r.os, r.arch, r.app_version, now as i64, mid],
                )?;
                mid
            }
            None => {
                let mid = ids::new_id(IdKind::Machine);
                tx.execute(
                    "INSERT INTO machines (id, display_name, role, route, owner_device, core_id, core_name, core_version, os, arch, app_version, state, state_since, reviewed, created, rev)
                     VALUES (?1, ?2, ?3, 'connector', ?4, ?5, ?6, ?7, ?8, ?9, ?10, 'offline', ?11, 0, ?11, 1)",
                    params![mid, name, r.kind, device_id, r.core_id, r.core_name, r.core_version, r.os, r.arch, r.app_version, now as i64],
                )?;
                mid
            }
        };
        tx.execute(
            "INSERT INTO machine_cores (core_id, machine_id, first_seen, last_seen, retired) VALUES (?1, ?2, ?3, ?3, NULL)
             ON CONFLICT(core_id) DO UPDATE SET machine_id = excluded.machine_id, last_seen = excluded.last_seen, retired = NULL",
            params![r.core_id, machine_id, now as i64],
        )?;
        tx.execute("UPDATE pairing_requests SET state = 'approved', device_id = ?1, machine_id = ?2 WHERE id = ?3", params![device_id, machine_id, r.id])?;
        // One device per window: the window closes and its other requests are denied.
        tx.execute("UPDATE pairing_requests SET state = 'denied', deny_reason = 'window_closed' WHERE window_id = ?1 AND state = 'pending'", params![w.id])?;
        tx.execute("UPDATE pairing_windows SET closed = ?1 WHERE id = ?2", params![now as i64, w.id])?;
        db::audit(&tx, &Audit { event: "pairing_approved", detail: &format!("{} {device_id}", r.id), actor: "owner", machine_id: Some(&machine_id), ip })?;
        tx.commit()?;
        drop(db);
        self.notify(Notice::Pairing);
        if let Some(old) = replaced {
            self.notify(Notice::Revoked(old));
        }
        self.notify(Notice::Device(device_id.clone()));
        self.notify(Notice::Machine(machine_id.clone()));
        Ok(Approved { request_id: r.id, state: "approved", device_id, machine_id })
    }

    /// `POST /api/v2/pairing/requests/{id}/deny` (owner).
    pub fn deny(&self, request_id: &str, ip: &str, now: u64) -> Result<(), PairError> {
        if !ids::is_id(IdKind::PairingRequest, request_id) {
            return Err(PairError::NotFound);
        }
        let mut db = self.db.lock();
        let tx = db.transaction_with_behavior(TransactionBehavior::Immediate)?;
        let r = request_row(&tx, request_id)?.ok_or(PairError::NotFound)?;
        if let Err(e) = expired_or_not_pending(&tx, &r, now) {
            // Keeps an `expired` mark (nothing else was written).
            tx.commit()?;
            return Err(e);
        }
        tx.execute("UPDATE pairing_requests SET state = 'denied', deny_reason = 'owner' WHERE id = ?1", params![r.id])?;
        db::audit(&tx, &Audit { event: "pairing_denied", detail: &format!("{} owner", r.id), actor: "owner", machine_id: None, ip })?;
        tx.commit()?;
        drop(db);
        self.notify(Notice::Pairing);
        Ok(())
    }

    /// `POST /api/v2/pairing/requests/{id}/poll` (public, device-signed). Returns the HTTP status
    /// with the answer: 200 pending, 200 approved (the request becomes `claimed`), 410 denied,
    /// expired or claimed; a denial carries its reason (`owner`, `window_closed`,
    /// `identity_conflict`, `key_in_use`). A `claimed` request whose device is still live with
    /// the request's key answers 200 approved again (the first answer may have been lost; only
    /// that key can sign the poll). Polls of one request less than 1 s apart answer 429 and are
    /// not audited; a replayed `ts` is audited once per request.
    ///
    /// Every answer but `pending` carries the Hub's signature (`hub_sig`, open item S6R-11) over
    /// the request, its key and, for an approval, the device and machine ids, so the connector
    /// acts only on answers its pinned Hub signed.
    pub fn poll(&self, hub_key: &KeyPair, hub_id: &str, request_id: &str, body: &PairPoll, ip: &str, now: u64) -> Result<(StatusCode, PollAnswer, Option<String>), PairError> {
        let (status, answer, reason, pubkey) = self.poll_unsigned(hub_id, request_id, body, ip, now)?;
        Ok((status, answer.signed(hub_key, hub_id, request_id, &ids::b64u_encode(&pubkey)), reason))
    }

    /// After a poll's signature verified: at most one poll per second per request (`429`, not
    /// audited), and `ts` newer than the last accepted one (`409 replayed`, audited once).
    pub(crate) fn poll_gate(&self, request_id: &str, ts: u64, ip: &str, now: u64) -> Result<(), PairError> {
        let mut last = self.last_poll.lock().unwrap_or_else(|p| p.into_inner());
        if last.len() > 10_000 {
            last.retain(|_, p| p.at + limits::PAIRING_REQUEST_MS + limits::AUTH_SKEW_MS > now);
        }
        let seen = last.entry(request_id.to_owned()).or_default();
        if seen.at != 0 && now < seen.at + POLL_MIN_INTERVAL_MS {
            return Err(PairError::PollTooSoon);
        }
        seen.at = now;
        if seen.ts.is_some_and(|t| ts <= t) {
            let audit = !seen.replay_audited;
            seen.replay_audited = true;
            drop(last);
            if audit {
                let _ = db::audit(&self.db.lock(), &Audit { event: "pairing_replay", detail: &format!("{request_id} poll"), actor: "system", machine_id: None, ip });
            }
            return Err(PairError::Replayed);
        }
        seen.ts = Some(ts);
        Ok(())
    }

    fn poll_unsigned(&self, hub_id: &str, request_id: &str, body: &PairPoll, ip: &str, now: u64) -> Result<(StatusCode, PollAnswer, Option<String>, Vec<u8>), PairError> {
        if !ids::is_id(IdKind::PairingRequest, request_id) {
            return Err(PairError::NotFound);
        }
        let r = {
            let db = self.db.lock();
            request_row(&db, request_id)?.ok_or(PairError::NotFound)?
        };
        // A mobile request is polled on its own route with its own key type (mobile.rs).
        if r.kind == MOBILE_KIND {
            return Err(PairError::NotFound);
        }
        // Every part was validated (hub_id is ours, request_id by pattern, ts a number).
        body.verify(&ids::b64u_encode(&r.pubkey), hub_id, request_id, now).map_err(auth_err)?;
        self.poll_gate(request_id, body.ts, ip, now)?;
        let db = self.db.lock();
        expire_requests(&db, now)?;
        let r = request_row(&db, request_id)?.ok_or(PairError::NotFound)?;
        match r.state.as_str() {
            "pending" => Ok((StatusCode::OK, PollAnswer::Pending {}, None, r.pubkey)),
            "approved" => {
                // approved → claimed exactly once.
                let n = db.execute("UPDATE pairing_requests SET state = 'claimed' WHERE id = ?1 AND state = 'approved'", params![request_id])?;
                if n != 1 {
                    return Ok((StatusCode::GONE, PollAnswer::Claimed { hub_sig: None }, None, r.pubkey));
                }
                let device_id = r.device_id.clone().unwrap_or_default();
                let (scopes, expires): (String, i64) = db.query_row("SELECT scopes, expires FROM devices WHERE id = ?1", params![device_id], |x| Ok((x.get(0)?, x.get(1)?)))?;
                let answer = PollAnswer::Approved { device_id, machine_id: r.machine_id.clone().unwrap_or_default(), scopes: serde_json::from_str(&scopes).unwrap_or_default(), expires_at: expires as u64, hub_sig: None };
                Ok((StatusCode::OK, answer, None, r.pubkey))
            }
            "denied" => Ok((StatusCode::GONE, PollAnswer::Denied { hub_sig: None }, r.deny_reason.clone(), r.pubkey)),
            "expired" => Ok((StatusCode::GONE, PollAnswer::Expired { hub_sig: None }, None, r.pubkey)),
            _ => {
                // claimed: the same answer again while its device is live with this request's key
                // (a lost answer is retried; the device has nothing else to collect it with).
                let device = r.device_id.as_deref().map(|d| crate::devices::get(&db, d)).transpose()?.flatten();
                match device {
                    Some(d) if crate::devices::check_live(&d, now).is_ok() && d.pubkey == r.pubkey => {
                        let answer = PollAnswer::Approved { device_id: d.id.clone(), machine_id: r.machine_id.clone().unwrap_or_default(), scopes: serde_json::from_str(&d.scopes).unwrap_or_default(), expires_at: d.expires, hub_sig: None };
                        Ok((StatusCode::OK, answer, None, r.pubkey))
                    }
                    _ => Ok((StatusCode::GONE, PollAnswer::Claimed { hub_sig: None }, None, r.pubkey)),
                }
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rea_protocol::auth::{self, KeyPair};
    use rea_protocol::wire_connector::CoreRef;

    const T0: u64 = 1_800_000_000_000;
    const CORE: &str = "0123456789abcdef0123456789abcdef";

    struct Env {
        dir: std::path::PathBuf,
        p: Pairing,
        hub_id: String,
        hub_pub: String,
        key: crate::hubkey::HubKey,
    }

    fn env(name: &str) -> Env {
        let dir = crate::db::tests::temp(&format!("pair-{name}"));
        let o = crate::db::open(&dir, None).unwrap();
        let (tx, _) = broadcast::channel(64);
        Env { p: Pairing::new(o.db.clone(), tx), hub_id: o.hub.hub_id.clone(), hub_pub: o.key.public_b64u.clone(), key: o.key, dir }
    }

    /// A request as the connector builds it (S6's `PairRequest::signed`), keeping the code as
    /// typed (the Hub normalizes it).
    fn request(hub_id: &str, code: &str, key: &KeyPair, ts: u64, core: &str) -> PairRequest {
        let core = CoreRef { id: core.into(), name: "studio".into(), version: "0.1.22".into() };
        let mut r = PairRequest::signed(key, hub_id, code, ts, "Studio PC", DeviceKind::Desktop, Os::Linux, "x86_64", "0.8.0", "0.8.0", KeyStore::SecretService, core).unwrap();
        r.code = code.into();
        r
    }

    fn state(a: &PollAnswer) -> &'static str {
        a.state()
    }

    fn poll(e: &Env, id: &str, key: &KeyPair, ts: u64) -> Result<(StatusCode, PollAnswer, Option<String>), PairError> {
        poll_at(e, id, key, ts, ts)
    }

    /// A poll signed for `ts`, arriving when the Hub's clock says `now`.
    fn poll_at(e: &Env, id: &str, key: &KeyPair, ts: u64, now: u64) -> Result<(StatusCode, PollAnswer, Option<String>), PairError> {
        let r = e.p.poll(e.key.pair(), &e.hub_id, id, &PairPoll { ts, sig: key.sign(&auth::pair_poll(&e.hub_id, id, ts)) }, "198.51.100.1", now)?;
        // Every answer but pending carries the Hub's signature over the request and its key.
        if !matches!(r.1, PollAnswer::Pending {}) {
            assert!(r.1.verify(&e.hub_pub, &e.hub_id, id, &key.public_b64u()).is_ok(), "{} is signed", r.1.state());
        } else {
            assert!(r.1.hub_sig().is_none());
        }
        Ok(r)
    }

    fn ip(n: u8) -> IpAddr {
        IpAddr::from([198, 51, 100, n])
    }

    #[test]
    fn the_happy_path_creates_one_device_and_machine_and_claims_once() {
        let e = env("happy");
        assert!(e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, "K7QP2-M9XRD", &KeyPair::generate().0, T0, CORE), ip(1), T0).is_err_and(|x| matches!(x, PairError::NotFound)), "no window: 404");
        let w = e.p.open_window("sess", "127.0.0.1", T0).unwrap();
        assert!(ids::is_id(IdKind::PairingWindow, &w.window_id) && w.expires_at == T0 + 600_000 && w.code.len() == 11);
        // Only the code's hash is stored.
        let stored: String = e.p.db.lock().query_row("SELECT code_hash FROM pairing_windows", [], |r| r.get(0)).unwrap();
        assert_ne!(stored, w.code);
        assert_eq!(stored, ids::pairing_code_hash(&ids::normalize_pairing_code(&w.code).unwrap()));
        let (key, _) = KeyPair::generate();
        // The typed code is normalized (lowercase, I/L/O look-alikes).
        let typed = w.code.to_lowercase();
        let created = e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &typed, &key, T0 + 1, CORE), ip(1), T0 + 1).unwrap();
        assert_eq!(created.fingerprint, key.fingerprint());
        assert_eq!((created.hub_id.as_str(), created.hub_pubkey.as_str()), (e.hub_id.as_str(), e.hub_pub.as_str()));
        assert_eq!(poll(&e, &created.request_id, &key, T0 + 2).unwrap(), (StatusCode::OK, PollAnswer::Pending {}, None));
        let list = e.p.pending(T0 + 3).unwrap();
        assert_eq!((list["window"]["open"].as_bool(), list["window_expired"].as_bool()), (Some(true), Some(false)));
        assert_eq!(list["requests"][0]["fingerprint"], key.fingerprint());
        assert_eq!(list["requests"][0]["source_ip"], "198.51.100.1");
        assert!(matches!(e.p.approve(&created.request_id, "sess", false, None, true, "127.0.0.1", T0 + 4), Err(PairError::FingerprintNotConfirmed)));
        let mut notices = e.p.notices.subscribe();
        let a = e.p.approve(&created.request_id, "sess", true, Some("Studio"), true, "127.0.0.1", T0 + 4).unwrap();
        let got: Vec<Notice> = std::iter::from_fn(|| notices.try_recv().ok()).collect();
        assert_eq!(got, vec![Notice::Pairing, Notice::Device(a.device_id.clone()), Notice::Machine(a.machine_id.clone())], "the machines topic hears of the new machine");
        // Polls of one request at most once a second.
        assert!(matches!(poll(&e, &created.request_id, &key, T0 + 5), Err(PairError::PollTooSoon)));
        let (st, ans, _) = poll(&e, &created.request_id, &key, T0 + 1_002).unwrap();
        assert_eq!(st, StatusCode::OK);
        assert_eq!(
            ans.unsigned(),
            PollAnswer::Approved { device_id: a.device_id.clone(), machine_id: a.machine_id.clone(), scopes: vec!["connector".to_owned()], expires_at: T0 + 4 + limits::CREDENTIAL_LIFETIME_MS, hub_sig: None }
        );
        assert!(ans.check().is_ok(), "the connector's own check accepts it");
        // The approval is collected once (claimed is final in the database), but a lost answer can
        // be fetched again by the request's own key while its device is live.
        let again = poll(&e, &created.request_id, &key, T0 + 2_002).unwrap();
        assert_eq!(again, (StatusCode::OK, ans.clone(), None));
        let stored: String = e.p.db.lock().query_row("SELECT state FROM pairing_requests WHERE id = ?1", params![created.request_id], |r| r.get(0)).unwrap();
        assert_eq!(stored, "claimed");
        assert!(matches!(poll(&e, &created.request_id, &KeyPair::generate().0, T0 + 3_002), Err(PairError::BadSignature)), "another key gets nothing");
        let db = e.p.db.lock();
        let (role, route, owner, reviewed, core): (String, String, String, i64, String) =
            db.query_row("SELECT role, route, owner_device, reviewed, core_id FROM machines WHERE id = ?1", params![a.machine_id], |r| Ok((r.get(0)?, r.get(1)?, r.get(2)?, r.get(3)?, r.get(4)?))).unwrap();
        assert_eq!((role.as_str(), route.as_str(), owner.as_str(), reviewed, core.as_str()), ("desktop", "connector", a.device_id.as_str(), 0, CORE));
        let bound: String = db.query_row("SELECT machine_id FROM machine_cores WHERE core_id = ?1", params![CORE], |r| r.get(0)).unwrap();
        assert_eq!(bound, a.machine_id);
        let (name, pubkey): (String, Vec<u8>) = db.query_row("SELECT name, pubkey FROM devices WHERE id = ?1", params![a.device_id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((name.as_str(), pubkey), ("Studio", key.public_bytes().to_vec()));
        // The window is consumed: the same code no longer works (404).
        drop(db);
        assert!(matches!(e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w.code, &KeyPair::generate().0, T0 + 8, CORE), ip(2), T0 + 8), Err(PairError::NotFound)));
        // Nothing secret in the audit trail.
        let details: Vec<String> = e.p.db.lock().prepare("SELECT detail FROM audit").unwrap().query_map([], |r| r.get(0)).unwrap().map(Result::unwrap).collect();
        assert!(details.iter().all(|d| !d.contains(&w.code) && !d.contains(&w.code.replace('-', ""))), "{details:?}");
        // Once the device is revoked, the claimed request answers 410 claimed.
        let (tx, _) = broadcast::channel(4);
        crate::devices::Devices::new(e.p.db.clone(), tx).revoke(&a.device_id, "owner", "owner", "127.0.0.1", T0 + 9_000).unwrap();
        let (st, ans, _) = poll(&e, &created.request_id, &key, T0 + 10_000).unwrap();
        assert_eq!((st, state(&ans)), (StatusCode::GONE, "claimed"));
        let _ = std::fs::remove_dir_all(&e.dir);
    }

    #[test]
    fn wrong_codes_close_the_window_after_five() {
        let e = env("brute");
        let w = e.p.open_window("sess", "127.0.0.1", T0).unwrap();
        let wrong = if w.code.starts_with('0') { "11111-11111" } else { "00000-00000" };
        for i in 0..5u8 {
            let r = e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, wrong, &KeyPair::generate().0, T0, CORE), ip(10 + i), T0);
            assert!(matches!(r, Err(PairError::BadCode)), "{i}: {r:?}");
        }
        // The sixth, even with the right code: the window is closed.
        assert!(matches!(e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w.code, &KeyPair::generate().0, T0, CORE), ip(20), T0), Err(PairError::NotFound)));
        assert!(e.p.current(T0).unwrap().is_none());
        let _ = std::fs::remove_dir_all(&e.dir);
    }

    #[test]
    fn replays_bad_signatures_and_stale_clocks_are_refused() {
        let e = env("replay");
        let w = e.p.open_window("sess", "127.0.0.1", T0).unwrap();
        let (key, _) = KeyPair::generate();
        let req = request(&e.hub_id, &w.code, &key, T0, CORE);
        let created = e.p.submit(&e.hub_id, &e.hub_pub, &req, ip(1), T0).unwrap();
        assert!(matches!(e.p.submit(&e.hub_id, &e.hub_pub, &req, ip(2), T0), Err(PairError::NonceSeen)), "identical request");
        // Signed by another key, or for another Hub.
        let mut forged = request(&e.hub_id, &w.code, &key, T0, CORE);
        forged.sig = request(&e.hub_id, &w.code, &KeyPair::generate().0, T0, CORE).sig;
        assert!(matches!(e.p.submit(&e.hub_id, &e.hub_pub, &forged, ip(3), T0), Err(PairError::BadSignature)));
        let other_hub = request("hb_00000000000000000000000009", &w.code, &key, T0, CORE);
        assert!(matches!(e.p.submit(&e.hub_id, &e.hub_pub, &other_hub, ip(4), T0), Err(PairError::BadSignature)));
        // A clock 121 s off.
        let skew = T0 - limits::AUTH_SKEW_MS - 1;
        assert!(matches!(e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w.code, &key, skew, CORE), ip(5), T0), Err(PairError::Stale)));
        // Polls: another key → 401; the same ts again → replayed; an old ts → stale.
        let (other, _) = KeyPair::generate();
        assert!(matches!(poll(&e, &created.request_id, &other, T0 + 1), Err(PairError::BadSignature)));
        assert_eq!(state(&poll(&e, &created.request_id, &key, T0 + 2).unwrap().1), "pending");
        assert!(matches!(poll_at(&e, &created.request_id, &key, T0 + 2, T0 + 1_002), Err(PairError::Replayed)));
        assert!(matches!(poll_at(&e, &created.request_id, &key, T0 + 1, T0 + 2_002), Err(PairError::Replayed)), "an older poll");
        // A flood: polls less than a second apart answer 429 without touching the database.
        for i in 0..50 {
            assert!(matches!(poll_at(&e, &created.request_id, &key, T0 + 2, T0 + 2_100 + i), Err(PairError::PollTooSoon)));
        }
        assert!(matches!(poll_at(&e, &created.request_id, &key, T0 + 2, T0 + 3_002), Err(PairError::Replayed)));
        let replays: i64 = e.p.db.lock().query_row("SELECT COUNT(*) FROM audit WHERE event = 'pairing_replay' AND detail LIKE '% poll'", [], |r| r.get(0)).unwrap();
        assert_eq!(replays, 1, "replayed polls are audited once per request");
        assert_eq!(state(&poll_at(&e, &created.request_id, &key, T0 + 4_002, T0 + 4_002).unwrap().1), "pending", "a fresh ts a second later is fine");
        assert!(matches!(e.p.poll(e.key.pair(), &e.hub_id, &created.request_id, &PairPoll { ts: T0, sig: key.sign(&auth::pair_poll(&e.hub_id, &created.request_id, T0)) }, "x", T0 + 200_000), Err(PairError::Stale)));
        assert!(matches!(poll(&e, "pr_00000000000000000000000000", &key, T0 + 3), Err(PairError::NotFound)));
        let _ = std::fs::remove_dir_all(&e.dir);
    }

    #[test]
    fn an_injected_clock_expires_windows_and_requests() {
        let e = env("clock");
        let w = e.p.open_window("sess", "127.0.0.1", T0).unwrap();
        let (key, _) = KeyPair::generate();
        let created = e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w.code, &key, T0 + 500_000, CORE), ip(1), T0 + 500_000).unwrap();
        // The window ends at T0 + 10 min: no new requests.
        let late = T0 + 600_001;
        assert!(matches!(e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w.code, &KeyPair::generate().0, late, CORE), ip(2), late), Err(PairError::NotFound)));
        // The request itself lives 10 min from its creation.
        assert_eq!(state(&poll(&e, &created.request_id, &key, T0 + 1_000_000).unwrap().1), "pending");
        let after = T0 + 500_000 + 600_000;
        let (st, ans, _) = poll(&e, &created.request_id, &key, after).unwrap();
        assert_eq!((st, state(&ans)), (StatusCode::GONE, "expired"));
        // Already marked expired by the poll: approve and deny still answer 410 expired.
        assert!(matches!(e.p.approve(&created.request_id, "sess", true, None, true, "127.0.0.1", after + 1), Err(PairError::Expired)));
        assert!(matches!(e.p.deny(&created.request_id, "127.0.0.1", after + 1), Err(PairError::Expired)));
        // Past its time but never polled: the owner's approve marks it expired (and the mark stays).
        let w2 = e.p.open_window("sess", "127.0.0.1", after + 2).unwrap();
        let (k2, _) = KeyPair::generate();
        let r2 = e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w2.code, &k2, after + 3, CORE), ip(3), after + 3).unwrap();
        let later = after + 3 + limits::PAIRING_REQUEST_MS;
        assert!(matches!(e.p.approve(&r2.request_id, "sess", true, None, true, "127.0.0.1", later), Err(PairError::Expired)));
        let st: String = e.p.db.lock().query_row("SELECT state FROM pairing_requests WHERE id = ?1", params![r2.request_id], |r| r.get(0)).unwrap();
        assert_eq!(st, "expired");
        let _ = std::fs::remove_dir_all(&e.dir);
    }

    #[test]
    fn bursts_are_rate_limited_per_address_and_overall() {
        let e = env("rate");
        let w = e.p.open_window("sess", "127.0.0.1", T0).unwrap();
        let wrong = |n: u8| if w.code.starts_with('0') { format!("1111{n}-11111") } else { format!("0000{n}-00000") };
        // Per address: 5 in 10 minutes (bad signatures count too: every attempt counts).
        for i in 0..5u64 {
            let mut r = request(&e.hub_id, &w.code, &KeyPair::generate().0, T0 + i, CORE);
            r.sig = ids::b64u_encode(&[0; 64]);
            assert!(matches!(e.p.submit(&e.hub_id, &e.hub_pub, &r, ip(1), T0 + i), Err(PairError::BadSignature)));
        }
        assert!(matches!(e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w.code, &KeyPair::generate().0, T0, CORE), ip(1), T0 + 6), Err(PairError::RateLimited)));
        // Overall: 10 per hour (5 used above), from any addresses.
        for i in 0..4u8 {
            let r = e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &wrong(i), &KeyPair::generate().0, T0, CORE), ip(30 + i), T0 + 7);
            assert!(matches!(r, Err(PairError::BadCode)), "{r:?}");
        }
        let (key, _) = KeyPair::generate();
        e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w.code, &key, T0 + 8, CORE), ip(40), T0 + 8).unwrap();
        assert!(matches!(e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w.code, &KeyPair::generate().0, T0 + 9, CORE), ip(41), T0 + 9), Err(PairError::RateLimited)));
        let _ = std::fs::remove_dir_all(&e.dir);
    }

    #[test]
    fn one_device_per_window_and_a_core_id_belongs_to_its_first_device() {
        let e = env("conflict");
        let w = e.p.open_window("sess", "127.0.0.1", T0).unwrap();
        let (k1, _) = KeyPair::generate();
        let (k2, _) = KeyPair::generate();
        let r1 = e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w.code, &k1, T0, CORE), ip(1), T0).unwrap();
        let r2 = e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w.code, &k2, T0, CORE), ip(2), T0).unwrap();
        let a = e.p.approve(&r1.request_id, "sess", true, None, true, "127.0.0.1", T0 + 1).unwrap();
        // The second request of the same window: refused (the window is consumed).
        assert!(matches!(e.p.approve(&r2.request_id, "sess", true, None, true, "127.0.0.1", T0 + 2), Err(PairError::NotPending(s)) if s == "denied"));
        assert_eq!(poll(&e, &r2.request_id, &k2, T0 + 3).unwrap().2.as_deref(), Some("window_closed"));
        // Another device claiming the same core id in a new window: identity_conflict.
        let w2 = e.p.open_window("sess", "127.0.0.1", T0 + 10).unwrap();
        let (k3, _) = KeyPair::generate();
        let r3 = e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w2.code, &k3, T0 + 11, CORE), ip(3), T0 + 11).unwrap();
        assert!(matches!(e.p.approve(&r3.request_id, "sess", true, None, true, "127.0.0.1", T0 + 12), Err(PairError::IdentityConflict)));
        let (st, ans, reason) = poll(&e, &r3.request_id, &k3, T0 + 13).unwrap();
        assert_eq!((st, state(&ans), reason.as_deref()), (StatusCode::GONE, "denied", Some("identity_conflict")));
        let n: i64 = e.p.db.lock().query_row("SELECT COUNT(*) FROM devices", [], |r| r.get(0)).unwrap();
        assert_eq!(n, 1, "nothing created for the conflicting request");
        // A paired device's key cannot pair again.
        let w3 = e.p.open_window("sess", "127.0.0.1", T0 + 20).unwrap();
        assert!(matches!(e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w3.code, &k1, T0 + 21, "fedcba9876543210fedcba9876543210"), ip(4), T0 + 21), Err(PairError::KeyInUse)));
        // After the first device is revoked, the same core may pair again and keeps its machine.
        let (tx, _) = broadcast::channel(4);
        crate::devices::Devices::new(e.p.db.clone(), tx).revoke(&a.device_id, "owner", "owner", "127.0.0.1", T0 + 22).unwrap();
        let (k4, _) = KeyPair::generate();
        let r4 = e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w3.code, &k4, T0 + 23, CORE), ip(5), T0 + 23).unwrap();
        let a4 = e.p.approve(&r4.request_id, "sess", true, None, true, "127.0.0.1", T0 + 24).unwrap();
        assert_eq!(a4.machine_id, a.machine_id);
        let _ = std::fs::remove_dir_all(&e.dir);
    }

    /// Signed-string negatives: each signature binds its domain tag, this Hub and every field;
    /// a field that could split the '\n'-joined string is refused before any signature check.
    #[test]
    fn signed_strings_bind_their_domain_this_hub_and_every_field() {
        let e = env("sigs");
        let w = e.p.open_window("sess", "127.0.0.1", T0).unwrap();
        let (key, _) = KeyPair::generate();
        let good = request(&e.hub_id, &w.code, &key, T0, CORE);
        // Over ten attempts: each batch gets its own in-memory limits (10 per hour overall).
        let batch2 = Pairing::new(e.p.db.clone(), broadcast::channel(4).0);
        let submit = |r: &PairRequest, n: u8| (if n < 7 { &e.p } else { &batch2 }).submit(&e.hub_id, &e.hub_pub, r, ip(100 + n), T0);
        let code_hash = ids::pairing_code_hash(&ids::normalize_pairing_code(&w.code).unwrap());
        // The right key over another domain's string (a poll or self-revoke string) never passes.
        let mut cross = good.clone();
        cross.sig = key.sign(&auth::pair_poll(&e.hub_id, "pr_00000000000000000000000000", T0));
        assert!(matches!(submit(&cross, 1), Err(PairError::BadSignature)), "poll string as a pair signature");
        cross.sig = key.sign(&auth::self_revoke(&e.hub_id, "dv_00000000000000000000000000", T0));
        assert!(matches!(submit(&cross, 2), Err(PairError::BadSignature)), "self-revoke string as a pair signature");
        // Signed over one value, sent with another: code, nonce, ts and pubkey are all bound.
        let other_code = if w.code.starts_with('0') { "11111-11111" } else { "00000-00000" };
        let mut swapped = good.clone();
        swapped.code = other_code.into();
        assert!(matches!(submit(&swapped, 3), Err(PairError::BadSignature)), "code");
        let mut swapped = good.clone();
        swapped.nonce = auth::new_nonce();
        assert!(matches!(submit(&swapped, 4), Err(PairError::BadSignature)), "nonce");
        let mut swapped = good.clone();
        swapped.ts = T0 + 1;
        assert!(matches!(submit(&swapped, 5), Err(PairError::BadSignature)), "ts");
        let (other, _) = KeyPair::generate();
        let mut swapped = good.clone();
        swapped.pubkey = other.public_b64u();
        assert!(matches!(submit(&swapped, 6), Err(PairError::BadSignature)), "pubkey: signed by a key that is not the one sent");
        // Malformed parts: a '\n' inside a field, a short key, a non-b64u or truncated signature.
        let mut split = good.clone();
        split.nonce = format!("{}\n{}", &good.nonce[..20], &good.nonce[20..]);
        split.sig = key.sign(&auth::pair(&e.hub_id, &code_hash, &split.nonce, T0, &good.pubkey));
        assert!(matches!(submit(&split, 7), Err(PairError::Invalid(_))), "a nonce with a newline is refused before the signature");
        let mut short = good.clone();
        short.pubkey = ids::b64u_encode(&[1u8; 31]);
        assert!(matches!(submit(&short, 8), Err(PairError::Invalid(_))));
        for (i, sig) in ["", "not b64u!", &good.sig[..good.sig.len() - 4]].into_iter().enumerate() {
            let mut bad = good.clone();
            bad.sig = sig.to_owned();
            assert!(matches!(submit(&bad, 10 + i as u8), Err(PairError::BadSignature)), "sig {sig:?}");
        }
        // The untouched request still verifies (the negatives above did not consume its nonce).
        let created = submit(&good, 20).unwrap();
        // Polls: the request's key over the poll string only; another request id or Hub fails.
        let id = created.request_id;
        let poll_with = |sig: String, ts: u64| e.p.poll(e.key.pair(), &e.hub_id, &id, &PairPoll { ts, sig }, "198.51.100.9", ts);
        assert!(matches!(poll_with(key.sign(&auth::pair(&e.hub_id, &code_hash, &good.nonce, T0 + 1, &good.pubkey)), T0 + 1), Err(PairError::BadSignature)), "pair string as a poll");
        assert!(matches!(poll_with(key.sign(&auth::pair_poll(&e.hub_id, "pr_00000000000000000000000000", T0 + 2)), T0 + 2), Err(PairError::BadSignature)), "another request id");
        assert!(matches!(poll_with(key.sign(&auth::pair_poll("hb_00000000000000000000000009", &id, T0 + 3)), T0 + 3), Err(PairError::BadSignature)), "another Hub");
        assert!(matches!(poll_with(key.sign(&auth::pair_poll(&e.hub_id, &id, T0 + 4)), T0 + 5), Err(PairError::BadSignature)), "ts not the signed one");
        assert_eq!(state(&poll_with(key.sign(&auth::pair_poll(&e.hub_id, &id, T0 + 6)), T0 + 6).unwrap().1), "pending");
        let _ = std::fs::remove_dir_all(&e.dir);
    }

    #[test]
    fn a_new_window_closes_the_old_one_and_denies_its_requests() {
        let e = env("reopen");
        let w1 = e.p.open_window("sess", "127.0.0.1", T0).unwrap();
        let (k, _) = KeyPair::generate();
        let r = e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w1.code, &k, T0, CORE), ip(1), T0).unwrap();
        let w2 = e.p.open_window("sess", "127.0.0.1", T0 + 1).unwrap();
        assert_eq!(e.p.current(T0 + 1).unwrap().unwrap().id, w2.window_id);
        assert!(matches!(e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w1.code, &KeyPair::generate().0, T0 + 2, CORE), ip(2), T0 + 2), Err(PairError::BadCode)) || w1.code == w2.code);
        assert_eq!(state(&poll(&e, &r.request_id, &k, T0 + 3).unwrap().1), "denied");
        assert!(e.p.close_window("owner", "127.0.0.1", T0 + 4).unwrap());
        assert!(e.p.current(T0 + 4).unwrap().is_none() && !e.p.close_window("owner", "127.0.0.1", T0 + 5).unwrap());
        assert!(matches!(e.p.deny("pr_x", "127.0.0.1", T0), Err(PairError::NotFound)));
        let _ = std::fs::remove_dir_all(&e.dir);
    }

    #[test]
    fn a_computer_whose_credential_expired_can_pair_again_and_keeps_its_machine() {
        // DEVICE-PAIRING.md step 9: an expired credential means "Pair again" (review finding:
        // approve answered 409 identity_conflict until the owner revoked the dead device).
        let e = env("expired-repair");
        let w = e.p.open_window("sess", "127.0.0.1", T0).unwrap();
        let (k1, _) = KeyPair::generate();
        let r1 = e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w.code, &k1, T0, CORE), ip(1), T0).unwrap();
        let a1 = e.p.approve(&r1.request_id, "sess", true, None, true, "127.0.0.1", T0 + 1).unwrap();
        // One millisecond before expiry the device is live: the same core conflicts.
        let live = T0 + 1 + limits::CREDENTIAL_LIFETIME_MS - 1;
        let w2 = e.p.open_window("sess", "127.0.0.1", live - 10).unwrap();
        let (k2, _) = KeyPair::generate();
        let r2 = e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w2.code, &k2, live - 5, CORE), ip(2), live - 5).unwrap();
        assert!(matches!(e.p.approve(&r2.request_id, "sess", true, None, true, "127.0.0.1", live), Err(PairError::IdentityConflict)));
        // Expired: approved, same machine, the old device revoked as replaced.
        let later = T0 + 1 + limits::CREDENTIAL_LIFETIME_MS + 1;
        let w3 = e.p.open_window("sess", "127.0.0.1", later).unwrap();
        let (k3, _) = KeyPair::generate();
        let r3 = e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w3.code, &k3, later, CORE), ip(3), later).unwrap();
        let mut notices = e.p.notices.subscribe();
        let a3 = e.p.approve(&r3.request_id, "sess", true, None, true, "127.0.0.1", later + 1).unwrap();
        assert_eq!(a3.machine_id, a1.machine_id, "the computer keeps its machine id");
        assert_ne!(a3.device_id, a1.device_id);
        let got: Vec<Notice> = std::iter::from_fn(|| notices.try_recv().ok()).collect();
        assert!(got.contains(&Notice::Revoked(a1.device_id.clone())) && got.contains(&Notice::Machine(a1.machine_id.clone())), "{got:?}");
        let db = e.p.db.lock();
        let old = crate::devices::get(&db, &a1.device_id).unwrap().unwrap();
        assert_eq!((old.revoked, old.revoked_reason.as_deref()), (Some(later + 1), Some("replaced")));
        let new = crate::devices::get(&db, &a3.device_id).unwrap().unwrap();
        assert!(crate::devices::check_live(&new, later + 2).is_ok());
        let (owner, state): (String, String) = db.query_row("SELECT owner_device, state FROM machines WHERE id = ?1", params![a1.machine_id], |r| Ok((r.get(0)?, r.get(1)?))).unwrap();
        assert_eq!((owner.as_str(), state.as_str()), (a3.device_id.as_str(), "offline"));
        let audited: i64 = db.query_row("SELECT COUNT(*) FROM audit WHERE event = 'device_revoked' AND detail LIKE ?1", params![format!("{} replaced%", a1.device_id)], |r| r.get(0)).unwrap();
        assert_eq!(audited, 1);
        drop(db);
        // The old key cannot pair again either (it stays a device key).
        let w4 = e.p.open_window("sess", "127.0.0.1", later + 10).unwrap();
        assert!(matches!(e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w4.code, &k1, later + 11, "fedcba9876543210fedcba9876543210"), ip(4), later + 11), Err(PairError::KeyInUse)));
        let _ = std::fs::remove_dir_all(&e.dir);
    }

    #[test]
    fn pending_requests_stay_listed_after_their_window_expires() {
        // Review finding: a request sent near the end of a window vanished from the owner's page
        // while the device kept waiting (each request lives 10 minutes from its own creation).
        let e = env("window-expired");
        let w = e.p.open_window("sess", "127.0.0.1", T0).unwrap();
        let (key, _) = KeyPair::generate();
        let late = T0 + 590_000;
        let r = e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w.code, &key, late, CORE), ip(1), late).unwrap();
        let after = T0 + 600_001;
        assert!(e.p.current(after).unwrap().is_none(), "the window itself is over");
        let list = e.p.pending(after).unwrap();
        assert_eq!(list["window"]["window_id"], w.window_id);
        assert_eq!((list["window"]["open"].as_bool(), list["window_expired"].as_bool()), (Some(false), Some(true)));
        assert_eq!(list["requests"][0]["request_id"], r.request_id);
        assert_eq!(state(&poll(&e, &r.request_id, &key, after).unwrap().1), "pending", "the device still waits");
        // The owner can still decide it, and approving consumes the window.
        let a = e.p.approve(&r.request_id, "sess", true, None, true, "127.0.0.1", after + 1).unwrap();
        assert!(ids::is_id(IdKind::Device, &a.device_id));
        assert_eq!(e.p.pending(after + 2).unwrap()["window"], Value::Null, "nothing left to show");
        // A request left pending until it expires drops off the list.
        let w2 = e.p.open_window("sess", "127.0.0.1", after + 10).unwrap();
        let r2 = e.p.submit(&e.hub_id, &e.hub_pub, &request(&e.hub_id, &w2.code, &KeyPair::generate().0, after + 20, "fedcba9876543210fedcba9876543210"), ip(2), after + 20).unwrap();
        let gone = after + 20 + limits::PAIRING_REQUEST_MS;
        let list = e.p.pending(gone).unwrap();
        assert!(list["window"].is_null() && list["requests"].as_array().unwrap().is_empty(), "{list}");
        // Open item #2: listing (the sync snapshot calls it) writes nothing.
        let st = |e: &Env| -> String { e.p.db.lock().query_row("SELECT state FROM pairing_requests WHERE id = ?1", params![r2.request_id], |x| x.get(0)).unwrap() };
        assert_eq!(st(&e), "pending", "pending() is read-only");
        assert!(e.p.expire_due(gone).unwrap());
        assert_eq!(st(&e), "expired");
        assert!(!e.p.expire_due(gone).unwrap(), "nothing more to mark");
        let _ = std::fs::remove_dir_all(&e.dir);
    }
}
