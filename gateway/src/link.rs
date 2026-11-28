//! The Hub side of `rea-connector.v1` (M08 slice S7; contract connector_protocol,
//! docs/SYNC-PROTOCOL.md, docs/DEVICE-PAIRING.md, docs/MACHINE-REGISTRY.md): the
//! `GET /api/v2/connector` WebSocket, one actor per authenticated link, and [`Link`], the
//! `ConnectorEndpoint` every route of a connector machine goes through.
//!
//! Upgrade (before anything is read): 404 unless connectors are active; 403 with any `Cookie` or
//! `Origin` header; 429 over 30 upgrades per minute from one client address (an IPv6 /64 counts
//! as one); 400 without `Sec-WebSocket-Protocol: rea-connector.v1`. The socket is upgraded by
//! hand so its reader is capped ([`Capped`], review PR-31): until the device's proof verified at
//! most [`PREAUTH_READ_BUDGET`] bytes are read off the wire, each text message is 4 KiB or less,
//! binary frames are refused, and the proof must arrive within 10 s (otherwise close 4401).
//!
//! Mutual authentication uses the crate's typed helpers: `auth.challenge` (one 32-byte nonce per
//! socket, so a proof can never be replayed on another socket or twice), `auth.proof` (the
//! device's current key, or its previous key until `prev_valid_until`; `|ts - now|` 120 s or
//! less), `welcome` (`machine_id` is the device's machine, `hub_sig2` over its nonce). A revoked
//! device gets `{t:'revoked', sig}` signed over its own nonce and close 4403; an unknown device,
//! a bad or stale signature 4401 `unknown_device` / `bad_signature`, an expired credential 4401
//! `credential_expired`.
//!
//! `hello` (normalized and checked by the crate; another protocol, core generation or a core
//! older than 0.1.22: close 4426) binds the link to the machine's core:
//! - `core.id` equals the machine's `core_id`: `hello.ack`, the machine goes `online`;
//! - it belongs to another machine (another device's, the Hub container's, a Hub-SSH line's):
//!   close 4409 `identity_conflict`, audited, nothing in the registry changes;
//! - it is new to the Hub: `{t:'hold', reason:'core_identity_changed'}` instead of `hello.ack`;
//!   the machine becomes `identity_conflict` (`identity_note = 'core_id_changed:<id>'`) and the
//!   link stays up for status only (no snapshot data is used, no op is sent) until the owner
//!   confirms with `POST /api/v2/machines/{id}/rebind` (then `{t:'resume'}` and a snapshot).
//!
//! A second live link of the same device replaces the first (close 4409 `superseded`). If the core
//! behind a live link answers with another core id mid-session (a wiped core came back), the
//! machine is held the same way and the link closes 1012 (`close::RESTART`): the connector
//! reconnects and its next hello is held (or closed 4409 if that core is another machine's).
//!
//! The machine goes `online` with its link, but its core is bound into the sync state and routed
//! only once the owner accepted the machine (`reviewed`, `POST /api/v2/machines/{id}/review`;
//! MACHINE-REGISTRY.md "Migration review"): until then nothing the connector sends about its
//! core is kept, and the review asks for a fresh snapshot.
//!
//! Once bound the actor applies the connector's snapshot, events and documents to the sync
//! state ([`crate::corewatch::Watch`], so `rea-sync.v1` shows connector machines, workspaces,
//! terminals and leases like Hub-owned ones), relays requests ([`Link::request`]: the crate's op
//! allow-list again, 32 in flight, 20 ops per second with a burst of 50, each with its op
//! timeout) and multiplexes terminal streams ([`Link::open_stream`]): DATA from the connector is
//! within the credit the Hub granted, and the relay credits it back only after the browser socket
//! accepted the bytes, coalesced per stream (one `stream.credit` per 128 KiB accepted, within an
//! outbound budget of 200 per second for credit, resize and input), so the Hub stays well under
//! the connector's own 300 messages per second however busy a terminal is. A socket waits for
//! its proof with a 4 KiB frame limit (64 such sockets Hub-wide), then is rebuilt with the link's
//! limits. Inbound limits: text 1 MiB (socket), 300 messages per second with a burst
//! of 2000, binary DATA frames 4000 per second with a burst of 8000 (they are flow-controlled by
//! credit); over a limit close 4429. 45 s without traffic closes 4408. A close is a handshake:
//! what the peer still sends is read and dropped (1 s at most) so the close frame is not lost to a
//! reset. It pushes the registry (machines and devices, at most once a second) and the shared
//! preferences. `GET /api/v2/sync/status` reports each link's figures (counters are per link).
//!
//! Revocation: the device's link gets `{t:'revoked'}` (signed over its handshake nonce) and
//! close 4403 at once; its relayed browser streams get `lost machine_revoked`, its requests fail.
//! No terminal is touched: the connector only detaches. The device row is read again after the
//! proof, before the hello is answered and right after the link is registered (a socket that
//! authenticated before a revoke and says hello after it gets the signed `revoked` and 4403, and
//! the same holds for an expiry, 4401, and connectors turned off, 4404), on a lost notice and
//! every 30 s. A revoked machine is never held, rebound, bound or routed again.

// LinkError carries the connector's error body (the REST answer is built from it).
#![allow(clippy::result_large_err)]

use crate::corewatch::{publish_machine, publish_removed, publish_terminal, publish_workspace};
use crate::db::{self, Audit};
use crate::devices::{self, DeviceError, KeyUsed, Notice};
use crate::{AppState, machines, proxy};
use axum::body::Body;
use axum::extract::{ConnectInfo, Request, State};
use axum::http::{HeaderMap, HeaderValue, StatusCode, header};
use axum::response::Response;
use futures_util::stream::{SplitSink, SplitStream};
use futures_util::{SinkExt, StreamExt};
use hyper_util::rt::TokioIo;
use rea_protocol::auth;
use rea_protocol::lease::ControlDoc;
use rea_protocol::wire_connector::{
    AuthProof, ClosedReason, ConnectorMsg, CoreLinkState, DocAssembler, DocMsg, Empty, ErrorBody, ErrorCode, Ev, EvKind, Hello, HubMsg, LinkLimits, Op, OpResult, Policy, PrefsPush, RegistryDevice, RegistryMachine, RegistryPush,
    Request as OpRequest, Response as OpResponse, RevokedMsg, StatusEvData, StreamCredit, StreamModeMsg, StreamOpenParams, StreamOpened, StreamRef, StreamResize, TerminalFacts, Ts, Welcome, close, decode_data, encode_data, reason, semver,
};
use rea_protocol::wire_sync::{MachineState, Topic};
use rea_protocol::wire_terminal::LostReason;
use rea_protocol::{HERDR_APP_DOC, REA_CONTROL_DOC, herdr_app, ids, limits};
use serde_json::{Value, json};
use std::collections::{HashMap, VecDeque};
use std::net::{IpAddr, SocketAddr};
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};
use std::task::{Context, Poll};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::{OwnedSemaphorePermit, Semaphore, mpsc, oneshot};
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, Role, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

/// Bytes read off the wire before the device's proof verified: the upgrade is already done, so
/// this is the challenge's answer (one `auth.proof`, about 300 bytes) with room for pings.
pub const PREAUTH_READ_BUDGET: usize = 16 * 1024;
/// Binary DATA frames from a connector: flow-controlled by credit, but a flood of tiny frames is
/// still refused (4429).
const BINARY_PER_SEC: u32 = limits::DATA_FRAMES_PER_SEC;
const BINARY_BURST: u32 = limits::DATA_FRAMES_BURST;
/// Outbound messages queued for one link before it counts as not reading.
const OUT_QUEUE: usize = 4096;
/// Output bytes a stream may have in flight beyond its credit before DATA is dropped (a connector
/// that ignores credit cannot fill the Hub's memory).
const STREAM_OUTSTANDING_MAX: usize = 4 * limits::STREAM_CREDIT_INITIAL;
/// The relay credits the link in batches of at least this (or when its queue is empty).
pub const CREDIT_BATCH: usize = 64 * 1024;
/// The link sends a stream's credit back to the connector once the bytes its browser accepted
/// reach this (half the initial window), never one `stream.credit` per DATA frame: the
/// connector then always holds at least the other half of its window (minus what the browser has
/// not taken yet), so a busy terminal never waits for credit, and the credit messages follow
/// bandwidth (one per 128 KiB), not the core's frame count (review S7: one `stream.credit` per
/// frame went over the connector's 300 messages per second and cut the whole link 4429).
const CREDIT_FLUSH: usize = limits::STREAM_CREDIT_INITIAL / 2;
/// The Hub's own budget for what browsers make it send to one connector (`stream.credit`,
/// `stream.resize`, input DATA): well under the connector's limit of 300 messages per second
/// with a burst of 2000, so requests (20 per second, burst 50), pings, pongs, pushes and closes
/// always fit. Credit that does not fit stays pending and is retried every [`CREDIT_RETRY`].
const OUT_BUDGET_PER_SEC: u32 = 200;
const OUT_BUDGET_BURST: u32 = 1000;
const CREDIT_RETRY: Duration = Duration::from_millis(50);
/// Unauthenticated sockets (upgraded, proof not checked yet) at once, Hub-wide: each holds at
/// most a 4 KiB read buffer and a 4 KiB frame until its proof (or 10 s).
const PREAUTH_MAX_SOCKETS: usize = 64;
const PREAUTH_READ_BUFFER: usize = 4 * 1024;
/// Client addresses tracked by the upgrade limit; a new address beyond it is refused (429)
/// until entries age out.
const UPGRADE_KEYS_MAX: usize = 10_000;
/// The registry push is sent at most this often.
const REGISTRY_GAP: Duration = Duration::from_secs(1);
/// Every live link is checked against the database this often (revoked, expired, connectors
/// off), besides the notices that cut it at once.
const RECHECK_EVERY_S: u32 = 30;

type Ws = WebSocketStream<Capped<TokioIo<hyper::upgrade::Upgraded>>>;
/// A request waiting for its reply.
type Waiter = oneshot::Sender<Result<OpResponse, LinkError>>;

// ---- the capped reader ------------------------------------------------------------------------

/// The upgraded socket with a read budget that is lifted once the device authenticated: before
/// that a peer can make the Hub read (and buffer) at most [`PREAUTH_READ_BUDGET`] bytes.
pub struct Capped<S> {
    inner: S,
    left: Arc<AtomicUsize>,
}

impl<S> Capped<S> {
    pub fn new(inner: S, budget: usize) -> (Capped<S>, Arc<AtomicUsize>) {
        let left = Arc::new(AtomicUsize::new(budget));
        (Capped { inner, left: left.clone() }, left)
    }
}

impl<S: AsyncRead + Unpin> AsyncRead for Capped<S> {
    fn poll_read(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        let left = this.left.load(Ordering::Relaxed);
        if left == usize::MAX {
            return Pin::new(&mut this.inner).poll_read(cx, buf);
        }
        if left == 0 {
            return Poll::Ready(Err(std::io::Error::other("over the pre-authentication read budget")));
        }
        let mut tmp = [0u8; 4096];
        let max = left.min(tmp.len()).min(buf.remaining());
        let mut small = ReadBuf::new(&mut tmp[..max]);
        match Pin::new(&mut this.inner).poll_read(cx, &mut small) {
            Poll::Ready(Ok(())) => {
                let n = small.filled().len();
                buf.put_slice(small.filled());
                this.left.store(left - n, Ordering::Relaxed);
                Poll::Ready(Ok(()))
            }
            other => other,
        }
    }
}

impl<S: AsyncWrite + Unpin> AsyncWrite for Capped<S> {
    fn poll_write(self: Pin<&mut Self>, cx: &mut Context<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

// ---- token buckets ------------------------------------------------------------------------------

#[derive(Debug)]
struct Bucket {
    tokens: f64,
    rate: f64,
    burst: f64,
    last: Instant,
}

impl Bucket {
    fn new(rate: u32, burst: u32) -> Bucket {
        Bucket { tokens: f64::from(burst), rate: f64::from(rate), burst: f64::from(burst), last: Instant::now() }
    }

    fn take(&mut self) -> bool {
        let now = Instant::now();
        let dt = now.saturating_duration_since(self.last).as_secs_f64();
        self.last = now;
        self.tokens = (self.tokens + dt * self.rate).min(self.burst);
        if self.tokens >= 1.0 {
            self.tokens -= 1.0;
            true
        } else {
            false
        }
    }
}

// ---- the registry of live links -----------------------------------------------------------------

/// Every authenticated link, by device.
pub struct Links {
    inner: Mutex<LinksInner>,
    registry_due: AtomicBool,
    /// [`PREAUTH_MAX_SOCKETS`] permits: one per socket from the upgrade until its proof.
    preauth: Arc<Semaphore>,
}

impl Default for Links {
    fn default() -> Links {
        Links { inner: Mutex::default(), registry_due: AtomicBool::new(false), preauth: Arc::new(Semaphore::new(PREAUTH_MAX_SOCKETS)) }
    }
}

#[derive(Default)]
struct LinksInner {
    by_device: HashMap<String, Arc<Link>>,
    upgrades: HashMap<IpAddr, VecDeque<u64>>,
}

impl Links {
    fn lock(&self) -> std::sync::MutexGuard<'_, LinksInner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    pub fn device(&self, device_id: &str) -> Option<Arc<Link>> {
        self.lock().by_device.get(device_id).cloned()
    }

    /// The live link of a machine (bound to it at hello).
    pub fn machine(&self, machine_id: &str) -> Option<Arc<Link>> {
        self.lock().by_device.values().find(|l| l.machine_id == machine_id).cloned()
    }

    pub fn all(&self) -> Vec<Arc<Link>> {
        self.lock().by_device.values().cloned().collect()
    }

    /// 30 upgrades per minute per client address (IPv6: per /64). The map holds at most
    /// [`UPGRADE_KEYS_MAX`] addresses: rotating sources cannot grow it without bound.
    fn admit_upgrade(&self, ip: IpAddr, now: u64) -> bool {
        let key = proxy::rate_key(ip);
        let mut g = self.lock();
        if g.upgrades.len() >= UPGRADE_KEYS_MAX && !g.upgrades.contains_key(&key) {
            g.upgrades.retain(|_, v| v.back().is_some_and(|t| t + 60_000 > now));
            if g.upgrades.len() >= UPGRADE_KEYS_MAX {
                return false;
            }
        }
        let q = g.upgrades.entry(key).or_default();
        while q.front().is_some_and(|t| t + 60_000 <= now) {
            q.pop_front();
        }
        if q.len() >= limits::CONNECTOR_UPGRADES_PER_MIN as usize {
            return false;
        }
        q.push_back(now);
        true
    }

    /// Registers `link`; returns the link it replaces (to be closed 4409 superseded).
    fn register(&self, link: Arc<Link>) -> Option<Arc<Link>> {
        self.lock().by_device.insert(link.device_id.clone(), link)
    }

    fn unregister(&self, link: &Link) {
        let mut g = self.lock();
        if g.by_device.get(&link.device_id).is_some_and(|l| l.session_id == link.session_id) {
            g.by_device.remove(&link.device_id);
        }
    }

    /// Ask every link to push the registry (debounced by the background task).
    pub fn registry_changed(&self) {
        self.registry_due.store(true, Ordering::Relaxed);
    }
}

// ---- one link -------------------------------------------------------------------------------------

pub(crate) enum Out {
    Text(String),
    Binary(Vec<u8>),
    Ping,
    Close(u16, String),
}

pub(crate) enum Cmd {
    Revoke,
    Close(u16, &'static str),
    /// The owner confirmed the rebind: `{t:'resume'}`, then a snapshot.
    Resume,
    Registry,
    /// The shared preferences changed (or the machine was reviewed): push them, as they are when
    /// the push goes out.
    Prefs,
}

/// What a relayed stream hears from the connector.
#[derive(Debug)]
pub enum RelayEvent {
    Data(Vec<u8>),
    Size(u16, u16),
    Mode(StreamModeMsg),
    Closed(ClosedReason, Option<i64>),
    Lost(LostReason),
}

struct Slot {
    tx: mpsc::UnboundedSender<RelayEvent>,
    /// Who opened it: (client_id, Hub session tag, address). An `agent.answer` names the newest
    /// stream of the asking client on that terminal (S11); the connector checks it is that
    /// client's control stream holding the lease.
    owner: Option<(String, String, String)>,
    /// Output bytes delivered to the relay and not yet accepted by its browser.
    outstanding: usize,
    /// Bytes the browser accepted that are not credited back to the connector yet (sent once
    /// they reach [`CREDIT_FLUSH`]; kept when the send did not fit).
    pending_credit: usize,
}

/// Why a request through a link failed.
#[derive(Debug)]
pub enum LinkError {
    /// No live link (or it ended while waiting): nothing was queued.
    Offline(String),
    /// 32 requests in flight, the op rate, or 32 streams.
    Busy,
    /// The link is on hold (core identity changed).
    Held(String),
    /// No reply within the op's timeout: the outcome is unknown.
    Timeout,
    /// The link dropped after the request was sent: the outcome is unknown.
    Lost,
    /// The connector refused it or it failed there.
    Remote(ErrorBody),
}

impl LinkError {
    /// The REST answer for it: (status, code, message, extra fields).
    pub fn rest(&self) -> (StatusCode, String, String, Value) {
        match self {
            LinkError::Offline(why) => (StatusCode::SERVICE_UNAVAILABLE, "machine_offline".into(), format!("The machine is not reachable now ({why}); nothing was queued"), Value::Null),
            LinkError::Busy => (StatusCode::TOO_MANY_REQUESTS, "busy".into(), "The machine is busy; try again".into(), Value::Null),
            LinkError::Held(_) => (StatusCode::CONFLICT, "identity_conflict".into(), "The machine's core changed; confirm the rebind first".into(), Value::Null),
            LinkError::Timeout => (StatusCode::GATEWAY_TIMEOUT, "unknown".into(), "The machine did not answer in time; the outcome is unknown".into(), Value::Null),
            LinkError::Lost => (StatusCode::SERVICE_UNAVAILABLE, "machine_offline".into(), "The desktop link dropped while the request ran; its outcome is unknown".into(), Value::Null),
            LinkError::Remote(e) => {
                let mut extra = serde_json::Map::new();
                if let Some(i) = e.failing_edit {
                    extra.insert("failing_edit".into(), json!(i));
                }
                if let Some(v) = e.current_version {
                    extra.insert("current_version".into(), json!(v));
                }
                let (status, code) = match e.code {
                    ErrorCode::Invalid => (StatusCode::UNPROCESSABLE_ENTITY, "invalid"),
                    ErrorCode::CapabilityDisabled => (StatusCode::FORBIDDEN, "capability_disabled"),
                    ErrorCode::NotHolder => (StatusCode::FORBIDDEN, "not_holder"),
                    ErrorCode::StaleEpoch => (StatusCode::CONFLICT, "stale_epoch"),
                    ErrorCode::StalePrompt => (StatusCode::CONFLICT, "stale_prompt"),
                    ErrorCode::TargetMissing => (StatusCode::CONFLICT, "target_missing"),
                    ErrorCode::NameChanged => (StatusCode::CONFLICT, "name_changed"),
                    ErrorCode::IdExistsDifferent => (StatusCode::CONFLICT, "id_exists_different"),
                    // REST names three conflicting writes 'conflict' (PR-11).
                    ErrorCode::ConflictExhausted => (StatusCode::CONFLICT, "conflict"),
                    ErrorCode::NotFound => (StatusCode::NOT_FOUND, "not_found"),
                    ErrorCode::CoreUnavailable => (StatusCode::SERVICE_UNAVAILABLE, "machine_offline"),
                    ErrorCode::TooLarge => (StatusCode::PAYLOAD_TOO_LARGE, "too_large"),
                    ErrorCode::Expired => (StatusCode::CONFLICT, "expired"),
                    ErrorCode::Duplicate => (StatusCode::CONFLICT, "duplicate"),
                    ErrorCode::Busy => (StatusCode::TOO_MANY_REQUESTS, "busy"),
                    ErrorCode::Held => (StatusCode::CONFLICT, "identity_conflict"),
                    ErrorCode::Internal => (StatusCode::INTERNAL_SERVER_ERROR, "internal"),
                    ErrorCode::ReadOnly => (StatusCode::LOCKED, "read_only"),
                    // `result` turns it into Timeout; kept for a caller that builds one itself.
                    ErrorCode::OutcomeUnknown => (StatusCode::GATEWAY_TIMEOUT, "unknown"),
                    // S14 narrowing: a Files write named a dotfile or dot-folder.
                    ErrorCode::ProtectedPath => (StatusCode::UNPROCESSABLE_ENTITY, "protected_path"),
                };
                (status, code.into(), e.message.clone(), Value::Object(extra))
            }
        }
    }

    /// `{error:{code, message, ...extra}}` with its status.
    pub fn body(&self) -> (StatusCode, Value) {
        let (status, code, message, extra) = self.rest();
        let mut err = json!({"code": code, "message": message});
        if let (Some(e), Value::Object(x)) = (err.as_object_mut(), extra) {
            e.extend(x);
        }
        (status, json!({"error": err}))
    }
}

/// Health figures for `GET /api/v2/sync/status`.
#[derive(Clone, Debug, Default)]
pub struct Stats {
    pub rtt_ms: Option<u64>,
    pub last_snapshot_ms: Option<u64>,
    pub last_event_ms: Option<u64>,
    pub event_lag_ms: Option<u64>,
    pub snapshots: u64,
    pub requests: u64,
    pub input_refused: u64,
    /// Input or resizes of control streams dropped over the outbound budget (never queued).
    pub input_dropped: u64,
    pub data_dropped: u64,
}

/// The connector's last hello, as the Hub keeps it for status and routing.
#[derive(Clone, Debug, Default)]
pub struct HelloFacts {
    pub connector_version: String,
    pub app_version: String,
    pub core_version: String,
    pub hostname: String,
    /// Verified answer adapters (S11; none from a release connector).
    pub adapters: Vec<rea_protocol::wire_connector::Adapter>,
}

/// One authenticated connector link (the `ConnectorEndpoint`).
pub struct Link {
    pub device_id: String,
    pub machine_id: String,
    /// `cs_` + 26.
    pub session_id: String,
    pub ip: String,
    pub since_ms: u64,
    /// The core the connector reported (bound to the machine unless held).
    pub core_id: String,
    /// The device's nonce of this handshake (the signed `revoked` is bound to it).
    device_nonce: String,
    held: Mutex<Option<String>>,
    policy: Mutex<Policy>,
    pub enforced: bool,
    pub hello: HelloFacts,
    out: mpsc::Sender<Out>,
    cmd: mpsc::UnboundedSender<Cmd>,
    next_req: AtomicU64,
    next_stream: AtomicU32,
    pending: Mutex<HashMap<u64, (String, Waiter)>>,
    streams: Mutex<HashMap<u32, Slot>>,
    ops: Mutex<Bucket>,
    /// [`OUT_BUDGET_PER_SEC`]: credit, resize and input to the connector.
    out_budget: Mutex<Bucket>,
    /// A stream's credit reached [`CREDIT_FLUSH`] but did not fit the budget or the queue.
    credit_due: AtomicBool,
    /// False once the link ends; set under the `pending` and `streams` locks by [`Link::end_all`],
    /// and checked under them before a request or stream is added, so none is left waiting.
    open: AtomicBool,
    /// Its first message (hello.ack or hold) is queued: anything else may follow it now.
    acked: AtomicBool,
    /// The owner reviewed its machine (newly paired machines wait for that): only then does it
    /// get the shared preferences and change them (review S12 round 1).
    reviewed: AtomicBool,
    /// A `{t:'prefs'}` push is asked of the link's actor and not sent yet (pushes coalesce).
    prefs_due: AtomicBool,
    /// What the connector sent about its core before the owner reviewed its machine (S13: the
    /// review preview's spaces, live terminals and offered preferences; never the sync state).
    unreviewed: Mutex<crate::import::Unreviewed>,
    pub stats: Mutex<Stats>,
}

impl std::fmt::Debug for Link {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Link").field("device_id", &self.device_id).field("machine_id", &self.machine_id).field("session_id", &self.session_id).finish_non_exhaustive()
    }
}

fn lock<T>(m: &Mutex<T>) -> std::sync::MutexGuard<'_, T> {
    m.lock().unwrap_or_else(|p| p.into_inner())
}

impl Link {
    pub fn is_open(&self) -> bool {
        self.open.load(Ordering::Relaxed)
    }

    /// Whether the link takes part in the shared preferences: its first message is out and its
    /// machine is reviewed.
    pub fn prefs_on(&self) -> bool {
        self.acked.load(Ordering::SeqCst) && self.reviewed.load(Ordering::SeqCst)
    }

    /// Asks the link's actor for a preferences push (one at a time: a push asked while one is
    /// due is the same push, which reads the preferences when it goes out).
    fn queue_prefs(&self) {
        if self.is_open() && self.prefs_on() && !self.prefs_due.swap(true, Ordering::SeqCst) {
            let _ = self.cmd.send(Cmd::Prefs);
        }
    }

    /// What the connector sent before its machine was reviewed (S13 review preview).
    pub fn unreviewed(&self) -> crate::import::Unreviewed {
        lock(&self.unreviewed).clone()
    }

    fn is_reviewed(&self) -> bool {
        self.reviewed.load(Ordering::SeqCst)
    }

    /// The hold reason, while the link is held.
    pub fn held(&self) -> Option<String> {
        lock(&self.held).clone()
    }

    /// The policy the connector last reported (hello, policy.changed).
    pub fn policy(&self) -> Policy {
        lock(&self.policy).clone()
    }

    fn send(&self, m: &HubMsg) -> bool {
        let text = serde_json::to_string(m).expect("serializable");
        self.out.try_send(Out::Text(text)).is_ok()
    }

    /// One op on the connector (the crate's allow-list is checked here too, before anything is
    /// sent). Returns the typed result as JSON. Never retried.
    pub async fn request(&self, op: &str, op_id: Option<&str>, issued_at: u64, client: &rea_protocol::wire_connector::ClientRef, params: Value) -> Result<Value, LinkError> {
        if !self.is_open() {
            return Err(LinkError::Offline("the desktop link closed".into()));
        }
        if let Some(r) = self.held() {
            return Err(LinkError::Held(r));
        }
        let parsed = Op::parse(op, &params).map_err(|e| LinkError::Remote(ErrorBody::from(&e)))?;
        if parsed.interactive() && op_id.is_none() {
            return Err(LinkError::Remote(ErrorBody::new(ErrorCode::Invalid, "an interactive op needs an op_id")));
        }
        if !lock(&self.ops).take() {
            return Err(LinkError::Busy);
        }
        let id = self.next_req.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        {
            let mut p = lock(&self.pending);
            // Checked under the lock `end_all` drains with: a request added after the link
            // ended would never be answered (it waited its whole timeout, then said unknown).
            if !self.is_open() {
                return Err(LinkError::Offline("the desktop link closed".into()));
            }
            if p.len() >= limits::CONNECTOR_MAX_INFLIGHT as usize {
                return Err(LinkError::Busy);
            }
            p.insert(id, (op.to_owned(), tx));
        }
        lock(&self.stats).requests += 1;
        let req = HubMsg::Req(OpRequest { id, op: op.to_owned(), op_id: op_id.map(str::to_owned), issued_at, client: client.clone(), params });
        if !self.send(&req) {
            lock(&self.pending).remove(&id);
            return Err(LinkError::Offline("the desktop link is not reading".into()));
        }
        let timeout = Duration::from_millis(parsed.timeout_ms() + 2_000);
        let res = match tokio::time::timeout(timeout, rx).await {
            Err(_) => {
                lock(&self.pending).remove(&id);
                return Err(LinkError::Timeout);
            }
            Ok(Err(_)) => return Err(LinkError::Lost),
            Ok(Ok(r)) => r?,
        };
        Self::result(op, res)
    }

    fn result(op: &str, res: OpResponse) -> Result<Value, LinkError> {
        if res.ok {
            let r = res.result.unwrap_or(Value::Null);
            return OpResult::parse(op, &r).map(|p| p.to_value()).map_err(|e| LinkError::Remote(ErrorBody::new(ErrorCode::Internal, format!("the connector answered badly: {e}"))));
        }
        let e = res.error.unwrap_or_else(|| ErrorBody::new(ErrorCode::Internal, "no error body"));
        // The op ran past its deadline on the connector and is still finishing there: the same
        // unknown outcome as no reply in time (202 unknown for a start, an edit or a lease op;
        // a start asks terminal.find first). Never stored as a failure (review S8).
        if e.code == ErrorCode::OutcomeUnknown {
            return Err(LinkError::Timeout);
        }
        // A replay the connector already ran: its original success is the answer.
        if e.code == ErrorCode::Duplicate
            && let Some(orig) = &e.original
            && orig.get("ok") == Some(&Value::Bool(true))
            && let Some(r) = orig.get("result")
        {
            return OpResult::parse(op, r).map(|p| p.to_value()).map_err(|x| LinkError::Remote(ErrorBody::new(ErrorCode::Internal, x.to_string())));
        }
        Err(LinkError::Remote(e))
    }

    /// Opens a terminal stream on the connector (`stream.open`): its id, the typed result and
    /// the events to relay. The stream is registered before the request, so no output is lost.
    pub async fn open_stream(&self, client: &rea_protocol::wire_connector::ClientRef, mut p: StreamOpenParams) -> Result<(u32, StreamOpened, mpsc::UnboundedReceiver<RelayEvent>), LinkError> {
        let (tx, rx) = mpsc::unbounded_channel();
        let stream_id = {
            let mut s = lock(&self.streams);
            if !self.is_open() {
                return Err(LinkError::Offline("the desktop link closed".into()));
            }
            if s.len() >= limits::CONNECTOR_MAX_STREAMS as usize {
                return Err(LinkError::Busy);
            }
            let mut id = self.next_stream.fetch_add(1, Ordering::Relaxed).max(1);
            while s.contains_key(&id) || id == 0 {
                id = self.next_stream.fetch_add(1, Ordering::Relaxed);
            }
            s.insert(id, Slot { tx, owner: Some((client.client_id.clone(), client.session.clone(), p.address.clone())), outstanding: 0, pending_credit: 0 });
            id
        };
        p.stream_id = stream_id;
        let params = serde_json::to_value(&p).expect("serializable");
        match self.request("stream.open", None, db::now_ms(), client, params).await {
            Ok(v) => match serde_json::from_value::<StreamOpened>(v) {
                Ok(o) => Ok((stream_id, o, rx)),
                Err(e) => {
                    self.close_stream(stream_id);
                    Err(LinkError::Remote(ErrorBody::new(ErrorCode::Internal, e.to_string())))
                }
            },
            Err(e) => {
                // A timed-out open may still have attached on the desktop: close it there too.
                self.close_stream(stream_id);
                Err(e)
            }
        }
    }

    /// Browser input for a control stream: within the link's outbound budget, dropped when over
    /// it or when the queue to the connector is full (input is never buffered beyond it).
    pub fn input(&self, stream_id: u32, bytes: &[u8]) -> bool {
        if !lock(&self.out_budget).take() {
            return false;
        }
        match encode_data(stream_id, bytes) {
            Ok(frame) => self.out.try_send(Out::Binary(frame)).is_ok(),
            Err(_) => false,
        }
    }

    /// The browser accepted `n` output bytes: the connector may send that much more. Credit is
    /// coalesced per stream and sent once it reaches [`CREDIT_FLUSH`].
    pub fn credit(&self, stream_id: u32, n: usize) {
        if n == 0 {
            return;
        }
        let due = {
            let mut s = lock(&self.streams);
            let Some(slot) = s.get_mut(&stream_id) else { return };
            slot.outstanding = slot.outstanding.saturating_sub(n);
            slot.pending_credit = slot.pending_credit.saturating_add(n);
            slot.pending_credit >= CREDIT_FLUSH
        };
        if due {
            self.flush_credits();
        }
    }

    /// Sends the credit of every stream whose pending credit reached [`CREDIT_FLUSH`], within
    /// the outbound budget. Credit is subtracted only once its message was queued: what did not
    /// fit stays pending, and the actor retries every [`CREDIT_RETRY`].
    fn flush_credits(&self) {
        let mut due = false;
        {
            let mut s = lock(&self.streams);
            for (id, slot) in s.iter_mut().filter(|(_, slot)| slot.pending_credit >= CREDIT_FLUSH) {
                if !lock(&self.out_budget).take() {
                    due = true;
                    break;
                }
                if !self.send(&HubMsg::StreamCredit(StreamCredit { stream_id: *id, bytes: slot.pending_credit as u64 })) {
                    due = true;
                    break;
                }
                slot.pending_credit = 0;
            }
        }
        self.credit_due.store(due, Ordering::Relaxed);
    }

    /// A control stream's new size (within the outbound budget; dropped over it).
    pub fn resize(&self, stream_id: u32, cols: u16, rows: u16) -> bool {
        lock(&self.out_budget).take() && self.send(&HubMsg::StreamResize(StreamResize { stream_id, cols, rows }))
    }

    /// The browser left: the connector detaches (the program keeps running). If the close
    /// cannot be queued (the connector is not reading: 4096 messages wait), the link ends rather
    /// than leave the stream attached on the desktop.
    pub fn close_stream(&self, stream_id: u32) {
        if lock(&self.streams).remove(&stream_id).is_some() && !self.send(&HubMsg::StreamClose(StreamRef { stream_id })) && self.is_open() {
            tracing::info!("connector link {}: stream.close not queued; closing the link", &self.session_id[..11]);
            self.close_with(close::HEARTBEAT, "not reading");
        }
    }

    /// DATA from the connector for one stream: handed to the relay within the stream's credit;
    /// beyond it dropped and counted (`data_dropped`: a connector that ignores credit). DATA for
    /// a stream the Hub already closed (its last frames were in flight) is ignored, not counted.
    fn deliver(&self, stream_id: u32, payload: &[u8]) {
        let over = {
            let mut s = lock(&self.streams);
            match s.get_mut(&stream_id) {
                Some(slot) if slot.outstanding + payload.len() <= STREAM_OUTSTANDING_MAX => {
                    slot.outstanding += payload.len();
                    let _ = slot.tx.send(RelayEvent::Data(payload.to_vec()));
                    false
                }
                Some(_) => true,
                None => false,
            }
        };
        if over {
            lock(&self.stats).data_dropped += 1;
        }
    }

    /// The newest stream this (client, Hub session) opened on `address` (S11: the stream an
    /// answer is written on; the connector checks it controls and holds the lease).
    pub fn client_stream(&self, client_id: &str, session: &str, address: &str) -> Option<u32> {
        lock(&self.streams)
            .iter()
            .filter(|(_, s)| s.owner.as_ref().is_some_and(|(c, se, a)| c == client_id && se == session && a == address))
            .map(|(id, _)| *id)
            .max()
    }

    pub fn streams_open(&self) -> usize {
        lock(&self.streams).len()
    }

    fn route(&self, stream_id: u32, ev: RelayEvent) {
        let mut s = lock(&self.streams);
        let Some(slot) = s.get_mut(&stream_id) else { return };
        let end = matches!(ev, RelayEvent::Closed(..) | RelayEvent::Lost(_));
        let _ = slot.tx.send(ev);
        if end {
            s.remove(&stream_id);
        }
    }

    /// Ends every relayed stream with `reason`, and every request in flight. `open` turns false
    /// under each lock first, so nothing can be added after the drain.
    fn end_all(&self, why: LostReason, offline: &str) {
        {
            let mut s = lock(&self.streams);
            self.open.store(false, Ordering::Relaxed);
            for (_, slot) in s.drain() {
                let _ = slot.tx.send(RelayEvent::Lost(why));
            }
        }
        {
            let mut p = lock(&self.pending);
            self.open.store(false, Ordering::Relaxed);
            for (_, (_, tx)) in p.drain() {
                let _ = tx.send(Err(LinkError::Lost));
            }
        }
        tracing::debug!("link {} ended: {offline}", &self.session_id[..11]);
    }

    /// Ends the link for a [`Refusal`] found after it authenticated.
    fn refuse(&self, r: Refusal) {
        match r {
            Refusal::Revoked => self.revoke(),
            other => {
                let (code, why) = other.close();
                self.close_with(code, why);
            }
        }
    }

    /// Revokes the link (owner or self revoke): signed `revoked`, close 4403.
    pub fn revoke(&self) {
        let _ = self.cmd.send(Cmd::Revoke);
    }

    pub fn close_with(&self, code: u16, why: &'static str) {
        let _ = self.cmd.send(Cmd::Close(code, why));
    }

    /// The owner rebound the machine to this link's core.
    pub fn resume(&self) {
        let _ = self.cmd.send(Cmd::Resume);
    }
}

/// The owner accepted the machine (review): a live link that waited is bound and routed now, and
/// the connector is asked for a snapshot (what it sent before the review was not kept).
pub fn reviewed(st: &AppState, link: &Arc<Link>) {
    if link.is_open() && link.held().is_none() {
        bind(st, link);
        request_snapshot(link);
    }
    // Its preferences now count (S12 review): a push, through its actor (after its hello.ack).
    link.reviewed.store(true, Ordering::SeqCst);
    // What it sent before the review was for the preview only (S13).
    *lock(&link.unreviewed) = crate::import::Unreviewed::default();
    link.queue_prefs();
}

/// Asks the connector for a fresh snapshot sequence (`sync.snapshot`), in the background.
fn request_snapshot(link: &Arc<Link>) {
    let link = link.clone();
    tokio::spawn(async move {
        let client = owner_client(&link.session_id, "Hub");
        if let Err(e) = link.request("sync.snapshot", None, db::now_ms(), &client, json!({})).await {
            tracing::debug!("sync.snapshot on {}: {e:?}", &link.session_id[..11]);
        }
    });
}

/// The client reference of an owner request that names no client (a REST call): a stable
/// client id derived from the Hub session, its session tag and the browser label.
pub fn owner_client(session_id: &str, label: &str) -> rea_protocol::wire_connector::ClientRef {
    let mut r = [0u8; 16];
    r.copy_from_slice(&ids::sha256(format!("rea-owner-client\n{session_id}").as_bytes())[..16]);
    rea_protocol::wire_connector::ClientRef { client_id: ids::encode_id(ids::IdKind::Client, r), session: ids::session_tag(session_id), device_id: None, label: label.to_owned() }
}

/// The connector's policy allows Needs You answers (remote access, `agent_answer` and `control`).
pub fn answers_allowed(p: &Policy) -> bool {
    p.remote_access && p.capabilities.agent_answer && p.capabilities.control
}

/// A browser tab's client reference.
pub fn client_ref(client_id: &str, session_id: &str, label: &str) -> rea_protocol::wire_connector::ClientRef {
    rea_protocol::wire_connector::ClientRef { client_id: client_id.to_owned(), session: ids::session_tag(session_id), device_id: None, label: label.to_owned() }
}

// ---- the upgrade --------------------------------------------------------------------------------

fn plain(status: StatusCode, code: &str, message: &str) -> Response {
    crate::api_v2::fail(status, code, message, Value::Null)
}

fn header_has_token(headers: &HeaderMap, name: header::HeaderName, token: &str) -> bool {
    headers.get_all(name).iter().filter_map(|v| v.to_str().ok()).flat_map(|v| v.split(',')).any(|t| t.trim().eq_ignore_ascii_case(token))
}

/// `GET /api/v2/connector`.
pub async fn endpoint(State(st): State<AppState>, ConnectInfo(peer): ConnectInfo<SocketAddr>, mut req: Request<Body>) -> Response {
    let headers = req.headers().clone();
    if let Err(r) = crate::api_v2::device_route(&st, &headers, None) {
        return r;
    }
    let ip = proxy::of(&st.cfg, peer, &headers);
    if !st.links.admit_upgrade(ip, db::now_ms()) {
        return plain(StatusCode::TOO_MANY_REQUESTS, "rate_limited", "Too many connector connections from this address; wait a minute");
    }
    if !header_has_token(&headers, header::SEC_WEBSOCKET_PROTOCOL, rea_protocol::CONNECTOR_PROTOCOL) {
        return plain(StatusCode::BAD_REQUEST, "protocol_required", "Sec-WebSocket-Protocol rea-connector.v1 is required");
    }
    let key = headers.get(header::SEC_WEBSOCKET_KEY).map(|k| k.as_bytes().to_vec());
    let upgrade_ok = header_has_token(&headers, header::CONNECTION, "upgrade")
        && header_has_token(&headers, header::UPGRADE, "websocket")
        && headers.get(header::SEC_WEBSOCKET_VERSION).and_then(|v| v.to_str().ok()) == Some("13");
    let on_upgrade = req.extensions_mut().remove::<hyper::upgrade::OnUpgrade>();
    let (Some(key), true, Some(on_upgrade)) = (key, upgrade_ok, on_upgrade) else {
        return plain(StatusCode::UPGRADE_REQUIRED, "upgrade_required", "This route is a rea-connector.v1 WebSocket");
    };
    // At most 64 sockets wait for their proof at once, Hub-wide.
    let Ok(permit) = st.links.preauth.clone().try_acquire_owned() else {
        return plain(StatusCode::SERVICE_UNAVAILABLE, "busy", "Too many connector handshakes at once; try again shortly");
    };
    let ip_s = ip.to_string();
    tokio::spawn(async move {
        let upgraded = match on_upgrade.await {
            Ok(u) => u,
            Err(e) => {
                tracing::debug!("connector upgrade failed: {e}");
                return;
            }
        };
        let (io, budget) = Capped::new(TokioIo::new(upgraded), PREAUTH_READ_BUDGET);
        let ws = WebSocketStream::from_raw_socket(io, Role::Server, Some(preauth_config())).await;
        run(st, ws, budget, permit, ip_s).await;
    });
    let mut res = Response::new(Body::empty());
    *res.status_mut() = StatusCode::SWITCHING_PROTOCOLS;
    let h = res.headers_mut();
    h.insert(header::CONNECTION, HeaderValue::from_static("upgrade"));
    h.insert(header::UPGRADE, HeaderValue::from_static("websocket"));
    if let Ok(v) = HeaderValue::from_str(&tokio_tungstenite::tungstenite::handshake::derive_accept_key(&key)) {
        h.insert(header::SEC_WEBSOCKET_ACCEPT, v);
    }
    h.insert(header::SEC_WEBSOCKET_PROTOCOL, HeaderValue::from_static(rea_protocol::CONNECTOR_PROTOCOL));
    res
}

// ---- the handshake ---------------------------------------------------------------------------------

type Sink = SplitSink<Ws, Message>;
type Source = SplitStream<Ws>;

/// Before the proof verified: a 4 KiB read buffer, and no frame or message over 4 KiB, so a
/// peer that announces a large frame makes the Hub reserve at most that (tungstenite reserves
/// a frame's announced length as soon as it parsed the header).
fn preauth_config() -> WebSocketConfig {
    WebSocketConfig::default()
        .read_buffer_size(PREAUTH_READ_BUFFER)
        .max_message_size(Some(limits::CONNECTOR_PREAUTH_MAX_TEXT))
        .max_frame_size(Some(limits::CONNECTOR_PREAUTH_MAX_TEXT))
}

/// An authenticated link: text up to 1 MiB.
fn link_config() -> WebSocketConfig {
    WebSocketConfig::default().read_buffer_size(64 * 1024).max_message_size(Some(limits::CONNECTOR_MAX_TEXT)).max_frame_size(Some(limits::CONNECTOR_MAX_TEXT))
}

fn text_of(m: &HubMsg) -> Message {
    Message::Text(serde_json::to_string(m).expect("serializable").into())
}

async fn send_now(sink: &mut Sink, m: &HubMsg) -> bool {
    matches!(tokio::time::timeout(Duration::from_secs(10), sink.send(text_of(m))).await, Ok(Ok(())))
}

async fn close_now(sink: &mut Sink, code: u16, why: &str) {
    let frame = CloseFrame { code: CloseCode::from(code), reason: why.to_owned().into() };
    let _ = tokio::time::timeout(Duration::from_secs(1), sink.send(Message::Close(Some(frame)))).await;
    let _ = tokio::time::timeout(Duration::from_secs(1), sink.close()).await;
}

/// The next text message before `deadline`, at most `max` bytes. Err: a close code and reason
/// (0 when the peer went away).
async fn next_text(source: &mut Source, deadline: Instant, max: usize, timeout_code: u16) -> Result<String, (u16, &'static str)> {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let m = match tokio::time::timeout(left, source.next()).await {
            Err(_) => return Err((timeout_code, "timed out")),
            Ok(None) | Ok(Some(Err(WsError::ConnectionClosed | WsError::AlreadyClosed))) => return Err((0, "closed")),
            // Before authentication an oversized message is an authentication failure (4401).
            Ok(Some(Err(WsError::Capacity(_)))) => return Err((if max < limits::CONNECTOR_MAX_TEXT { timeout_code } else { close::TOO_LARGE }, "too large")),
            Ok(Some(Err(_))) => return Err((timeout_code, "read failed")),
            Ok(Some(Ok(m))) => m,
        };
        match m {
            Message::Text(t) if t.len() > max => return Err((timeout_code, "too large")),
            Message::Text(t) => return Ok(t.as_str().to_owned()),
            Message::Ping(_) | Message::Pong(_) | Message::Frame(_) => continue,
            Message::Close(_) => return Err((0, "closed")),
            Message::Binary(_) => return Err((timeout_code, "binary before authentication")),
        }
    }
}

/// The device after its proof: its row, the key that verified, its machine.
struct Proven {
    device: devices::DeviceRow,
    used: KeyUsed,
    machine_id: String,
    device_nonce: String,
}

/// Checks `auth.proof` against this socket's challenge. Err: close code and reason (4403 with a
/// signed `revoked` to send first).
fn check_proof(st: &AppState, hub_nonce: &str, p: &AuthProof, now: u64) -> Result<Proven, (u16, &'static str, Option<String>)> {
    let auth_fail = |why: &'static str| (close::AUTH, why, None);
    if !ids::is_id(ids::IdKind::Device, &p.device_id) {
        return Err(auth_fail(reason::UNKNOWN_DEVICE));
    }
    let d = match st.devices.get(&p.device_id) {
        Ok(Some(d)) => d,
        Ok(None) => return Err(auth_fail(reason::UNKNOWN_DEVICE)),
        Err(e) => {
            tracing::warn!("connector auth: {e:#}");
            return Err(auth_fail(reason::BAD_SIGNATURE));
        }
    };
    // The signature first (current key, else the previous one until prev_valid_until): only the
    // device itself learns that it is revoked or expired.
    let cur = ids::b64u_encode(&d.pubkey);
    let used = match auth::verify_proof(&cur, &st.hub.id, hub_nonce, p, now) {
        Ok(()) => KeyUsed::Current,
        Err(auth::AuthError::Stale) => return Err(auth_fail(reason::BAD_SIGNATURE)),
        Err(_) => match (&d.prev_pubkey, d.prev_valid_until) {
            (Some(prev), Some(until)) if now < until && auth::verify_proof(&ids::b64u_encode(prev), &st.hub.id, hub_nonce, p, now).is_ok() => KeyUsed::Previous,
            _ => return Err(auth_fail(reason::BAD_SIGNATURE)),
        },
    };
    match devices::check_live(&d, now) {
        Err(DeviceError::Revoked) => {
            let sig = auth::sign_revoked(st.hub.key.pair(), &st.hub.id, &p.device_id, &p.device_nonce);
            return Err((close::REVOKED, reason::REVOKED, Some(sig)));
        }
        Err(_) => return Err(auth_fail(reason::CREDENTIAL_EXPIRED)),
        Ok(()) => {}
    }
    // (Read first: the database lock must not be held while a revive takes it.)
    let found = devices::machine_of(&st.db.lock(), &p.device_id);
    let machine_id = match found {
        Ok(Some(m)) => m,
        // Its machine was forgotten while it stayed paired: it comes back as `pending_review`
        // with the same id (S13; MACHINE-REGISTRY "Duplicates, merge, forget"), never silently.
        Ok(None) => match revive(st, &p.device_id, now) {
            Ok(Some(m)) => {
                tracing::info!("connector {}: its forgotten machine {m} is back for review", p.device_id);
                publish_machine(st, &m);
                let _ = st.notices.send(Notice::Machine(m.clone()));
                m
            }
            Ok(None) => return Err((close::CONFLICT, "machine_forgotten", None)),
            Err(e) => {
                tracing::warn!("connector {}: revive: {e:#}", p.device_id);
                return Err((close::CONFLICT, "machine_forgotten", None));
            }
        },
        Err(_) => return Err((close::CONFLICT, "machine_forgotten", None)),
    };
    Ok(Proven { device: d, used, machine_id, device_nonce: p.device_nonce.clone() })
}

/// A paired device whose machine was forgotten: that machine back as `pending_review` (S13).
fn revive(st: &AppState, device_id: &str, now: u64) -> anyhow::Result<Option<String>> {
    machines::revive_for_device(&mut st.db.lock(), device_id, now)
}

/// Why an authenticated device may not keep (or get) a link now. The proof is checked once;
/// a revoke, an expiry or connectors turned off after it are found by re-reading the database:
/// before the hello is answered, right after the link is registered (so a revoke that committed
/// before that point is seen here and one after it finds the link through its notice), on a lost
/// notice, and every 30 s.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Refusal {
    Revoked,
    Expired,
    Unknown,
    Disabled,
}

impl Refusal {
    fn close(self) -> (u16, &'static str) {
        match self {
            Refusal::Revoked => (close::REVOKED, reason::REVOKED),
            Refusal::Expired => (close::AUTH, reason::CREDENTIAL_EXPIRED),
            Refusal::Unknown => (close::AUTH, reason::UNKNOWN_DEVICE),
            Refusal::Disabled => (close::DISABLED, "connectors disabled"),
        }
    }
}

fn refusal(st: &AppState, device_id: &str, now: u64) -> Option<Refusal> {
    if !crate::api_v2::connectors_active(st) {
        return Some(Refusal::Disabled);
    }
    match st.devices.get(device_id) {
        Ok(Some(d)) => match devices::check_live(&d, now) {
            Ok(()) => None,
            Err(DeviceError::Revoked) => Some(Refusal::Revoked),
            Err(_) => Some(Refusal::Expired),
        },
        Ok(None) => Some(Refusal::Unknown),
        Err(e) => {
            tracing::warn!("connector {device_id}: device re-check: {e:#}");
            None
        }
    }
}

/// Every live link against the database (a lost notice, and every 30 s).
fn recheck_links(st: &AppState) {
    let now = db::now_ms();
    for l in st.links.all() {
        if let Some(r) = refusal(st, &l.device_id, now) {
            tracing::info!("connector link {}: {r:?} on re-check", &l.session_id[..11]);
            l.refuse(r);
        }
    }
}

/// How a hello's core relates to the machine.
#[derive(Debug, PartialEq, Eq)]
pub enum Identity {
    Same,
    /// Another machine holds that core id (another device, the Hub container, a Hub-SSH line).
    Conflict(String),
    /// New to the Hub: hold until the owner rebinds.
    Changed,
}

pub fn identity(db: &rusqlite::Connection, machine: &machines::MachineRow, core_id: &str) -> anyhow::Result<Identity> {
    if machine.core_id.as_deref() == Some(core_id) {
        return Ok(Identity::Same);
    }
    match machines::holder_of_core(db, core_id)? {
        Some(other) if other != machine.id => Ok(Identity::Conflict(other)),
        _ => Ok(Identity::Changed),
    }
}

async fn run(st: AppState, ws: Ws, budget: Arc<AtomicUsize>, permit: OwnedSemaphorePermit, ip: String) {
    let (mut sink, mut source) = ws.split();
    let now = db::now_ms();
    // 1. auth.challenge; 2. auth.proof within 10 s.
    let challenge = auth::sign_challenge(st.hub.key.pair(), &st.hub.id, now);
    if !send_now(&mut sink, &HubMsg::AuthChallenge(challenge.clone())).await {
        return;
    }
    let deadline = Instant::now() + Duration::from_millis(limits::CONNECTOR_PREAUTH_MS);
    let text = match next_text(&mut source, deadline, limits::CONNECTOR_PREAUTH_MAX_TEXT, close::AUTH).await {
        Ok(t) => t,
        Err((0, _)) => return,
        Err((code, why)) => return close_now(&mut sink, code, why).await,
    };
    let proof = match rea_protocol::wire_connector::parse_text::<ConnectorMsg>(&text, limits::CONNECTOR_PREAUTH_MAX_TEXT) {
        Ok(ConnectorMsg::AuthProof(p)) => p,
        _ => return close_now(&mut sink, close::AUTH, "expected auth.proof").await,
    };
    let now = db::now_ms();
    let proven = match check_proof(&st, &challenge.hub_nonce, &proof, now) {
        Ok(p) => p,
        Err((code, why, sig)) => {
            if let Some(sig) = sig {
                let _ = send_now(&mut sink, &HubMsg::Revoked(RevokedMsg { sig: Some(sig) })).await;
            }
            tracing::info!("connector {}: refused {} ({why})", ip, &proof.device_id.get(..11).unwrap_or(""));
            return close_now(&mut sink, code, why).await;
        }
    };
    // Authenticated: the read cap is lifted (the hello may name many roots) and the socket is
    // rebuilt with the link's limits. Nothing the device sent is lost: it sends its hello only
    // after our welcome (a peer that pipelines anything after its proof breaks the protocol).
    budget.store(usize::MAX, Ordering::Relaxed);
    drop(permit);
    let ws = match sink.reunite(source) {
        Ok(ws) => ws,
        Err(_) => return,
    };
    let ws = WebSocketStream::from_raw_socket(ws.into_inner(), Role::Server, Some(link_config())).await;
    let (mut sink, mut source) = ws.split();
    let session_id = ids::new_id(ids::IdKind::ConnectorSession);
    let device_id = proven.device.id.clone();
    let welcome = Welcome {
        session_id: session_id.clone(),
        machine_id: proven.machine_id.clone(),
        hub_epoch: st.bus.epoch().to_owned(),
        server_time_ms: db::now_ms(),
        heartbeat_ms: limits::HEARTBEAT_MS,
        limits: LinkLimits::default(),
        hub_sig2: auth::sign_welcome(st.hub.key.pair(), &st.hub.id, &proven.device_nonce, &session_id, &proven.machine_id),
    };
    if !send_now(&mut sink, &HubMsg::Welcome(welcome)).await {
        return;
    }
    // 3. hello within 10 s.
    let deadline = Instant::now() + Duration::from_millis(limits::CONNECTOR_PREAUTH_MS);
    let text = match next_text(&mut source, deadline, limits::CONNECTOR_MAX_TEXT, close::BAD_MESSAGE).await {
        Ok(t) => t,
        Err((0, _)) => return,
        Err((code, why)) => return close_now(&mut sink, code, why).await,
    };
    let hello = match rea_protocol::wire_connector::parse_text::<ConnectorMsg>(&text, limits::CONNECTOR_MAX_TEXT).and_then(|mut m| m.normalize_inbound().map(|_| m)) {
        Ok(ConnectorMsg::Hello(h)) => *h,
        Ok(_) => return close_now(&mut sink, close::BAD_MESSAGE, "expected hello").await,
        Err(e) => return close_now(&mut sink, e.close_code(), "bad hello").await,
    };
    if hello.protocol != rea_protocol::CONNECTOR_PROTOCOL || hello.core.generation != rea_protocol::hc::GENERATION || semver(&hello.core.version) < semver(rea_protocol::wire_connector::MIN_CORE_VERSION) {
        return close_now(&mut sink, close::UPGRADE_REQUIRED, reason::UPGRADE_REQUIRED).await;
    }
    // The device again (up to 10 s passed since its proof): a revoke, an expiry or connectors
    // turned off meanwhile end it here, before anything about its machine is written.
    let now = db::now_ms();
    if let Some(r) = refusal(&st, &device_id, now) {
        if r == Refusal::Revoked {
            let sig = auth::sign_revoked(st.hub.key.pair(), &st.hub.id, &device_id, &proven.device_nonce);
            let _ = send_now(&mut sink, &HubMsg::Revoked(RevokedMsg { sig: Some(sig) })).await;
        }
        tracing::info!("connector {ip}: {device_id} refused at hello ({r:?})");
        let (code, why) = r.close();
        return close_now(&mut sink, code, why).await;
    }
    // Machine binding.
    let machine = machines::get(&st.db.lock(), &proven.machine_id);
    let machine = match machine {
        Ok(Some(m)) => m,
        _ => return close_now(&mut sink, close::CONFLICT, "machine_forgotten").await,
    };
    let ident = identity(&st.db.lock(), &machine, &hello.core.id);
    let ident = match ident {
        Ok(i) => i,
        Err(e) => {
            tracing::warn!("connector identity: {e:#}");
            return close_now(&mut sink, close::GOING_AWAY, "internal").await;
        }
    };
    let actor = format!("device:{device_id}");
    let hold = match &ident {
        Identity::Conflict(other) => {
            let _ = db::audit(&st.db.lock(), &Audit { event: "identity_conflict", detail: &format!("{device_id} reported core {} held by {other}", hello.core.id), actor: &actor, machine_id: Some(&machine.id), ip: &ip });
            tracing::warn!("connector {device_id}: its core is another machine's ({other}); closed 4409");
            return close_now(&mut sink, close::CONFLICT, reason::IDENTITY_CONFLICT).await;
        }
        Identity::Changed => {
            let note = format!("core_id_changed:{}", hello.core.id);
            let changed = machines::hold_identity(&st.db.lock(), &machine.id, &note, now).unwrap_or(false);
            if changed {
                let _ = db::audit(&st.db.lock(), &Audit { event: "machine_identity_conflict", detail: &note, actor: &actor, machine_id: Some(&machine.id), ip: &ip });
                publish_machine(&st, &machine.id);
            }
            Some(reason::CORE_IDENTITY_CHANGED.to_owned())
        }
        Identity::Same => None,
    };
    // The link is live from here: the writer owns the sink.
    let (out_tx, out_rx) = mpsc::channel::<Out>(OUT_QUEUE);
    let writer = tokio::spawn(write_loop(sink, out_rx));
    let (cmd_tx, cmd_rx) = mpsc::unbounded_channel();
    let enforced = machines::connector_lease_enforced(hello.desktop_lease_support, &hello.app_version);
    let link = Arc::new(Link {
        device_id: device_id.clone(),
        machine_id: machine.id.clone(),
        session_id: session_id.clone(),
        ip: ip.clone(),
        since_ms: now,
        core_id: hello.core.id.clone(),
        device_nonce: proven.device_nonce.clone(),
        held: Mutex::new(hold.clone()),
        policy: Mutex::new(hello.policy.clone()),
        enforced,
        hello: HelloFacts { connector_version: hello.connector_version.clone(), app_version: hello.app_version.clone(), core_version: hello.core.version.clone(), hostname: hello.hostname.clone(), adapters: hello.adapters.clone() },
        out: out_tx,
        cmd: cmd_tx,
        next_req: AtomicU64::new(1),
        next_stream: AtomicU32::new(1),
        pending: Mutex::new(HashMap::new()),
        streams: Mutex::new(HashMap::new()),
        ops: Mutex::new(Bucket::new(limits::OPS_PER_SEC, limits::OPS_BURST)),
        out_budget: Mutex::new(Bucket::new(OUT_BUDGET_PER_SEC, OUT_BUDGET_BURST)),
        credit_due: AtomicBool::new(false),
        open: AtomicBool::new(true),
        acked: AtomicBool::new(false),
        reviewed: AtomicBool::new(false),
        prefs_due: AtomicBool::new(false),
        unreviewed: Mutex::new(crate::import::Unreviewed::default()),
        stats: Mutex::new(Stats::default()),
    });
    if let Some(old) = st.links.register(link.clone()) {
        old.close_with(close::CONFLICT, reason::SUPERSEDED);
    }
    // Registered: read the device once more. `Devices::revoke` commits before it sends its
    // notice, so a revoke (or connectors turned off) that this read does not see finds the
    // link registered and cuts it through the notice; nothing in between goes unseen.
    let refused = refusal(&st, &device_id, db::now_ms());
    let mut actor = Actor {
        st: st.clone(),
        link: link.clone(),
        snap: None,
        assembler: DocAssembler::default(),
        msgs_in: Bucket::new(limits::MSGS_PER_SEC, limits::MSGS_BURST),
        bin_in: Bucket::new(BINARY_PER_SEC, BINARY_BURST),
        prefs_in: Bucket::new(limits::PREFS_LOCAL_PER_SEC, limits::PREFS_LOCAL_BURST),
        prefs_log: PrefsLog::default(),
        last_rx: Instant::now(),
        last_ping: Instant::now(),
        cache_dirty: false,
        cache_written: None,
        bye: None,
    };
    let end = match refused {
        // Nothing of this link was used: no hello.ack, not online, its core not bound.
        Some(r) => {
            tracing::info!("connector link {} refused after hello ({r:?})", &session_id[..11]);
            if r == Refusal::Revoked {
                let sig = auth::sign_revoked(st.hub.key.pair(), &st.hub.id, &link.device_id, &link.device_nonce);
                link.send(&HubMsg::Revoked(RevokedMsg { sig: Some(sig) }));
            }
            let (code, why) = r.close();
            End::Close(code, why.into())
        }
        None => {
            on_connected(&st, &link, &hello, proven.used, now);
            let first = match &hold {
                Some(r) => HubMsg::Hold(rea_protocol::wire_connector::Reason { reason: r.clone() }),
                None => HubMsg::HelloAck(Empty {}),
            };
            link.send(&first);
            after_first(&st, &link);
            tracing::info!("connector link {} online (device {device_id}, machine {}, held: {})", &session_id[..11], machine.id, hold.is_some());
            actor.run(&mut source, cmd_rx, &writer).await
        }
    };
    // Cleanup: the link is closed for new requests, the writer sends the close (after anything
    // queued, such as `revoked`) and stops, and whatever waited on the link ends.
    link.open.store(false, Ordering::Relaxed);
    let (code, why) = match &end {
        End::Close(code, why) => (*code, why.clone()),
        End::Gone(_) => (close::NORMAL, String::new()),
    };
    if link.out.try_send(Out::Close(code, why)).is_err() {
        writer.abort();
    }
    let lost = match &end {
        End::Close(c, _) if *c == close::REVOKED => LostReason::MachineRevoked,
        End::Close(c, _) if *c == close::GOING_AWAY && *st.shutdown.borrow() => LostReason::HubRestart,
        _ => LostReason::MachineOffline,
    };
    link.end_all(lost, "the desktop link closed");
    // The close handshake: what the peer still sends is read and dropped until its own close (at
    // most 1 s), so unread input does not turn our close frame into a connection reset.
    if matches!(end, End::Close(..)) {
        let _ = tokio::time::timeout(Duration::from_secs(1), async {
            while let Some(Ok(m)) = source.next().await {
                if matches!(m, Message::Close(_)) {
                    break;
                }
            }
        })
        .await;
    }
    let _ = tokio::time::timeout(Duration::from_secs(2), writer).await;
    on_disconnected(&st, &link, &mut actor, &end);
}

#[derive(Debug)]
enum End {
    /// Close the socket with this code and reason.
    Close(u16, String),
    /// The peer went away (or closed).
    Gone(String),
}

async fn write_loop(mut sink: Sink, mut rx: mpsc::Receiver<Out>) {
    let stall = Duration::from_millis(limits::LINK_DEAD_MS);
    while let Some(o) = rx.recv().await {
        let m = match o {
            Out::Text(t) => Message::Text(t.into()),
            Out::Binary(b) => Message::Binary(b.into()),
            Out::Ping => Message::Ping(Vec::new().into()),
            Out::Close(code, why) => {
                close_now(&mut sink, code, &why).await;
                return;
            }
        };
        if !matches!(tokio::time::timeout(stall, sink.send(m)).await, Ok(Ok(()))) {
            return;
        }
    }
    let _ = tokio::time::timeout(Duration::from_secs(1), sink.close()).await;
}

// ---- connect, bind, disconnect -------------------------------------------------------------------

fn on_connected(st: &AppState, link: &Link, hello: &Hello, used: KeyUsed, now: u64) {
    // TM-31: the machine's lease_enforced follows this hello too (published below).
    machines::note_desktop_lease(&link.machine_id, hello.desktop_lease_support);
    let caps = serde_json::to_string(&hello.policy.capabilities).unwrap_or_else(|_| "{}".into());
    let roots: Vec<Value> = hello.policy.roots.iter().map(|r| json!({"id": r.id, "label": r.label})).collect();
    {
        let db = st.db.lock();
        let _ = db.execute(
            "UPDATE devices SET last_seen = ?1, last_ip = ?2, app_version = ?3, connector_version = ?4, capabilities = ?5 WHERE id = ?6",
            rusqlite::params![now as i64, link.ip, hello.app_version, hello.connector_version, caps, link.device_id],
        );
        // A held link's core is not the machine's: its name and version are not recorded.
        let (core_name, core_version) = match link.held() {
            None => (Some(hello.core.name.as_str()), Some(hello.core.version.as_str())),
            Some(_) => (None, None),
        };
        let _ = db.execute(
            "UPDATE machines SET core_name = COALESCE(?1, core_name), core_version = COALESCE(?2, core_version), os = ?3, arch = ?4, hostname = ?5, app_version = ?6, capabilities = ?7, roots = ?8, last_seen = ?9, rev = rev + 1 WHERE id = ?10",
            rusqlite::params![
                core_name,
                core_version,
                match hello.os {
                    rea_protocol::wire_connector::Os::Linux => "linux",
                    rea_protocol::wire_connector::Os::Windows => "windows",
                },
                hello.arch,
                hello.hostname,
                hello.app_version,
                caps,
                Value::Array(roots).to_string(),
                now as i64,
                link.machine_id
            ],
        );
        // device_connected at most once an hour per device.
        let recent: i64 = db
            .query_row("SELECT COUNT(*) FROM audit WHERE event = 'device_connected' AND actor = ?1 AND ts > ?2", rusqlite::params![format!("device:{}", link.device_id), (db::now_s() as i64) - (limits::DEVICE_CONNECTED_AUDIT_MS / 1000) as i64], |r| r.get(0))
            .unwrap_or(0);
        if recent == 0 {
            let detail = if used == KeyUsed::Previous { "previous key" } else { "" };
            let _ = db::audit(&db, &Audit { event: "device_connected", detail, actor: &format!("device:{}", link.device_id), machine_id: Some(&link.machine_id), ip: &link.ip });
        }
    }
    lock(&st.devices.online).insert(link.device_id.clone());
    let _ = st.notices.send(Notice::Device(link.device_id.clone()));
    publish_machine(st, &link.machine_id);
    st.links.registry_changed();
}

/// The link's core is the machine's: the machine is online, and once the owner accepted it
/// (reviewed) its core is routed and part of the sync state. Until the review its spaces and
/// terminals stay hidden (MACHINE-REGISTRY.md "Migration review"): what the connector sends is
/// not kept, and [`reviewed`] binds it later.
fn bind(st: &AppState, link: &Link) {
    let now = db::now_ms();
    let (changed, reviewed) = {
        let db = st.db.lock();
        let Ok(Some(row)) = machines::get(&db, &link.machine_id) else { return };
        // A revoked machine (or one whose device is revoked) is never bound or routed again.
        if machines::is_revoked(&db, &row).unwrap_or(true) {
            return;
        }
        // The machine's own core is back: a hold left by another core id ends.
        let cleared = machines::clear_identity_hold(&db, &link.machine_id, now).unwrap_or(false);
        let changed = machines::set_state(&db, &link.machine_id, MachineState::Online, None, now).unwrap_or(false) || cleared;
        (changed, row.reviewed)
    };
    if changed {
        publish_machine(st, &link.machine_id);
    }
    let _ = machines::touch_core(&st.db.lock(), &link.core_id, &link.machine_id, now);
    if !reviewed {
        return;
    }
    let p = link.policy();
    forget_hidden_cache(st, &link.machine_id, &p);
    let answering = st.watch.set_connector_core(&link.core_id, &link.machine_id, link.enforced, p.remote_access && p.capabilities.layout_edit, &link.hello.adapters, answers_allowed(&p));
    st.watch.set_online(&link.core_id, true);
    publish_workspace(&st.bus, &st.watch, &link.core_id);
    // Another connector build or policy than the last link's (S11): the items it already had
    // offer other actions now.
    if answering {
        for (core, a) in st.watch.terminal_refs().into_iter().filter(|(c, _)| *c == link.core_id) {
            publish_terminal(st, &core, &a);
        }
    }
}

fn on_disconnected(st: &AppState, link: &Link, actor: &mut Actor, end: &End) {
    st.links.unregister(link);
    let live = st.links.device(&link.device_id);
    let still = live.is_some();
    // The link that replaced this one carries on with the same core (a reconnect): the core stays
    // bound. A replacement that reported another core and is held does not: this core leaves the
    // sync state now (review S7).
    let still_same = live.is_some_and(|l| l.core_id == link.core_id && l.held().is_none());
    if !still {
        lock(&st.devices.online).remove(&link.device_id);
        let _ = st.notices.send(Notice::Device(link.device_id.clone()));
    }
    let now = db::now_ms();
    let _ = st.db.lock().execute("UPDATE devices SET last_seen = ?1 WHERE id = ?2", rusqlite::params![now as i64, link.device_id]);
    if link.held().is_none() && !still_same {
        actor.flush_cache(true);
        if !still {
            let why = match end {
                End::Close(c, _) if *c == close::REVOKED => Some("revoked"),
                End::Gone(_) | End::Close(..) => Some("the desktop link closed"),
            };
            if machines::set_state(&st.db.lock(), &link.machine_id, MachineState::Offline, why, now).unwrap_or(false) {
                publish_machine(st, &link.machine_id);
            }
        }
        unbind(st, &link.core_id);
    }
    st.links.registry_changed();
    match end {
        End::Close(code, why) => tracing::info!("connector link {} closed {code} ({why})", &link.session_id[..11]),
        End::Gone(why) => tracing::info!("connector link {} ended: {why}", &link.session_id[..11]),
    }
}

/// The core leaves the sync state: offline, no terminals, no leases (they come back with the
/// next snapshot).
fn unbind(st: &AppState, core_id: &str) {
    let changed = st.watch.set_online(core_id, false);
    // Answers to its items are `machine_offline` from now on, not `stale_prompt` (S11).
    st.watch.inbox_offline(core_id);
    let (_, removed) = st.watch.replace_terminals(core_id, Vec::new());
    for a in removed {
        publish_removed(st, core_id, &a);
    }
    for a in st.watch.set_control(core_id, ControlDoc::default()) {
        publish_lease(st, core_id, &a);
    }
    if changed {
        publish_workspace(&st.bus, &st.watch, core_id);
    }
}

fn push_registry(st: &AppState, link: &Link) {
    let machines = machines::list(&st.db.lock())
        .unwrap_or_default()
        .into_iter()
        .take(limits::REGISTRY_MAX_ENTRIES)
        .map(|m| RegistryMachine { machine_id: m.id.clone(), display_name: m.display_name.clone(), role: m.role.clone(), state: m.state.clone(), os: m.os.clone(), last_seen: m.last_seen })
        .collect();
    let devices = st
        .devices
        .list()
        .unwrap_or_default()
        .into_iter()
        .filter(|d| d.revoked.is_none())
        .take(limits::REGISTRY_MAX_ENTRIES)
        .map(|d| RegistryDevice { device_id: d.device_id, name: d.name, os: d.os, online: d.online, last_seen: d.last_seen })
        .collect();
    link.send(&HubMsg::Registry(RegistryPush { machines, devices }));
}

/// What follows a link's first message (hello.ack or hold), which is queued: other messages may
/// follow it now. The machine's review is read now (after the link was registered): a review
/// committed later reaches the link through [`reviewed`], which sees it acked. A held link is not
/// bound and gets no registry (its machine's state is not used while held), but it takes part in
/// the shared preferences like any other once its machine is reviewed (they are the owner's): its
/// first push goes out here too (review S12 round 2: it used to wait for the next change
/// anywhere).
fn after_first(st: &AppState, link: &Arc<Link>) {
    link.acked.store(true, Ordering::SeqCst);
    if machines::get(&st.db.lock(), &link.machine_id).ok().flatten().is_some_and(|m| m.reviewed) {
        link.reviewed.store(true, Ordering::SeqCst);
    }
    if link.held().is_none() {
        bind(st, link);
        push_registry(st, link);
    }
    if link.prefs_on() && !push_prefs(st, link) {
        link.close_with(close::HEARTBEAT, NOT_READING);
    }
}

/// The close reason when a message the connector must get cannot be queued (4096 wait: it is not
/// reading), as for `stream.close`.
const NOT_READING: &str = "not reading";

/// The shared preferences (allow-listed keys) as the Hub holds them (S12: `crate::prefs`). False:
/// the push could not be queued (the connector is not reading); the caller ends the link, so the
/// desktop never stays on older values without anyone knowing (review S12 round 3: the push was
/// dropped silently, and its `prefs_due` was already cleared). The next session's hello push
/// brings them.
pub fn push_prefs(st: &AppState, link: &Link) -> bool {
    let s = crate::prefs::state(&st.db.lock());
    let queued = link.send(&HubMsg::Prefs(PrefsPush { values: s.values, revs: s.revs }));
    if !queued {
        tracing::info!("connector link {}: prefs push not queued; closing the link", &link.session_id[..11]);
    }
    queued
}

/// Every link that takes part in the shared preferences ([`Link::prefs_on`]: its hello.ack or hold
/// is out, its machine reviewed) gets them after a change, through its own actor, which reads
/// them when the push goes out: nothing reaches a link before its first message, and no link gets
/// an older state after a newer one (review S12 round 1).
pub fn push_prefs_all(st: &AppState) {
    for l in st.links.all() {
        l.queue_prefs();
    }
}

/// Publishes the lease (and terminal view) of one connector terminal after its `rea.control`
/// entry changed.
fn publish_lease(st: &AppState, core_id: &str, address: &str) {
    let key = format!("{core_id}/{address}");
    match st.watch.connector_lease(core_id, address) {
        Some((info, Some(session))) => {
            let view = rea_protocol::wire_sync::LeaseView { terminal_ref: key.clone(), holder: info.holder.clone(), epoch: info.epoch, enforced: info.enforced };
            st.bus.upsert(Topic::Leases, &key, info.epoch, serde_json::to_value(view).expect("serializable"), Some(session));
        }
        _ => {
            st.bus.delete(Topic::Leases, &key);
        }
    }
    publish_terminal(st, core_id, address);
}

// ---- the actor ------------------------------------------------------------------------------------

struct SnapAccum {
    snap: u32,
    terminals: Vec<TerminalFacts>,
}

/// The Hub's log lines about a link's `prefs.local`: refusals are answered, not a protocol error,
/// so a paired connector could repeat them within its 5 a second for as long as it likes. One
/// summary for the first message with refused changes and one line for the first message before
/// the owner's review, per link session (review S12 round 3: it was one warning per refused
/// change, about 70 lines a second). The answers and the audit are unchanged.
#[derive(Debug, Default)]
struct PrefsLog {
    refused: bool,
    unreviewed: bool,
    /// Tests: lines written.
    #[cfg(test)]
    lines: usize,
}

impl PrefsLog {
    fn refused(&mut self, device_id: &str, count: usize) {
        if !std::mem::replace(&mut self.refused, true) {
            tracing::warn!(
                "connector {device_id}: prefs.local refused {count} change(s) (not a shared settings key, a value the desktop refuses, or a key named twice); answered with the Hub's values. Further refusals on this link are not logged"
            );
            self.wrote();
        }
    }

    fn unreviewed(&mut self, device_id: &str) {
        if !std::mem::replace(&mut self.unreviewed, true) {
            tracing::info!("connector {device_id}: prefs.local before the owner reviewed its machine; nothing stored (not logged again on this link)");
            self.wrote();
        }
    }

    fn wrote(&mut self) {
        #[cfg(test)]
        {
            self.lines += 1;
        }
    }
}

struct Actor {
    st: AppState,
    link: Arc<Link>,
    snap: Option<SnapAccum>,
    assembler: DocAssembler,
    msgs_in: Bucket,
    bin_in: Bucket,
    /// `prefs.local` messages (S12): a few a second; over the burst closes 4429.
    prefs_in: Bucket,
    /// What this link logged about `prefs.local` (once each per link).
    prefs_log: PrefsLog,
    last_rx: Instant,
    last_ping: Instant,
    cache_dirty: bool,
    cache_written: Option<Instant>,
    bye: Option<String>,
}

impl Actor {
    async fn run(&mut self, source: &mut Source, mut cmd_rx: mpsc::UnboundedReceiver<Cmd>, writer: &tokio::task::JoinHandle<()>) -> End {
        let mut tick = tokio::time::interval(Duration::from_millis(500));
        tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut credit_tick = tokio::time::interval(CREDIT_RETRY);
        credit_tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
        let mut shutdown = self.st.shutdown.subscribe();
        if *shutdown.borrow() {
            return End::Close(close::GOING_AWAY, "hub stopping".into());
        }
        loop {
            let r: Option<End> = tokio::select! {
                m = source.next() => self.on_frame(m),
                Some(c) = cmd_rx.recv() => self.on_cmd(c),
                _ = tick.tick() => self.on_tick(writer),
                // Credit that did not fit the outbound budget (or the queue) is retried.
                _ = credit_tick.tick(), if self.link.credit_due.load(Ordering::Relaxed) => {
                    self.link.flush_credits();
                    None
                }
                _ = shutdown.changed() => Some(End::Close(close::GOING_AWAY, "hub stopping".into())),
            };
            if let Some(end) = r {
                return end;
            }
        }
    }

    fn on_cmd(&mut self, c: Cmd) -> Option<End> {
        match c {
            Cmd::Revoke => {
                let sig = auth::sign_revoked(self.st.hub.key.pair(), &self.st.hub.id, &self.link.device_id, &self.link.device_nonce);
                self.link.send(&HubMsg::Revoked(RevokedMsg { sig: Some(sig) }));
                Some(End::Close(close::REVOKED, reason::REVOKED.into()))
            }
            Cmd::Close(code, why) => Some(End::Close(code, why.into())),
            Cmd::Resume => {
                *lock(&self.link.held) = None;
                self.link.send(&HubMsg::Resume(Empty {}));
                bind(&self.st, &self.link);
                push_registry(&self.st, &self.link);
                if self.link.prefs_on() && !push_prefs(&self.st, &self.link) {
                    return Some(End::Close(close::HEARTBEAT, NOT_READING.into()));
                }
                // The Hub learns the core again: a snapshot.
                request_snapshot(&self.link);
                None
            }
            Cmd::Registry => {
                push_registry(&self.st, &self.link);
                None
            }
            Cmd::Prefs => {
                self.link.prefs_due.store(false, Ordering::SeqCst);
                if self.link.prefs_on() && !push_prefs(&self.st, &self.link) {
                    return Some(End::Close(close::HEARTBEAT, NOT_READING.into()));
                }
                None
            }
        }
    }

    fn on_tick(&mut self, writer: &tokio::task::JoinHandle<()>) -> Option<End> {
        if writer.is_finished() {
            return Some(End::Gone("the writer stopped (the connector is not reading)".into()));
        }
        if self.last_rx.elapsed() >= Duration::from_millis(limits::LINK_DEAD_MS) {
            return Some(End::Close(close::HEARTBEAT, "heartbeat timeout".into()));
        }
        if self.last_ping.elapsed() >= Duration::from_millis(limits::HEARTBEAT_MS) {
            self.last_ping = Instant::now();
            self.link.send(&HubMsg::Ping(Ts { ts: db::now_ms() }));
            let _ = self.link.out.try_send(Out::Ping);
        }
        self.flush_cache(false);
        None
    }

    fn protocol(&self, code: u16, why: impl std::fmt::Display) -> Option<End> {
        tracing::info!("connector link {}: closing {code} ({why})", &self.link.session_id[..11]);
        Some(End::Close(code, match code {
            close::RATE => "rate limit".into(),
            close::TOO_LARGE => "too large".into(),
            _ => "bad message".into(),
        }))
    }

    fn on_frame(&mut self, m: Option<Result<Message, WsError>>) -> Option<End> {
        self.last_rx = Instant::now();
        let m = match m {
            None => return Some(End::Gone("closed".into())),
            Some(Err(WsError::Capacity(_))) => return self.protocol(close::TOO_LARGE, "a message over 1 MiB"),
            Some(Err(e)) => return Some(End::Gone(e.to_string())),
            Some(Ok(m)) => m,
        };
        match m {
            Message::Text(t) => {
                if !self.msgs_in.take() {
                    return self.protocol(close::RATE, "over 300 messages per second");
                }
                let msg = match rea_protocol::wire_connector::parse_text::<ConnectorMsg>(t.as_str(), limits::CONNECTOR_MAX_TEXT).and_then(|mut m| m.normalize_inbound().map(|_| m)) {
                    Ok(m) => m,
                    Err(e) => return self.protocol(e.close_code(), e),
                };
                self.on_msg(msg)
            }
            Message::Binary(b) => {
                if !self.bin_in.take() {
                    return self.protocol(close::RATE, "over 4000 DATA frames per second");
                }
                match decode_data(&b) {
                    Ok((stream_id, payload)) => {
                        self.link.deliver(stream_id, payload);
                        None
                    }
                    Err(e) => self.protocol(e.close_code(), e),
                }
            }
            Message::Close(_) => Some(End::Gone(self.bye.clone().unwrap_or_else(|| "closed by the connector".into()))),
            _ => None,
        }
    }

    fn held(&self) -> bool {
        self.link.held().is_some()
    }

    fn on_msg(&mut self, msg: ConnectorMsg) -> Option<End> {
        match msg {
            ConnectorMsg::AuthProof(_) | ConnectorMsg::Hello(_) => return self.protocol(close::BAD_MESSAGE, "handshake message after hello"),
            ConnectorMsg::Res(r) => {
                let waiter = lock(&self.link.pending).remove(&r.id);
                if let Some((_, tx)) = waiter {
                    let _ = tx.send(Ok(r));
                }
            }
            ConnectorMsg::Ping(Ts { ts }) => {
                self.link.send(&HubMsg::Pong(Ts { ts }));
            }
            ConnectorMsg::Pong(Ts { ts }) => {
                let now = db::now_ms();
                if ts <= now {
                    lock(&self.link.stats).rtt_ms = Some(now - ts);
                }
            }
            ConnectorMsg::Bye(r) => self.bye = Some(r.reason),
            ConnectorMsg::PolicyChanged(p) => {
                *lock(&self.link.policy) = p.policy.clone();
                let caps = serde_json::to_string(&p.policy.capabilities).unwrap_or_else(|_| "{}".into());
                let roots: Vec<Value> = p.policy.roots.iter().map(|r| json!({"id": r.id, "label": r.label})).collect();
                let db = self.st.db.lock();
                let _ = db.execute("UPDATE machines SET capabilities = ?1, roots = ?2, rev = rev + 1 WHERE id = ?3", rusqlite::params![caps, Value::Array(roots).to_string(), self.link.machine_id]);
                let _ = db.execute("UPDATE devices SET capabilities = ?1 WHERE id = ?2", rusqlite::params![caps, self.link.device_id]);
                drop(db);
                publish_machine(&self.st, &self.link.machine_id);
                // Layout edits on or off: the workspace is editable or read-only on the web.
                if !self.held() && self.st.watch.set_layout_edit(&self.link.core_id, p.policy.remote_access && p.policy.capabilities.layout_edit) {
                    publish_workspace(&self.st.bus, &self.st.watch, &self.link.core_id);
                }
                // Answers on or off (S11): every inbox item of this core changes its actions.
                if !self.held() && self.st.watch.set_answers(&self.link.core_id, answers_allowed(&p.policy)) {
                    for (core, a) in self.st.watch.terminal_refs().into_iter().filter(|(c, _)| *c == self.link.core_id) {
                        publish_terminal(&self.st, &core, &a);
                    }
                }
                // View consent withdrawn: the Hub stops serving its copy of this layout.
                forget_hidden_cache(&self.st, &self.link.machine_id, &p.policy);
            }
            ConnectorMsg::DeviceRotate(r) => match self.st.devices.rotate(&self.st.hub.id, &self.link.device_id, &r, db::now_ms()) {
                Ok(()) => {
                    self.link.send(&HubMsg::RotateAck(Empty {}));
                }
                Err(e) => tracing::warn!("connector {}: rotation refused ({})", self.link.device_id, e.code()),
            },
            ConnectorMsg::RotateDone(_) => {
                if let Err(e) = self.st.devices.rotate_done(&self.link.device_id) {
                    tracing::warn!("connector {}: rotate.done: {}", self.link.device_id, e.code());
                }
            }
            // Shared preferences are the owner's, not this machine's: answered while held too. A
            // machine not reviewed yet changes nothing: every change is answered with the Hub's
            // value (a connector sends none before the Hub's first push, which waits for the
            // review: this is a defence). A database error is never answered (it would read as
            // conflicts that did not happen): the link closes and the connector sends its edits
            // again next session (review S12 round 2).
            ConnectorMsg::PrefsLocal(p) => {
                if !self.prefs_in.take() {
                    return self.protocol(close::RATE, "over 5 prefs.local per second");
                }
                let r = if self.link.prefs_on() {
                    match crate::prefs::from_device(&self.st, &self.link.device_id, &self.link.machine_id, &self.link.ip, &p) {
                        Ok((r, refused)) => {
                            if refused > 0 {
                                self.prefs_log.refused(&self.link.device_id, refused);
                            }
                            Ok(r)
                        }
                        Err(e) => Err(e),
                    }
                } else {
                    self.prefs_log.unreviewed(&self.link.device_id);
                    crate::prefs::refuse_all(&self.st, &p)
                };
                match r {
                    Ok(r) => {
                        // An answer that cannot be queued (the connector is not reading) ends the
                        // link: the connector's send of each key would otherwise wait for it for
                        // the rest of the session, in both directions (review S12 round 3). The
                        // connector sends its edits again next session; the CAS answers them.
                        if !self.link.send(&HubMsg::PrefsResult(r)) {
                            tracing::info!("connector link {}: prefs.result not queued; closing the link", &self.link.session_id[..11]);
                            return Some(End::Close(close::HEARTBEAT, NOT_READING.into()));
                        }
                    }
                    Err(e) => {
                        tracing::warn!("connector {}: prefs.local not applied: {e:#}", self.link.device_id);
                        return Some(End::Close(close::GOING_AWAY, "internal".into()));
                    }
                }
            }
            // S13: the desktop's shared preferences, for the review preview of a machine not
            // reviewed yet (never applied, stored as preferences or fanned out). Limited like
            // prefs.local; a reviewed machine's offer is dropped.
            ConnectorMsg::PrefsOffer(p) => {
                if !self.prefs_in.take() {
                    return self.protocol(close::RATE, "over 5 prefs messages per second");
                }
                if !self.link.is_reviewed() {
                    lock(&self.link.unreviewed).offer = Some(p.values);
                }
            }
            // Everything below is this machine's state: never used while the link is held.
            _ if self.held() => {}
            ConnectorMsg::SnapshotBegin(b) => {
                if b.core.id != self.link.core_id {
                    // The core behind the link changed mid-session (a wiped core came back).
                    return Some(self.core_changed(&b.core.id));
                }
                self.assembler.clear();
                self.snap = Some(SnapAccum { snap: b.snap, terminals: Vec::new() });
            }
            ConnectorMsg::Terminals(t) => {
                if let Some(s) = self.snap.as_mut().filter(|s| s.snap == t.snap) {
                    if s.terminals.len() + t.terminals.len() > limits::CONNECTOR_TERMINALS_MAX {
                        return self.too_many_terminals();
                    }
                    s.terminals.extend(t.terminals);
                }
            }
            ConnectorMsg::Doc(d) => self.apply_doc(d),
            ConnectorMsg::DocPart(p) => match self.assembler.add(p) {
                Ok(Some(d)) => self.apply_doc(d),
                Ok(None) => {}
                Err(e) => return self.protocol(e.close_code(), e),
            },
            // S13: the machines this desktop's core lists (import preview), once it is reviewed.
            ConnectorMsg::Sightings(sg) => {
                if self.link.is_reviewed()
                    && let Err(e) = crate::import::record_sightings(&mut self.st.db.lock(), &self.link.machine_id, &sg.machines, db::now_ms())
                {
                    tracing::warn!("sightings of {}: {e:#}", self.link.machine_id);
                }
            }
            ConnectorMsg::SnapshotEnd(s) => {
                if let Some(acc) = self.snap.take().filter(|a| a.snap == s.snap) {
                    if !self.link.is_reviewed() {
                        lock(&self.link.unreviewed).terminals_live = Some(acc.terminals.iter().filter(|f| f.state == "live").count() as u32);
                    }
                    let core = self.link.core_id.clone();
                    let (changed, removed) = self.st.watch.replace_terminals(&core, acc.terminals);
                    for a in removed {
                        publish_removed(&self.st, &core, &a);
                    }
                    for a in changed {
                        publish_terminal(&self.st, &core, &a);
                    }
                    if self.st.watch.set_online(&core, true) {
                        publish_workspace(&self.st.bus, &self.st.watch, &core);
                    }
                    let mut stats = lock(&self.link.stats);
                    stats.last_snapshot_ms = Some(db::now_ms());
                    stats.snapshots += 1;
                }
            }
            ConnectorMsg::Ev(ev) => {
                if let Some(end) = self.apply_ev(ev) {
                    return Some(end);
                }
            }
            ConnectorMsg::StreamSize(s) => self.link.route(s.stream_id, RelayEvent::Size(s.cols, s.rows)),
            ConnectorMsg::StreamMode(m) => self.link.route(m.stream_id, RelayEvent::Mode(m)),
            ConnectorMsg::StreamClosed(c) => self.link.route(c.stream_id, RelayEvent::Closed(c.reason, c.exit_code)),
            ConnectorMsg::CoreState(c) => {
                let up = c.state == CoreLinkState::Up;
                if !up {
                    // The desktop's core went away: its terminals and leases are unknown now.
                    unbind(&self.st, &self.link.core_id);
                } else if self.st.watch.set_online(&self.link.core_id, true) {
                    publish_workspace(&self.st.bus, &self.st.watch, &self.link.core_id);
                }
            }
        }
        None
    }

    /// The connector's core answered with another core id than the one this link was bound to.
    /// Another machine's core: 4409 identity_conflict (the connector stops). A new core: the
    /// machine is held (`identity_conflict`, `core_id_changed:<id>`) and the link closes 1012, so
    /// the connector reconnects at once and its next `hello` is answered with `hold` until the
    /// owner rebinds. Nothing of the new core is used before that.
    fn core_changed(&mut self, new_core: &str) -> End {
        let st = &self.st;
        let actor = format!("device:{}", self.link.device_id);
        let now = db::now_ms();
        let machine = machines::get(&st.db.lock(), &self.link.machine_id);
        let Ok(Some(machine)) = machine else { return End::Close(close::CONFLICT, "machine_forgotten".into()) };
        let ident = identity(&st.db.lock(), &machine, new_core);
        match ident {
            Ok(Identity::Conflict(other)) => {
                let _ = db::audit(&st.db.lock(), &Audit { event: "identity_conflict", detail: &format!("{} reported core {new_core} held by {other}", self.link.device_id), actor: &actor, machine_id: Some(&machine.id), ip: &self.link.ip });
                End::Close(close::CONFLICT, reason::IDENTITY_CONFLICT.into())
            }
            Ok(Identity::Changed) => {
                let note = format!("core_id_changed:{new_core}");
                if machines::hold_identity(&st.db.lock(), &machine.id, &note, now).unwrap_or(false) {
                    let _ = db::audit(&st.db.lock(), &Audit { event: "machine_identity_conflict", detail: &note, actor: &actor, machine_id: Some(&machine.id), ip: &self.link.ip });
                    publish_machine(st, &machine.id);
                }
                End::Close(close::RESTART, reason::CORE_IDENTITY_CHANGED.into())
            }
            // The owner rebound the machine meanwhile: a fresh link binds the new core.
            Ok(Identity::Same) => End::Close(close::RESTART, reason::CORE_IDENTITY_CHANGED.into()),
            Err(e) => {
                tracing::warn!("connector identity: {e:#}");
                End::Close(close::GOING_AWAY, "internal".into())
            }
        }
    }

    fn apply_doc(&mut self, d: DocMsg) {
        let core = self.link.core_id.clone();
        let now = db::now_ms();
        if d.name == HERDR_APP_DOC && !self.link.is_reviewed() {
            // Not bound yet: kept for the review preview only (S13).
            lock(&self.link.unreviewed).layout = Some((d.value.clone(), d.version));
        }
        if d.name == HERDR_APP_DOC {
            let reason = herdr_app::validate(&d.value).err().map(|e| e.code().to_owned());
            if self.st.watch.set_layout(&core, d.value, d.version, reason, now) {
                publish_workspace(&self.st.bus, &self.st.watch, &core);
                for (c, a) in self.st.watch.terminal_refs().into_iter().filter(|(c, _)| *c == core) {
                    publish_terminal(&self.st, &c, &a);
                }
                self.cache_dirty = true;
                self.flush_cache(false);
            }
        } else if d.name == REA_CONTROL_DOC {
            let doc = if d.value.is_null() {
                ControlDoc::default()
            } else {
                match ControlDoc::parse_repairing(&d.value) {
                    Ok(r) => r.doc,
                    Err(e) => {
                        tracing::debug!("rea.control of {}: {e}", &core[..8]);
                        ControlDoc::default()
                    }
                }
            };
            for a in self.st.watch.set_control(&core, doc) {
                publish_lease(&self.st, &core, &a);
            }
        }
        let mut stats = lock(&self.link.stats);
        stats.last_event_ms = Some(now);
    }

    /// A connector core over [`limits::CONNECTOR_TERMINALS_MAX`] terminals (snapshot or events):
    /// audited, and the link closes 4413 (TM-21: the Hub's sync state is bounded per core).
    fn too_many_terminals(&self) -> Option<End> {
        let detail = format!("over {} terminals on core {}", limits::CONNECTOR_TERMINALS_MAX, &self.link.core_id[..8]);
        let _ = db::audit(&self.st.db.lock(), &Audit { event: "connector_limit", detail: &detail, actor: &format!("device:{}", self.link.device_id), machine_id: Some(&self.link.machine_id), ip: &self.link.ip });
        self.protocol(close::TOO_LARGE, "too many terminals")
    }

    fn apply_ev(&mut self, ev: Ev) -> Option<End> {
        let core = self.link.core_id.clone();
        let a = ev.address.clone();
        let w = &self.st.watch;
        let changed = match ev.kind {
            EvKind::Created | EvKind::Restarted => match serde_json::from_value::<TerminalFacts>(ev.data.clone()) {
                Ok(f) => match w.upsert_terminal_capped(&core, f, limits::CONNECTOR_TERMINALS_MAX) {
                    Some(changed) => changed,
                    None => return self.too_many_terminals(),
                },
                Err(_) => false,
            },
            EvKind::Removed => {
                if w.remove_terminal(&core, &a) {
                    publish_removed(&self.st, &core, &a);
                }
                false
            }
            EvKind::Lost | EvKind::Finished => {
                let finished = ev.kind == EvKind::Finished;
                w.update_terminal(&core, &a, |f| {
                    f.state = if finished { "finished".into() } else { "lost".into() };
                    if let Some(c) = ev.data.get("exit_code").and_then(Value::as_i64) {
                        f.exit_code = Some(c);
                    }
                    if let Some(r) = ev.data.get("reason").and_then(Value::as_str) {
                        f.reason = Some(r.to_owned());
                    }
                })
            }
            EvKind::Status => match serde_json::from_value::<StatusEvData>(ev.data.clone()) {
                Ok(d) => w.update_terminal(&core, &a, |f| {
                    f.status = d.status.clone();
                    f.reported = d.reported;
                    if d.status_ms.is_some() {
                        f.status_ms = d.status_ms;
                    }
                    if let Some(t) = d.turn {
                        f.turn = t;
                    }
                }),
                Err(_) => false,
            },
            EvKind::Turn => w.update_terminal(&core, &a, |f| f.turn = ev.data.get("turn").and_then(Value::as_u64).unwrap_or(f.turn)),
            EvKind::Keep => w.update_terminal(&core, &a, |f| f.keep = ev.data.get("keep").and_then(Value::as_bool).unwrap_or(f.keep)),
            EvKind::Labels => {
                let labels = ev.data.get("labels").and_then(Value::as_object).map(|m| rea_protocol::labels::filter(m.iter())).unwrap_or_default();
                w.update_terminal(&core, &a, |f| f.labels = labels)
            }
            EvKind::Title => {
                let t = ev.data.get("title").and_then(Value::as_str).unwrap_or("").to_owned();
                w.update_terminal(&core, &a, |f| f.title = t)
            }
            EvKind::Size => w.update_terminal(&core, &a, |f| {
                f.cols = ev.data.get("cols").and_then(Value::as_u64).and_then(|n| u16::try_from(n).ok()).unwrap_or(f.cols);
                f.rows = ev.data.get("rows").and_then(Value::as_u64).and_then(|n| u16::try_from(n).ok()).unwrap_or(f.rows);
            }),
            EvKind::Foreground => {
                let fg = serde_json::from_value(ev.data.clone()).ok();
                w.update_terminal(&core, &a, |f| f.foreground = fg)
            }
        };
        // Title, size and foreground are paced at the connector (4 per second per terminal).
        if changed {
            publish_terminal(&self.st, &core, &a);
        }
        let now = db::now_ms();
        let mut stats = lock(&self.link.stats);
        stats.last_event_ms = Some(now);
        None
    }

    /// Writes this machine's `workspace_cache` row (offline display only): at most once per 10 s,
    /// and on link close.
    fn flush_cache(&mut self, force: bool) {
        if !self.cache_dirty || (!force && self.cache_written.is_some_and(|t| t.elapsed() < Duration::from_millis(limits::WORKSPACE_CACHE_WRITE_MS))) {
            return;
        }
        self.cache_dirty = false;
        self.cache_written = Some(Instant::now());
        // A desktop that does not share its layout (view off) leaves no copy here.
        let p = self.link.policy();
        if !(p.remote_access && p.capabilities.view) {
            return;
        }
        let Some(c) = self.st.watch.core(&self.link.core_id) else { return };
        if !c.layout_read || c.read_only_reason.is_some() {
            return;
        }
        let text = c.layout.to_string();
        let sha = ids::sha256_hex(text.as_bytes());
        // Never for a machine forgotten meanwhile (S13: a tombstone keeps no copy).
        let r = self.st.db.lock().execute(
            "INSERT INTO workspace_cache (machine_id, core_id, version, value, sha256, fetched) SELECT ?1, ?2, ?3, ?4, ?5, ?6 WHERE EXISTS (SELECT 1 FROM machines WHERE id = ?1 AND deleted IS NULL)
             ON CONFLICT(machine_id) DO UPDATE SET core_id = excluded.core_id, version = excluded.version, value = excluded.value, sha256 = excluded.sha256, fetched = excluded.fetched",
            rusqlite::params![c.machine_id, self.link.core_id, c.layout_version as i64, text, sha, c.fetched_ms as i64],
        );
        if let Err(e) = r {
            tracing::warn!("workspace_cache: {e}");
        }
    }
}

/// A desktop that turned layout viewing (or remote access) off no longer shares its layout: its
/// `workspace_cache` row is deleted, so the Hub never serves the last copy as "offline" (review
/// S8). True when a row was deleted.
pub(crate) fn forget_hidden_cache(st: &AppState, machine_id: &str, p: &Policy) -> bool {
    if p.remote_access && p.capabilities.view {
        return false;
    }
    st.db.lock().execute("DELETE FROM workspace_cache WHERE machine_id = ?1", rusqlite::params![machine_id]).map(|n| n > 0).unwrap_or_else(|e| {
        tracing::warn!("workspace_cache: {e}");
        false
    })
}

// ---- background: notices, registry pushes, pairing expiry ------------------------------------------

/// Revocations cut their link at once; turning connectors off closes every link (4404); machine
/// and device changes push the registry (at most once a second); expired pairing requests are
/// marked, and every live link is checked against the database, every 30 s (and at once when
/// notices were lost).
pub fn spawn(st: AppState) {
    let mut rx = st.notices.subscribe();
    let s2 = st.clone();
    tokio::spawn(async move {
        loop {
            match rx.recv().await {
                Ok(Notice::Revoked(id)) => {
                    if let Some(l) = s2.links.device(&id) {
                        l.revoke();
                    }
                    s2.links.registry_changed();
                }
                Ok(Notice::Hub) => {
                    if !crate::api_v2::connectors_active(&s2) {
                        for l in s2.links.all() {
                            l.close_with(close::DISABLED, "connectors disabled");
                        }
                    }
                }
                Ok(Notice::Machine(_) | Notice::Device(_)) => s2.links.registry_changed(),
                Ok(Notice::Pairing) => {}
                // Notices were lost (a revoke or connectors-off among them, perhaps): every live
                // link is checked against the database instead.
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {
                    recheck_links(&s2);
                    s2.links.registry_changed();
                }
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
        }
    });
    tokio::spawn(async move {
        let mut tick = tokio::time::interval(REGISTRY_GAP);
        let mut since_expiry = 0u32;
        loop {
            tick.tick().await;
            if st.links.registry_due.swap(false, Ordering::Relaxed) {
                for l in st.links.all() {
                    if l.held().is_none() {
                        let _ = l.cmd.send(Cmd::Registry);
                    }
                }
            }
            since_expiry += 1;
            if since_expiry >= RECHECK_EVERY_S {
                since_expiry = 0;
                if st.pairing.expire_due(db::now_ms()).unwrap_or(false) {
                    let _ = st.notices.send(Notice::Pairing);
                }
                // S13: tombstones older than 30 days go.
                match machines::prune_tombstones(&mut st.db.lock(), db::now_ms()) {
                    Ok(0) => {}
                    Ok(n) => tracing::info!("removed {n} machine tombstone(s) older than 30 days"),
                    Err(e) => tracing::warn!("tombstones: {e:#}"),
                }
                recheck_links(&st);
            }
        }
    });
}

/// `GET /api/v2/sync/status`: per machine `{route, state, last_snapshot_ms, event_lag_ms, rtt_ms,
/// doc_version, conflicts_24h, protocol, core_version, connector_version}`.
pub fn sync_status(st: &AppState) -> Value {
    let rows = machines::list(&st.db.lock()).unwrap_or_default();
    let mut out = Vec::new();
    let since = db::now_s().saturating_sub(24 * 3600) as i64;
    for m in rows {
        let link = st.links.machine(&m.id);
        let stats = link.as_ref().map(|l| lock(&l.stats).clone()).unwrap_or_default();
        let ws = m.core_id.as_deref().and_then(|c| st.watch.workspace(c)).map(|(_, s)| s);
        let conflicts: i64 = st
            .db
            .lock()
            .query_row("SELECT COUNT(*) FROM audit WHERE machine_id = ?1 AND ts > ?2 AND event IN ('identity_conflict', 'machine_identity_conflict')", rusqlite::params![m.id, since], |r| r.get(0))
            .unwrap_or(0);
        let protocol = match m.route.as_str() {
            "connector" => link.as_ref().map(|_| rea_protocol::CONNECTOR_PROTOCOL),
            "hub-core" | "hub-ssh" => Some("hc"),
            _ => None,
        };
        out.push(json!({
            "machine_id": m.id,
            "display_name": m.display_name,
            "route": m.route,
            "state": m.state,
            "online": link.as_ref().is_some_and(|l| l.held().is_none()) || (m.route != "connector" && m.state == "online"),
            "held": link.as_ref().and_then(|l| l.held()),
            // The core id a held machine waits for (`POST /machines/{id}/rebind {core_id}`).
            "pending_core_id": m.identity_note.as_deref().and_then(|n| n.strip_prefix("core_id_changed:")).filter(|c| ids::is_core_id(c)),
            "last_snapshot_ms": stats.last_snapshot_ms,
            "last_event_ms": stats.last_event_ms,
            "event_lag_ms": stats.event_lag_ms,
            "rtt_ms": stats.rtt_ms,
            "doc_version": ws.as_ref().map(|w| w.version),
            "doc_stale": ws.as_ref().map(|w| w.stale),
            "conflicts_24h": conflicts,
            "protocol": protocol,
            "core_version": link.as_ref().map(|l| l.hello.core_version.clone()).or(m.core_version.clone()),
            "connector_version": link.as_ref().map(|l| l.hello.connector_version.clone()),
            "streams": link.as_ref().map(|l| l.streams_open()),
            "requests": stats.requests,
            "input_refused": stats.input_refused,
            "input_dropped": stats.input_dropped,
            "data_dropped": stats.data_dropped,
            "link_since_ms": link.as_ref().map(|l| l.since_ms),
        }));
    }
    json!({"hub_id": st.hub.id, "server_time_ms": db::now_ms(), "connectors_active": crate::api_v2::connectors_active(st), "links": st.links.all().len(), "machines": out})
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use rea_protocol::auth::KeyPair;
    use rea_protocol::wire_connector::{Capabilities, ClientRef};
    use tokio::io::AsyncReadExt;

    /// A link without a socket: what it queues for the connector, and its commands.
    pub(crate) fn test_link(device_id: &str, machine_id: &str, core_id: &str, queue: usize, held: Option<&str>) -> (Arc<Link>, mpsc::Receiver<Out>, mpsc::UnboundedReceiver<Cmd>) {
        let (out, out_rx) = mpsc::channel(queue);
        let (cmd, cmd_rx) = mpsc::unbounded_channel();
        let link = Arc::new(Link {
            device_id: device_id.into(),
            machine_id: machine_id.into(),
            session_id: ids::new_id(ids::IdKind::ConnectorSession),
            ip: "127.0.0.1".into(),
            since_ms: 1,
            core_id: core_id.into(),
            device_nonce: "nonce".into(),
            held: Mutex::new(held.map(str::to_owned)),
            policy: Mutex::new(Policy { remote_access: true, capabilities: Capabilities::default(), roots: vec![], start_roots: vec![], read_only: Default::default() }),
            enforced: true,
            hello: HelloFacts::default(),
            out,
            cmd,
            next_req: AtomicU64::new(1),
            next_stream: AtomicU32::new(1),
            pending: Mutex::new(HashMap::new()),
            streams: Mutex::new(HashMap::new()),
            ops: Mutex::new(Bucket::new(limits::OPS_PER_SEC, limits::OPS_BURST)),
            out_budget: Mutex::new(Bucket::new(OUT_BUDGET_PER_SEC, OUT_BUDGET_BURST)),
            credit_due: AtomicBool::new(false),
            open: AtomicBool::new(true),
            acked: AtomicBool::new(true),
            reviewed: AtomicBool::new(true),
            prefs_due: AtomicBool::new(false),
            unreviewed: Mutex::new(crate::import::Unreviewed::default()),
            stats: Mutex::new(Stats::default()),
        });
        (link, out_rx, cmd_rx)
    }

    impl Link {
        /// The link drops (what waits on it gets Lost).
        pub(crate) fn end_for_tests(&self) {
            self.end_all(LostReason::MachineOffline, "test");
        }

        /// The policy the connector reports (hello, policy.changed).
        pub(crate) fn set_policy_for_tests(&self, p: Policy) {
            *lock(&self.policy) = p;
        }

        /// A relayed stream of (client, session tag, address), as `open_stream` registers it.
        pub(crate) fn add_stream_for_tests(&self, id: u32, client_id: &str, session: &str, address: &str) -> mpsc::UnboundedReceiver<RelayEvent> {
            let (tx, rx) = mpsc::unbounded_channel();
            lock(&self.streams).insert(id, Slot { tx, owner: Some((client_id.into(), session.into(), address.into())), outstanding: 0, pending_credit: 0 });
            rx
        }

        /// The connector's `res` for request `id`, as the reader delivers it.
        pub(crate) fn answer_for_tests(&self, res: OpResponse) {
            if let Some((_, tx)) = lock(&self.pending).remove(&res.id) {
                let _ = tx.send(Ok(res));
            }
        }
    }

    impl Links {
        pub(crate) fn register_for_tests(&self, l: Arc<Link>) {
            self.register(l);
        }
    }

    fn slot(link: &Link, id: u32, outstanding: usize) -> mpsc::UnboundedReceiver<RelayEvent> {
        let (tx, rx) = mpsc::unbounded_channel();
        lock(&link.streams).insert(id, Slot { tx, owner: None, outstanding, pending_credit: 0 });
        rx
    }

    fn credits(rx: &mut mpsc::Receiver<Out>) -> Vec<(u32, u64)> {
        let mut out = Vec::new();
        while let Ok(o) = rx.try_recv() {
            if let Out::Text(t) = o
                && let Ok(HubMsg::StreamCredit(c)) = serde_json::from_str::<HubMsg>(&t)
            {
                out.push((c.stream_id, c.bytes));
            }
        }
        out
    }

    /// Review S7 (critical): credit goes back coalesced, one `stream.credit` per 128 KiB the
    /// browser accepted, and never more than the outbound budget allows; what does not fit
    /// stays pending (nothing is lost) and goes out in one message on the retry.
    #[test]
    fn credit_is_coalesced_and_kept_within_the_outbound_budget() {
        let (link, mut rx, _cmd) = test_link("dv_x", "mc_x", "0123456789abcdef0123456789abcdef", OUT_QUEUE, None);
        let _s = slot(&link, 5, 1 << 20);
        for _ in 0..127 {
            link.credit(5, 1024);
        }
        assert!(credits(&mut rx).is_empty(), "127 KiB accepted: nothing sent yet");
        link.credit(5, 1024);
        assert_eq!(credits(&mut rx), vec![(5, CREDIT_FLUSH as u64)], "one message at 128 KiB");
        assert_eq!(lock(&link.streams)[&5].outstanding, (1 << 20) - CREDIT_FLUSH);
        // A terminal that floods: 5000 frames of 170 bytes each accepted → about 6 messages, not 5000.
        for _ in 0..5000 {
            link.credit(5, 170);
        }
        let sent = credits(&mut rx);
        assert!(sent.len() <= 7 && sent.iter().all(|(id, b)| *id == 5 && *b >= CREDIT_FLUSH as u64), "{} messages", sent.len());
        // The budget: 3000 flushes asked for, at most the burst (plus its refill) sent.
        lock(&link.streams).get_mut(&5).unwrap().outstanding = usize::MAX / 2;
        // What the flood left pending (below the threshold) goes out with the next message.
        let mut asked = lock(&link.streams)[&5].pending_credit as u64;
        for _ in 0..3000 {
            link.credit(5, CREDIT_FLUSH);
            asked += CREDIT_FLUSH as u64;
        }
        let sent = credits(&mut rx);
        assert!(sent.len() <= OUT_BUDGET_BURST as usize + 20, "{} messages over the budget", sent.len());
        assert!(link.credit_due.load(Ordering::Relaxed), "the rest waits for the retry");
        let pending = lock(&link.streams)[&5].pending_credit as u64;
        assert_eq!(sent.iter().map(|(_, b)| b).sum::<u64>() + pending, asked, "no credit lost");
        // The retry sends everything pending in one message once the budget allows.
        lock(&link.out_budget).tokens = 1.0;
        link.flush_credits();
        assert_eq!(credits(&mut rx), vec![(5, pending)]);
        assert!(!link.credit_due.load(Ordering::Relaxed));
        // A closed stream's credit is not sent.
        link.close_stream(5);
        link.credit(5, CREDIT_FLUSH);
        assert!(credits(&mut rx).is_empty());
    }

    /// DATA within credit reaches the relay; beyond the outstanding limit it is dropped and
    /// counted; DATA still in flight for a stream the Hub closed is ignored (not counted).
    #[test]
    fn data_is_delivered_within_credit_and_late_frames_are_not_counted() {
        let (link, _rx, _cmd) = test_link("dv_x", "mc_x", "0123456789abcdef0123456789abcdef", 8, None);
        let mut ev = slot(&link, 2, 0);
        link.deliver(2, b"abc");
        assert!(matches!(ev.try_recv(), Ok(RelayEvent::Data(d)) if d == b"abc"));
        lock(&link.streams).get_mut(&2).unwrap().outstanding = STREAM_OUTSTANDING_MAX - 1;
        link.deliver(2, b"xy");
        assert!(ev.try_recv().is_err(), "over the outstanding limit");
        assert_eq!(lock(&link.stats).data_dropped, 1);
        link.close_stream(2);
        link.deliver(2, b"late");
        link.deliver(99, b"never opened");
        assert_eq!(lock(&link.stats).data_dropped, 1, "late frames are not drops");
    }

    /// Review S7: a stream.close that cannot be queued (the connector is not reading) ends the
    /// link rather than leave the stream attached on the desktop.
    #[test]
    fn a_close_that_cannot_be_queued_ends_the_link() {
        let (link, _rx, mut cmd) = test_link("dv_x", "mc_x", "0123456789abcdef0123456789abcdef", 1, None);
        let _s = slot(&link, 3, 0);
        assert!(link.send(&HubMsg::Ping(Ts { ts: 1 })), "the queue holds one");
        link.close_stream(3);
        assert!(matches!(cmd.try_recv(), Ok(Cmd::Close(c, _)) if c == close::HEARTBEAT));
        assert_eq!(link.streams_open(), 0);
    }

    /// Review S7: nothing waits on a link that ended. A request in flight gets Lost at once; a
    /// request or stream after the end is refused at once (Offline: nothing was sent).
    #[tokio::test]
    async fn nothing_waits_on_an_ended_link() {
        let (link, mut rx, _cmd) = test_link("dv_x", "mc_x", "0123456789abcdef0123456789abcdef", OUT_QUEUE, None);
        let client = ClientRef { client_id: ids::new_id(ids::IdKind::Client), session: "0011aabb".into(), device_id: None, label: "t".into() };
        let l2 = link.clone();
        let c2 = client.clone();
        let flight = tokio::spawn(async move { l2.request("sync.snapshot", None, db::now_ms(), &c2, json!({})).await });
        assert!(matches!(rx.recv().await, Some(Out::Text(_))), "the request went out");
        link.end_all(LostReason::MachineOffline, "test");
        let r = tokio::time::timeout(Duration::from_secs(2), flight).await.expect("answered at once").unwrap();
        assert!(matches!(r, Err(LinkError::Lost)), "{r:?}");
        let r = tokio::time::timeout(Duration::from_secs(2), link.request("sync.snapshot", None, db::now_ms(), &client, json!({}))).await.expect("answered at once");
        assert!(matches!(r, Err(LinkError::Offline(_))), "{r:?}");
        let p = StreamOpenParams { stream_id: 0, address: "t1".into(), cols: 80, rows: 24, want: rea_protocol::wire_connector::Want::Observe, fit: rea_protocol::wire_connector::Fit::Keep, history: 10, resumed: false, epoch: None };
        let r = tokio::time::timeout(Duration::from_secs(2), link.open_stream(&client, p)).await.expect("answered at once");
        assert!(matches!(r, Err(LinkError::Offline(_))));
        assert_eq!(link.streams_open(), 0, "no stream left behind");
    }

    /// Review S7 (critical): the device is read again after its proof. Revoked, expired, unknown
    /// and connectors off each end the link with their own close code.
    #[test]
    fn refusals_are_read_from_the_database() {
        let dir = crate::db::tests::temp("link-refusal");
        let st = crate::State::for_tests(&dir, true);
        let (key, _) = KeyPair::generate();
        let dev = ids::encode_id(ids::IdKind::Device, [1; 16]);
        let now = db::now_ms();
        crate::devices::tests::insert_device(&st.db.lock(), &dev, &key, now);
        assert_eq!(refusal(&st, &dev, now), None);
        assert_eq!(refusal(&st, &ids::encode_id(ids::IdKind::Device, [2; 16]), now), Some(Refusal::Unknown));
        st.db.lock().execute("UPDATE devices SET expires = ?1 WHERE id = ?2", rusqlite::params![(now - 1) as i64, dev]).unwrap();
        assert_eq!(refusal(&st, &dev, now), Some(Refusal::Expired));
        st.devices.revoke(&dev, "owner", "owner", "127.0.0.1", now).unwrap();
        assert_eq!(refusal(&st, &dev, now), Some(Refusal::Revoked));
        assert_eq!(Refusal::Revoked.close(), (close::REVOKED, reason::REVOKED));
        assert_eq!(Refusal::Expired.close(), (close::AUTH, reason::CREDENTIAL_EXPIRED));
        assert_eq!(Refusal::Disabled.close().0, close::DISABLED);
        // A registered link of a revoked device is revoked by the re-check (signed revoked, 4403).
        let (link, _rx, mut cmd) = test_link(&dev, "mc_x", "0123456789abcdef0123456789abcdef", 8, None);
        st.links.register(link);
        recheck_links(&st);
        assert!(matches!(cmd.try_recv(), Ok(Cmd::Revoke)));
        let off = crate::State::for_tests(&crate::db::tests::temp("link-refusal-off"), false);
        crate::devices::tests::insert_device(&off.db.lock(), &dev, &key, now);
        assert_eq!(refusal(&off, &dev, now), Some(Refusal::Disabled));
        let (link, _rx, mut cmd) = test_link(&dev, "mc_x", "0123456789abcdef0123456789abcdef", 8, None);
        off.links.register(link);
        recheck_links(&off);
        assert!(matches!(cmd.try_recv(), Ok(Cmd::Close(c, _)) if c == close::DISABLED));
        let _ = std::fs::remove_dir_all(&off.cfg.data_dir);
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Review S7: a revoked machine is never bound again, and a link replaced by a held one (a
    /// wiped core reconnecting) leaves the sync state with its core; one replaced by the same
    /// core keeps it.
    #[test]
    fn revoked_machines_are_not_bound_and_a_held_replacement_unbinds_the_old_core() {
        let dir = crate::db::tests::temp("link-unbind");
        let st = crate::State::for_tests(&dir, true);
        let (key, _) = KeyPair::generate();
        let dev = ids::encode_id(ids::IdKind::Device, [1; 16]);
        crate::devices::tests::insert_device(&st.db.lock(), &dev, &key, db::now_ms());
        let mid = devices::machine_of(&st.db.lock(), &dev).unwrap().unwrap();
        let core = machines::get(&st.db.lock(), &mid).unwrap().unwrap().core_id.unwrap();
        st.db.lock().execute("UPDATE machines SET reviewed = 1 WHERE id = ?1", rusqlite::params![mid]).unwrap();
        let facts = || TerminalFacts::from_core(&json!({"address": "t1", "state": "live", "pid": 7, "created_ms": 1, "cwd": "/", "title": "x", "argv": ["sh"], "cols": 80, "rows": 24, "labels": {}})).unwrap();
        let actor = |st: &AppState, link: &Arc<Link>| Actor {
            st: st.clone(),
            link: link.clone(),
            snap: None,
            assembler: DocAssembler::default(),
            msgs_in: Bucket::new(1, 1),
            bin_in: Bucket::new(1, 1),
            prefs_in: Bucket::new(1, 1),
            prefs_log: PrefsLog::default(),
            last_rx: Instant::now(),
            last_ping: Instant::now(),
            cache_dirty: false,
            cache_written: None,
            bye: None,
        };
        for (replacement_held, still_bound) in [(true, false), (false, true)] {
            let (old, _r1, _c1) = test_link(&dev, &mid, &core, 8, None);
            bind(&st, &old);
            st.watch.replace_terminals(&core, vec![facts()]);
            assert!(st.watch.online(&core) && st.watch.terminal_refs().len() == 1);
            let new_core = if replacement_held { "fedcba9876543210fedcba9876543210" } else { core.as_str() };
            let (new, _r2, _c2) = test_link(&dev, &mid, new_core, 8, replacement_held.then_some(reason::CORE_IDENTITY_CHANGED));
            st.links.register(new.clone());
            on_disconnected(&st, &old, &mut actor(&st, &old), &End::Close(close::CONFLICT, "superseded".into()));
            assert_eq!(st.watch.online(&core), still_bound, "held replacement: {replacement_held}");
            assert_eq!(st.watch.terminal_refs().len(), usize::from(still_bound));
            st.links.unregister(&new);
        }
        // Revoked: bind leaves the machine alone and keeps its core out of the sync state.
        st.watch.set_online(&core, false);
        st.watch.replace_terminals(&core, Vec::new());
        st.devices.revoke(&dev, "owner", "owner", "127.0.0.1", db::now_ms()).unwrap();
        st.db.lock().execute("UPDATE machines SET state = 'offline' WHERE id = ?1", rusqlite::params![mid]).unwrap();
        let (l, _r, _c) = test_link(&dev, &mid, &core, 8, None);
        bind(&st, &l);
        assert!(!st.watch.online(&core), "not bound");
        assert_eq!(machines::get(&st.db.lock(), &mid).unwrap().unwrap().state, "offline", "not set online");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Review S7: the upgrade limit's map holds at most UPGRADE_KEYS_MAX addresses; at most 64
    /// sockets wait for their proof at once; the pre-auth socket takes 4 KiB frames.
    #[test]
    fn preauth_resources_are_bounded() {
        let links = Links::default();
        let now = 5_000_000;
        for i in 0..UPGRADE_KEYS_MAX as u32 {
            assert!(links.admit_upgrade(IpAddr::from(std::net::Ipv4Addr::from(0x0a00_0000 + i)), now));
        }
        let fresh: IpAddr = "198.51.100.200".parse().unwrap();
        assert!(!links.admit_upgrade(fresh, now), "a new address while the map is full");
        assert!(links.admit_upgrade(IpAddr::from(std::net::Ipv4Addr::from(0x0a00_0001)), now), "a known one still counts");
        assert!(links.admit_upgrade(fresh, now + 60_001), "after a minute the old entries age out");
        let permits: Vec<_> = (0..PREAUTH_MAX_SOCKETS).map(|_| links.preauth.clone().try_acquire_owned().unwrap()).collect();
        assert!(links.preauth.clone().try_acquire_owned().is_err(), "the 65th waits");
        drop(permits);
        assert_eq!(links.preauth.available_permits(), PREAUTH_MAX_SOCKETS);
        let c = preauth_config();
        assert_eq!((c.max_frame_size, c.max_message_size, c.read_buffer_size), (Some(limits::CONNECTOR_PREAUTH_MAX_TEXT), Some(limits::CONNECTOR_PREAUTH_MAX_TEXT), PREAUTH_READ_BUFFER));
        assert_eq!(link_config().max_message_size, Some(limits::CONNECTOR_MAX_TEXT));
    }

    /// PR-31: before the proof verified, the Hub reads at most the budget off the socket, however
    /// large a frame a peer announces; after `lift` the reader is unbounded.
    #[tokio::test]
    async fn the_preauth_reader_stops_at_its_budget() {
        let (mut a, b) = tokio::io::duplex(1 << 20);
        let (mut capped, left) = Capped::new(b, 1000);
        tokio::io::AsyncWriteExt::write_all(&mut a, &vec![7u8; 5000]).await.unwrap();
        let mut buf = vec![0u8; 8000];
        let mut got = 0;
        loop {
            match capped.read(&mut buf[got..]).await {
                Ok(0) => break,
                Ok(n) => got += n,
                Err(_) => break,
            }
            if got >= 5000 {
                break;
            }
        }
        assert_eq!(got, 1000, "only the budget was read");
        left.store(usize::MAX, Ordering::Relaxed);
        let n = capped.read(&mut buf).await.unwrap();
        assert!(n > 0, "lifted");
    }

    #[test]
    fn upgrades_are_limited_per_address_and_ipv6_per_64() {
        let links = Links::default();
        let now = 1_000_000;
        let ip: IpAddr = "198.51.100.7".parse().unwrap();
        for _ in 0..30 {
            assert!(links.admit_upgrade(ip, now));
        }
        assert!(!links.admit_upgrade(ip, now), "the 31st in a minute");
        assert!(links.admit_upgrade("198.51.100.8".parse().unwrap(), now), "another address");
        assert!(links.admit_upgrade(ip, now + 60_001), "a minute later");
        let v6a: IpAddr = "2001:db8:1:2::1".parse().unwrap();
        let v6b: IpAddr = "2001:db8:1:2::ffff".parse().unwrap();
        for _ in 0..30 {
            assert!(links.admit_upgrade(v6a, now));
        }
        assert!(!links.admit_upgrade(v6b, now), "the same /64");
    }

    /// The proof check: unknown devices, other keys, another socket's nonce and stale proofs are
    /// 4401; a revoked device gets a signed `revoked` bound to its own nonce and 4403; an expired
    /// one 4401 credential_expired; the previous key works until prev_valid_until.
    #[tokio::test]
    async fn proofs_are_checked_against_this_socket_and_the_device_row() {
        let dir = crate::db::tests::temp("link-proof");
        let st = crate::State::for_tests(&dir, true);
        let (key, _) = KeyPair::generate();
        let dev = ids::encode_id(ids::IdKind::Device, [1; 16]);
        let now = db::now_ms();
        crate::devices::tests::insert_device(&st.db.lock(), &dev, &key, now);
        let c = auth::sign_challenge(st.hub.key.pair(), &st.hub.id, now);
        let ok = auth::sign_proof(&key, &st.hub.id, &c.hub_nonce, &dev, now).unwrap();
        let p = check_proof(&st, &c.hub_nonce, &ok, now).map_err(|e| e.1).unwrap();
        assert_eq!((p.used, p.device.id.as_str()), (KeyUsed::Current, dev.as_str()));
        assert!(ids::is_id(ids::IdKind::Machine, &p.machine_id));
        // Another socket's challenge (a replayed proof) does not verify.
        let other = auth::sign_challenge(st.hub.key.pair(), &st.hub.id, now);
        assert_eq!(check_proof(&st, &other.hub_nonce, &ok, now).map(|_| ()).unwrap_err().1, reason::BAD_SIGNATURE);
        // An impostor's key.
        let (imp, _) = KeyPair::generate();
        let bad = auth::sign_proof(&imp, &st.hub.id, &c.hub_nonce, &dev, now).unwrap();
        assert_eq!(check_proof(&st, &c.hub_nonce, &bad, now).map(|_| ()).unwrap_err(), (close::AUTH, reason::BAD_SIGNATURE, None));
        // Stale.
        let stale = auth::sign_proof(&key, &st.hub.id, &c.hub_nonce, &dev, now - limits::AUTH_SKEW_MS - 1).unwrap();
        assert_eq!(check_proof(&st, &c.hub_nonce, &stale, now).map(|_| ()).unwrap_err().1, reason::BAD_SIGNATURE);
        // Unknown device.
        let ghost = ids::encode_id(ids::IdKind::Device, [2; 16]);
        let g = auth::sign_proof(&key, &st.hub.id, &c.hub_nonce, &ghost, now).unwrap();
        assert_eq!(check_proof(&st, &c.hub_nonce, &g, now).map(|_| ()).unwrap_err().1, reason::UNKNOWN_DEVICE);
        // Expired.
        st.db.lock().execute("UPDATE devices SET expires = ?1 WHERE id = ?2", rusqlite::params![(now - 1) as i64, dev]).unwrap();
        assert_eq!(check_proof(&st, &c.hub_nonce, &ok, now).map(|_| ()).unwrap_err().1, reason::CREDENTIAL_EXPIRED);
        st.db.lock().execute("UPDATE devices SET expires = ?1 WHERE id = ?2", rusqlite::params![(now + 1_000_000) as i64, dev]).unwrap();
        // Revoked: a signed revoked over this proof's nonce.
        st.devices.revoke(&dev, "owner", "owner", "127.0.0.1", now).unwrap();
        let (code, why, sig) = check_proof(&st, &c.hub_nonce, &ok, now).map(|_| ()).unwrap_err();
        assert_eq!((code, why), (close::REVOKED, reason::REVOKED));
        assert!(auth::verify_revoked(&st.hub.key.public_b64u, &st.hub.id, &dev, &ok.device_nonce, &sig.unwrap()).is_ok());
        // A revoked device with a bad signature learns nothing.
        assert_eq!(check_proof(&st, &c.hub_nonce, &bad, now).map(|_| ()).unwrap_err(), (close::AUTH, reason::BAD_SIGNATURE, None));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn identity_is_the_machine_core_another_machine_or_new() {
        let dir = crate::db::tests::temp("link-ident");
        let st = crate::State::for_tests(&dir, true);
        let (key, _) = KeyPair::generate();
        let dev = ids::encode_id(ids::IdKind::Device, [1; 16]);
        crate::devices::tests::insert_device(&st.db.lock(), &dev, &key, 1);
        let mid = devices::machine_of(&st.db.lock(), &dev).unwrap().unwrap();
        let m = machines::get(&st.db.lock(), &mid).unwrap().unwrap();
        let core = m.core_id.clone().unwrap();
        assert_eq!(identity(&st.db.lock(), &m, &core).unwrap(), Identity::Same);
        assert_eq!(identity(&st.db.lock(), &m, "ffffffffffffffffffffffffffffffff").unwrap(), Identity::Changed);
        st.db
            .lock()
            .execute("INSERT INTO machines (id, display_name, role, route, core_id, created, state) VALUES ('mc_00000000000000000000000002', 'B', 'desktop', 'connector', 'eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee', 1, 'offline')", [])
            .unwrap();
        assert_eq!(identity(&st.db.lock(), &m, "eeeeeeeeeeeeeeeeeeeeeeeeeeeeeeee").unwrap(), Identity::Conflict("mc_00000000000000000000000002".into()));
        let _ = std::fs::remove_dir_all(dir);
    }

    #[test]
    fn connector_errors_map_to_rest_answers() {
        let e = LinkError::Remote(ErrorBody { failing_edit: Some(2), current_version: Some(9), ..ErrorBody::new(ErrorCode::ConflictExhausted, "x") });
        let (status, body) = e.body();
        assert_eq!((status, body["error"]["code"].as_str(), body["error"]["failing_edit"].as_u64(), body["error"]["current_version"].as_u64()), (StatusCode::CONFLICT, Some("conflict"), Some(2), Some(9)));
        assert_eq!(LinkError::Remote(ErrorBody::new(ErrorCode::CapabilityDisabled, "x")).rest().0, StatusCode::FORBIDDEN);
        assert_eq!(LinkError::Remote(ErrorBody::new(ErrorCode::ReadOnly, "x")).rest().0, StatusCode::LOCKED);
        assert_eq!(LinkError::Offline("x".into()).rest().1, "machine_offline");
        // A replay the connector already ran answers with its original success.
        let res = OpResponse::err_body(7, ErrorBody::duplicate(Some(json!({"ok": true, "result": {"epoch": 5}}))));
        assert_eq!(Link::result("lease.take", res).unwrap(), json!({"epoch": 5}));
        let res = OpResponse::err_body(7, ErrorBody::duplicate(None));
        assert!(matches!(Link::result("lease.take", res), Err(LinkError::Remote(b)) if b.code == ErrorCode::Duplicate));
        // A result outside the op's typed shape is refused.
        assert!(Link::result("lease.take", OpResponse::ok(1, json!({"epoch": 5, "x": 1}))).is_err());
        // An op past its deadline on the connector is an unknown outcome, like no reply in time.
        assert!(matches!(Link::result("terminal.start", OpResponse::err(1, ErrorCode::OutcomeUnknown, "x")), Err(LinkError::Timeout)));
        assert!(matches!(Link::result("workspace.edit", OpResponse::err(1, ErrorCode::Internal, "x")), Err(LinkError::Remote(b)) if b.code == ErrorCode::Internal));
    }

    #[test]
    fn owner_clients_are_stable_per_session() {
        let a = owner_client("sess-1", "Firefox");
        assert!(ids::is_id(ids::IdKind::Client, &a.client_id) && a.check().is_ok());
        assert_eq!(a, owner_client("sess-1", "Firefox"));
        assert_ne!(a.client_id, owner_client("sess-2", "Firefox").client_id);
    }

    /// The upgrade gating, over the real router (no socket is upgraded in a oneshot call).
    #[tokio::test]
    async fn the_upgrade_is_gated_before_anything_is_read() {
        use tower::ServiceExt;
        let dir = crate::db::tests::temp("link-gate");
        let st = crate::State::for_tests(&dir, true);
        let call = |st: &AppState, headers: Vec<(&'static str, &'static str)>| {
            let mut req = axum::http::Request::builder().method("GET").uri("/api/v2/connector");
            for (k, v) in headers {
                req = req.header(k, v);
            }
            let mut req = req.body(Body::empty()).unwrap();
            req.extensions_mut().insert(ConnectInfo(SocketAddr::from(([127, 0, 0, 1], 40000))));
            crate::app(st.clone()).oneshot(req)
        };
        let ws = vec![("connection", "Upgrade"), ("upgrade", "websocket"), ("sec-websocket-version", "13"), ("sec-websocket-key", "dGhlIHNhbXBsZSBub25jZQ=="), ("sec-websocket-protocol", "rea-connector.v1")];
        let r = call(&st, vec![("cookie", "rea_session=x")]).await.unwrap();
        assert_eq!(r.status(), StatusCode::FORBIDDEN);
        let r = call(&st, vec![("origin", "http://127.0.0.1:8787")]).await.unwrap();
        assert_eq!(r.status(), StatusCode::FORBIDDEN);
        let r = call(&st, vec![("connection", "Upgrade"), ("upgrade", "websocket")]).await.unwrap();
        assert_eq!(r.status(), StatusCode::BAD_REQUEST, "no rea-connector.v1");
        // No hyper upgrade in a oneshot call: 426.
        let r = call(&st, ws.clone()).await.unwrap();
        assert_eq!(r.status(), StatusCode::UPGRADE_REQUIRED);
        let off = crate::State::for_tests(&crate::db::tests::temp("link-gate-off"), false);
        let r = call(&off, ws.clone()).await.unwrap();
        assert_eq!(r.status(), StatusCode::NOT_FOUND, "connectors off");
        let _ = std::fs::remove_dir_all(&off.cfg.data_dir);
        let _ = std::fs::remove_dir_all(dir);
    }

    // ---- shared preferences (S12 review round 1) ----------------------------------------------

    /// An actor with the link's real inbound limits (TM-21 is tested through `on_frame`).
    fn real_actor(st: &AppState, link: &Arc<Link>) -> Actor {
        Actor {
            st: st.clone(),
            link: link.clone(),
            snap: None,
            assembler: DocAssembler::default(),
            msgs_in: Bucket::new(limits::MSGS_PER_SEC, limits::MSGS_BURST),
            bin_in: Bucket::new(BINARY_PER_SEC, BINARY_BURST),
            prefs_in: Bucket::new(limits::PREFS_LOCAL_PER_SEC, limits::PREFS_LOCAL_BURST),
            prefs_log: PrefsLog::default(),
            last_rx: Instant::now(),
            last_ping: Instant::now(),
            cache_dirty: false,
            cache_written: None,
            bye: None,
        }
    }

    /// Runs what the link's actor was asked to do (preference pushes go through it). Returns how
    /// many commands it ran.
    pub(crate) fn deliver_for_tests(st: &AppState, link: &Arc<Link>, cmd: &mut mpsc::UnboundedReceiver<Cmd>) -> usize {
        let mut a = real_actor(st, link);
        let mut n = 0;
        while let Ok(c) = cmd.try_recv() {
            assert!(a.on_cmd(c).is_none());
            n += 1;
        }
        n
    }

    fn texts(rx: &mut mpsc::Receiver<Out>) -> Vec<Value> {
        let mut v = Vec::new();
        while let Ok(o) = rx.try_recv() {
            if let Out::Text(t) = o {
                v.push(serde_json::from_str(&t).unwrap());
            }
        }
        v
    }

    fn pch(key: &str, value: Value, base_rev: u64) -> rea_protocol::wire_connector::PrefChange {
        rea_protocol::wire_connector::PrefChange { key: key.into(), value, base_rev }
    }

    fn prefs_frame(changes: Vec<rea_protocol::wire_connector::PrefChange>) -> Option<Result<Message, WsError>> {
        Some(Ok(Message::Text(serde_json::to_string(&ConnectorMsg::PrefsLocal(rea_protocol::wire_connector::PrefsLocal { changes })).unwrap().into())))
    }

    const OWNER: crate::prefs::Actor<'static> = crate::prefs::Actor::Owner { session_tag: "0123abcd", ip: "127.0.0.1" };

    /// Finding 4: a preference change while a link is registered but its hello.ack (or hold) is
    /// not queued yet sends it nothing; afterwards changes reach it through its actor, which reads
    /// the preferences when the push goes out (two changes, one push of the latest).
    #[test]
    fn a_preference_change_never_precedes_a_links_first_message() {
        let dir = crate::db::tests::temp("link-prefs-first");
        let st = crate::State::for_tests(&dir, true);
        let (link, mut out, mut cmd) = test_link("dv_f", "mc_f", &"f".repeat(32), 64, None);
        link.acked.store(false, Ordering::SeqCst);
        st.links.register(link.clone());
        crate::prefs::commit(&st, &[pch("theme", json!("ink"), 0)], OWNER, 1).unwrap();
        assert!(out.try_recv().is_err() && cmd.try_recv().is_err(), "nothing before the link's first message");
        // The hello path: hello.ack first, then the link takes part.
        link.send(&HubMsg::HelloAck(Empty {}));
        link.acked.store(true, Ordering::SeqCst);
        crate::prefs::commit(&st, &[pch("theme", json!("moss"), 1)], OWNER, 2).unwrap();
        crate::prefs::commit(&st, &[pch("font", json!("Mono"), 0)], OWNER, 3).unwrap();
        let first = texts(&mut out);
        assert_eq!(first.iter().map(|m| m["t"].as_str().unwrap_or("")).collect::<Vec<_>>(), vec!["hello.ack"], "the pushes wait for the actor");
        assert_eq!(deliver_for_tests(&st, &link, &mut cmd), 1, "two changes, one push due");
        let got = texts(&mut out);
        assert_eq!(got.len(), 1);
        assert_eq!((got[0]["t"].as_str(), got[0]["values"]["theme"].as_str(), got[0]["revs"]["theme"].as_u64(), got[0]["values"]["font"].as_str()), (Some("prefs"), Some("moss"), Some(2), Some("Mono")));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// S13: before the owner's review, what a connector sends about its core (the snapshot's
    /// layout and live terminals) and its `prefs.offer` are kept on the link for the review
    /// preview only: nothing reaches the sync state and its sightings are not recorded. After the
    /// review the kept data goes, sightings are recorded and offers are dropped.
    #[tokio::test]
    async fn an_unreviewed_machine_s_layout_and_offer_are_kept_for_the_review_only() {
        use rea_protocol::wire_connector::{CoreRef, PrefsOffer, Sighting, SightingsMsg, Snap, SnapshotBegin, SnapshotReason, TerminalsMsg};
        let dir = crate::db::tests::temp("link-unreviewed");
        let st = crate::State::for_tests(&dir, true);
        let core = "c".repeat(32);
        let mid = crate::machines::tests_support::insert_machine(&st.db.lock(), "desk", "desktop", "connector", Some(&core), Some("laptop"), None);
        st.db.lock().execute("UPDATE machines SET reviewed = 0, state = 'pending_review' WHERE id = ?1", rusqlite::params![mid]).unwrap();
        let (link, _out, _cmd) = test_link("dv_u", &mid, &core, 64, None);
        link.reviewed.store(false, Ordering::SeqCst);
        st.links.register(link.clone());
        let mut a = real_actor(&st, &link);
        let doc = json!({"spaces": [{"id": "sp1", "name": "Work", "tabs": [{"id": "tb1", "name": "", "root": {"id": "tb1", "type": "row", "children": [{"id": "p1", "type": "block", "content": {"terminal": "t1"}}]}}]}]});
        let t = |a: &str, state: &str| TerminalFacts::from_core(&json!({"address": a, "state": state, "pid": 7, "created_ms": 1, "cwd": "/", "title": "", "argv": ["sh"], "cols": 80, "rows": 24, "labels": {}})).unwrap();
        let sighting = Sighting { alias: "nas".into(), core_id: Some("d".repeat(32)), host: "nas".into(), target: "rea@nas".into(), version: "0.1.22".into(), state: "connected".into(), since_ms: None, why: None };
        for m in [
            ConnectorMsg::SnapshotBegin(SnapshotBegin { snap: 1, reason: SnapshotReason::Hello, core: CoreRef { id: core.clone(), name: "laptop".into(), version: "0.1.22".into() } }),
            ConnectorMsg::Terminals(TerminalsMsg { snap: 1, terminals: vec![t("t1", "live"), t("t2", "live"), t("t3", "finished")] }),
            ConnectorMsg::Doc(DocMsg { snap: Some(1), name: HERDR_APP_DOC.into(), version: 4, value: doc.clone() }),
            ConnectorMsg::Sightings(SightingsMsg { snap: 1, machines: vec![sighting.clone()] }),
            ConnectorMsg::SnapshotEnd(Snap { snap: 1 }),
            ConnectorMsg::PrefsOffer(PrefsOffer { values: serde_json::from_value(json!({"theme": "moss", "font": null})).unwrap() }),
        ] {
            assert!(a.on_msg(m).is_none());
        }
        let u = link.unreviewed();
        assert_eq!((u.layout.as_ref().map(|(v, n)| (v, *n)), u.terminals_live), (Some((&doc, 4)), Some(2)));
        assert_eq!(u.offer.as_ref().and_then(|o| o.get("theme")), Some(&json!("moss")));
        assert!(st.watch.core(&core).is_none(), "nothing of it reaches the sync state");
        assert!(crate::import::sightings(&st.db.lock()).unwrap().is_empty(), "an unreviewed machine's sightings are not kept");
        let row = crate::machines::get(&st.db.lock(), &mid).unwrap().unwrap();
        let p = crate::import::review_preview(&st, &row).await;
        assert_eq!((p.source.as_str(), p.spaces.len(), p.spaces[0].terminals, p.terminals_live, p.prefs_known), ("live", 1, 1, 2, true));
        assert_eq!(p.prefs_differences.iter().map(|d| d.key.as_str()).collect::<Vec<_>>(), vec!["theme"], "the Hub holds no theme");
        // Reviewed: the kept data goes, sightings are recorded, offers are dropped.
        reviewed(&st, &link);
        assert!(link.unreviewed().layout.is_none() && link.unreviewed().offer.is_none());
        assert!(a.on_msg(ConnectorMsg::Sightings(SightingsMsg { snap: 2, machines: vec![sighting] })).is_none());
        assert_eq!(crate::import::sightings(&st.db.lock()).unwrap().len(), 1);
        assert!(a.on_msg(ConnectorMsg::PrefsOffer(PrefsOffer { values: serde_json::from_value(json!({"theme": "ink"})).unwrap() })).is_none());
        assert!(link.unreviewed().offer.is_none());
        // Offers count against the prefs budget (5 a second, burst 20): a flood closes 4429.
        let flood = (0..40).find_map(|_| a.on_msg(ConnectorMsg::PrefsOffer(PrefsOffer { values: Default::default() })));
        assert!(matches!(flood, Some(End::Close(code, _)) if code == close::RATE));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Finding 5: a machine the owner has not reviewed neither gets the preferences nor changes
    /// them (its prefs.local is answered with the Hub's values, nothing stored); the review pushes
    /// them, and its edits count from then on.
    #[tokio::test]
    async fn an_unreviewed_machine_neither_gets_nor_changes_the_preferences() {
        let dir = crate::db::tests::temp("link-prefs-review");
        let st = crate::State::for_tests(&dir, true);
        crate::prefs::commit(&st, &[pch("theme", json!("paper"), 0), pch("font", json!("Mono"), 0)], OWNER, 1).unwrap();
        let (link, mut out, mut cmd) = test_link("dv_r", "mc_r", &"r".repeat(32), 64, None);
        link.reviewed.store(false, Ordering::SeqCst);
        st.links.register(link.clone());
        crate::prefs::commit(&st, &[pch("theme", json!("ink"), 1)], OWNER, 2).unwrap();
        assert!(out.try_recv().is_err() && cmd.try_recv().is_err(), "no push before the review");
        let mut a = real_actor(&st, &link);
        assert!(a.on_msg(ConnectorMsg::PrefsLocal(rea_protocol::wire_connector::PrefsLocal { changes: vec![pch("theme", json!("graphite"), 2), pch("font", json!("Other"), 1), pch("zoom", json!(2), 0)] })).is_none());
        let r = texts(&mut out);
        assert_eq!(r.len(), 1);
        assert_eq!(r[0]["t"], "prefs.result");
        let got: Vec<(String, bool, u64, Value)> = r[0]["results"].as_array().unwrap().iter().map(|x| (x["key"].as_str().unwrap().to_owned(), x["ok"].as_bool().unwrap(), x["rev"].as_u64().unwrap(), x["current"].clone())).collect();
        assert_eq!(got, vec![("theme".into(), false, 2, json!("ink")), ("font".into(), false, 1, json!("Mono")), ("zoom".into(), false, 0, Value::Null)]);
        let s = crate::prefs::state(&st.db.lock());
        assert_eq!((s.values["theme"].clone(), s.revs["theme"], s.values["font"].clone()), (json!("ink"), 2, json!("Mono")), "nothing stored");
        // The owner reviews the machine: its actor pushes the preferences, and its edits count.
        reviewed(&st, &link);
        assert_eq!(deliver_for_tests(&st, &link, &mut cmd), 1);
        let pushed: Vec<Value> = texts(&mut out).into_iter().filter(|m| m["t"] == "prefs").collect();
        assert_eq!((pushed.len(), pushed[0]["values"]["theme"].as_str()), (1, Some("ink")));
        assert!(a.on_msg(ConnectorMsg::PrefsLocal(rea_protocol::wire_connector::PrefsLocal { changes: vec![pch("theme", json!("graphite"), 2)] })).is_none());
        assert_eq!(crate::prefs::state(&st.db.lock()).values["theme"], json!("graphite"));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Finding 13 (TM-21): the link's own limits on prefs.local, through on_frame: over 5 a second
    /// beyond a burst of 20 closes 4429; more than 14 changes closes 4400 with nothing stored; a
    /// held link is answered.
    #[test]
    fn prefs_local_is_limited_per_link_and_answered_while_held() {
        let dir = crate::db::tests::temp("link-prefs-limits");
        let st = crate::State::for_tests(&dir, true);
        let (link, mut out, _cmd) = test_link("dv_l", "mc_l", &"l".repeat(32), 256, None);
        st.links.register(link.clone());
        let mut a = real_actor(&st, &link);
        for i in 0..limits::PREFS_LOCAL_BURST {
            assert!(a.on_frame(prefs_frame(vec![pch("theme", json!("ink"), 0)])).is_none(), "message {i} is within the burst");
        }
        let end = (0..5).find_map(|_| a.on_frame(prefs_frame(vec![pch("theme", json!("ink"), 0)])));
        assert!(matches!(end, Some(End::Close(c, _)) if c == close::RATE), "{end:?}");
        assert!(texts(&mut out).iter().filter(|m| m["t"] == "prefs.result").count() >= limits::PREFS_LOCAL_BURST as usize, "each one within the limit was answered");
        // 15 changes in one message: a protocol error, nothing stored.
        let before = crate::prefs::state(&st.db.lock());
        let mut a = real_actor(&st, &link);
        let many: Vec<_> = (0..=limits::PREFS_CHANGES_MAX).map(|i| pch("theme", json!(format!("t{i}")), 1)).collect();
        let end = a.on_frame(prefs_frame(many));
        assert!(matches!(end, Some(End::Close(c, _)) if c == close::BAD_MESSAGE), "{end:?}");
        assert_eq!(crate::prefs::state(&st.db.lock()), before);
        assert!(texts(&mut out).is_empty());
        // A held link (its core changed) is answered: preferences are the owner's.
        let (held, mut hout, _hc) = test_link("dv_h", "mc_h", &"h".repeat(32), 64, Some(reason::CORE_IDENTITY_CHANGED));
        st.links.register(held.clone());
        let mut a = real_actor(&st, &held);
        assert!(a.on_frame(prefs_frame(vec![pch("font", json!("Mono"), 0)])).is_none());
        let r = texts(&mut hout);
        assert_eq!((r[0]["t"].as_str(), r[0]["results"][0]["ok"].as_bool(), r[0]["results"][0]["rev"].as_u64()), (Some("prefs.result"), Some(true), Some(1)));
        let _ = std::fs::remove_dir_all(dir);
    }

    // ---- shared preferences (S12 review round 2) ----------------------------------------------

    /// Finding 4: one rule for held links. A held link whose machine is reviewed gets the
    /// preferences right after its hold (they are the owner's), as any other link after its
    /// hello.ack, not only at the next change anywhere; an unreviewed one gets none. Neither is
    /// bound or gets the registry while held.
    #[test]
    fn a_held_reviewed_link_gets_the_preferences_after_its_hold() {
        let dir = crate::db::tests::temp("link-prefs-held");
        let st = crate::State::for_tests(&dir, true);
        crate::prefs::commit(&st, &[pch("theme", json!("ink"), 0)], OWNER, 1).unwrap();
        for (i, reviewed) in [true, false].into_iter().enumerate() {
            let (link, mut out, _cmd) = test_link(&format!("dv_held{i}"), &format!("mc_held{i}"), &format!("{i}").repeat(32), 64, Some(reason::CORE_IDENTITY_CHANGED));
            link.acked.store(false, Ordering::SeqCst);
            link.reviewed.store(reviewed, Ordering::SeqCst);
            st.links.register(link.clone());
            link.send(&HubMsg::Hold(rea_protocol::wire_connector::Reason { reason: reason::CORE_IDENTITY_CHANGED.into() }));
            after_first(&st, &link);
            let got = texts(&mut out);
            let kinds: Vec<&str> = got.iter().map(|m| m["t"].as_str().unwrap_or("")).collect();
            if reviewed {
                assert_eq!(kinds, vec!["hold", "prefs"], "reviewed: the push follows the hold");
                assert_eq!((got[1]["values"]["theme"].as_str(), got[1]["revs"]["theme"].as_u64()), (Some("ink"), Some(1)));
            } else {
                assert_eq!(kinds, vec!["hold"], "not reviewed: nothing until the review");
            }
            assert!(link.prefs_on() == reviewed && link.acked.load(Ordering::SeqCst));
        }
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Finding 5: a database error while a prefs.local is applied (or, for an unreviewed machine,
    /// while the Hub's values are read) is never answered: `ok:false` with the Hub's value would
    /// list conflicts that never happened on the desktop, and "Use server" would drop the edit.
    /// The link closes 1001 `internal`, nothing is stored, and the connector's resend next session
    /// is answered once the database works.
    #[test]
    fn a_database_error_closes_the_link_instead_of_answering_conflicts() {
        let dir = crate::db::tests::temp("link-prefs-dberr");
        let st = crate::State::for_tests(&dir, true);
        crate::prefs::commit(&st, &[pch("theme", json!("ink"), 0)], OWNER, 1).unwrap();
        let (link, mut out, _cmd) = test_link("dv_e", "mc_e", &"e".repeat(32), 64, None);
        st.links.register(link.clone());
        let internal = |end: Option<End>| matches!(end, Some(End::Close(c, ref why)) if c == close::GOING_AWAY && why == "internal");
        st.db
            .lock()
            .execute_batch(
                "CREATE TRIGGER rea_test_prefs_insert BEFORE INSERT ON prefs BEGIN SELECT RAISE(ABORT, 'disk I/O error (test)'); END;
                 CREATE TRIGGER rea_test_prefs_update BEFORE UPDATE ON prefs BEGIN SELECT RAISE(ABORT, 'disk I/O error (test)'); END;",
            )
            .unwrap();
        let mut a = real_actor(&st, &link);
        let end = a.on_frame(prefs_frame(vec![pch("theme", json!("moss"), 1), pch("zoom", json!(2), 0)]));
        assert!(internal(end), "closed, not answered");
        assert!(texts(&mut out).iter().all(|m| m["t"] != "prefs.result"), "no answer: nothing reads as a conflict");
        assert_eq!(crate::prefs::state(&st.db.lock()).values["theme"], json!("ink"), "nothing stored");
        // The database works again: the same edit (the connector's resend) is answered.
        st.db.lock().execute_batch("DROP TRIGGER rea_test_prefs_insert; DROP TRIGGER rea_test_prefs_update;").unwrap();
        let mut a = real_actor(&st, &link);
        assert!(a.on_frame(prefs_frame(vec![pch("theme", json!("moss"), 1)])).is_none());
        let r = texts(&mut out);
        assert_eq!((r[0]["t"].as_str(), r[0]["results"][0]["ok"].as_bool(), r[0]["results"][0]["rev"].as_u64()), (Some("prefs.result"), Some(true), Some(2)));
        // An unreviewed machine's refusal reads the Hub's values: a read error closes the same way.
        link.reviewed.store(false, Ordering::SeqCst);
        st.db.lock().execute_batch("ALTER TABLE prefs RENAME TO prefs_away;").unwrap();
        let mut a = real_actor(&st, &link);
        assert!(internal(a.on_frame(prefs_frame(vec![pch("theme", json!("paper"), 2)]))));
        assert!(texts(&mut out).is_empty());
        st.db.lock().execute_batch("ALTER TABLE prefs_away RENAME TO prefs;").unwrap();
        let _ = std::fs::remove_dir_all(dir);
    }

    // ---- shared preferences (S12 review round 3) ----------------------------------------------

    fn not_reading(end: &Option<End>) -> bool {
        matches!(end, Some(End::Close(c, why)) if *c == close::HEARTBEAT && why == NOT_READING)
    }

    /// Finding 2: an answer or a push that cannot be queued (the connector is not reading; the
    /// out queue is full) ends the link instead of being dropped: a lost `prefs.result` kept the
    /// connector's send of that key in flight for the rest of the session (nothing applied or
    /// published for it), and a lost push left the desktop on older values with `prefs_due`
    /// already cleared. The change itself is stored; the connector's resend next session is
    /// answered by the CAS.
    #[test]
    fn a_prefs_answer_or_push_that_cannot_be_queued_closes_the_link() {
        let dir = crate::db::tests::temp("link-prefs-full");
        let st = crate::State::for_tests(&dir, true);
        // A queue of one, taken: the connector reads nothing.
        let (link, mut out, mut cmd) = test_link("dv_q", "mc_q", &"q".repeat(32), 1, None);
        st.links.register(link.clone());
        assert!(link.send(&HubMsg::HelloAck(Empty {})));
        let mut a = real_actor(&st, &link);
        let end = a.on_frame(prefs_frame(vec![pch("theme", json!("moss"), 0)]));
        assert!(not_reading(&end), "{end:?}");
        assert_eq!(crate::prefs::state(&st.db.lock()).revs.get("theme"), Some(&1), "stored once; a resend is answered ok");
        // The push the change asked for: not queued either, so the link ends.
        assert!(matches!(cmd.try_recv(), Ok(Cmd::Prefs)));
        let mut a = real_actor(&st, &link);
        let end = a.on_cmd(Cmd::Prefs);
        assert!(not_reading(&end), "{end:?}");
        // With room, both go out (the same paths).
        assert_eq!(texts(&mut out).len(), 1, "only the hello.ack");
        let mut a = real_actor(&st, &link);
        assert!(a.on_cmd(Cmd::Prefs).is_none());
        assert_eq!(texts(&mut out)[0]["t"], "prefs");
        // The hello-time push of a held, reviewed link (sent before its actor runs) asks the actor
        // to close the same way.
        let (held, _hout, mut hcmd) = test_link("dv_qh", "mc_qh", &"w".repeat(32), 1, Some(reason::CORE_IDENTITY_CHANGED));
        held.acked.store(false, Ordering::SeqCst);
        st.links.register(held.clone());
        assert!(held.send(&HubMsg::Hold(rea_protocol::wire_connector::Reason { reason: reason::CORE_IDENTITY_CHANGED.into() })));
        after_first(&st, &held);
        assert!(matches!(hcmd.try_recv(), Ok(Cmd::Close(c, why)) if c == close::HEARTBEAT && why == NOT_READING));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// Finding 4: refused changes are answered, not logged one by one. 20 messages of 14 refused
    /// changes (within the link's burst) write one log line on the link; a machine not reviewed
    /// yet writes one line for all its messages. Every message is still answered in full.
    #[test]
    fn refused_prefs_changes_are_logged_once_per_link() {
        let dir = crate::db::tests::temp("link-prefs-log");
        let st = crate::State::for_tests(&dir, true);
        let (link, mut out, _cmd) = test_link("dv_g", "mc_g", &"g".repeat(32), 4096, None);
        st.links.register(link.clone());
        let mut a = real_actor(&st, &link);
        let junk = || {
            let mut v = vec![pch("zoom", json!(2), 0), pch("favorites", json!([]), 0), pch("font_weight", json!(5000), 0)];
            v.extend((0..limits::PREFS_CHANGES_MAX - 3).map(|i| pch(&format!("nonsense{i}"), json!(i), 0)));
            v
        };
        assert_eq!(junk().len(), limits::PREFS_CHANGES_MAX);
        for i in 0..limits::PREFS_LOCAL_BURST {
            assert!(a.on_frame(prefs_frame(junk())).is_none(), "message {i}");
        }
        assert_eq!(a.prefs_log.lines, 1, "one line on this link");
        let answers = texts(&mut out);
        assert_eq!(answers.len(), limits::PREFS_LOCAL_BURST as usize);
        assert!(answers.iter().all(|m| m["t"] == "prefs.result" && m["results"].as_array().is_some_and(|r| r.len() == limits::PREFS_CHANGES_MAX && r.iter().all(|x| x["ok"] == false))));
        assert!(crate::prefs::state(&st.db.lock()).values.is_empty(), "nothing stored");
        // A new link session logs again (once).
        let mut b = real_actor(&st, &link);
        assert!(b.on_frame(prefs_frame(junk())).is_none());
        assert_eq!(b.prefs_log.lines, 1);
        // Before the review: one line however many messages.
        let (u, mut uout, _uc) = test_link("dv_u", "mc_u", &"u".repeat(32), 4096, None);
        u.reviewed.store(false, Ordering::SeqCst);
        st.links.register(u.clone());
        let mut c = real_actor(&st, &u);
        for _ in 0..10 {
            assert!(c.on_frame(prefs_frame(vec![pch("theme", json!("ink"), 0), pch("zoom", json!(2), 0)])).is_none());
        }
        assert_eq!(c.prefs_log.lines, 1);
        assert_eq!(texts(&mut uout).len(), 10, "each answered");
        let _ = std::fs::remove_dir_all(dir);
    }
}
