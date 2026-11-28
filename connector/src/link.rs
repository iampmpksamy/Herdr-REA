//! One rea-connector.v1 session with the Hub (contract connector_protocol): the outbound WSS dial,
//! mutual authentication with the pinned Hub key, capability negotiation (hello), the snapshot,
//! then the session loop: requests through the gate, core events projected and paced, documents
//! forwarded, heartbeats, the kill switch, key rotation and graceful shutdown.
//!
//! The connector only dials out. Before `hello.ack` it sends no snapshot and runs no op; if the
//! Hub's challenge or welcome does not verify against the key pinned at pairing it closes 4401,
//! writes `auth_required` / `server_identity_changed`, and sends nothing more. A close that
//! arrives before the welcome verified proves nothing about the peer ([`Ended::PreAuthClosed`]):
//! the daemon never deletes a key or device.json for it.
//!
//! Nothing in a session waits on the Hub: once online, every write goes through a writer task
//! with a bounded queue (a Hub that stops reading cannot block the session), and every slow step
//! (dial, handshake, snapshot, core reads, the key store) races the local stop commands, so the
//! kill switch, `stop` and SIGTERM act within their 2 s / 3 s budgets in every phase.

use crate::audit::{Audit, Line};
use crate::core_link::{CoreApi, LocalCore};
use crate::events::{Coalescer, DocDebounce, Pacer};
use crate::http::HubUrl;
use crate::keystore::{CfAccess, Keys, Slot};
use crate::ops::{self, Decision, OpCtx};
use crate::paths::{self, Home};
use crate::state::DeviceFile;
use crate::status::{State, StatusWriter, Sync as SyncState};
use crate::leases::{Arbiter, Gate};
use crate::streams::Streams;
use crate::{agents, policy, snapshot};
use futures_util::stream::SplitSink;
use futures_util::{FutureExt, SinkExt, StreamExt};
use rea_protocol::auth::{self, KeyPair};
use rea_protocol::lease::{self, ControlDoc};
use rea_protocol::wire_connector::{
    ConnectorMsg, CoreEvent, CoreLine, CoreLinkState, CoreState, DeviceRotate, Empty, ErrorBody, ErrorCode, Hello, HelloCore, HubMsg, KeyStore, LocalPolicy, Op, OpDedupe, Os, Policy, PolicyChanged, Reason, Request, Response,
    SnapshotReason, SnapshotStarted, Ts, WireError, close, decode_data, doc_messages, parse_text, project_event, reason,
};
use rea_protocol::{CasStep, HERDR_APP_DOC, REA_CONTROL_DOC, cas_update, limits};
use rustls::ClientConfig;
use serde_json::Value;
use std::collections::VecDeque;
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use std::task::{Context as TaskContext, Poll};
use std::time::{Duration, Instant};
use tokio::io::{AsyncRead, AsyncWrite, ReadBuf};
use tokio::sync::mpsc;
use tokio_tungstenite::WebSocketStream;
use tokio_tungstenite::tungstenite::client::IntoClientRequest;
use tokio_tungstenite::tungstenite::http::HeaderValue;
use tokio_tungstenite::tungstenite::protocol::frame::coding::CloseCode;
use tokio_tungstenite::tungstenite::protocol::{CloseFrame, WebSocketConfig};
use tokio_tungstenite::tungstenite::{Error as WsError, Message};

pub type Ws = WebSocketStream<Capped>;

/// The current core, shared by the session and its ops (None while the core link is down).
pub type CoreSlot<C> = Arc<RwLock<Option<LocalCore<C>>>>;

pub fn current<C: CoreApi>(slot: &CoreSlot<C>) -> Option<LocalCore<C>> {
    slot.read().unwrap_or_else(|e| e.into_inner()).clone().filter(LocalCore::alive)
}

/// What the core supervisor tells a session.
pub enum CoreMsg<C: CoreApi> {
    Up(LocalCore<C>),
    Line(CoreLine),
    Down,
    /// The supervisor dropped events (the session was not reading): snapshot again.
    Overflow,
}

/// Local commands (signals, the inbox, the policy watcher).
#[derive(Clone, Debug)]
pub enum Control {
    Shutdown(&'static str),
    SyncNow,
    Repair { dry_run: bool },
    Rotate,
    Policy(Box<LocalPolicy>),
    /// settings.json changed (the file watcher): shared preferences edited here are looked for.
    Settings,
    /// `prefs resolve --key <k> --use server|local` (the inbox). `id`: the CLI's, which waits for
    /// the outcome noted under it in status.json (`prefs_resolved`).
    PrefsResolve { key: String, use_: crate::prefs::Use, id: Option<String> },
}

/// How a session ended.
#[derive(Debug, PartialEq)]
pub enum Ended {
    /// The upgrade was refused with an HTTP status (404: connectors are disabled).
    Http(u16),
    /// The Hub could not be reached (network, the WebSocket handshake).
    Unreachable(String),
    /// The TLS handshake failed: `code` is `tls` (the Hub's certificate was refused) or
    /// `tls_failed` (any other handshake failure), see [`crate::tls::TlsFailure`].
    Tls { code: &'static str, message: String },
    /// The challenge or welcome did not verify against the pinned Hub (we closed 4401).
    IdentityChanged(String),
    /// The peer closed the link before its welcome verified. Nothing about the peer is proven
    /// (TM-02: any TLS-valid endpoint can send this), so it never deletes keys or device.json.
    PreAuthClosed { code: u16, reason: String },
    /// The authenticated Hub closed the link with this code and reason.
    Closed { code: u16, reason: String },
    /// No traffic for 45 s, or a transport error.
    Dead(String),
    /// We closed it because the Hub broke the protocol (4400, 4413, 4429).
    ProtocolError(u16, String),
    /// A local graceful shutdown (bye, leases cleared, close 1000).
    Shutdown(&'static str),
    /// The Hub revoked this device: after the welcome, or before it with a revocation signed over
    /// this handshake's device nonce (streams detached, leases cleared).
    Revoked,
}

/// What a session needs that outlives it.
pub struct LinkSettings {
    pub url: HubUrl,
    pub tls: Arc<ClientConfig>,
    pub cf_access: Option<CfAccess>,
    /// The core session name (hello.core.session).
    pub session: String,
}

pub struct SessionCtx<'a, C: CoreApi> {
    pub home: &'a Home,
    pub settings: &'a LinkSettings,
    pub keys: &'a Keys,
    /// The key this session authenticates with (rotation replaces it).
    pub key: &'a mut KeyPair,
    /// `key` came from the slot 'next' (rotation crash recovery). It is promoted to 'current'
    /// as soon as the welcome verifies; until then no rotation starts in this session.
    pub using_next: bool,
    /// A key waits in 'next' although this session uses 'current' (the Hub refused 'next' last
    /// time, or a rotation was never acknowledged): the session offers it again with
    /// `device.rotate`, never a new one in its place.
    pub next_waiting: bool,
    pub device: &'a mut DeviceFile,
    pub policy: &'a mut LocalPolicy,
    pub core_slot: CoreSlot<C>,
    pub core_rx: &'a mut mpsc::Receiver<CoreMsg<C>>,
    pub control: &'a mut mpsc::Receiver<Control>,
    pub status: &'a mut StatusWriter,
    pub audit: Arc<Audit>,
    /// op_id deduplication, shared with the op tasks (they record their own result, even after
    /// their session ended or their reply went out as "outcome unknown").
    pub dedupe: Arc<Mutex<OpDedupe>>,
    /// Ops running on this machine (a timed-out op keeps its slot until it really ends).
    pub inflight: Arc<AtomicU32>,
    pub layout: Arc<tokio::sync::Mutex<()>>,
    /// The lease arbiter of this core (it outlives sessions: expiry and kept channels go on
    /// while the Hub link is down).
    pub leases: Arc<Arbiter<C>>,
    /// The prompts this connector answered (outlives sessions; kept in `answered.json`).
    pub answered: Arc<crate::answers::Answered>,
    /// Uploads under way (S14; they outlive sessions, never the files capability).
    pub files: Arc<crate::files::Transfers>,
    /// Shared preferences (outlive sessions: pending edits wait in `prefs-pending.json`).
    pub prefs: &'a mut crate::prefs::Prefs,
    /// Set when the session reached hello.ack.
    pub online_since: Option<Instant>,
    /// Local commands the session took and never got to (its dial or authentication failed, or
    /// it ended first) that still mean something offline: a policy, settings.json changed, a
    /// `prefs resolve`. The daemon's wait handles them (review S12: a resolve sent while the
    /// connector dialled was dropped).
    pub leftover: Vec<Control>,
}

// ---- the capped pre-auth reader ------------------------------------------------------------------

/// Bytes the Hub may send before `hello.ack` (the upgrade response, auth.challenge, welcome,
/// hello.ack or hold, pings). The contract caps each pre-auth message at 4 KiB; without this cap
/// tungstenite would buffer a frame up to the post-auth 1 MiB before its size is checked (PR-31).
pub const PREAUTH_READ_BUDGET: usize = 32 * 1024;

/// The Hub stream with a read budget that is lifted after `hello.ack`.
pub struct Capped {
    inner: crate::tls::Stream,
    left: Arc<AtomicUsize>,
}

impl Capped {
    pub fn new(inner: crate::tls::Stream) -> Capped {
        Capped { inner, left: Arc::new(AtomicUsize::new(PREAUTH_READ_BUDGET)) }
    }

    /// Authentication completed: no cap beyond the WebSocket message limits.
    pub fn lift(&self) {
        self.left.store(usize::MAX, Ordering::Relaxed);
    }
}

impl AsyncRead for Capped {
    fn poll_read(self: Pin<&mut Self>, cx: &mut TaskContext<'_>, buf: &mut ReadBuf<'_>) -> Poll<std::io::Result<()>> {
        let this = self.get_mut();
        let left = this.left.load(Ordering::Relaxed);
        if left == usize::MAX {
            return Pin::new(&mut this.inner).poll_read(cx, buf);
        }
        if left == 0 {
            return Poll::Ready(Err(std::io::Error::other("the Hub sent more than the pre-authentication limit")));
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

impl AsyncWrite for Capped {
    fn poll_write(self: Pin<&mut Self>, cx: &mut TaskContext<'_>, buf: &[u8]) -> Poll<std::io::Result<usize>> {
        Pin::new(&mut self.get_mut().inner).poll_write(cx, buf)
    }
    fn poll_flush(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_flush(cx)
    }
    fn poll_shutdown(self: Pin<&mut Self>, cx: &mut TaskContext<'_>) -> Poll<std::io::Result<()>> {
        Pin::new(&mut self.get_mut().inner).poll_shutdown(cx)
    }
}

fn ws_config() -> WebSocketConfig {
    let mut c = WebSocketConfig::default();
    // Inbound Hub messages: text 1 MiB, binary 64 KiB plus the 5-byte header. Before hello.ack
    // the byte budget of [`Capped`] applies as well.
    c.max_message_size = Some(limits::CONNECTOR_MAX_TEXT);
    c.max_frame_size = Some(limits::CONNECTOR_MAX_TEXT);
    c
}

/// Dials `<hub>/api/v2/connector` with `Sec-WebSocket-Protocol: rea-connector.v1`, no Origin and
/// no Cookie (the Hub refuses both), plus the Cloudflare Access headers when a token is stored.
pub async fn dial(settings: &LinkSettings) -> Result<Ws, Ended> {
    let (stream, _) = crate::tls::connect(&settings.url, &settings.tls).await.map_err(|e| match crate::tls::failure_code(&e) {
        Some(code) => Ended::Tls { code, message: format!("{e:#}") },
        None => Ended::Unreachable(format!("{e:#}")),
    })?;
    let mut req = settings.url.ws("/api/v2/connector").into_client_request().map_err(|e| Ended::Unreachable(e.to_string()))?;
    req.headers_mut().insert("Sec-WebSocket-Protocol", HeaderValue::from_static(rea_protocol::CONNECTOR_PROTOCOL));
    if let Some(h) = settings.cf_access.as_ref().and_then(CfAccess::headers) {
        for (k, v) in h {
            if let Ok(v) = HeaderValue::from_str(&v) {
                req.headers_mut().insert(k, v);
            }
        }
    }
    let fut = tokio_tungstenite::client_async_with_config(req, Capped::new(stream), Some(ws_config()));
    match tokio::time::timeout(Duration::from_secs(10), fut).await {
        Err(_) => Err(Ended::Unreachable("the WebSocket upgrade timed out".into())),
        Ok(Err(WsError::Http(resp))) => Err(Ended::Http(resp.status().as_u16())),
        Ok(Err(e)) => Err(Ended::Unreachable(e.to_string())),
        Ok(Ok((ws, resp))) => {
            let proto = resp.headers().get("Sec-WebSocket-Protocol").and_then(|v| v.to_str().ok());
            if proto != Some(rea_protocol::CONNECTOR_PROTOCOL) {
                return Err(Ended::Unreachable("the Hub did not accept rea-connector.v1".into()));
            }
            Ok(ws)
        }
    }
}

/// A write before the link is online (auth.proof, hello, pongs): bounded, so a peer that does
/// not read cannot hold the handshake.
async fn send_direct(ws: &mut Ws, msg: &ConnectorMsg) -> Result<(), Ended> {
    let text = serde_json::to_string(msg).expect("serializable");
    match tokio::time::timeout(Duration::from_secs(10), ws.send(Message::Text(text.into()))).await {
        Ok(Ok(())) => Ok(()),
        Ok(Err(e)) => Err(Ended::Dead(e.to_string())),
        Err(_) => Err(Ended::Dead("the Hub did not read the handshake".into())),
    }
}

async fn close_with(ws: &mut Ws, code: u16, why: &str) {
    let frame = CloseFrame { code: CloseCode::from(code), reason: why.to_owned().into() };
    let _ = tokio::time::timeout(Duration::from_secs(1), ws.close(Some(frame))).await;
}

/// Runs `fut` unless a stop arrives first (Shutdown, or the policy turning remote access off):
/// then Err(the bye reason). Other commands that arrive meanwhile are kept, in order, for the
/// session loop; a policy among them reaches `answers` (an online session's) at once, so an
/// answer on its way never waits for the loop to see answers turned off (review S11 round 3).
async fn race<T>(rx: &mut mpsc::Receiver<Control>, held: &mut VecDeque<Control>, answers: Option<&crate::answers::Answered>, fut: impl Future<Output = T>) -> Result<T, &'static str> {
    tokio::pin!(fut);
    let mut open = true;
    loop {
        tokio::select! {
            biased;
            c = rx.recv(), if open => match c {
                None => open = false,
                Some(Control::Shutdown(why)) => return Err(why),
                Some(Control::Policy(p)) if !p.remote_access => {
                    if let Some(a) = answers {
                        a.set_live(Some(&p));
                    }
                    return Err(reason::BYE_REMOTE_ACCESS_OFF);
                }
                Some(c) => {
                    if let (Some(a), Control::Policy(p)) = (answers, &c) {
                        a.set_live(Some(p));
                    }
                    if held.len() < 64 {
                        held.push_back(c);
                    }
                }
            },
            v = &mut fut => return Ok(v),
        }
    }
}

/// The next local command: those kept by [`race`] first.
async fn next_control(rx: &mut mpsc::Receiver<Control>, held: &mut VecDeque<Control>) -> Option<Control> {
    if let Some(c) = held.pop_front() {
        return Some(c);
    }
    rx.recv().await
}

/// The next Hub text message during authentication (binary or other frames break the protocol).
/// `verified`: the welcome has verified on this socket (a close is then the Hub's).
async fn auth_next(ws: &mut Ws, deadline: Instant, verified: bool) -> Result<HubMsg, Ended> {
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        let m = match tokio::time::timeout(left, ws.next()).await {
            Err(_) => return Err(Ended::Dead("authentication timed out".into())),
            Ok(None) => return Err(Ended::Dead("the Hub closed the connection".into())),
            Ok(Some(Err(e))) => return Err(Ended::Dead(e.to_string())),
            Ok(Some(Ok(m))) => m,
        };
        match m {
            Message::Text(t) => {
                if t.len() > limits::CONNECTOR_PREAUTH_MAX_TEXT {
                    close_with(ws, close::TOO_LARGE, "too large").await;
                    return Err(Ended::ProtocolError(close::TOO_LARGE, "pre-auth message too large".into()));
                }
                return match parse_text::<HubMsg>(&t, limits::CONNECTOR_PREAUTH_MAX_TEXT) {
                    Ok(msg) => Ok(msg),
                    Err(e) => {
                        close_with(ws, close::BAD_MESSAGE, "bad message").await;
                        Err(Ended::ProtocolError(close::BAD_MESSAGE, e.to_string()))
                    }
                };
            }
            Message::Close(f) => {
                let (code, why) = f.map(|f| (u16::from(f.code), f.reason.as_str().to_owned())).unwrap_or((1005, String::new()));
                let reason = rea_protocol::sanitize::display(&why, 64);
                return Err(if verified { Ended::Closed { code, reason } } else { Ended::PreAuthClosed { code, reason } });
            }
            Message::Ping(_) | Message::Pong(_) => continue,
            _ => {
                close_with(ws, close::BAD_MESSAGE, "bad message").await;
                return Err(Ended::ProtocolError(close::BAD_MESSAGE, "binary before authentication".into()));
            }
        }
    }
}

/// Mutual authentication: verifies the challenge against the pinned Hub, proves the device key,
/// verifies the welcome is bound to our nonce. Returns the welcome's clock offset (ms).
pub async fn authenticate(ws: &mut Ws, device: &DeviceFile, key: &KeyPair) -> Result<(i64, rea_protocol::wire_connector::Welcome), Ended> {
    let deadline = Instant::now() + Duration::from_millis(limits::CONNECTOR_PREAUTH_MS);
    let challenge = match auth_next(ws, deadline, false).await? {
        HubMsg::AuthChallenge(c) => c,
        _ => {
            close_with(ws, close::BAD_MESSAGE, "expected auth.challenge").await;
            return Err(Ended::ProtocolError(close::BAD_MESSAGE, "expected auth.challenge".into()));
        }
    };
    if let Err(e) = auth::verify_challenge(&device.hub_id, &device.hub_pubkey, &challenge, paths::now_ms()) {
        close_with(ws, close::AUTH, reason::SERVER_IDENTITY_CHANGED).await;
        return Err(Ended::IdentityChanged(format!("the challenge does not verify: {e}")));
    }
    let proof = auth::sign_proof(key, &device.hub_id, &challenge.hub_nonce, &device.device_id, paths::now_ms()).map_err(|e| Ended::IdentityChanged(e.to_string()))?;
    let device_nonce = proof.device_nonce.clone();
    send_direct(ws, &ConnectorMsg::AuthProof(proof)).await?;
    let welcome = match auth_next(ws, deadline, false).await? {
        HubMsg::Welcome(w) => w,
        HubMsg::Revoked(r) => {
            // Before the welcome only a revocation signed over our own nonce counts.
            let signed = r.sig.as_deref().is_some_and(|sig| auth::verify_revoked(&device.hub_pubkey, &device.hub_id, &device.device_id, &device_nonce, sig).is_ok());
            close_with(ws, close::NORMAL, reason::BYE_REVOKED).await;
            return Err(if signed { Ended::Revoked } else { Ended::PreAuthClosed { code: close::REVOKED, reason: "unsigned revoked".into() } });
        }
        _ => {
            close_with(ws, close::BAD_MESSAGE, "expected welcome").await;
            return Err(Ended::ProtocolError(close::BAD_MESSAGE, "expected welcome".into()));
        }
    };
    if let Err(e) = auth::verify_welcome(&device.hub_pubkey, &device.hub_id, &device_nonce, &welcome) {
        close_with(ws, close::AUTH, reason::SERVER_IDENTITY_CHANGED).await;
        return Err(Ended::IdentityChanged(format!("the welcome does not verify: {e}")));
    }
    if welcome.machine_id != device.machine_id {
        close_with(ws, close::AUTH, reason::SERVER_IDENTITY_CHANGED).await;
        return Err(Ended::IdentityChanged("the welcome names another machine".into()));
    }
    // Saturating: a wild server time must not overflow (it only skews freshness checks).
    let offset = (i128::from(welcome.server_time_ms) - i128::from(paths::now_ms())).clamp(i128::from(i64::MIN), i128::from(i64::MAX)) as i64;
    Ok((offset, welcome))
}

fn hostname() -> String {
    #[cfg(target_os = "linux")]
    {
        std::fs::read_to_string("/proc/sys/kernel/hostname").map(|s| s.trim().to_owned()).unwrap_or_default()
    }
    #[cfg(not(target_os = "linux"))]
    {
        std::env::var("COMPUTERNAME").or_else(|_| std::env::var("HOSTNAME")).unwrap_or_default()
    }
}

/// The hello for this core and policy (sanitized). `view`: the policy as the Hub sees it
/// ([`crate::policy::hub_view`]: with the read-only shared folders, S14 narrowing review F9).
pub fn hello<C: CoreApi>(core: &LocalCore<C>, view: Policy, session: &str, device: &DeviceFile) -> Hello {
    let h = core.hello();
    let mut hello = Hello {
        protocol: rea_protocol::CONNECTOR_PROTOCOL.into(),
        connector_version: crate::VERSION.into(),
        app_version: crate::VERSION.into(),
        os: if cfg!(windows) { Os::Windows } else { Os::Linux },
        arch: std::env::consts::ARCH.into(),
        hostname: hostname(),
        device_name: device.display_name(),
        desktop_lease_support: true,
        core: HelloCore {
            id: core.core_id(),
            name: core.core_name(),
            version: core.core_version(),
            generation: h.get("generation").and_then(Value::as_u64).unwrap_or(0),
            session: session.into(),
            features: h.get("features").and_then(Value::as_array).into_iter().flatten().filter_map(|f| f.as_str().map(str::to_owned)).collect(),
            keeps_running_after_logout: h.get("keeps_running_after_logout").and_then(Value::as_bool),
        },
        policy: view,
        agents: agents::detect(),
        adapters: crate::answers::adapters(),
        key_store: device.key_store,
    };
    hello.sanitize();
    hello
}

/// Removes every remote rea.control entry (graceful shutdown, revocation), one CAS write.
pub async fn clear_leases<C: CoreApi>(core: &LocalCore<C>) -> Result<usize, String> {
    let mut store = core.doc(REA_CONTROL_DOC);
    let r = cas_update::<_, usize, String, _>(&mut store, limits::LEASE_CAS_ATTEMPTS, |v: &Value, _| {
        if v.is_null() {
            return Ok(CasStep::Done(0));
        }
        let doc = ControlDoc::parse_repairing(v).map_err(|e| e.to_string())?.doc;
        Ok(match lease::clear_all(&doc) {
            Some(next) => CasStep::Write(next.to_value(), doc.terminals.len()),
            None => CasStep::Done(0),
        })
    })
    .await;
    r.map(|(_, n)| n).map_err(|e| e.to_string())
}

/// 'next' authenticated on a verified welcome: the Hub holds it, so it becomes 'current' now
/// (TM-06). Only the key that authenticated is promoted, never whatever the slot holds.
async fn promote_next(keys: &Keys, authenticated: &str) -> anyhow::Result<()> {
    match keys.key(Slot::Next).await? {
        Some(k) if k.public_b64u() == authenticated => keys.promote(Slot::Next, Slot::Current).await,
        Some(_) => anyhow::bail!("the key in 'next' is not the one that authenticated"),
        None => anyhow::bail!("'next' is empty"),
    }
}

// ---- the writer -----------------------------------------------------------------------------------

/// What the writer sends. `Binary` is a DATA frame (terminal output); its acknowledgement fires
/// once the socket took it, so the stream credits its core channel only then.
pub enum Out {
    Text(String),
    Binary(Vec<u8>, Option<tokio::sync::oneshot::Sender<()>>),
    Ping,
    Close(u16, String),
}

/// The write half of an online link. A task owns the socket's sink; the session only queues,
/// so a Hub that stops reading never blocks the kill switch, `stop`, heartbeats or the 45 s
/// dead-link check. The queue is bounded by [`limits::LINK_OUTBOUND_QUEUE`] (events are dropped
/// for a `missed` snapshot above it; anything else ends the link).
struct Writer {
    tx: Option<mpsc::UnboundedSender<Out>>,
    queued: Arc<AtomicUsize>,
    task: tokio::task::JoinHandle<Option<SplitSink<Ws, Message>>>,
    joined: bool,
    /// The socket's write half once the task ended in time ([`Writer::shutdown`]): after a
    /// protocol error it is put back together with the read half to close gracefully ([`linger`]).
    sink: Option<SplitSink<Ws, Message>>,
}

/// Sends what the session queues; returns the write half when the queue ends (a close frame sent,
/// the queue dropped) or a write failed.
async fn write_loop(mut sink: SplitSink<Ws, Message>, mut rx: mpsc::UnboundedReceiver<Out>, queued: Arc<AtomicUsize>) -> Option<SplitSink<Ws, Message>> {
    // A single write that does not complete within the dead-link time: the Hub stopped reading.
    let stall = Duration::from_millis(limits::LINK_DEAD_MS);
    while let Some(o) = rx.recv().await {
        let mut ack = None;
        let (m, n) = match o {
            Out::Text(t) => {
                let n = t.len();
                (Message::Text(t.into()), n)
            }
            Out::Binary(b, a) => {
                ack = a;
                (Message::Binary(b.into()), 0)
            }
            Out::Ping => (Message::Ping(Vec::new().into()), 0),
            Out::Close(code, why) => {
                let frame = CloseFrame { code: CloseCode::from(code), reason: why.into() };
                let _ = tokio::time::timeout(Duration::from_secs(1), sink.send(Message::Close(Some(frame)))).await;
                return Some(sink);
            }
        };
        let ok = matches!(tokio::time::timeout(stall, sink.send(m)).await, Ok(Ok(())));
        queued.fetch_sub(n, Ordering::Relaxed);
        if !ok {
            return Some(sink);
        }
        if let Some(a) = ack {
            let _ = a.send(());
        }
    }
    let _ = tokio::time::timeout(Duration::from_secs(1), sink.close()).await;
    Some(sink)
}

impl Writer {
    fn spawn(sink: SplitSink<Ws, Message>) -> Writer {
        let (tx, rx) = mpsc::unbounded_channel();
        let queued = Arc::new(AtomicUsize::new(0));
        let task = tokio::spawn(write_loop(sink, rx, queued.clone()));
        Writer { tx: Some(tx), queued, task, joined: false, sink: None }
    }

    fn queued(&self) -> usize {
        self.queued.load(Ordering::Relaxed)
    }

    /// A sender for the stream pumps (DATA, stream.size, stream.closed), in order with the rest
    /// and counted in the same outbound queue.
    fn sender(&self) -> Option<OutTx> {
        self.tx.clone().map(|tx| OutTx { tx, queued: self.queued.clone() })
    }

    fn dead(&self) -> bool {
        self.task.is_finished()
    }

    fn push(&self, o: Out) -> bool {
        let n = if let Out::Text(t) = &o { t.len() } else { 0 };
        self.queued.fetch_add(n, Ordering::Relaxed);
        self.tx.as_ref().is_some_and(|tx| tx.send(o).is_ok())
    }

    /// Lets the queue drain (a close frame last, if one was pushed) for at most `budget`, then
    /// drops the socket's write half whatever is pending (it is kept in [`Writer::sink`] when the
    /// task ended in time).
    async fn shutdown(&mut self, budget: Duration) {
        self.tx = None;
        if self.joined {
            return;
        }
        self.joined = true;
        match tokio::time::timeout(budget, &mut self.task).await {
            Ok(Ok(sink)) => self.sink = sink,
            Ok(Err(_)) => {}
            Err(_) => self.task.abort(),
        }
    }
}

impl Drop for Writer {
    fn drop(&mut self) {
        self.task.abort();
    }
}

/// The writer's queue as the stream pumps use it: text is counted like [`Writer::push`] counts
/// it (the writer subtracts what it sent), DATA is bounded by the Hub's credit instead.
#[derive(Clone)]
pub struct OutTx {
    tx: mpsc::UnboundedSender<Out>,
    queued: Arc<AtomicUsize>,
}

impl OutTx {
    /// False when the writer is gone.
    pub fn send(&self, o: Out) -> bool {
        let n = if let Out::Text(t) = &o { t.len() } else { 0 };
        self.queued.fetch_add(n, Ordering::Relaxed);
        if self.tx.send(o).is_err() {
            self.queued.fetch_sub(n, Ordering::Relaxed);
            return false;
        }
        true
    }

    /// A pump's channel for tests (nothing counts the queue).
    pub fn for_tests(tx: mpsc::UnboundedSender<Out>) -> OutTx {
        OutTx { tx, queued: Arc::new(AtomicUsize::new(0)) }
    }
}

// ---- inbound limits ---------------------------------------------------------------------------

/// A token bucket over what the Hub sends (contract: 20 ops per second with a burst of 50, and
/// 300 messages per second with a burst of 2000; over the limit closes 4429).
#[derive(Debug)]
pub struct Bucket {
    tokens: f64,
    rate: f64,
    burst: f64,
    last: Instant,
}

impl Bucket {
    pub fn new(rate: u32, burst: u32, now: Instant) -> Bucket {
        Bucket { tokens: f64::from(burst), rate: f64::from(rate), burst: f64::from(burst), last: now }
    }

    /// One more message: false when the budget is spent.
    pub fn take(&mut self, now: Instant) -> bool {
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

/// A requested snapshot runs at most this often; requests in between share the next one.
const SNAPSHOT_MIN_GAP: Duration = Duration::from_secs(1);
/// registry.json is rewritten at most this often (and only when the push changed it).
const REGISTRY_MIN_GAP: Duration = Duration::from_secs(1);

struct Rotation {
    next: KeyPair,
    deadline: Instant,
}

type OpResult = (u64, Result<Value, ErrorBody>);

/// One authenticated session. Returns when it ends; the daemon decides what comes next. Commands
/// it took and did not handle are left in `ctx.leftover` (those that mean something offline).
pub async fn run<C: CoreApi>(ctx: &mut SessionCtx<'_, C>) -> Ended {
    let mut held = VecDeque::new();
    let end = run_session(ctx, &mut held).await;
    ctx.leftover.extend(held.into_iter().filter(|c| matches!(c, Control::Policy(_) | Control::Settings | Control::PrefsResolve { .. })));
    end
}

async fn run_session<C: CoreApi>(ctx: &mut SessionCtx<'_, C>, held_ctl: &mut VecDeque<Control>) -> Ended {
    // The policy file is the truth: re-read it rather than trust a copy from before the wait
    // (uploads under way end when it turned Files off or changed the roots: S14 review).
    let fresh = policy::effective(ctx.home);
    ctx.files.policy_changed(ctx.policy, &fresh);
    *ctx.policy = fresh;
    if !ctx.policy.remote_access {
        return Ended::Shutdown(reason::BYE_REMOTE_ACCESS_OFF);
    }
    let mut ws = match race(ctx.control, held_ctl, None, dial(ctx.settings)).await {
        Err(why) => return Ended::Shutdown(why),
        Ok(Err(e)) => return e,
        Ok(Ok(ws)) => ws,
    };
    let (offset, _welcome) = match race(ctx.control, held_ctl, None, authenticate(&mut ws, ctx.device, ctx.key)).await {
        Err(why) => {
            close_with(&mut ws, close::NORMAL, why).await;
            return Ended::Shutdown(why);
        }
        Ok(Err(e)) => return lingered(ws, e).await,
        Ok(Ok(x)) => x,
    };
    // Rotation crash recovery: 'next' authenticated, so the Hub holds it.
    let mut recovered = false;
    if ctx.using_next {
        match race(ctx.control, held_ctl, None, promote_next(ctx.keys, &ctx.key.public_b64u())).await {
            Err(why) => {
                close_with(&mut ws, close::NORMAL, why).await;
                return Ended::Shutdown(why);
            }
            Ok(Ok(())) => {
                ctx.using_next = false;
                ctx.next_waiting = false;
                ctx.device.key_created_at = Some(paths::now_ms());
                let _ = ctx.device.save(ctx.home);
                ctx.audit.write(&Line::new("device_rotated", "ok").detail("recovered"));
                recovered = true;
            }
            Ok(Err(e)) => crate::warn!("the authenticated 'next' key is not promoted yet: {e:#}"),
        }
    }
    let Some(core) = current(&ctx.core_slot) else {
        close_with(&mut ws, close::GOING_AWAY, "core unavailable").await;
        return Ended::Dead("the local core is unavailable".into());
    };
    // hello carries the policy in force right now (a change during the dial is not lost).
    let fresh = policy::effective(ctx.home);
    ctx.files.policy_changed(ctx.policy, &fresh);
    *ctx.policy = fresh;
    if !ctx.policy.remote_access {
        ctx.audit.write(&Line::new("remote_access_off", "ok"));
        close_with(&mut ws, close::NORMAL, reason::BYE_REMOTE_ACCESS_OFF).await;
        return Ended::Shutdown(reason::BYE_REMOTE_ACCESS_OFF);
    }
    let view = crate::policy::hub_view_async(ctx.policy, &ctx.home.app_home).await;
    let hello_msg = ConnectorMsg::Hello(Box::new(hello(&core, view, &ctx.settings.session, ctx.device)));
    match race(ctx.control, held_ctl, None, send_direct(&mut ws, &hello_msg)).await {
        Err(why) => {
            close_with(&mut ws, close::NORMAL, why).await;
            return Ended::Shutdown(why);
        }
        Ok(Err(e)) => return e,
        Ok(Ok(())) => {}
    }
    let deadline = Instant::now() + Duration::from_millis(limits::CONNECTOR_PREAUTH_MS);
    let ack = race(ctx.control, held_ctl, None, async {
        loop {
            match auth_next(&mut ws, deadline, true).await {
                Ok(HubMsg::HelloAck(_)) => break Ok(None),
                Ok(HubMsg::Hold(r)) => break Ok(Some(r.reason)),
                Ok(HubMsg::Ping(Ts { ts })) => {
                    if let Err(e) = send_direct(&mut ws, &ConnectorMsg::Pong(Ts { ts })).await {
                        break Err(e);
                    }
                }
                Ok(HubMsg::Revoked(_)) => break Err(Ended::Revoked),
                Ok(_) => {
                    close_with(&mut ws, close::BAD_MESSAGE, "expected hello.ack").await;
                    break Err(Ended::ProtocolError(close::BAD_MESSAGE, "expected hello.ack".into()));
                }
                Err(e) => break Err(e),
            }
        }
    })
    .await;
    let held = match ack {
        Err(why) => {
            close_with(&mut ws, close::NORMAL, why).await;
            return Ended::Shutdown(why);
        }
        Ok(Err(e)) => return lingered(ws, e).await,
        Ok(Ok(h)) => h.map(|r| rea_protocol::sanitize::display(&r, limits::SHORT_TEXT_MAX_CHARS)),
    };
    ws.get_ref().lift();
    let (sink, mut stream) = ws.split();
    let now = Instant::now();
    let mut session = Session {
        writer: Writer::spawn(sink),
        held: std::mem::take(held_ctl),
        hold: held,
        offset,
        snap: 0,
        xfer: 0,
        coalescer: Coalescer::default(),
        docs: DocDebounce::default(),
        pacer: Pacer::new(now),
        last_rx: now,
        last_ping: now,
        refused_input: 0,
        refused_audited: None,
        rotation: None,
        next_unpromoted: ctx.using_next,
        snapshot_failed: false,
        snapshot_requested: false,
        last_snapshot: None,
        ops_in: Bucket::new(limits::OPS_PER_SEC, limits::OPS_BURST, now),
        msgs_in: Bucket::new(limits::MSGS_PER_SEC, limits::MSGS_BURST, now),
        registry_written: None,
        registry_pending: None,
        registry_at: None,
        streams: Streams::new(ctx.audit.clone(), Some(ctx.leases.clone() as Arc<dyn Gate>)),
    };
    ctx.online_since = Some(Instant::now());
    ctx.status.status.held = session.hold.clone();
    ctx.status.status.machine_id = Some(ctx.device.machine_id.clone());
    ctx.status.status.core = Some("up".into());
    ctx.status.set(State::Online, None);
    // Answers follow this session's policy as it changes, and stop with the session.
    ctx.answered.set_live(Some(ctx.policy));
    crate::info!("online with the Hub (held: {})", session.hold.is_some());

    let end = match session.start(ctx, recovered).await {
        Err(e) => e,
        Ok(()) => {
            let (op_tx, mut op_rx) = mpsc::channel::<OpResult>(64);
            let mut tick = tokio::time::interval(Duration::from_millis(50));
            tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
            let mut lease_view = ctx.leases.subscribe();
            loop {
                let r: Result<(), Ended> = tokio::select! {
                    m = stream.next() => session.on_frame(ctx, m, &op_tx).await,
                    Some((id, r)) = op_rx.recv() => session.on_result(id, r),
                    Some(m) = ctx.core_rx.recv() => session.on_core(ctx, m).await,
                    Some(c) = next_control(ctx.control, &mut session.held) => session.on_control(ctx, c).await,
                    // The lease changed: streams follow it in place at once.
                    Ok(()) = lease_view.changed() => session.on_lease(ctx),
                    _ = tick.tick() => session.on_tick(ctx).await,
                };
                if let Err(e) = r {
                    break e;
                }
            }
        }
    };
    // An answer still on its way writes nothing now: its reply could not reach the Hub.
    ctx.answered.set_live(None);
    // Preference edits in flight are sent again next session (the Hub's CAS makes that safe).
    ctx.prefs.session_ended();
    // What the session did not get to goes back to the daemon (see `run`).
    held_ctl.extend(session.held.drain(..));
    let (end, sink) = session.finish(ctx, end).await;
    if matches!(end, Ended::ProtocolError(..)) {
        linger(stream, sink).await;
    }
    end
}

/// After a protocol-error close (4400, 4413, 4429): we stopped reading mid-stream, and closing a
/// socket with unread bytes makes the OS reset the connection, so the Hub could lose our close
/// frame and its code (open item 17: `a_request_flood_closes_4429` saw no close at all, 2 runs in
/// 15 on Linux; S17's first Windows run: `an_oversized_message_closes_4413...` saw none, as
/// Windows drops what the Hub had not read yet when the reset arrives). So, 1 s at most: the two
/// halves are put back together, our side is shut down for writing (TLS close_notify, then FIN:
/// the close frame is followed by an orderly end of stream), and whatever the Hub still sends is
/// read as raw bytes and dropped until it ends its side. Raw bytes, not WebSocket frames: after a
/// message over the limit tungstenite answers every read with the same capacity error and reads
/// nothing more, which left the oversized message's rest unread. Without the write half (its task
/// did not end in time) the frames are drained as before.
async fn linger(stream: futures_util::stream::SplitStream<Ws>, sink: Option<SplitSink<Ws, Message>>) {
    // Both halves come from one split, so they always fit back together.
    let joined = match sink {
        Some(s) => s.reunite(stream).map_err(|e| e.1),
        None => Err(stream),
    };
    match joined {
        Ok(ws) => linger_whole(ws).await,
        Err(mut stream) => {
            let _ = tokio::time::timeout(LINGER, async { while let Some(Ok(_)) = stream.next().await {} }).await;
        }
    }
}

/// How long [`linger`] waits for the Hub to end its side.
const LINGER: Duration = Duration::from_secs(1);

/// [`linger`] for the whole socket: our side shut down for writing (TLS close_notify, then FIN),
/// then raw bytes read and dropped until the Hub ends its side, [`LINGER`] at most. Also after a
/// protocol error before `hello.ack`, where the socket was never split ([`lingered`]; S17 review).
/// The pre-auth read budget ([`Capped`]) is lifted first: what is drained is dropped, never
/// buffered, and a drain the budget stopped would leave bytes unread, the reset this avoids.
async fn linger_whole(ws: Ws) {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};
    ws.get_ref().lift();
    let mut io = ws.into_inner();
    let _ = tokio::time::timeout(LINGER, async {
        let _ = io.shutdown().await;
        let mut buf = vec![0u8; 64 * 1024];
        while matches!(io.read(&mut buf).await, Ok(n) if n > 0) {}
    })
    .await;
}

/// How a session that failed before `hello.ack` ends: after a protocol error (a pre-auth message
/// too large or malformed, binary before authentication, `expected auth.challenge`, `expected
/// welcome`, `expected hello.ack`: our close frame sent with the Hub's bytes maybe unread) the
/// socket lingers ([`linger_whole`]) instead of being dropped at once, which would reset the
/// connection, and a Windows Hub would lose the close frame (S17 review; as 4413 was lost on
/// S17's first Windows run).
async fn lingered(ws: Ws, e: Ended) -> Ended {
    if matches!(e, Ended::ProtocolError(..)) {
        linger_whole(ws).await;
    }
    e
}

struct Session {
    writer: Writer,
    /// Local commands kept while a step raced them.
    held: VecDeque<Control>,
    /// The Hub's `hold` reason.
    hold: Option<String>,
    /// Hub clock − local clock (ms).
    offset: i64,
    snap: u32,
    xfer: u32,
    coalescer: Coalescer,
    docs: DocDebounce,
    pacer: Pacer,
    last_rx: Instant,
    last_ping: Instant,
    refused_input: u64,
    refused_audited: Option<Instant>,
    rotation: Option<Rotation>,
    /// The session authenticated with 'next' and could not promote it: no rotation now.
    next_unpromoted: bool,
    snapshot_failed: bool,
    /// A `sync.snapshot` waits for [`SNAPSHOT_MIN_GAP`].
    snapshot_requested: bool,
    last_snapshot: Option<Instant>,
    ops_in: Bucket,
    msgs_in: Bucket,
    registry_written: Option<Value>,
    registry_pending: Option<Value>,
    registry_at: Option<Instant>,
    /// Terminal streams of this session (observe and control, following the arbiter's lease).
    streams: Streams,
}

/// What a replay of an op_id gets.
fn original(r: &Result<Value, ErrorBody>) -> Value {
    match r {
        Ok(v) => serde_json::json!({"ok": true, "result": v}),
        Err(e) => serde_json::json!({"ok": false, "error": e}),
    }
}

/// Frees an in-flight slot when the op really ends (also when it panicked or outlived its reply).
struct InflightSlot(Arc<AtomicU32>);

impl Drop for InflightSlot {
    fn drop(&mut self) {
        self.0.fetch_sub(1, Ordering::Relaxed);
    }
}

impl Session {
    fn hub_now(&self) -> u64 {
        (paths::now_ms() as i64).saturating_add(self.offset).max(0) as u64
    }

    /// Queues one message. A reply over the 1 MiB limit becomes a `too_large` error; an event
    /// over it, or over the outbound queue, is dropped for a `missed` snapshot; anything else
    /// over the queue ends the link (the Hub is not reading).
    fn send(&mut self, msg: &ConnectorMsg) -> Result<(), Ended> {
        let mut text = serde_json::to_string(msg).expect("serializable");
        if text.len() > limits::CONNECTOR_MAX_TEXT {
            match msg {
                ConnectorMsg::Res(r) => {
                    text = serde_json::to_string(&ConnectorMsg::Res(Response::err(r.id, ErrorCode::TooLarge, "the reply is over the 1 MiB message limit"))).expect("serializable");
                }
                ConnectorMsg::Ev(_) => {
                    crate::warn!("dropped an event over the 1 MiB limit; a snapshot follows");
                    self.pacer.owed = true;
                    return Ok(());
                }
                _ => {
                    crate::warn!("dropped an outbound message over the 1 MiB limit");
                    return Ok(());
                }
            }
        }
        if self.writer.queued() > limits::LINK_OUTBOUND_QUEUE {
            if matches!(msg, ConnectorMsg::Ev(_)) {
                self.pacer.owed = true;
                return Ok(());
            }
            return Err(Ended::Dead("the Hub stopped reading (outbound queue over 8 MiB)".into()));
        }
        if !self.writer.push(Out::Text(text)) {
            return Err(Ended::Dead("the link's writer stopped".into()));
        }
        Ok(())
    }

    fn send_all(&mut self, msgs: &[ConnectorMsg]) -> Result<(), Ended> {
        self.pacer.always(Instant::now(), msgs.len());
        for m in msgs {
            self.send(m)?;
        }
        Ok(())
    }

    /// After hello.ack: rotate.done for a recovered rotation, the hello snapshot, and a rotation
    /// when one is due or a key waits in 'next'.
    async fn start<C: CoreApi>(&mut self, ctx: &mut SessionCtx<'_, C>, recovered: bool) -> Result<(), Ended> {
        // Events queued while offline are stale: the snapshot replaces them (and the lease is
        // read again).
        while ctx.core_rx.try_recv().is_ok() {}
        ctx.leases.set_control(ctx.policy.capabilities.control);
        ctx.leases.went_online();
        let a = ctx.leases.clone();
        tokio::spawn(async move { a.refresh(true).await });
        if recovered {
            self.send(&ConnectorMsg::RotateDone(Empty {}))?;
        }
        self.snapshot(ctx, SnapshotReason::Hello).await?;
        // S13: this computer's shared preferences, once a session, for the Hub's migration review
        // of a machine it has not reviewed yet (the Hub keeps it only then, and never applies it).
        if let Some(values) = ctx.prefs.offer(ctx.policy) {
            self.send(&ConnectorMsg::PrefsOffer(rea_protocol::wire_connector::PrefsOffer { values }))?;
        }
        let due = ctx.device.key_created_at.unwrap_or(ctx.device.paired_at).saturating_add(limits::ROTATION_INTERVAL_MS) <= paths::now_ms();
        if self.hold.is_none() && !self.next_unpromoted && (due || ctx.next_waiting) {
            self.start_rotation(ctx, !due).await?;
        }
        Ok(())
    }

    async fn snapshot<C: CoreApi>(&mut self, ctx: &mut SessionCtx<'_, C>, why: SnapshotReason) -> Result<(), Ended> {
        self.coalescer.clear();
        self.docs.clear();
        self.pacer.paid();
        self.snapshot_requested = false;
        self.last_snapshot = Some(Instant::now());
        // capabilities.view off: nothing of this machine is projected (no terminals, documents,
        // sightings or events); hello, policy.changed, core.state and replies only.
        if !ctx.policy.capabilities.view {
            self.snapshot_failed = false;
            return Ok(());
        }
        self.snap = self.snap.wrapping_add(1);
        let Some(core) = current(&ctx.core_slot) else {
            self.snapshot_failed = true;
            return Ok(());
        };
        ctx.status.status.sync = SyncState::Synchronizing;
        ctx.status.flush();
        let built = race(ctx.control, &mut self.held, Some(&*ctx.answered), snapshot::build(&core, self.snap, why, &mut self.xfer)).await.map_err(Ended::Shutdown)?;
        match built {
            Ok(msgs) => {
                self.send_all(&msgs)?;
                self.snapshot_failed = false;
                ctx.status.status.sync = SyncState::UpToDate;
                ctx.status.status.last_sync_ms = Some(paths::now_ms());
                ctx.status.flush();
            }
            Err(e) => {
                crate::warn!("snapshot failed: {e:#}");
                self.snapshot_failed = true;
                self.send(&ConnectorMsg::CoreState(CoreState { state: CoreLinkState::Down }))?;
            }
        }
        Ok(())
    }

    fn input_refused<C: CoreApi>(&mut self, ctx: &SessionCtx<'_, C>) {
        // Only a control stream that holds the lease now takes input (and resize): anything else
        // is dropped, counted, and audited at most once per minute. Never queued or replayed.
        self.refused_input += 1;
        if self.refused_audited.is_none_or(|t| t.elapsed() >= Duration::from_millis(limits::INPUT_REFUSED_AUDIT_MS)) {
            ctx.audit.write(&Line::new("input_refused", "dropped").detail(self.refused_input.to_string()));
            self.refused_audited = Some(Instant::now());
        }
    }

    async fn revoked<C: CoreApi>(&mut self, ctx: &mut SessionCtx<'_, C>) {
        if let Some(core) = current(&ctx.core_slot) {
            let _ = tokio::time::timeout(Duration::from_secs(2), clear_leases(&core)).await;
        }
        ctx.audit.write(&Line::new("device_revoked", "ok"));
    }

    fn protocol_error<C: CoreApi>(&self, ctx: &SessionCtx<'_, C>, code: u16, why: impl Into<String>) -> Ended {
        ctx.audit.write(&Line::new("hub_protocol_error", "closed").detail(code.to_string()));
        Ended::ProtocolError(code, why.into())
    }

    /// Starts a rotation. A key already in 'next' (a rotation the Hub never acknowledged, or one
    /// it took while the ack was lost) is offered again: 'next' is never overwritten (TM-06).
    /// `resume_only`: do nothing unless such a key waits.
    async fn start_rotation<C: CoreApi>(&mut self, ctx: &mut SessionCtx<'_, C>, resume_only: bool) -> Result<(), Ended> {
        if self.next_unpromoted || self.rotation.is_some() {
            return Ok(());
        }
        let waiting = race(ctx.control, &mut self.held, Some(&*ctx.answered), ctx.keys.key(Slot::Next)).await.map_err(Ended::Shutdown)?;
        let next = match waiting {
            Ok(Some(k)) => k,
            Ok(None) if resume_only => return Ok(()),
            Ok(None) => {
                let (k, seed) = KeyPair::generate();
                let seed = zeroize::Zeroizing::new(seed);
                if let Err(e) = race(ctx.control, &mut self.held, Some(&*ctx.answered), ctx.keys.put(Slot::Next, seed.as_slice())).await.map_err(Ended::Shutdown)? {
                    crate::warn!("rotation not started: {e:#}");
                    return Ok(());
                }
                k
            }
            Err(e) => {
                crate::warn!("rotation not started: {e:#}");
                return Ok(());
            }
        };
        if next.public_b64u() == ctx.key.public_b64u() {
            return Ok(());
        }
        let ts = self.hub_now();
        let msg = auth::rotate(&ctx.device.hub_id, &ctx.device.device_id, &next.public_b64u(), ts);
        let rotate = DeviceRotate { new_pubkey: next.public_b64u(), ts, sig_old: ctx.key.sign(&msg), sig_new: next.sign(&msg) };
        self.send(&ConnectorMsg::DeviceRotate(rotate))?;
        self.rotation = Some(Rotation { next, deadline: Instant::now() + Duration::from_millis(limits::TIMEOUT_DOC_MS) });
        crate::info!("key rotation started");
        Ok(())
    }

    async fn rotate_ack<C: CoreApi>(&mut self, ctx: &mut SessionCtx<'_, C>) -> Result<(), Ended> {
        let Some(r) = self.rotation.take() else { return Ok(()) };
        // The Hub now holds the new key (and the old one for 24 h): promote, then rotate.done.
        let promoted = race(ctx.control, &mut self.held, Some(&*ctx.answered), promote_next(ctx.keys, &r.next.public_b64u())).await.map_err(Ended::Shutdown)?;
        if let Err(e) = promoted {
            crate::warn!("rotation not promoted: {e:#}");
            return Ok(());
        }
        *ctx.key = r.next;
        ctx.next_waiting = false;
        ctx.device.key_created_at = Some(paths::now_ms());
        let _ = ctx.device.save(ctx.home);
        ctx.audit.write(&Line::new("device_rotated", "ok"));
        self.send(&ConnectorMsg::RotateDone(Empty {}))
    }

    /// One inbound frame (None: the stream ended).
    async fn on_frame<C: CoreApi>(&mut self, ctx: &mut SessionCtx<'_, C>, m: Option<Result<Message, WsError>>, op_tx: &mpsc::Sender<OpResult>) -> Result<(), Ended> {
        let now = Instant::now();
        self.last_rx = now;
        let m = match m {
            None => return Err(Ended::Dead("the Hub closed the connection".into())),
            Some(Err(WsError::Capacity(_))) => return Err(self.protocol_error(ctx, close::TOO_LARGE, "a Hub message over the limit")),
            Some(Err(e)) => return Err(Ended::Dead(e.to_string())),
            Some(Ok(m)) => m,
        };
        if !self.msgs_in.take(now) {
            return Err(self.protocol_error(ctx, close::RATE, "the Hub sent over 300 messages per second"));
        }
        match m {
            Message::Text(t) => {
                let msg = match parse_text::<HubMsg>(&t, limits::CONNECTOR_MAX_TEXT).and_then(|mut m| m.normalize_inbound().map(|_| m)) {
                    Ok(m) => m,
                    Err(e) => return Err(self.protocol_error(ctx, e.close_code(), e.to_string())),
                };
                self.on_hub(ctx, msg, op_tx).await
            }
            Message::Binary(b) => match decode_data(&b) {
                Ok((stream_id, payload)) => {
                    // Only a control stream holding the lease now (checked against the arbiter's
                    // view, which follows every take, release, expiry and desktop take) reaches the
                    // core; in order, written at once, never kept for later.
                    // The local policy too, synchronously: capability `control` off refuses input
                    // whatever the lease document still says (review S10).
                    let allowed = ctx.policy.remote_access && ctx.policy.capabilities.control;
                    match (self.streams.input_channel(stream_id).filter(|_| allowed), current(&ctx.core_slot)) {
                        (Some(channel), Some(core)) if payload.len() <= limits::CLIENT_INPUT_MAX => core.input(channel, payload).await,
                        _ => self.input_refused(ctx),
                    }
                    Ok(())
                }
                Err(e) => Err(self.protocol_error(ctx, e.close_code(), e.to_string())),
            },
            Message::Close(f) => {
                let (code, why) = f.map(|f| (u16::from(f.code), f.reason.as_str().to_owned())).unwrap_or((1005, String::new()));
                if code == close::REVOKED {
                    self.revoked(ctx).await;
                    return Err(Ended::Revoked);
                }
                Err(Ended::Closed { code, reason: rea_protocol::sanitize::display(&why, 64) })
            }
            _ => Ok(()),
        }
    }

    /// One Hub message.
    async fn on_hub<C: CoreApi>(&mut self, ctx: &mut SessionCtx<'_, C>, msg: HubMsg, op_tx: &mpsc::Sender<OpResult>) -> Result<(), Ended> {
        match msg {
            HubMsg::Req(req) => {
                if !self.ops_in.take(Instant::now()) {
                    return Err(self.protocol_error(ctx, close::RATE, "the Hub sent over 20 ops per second"));
                }
                self.on_request(ctx, req, op_tx).await?
            }
            HubMsg::Ping(Ts { ts }) => {
                self.pacer.always(Instant::now(), 1);
                self.send(&ConnectorMsg::Pong(Ts { ts }))?
            }
            HubMsg::Pong(Ts { ts }) => {
                let now = paths::now_ms();
                if ts <= now {
                    ctx.status.status.rtt_ms = Some(now - ts);
                }
            }
            HubMsg::Registry(r) => {
                let v = serde_json::to_value(&r).unwrap_or(Value::Null);
                if self.registry_written.as_ref() != Some(&v) {
                    self.registry_pending = Some(v);
                    self.write_registry(ctx);
                }
            }
            HubMsg::Hold(r) => {
                self.hold = Some(r.reason.clone());
                ctx.status.status.held = Some(r.reason);
                ctx.status.flush();
            }
            HubMsg::Resume(_) => {
                self.hold = None;
                ctx.status.status.held = None;
                ctx.status.flush();
            }
            HubMsg::Revoked(_) => {
                self.revoked(ctx).await;
                return Err(Ended::Revoked);
            }
            HubMsg::RotateAck(_) => self.rotate_ack(ctx).await?,
            HubMsg::StreamCredit(c) => {
                self.streams.credit(c.stream_id, c.bytes);
            }
            HubMsg::StreamClose(c) => {
                self.streams.close(c.stream_id);
            }
            // A control stream's new size (fit reflow), gated like input.
            HubMsg::StreamResize(_) if !(ctx.policy.remote_access && ctx.policy.capabilities.control) => self.input_refused(ctx),
            HubMsg::StreamResize(r) => match (self.streams.resize_channel(r.stream_id, r.cols, r.rows), current(&ctx.core_slot)) {
                (Some(channel), Some(core)) => core.resize(channel, r.cols, r.rows).await,
                _ => self.input_refused(ctx),
            },
            // Shared preferences (S12): applied where this computer shares them, edits made here
            // go out once the Hub's values of this session are known.
            HubMsg::Prefs(push) => {
                let written = ctx.prefs.on_push(push, ctx.policy);
                crate::prefs::Prefs::audit(&ctx.audit, "prefs_applied", &written);
                self.send_prefs(ctx)?;
                prefs_status(ctx);
            }
            HubMsg::PrefsResult(r) => {
                // Conflicts listed (and answers ignored) are audited by prefs_status.
                ctx.prefs.on_result(&r.results);
                self.send_prefs(ctx)?;
                prefs_status(ctx);
            }
            HubMsg::AuthChallenge(_) | HubMsg::Welcome(_) | HubMsg::HelloAck(_) => {
                return Err(self.protocol_error(ctx, close::BAD_MESSAGE, "handshake message after authentication"));
            }
        }
        Ok(())
    }

    /// Sends the preference edits that wait (`prefs.local`), once the Hub's values are known.
    fn send_prefs<C: CoreApi>(&mut self, ctx: &mut SessionCtx<'_, C>) -> Result<(), Ended> {
        let changes = ctx.prefs.to_send(ctx.policy);
        if changes.is_empty() {
            return Ok(());
        }
        let keys: Vec<String> = changes.iter().map(|c| c.key.clone()).collect();
        self.pacer.always(Instant::now(), 1);
        self.send(&ConnectorMsg::PrefsLocal(rea_protocol::wire_connector::PrefsLocal { changes }))?;
        crate::prefs::Prefs::audit(&ctx.audit, "prefs_published", &keys);
        Ok(())
    }

    /// registry.json: written when a push changed it, at most once per second.
    fn write_registry<C: CoreApi>(&mut self, ctx: &SessionCtx<'_, C>) {
        if self.registry_at.is_some_and(|t| t.elapsed() < REGISTRY_MIN_GAP) {
            return;
        }
        if let Some(v) = self.registry_pending.take() {
            let _ = paths::write_json(&ctx.home.registry_json(), &v);
            self.registry_written = Some(v);
            self.registry_at = Some(Instant::now());
        }
    }

    async fn on_request<C: CoreApi>(&mut self, ctx: &mut SessionCtx<'_, C>, req: Request, op_tx: &mpsc::Sender<OpResult>) -> Result<(), Ended> {
        if ctx.inflight.load(Ordering::Relaxed) >= limits::CONNECTOR_MAX_INFLIGHT {
            self.pacer.always(Instant::now(), 1);
            return self.send(&ConnectorMsg::Res(Response::err(req.id, ErrorCode::Busy, "too many requests in flight")));
        }
        let hub_now = self.hub_now();
        let decision = {
            let mut dedupe = ctx.dedupe.lock().unwrap_or_else(|e| e.into_inner());
            ops::gate(&req, ctx.policy, hub_now, self.hold.is_some(), &mut dedupe, paths::now_ms(), &ctx.audit)
        };
        match decision {
            Decision::Reply(res) => {
                self.pacer.always(Instant::now(), 1);
                self.send(&ConnectorMsg::Res(res))
            }
            Decision::Run { op: Op::SyncSnapshot, .. } => {
                // The next snapshot answers it; requests closer than a second share one.
                let snap = self.snap.wrapping_add(1);
                self.pacer.always(Instant::now(), 1);
                self.send(&ConnectorMsg::Res(Response::ok_typed(req.id, &SnapshotStarted { snap })))?;
                if self.last_snapshot.is_none_or(|t| t.elapsed() >= SNAPSHOT_MIN_GAP) {
                    self.snapshot(ctx, SnapshotReason::Requested).await
                } else {
                    self.snapshot_requested = true;
                    Ok(())
                }
            }
            Decision::Run { op: Op::StreamOpen(p), .. } => {
                // Attached here (the stream belongs to this session), answered like any op.
                let Some(out) = self.writer.sender() else {
                    return Err(Ended::Dead("the link's writer stopped".into()));
                };
                let Some(core) = current(&ctx.core_slot) else {
                    self.pacer.always(Instant::now(), 1);
                    return self.send(&ConnectorMsg::Res(Response::err(req.id, ErrorCode::CoreUnavailable, "the local core is unavailable")));
                };
                // The id is reserved here, in the session, before the attach task runs: a policy
                // change (view off) handled next by this session always finds it.
                let reservation = match self.streams.reserve(&p, &req.client) {
                    Ok(r) => r,
                    Err(e) => {
                        self.pacer.always(Instant::now(), 1);
                        return self.send(&ConnectorMsg::Res(Response::err_body(req.id, e)));
                    }
                };
                ctx.inflight.fetch_add(1, Ordering::Relaxed);
                let slot = InflightSlot(ctx.inflight.clone());
                let streams = self.streams.clone();
                let tx = op_tx.clone();
                let audit = ctx.audit.clone();
                let id = req.id;
                let client = (req.client.client_id.clone(), req.client.label.clone());
                let client_ref = req.client.clone();
                let arbiter = ctx.leases.clone();
                tokio::spawn(async move {
                    let _slot = slot;
                    let r = match tokio::time::timeout(Duration::from_millis(limits::TIMEOUT_DOC_MS), crate::streams::open(&core, &streams, out, &p, reservation, Some(&arbiter), &client_ref)).await {
                        Ok(r) => r,
                        Err(_) => {
                            streams.close(p.stream_id);
                            Err(ErrorBody::new(ErrorCode::Internal, "the terminal did not attach in time"))
                        }
                    };
                    // An attached stream is audited by `streams` (opened, then how it ended).
                    if r.is_err() {
                        audit.write(&Line::new("stream_opened", "error").client(None, &client.0, &client.1).address(&p.address));
                    }
                    let _ = tx.send((id, r.map(|o| serde_json::to_value(o).expect("serializable")))).await;
                });
                Ok(())
            }
            Decision::Run { op, cwd } => {
                ctx.inflight.fetch_add(1, Ordering::Relaxed);
                let slot = InflightSlot(ctx.inflight.clone());
                let timeout = Duration::from_millis(op.timeout_ms());
                let op_ctx = OpCtx {
                    core: current(&ctx.core_slot),
                    audit: ctx.audit.clone(),
                    layout: ctx.layout.clone(),
                    leases: Some(ctx.leases.clone()),
                    streams: Some(self.streams.clone()),
                    answered: ctx.answered.clone(),
                    deadline: Instant::now() + timeout,
                    policy: ctx.policy.clone(),
                    files: ctx.files.clone(),
                    app_home: ctx.home.app_home.clone(),
                };
                let tx = op_tx.clone();
                let op_id = op.interactive().then(|| req.op_id.clone()).flatten();
                let dedupe = ctx.dedupe.clone();
                let id = req.id;
                tokio::spawn(async move {
                    // The op runs in its own task and is never cancelled: a workspace edit or a
                    // start is not safe to stop half-way. At the deadline the Hub is told the
                    // outcome is unknown; the task still finishes and records its real result
                    // for a replay of its op_id. A panic is answered too.
                    let job = tokio::spawn(async move {
                        let _slot = slot;
                        let r = match std::panic::AssertUnwindSafe(ops::execute(&op_ctx, op, cwd, &req)).catch_unwind().await {
                            Ok(r) => r,
                            Err(_) => Err(ErrorBody::new(ErrorCode::Internal, "the op failed on this machine")),
                        };
                        if let Some(op_id) = &op_id {
                            dedupe.lock().unwrap_or_else(|e| e.into_inner()).finish(op_id, original(&r));
                        }
                        r
                    });
                    let r = match tokio::time::timeout(timeout, job).await {
                        Ok(Ok(r)) => r,
                        Ok(Err(_)) => Err(ErrorBody::new(ErrorCode::Internal, "the op failed on this machine")),
                        // Its own code: the Hub answers it as an unknown outcome (202), never as a
                        // failure a person would repeat (review S8).
                        Err(_) => Err(ErrorBody::new(ErrorCode::OutcomeUnknown, "the op timed out on this machine; its outcome is unknown")),
                    };
                    let _ = tx.send((id, r)).await;
                });
                Ok(())
            }
        }
    }

    fn on_result(&mut self, id: u64, r: Result<Value, ErrorBody>) -> Result<(), Ended> {
        let res = match r {
            Ok(v) => Response::ok(id, v),
            Err(e) => Response::err_body(id, e),
        };
        self.pacer.always(Instant::now(), 1);
        self.send(&ConnectorMsg::Res(res))
    }

    fn forward(&mut self, evs: Vec<rea_protocol::wire_connector::Ev>) -> Result<(), Ended> {
        for ev in evs {
            if self.pacer.event(Instant::now()) {
                self.send(&ConnectorMsg::Ev(ev))?;
            } else {
                self.coalescer.clear();
            }
        }
        Ok(())
    }

    async fn on_core<C: CoreApi>(&mut self, ctx: &mut SessionCtx<'_, C>, m: CoreMsg<C>) -> Result<(), Ended> {
        let view = ctx.policy.capabilities.view;
        match m {
            CoreMsg::Up(_) => {
                // A new core connection: its document versions start again.
                let a = ctx.leases.clone();
                tokio::spawn(async move { a.refresh(true).await });
                ctx.status.status.core = Some("up".into());
                self.send(&ConnectorMsg::CoreState(CoreState { state: CoreLinkState::Up }))?;
                self.snapshot(ctx, SnapshotReason::CoreReconnect).await?;
            }
            CoreMsg::Down => {
                ctx.status.status.core = Some("down".into());
                ctx.status.flush();
                self.send(&ConnectorMsg::CoreState(CoreState { state: CoreLinkState::Down }))?;
            }
            CoreMsg::Overflow | CoreMsg::Line(CoreLine::Missed(_)) => self.snapshot(ctx, SnapshotReason::Missed).await?,
            CoreMsg::Line(CoreLine::Heartbeat) => {}
            CoreMsg::Line(CoreLine::Event(_)) if !view => {}
            CoreMsg::Line(CoreLine::Event(p)) => match project_event(&p) {
                CoreEvent::Terminal(ev) => {
                    let evs = self.coalescer.push(ev, Instant::now());
                    self.forward(evs)?;
                }
                CoreEvent::Status(mut ev) => {
                    // Stamp with terminal.get (status_ms, turn); dropped when the get fails.
                    let Some(core) = current(&ctx.core_slot) else { return Ok(()) };
                    let got = race(ctx.control, &mut self.held, Some(&*ctx.answered), tokio::time::timeout(Duration::from_secs(2), core.get(&ev.address))).await.map_err(Ended::Shutdown)?;
                    if let Ok(Ok(rec)) = got
                        && ev.stamp(&rec)
                    {
                        let evs = self.coalescer.push(ev, Instant::now());
                        self.forward(evs)?;
                    }
                }
                CoreEvent::Doc { name, .. } => {
                    // The lease is read again at once (a desktop take demotes the remote stream
                    // within the connector's own event latency); the Hub gets it debounced.
                    if name == REA_CONTROL_DOC {
                        let a = ctx.leases.clone();
                        tokio::spawn(async move { a.refresh(false).await });
                    }
                    self.docs.touch(&name, Instant::now())
                }
                CoreEvent::Ignore => {}
            },
        }
        Ok(())
    }

    async fn on_control<C: CoreApi>(&mut self, ctx: &mut SessionCtx<'_, C>, c: Control) -> Result<(), Ended> {
        match c {
            Control::Shutdown(why) => return Err(Ended::Shutdown(why)),
            Control::Policy(p) => {
                if !p.remote_access {
                    *ctx.policy = *p;
                    ctx.answered.set_live(Some(ctx.policy));
                    ctx.files.clear();
                    return Err(Ended::Shutdown(reason::BYE_REMOTE_ACCESS_OFF));
                }
                // files off (or the roots changed): uploads under way end, their temporary files
                // removed; every later chunk is refused by the gate anyway (S14).
                ctx.files.policy_changed(ctx.policy, &p);
                let was_view = ctx.policy.capabilities.view;
                let was_control = ctx.policy.capabilities.control;
                // S14 narrowing review F9: the view the Hub gets says which shared folders are
                // read-only; a change of those is sent too.
                let (old_view, new_view) = (crate::policy::hub_view_async(ctx.policy, &ctx.home.app_home).await, crate::policy::hub_view_async(&p, &ctx.home.app_home).await);
                let changed = new_view != old_view;
                *ctx.policy = *p;
                // An answer between its first checks and its key sees this at once (review S11
                // round 3: turning agent_answer off alone changes neither the leases nor streams).
                ctx.answered.set_live(Some(ctx.policy));
                if changed {
                    self.pacer.always(Instant::now(), 1);
                    self.send(&ConnectorMsg::PolicyChanged(PolicyChanged { policy: new_view }))?;
                }
                match (was_view, ctx.policy.capabilities.view) {
                    // view off: stop projecting at once, and every stream ends.
                    (true, false) => {
                        let out = self.writer.sender();
                        self.streams.close_all(Some(rea_protocol::wire_connector::ClosedReason::Policy), out.as_ref());
                        self.coalescer.clear();
                        self.docs.clear();
                        self.pacer.paid();
                        self.snapshot_requested = false;
                        self.snapshot_failed = false;
                    }
                    // view on: the Hub gets the whole picture.
                    (false, true) => self.snapshot(ctx, SnapshotReason::Requested).await?,
                    _ => {}
                }
                // control off: input and resize are refused and every control stream is demoted in
                // place at once (the arbiter's View is disabled synchronously); no remote client
                // keeps a lease here: the document is cleared now and retried by the ticker until
                // it lands (review S10).
                ctx.leases.set_control(ctx.policy.capabilities.control);
                if was_control && !ctx.policy.capabilities.control {
                    self.on_lease(ctx)?;
                    let a = ctx.leases.clone();
                    tokio::spawn(async move { a.clear_if_pending(Instant::now()).await });
                }
                // Shared topics turned on or off: the Hub's values apply, edits of keys no longer
                // shared are dropped.
                let written = ctx.prefs.policy_changed(ctx.policy);
                crate::prefs::Prefs::audit(&ctx.audit, "prefs_applied", &written);
                self.send_prefs(ctx)?;
                prefs_status(ctx);
            }
            Control::SyncNow | Control::Repair { dry_run: false } => self.snapshot(ctx, SnapshotReason::Requested).await?,
            Control::Repair { dry_run: true } => {}
            // settings.json changed: edits made here are found, and a Hub value that could not be
            // written before (the file was unreadable or changing) is written now (review S12).
            Control::Settings => {
                let written = ctx.prefs.reconcile(ctx.policy);
                crate::prefs::Prefs::audit(&ctx.audit, "prefs_applied", &written);
                self.send_prefs(ctx)?;
                prefs_status(ctx);
            }
            Control::PrefsResolve { key, use_, id } => {
                resolve_prefs(ctx, &key, use_, id.as_deref());
                self.send_prefs(ctx)?;
            }
            Control::Rotate => {
                if self.hold.is_none() {
                    self.start_rotation(ctx, false).await?;
                }
            }
        }
        Ok(())
    }

    /// The arbiter's view changed (or the tick): streams follow the lease in place; re-attaches
    /// run in their own tasks.
    fn on_lease<C: CoreApi>(&mut self, ctx: &mut SessionCtx<'_, C>) -> Result<(), Ended> {
        let view = ctx.leases.view();
        let out = self.writer.sender();
        let actions = self.streams.reconcile(&view, out.as_ref(), Instant::now());
        if actions.is_empty() {
            return Ok(());
        }
        let (Some(core), Some(out)) = (current(&ctx.core_slot), out) else { return Ok(()) };
        for a in actions {
            tokio::spawn(crate::streams::run_action(core.clone(), self.streams.clone(), out.clone(), a));
        }
        Ok(())
    }

    async fn on_tick<C: CoreApi>(&mut self, ctx: &mut SessionCtx<'_, C>) -> Result<(), Ended> {
        let now = Instant::now();
        if self.writer.dead() {
            return Err(Ended::Dead("the link's writer stopped (the Hub stopped reading)".into()));
        }
        let due = self.coalescer.due(now);
        self.forward(due)?;
        // Channels that lost control and wait for someone else to size the PTY.
        self.on_lease(ctx)?;
        let view = ctx.policy.capabilities.view;
        for name in self.docs.ready(now) {
            if !view {
                break;
            }
            let Some(core) = current(&ctx.core_slot) else { break };
            let name: &'static str = if name == HERDR_APP_DOC { HERDR_APP_DOC } else { REA_CONTROL_DOC };
            match race(ctx.control, &mut self.held, Some(&*ctx.answered), core.doc_get(name)).await.map_err(Ended::Shutdown)? {
                Ok((value, version)) => {
                    self.xfer = self.xfer.wrapping_add(1);
                    let msgs = doc_messages(None, self.xfer, name, version, &value);
                    self.send_all(&msgs)?;
                }
                Err(e) => crate::warn!("doc.get {name} failed: {e:#}"),
            }
        }
        if view {
            let gap_ok = self.last_snapshot.is_none_or(|t| t.elapsed() >= SNAPSHOT_MIN_GAP);
            if self.pacer.snapshot_ready(now) || (self.snapshot_failed && current(&ctx.core_slot).is_some()) {
                self.snapshot(ctx, SnapshotReason::Missed).await?;
            } else if self.snapshot_requested && gap_ok {
                self.snapshot(ctx, SnapshotReason::Requested).await?;
            }
        }
        if self.registry_pending.is_some() {
            self.write_registry(ctx);
        }
        // A Hub value settings.json could not take yet is tried again (review S12).
        if ctx.prefs.retry_due() {
            let written = ctx.prefs.reconcile(ctx.policy);
            crate::prefs::Prefs::audit(&ctx.audit, "prefs_applied", &written);
            self.send_prefs(ctx)?;
            prefs_status(ctx);
        }
        if self.last_ping.elapsed() >= Duration::from_millis(limits::HEARTBEAT_MS) {
            self.last_ping = now;
            self.pacer.always(now, 1);
            self.send(&ConnectorMsg::Ping(Ts { ts: paths::now_ms() }))?;
            self.writer.push(Out::Ping);
            ctx.status.flush();
        }
        if self.rotation.as_ref().is_some_and(|r| now >= r.deadline) {
            // No ack: the new key stays in slot 'next'; the next session offers it again.
            self.rotation = None;
            crate::warn!("key rotation: no rotate.ack in time");
        }
        ctx.audit.flush_suppressed();
        if self.last_rx.elapsed() >= Duration::from_millis(limits::LINK_DEAD_MS) {
            self.writer.push(Out::Close(close::HEARTBEAT, "heartbeat timeout".into()));
            return Err(Ended::Dead("no traffic for 45 s".into()));
        }
        Ok(())
    }

    /// bye, detach streams (in [`Session::finish`]), clear the leases, close 1000: all
    /// within 3 s, whatever the Hub does with its socket.
    async fn graceful<C: CoreApi>(&mut self, ctx: &mut SessionCtx<'_, C>, why: &'static str) {
        let deadline = Instant::now() + Duration::from_millis(limits::SHUTDOWN_MS);
        let bye = serde_json::to_string(&ConnectorMsg::Bye(Reason { reason: why.into() })).expect("serializable");
        self.writer.push(Out::Text(bye));
        if let Some(core) = current(&ctx.core_slot) {
            let left = deadline.saturating_duration_since(Instant::now()).saturating_sub(Duration::from_millis(600));
            match tokio::time::timeout(left, clear_leases(&core)).await {
                Ok(Ok(n)) if n > 0 => ctx.audit.write(&Line::new("lease_cleared", "ok").detail(n.to_string())),
                Ok(Err(e)) => crate::warn!("leases not cleared at shutdown: {e}"),
                Err(_) => crate::warn!("leases not cleared at shutdown: timed out"),
                _ => {}
            }
        }
        self.writer.push(Out::Close(close::NORMAL, why.into()));
        // A Hub that reads gets bye and the close at once; one that does not loses its socket
        // after 1.5 s, so the link is gone within the kill switch's 2 s (500 ms poll + 1.5 s).
        let flush = Duration::from_millis(limits::KILL_SWITCH_MS - limits::POLICY_POLL_MS);
        self.writer.shutdown(deadline.saturating_duration_since(Instant::now()).min(flush)).await;
    }

    /// How the socket goes when the session ends; with the socket's write half when the writer
    /// ended in time ([`linger`] needs it after a protocol error).
    async fn finish<C: CoreApi>(mut self, ctx: &mut SessionCtx<'_, C>, end: Ended) -> (Ended, Option<SplitSink<Ws, Message>>) {
        // Every stream is detached (the programs keep running); the Hub ends its relays itself.
        // When the link dropped (not a local stop or a revocation), the channels of clients
        // that still hold their lease are kept by the arbiter until they come back or expire.
        let keep = !matches!(end, Ended::Shutdown(_) | Ended::Revoked);
        self.streams.close_all_keeping(None, None, keep);
        match &end {
            Ended::Shutdown(why) => {
                if *why == reason::BYE_REMOTE_ACCESS_OFF {
                    ctx.audit.write(&Line::new("remote_access_off", "ok"));
                }
                self.graceful(ctx, why).await;
            }
            Ended::ProtocolError(code, _) => {
                let why = match *code {
                    close::RATE => "rate limit",
                    close::TOO_LARGE => "too large",
                    _ => "bad message",
                };
                self.writer.push(Out::Close(*code, why.into()));
                self.writer.shutdown(Duration::from_secs(1)).await;
            }
            Ended::Revoked => {
                self.writer.push(Out::Close(close::NORMAL, reason::BYE_REVOKED.into()));
                self.writer.shutdown(Duration::from_millis(500)).await;
            }
            _ => self.writer.shutdown(Duration::from_millis(500)).await,
        }
        (end, self.writer.sink.take())
    }
}

/// status.json's preference fields from the preferences as they are now; what they noted for
/// the audit (conflicts listed, Hub answers ignored) is written.
pub fn prefs_status<C: CoreApi>(ctx: &mut SessionCtx<'_, C>) {
    ctx.prefs.audit_events(&ctx.audit);
    ctx.prefs.to_status(&mut ctx.status.status);
    ctx.status.flush();
}

/// The person's choice for a listed conflict (`prefs resolve`), audited (key and side only). Its
/// outcome is noted in status.json for the CLI that asked (review S12 round 2: a refusal used to
/// reach it only as "not done yet").
pub fn resolve_prefs<C: CoreApi>(ctx: &mut SessionCtx<'_, C>, key: &str, use_: crate::prefs::Use, id: Option<&str>) {
    let r = ctx.prefs.resolve(key, use_);
    match &r {
        Ok(()) => ctx.audit.write(&Line::new("prefs_resolved", use_.as_str()).detail(key)),
        Err(e) => crate::warn!("prefs resolve: {e}"),
    }
    ctx.status.status.note_resolve(id, key, use_.as_str(), &r);
    prefs_status(ctx);
}

/// The error kind a closed link reports in status.json.
pub fn wire_error(e: &WireError) -> &'static str {
    match e {
        WireError::Bad(_) => "bad_message",
        WireError::TooLarge => "too_large",
    }
}

/// The key store kind as status shows it.
pub fn key_store_name(k: KeyStore) -> &'static str {
    crate::keystore::kind_name(k)
}
