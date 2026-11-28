//! herdr-core through `hc connect` (feature `hc`), moved from gateway/src/core.rs: a private child
//! process speaking framed JSON-RPC on channel 0 and raw streams on the others. No socket or port
//! of the core is ever exposed. Frames: `[u32 LE channel][u8 kind][u32 LE len][payload]`, kinds
//! from the core's wire.rs (DATA 0, CREDIT 1, CLOSE 2, RESIZE 3, FOCUS 4, FACTS 5,
//! AUTOMATIC_INPUT 6).
//!
//! Additions over the gateway's copy:
//! - an explicit-session guard: an empty session is always refused; `default`, `herdr-rea` (the
//!   desktop's production session) and `herdr-rea-web` (the Hub's) unless the caller allows them
//!   by name;
//! - [`Core::subscribe`] with 1 MiB initial credit and JSON-line reassembly ([`EventStream`]);
//! - [`AttachOpts`] (observe, resumed, history, resize_notifications) and core RESIZE frames as
//!   [`Stream::Resize`]; the attach request never carries the non-schema `display` field;
//! - doc and label helpers, [`CoreDoc`] as a [`DocStore`] and [`CoreTerminals`] as the
//!   terminal side of workspace edits;
//! - frames for a detached channel are dropped instead of piling up as early frames.

use crate::wire_connector::{CoreLine, CoreLines, semver};
use crate::{DocStore, StoreError, ids, labels, limits};
use anyhow::{Context, Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt, BufReader};
use tokio::process::{Child, Command};
use tokio::sync::{Mutex, mpsc, oneshot};

pub const DATA: u8 = 0;
pub const CREDIT: u8 = 1;
pub const CLOSE: u8 = 2;
pub const RESIZE: u8 = 3;
pub const FOCUS: u8 = 4;
pub const FACTS: u8 = 5;
pub const AUTOMATIC_INPUT: u8 = 6;
const HEADER: usize = 9;
/// The largest frame accepted from the core (its streams send far smaller ones).
const MAX_FRAME: usize = 16 * 1024 * 1024;
/// Frames kept for a stream whose attach reply has not arrived yet.
const EARLY_DEPTH: usize = 1024;
/// Channels that may hold early frames at once.
const EARLY_CHANNELS: usize = 256;
/// The core API generation spoken here (src/hc.rs GENERATION).
pub const GENERATION: u64 = 1;
/// Sessions that belong to the person or to production: refused unless allowed by name.
pub const RESERVED_SESSIONS: [&str; 3] = ["default", "herdr-rea", "herdr-rea-web"];

/// Refuses an unset/empty session always, and a reserved one unless `allow` names it.
///
/// A session name starts with an ASCII letter or digit (so `.` and `..` are refused), and
/// reserved names are compared without regard to ASCII case: on Windows the core's pipe and path
/// namespace is case-insensitive, so `DEFAULT` or `Herdr-Rea` would reach the reserved session.
/// Only the exact lowercase spelling of an allowed reserved name passes.
pub fn check_session(session: &str, allow: &[&str]) -> Result<()> {
    if session.is_empty() {
        bail!("HC_SESSION is unset or empty: refusing to reach a default core");
    }
    if session.len() > 64 || !session.as_bytes()[0].is_ascii_alphanumeric() || !session.bytes().all(|c| c.is_ascii_alphanumeric() || matches!(c, b'-' | b'_' | b'.')) {
        bail!("{session:?} is not a session name");
    }
    if let Some(reserved) = RESERVED_SESSIONS.iter().find(|r| session.eq_ignore_ascii_case(r))
        && !(session == *reserved && allow.contains(reserved))
    {
        bail!("refusing the reserved core session {session:?} (the caller did not allow it)");
    }
    Ok(())
}

/// What a caller requires of its core.
#[derive(Clone, Copy, Debug)]
pub struct ConnectOptions {
    /// Reserved sessions this caller may use (a production connector: `["herdr-rea"]`).
    pub allow_sessions: &'static [&'static str],
    /// Methods the caller calls; a core without them is refused.
    pub uses: &'static [&'static str],
    pub min_version: &'static str,
}

impl ConnectOptions {
    /// The connector's requirements, any non-reserved session (sandboxes and tests).
    pub const CONNECTOR: ConnectOptions = ConnectOptions { allow_sessions: &[], uses: &crate::wire_connector::CONNECTOR_CORE_USES, min_version: crate::wire_connector::MIN_CORE_VERSION };
    /// The installed connector: may also reach the desktop's own `herdr-rea` session (never `default`).
    pub const CONNECTOR_PRODUCTION: ConnectOptions = ConnectOptions { allow_sessions: &["herdr-rea"], ..ConnectOptions::CONNECTOR };
}

/// Capability negotiation: refuse a core of another generation, older than `min_version`, or
/// missing a method the caller uses (`hello` is proven by the handshake itself).
pub fn check_hello(hello: &Value, uses: &[&str], min_version: &str) -> Result<()> {
    let generation = hello.get("generation").and_then(Value::as_u64).unwrap_or(0);
    if generation != GENERATION {
        bail!("herdr-core speaks API generation {generation}; this build speaks {GENERATION}");
    }
    let have = hello.get("version").and_then(Value::as_str).unwrap_or("0.0.0");
    if semver(have) < semver(min_version) {
        bail!("herdr-core {have} is older than {min_version}");
    }
    let methods: Vec<&str> = hello.get("methods").and_then(Value::as_array).into_iter().flatten().filter_map(Value::as_str).collect();
    let missing: Vec<&str> = uses.iter().copied().filter(|m| *m != "hello" && !methods.contains(m)).collect();
    if !missing.is_empty() {
        bail!("herdr-core lacks {}", missing.join(", "));
    }
    Ok(())
}

#[derive(Debug)]
pub enum Stream {
    Data(Vec<u8>),
    /// Core-to-viewer RESIZE (observers that asked for resize_notifications).
    Resize { cols: u16, rows: u16 },
    /// The core ended the stream (the program exited, or the terminal was removed).
    Closed(Value),
    /// The connection to the core dropped; the program most likely still runs.
    Lost,
}

#[derive(Default)]
struct Routes {
    replies: HashMap<u64, oneshot::Sender<Result<Value, Value>>>,
    streams: HashMap<u32, mpsc::UnboundedSender<Stream>>,
    early: HashMap<u32, Vec<Stream>>,
    /// Detached by us: frames still in flight are dropped until the core's CLOSE.
    gone: HashSet<u32>,
    /// Calls that timed out: a late reply that opened a channel (attach, subscribe) has that
    /// channel closed at once, so no viewer stays attached on the core (and none sizes the PTY).
    abandoned: HashSet<u64>,
}

/// Timed-out call ids remembered for their late replies.
const ABANDONED_MAX: usize = 4096;

impl Routes {
    /// Delivers one channel-0 reply to its caller. A late reply to a call that timed out and that
    /// opened a channel returns that channel: the caller must CLOSE it (it is already marked gone).
    fn route_reply(&mut self, msg: &Value) -> Option<u32> {
        let id = msg.get("id").and_then(Value::as_u64)?;
        if let Some(tx) = self.replies.remove(&id) {
            let _ = tx.send(match msg.get("error") {
                Some(e) => Err(e.clone()),
                None => Ok(msg.get("result").cloned().unwrap_or(Value::Null)),
            });
            return None;
        }
        if !self.abandoned.remove(&id) {
            return None;
        }
        let ch = msg.pointer("/result/channel").and_then(Value::as_u64).and_then(|c| u32::try_from(c).ok()).filter(|c| *c != 0)?;
        self.early.remove(&ch);
        self.streams.remove(&ch);
        self.gone.insert(ch);
        Some(ch)
    }
}

/// A JSON-RPC error from the core (`{code, message, data:{kind, hint}}`).
#[derive(Debug)]
pub struct CoreError(pub Value);

impl CoreError {
    pub fn kind(&self) -> Option<&str> {
        self.0.pointer("/data/kind").and_then(Value::as_str)
    }
}

impl std::fmt::Display for CoreError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "{}", self.0.get("message").and_then(Value::as_str).unwrap_or("core call failed"))
    }
}
impl std::error::Error for CoreError {}

/// The core's error kind of a failed call (`conflict`, `not_found`, ...).
pub fn error_kind(e: &anyhow::Error) -> Option<&str> {
    e.downcast_ref::<CoreError>().and_then(CoreError::kind)
}

/// Lost link or no reply: nothing is known to have happened.
#[derive(Debug)]
pub struct Unavailable(pub String);

impl std::fmt::Display for Unavailable {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}
impl std::error::Error for Unavailable {}

/// terminal.attach options. There is no display field: the gateway's `{client}` was not part of
/// the core's Display schema.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AttachOpts {
    /// Watch only: the core drops this viewer's DATA, AUTOMATIC_INPUT, RESIZE and FOCUS.
    pub observe: bool,
    /// Back after a dropped line: sets the size only once active again.
    pub resumed: bool,
    /// Scrollback lines to paint first (0 for an in-place re-attach).
    pub history: u32,
    /// Ask for core-to-viewer RESIZE frames (observers).
    pub resize_notifications: bool,
}

/// The exact terminal.attach params.
pub fn attach_params(terminal: &str, cols: u16, rows: u16, o: AttachOpts) -> Value {
    json!({"terminal": terminal, "cols": cols, "rows": rows, "history": o.history, "observe": o.observe, "resumed": o.resumed, "resize_notifications": o.resize_notifications})
}

/// An open terminal stream.
#[derive(Debug)]
pub struct Attached {
    pub channel: u32,
    pub stream: mpsc::UnboundedReceiver<Stream>,
    /// The whole AttachResult (channel, terminal, resize_notifications, automatic_input).
    pub result: Value,
}

fn encode(channel: u32, kind: u8, payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(HEADER + payload.len());
    out.extend_from_slice(&channel.to_le_bytes());
    out.push(kind);
    out.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    out.extend_from_slice(payload);
    out
}

pub struct Core {
    pub hello: Value,
    pub session: String,
    writer: mpsc::Sender<Vec<u8>>,
    routes: Arc<std::sync::Mutex<Routes>>,
    next_id: AtomicU64,
    alive: Arc<AtomicBool>,
    _child: Mutex<Child>,
}

impl std::fmt::Debug for Core {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Core").field("session", &self.session).field("alive", &self.alive()).finish_non_exhaustive()
    }
}

impl Core {
    /// Spawns `<hc> connect` for `session` (explicitly; the caller's HC_SESSION, HC_TERMINAL_ID and
    /// HC_SOCKET are never inherited), says hello in framed mode and checks the core.
    ///
    /// Windows: `hc` gets a console of its own without a window (CREATE_NO_WINDOW). The connector's
    /// daemon has no console (DETACHED_PROCESS), so without the flag Windows would give `hc` (and
    /// the core it starts) a new, visible console window for the whole link, and closing that
    /// window would end them.
    pub async fn connect(hc: &Path, session: &str, opts: &ConnectOptions) -> Result<Arc<Core>> {
        check_session(session, opts.allow_sessions)?;
        let mut cmd = Command::new(hc);
        cmd.arg("connect")
            .env("HC_SESSION", session)
            .env_remove("HC_TERMINAL_ID")
            .env_remove("HC_SOCKET")
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            // Discarded: the core's stderr may name paths.
            .stderr(Stdio::null())
            .kill_on_drop(true);
        #[cfg(windows)]
        cmd.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
        let mut child = cmd.spawn().with_context(|| format!("cannot run `{} connect`", hc.display()))?;
        let mut stdin = child.stdin.take().context("no stdin")?;
        let mut reader = BufReader::new(child.stdout.take().context("no stdout")?);
        stdin.write_all(b"{\"jsonrpc\":\"2.0\",\"id\":0,\"method\":\"hello\",\"params\":{\"framed\":true}}\n").await?;
        let mut line = String::new();
        tokio::time::timeout(Duration::from_secs(15), reader.read_line(&mut line)).await.context("no hello from the core")??;
        let reply: Value = serde_json::from_str(&line).context("bad hello reply")?;
        if let Some(e) = reply.get("error") {
            bail!("core refused hello: {e}");
        }
        let hello = reply.get("result").cloned().unwrap_or(Value::Null);
        check_hello(&hello, opts.uses, opts.min_version)?;

        let (writer, mut frames) = mpsc::channel::<Vec<u8>>(1024);
        tokio::spawn(async move {
            while let Some(frame) = frames.recv().await {
                if stdin.write_all(&frame).await.is_err() {
                    break;
                }
            }
        });
        let routes = Arc::new(std::sync::Mutex::new(Routes::default()));
        let alive = Arc::new(AtomicBool::new(true));
        let (r2, a2, w2) = (routes.clone(), alive.clone(), writer.clone());
        tokio::spawn(async move {
            let mut h = [0u8; HEADER];
            loop {
                if reader.read_exact(&mut h).await.is_err() {
                    break;
                }
                let channel = u32::from_le_bytes(h[0..4].try_into().expect("4 bytes"));
                let len = u32::from_le_bytes(h[5..9].try_into().expect("4 bytes")) as usize;
                if len > MAX_FRAME {
                    break;
                }
                let mut payload = vec![0; len];
                if reader.read_exact(&mut payload).await.is_err() {
                    break;
                }
                let mut r = r2.lock().expect("routes");
                if channel == 0 {
                    let Ok(msg) = serde_json::from_slice::<Value>(&payload) else { continue };
                    if let Some(ch) = r.route_reply(&msg) {
                        let w = w2.clone();
                        tokio::spawn(async move {
                            let _ = w.send(encode(ch, CLOSE, &[])).await;
                        });
                    }
                    continue;
                }
                let item = match h[4] {
                    DATA => Stream::Data(payload),
                    CLOSE => Stream::Closed(serde_json::from_slice(&payload).unwrap_or(Value::Null)),
                    RESIZE if payload.len() == 4 => Stream::Resize { cols: u16::from_le_bytes([payload[0], payload[1]]), rows: u16::from_le_bytes([payload[2], payload[3]]) },
                    _ => continue,
                };
                let closing = matches!(item, Stream::Closed(_));
                if r.gone.contains(&channel) {
                    if closing {
                        r.gone.remove(&channel);
                    }
                    continue;
                }
                match r.streams.get(&channel) {
                    // Never dropped: credit-based flow control bounds the queue in bytes, because
                    // the consumer credits the core only for what it delivered.
                    Some(tx) => {
                        let _ = tx.send(item);
                    }
                    None if r.early.len() < EARLY_CHANNELS || r.early.contains_key(&channel) => {
                        let early = r.early.entry(channel).or_default();
                        if early.len() < EARLY_DEPTH {
                            early.push(item);
                        }
                    }
                    None => {}
                }
                if closing {
                    r.streams.remove(&channel);
                }
            }
            a2.store(false, Ordering::SeqCst);
            let mut r = r2.lock().expect("routes");
            for (_, tx) in r.streams.drain() {
                let _ = tx.send(Stream::Lost);
            }
            for (_, tx) in r.replies.drain() {
                let _ = tx.send(Err(json!({"message": "lost the core"})));
            }
        });
        Ok(Arc::new(Core { hello, session: session.to_owned(), writer, routes, next_id: AtomicU64::new(1), alive, _child: Mutex::new(child) }))
    }

    pub fn alive(&self) -> bool {
        self.alive.load(Ordering::SeqCst)
    }

    /// CoreInfo.id from hello.
    pub fn core_id(&self) -> &str {
        self.hello.pointer("/core/id").and_then(Value::as_str).unwrap_or("")
    }

    pub async fn send(&self, channel: u32, kind: u8, payload: &[u8]) {
        let _ = self.writer.send(encode(channel, kind, payload)).await;
    }

    pub async fn call(&self, method: &str, params: Value, timeout: Duration) -> Result<Value> {
        if !self.alive() {
            return Err(Unavailable(format!("{method}: lost the core")).into());
        }
        let id = self.next_id.fetch_add(1, Ordering::Relaxed);
        let (tx, rx) = oneshot::channel();
        self.routes.lock().expect("routes").replies.insert(id, tx);
        let req = json!({"jsonrpc": "2.0", "id": id, "method": method, "params": params});
        self.send(0, DATA, req.to_string().as_bytes()).await;
        match tokio::time::timeout(timeout, rx).await {
            Ok(Ok(Ok(v))) => Ok(v),
            Ok(Ok(Err(e))) if e.get("code").is_none() => Err(Unavailable(format!("{method}: lost the core")).into()),
            Ok(Ok(Err(e))) => Err(CoreError(e).into()),
            Ok(Err(_)) => Err(Unavailable(format!("{method}: lost the core")).into()),
            Err(_) => {
                let mut r = self.routes.lock().expect("routes");
                r.replies.remove(&id);
                if r.abandoned.len() >= ABANDONED_MAX {
                    r.abandoned.clear();
                }
                r.abandoned.insert(id);
                Err(Unavailable(format!("{method}: no reply from the core")).into())
            }
        }
    }

    fn register(&self, channel: u32) -> mpsc::UnboundedReceiver<Stream> {
        let (tx, rx) = mpsc::unbounded_channel();
        let mut r = self.routes.lock().expect("routes");
        r.gone.remove(&channel);
        for item in r.early.remove(&channel).unwrap_or_default() {
            let _ = tx.send(item);
        }
        r.streams.insert(channel, tx);
        rx
    }

    /// Opens a stream to a terminal. Callers pass only canonical addresses.
    pub async fn attach(&self, terminal: &str, cols: u16, rows: u16, opts: AttachOpts) -> Result<Attached> {
        let result = self.call("terminal.attach", attach_params(terminal, cols, rows, opts), Duration::from_millis(limits::TIMEOUT_DOC_MS)).await?;
        let channel = result.get("channel").and_then(Value::as_u64).and_then(|c| u32::try_from(c).ok()).ok_or_else(|| anyhow!("attach returned no channel"))?;
        let stream = self.register(channel);
        Ok(Attached { channel, stream, result })
    }

    /// One unfiltered (or filtered) event subscription: its channel, a line-reassembling
    /// receiver that credits the core for what it consumed, and the snapshot (`seq`, `terminals`).
    pub async fn subscribe(&self, params: Value) -> Result<(u32, EventStream, Value)> {
        let snapshot = self.call("events.subscribe", params, Duration::from_millis(limits::TIMEOUT_DOC_MS)).await?;
        let channel = snapshot.get("channel").and_then(Value::as_u64).and_then(|c| u32::try_from(c).ok()).ok_or_else(|| anyhow!("subscription returned no channel"))?;
        let rx = self.register(channel);
        self.credit(channel, limits::CORE_EVENT_CREDIT).await;
        let seq = snapshot.get("seq").and_then(Value::as_u64).unwrap_or(0);
        Ok((channel, EventStream { channel, rx, writer: self.writer.clone(), lines: CoreLines::new(seq), ready: VecDeque::new(), ended: false }, snapshot))
    }

    pub async fn input(&self, channel: u32, bytes: &[u8]) {
        if !bytes.is_empty() {
            self.send(channel, DATA, bytes).await;
        }
    }

    pub async fn credit(&self, channel: u32, n: usize) {
        self.send(channel, CREDIT, &(n.min(u32::MAX as usize) as u32).to_le_bytes()).await;
    }

    pub async fn resize(&self, channel: u32, cols: u16, rows: u16) {
        let mut p = cols.to_le_bytes().to_vec();
        p.extend(rows.to_le_bytes());
        self.send(channel, RESIZE, &p).await;
    }

    /// Detaches this viewer (or ends a subscription); the program keeps running.
    pub async fn detach(&self, channel: u32) {
        {
            let mut r = self.routes.lock().expect("routes");
            r.streams.remove(&channel);
            r.early.remove(&channel);
            r.gone.insert(channel);
        }
        self.send(channel, CLOSE, &[]).await;
    }

    fn check_on(on: Option<&str>) -> Result<()> {
        match on {
            Some(a) if !ids::is_machine_alias(a) => bail!("{a:?} is not a machine alias"),
            _ => Ok(()),
        }
    }

    /// doc.get → (value, version). `on`: a Hub-SSH machine alias, never used by a connector.
    pub async fn doc_get(&self, name: &str, on: Option<&str>) -> Result<(Value, u64)> {
        Self::check_on(on)?;
        let mut p = json!({"name": name});
        if let Some(a) = on {
            p["on"] = json!(a);
        }
        let r = self.call("doc.get", p, Duration::from_millis(limits::TIMEOUT_DOC_MS)).await?;
        let version = r.get("version").and_then(Value::as_u64).ok_or_else(|| anyhow!("doc.get returned no version"))?;
        Ok((r.get("value").cloned().unwrap_or(Value::Null), version))
    }

    /// doc.set at `version`; a stale version fails with error kind `conflict`
    /// (see [`error_kind`]). Returns the new version.
    pub async fn doc_set(&self, name: &str, on: Option<&str>, version: u64, value: &Value) -> Result<u64> {
        Self::check_on(on)?;
        let size = crate::herdr_app::serialized_len(value);
        if size > limits::DOC_MAX_BYTES {
            bail!("document {name} is {size} bytes; the core takes at most {}", limits::DOC_MAX_BYTES);
        }
        let mut p = json!({"name": name, "version": version, "value": value});
        if let Some(a) = on {
            p["on"] = json!(a);
        }
        let r = self.call("doc.set", p, Duration::from_millis(limits::TIMEOUT_DOC_MS)).await?;
        r.get("version").and_then(Value::as_u64).ok_or_else(|| anyhow!("doc.set returned no version"))
    }

    /// terminal.label (`""` removes a label).
    pub async fn label(&self, terminal: &str, labels: &labels::Labels) -> Result<Value> {
        self.call("terminal.label", json!({"terminal": terminal, "labels": labels}), Duration::from_millis(limits::TIMEOUT_DOC_MS)).await
    }

    pub async fn keep(&self, terminal: &str, keep: bool) -> Result<Value> {
        self.call("terminal.keep", json!({"terminal": terminal, "keep": keep}), Duration::from_millis(limits::TIMEOUT_DOC_MS)).await
    }

    pub async fn get(&self, terminal: &str) -> Result<Value> {
        self.call("terminal.get", json!({"terminal": terminal}), Duration::from_millis(limits::TIMEOUT_DOC_MS)).await
    }

    pub async fn kill(&self, terminal: &str) -> Result<Value> {
        self.call("terminal.kill", json!({"terminal": terminal}), Duration::from_millis(limits::TIMEOUT_DOC_MS)).await
    }

    /// The desktop's Park step on one terminal: clear herdr.space/herdr.tab, then keep=false.
    pub async fn park(&self, terminal: &str) -> Result<()> {
        self.label(terminal, &labels::park()).await?;
        self.keep(terminal, false).await?;
        Ok(())
    }
}

/// What an [`EventStream`] yields.
#[derive(Debug, PartialEq)]
pub enum EventItem {
    Line(CoreLine),
    /// The core ended the subscription.
    Closed(Value),
    /// The link to the core dropped.
    Lost,
}

/// An events.subscribe channel: whole JSON lines, credited back to the core as they are consumed.
#[derive(Debug)]
pub struct EventStream {
    pub channel: u32,
    rx: mpsc::UnboundedReceiver<Stream>,
    writer: mpsc::Sender<Vec<u8>>,
    lines: CoreLines,
    ready: VecDeque<CoreLine>,
    ended: bool,
}

impl EventStream {
    /// The next line (heartbeats included), or the end of the subscription.
    pub async fn next(&mut self) -> Option<EventItem> {
        loop {
            if let Some(l) = self.ready.pop_front() {
                return Some(EventItem::Line(l));
            }
            if self.ended {
                return None;
            }
            match self.rx.recv().await {
                Some(Stream::Data(bytes)) => {
                    let n = bytes.len();
                    let parsed = self.lines.push(&bytes);
                    // Credit what was taken off the channel: the core may send that much more.
                    let _ = self.writer.send(encode(self.channel, CREDIT, &(n as u32).to_le_bytes())).await;
                    match parsed {
                        Ok(lines) => self.ready.extend(lines),
                        Err(_) => {
                            self.ended = true;
                            return Some(EventItem::Closed(json!({"reason": "line too long"})));
                        }
                    }
                }
                Some(Stream::Closed(v)) => {
                    self.ended = true;
                    return Some(EventItem::Closed(v));
                }
                Some(Stream::Lost) | None => {
                    self.ended = true;
                    return Some(EventItem::Lost);
                }
                Some(Stream::Resize { .. }) => {}
            }
        }
    }

    /// The cursor: events at or below it were in the snapshot.
    pub fn seq(&self) -> u64 {
        self.lines.seq()
    }
}

/// One named document of one core as a CAS store (`on` for Hub-SSH machines only).
#[derive(Clone, Debug)]
pub struct CoreDoc {
    pub core: Arc<Core>,
    pub name: String,
    pub on: Option<String>,
}

fn store_error(e: anyhow::Error) -> StoreError {
    if error_kind(&e) == Some("conflict") {
        StoreError::Conflict
    } else if e.downcast_ref::<Unavailable>().is_some() || matches!(error_kind(&e), Some("unavailable" | "machine_unknown" | "needs_update")) {
        StoreError::Unavailable(format!("{e:#}"))
    } else {
        StoreError::Other(format!("{e:#}"))
    }
}

impl DocStore for CoreDoc {
    async fn get(&mut self) -> Result<(Value, u64), StoreError> {
        self.core.doc_get(&self.name, self.on.as_deref()).await.map_err(store_error)
    }

    async fn set(&mut self, version: u64, value: &Value) -> Result<u64, StoreError> {
        self.core.doc_set(&self.name, self.on.as_deref(), version, value).await.map_err(store_error)
    }
}

/// The local terminals of a core as the endpoint side of [`crate::edits::edit_with_retries`]:
/// `live` is terminal.list (live terminals of this machine only, labels allow-listed), and each
/// step is its exact core call.
#[derive(Clone, Debug)]
pub struct CoreTerminals {
    pub core: Arc<Core>,
}

impl crate::edits::TerminalOps for CoreTerminals {
    async fn live(&mut self) -> Result<Vec<(String, labels::Labels)>, StoreError> {
        let r = self.core.call("terminal.list", json!({}), Duration::from_millis(limits::TIMEOUT_DOC_MS)).await.map_err(store_error)?;
        Ok(r.get("terminals")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter(|t| t.get("machine").is_none())
            .filter_map(|t| {
                let address = t.get("address").and_then(Value::as_str).filter(|a| ids::is_terminal_address(a))?;
                Some((address.to_owned(), labels::from_record(t)))
            })
            .collect())
    }

    async fn step(&mut self, step: &crate::edits::TerminalStep) -> Result<(), StoreError> {
        let (method, params) = step.core_call();
        self.core.call(method, params, Duration::from_millis(limits::TIMEOUT_DOC_MS)).await.map(|_| ()).map_err(store_error)
    }
}

/// The one connection to a core, reconnected on demand after a loss.
#[derive(Debug)]
pub struct CoreHandle {
    hc: PathBuf,
    session: String,
    opts: ConnectOptions,
    current: Mutex<Option<Arc<Core>>>,
}

impl CoreHandle {
    pub fn new(hc: PathBuf, session: String, opts: ConnectOptions) -> Result<Self> {
        check_session(&session, opts.allow_sessions)?;
        Ok(CoreHandle { hc, session, opts, current: Mutex::new(None) })
    }

    pub async fn get(&self) -> Result<Arc<Core>> {
        let mut cur = self.current.lock().await;
        if let Some(c) = cur.as_ref()
            && c.alive()
        {
            return Ok(c.clone());
        }
        let c = Core::connect(&self.hc, &self.session, &self.opts).await?;
        *cur = Some(c.clone());
        Ok(c)
    }

    /// Without connecting: whether a live connection exists now.
    pub async fn connected(&self) -> Option<Arc<Core>> {
        self.current.lock().await.as_ref().filter(|c| c.alive()).cloned()
    }

    pub fn session(&self) -> &str {
        &self.session
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn hello(generation: u64, version: &str, methods: &[&str]) -> Value {
        json!({"generation": generation, "version": version, "methods": methods})
    }

    #[test]
    fn capability_negotiation_refuses_other_generations_old_cores_and_missing_methods() {
        let uses = &crate::wire_connector::CONNECTOR_CORE_USES[1..];
        assert!(check_hello(&hello(1, "0.1.22", uses), &crate::wire_connector::CONNECTOR_CORE_USES, "0.1.22").is_ok(), "hello itself need not be listed");
        assert!(check_hello(&hello(2, "0.1.22", uses), uses, "0.1.22").is_err());
        assert!(check_hello(&hello(1, "0.1.18", uses), uses, "0.1.22").is_err());
        assert!(check_hello(&hello(1, "0.1.22", &uses[1..]), uses, "0.1.22").is_err());
    }

    #[test]
    fn frames_match_the_desktop_encoding() {
        assert_eq!(encode(7, RESIZE, &[1, 2]), vec![7, 0, 0, 0, 3, 2, 0, 0, 0, 1, 2]);
    }

    #[test]
    fn the_session_guard_refuses_unset_default_and_production_unless_allowed() {
        assert!(check_session("", &["", "default"]).is_err(), "unset is never allowed");
        assert!(check_session("default", &[]).is_err());
        assert!(check_session("herdr-rea", &[]).is_err());
        assert!(check_session("herdr-rea", &["herdr-rea"]).is_ok());
        assert!(check_session("herdr-rea-web", &[]).is_err());
        assert!(check_session("herdr-rea-web", &["herdr-rea-web"]).is_ok());
        assert!(ConnectOptions::CONNECTOR_PRODUCTION.allow_sessions == ["herdr-rea"]);
        assert!(check_session("rea-m08-s3-hc", &[]).is_ok());
        assert!(check_session("a/b", &[]).is_err());
        assert!(check_session("x y", &[]).is_err());
        assert!(CoreHandle::new("hc".into(), "default".into(), ConnectOptions::CONNECTOR).is_err());
        // PR-29: reserved names in any ASCII case, and dot names, are refused.
        for s in ["DEFAULT", "Default", "Herdr-Rea", "HERDR-REA-WEB", ".", "..", ".hidden", "-x", "_x"] {
            assert!(check_session(s, &["herdr-rea", "herdr-rea-web", "default"]).is_err(), "{s}");
        }
        assert!(check_session("Herdr-Rea", &["Herdr-Rea"]).is_err(), "only the exact lowercase spelling");
        assert!(check_session("rea-m08-s6-c1", &[]).is_ok() && check_session("0abc", &[]).is_ok());
    }

    /// PR-28: a call that timed out leaves no attached viewer behind: the late reply's channel is
    /// returned for a CLOSE, marked gone, and its early frames are dropped. Other replies are
    /// delivered as before, and a late reply without a channel closes nothing.
    #[test]
    fn a_late_attach_reply_closes_its_channel() {
        let mut r = Routes::default();
        r.abandoned.extend([7, 8]);
        r.early.insert(5, vec![Stream::Data(b"x".to_vec())]);
        let late = json!({"jsonrpc": "2.0", "id": 7, "result": {"channel": 5, "terminal_address": "t1"}});
        assert_eq!(r.route_reply(&late), Some(5));
        assert!(r.gone.contains(&5) && !r.early.contains_key(&5) && !r.abandoned.contains(&7));
        assert_eq!(r.route_reply(&late), None, "only once");
        assert_eq!(r.route_reply(&json!({"id": 8, "result": {"version": 3}})), None);
        let (tx, mut rx) = oneshot::channel();
        r.replies.insert(9, tx);
        assert_eq!(r.route_reply(&json!({"id": 9, "result": {"channel": 6}})), None);
        assert_eq!(rx.try_recv().unwrap().unwrap(), json!({"channel": 6}));
        assert!(!r.gone.contains(&6));
    }

    #[test]
    fn attach_params_carry_the_options_and_no_display() {
        let p = attach_params("t3", 80, 24, AttachOpts { observe: true, resumed: true, history: 0, resize_notifications: true });
        assert_eq!(p, json!({"terminal": "t3", "cols": 80, "rows": 24, "history": 0, "observe": true, "resumed": true, "resize_notifications": true}));
        assert!(p.get("display").is_none());
    }
}
