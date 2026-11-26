//! Terminal streams relayed to the Hub (contract connector_protocol `stream.open`, binary DATA,
//! `stream.credit`, `stream.close`, `stream.size`, `stream.closed`; docs/SYNC-PROTOCOL.md "Flow
//! control").
//!
//! M08 slice S7 opens **observe** streams only: every stream is attached with `observe:true`, so
//! the core itself drops anything a viewer could send, and no input from the Hub ever reaches the
//! core (DATA for a stream is dropped and counted by the session). A `want:'control'` request
//! (which the gate lets through only with the `control` capability) is answered `mode:'observe'`
//! with the current `rea.control` holder: the lease arbiter (grant, the auto rule, in-place
//! promotion and demotion, input and resize) is slice S10's, and builds on this module.
//!
//! Flow control, end to end: output goes to the Hub only within the credit the Hub granted
//! (256 KiB at open, then `stream.credit` as the browser took the bytes), in DATA frames of
//! 64 KiB or less, and the core channel is credited only after the Hub's socket accepted the
//! frame (the writer acknowledges each write). A Hub or browser that stops reading therefore stops
//! the core channel, never this process's memory. Nothing is buffered beyond one core frame.
//!
//! Output is coalesced: the core sends one frame per write (herdr-core 0.1.22 sends about 41,000
//! frames per second of `yes`), so before each DATA frame the pump drains what the core channel
//! already queued, up to 64 KiB, and the DATA rate follows bandwidth, not the core's frame count
//! (review S7: one DATA frame per core frame, and one credit back per frame, cut the link 4429).
//! The DATA frames of all the session's streams also share one pace ([`DATA_PACE_PER_SEC`], half
//! the Hub's limit of `limits::DATA_FRAMES_PER_SEC`): a stream that waits for it gathers more
//! output into its next frame, so any number of busy streams stays under the Hub's limit, while a
//! lone keystroke echo goes out at once (the burst).
//!
//! The stream id is reserved in the session itself, before the attach task starts
//! ([`Streams::reserve`]), so turning `view` off always finds every stream, even one whose attach
//! has not run yet.
//!
//! A stream ends when the Hub closes it (the core channel is detached: the program keeps running),
//! when the program exits or the terminal is removed (`stream.closed` exit/removed), when the core
//! link drops (`stream.closed` lost), when `view` is turned off (`stream.closed` policy), or with
//! the session (every core channel detached). The local audit records each opened stream and how
//! it ended (`stream_opened`, `stream_closed` with the client, the address and the reason:
//! hub_close, exit, removed, lost, policy or session_end), at most [`crate::audit::STREAM_PER_MIN`]
//! lines a minute.

use crate::audit::{Audit, Line};
use crate::core_link::{CoreApi, LocalCore};
use crate::link::{Out, OutTx};
use rea_protocol::hc::{AttachOpts, Stream};
use rea_protocol::lease::{ControlDoc, HolderView};
use rea_protocol::wire_connector::{ClosedReason, ConnectorMsg, ErrorBody, ErrorCode, StreamClosed, StreamMode, StreamOpenParams, StreamOpened, StreamSize, StreamTerminal, encode_data};
use rea_protocol::{REA_CONTROL_DOC, hc, limits};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{Semaphore, mpsc, oneshot};

/// Credit the Hub may have granted and the stream not yet used: a Hub that grants more is capped
/// here (the contract's initial credit is 256 KiB; the Hub credits what its browser took).
pub const CREDIT_CAP: usize = 4 * limits::STREAM_CREDIT_INITIAL;
/// The largest DATA payload (contract: 64 KiB or less).
const DATA_MAX: usize = limits::CONNECTOR_MAX_BINARY;
/// DATA frames per second, all the session's streams together.
pub const DATA_PACE_PER_SEC: u32 = limits::DATA_FRAMES_PER_SEC / 2;
const DATA_PACE_BURST: u32 = 1000;

/// The session's DATA pace (a token bucket).
struct Pace {
    tokens: f64,
    last: Instant,
}

impl Default for Pace {
    fn default() -> Pace {
        Pace { tokens: f64::from(DATA_PACE_BURST), last: Instant::now() }
    }
}

struct Handle {
    credit: Arc<Semaphore>,
    /// Sent (or dropped) to stop the pump: it detaches the core channel and sends nothing more.
    stop: Option<oneshot::Sender<()>>,
    mode: StreamMode,
    /// Attached (the pump runs): its end is audited.
    opened: bool,
    /// For the audit: the client (id, label) and the address.
    client: (String, String),
    address: String,
}

/// A stream id reserved by the session before its attach task runs.
pub struct Reservation {
    credit: Arc<Semaphore>,
    stop: oneshot::Receiver<()>,
}

/// The open streams of one session, by the Hub's stream id.
#[derive(Clone, Default)]
pub struct Streams {
    inner: Arc<Mutex<HashMap<u32, Handle>>>,
    audit: Option<Arc<Audit>>,
    pace: Arc<Mutex<Pace>>,
}

impl Streams {
    /// A session's streams, audited to `audit`.
    pub fn new(audit: Arc<Audit>) -> Streams {
        Streams { inner: Arc::default(), audit: Some(audit), pace: Arc::default() }
    }

    /// Waits for one DATA frame's turn in the session's pace. None: the stream was stopped.
    async fn pace(&self, stop: &mut oneshot::Receiver<()>) -> Option<()> {
        loop {
            let wait = {
                let mut p = self.pace.lock().unwrap_or_else(|e| e.into_inner());
                let now = Instant::now();
                let rate = f64::from(DATA_PACE_PER_SEC);
                p.tokens = (p.tokens + now.saturating_duration_since(p.last).as_secs_f64() * rate).min(f64::from(DATA_PACE_BURST));
                p.last = now;
                if p.tokens >= 1.0 {
                    p.tokens -= 1.0;
                    return Some(());
                }
                Duration::from_secs_f64((1.0 - p.tokens) / rate)
            };
            tokio::select! {
                _ = tokio::time::sleep(wait) => {}
                _ = &mut *stop => return None,
            }
        }
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, HashMap<u32, Handle>> {
        self.inner.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// A `stream_closed` line for a stream that was attached (`reason`: hub_close, exit,
    /// removed, lost, policy, session_end).
    fn audit_closed(&self, h: &Handle, reason: &str) {
        if let (Some(a), true) = (&self.audit, h.opened) {
            a.write(&Line::new("stream_closed", reason).client(None, &h.client.0, &h.client.1).address(&h.address));
        }
    }

    /// Reserves `p.stream_id` for `client` (synchronously, in the session): the id cannot be
    /// used twice, there are at most 32, and [`Self::close_all`] sees it before its attach ran.
    // The error is the op's reply body as is (as everywhere the connector answers an op).
    #[allow(clippy::result_large_err)]
    pub fn reserve(&self, p: &StreamOpenParams, client_id: &str, label: &str) -> Result<Reservation, ErrorBody> {
        let (stop_tx, stop_rx) = oneshot::channel();
        let credit = Arc::new(Semaphore::new(limits::STREAM_CREDIT_INITIAL));
        let mut g = self.lock();
        if g.contains_key(&p.stream_id) {
            return Err(err(ErrorCode::Invalid, "this stream id is in use"));
        }
        if g.len() >= limits::CONNECTOR_MAX_STREAMS as usize {
            return Err(err(ErrorCode::Busy, "32 streams are open on this link"));
        }
        let h = Handle { credit: credit.clone(), stop: Some(stop_tx), mode: StreamMode::Observe, opened: false, client: (client_id.to_owned(), label.to_owned()), address: p.address.clone() };
        g.insert(p.stream_id, h);
        Ok(Reservation { credit, stop: stop_rx })
    }

    pub fn len(&self) -> usize {
        self.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    /// Whether DATA from the Hub for `stream_id` may reach the core: only a control stream's
    /// (none in this build).
    pub fn accepts_input(&self, stream_id: u32) -> bool {
        self.lock().get(&stream_id).is_some_and(|h| h.mode == StreamMode::Control)
    }

    /// `stream.credit`: the Hub's browser took `bytes` more. False for an unknown stream.
    pub fn credit(&self, stream_id: u32, bytes: u64) -> bool {
        let g = self.lock();
        let Some(h) = g.get(&stream_id) else { return false };
        let room = CREDIT_CAP.saturating_sub(h.credit.available_permits());
        let n = usize::try_from(bytes).unwrap_or(usize::MAX).min(room);
        if n > 0 {
            h.credit.add_permits(n);
        }
        true
    }

    /// `stream.close`: the browser left; the core channel is detached. False when unknown.
    pub fn close(&self, stream_id: u32) -> bool {
        let h = self.lock().remove(&stream_id);
        match h {
            Some(mut h) => {
                if let Some(s) = h.stop.take() {
                    let _ = s.send(());
                }
                self.audit_closed(&h, "hub_close");
                true
            }
            None => false,
        }
    }

    /// Ends every stream: with `reason` the Hub is told (`stream.closed`), without it the session
    /// is ending and nothing more is sent. Every core channel is detached.
    pub fn close_all(&self, reason: Option<ClosedReason>, out: Option<&OutTx>) -> usize {
        let all: Vec<(u32, Handle)> = self.lock().drain().collect();
        let n = all.len();
        for (id, mut h) in all {
            if let (Some(r), Some(out)) = (reason, out) {
                out.send(Out::Text(text(&ConnectorMsg::StreamClosed(StreamClosed { stream_id: id, reason: r, exit_code: None }))));
            }
            if let Some(s) = h.stop.take() {
                let _ = s.send(());
            }
            self.audit_closed(&h, if reason == Some(ClosedReason::Policy) { "policy" } else { "session_end" });
        }
        n
    }

    /// Drops a reservation whose attach failed (nothing was opened, nothing is audited).
    fn remove(&self, stream_id: u32) {
        self.lock().remove(&stream_id);
    }

    /// The pump ended on its own: the stream leaves the map and its end is audited (unless
    /// `close`/`close_all` removed it first and audited it there).
    fn ended(&self, stream_id: u32, reason: &str) {
        let h = self.lock().remove(&stream_id);
        if let Some(h) = h {
            self.audit_closed(&h, reason);
        }
    }

    /// Marks an attached stream opened and audits it. False when the stream was closed while
    /// the attach ran.
    fn opened(&self, stream_id: u32) -> bool {
        let line = {
            let mut g = self.lock();
            let Some(h) = g.get_mut(&stream_id) else { return false };
            h.opened = true;
            Line::new("stream_opened", "observe").client(None, &h.client.0, &h.client.1).address(&h.address)
        };
        if let Some(a) = &self.audit {
            a.write(&line);
        }
        true
    }
}

fn text(m: &ConnectorMsg) -> String {
    serde_json::to_string(m).expect("serializable")
}

fn err(code: ErrorCode, m: impl Into<String>) -> ErrorBody {
    ErrorBody::new(code, m)
}

fn u16_of(v: &Value, key: &str) -> Option<u16> {
    v.get(key).and_then(Value::as_u64).and_then(|n| u16::try_from(n).ok())
}

/// The terminal as `stream.open` reports it, from a `terminal.get` record (and the attach result's
/// size, which is the PTY's: spike obs-2).
fn terminal_of(address: &str, rec: &Value, attached: &Value) -> StreamTerminal {
    let size = attached.get("terminal").filter(|t| t.is_object()).unwrap_or(rec);
    StreamTerminal {
        address: address.to_owned(),
        cols: u16_of(size, "cols").or_else(|| u16_of(rec, "cols")).unwrap_or(80),
        rows: u16_of(size, "rows").or_else(|| u16_of(rec, "rows")).unwrap_or(24),
        state: rec.get("state").and_then(Value::as_str).map(|s| rea_protocol::sanitize::display(s, 16)).unwrap_or_else(|| "live".into()),
        pid: rec.get("pid").and_then(Value::as_u64).and_then(|p| u32::try_from(p).ok()),
        created_ms: rec.get("created_ms").and_then(Value::as_u64).unwrap_or(0),
    }
}

/// `stream.open` after the gate and [`Streams::reserve`]: attaches as an observer and starts
/// the pump.
pub async fn open<C: CoreApi>(core: &LocalCore<C>, streams: &Streams, out: OutTx, p: &StreamOpenParams, r: Reservation) -> Result<StreamOpened, ErrorBody> {
    match attach(core, p).await {
        Ok((att, opened)) => {
            // The Hub may have closed the stream (or `view` was turned off) while the attach ran.
            if !streams.opened(p.stream_id) {
                core.detach(att.channel).await;
                return Err(err(ErrorCode::NotFound, "the stream was closed"));
            }
            tokio::spawn(pump(core.clone(), att.channel, p.stream_id, att.stream, r.credit, r.stop, out, streams.clone()));
            Ok(opened)
        }
        Err(e) => {
            streams.remove(p.stream_id);
            Err(e)
        }
    }
}

async fn attach<C: CoreApi>(core: &LocalCore<C>, p: &StreamOpenParams) -> Result<(hc::Attached, StreamOpened), ErrorBody> {
    let rec = core.get(&p.address).await.map_err(core_err)?;
    if rec.get("machine").is_some() {
        return Err(err(ErrorCode::NotFound, "no such terminal"));
    }
    // Who holds the terminal now (shown to the observer); an unreadable document shows nobody.
    let entry = match core.doc_get(REA_CONTROL_DOC).await {
        Ok((v, _)) if !v.is_null() => ControlDoc::parse_repairing(&v).ok().and_then(|r| r.doc.entry(&p.address).cloned()),
        _ => None,
    };
    // An observer never sizes the PTY: it attaches at the terminal's current size.
    let (cols, rows) = (u16_of(&rec, "cols").unwrap_or(p.cols), u16_of(&rec, "rows").unwrap_or(p.rows));
    let opts = AttachOpts { observe: true, resumed: p.resumed, history: p.history.min(limits::HISTORY_MAX), resize_notifications: true };
    let att = core.attach(&p.address, cols.max(limits::COLS_MIN), rows.max(limits::ROWS_MIN), opts).await.map_err(core_err)?;
    let resize_notifications = att.result.get("resize_notifications").and_then(Value::as_bool).unwrap_or(false);
    let opened = StreamOpened {
        mode: StreamMode::Observe,
        epoch: entry.as_ref().map(|e| e.epoch),
        holder: entry.as_ref().map(|e| HolderView { label: e.holder.label.clone() }.sanitized()),
        enforced: true,
        terminal: terminal_of(&p.address, &rec, &att.result),
        resize_notifications,
    };
    Ok((att, opened))
}

fn core_err(e: anyhow::Error) -> ErrorBody {
    if e.downcast_ref::<hc::Unavailable>().is_some() {
        return err(ErrorCode::CoreUnavailable, "the local core is unavailable");
    }
    match hc::error_kind(&e) {
        Some("not_found") => err(ErrorCode::NotFound, "no such terminal"),
        _ => err(ErrorCode::Internal, rea_protocol::sanitize::msg(&format!("{e:#}"))),
    }
}

/// How a pump ended.
enum End {
    /// The Hub closed the stream, or the session ended: detach quietly.
    Stopped,
    /// The core ended the stream: tell the Hub.
    Closed(ClosedReason, Option<i64>),
}

/// Sends one DATA frame within credit and waits until the Hub's socket took it. None: stop.
async fn send_chunk(stream_id: u32, chunk: &[u8], credit: &Semaphore, out: &OutTx, stop: &mut oneshot::Receiver<()>) -> Option<()> {
    let n = u32::try_from(chunk.len()).ok()?;
    let permit = tokio::select! {
        p = credit.acquire_many(n) => p.ok()?,
        _ = &mut *stop => return None,
    };
    permit.forget();
    let frame = encode_data(stream_id, chunk).ok()?;
    let (ack_tx, ack_rx) = oneshot::channel();
    if !out.send(Out::Binary(frame, Some(ack_tx))) {
        return None;
    }
    tokio::select! {
        r = ack_rx => r.ok(),
        _ = &mut *stop => None,
    }
}

/// The output already queued on the core channel, appended to `buf` until it holds
/// [`DATA_MAX`] bytes; a non-output item met on the way is returned for the pump's next turn.
fn coalesce(buf: &mut Vec<u8>, rx: &mut mpsc::UnboundedReceiver<Stream>) -> Option<Stream> {
    while buf.len() < DATA_MAX {
        match rx.try_recv() {
            Ok(Stream::Data(more)) => buf.extend_from_slice(&more),
            Ok(other) => return Some(other),
            Err(_) => break,
        }
    }
    None
}

#[allow(clippy::too_many_arguments)]
async fn pump<C: CoreApi>(core: LocalCore<C>, channel: u32, stream_id: u32, mut rx: mpsc::UnboundedReceiver<Stream>, credit: Arc<Semaphore>, mut stop: oneshot::Receiver<()>, out: OutTx, streams: Streams) {
    let mut next: Option<Stream> = None;
    let end = 'run: loop {
        let item = match next.take() {
            Some(i) => Some(i),
            None => tokio::select! {
                _ = &mut stop => break End::Stopped,
                item = rx.recv() => item,
            },
        };
        match item {
            Some(Stream::Data(mut bytes)) => {
                // The session's pace first, then everything the core queued meanwhile goes in the
                // same DATA frame (64 KiB at most).
                if streams.pace(&mut stop).await.is_none() {
                    break 'run End::Stopped;
                }
                next = coalesce(&mut bytes, &mut rx);
                for (i, chunk) in bytes.chunks(DATA_MAX).enumerate() {
                    if i > 0 && streams.pace(&mut stop).await.is_none() {
                        break 'run End::Stopped;
                    }
                    if send_chunk(stream_id, chunk, &credit, &out, &mut stop).await.is_none() {
                        break 'run End::Stopped;
                    }
                    // Only now: the Hub's socket accepted the bytes.
                    core.credit(channel, chunk.len()).await;
                }
            }
            Some(Stream::Resize { cols, rows }) => {
                if !out.send(Out::Text(text(&ConnectorMsg::StreamSize(StreamSize { stream_id, cols, rows })))) {
                    break End::Stopped;
                }
            }
            Some(Stream::Closed(v)) => {
                let removed = v.get("reason").and_then(Value::as_str) == Some("removed");
                break End::Closed(if removed { ClosedReason::Removed } else { ClosedReason::Exit }, v.get("exit_code").and_then(Value::as_i64));
            }
            Some(Stream::Lost) | None => break End::Closed(ClosedReason::Lost, None),
        }
    };
    match end {
        End::Stopped => {
            // Closed by the Hub, by `view` off or by the session end (audited there); or the
            // link's writer stopped (the session is ending).
            streams.ended(stream_id, "session_end");
            // Bounded: a core that does not answer cannot hold this task.
            let _ = tokio::time::timeout(Duration::from_secs(2), core.detach(channel)).await;
        }
        End::Closed(reason, exit_code) => {
            streams.ended(stream_id, match reason {
                ClosedReason::Exit => "exit",
                ClosedReason::Removed => "removed",
                _ => "lost",
            });
            out.send(Out::Text(text(&ConnectorMsg::StreamClosed(StreamClosed { stream_id, reason, exit_code }))));
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn handle(credit: Arc<Semaphore>, stop: Option<oneshot::Sender<()>>) -> Handle {
        Handle { credit, stop, mode: StreamMode::Observe, opened: true, client: ("cl_00000000000000000000000001".into(), "Firefox".into()), address: "t1".into() }
    }

    fn params(stream_id: u32) -> StreamOpenParams {
        StreamOpenParams { stream_id, address: "t1".into(), cols: 80, rows: 24, want: rea_protocol::wire_connector::Want::Observe, fit: rea_protocol::wire_connector::Fit::Keep, history: 10, resumed: false, epoch: None }
    }

    #[test]
    fn credit_is_capped_and_unknown_streams_are_refused() {
        let s = Streams::default();
        assert!(!s.credit(7, 1000), "unknown stream");
        let sem = Arc::new(Semaphore::new(limits::STREAM_CREDIT_INITIAL));
        s.lock().insert(7, handle(sem.clone(), None));
        assert!(s.credit(7, u64::MAX));
        assert_eq!(sem.available_permits(), CREDIT_CAP, "a Hub cannot grant more than the cap");
        assert!(!s.accepts_input(7), "observe streams take no input");
        assert!(s.close(7));
        assert!(!s.close(7));
        assert!(s.is_empty());
    }

    #[tokio::test]
    async fn close_all_tells_the_hub_only_with_a_reason() {
        let s = Streams::default();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let tx = OutTx::for_tests(tx);
        let (stop_tx, mut stop_rx) = oneshot::channel();
        s.lock().insert(3, handle(Arc::new(Semaphore::new(1)), Some(stop_tx)));
        assert_eq!(s.close_all(Some(ClosedReason::Policy), Some(&tx)), 1);
        assert!(stop_rx.try_recv().is_ok(), "the pump is stopped");
        match rx.try_recv() {
            Ok(Out::Text(t)) => assert_eq!(serde_json::from_str::<Value>(&t).unwrap(), serde_json::json!({"t": "stream.closed", "stream_id": 3, "reason": "policy"})),
            _ => panic!("stream.closed expected"),
        }
        let (stop_tx, _stop_rx) = oneshot::channel();
        s.lock().insert(4, handle(Arc::new(Semaphore::new(1)), Some(stop_tx)));
        assert_eq!(s.close_all(None, Some(&tx)), 1);
        assert!(rx.try_recv().is_err(), "a session end sends nothing");
    }

    /// Review S7: the id is reserved in the session before the attach task runs, so `view` off
    /// (close_all) finds a stream whose attach has not run yet; the attach then sees it gone.
    #[tokio::test]
    async fn a_reserved_stream_is_closed_by_view_off_before_its_attach() {
        let s = Streams::default();
        let (tx, mut rx) = mpsc::unbounded_channel();
        let tx = OutTx::for_tests(tx);
        let mut r = s.reserve(&params(9), "cl_00000000000000000000000001", "Firefox").unwrap();
        assert_eq!(s.reserve(&params(9), "cl_x", "x").err().map(|e| e.code), Some(ErrorCode::Invalid), "one id once");
        assert_eq!(s.close_all(Some(ClosedReason::Policy), Some(&tx)), 1, "view off sees the reservation");
        assert!(r.stop.try_recv().is_ok(), "its pump would stop at once");
        assert!(matches!(rx.try_recv(), Ok(Out::Text(_))), "the Hub is told");
        assert!(!s.opened(9), "the attach finds it closed and detaches");
        for id in 0..limits::CONNECTOR_MAX_STREAMS {
            s.reserve(&params(100 + id), "cl_x", "x").unwrap();
        }
        assert_eq!(s.reserve(&params(1), "cl_x", "x").err().map(|e| e.code), Some(ErrorCode::Busy), "33rd");
    }

    /// Review S7 (critical): output already queued on the core channel goes out in one DATA frame
    /// (at most 64 KiB); a non-output item is kept for the next turn, in order.
    #[test]
    fn queued_output_is_coalesced_up_to_64_kib() {
        let (tx, mut rx) = mpsc::unbounded_channel();
        for _ in 0..1000 {
            tx.send(Stream::Data(vec![b'y'; 170])).unwrap();
        }
        tx.send(Stream::Resize { cols: 90, rows: 30 }).unwrap();
        tx.send(Stream::Data(b"after".to_vec())).unwrap();
        let mut buf = vec![b'y'; 170];
        assert!(coalesce(&mut buf, &mut rx).is_none(), "stopped at 64 KiB");
        assert!(buf.len() >= DATA_MAX && buf.len() < DATA_MAX + 170 && buf.iter().all(|b| *b == b'y'));
        // The rest of the output, in frames of 64 KiB at most, then the resize in its place.
        let mut total = buf.len();
        let resize = loop {
            let mut b = Vec::new();
            let r = coalesce(&mut b, &mut rx);
            assert!(b.len() < DATA_MAX + 170);
            total += b.len();
            if let Some(x) = r {
                break x;
            }
        };
        assert!(matches!(resize, Stream::Resize { cols: 90, rows: 30 }), "the resize keeps its place");
        assert_eq!(total, 170 * 1001, "every byte before it, once");
        let mut buf3 = Vec::new();
        assert!(coalesce(&mut buf3, &mut rx).is_none());
        assert_eq!(buf3, b"after");
    }

    /// Review S7: the DATA frames of all the session's streams share one pace: the burst goes out
    /// at once, then about DATA_PACE_PER_SEC frames a second; a stopped stream stops waiting.
    #[tokio::test]
    async fn data_frames_share_one_pace() {
        let s = Streams::default();
        let (_keep, mut stop) = oneshot::channel::<()>();
        let t0 = Instant::now();
        for _ in 0..DATA_PACE_BURST {
            s.pace(&mut stop).await.unwrap();
        }
        assert!(t0.elapsed() < Duration::from_millis(200), "the burst is not delayed");
        let t1 = Instant::now();
        let other = s.clone();
        for _ in 0..50 {
            s.pace(&mut stop).await.unwrap();
            other.pace(&mut stop).await.unwrap();
        }
        let took = t1.elapsed();
        let floor = Duration::from_secs_f64(100.0 / f64::from(DATA_PACE_PER_SEC) * 0.8);
        assert!(took >= floor, "100 frames past the burst took {took:?}");
        let (tx, mut stop2) = oneshot::channel::<()>();
        s.pace.lock().unwrap().tokens = -1000.0;
        drop(tx);
        assert!(s.pace(&mut stop2).await.is_none(), "stopped while waiting");
    }

    /// Review S7: every attached stream's open and end are in the local audit with the client,
    /// the address and how it ended; a reservation that never attached is not.
    #[test]
    fn stream_opens_and_ends_are_audited() {
        let home = crate::paths::Home::resolve(Some(&std::env::temp_dir().join(format!("rea-conn-streams-{}", crate::paths::random_hex(4)))));
        home.ensure().unwrap();
        let audit = Arc::new(Audit::new(&home));
        let s = Streams::new(audit.clone());
        let cl = "cl_00000000000000000000000001";
        let _r1 = s.reserve(&params(1), cl, "Firefox").unwrap();
        assert!(s.opened(1));
        assert!(s.close(1));
        let _r2 = s.reserve(&params(2), cl, "Firefox").unwrap();
        assert!(s.opened(2));
        s.ended(2, "exit");
        let _r3 = s.reserve(&params(3), cl, "Firefox").unwrap();
        assert!(s.opened(3));
        let _r4 = s.reserve(&params(4), cl, "Firefox").unwrap();
        s.close_all(Some(ClosedReason::Policy), None);
        let lines = audit.tail(100);
        let kinds: Vec<(String, String)> = lines.iter().map(|l| (l["kind"].as_str().unwrap().to_owned(), l["result"].as_str().unwrap().to_owned())).collect();
        let want = [("stream_opened", "observe"), ("stream_closed", "hub_close"), ("stream_opened", "observe"), ("stream_closed", "exit"), ("stream_opened", "observe"), ("stream_closed", "policy")];
        assert_eq!(kinds, want.iter().map(|(k, r)| (k.to_string(), r.to_string())).collect::<Vec<_>>(), "stream 4 never attached: no line");
        assert!(lines.iter().all(|l| l["client_id"] == cl && l["address"] == "t1" && l["client_label"] == "Firefox"));
        std::fs::remove_dir_all(&home.app_home).unwrap();
    }

    /// DATA leaves only within credit, one acknowledged write at a time.
    #[tokio::test]
    async fn chunks_wait_for_credit_and_for_the_write() {
        let credit = Semaphore::new(10);
        let (tx, mut rx) = mpsc::unbounded_channel();
        let tx = OutTx::for_tests(tx);
        let (_stop_tx, mut stop) = oneshot::channel();
        let sending = send_chunk(9, b"0123456789", &credit, &tx, &mut stop);
        tokio::pin!(sending);
        // The frame is queued; the call waits for the writer's acknowledgement.
        assert!(tokio::time::timeout(Duration::from_millis(50), &mut sending).await.is_err());
        let Ok(Out::Binary(frame, Some(ack))) = rx.try_recv() else { panic!("a DATA frame") };
        assert_eq!(rea_protocol::wire_connector::decode_data(&frame).unwrap(), (9, &b"0123456789"[..]));
        ack.send(()).unwrap();
        assert_eq!(sending.await, Some(()));
        assert_eq!(credit.available_permits(), 0);
        // No credit left: nothing is sent until the Hub grants more.
        let (_stop_tx2, mut stop2) = oneshot::channel();
        let blocked = send_chunk(9, b"x", &credit, &tx, &mut stop2);
        tokio::pin!(blocked);
        assert!(tokio::time::timeout(Duration::from_millis(50), &mut blocked).await.is_err());
        assert!(rx.try_recv().is_err(), "nothing queued without credit");
        credit.add_permits(1);
        assert!(tokio::time::timeout(Duration::from_millis(50), &mut blocked).await.is_err(), "queued, waiting for the write");
        assert!(matches!(rx.try_recv(), Ok(Out::Binary(_, Some(_)))));
    }
}
