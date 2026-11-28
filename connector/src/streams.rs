//! Terminal streams relayed to the Hub (contract connector_protocol `stream.open`, binary DATA,
//! `stream.credit`, `stream.close`, `stream.size`, `stream.closed`; docs/SYNC-PROTOCOL.md "Flow
//! control").
//!
//! M08 slice S7 opened **observe** streams; slice S10 adds **control** streams, arbitrated by this
//! connector ([`crate::leases::Arbiter`]): a `want:'control'` open is decided by the lease (the
//! epoch a `lease.take` just gave this client, a resume with the current epoch, or the auto rule),
//! and attached without observe at the PTY's own size (`fit:'keep'`) or the client's
//! (`fit:'reflow'`). Input (binary DATA from the Hub) and `stream.resize` reach the core only on a
//! control stream whose (client, Hub session, epoch) is the current entry, and not while it
//! switches; everything else is dropped and counted (`input_refused`), never kept for later.
//!
//! Streams follow the lease in place ([`Streams::reconcile`], on every change of the arbiter's
//! [`View`]): a control stream that lost its entry turns observe at once (input refused,
//! `stream.mode {observe, reason}`), and its core channel is re-attached with observe:true
//! (resumed, history 0, resize_notifications) once someone else sizes the PTY (spike obs-1;
//! [`View::may_let_go`]); the newest observe stream of a client that now holds the entry is
//! re-attached without observe first and then told `stream.mode {control, granted}`. Observers are
//! told when the holder changes. The socket to the Hub is never closed for a mode change. A control
//! stream the Hub closes (or that ends with the session) while its client still holds the lease
//! leaves its core channel to the arbiter ([`Gate::keep`]) rather than letting the PTY reflow.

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
use crate::leases::{Arbiter, Gate, Kept, Opening, View};
use crate::link::{Out, OutTx};
use rea_protocol::hc::{AttachOpts, Stream};
use rea_protocol::lease::{ControlDoc, HolderView};
use rea_protocol::wire_connector::{
    ClientRef, ClosedReason, ConnectorMsg, ErrorBody, ErrorCode, Fit, ModeReason, StreamClosed, StreamMode, StreamModeMsg, StreamOpenParams, StreamOpened, StreamSize, StreamTerminal, Want, encode_data,
};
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
    /// Sent (or dropped) to stop the pump: it detaches the core channel (or hands it to the
    /// arbiter, see `keep`) and sends nothing more.
    stop: Option<oneshot::Sender<()>>,
    /// Set before `stop` when the core channel goes to the arbiter instead of being detached.
    keep: Arc<Mutex<Option<KeepFor>>>,
    /// A new core channel for the pump (in-place promotion or demotion).
    swap: mpsc::UnboundedSender<hc::Attached>,
    mode: StreamMode,
    /// Control: this stream's lease epoch. Observe: the current holder's (as last told).
    epoch: Option<u64>,
    /// A re-attach is in flight: no input, no resize, no other mode change.
    switching: bool,
    /// Lost control at this instant while its core channel still sizes the PTY (spike obs-1):
    /// re-attached with observe once [`View::may_let_go`].
    lost_at: Option<Instant>,
    /// The arbiter counts this control stream for expiry ([`Gate::attached`]).
    counted: bool,
    /// The core channel input and resize go to.
    channel: Option<u32>,
    /// Attached (the pump runs): its end is audited.
    opened: bool,
    /// For the audit: the client (id, label) and the address; the Hub session tag.
    client: (String, String),
    session: String,
    address: String,
    fit: Fit,
    /// The browser's size (fit reflow).
    client_size: (u16, u16),
    /// (holder label, epoch) last told to the Hub for this stream.
    told: (Option<String>, Option<u64>),
    /// Open order (the newest observe stream of a client is the one promoted).
    order: u64,
}

/// Who a kept channel belongs to.
#[derive(Clone, Debug)]
struct KeepFor {
    address: String,
    client: String,
    session: String,
    epoch: u64,
    lost_at: Option<Instant>,
}

/// A stream id reserved by the session before its attach task runs.
pub struct Reservation {
    credit: Arc<Semaphore>,
    stop: oneshot::Receiver<()>,
    keep: Arc<Mutex<Option<KeepFor>>>,
    swap: mpsc::UnboundedReceiver<hc::Attached>,
}

/// What the session runs after [`Streams::reconcile`] (re-attaches need the core).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Action {
    /// Re-attach without observe at this epoch, then tell the Hub `control granted`.
    Promote { stream_id: u32, address: String, epoch: u64, fit: Fit, client_size: (u16, u16) },
    /// Re-attach with observe (the stream was already told).
    Demote { stream_id: u32, address: String },
}

/// The open streams of one session, by the Hub's stream id.
#[derive(Clone, Default)]
pub struct Streams {
    inner: Arc<Mutex<HashMap<u32, Handle>>>,
    audit: Option<Arc<Audit>>,
    pace: Arc<Mutex<Pace>>,
    gate: Option<Arc<dyn Gate>>,
    order: Arc<std::sync::atomic::AtomicU64>,
}

impl Streams {
    /// A session's streams, audited to `audit`, following the lease of `gate`.
    pub fn new(audit: Arc<Audit>, gate: Option<Arc<dyn Gate>>) -> Streams {
        Streams { inner: Arc::default(), audit: Some(audit), pace: Arc::default(), gate, order: Arc::default() }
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

    fn view(&self) -> Option<Arc<View>> {
        self.gate.as_ref().map(|g| g.view())
    }

    /// A `stream_closed` line for a stream that was attached (`reason`: hub_close, exit,
    /// removed, lost, policy, session_end).
    fn audit_closed(&self, h: &Handle, reason: &str) {
        if let (Some(a), true) = (&self.audit, h.opened) {
            a.write(&Line::new("stream_closed", reason).client(None, &h.client.0, &h.client.1).address(&h.address));
        }
    }

    /// The arbiter stops counting this control stream for expiry.
    fn uncount(&self, h: &mut Handle) {
        if h.counted {
            h.counted = false;
            if let Some(g) = &self.gate {
                g.detached(&h.address, &h.client.0, &h.session);
            }
        }
    }

    /// Reserves `p.stream_id` for `client` (synchronously, in the session): the id cannot be
    /// used twice, there are at most 32, and [`Self::close_all`] sees it before its attach ran.
    // The error is the op's reply body as is (as everywhere the connector answers an op).
    #[allow(clippy::result_large_err)]
    pub fn reserve(&self, p: &StreamOpenParams, client: &ClientRef) -> Result<Reservation, ErrorBody> {
        let (stop_tx, stop_rx) = oneshot::channel();
        let (swap_tx, swap_rx) = mpsc::unbounded_channel();
        let keep = Arc::new(Mutex::new(None));
        let credit = Arc::new(Semaphore::new(limits::STREAM_CREDIT_INITIAL));
        let mut g = self.lock();
        if g.contains_key(&p.stream_id) {
            return Err(err(ErrorCode::Invalid, "this stream id is in use"));
        }
        if g.len() >= limits::CONNECTOR_MAX_STREAMS as usize {
            return Err(err(ErrorCode::Busy, "32 streams are open on this link"));
        }
        let order = self.order.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let h = Handle {
            credit: credit.clone(),
            stop: Some(stop_tx),
            keep: keep.clone(),
            swap: swap_tx,
            mode: StreamMode::Observe,
            epoch: None,
            switching: true,
            lost_at: None,
            counted: false,
            channel: None,
            opened: false,
            client: (client.client_id.clone(), client.label.clone()),
            session: client.session.clone(),
            address: p.address.clone(),
            fit: p.fit,
            client_size: (p.cols, p.rows),
            told: (None, None),
            order,
        };
        g.insert(p.stream_id, h);
        Ok(Reservation { credit, stop: stop_rx, keep, swap: swap_rx })
    }

    pub fn len(&self) -> usize {
        self.lock().len()
    }

    pub fn is_empty(&self) -> bool {
        self.lock().is_empty()
    }

    /// (control, observe) streams now (status, tests).
    pub fn modes(&self) -> (usize, usize) {
        let g = self.lock();
        let c = g.values().filter(|h| h.mode == StreamMode::Control).count();
        (c, g.len() - c)
    }

    /// Whether this control stream holds the lease now (and is not switching).
    fn holds(h: &Handle, view: Option<&View>) -> bool {
        h.mode == StreamMode::Control
            && !h.switching
            && h.lost_at.is_none()
            && match (h.epoch, view) {
                (Some(e), Some(v)) => v.current(&h.address, &h.client.0, &h.session, e),
                _ => false,
            }
    }

    /// Where DATA from the Hub for `stream_id` goes: the core channel of a control stream that
    /// holds the lease now. None: dropped (and counted by the session).
    pub fn input_channel(&self, stream_id: u32) -> Option<u32> {
        let view = self.view();
        let g = self.lock();
        let h = g.get(&stream_id)?;
        Self::holds(h, view.as_deref()).then_some(h.channel).flatten()
    }

    /// The core channel an `agent.answer` may write to (M08 slice S11): `stream_id` is the
    /// control stream of exactly this (client, Hub session) on `address`, opened at `epoch`, and
    /// it holds the lease now ([`View::current`], not switching). None: `not_holder`.
    pub fn answer_channel(&self, stream_id: u32, client: &str, session: &str, address: &str, epoch: u64) -> Option<u32> {
        let view = self.view();
        let g = self.lock();
        let h = g.get(&stream_id)?;
        let own = h.client.0 == client && h.session == session && h.address == address && h.epoch == Some(epoch);
        (own && Self::holds(h, view.as_deref())).then_some(h.channel).flatten()
    }

    /// Whether DATA from the Hub for `stream_id` may reach the core now.
    pub fn accepts_input(&self, stream_id: u32) -> bool {
        self.input_channel(stream_id).is_some()
    }

    /// `stream.resize` (the Hub sends it for a control stream with fit reflow): the channel to
    /// resize, or None (dropped and counted).
    pub fn resize_channel(&self, stream_id: u32, cols: u16, rows: u16) -> Option<u32> {
        let view = self.view();
        let mut g = self.lock();
        let h = g.get_mut(&stream_id)?;
        if !Self::holds(h, view.as_deref()) {
            return None;
        }
        h.fit = Fit::Reflow;
        h.client_size = (cols, rows);
        h.channel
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

    /// Stops a removed stream's pump; a control stream whose client still holds the lease (and
    /// `keep`) leaves its core channel to the arbiter.
    fn stop(&self, h: &mut Handle, keep: bool, view: Option<&View>) {
        // Another stream of the same holder (address, client, Hub session) still holds and sizes
        // the PTY: nothing to keep (review S10).
        let twin = keep && self.lock().values().any(|o| Self::same_key(o, h) && Self::holds(o, view));
        let kept = if keep && !twin && h.gate_ok() && Self::holds(h, view) {
            Some(KeepFor { address: h.address.clone(), client: h.client.0.clone(), session: h.session.clone(), epoch: h.epoch.unwrap_or(0), lost_at: None })
        } else if self.gate.is_some() && h.lost_at.is_some() && !h.switching {
            // It lost control and still sizes the PTY until the new controller is attached
            // (spike obs-1): closing it now would leave the PTY to the headless size. Whatever
            // the close, the arbiter lets it go by the same rule.
            Some(KeepFor { address: h.address.clone(), client: h.client.0.clone(), session: h.session.clone(), epoch: 0, lost_at: h.lost_at })
        } else {
            None
        };
        if kept.is_some() {
            *h.keep.lock().unwrap_or_else(|e| e.into_inner()) = kept;
        }
        self.uncount(h);
        if let Some(s) = h.stop.take() {
            let _ = s.send(());
        }
    }

    /// `stream.close`: the browser left; the core channel is detached (or kept for its holder).
    /// False when unknown.
    pub fn close(&self, stream_id: u32) -> bool {
        let view = self.view();
        let h = self.lock().remove(&stream_id);
        match h {
            Some(mut h) => {
                self.stop(&mut h, self.gate.is_some(), view.as_deref());
                self.audit_closed(&h, "hub_close");
                true
            }
            None => false,
        }
    }

    /// Ends every stream: with `reason` the Hub is told (`stream.closed`), without it the session
    /// is ending and nothing more is sent. Every core channel is detached, except the channels of
    /// control streams whose clients still hold the lease when `keep` (the link dropped; they
    /// come back with `resumed=1`).
    pub fn close_all(&self, reason: Option<ClosedReason>, out: Option<&OutTx>) -> usize {
        self.close_all_keeping(reason, out, false)
    }

    pub fn close_all_keeping(&self, reason: Option<ClosedReason>, out: Option<&OutTx>, keep: bool) -> usize {
        let view = self.view();
        let all: Vec<(u32, Handle)> = self.lock().drain().collect();
        let n = all.len();
        for (id, mut h) in all {
            if let (Some(r), Some(out)) = (reason, out) {
                out.send(Out::Text(text(&ConnectorMsg::StreamClosed(StreamClosed { stream_id: id, reason: r, exit_code: None }))));
            }
            self.stop(&mut h, keep && reason.is_none(), view.as_deref());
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
        if let Some(mut h) = h {
            self.uncount(&mut h);
            self.audit_closed(&h, reason);
        }
    }

    /// Marks an attached stream opened in `mode` and audits it. False when the stream was closed
    /// while the attach ran.
    fn opened(&self, stream_id: u32, channel: u32, opened: &StreamOpened) -> bool {
        let (line, attached) = {
            let mut g = self.lock();
            let Some(h) = g.get_mut(&stream_id) else { return false };
            h.opened = true;
            h.switching = false;
            h.channel = Some(channel);
            h.mode = opened.mode;
            h.epoch = opened.epoch;
            h.told = (opened.holder.as_ref().map(|x| x.label.clone()), opened.epoch);
            let attached = (opened.mode == StreamMode::Control).then(|| (h.address.clone(), h.client.0.clone(), h.session.clone(), opened.epoch.unwrap_or(0)));
            h.counted = attached.is_some();
            let kind = if opened.mode == StreamMode::Control { "control" } else { "observe" };
            (Line::new("stream_opened", kind).client(None, &h.client.0, &h.client.1).address(&h.address), attached)
        };
        if let (Some(g), Some((a, c, s, e))) = (&self.gate, attached) {
            g.attached(&a, &c, &s, e);
        }
        if let Some(a) = &self.audit {
            a.write(&line);
        }
        true
    }

    /// Brings every stream in line with the lease `view` (see the module doc): mode messages go
    /// out at once; re-attaches are returned for the session to run (each stream has at most one
    /// in flight).
    pub fn reconcile(&self, view: &View, out: Option<&OutTx>, now: Instant) -> Vec<Action> {
        let mut actions = Vec::new();
        let mut msgs = Vec::new();
        let mut uncount = Vec::new();
        {
            let mut g = self.lock();
            // The newest observe stream of each (address, client, session) that holds an entry
            // and has no control stream yet: the one to promote.
            let mut promote: HashMap<(String, String, String), (u64, u32)> = HashMap::new();
            let mut controls: std::collections::HashSet<(String, String, String)> = std::collections::HashSet::new();
            for (id, h) in g.iter() {
                let key = (h.address.clone(), h.client.0.clone(), h.session.clone());
                if h.mode == StreamMode::Control && (h.lost_at.is_none() || h.switching) {
                    controls.insert(key);
                } else if h.opened
                    && !view.disabled
                    && view.doc.entry(&h.address).is_some_and(|e| e.holder.same_client(&h.client.0, &h.session))
                    && promote.get(&key).is_none_or(|(o, _)| h.order > *o)
                {
                    promote.insert(key, (h.order, *id));
                }
            }
            for (id, h) in g.iter_mut() {
                if !h.opened || h.switching {
                    continue;
                }
                let entry = view.doc.entry(&h.address);
                let key = (h.address.clone(), h.client.0.clone(), h.session.clone());
                match h.mode {
                    StreamMode::Control => {
                        if h.epoch.is_some_and(|e| view.current(&h.address, &h.client.0, &h.session, e)) {
                            continue;
                        }
                        // Lost control: input is refused from now on; the channel keeps sizing
                        // the PTY until someone else does.
                        let reason = view.reason_lost(&h.address, h.epoch);
                        h.mode = StreamMode::Observe;
                        h.lost_at = Some(now);
                        if h.counted {
                            h.counted = false;
                            uncount.push((h.address.clone(), h.client.0.clone(), h.session.clone()));
                        }
                        h.epoch = entry.map(|e| e.epoch);
                        h.told = (entry.map(|e| e.holder.label.clone()), h.epoch);
                        msgs.push(mode_msg(*id, StreamMode::Observe, h.epoch, h.told.0.as_deref(), reason));
                    }
                    StreamMode::Observe => {
                        if !controls.contains(&key) && promote.get(&key).is_some_and(|(_, sid)| sid == id) {
                            let epoch = entry.map(|e| e.epoch).unwrap_or(0);
                            // `lost_at` stays until the promotion lands: a promotion refused as
                            // stale leaves a channel that still sizes the PTY to be demoted later.
                            h.switching = true;
                            controls.insert(key);
                            actions.push(Action::Promote { stream_id: *id, address: h.address.clone(), epoch, fit: h.fit, client_size: h.client_size });
                            continue;
                        }
                        if let Some(lost) = h.lost_at
                            && view.may_let_go(&h.address, lost, now)
                        {
                            h.lost_at = None;
                            h.switching = true;
                            actions.push(Action::Demote { stream_id: *id, address: h.address.clone() });
                        }
                        let now_told = (entry.map(|e| e.holder.label.clone()), entry.map(|e| e.epoch));
                        if now_told != h.told {
                            let reason = if entry.is_some() { ModeReason::Taken } else { view.reason_lost(&h.address, h.told.1) };
                            h.told = now_told;
                            h.epoch = h.told.1;
                            msgs.push(mode_msg(*id, StreamMode::Observe, h.epoch, h.told.0.as_deref(), reason));
                        }
                    }
                }
            }
        }
        if let Some(g) = &self.gate {
            for (a, c, s) in uncount {
                g.detached(&a, &c, &s);
            }
        }
        if let Some(out) = out {
            for m in msgs {
                out.send(Out::Text(text(&ConnectorMsg::StreamMode(m))));
            }
        }
        actions
    }

    /// A re-attach landed: the pump takes the new channel (and detaches the old one). False when
    /// the stream is gone (the caller detaches the new channel).
    fn install(&self, stream_id: u32, att: hc::Attached) -> Result<(), hc::Attached> {
        let mut g = self.lock();
        let Some(h) = g.get_mut(&stream_id) else { return Err(att) };
        let channel = att.channel;
        match h.swap.send(att) {
            Ok(()) => {
                h.channel = Some(channel);
                Ok(())
            }
            Err(e) => Err(e.0),
        }
    }

    /// A promotion's channel attached: installed only if (client, session, `epoch`) still holds
    /// the lease and no other control stream of that key is in this session (review S10: a lease
    /// that moved during the attach, or a second socket of the same client that opened with the
    /// taken epoch meanwhile). Err: not installed (the caller detaches the new channel; the stream
    /// stays an observer on its old channel).
    fn install_promoted(&self, stream_id: u32, epoch: u64, att: hc::Attached) -> Result<(), hc::Attached> {
        let view = self.view();
        let ok = {
            let g = self.lock();
            match g.get(&stream_id) {
                None => false,
                Some(h) => {
                    view.as_deref().is_some_and(|v| v.current(&h.address, &h.client.0, &h.session, epoch))
                        && !g.iter().any(|(id, o)| *id != stream_id && Self::same_key(o, h) && o.mode == StreamMode::Control && o.lost_at.is_none())
                }
            }
        };
        if !ok {
            return Err(att);
        }
        self.install(stream_id, att)
    }

    fn same_key(a: &Handle, b: &Handle) -> bool {
        a.address == b.address && a.client.0 == b.client.0 && a.session == b.session
    }

    /// A stream just opened as the controller: any other control stream of the same (address,
    /// client, Hub session) in this session is demoted in place (review S10: only the holder's one
    /// channel is non-observe and sizes the PTY). Its channel lets go at once, as the new one is
    /// attached ([`View::may_let_go`] sees the claim).
    pub fn demote_twins(&self, stream_id: u32, out: Option<&OutTx>) {
        let mut msgs = Vec::new();
        let mut uncount = Vec::new();
        {
            let mut g = self.lock();
            let Some(me) = g.get(&stream_id) else { return };
            if me.mode != StreamMode::Control {
                return;
            }
            let (address, client, session, epoch, label) = (me.address.clone(), me.client.0.clone(), me.session.clone(), me.epoch, me.client.1.clone());
            for (id, h) in g.iter_mut() {
                if *id == stream_id || h.address != address || h.client.0 != client || h.session != session || h.mode != StreamMode::Control || h.switching {
                    continue;
                }
                h.mode = StreamMode::Observe;
                h.lost_at = Some(Instant::now());
                if h.counted {
                    h.counted = false;
                    uncount.push((h.address.clone(), h.client.0.clone(), h.session.clone()));
                }
                h.epoch = epoch;
                h.told = (Some(label.clone()), epoch);
                msgs.push(mode_msg(*id, StreamMode::Observe, epoch, Some(&label), ModeReason::Taken));
            }
        }
        if let Some(g) = &self.gate {
            for (a, c, s) in uncount {
                g.detached(&a, &c, &s);
            }
        }
        if let Some(out) = out {
            for m in msgs {
                out.send(Out::Text(text(&ConnectorMsg::StreamMode(m))));
            }
        }
    }

    /// A promotion landed (or failed: `epoch` None). Returns the mode message to send.
    fn promoted(&self, stream_id: u32, epoch: Option<u64>) -> Option<StreamModeMsg> {
        let (msg, attached) = {
            let mut g = self.lock();
            // A twin opened as the controller after the install check: this channel is not
            // granted; it lets go like a demoted one (the twin's claim releases it at once).
            let twin = g.get(&stream_id).is_some_and(|h| g.iter().any(|(id, o)| *id != stream_id && Self::same_key(o, h) && o.mode == StreamMode::Control && o.lost_at.is_none()));
            let h = g.get_mut(&stream_id)?;
            h.switching = false;
            let e = epoch?;
            if twin {
                h.lost_at = Some(Instant::now());
                return None;
            }
            h.mode = StreamMode::Control;
            h.epoch = Some(e);
            h.lost_at = None;
            h.told = (Some(h.client.1.clone()), Some(e));
            h.counted = true;
            (mode_msg(stream_id, StreamMode::Control, Some(e), Some(&h.client.1), ModeReason::Granted), (h.address.clone(), h.client.0.clone(), h.session.clone(), e))
        };
        if let Some(g) = &self.gate {
            g.attached(&attached.0, &attached.1, &attached.2, attached.3);
        }
        Some(msg)
    }

    fn switched(&self, stream_id: u32) {
        if let Some(h) = self.lock().get_mut(&stream_id) {
            h.switching = false;
        }
    }
}

impl Handle {
    fn gate_ok(&self) -> bool {
        self.counted && self.epoch.is_some()
    }
}

fn mode_msg(stream_id: u32, mode: StreamMode, epoch: Option<u64>, holder: Option<&str>, reason: ModeReason) -> StreamModeMsg {
    StreamModeMsg { stream_id, mode, epoch, holder: holder.map(|l| HolderView { label: l.to_owned() }.sanitized()), reason }
}

/// Runs one [`Action`] (spawned by the session): re-attach on the same stream id, the new core
/// channel first, then the pump drops the old one. Input typed meanwhile was refused.
pub async fn run_action<C: CoreApi>(core: LocalCore<C>, streams: Streams, out: OutTx, action: Action) {
    match action {
        Action::Promote { stream_id, address, epoch, fit, client_size } => {
            // fit=keep: the PTY's own size, so nothing reflows; reflow: the browser's.
            let size = match fit {
                Fit::Keep => match core.get(&address).await {
                    Ok(rec) => (u16_of(&rec, "cols").unwrap_or(client_size.0), u16_of(&rec, "rows").unwrap_or(client_size.1)),
                    Err(_) => client_size,
                },
                Fit::Reflow => client_size,
            };
            let opts = AttachOpts { observe: false, resumed: true, history: 0, resize_notifications: true };
            let r = match core.attach(&address, size.0.max(limits::COLS_MIN), size.1.max(limits::ROWS_MIN), opts).await {
                Ok(att) => match streams.install_promoted(stream_id, epoch, att) {
                    Ok(()) => true,
                    Err(att) => {
                        core.detach(att.channel).await;
                        false
                    }
                },
                Err(e) => {
                    crate::warn!("promotion of stream {stream_id} failed: {e:#}");
                    false
                }
            };
            if let Some(m) = streams.promoted(stream_id, r.then_some(epoch)) {
                out.send(Out::Text(text(&ConnectorMsg::StreamMode(m))));
            }
        }
        Action::Demote { stream_id, address } => {
            let size = match core.get(&address).await {
                Ok(rec) => (u16_of(&rec, "cols").unwrap_or(80), u16_of(&rec, "rows").unwrap_or(24)),
                Err(_) => (80, 24),
            };
            let opts = AttachOpts { observe: true, resumed: true, history: 0, resize_notifications: true };
            match core.attach(&address, size.0.max(limits::COLS_MIN), size.1.max(limits::ROWS_MIN), opts).await {
                Ok(att) => {
                    if let Err(att) = streams.install(stream_id, att) {
                        core.detach(att.channel).await;
                    }
                }
                Err(e) => crate::warn!("demotion of stream {stream_id} failed: {e:#}"),
            }
            streams.switched(stream_id);
        }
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

/// `stream.open` after the gate and [`Streams::reserve`]: decides the mode (the lease, for
/// `want:'control'` with an arbiter), attaches and starts the pump.
pub async fn open<C: CoreApi>(core: &LocalCore<C>, streams: &Streams, out: OutTx, p: &StreamOpenParams, r: Reservation, arbiter: Option<&Arbiter<C>>, client: &ClientRef) -> Result<StreamOpened, ErrorBody> {
    match attach(core, p, arbiter, client).await {
        Ok((att, opened, wrote)) => {
            // The Hub may have closed the stream (or `view` was turned off) while the attach ran.
            if !streams.opened(p.stream_id, att.channel, &opened) {
                core.detach(att.channel).await;
                if let (Some(a), Some(e)) = (arbiter, wrote) {
                    a.expire(core, &p.address, &client.client_id, e, "stream_closed").await;
                }
                return Err(err(ErrorCode::NotFound, "the stream was closed"));
            }
            streams.demote_twins(p.stream_id, Some(&out));
            tokio::spawn(pump(core.clone(), att.channel, p.stream_id, att.stream, r, out, streams.clone()));
            Ok(opened)
        }
        Err(e) => {
            streams.remove(p.stream_id);
            Err(e)
        }
    }
}

/// The attach; `wrote` is the epoch this open granted (undone if the stream is gone).
async fn attach<C: CoreApi>(core: &LocalCore<C>, p: &StreamOpenParams, arbiter: Option<&Arbiter<C>>, client: &ClientRef) -> Result<(hc::Attached, StreamOpened, Option<u64>), ErrorBody> {
    let rec = core.get(&p.address).await.map_err(core_err)?;
    if rec.get("machine").is_some() || rec.get("address").and_then(Value::as_str).is_some_and(|a| a != p.address) {
        return Err(err(ErrorCode::NotFound, "no such terminal"));
    }
    let opening = match (p.want, arbiter) {
        (Want::Control, Some(a)) => a.decide_open(core, &p.address, &rec, client, p.epoch, p.resumed).await,
        _ => {
            // Who holds the terminal now (shown to the observer); an unreadable document shows nobody.
            let entry = match core.doc_get(REA_CONTROL_DOC).await {
                Ok((v, _)) if !v.is_null() => ControlDoc::parse_repairing(&v).ok().and_then(|r| r.doc.entry(&p.address).cloned()),
                _ => None,
            };
            Opening::Observe { entry }
        }
    };
    let pty = (u16_of(&rec, "cols").unwrap_or(p.cols), u16_of(&rec, "rows").unwrap_or(p.rows));
    let (control, epoch, holder, wrote) = match &opening {
        Opening::Control { epoch, wrote } => (true, Some(*epoch), Some(client.label.clone()), wrote.then_some(*epoch)),
        Opening::Observe { entry } => (false, entry.as_ref().map(|e| e.epoch), entry.as_ref().map(|e| e.holder.label.clone()), None),
    };
    // An observer never sizes the PTY: it attaches at the terminal's current size; a controller
    // with fit=keep too (nothing reflows), with fit=reflow at the browser's.
    let (cols, rows) = if control && p.fit == Fit::Reflow { (p.cols, p.rows) } else { pty };
    let opts = AttachOpts { observe: !control, resumed: p.resumed, history: p.history.min(limits::HISTORY_MAX), resize_notifications: true };
    let att = match core.attach(&p.address, cols.max(limits::COLS_MIN), rows.max(limits::ROWS_MIN), opts).await {
        Ok(a) => a,
        Err(e) => {
            if let (Some(a), Some(ep)) = (arbiter, wrote) {
                a.expire(core, &p.address, &client.client_id, ep, "attach_failed").await;
            }
            return Err(core_err(e));
        }
    };
    let resize_notifications = att.result.get("resize_notifications").and_then(Value::as_bool).unwrap_or(false);
    let opened = StreamOpened {
        mode: if control { StreamMode::Control } else { StreamMode::Observe },
        epoch,
        holder: holder.map(|label| HolderView { label }.sanitized()),
        enforced: true,
        terminal: terminal_of(&p.address, &rec, &att.result),
        resize_notifications,
    };
    Ok((att, opened, wrote))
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
    /// The Hub closed the stream, or the session ended: detach quietly (or keep, see `keep`).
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

/// How long a channel's CLOSE waits for the core link to drop before it counts as the program's
/// own exit (a stopping core drops its link within a few milliseconds of closing its channels).
const CORE_GONE_GRACE: Duration = Duration::from_millis(400);

/// True when the core link drops within [`CORE_GONE_GRACE`] of a channel's CLOSE.
async fn core_went_away<C: CoreApi>(core: &LocalCore<C>) -> bool {
    let end = tokio::time::Instant::now() + CORE_GONE_GRACE;
    loop {
        if !core.alive() {
            return true;
        }
        if tokio::time::Instant::now() >= end {
            return false;
        }
        tokio::time::sleep(Duration::from_millis(20)).await;
    }
}

async fn pump<C: CoreApi>(core: LocalCore<C>, channel: u32, stream_id: u32, rx: mpsc::UnboundedReceiver<Stream>, r: Reservation, out: OutTx, streams: Streams) {
    let Reservation { credit, mut stop, keep, swap: mut swap_rx } = r;
    let mut channel = channel;
    let mut rx = rx;
    let mut next: Option<Stream> = None;
    let end = 'run: loop {
        let item = match next.take() {
            Some(i) => Some(i),
            None => tokio::select! {
                biased;
                _ = &mut stop => break End::Stopped,
                // An in-place re-attach: the new channel first, then the old one detached (its
                // remaining output is dropped; the new one starts with history 0).
                Some(att) = swap_rx.recv() => {
                    let old = std::mem::replace(&mut channel, att.channel);
                    rx = att.stream;
                    let _ = tokio::time::timeout(Duration::from_secs(2), core.detach(old)).await;
                    continue 'run;
                }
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
                // HERDR REA M08 post-S19 (gate 21): a core that is stopping (`hc server stop`, a
                // crash, a restart) closes every channel just before its link drops. That is the
                // core lost, not the program's exit: reported as an exit, the Hub ended the
                // browser's stream (4000) and the web never re-attached to the restarted terminal.
                if !removed && core_went_away(&core).await {
                    break End::Closed(ClosedReason::Error, None);
                }
                break End::Closed(if removed { ClosedReason::Removed } else { ClosedReason::Exit }, v.get("exit_code").and_then(Value::as_i64));
            }
            Some(Stream::Lost) | None => break End::Closed(ClosedReason::Lost, None),
        }
    };
    // A re-attach that landed after the stop: its channel is detached too.
    swap_rx.close();
    while let Ok(att) = swap_rx.try_recv() {
        let _ = tokio::time::timeout(Duration::from_secs(2), core.detach(att.channel)).await;
    }
    match end {
        End::Stopped => {
            // Closed by the Hub, by `view` off or by the session end (audited there); or the
            // link's writer stopped (the session is ending).
            streams.ended(stream_id, "session_end");
            let kept = keep.lock().unwrap_or_else(|e| e.into_inner()).take();
            match (kept, &streams.gate) {
                // The holder's browser left while it holds the lease: the arbiter keeps sizing
                // the PTY with this channel (spike obs-1).
                (Some(k), Some(g)) => g.keep(Kept { address: k.address, client: k.client, session: k.session, epoch: k.epoch, channel, rx, lost_at: k.lost_at }),
                // Bounded: a core that does not answer cannot hold this task.
                _ => {
                    let _ = tokio::time::timeout(Duration::from_secs(2), core.detach(channel)).await;
                }
            }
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
        let (swap, _) = mpsc::unbounded_channel();
        Handle {
            credit,
            stop,
            keep: Arc::default(),
            swap,
            mode: StreamMode::Observe,
            epoch: None,
            switching: false,
            lost_at: None,
            counted: false,
            channel: Some(100),
            opened: true,
            client: ("cl_00000000000000000000000001".into(), "Firefox".into()),
            session: "0011aabb".into(),
            address: "t1".into(),
            fit: Fit::Keep,
            client_size: (80, 24),
            told: (None, None),
            order: 0,
        }
    }

    fn cref(id: &str, label: &str) -> ClientRef {
        ClientRef { client_id: id.into(), session: "0011aabb".into(), device_id: None, label: label.into() }
    }

    fn observed() -> StreamOpened {
        StreamOpened { mode: StreamMode::Observe, epoch: None, holder: None, enforced: true, terminal: terminal_of("t1", &serde_json::json!({}), &Value::Null), resize_notifications: true }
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
        let mut r = s.reserve(&params(9), &cref("cl_00000000000000000000000001", "Firefox")).unwrap();
        assert_eq!(s.reserve(&params(9), &cref("cl_x", "x")).err().map(|e| e.code), Some(ErrorCode::Invalid), "one id once");
        assert_eq!(s.close_all(Some(ClosedReason::Policy), Some(&tx)), 1, "view off sees the reservation");
        assert!(r.stop.try_recv().is_ok(), "its pump would stop at once");
        assert!(matches!(rx.try_recv(), Ok(Out::Text(_))), "the Hub is told");
        assert!(!s.opened(9, 100, &observed()), "the attach finds it closed and detaches");
        for id in 0..limits::CONNECTOR_MAX_STREAMS {
            s.reserve(&params(100 + id), &cref("cl_x", "x")).unwrap();
        }
        assert_eq!(s.reserve(&params(1), &cref("cl_x", "x")).err().map(|e| e.code), Some(ErrorCode::Busy), "33rd");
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
        let s = Streams::new(audit.clone(), None);
        let cl = "cl_00000000000000000000000001";
        let _r1 = s.reserve(&params(1), &cref(cl, "Firefox")).unwrap();
        assert!(s.opened(1, 100, &observed()));
        assert!(s.close(1));
        let _r2 = s.reserve(&params(2), &cref(cl, "Firefox")).unwrap();
        assert!(s.opened(2, 100, &observed()));
        s.ended(2, "exit");
        let _r3 = s.reserve(&params(3), &cref(cl, "Firefox")).unwrap();
        assert!(s.opened(3, 100, &observed()));
        let _r4 = s.reserve(&params(4), &cref(cl, "Firefox")).unwrap();
        s.close_all(Some(ClosedReason::Policy), None);
        let lines = audit.tail(100);
        let kinds: Vec<(String, String)> = lines.iter().map(|l| (l["kind"].as_str().unwrap().to_owned(), l["result"].as_str().unwrap().to_owned())).collect();
        let want = [("stream_opened", "observe"), ("stream_closed", "hub_close"), ("stream_opened", "observe"), ("stream_closed", "exit"), ("stream_opened", "observe"), ("stream_closed", "policy")];
        assert_eq!(kinds, want.iter().map(|(k, r)| (k.to_string(), r.to_string())).collect::<Vec<_>>(), "stream 4 never attached: no line");
        assert!(lines.iter().all(|l| l["client_id"] == cl && l["address"] == "t1" && l["client_label"] == "Firefox"));
        std::fs::remove_dir_all(&home.app_home).unwrap();
    }

    struct FixedGate(Mutex<Arc<View>>);

    impl Gate for FixedGate {
        fn view(&self) -> Arc<View> {
            self.0.lock().unwrap().clone()
        }
        fn attached(&self, _: &str, _: &str, _: &str, _: u64) {}
        fn detached(&self, _: &str, _: &str, _: &str) {}
        fn keep(&self, _: Kept) {}
    }

    fn held_by(client: &str, epoch: u64) -> View {
        let mut doc = ControlDoc { epoch, ..ControlDoc::default() };
        doc.terminals.insert("t1".into(), rea_protocol::lease::Entry { holder: rea_protocol::lease::Holder::remote(client, "0011aabb", None, "Firefox"), epoch, since_ms: 1 });
        View { doc, known: true, ..View::default() }
    }

    fn attached_on(channel: u32) -> hc::Attached {
        let (_tx, rx) = mpsc::unbounded_channel();
        hc::Attached { channel, stream: rx, result: Value::Null }
    }

    /// Review S10: a promotion whose lease moved during its attach, or whose holder already has
    /// another control stream in this session, is not installed (the stream stays an observer),
    /// and a stream that opens as the controller demotes its twin in place.
    #[test]
    fn a_stale_or_twin_promotion_is_not_installed() {
        let cl = "cl_00000000000000000000000001";
        let gate = Arc::new(FixedGate(Mutex::new(Arc::new(held_by(cl, 7)))));
        let s = Streams { gate: Some(gate.clone() as Arc<dyn Gate>), ..Streams::default() };
        let mut h = handle(Arc::new(Semaphore::new(1)), None);
        let (swap_tx, _swap_rx) = mpsc::unbounded_channel();
        h.swap = swap_tx;
        h.switching = true;
        s.lock().insert(1, h);
        // The lease moved to epoch 8 (another take) while the attach ran: not installed.
        *gate.0.lock().unwrap() = Arc::new(held_by(cl, 8));
        assert!(s.install_promoted(1, 7, attached_on(200)).is_err(), "stale epoch");
        assert!(s.promoted(1, None).is_none());
        assert_eq!(s.lock()[&1].mode, StreamMode::Observe);
        // Current again, but a twin control stream of the same key exists: not installed.
        let mut twin = handle(Arc::new(Semaphore::new(1)), None);
        twin.mode = StreamMode::Control;
        twin.epoch = Some(8);
        s.lock().insert(2, twin);
        s.lock().get_mut(&1).unwrap().switching = true;
        assert!(s.install_promoted(1, 8, attached_on(201)).is_err(), "a twin holds");
        s.promoted(1, None);
        // No twin: installed (the pump would take the channel) and granted.
        s.lock().remove(&2);
        s.lock().get_mut(&1).unwrap().switching = true;
        assert!(s.install_promoted(1, 8, attached_on(202)).is_ok());
        assert_eq!(s.promoted(1, Some(8)).map(|m| (m.mode, m.reason)), Some((StreamMode::Control, ModeReason::Granted)));
        assert!(s.accepts_input(1));
        // A second socket of the same client opens as the controller: the first is demoted in place.
        let mut second = handle(Arc::new(Semaphore::new(1)), None);
        second.mode = StreamMode::Control;
        second.epoch = Some(8);
        s.lock().insert(3, second);
        let (tx, mut rx) = mpsc::unbounded_channel();
        s.demote_twins(3, Some(&OutTx::for_tests(tx)));
        assert!(!s.accepts_input(1) && s.accepts_input(3), "only one controller");
        assert_eq!(s.modes(), (1, 1));
        let Ok(Out::Text(t)) = rx.try_recv() else { panic!("stream.mode expected") };
        assert_eq!(serde_json::from_str::<Value>(&t).unwrap()["stream_id"], 1);
    }

    /// S11: an answer goes only to the asking client's own control stream on that terminal,
    /// opened at the epoch it names, while that epoch is the current entry.
    #[test]
    fn an_answer_channel_is_the_holders_own_control_stream() {
        let cl = "cl_00000000000000000000000001";
        let gate = Arc::new(FixedGate(Mutex::new(Arc::new(held_by(cl, 7)))));
        let s = Streams { gate: Some(gate.clone() as Arc<dyn Gate>), ..Streams::default() };
        let mut h = handle(Arc::new(Semaphore::new(1)), None);
        h.mode = StreamMode::Control;
        h.epoch = Some(7);
        s.lock().insert(1, h);
        assert_eq!(s.answer_channel(1, cl, "0011aabb", "t1", 7), Some(100));
        assert_eq!(s.answer_channel(2, cl, "0011aabb", "t1", 7), None, "no such stream");
        assert_eq!(s.answer_channel(1, "cl_00000000000000000000000002", "0011aabb", "t1", 7), None, "another client");
        assert_eq!(s.answer_channel(1, cl, "ffffffff", "t1", 7), None, "another Hub session");
        assert_eq!(s.answer_channel(1, cl, "0011aabb", "t2", 7), None, "another terminal");
        assert_eq!(s.answer_channel(1, cl, "0011aabb", "t1", 6), None, "a stale epoch");
        // The lease moved on (a take by someone else): not the holder any more.
        *gate.0.lock().unwrap() = Arc::new(held_by("cl_00000000000000000000000002", 8));
        assert_eq!(s.answer_channel(1, cl, "0011aabb", "t1", 7), None);
        // Back to this client's epoch, but the stream only observes.
        *gate.0.lock().unwrap() = Arc::new(held_by(cl, 7));
        s.lock().get_mut(&1).unwrap().mode = StreamMode::Observe;
        assert_eq!(s.answer_channel(1, cl, "0011aabb", "t1", 7), None, "an observer never answers");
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
