//! The controller-lease arbiter of this desktop's core (contract controller_lease, M08 slice S10;
//! docs/SESSION-CONTINUITY.md "Controller leases").
//!
//! The connector is the only remote writer of its core's `rea.control` (the desktop's one write is
//! "Take control", which removes an entry). Every write is CAS (`doc.get`, decide on the fresh
//! value, `doc.set {version}`, at most 5 tries) and goes through the crate's transitions
//! ([`rea_protocol::lease`]); this arbiter's own writes are serialized. It writes only on a grant
//! (the auto rule of `stream.open`), a take (`lease.take`), a release (`lease.release`), an expiry
//! and a graceful stop (`link::clear_leases`): never periodic renewals.
//!
//! - The auto rule ([`lease::auto_decide`] with [`CoreKind::Desktop`]): a terminal with no entry is
//!   granted without a take only when the desktop does not show it (no tree pane of
//!   `herdr-app`), or this client started it less than 60 s ago (`rea.by`); an entry of the same
//!   client and Hub session is kept with no write only on a resume with its current epoch, or when
//!   the stream opens with the epoch a `lease.take` just gave it.
//! - What the arbiter knows of the document is published as a [`View`] (a watch channel): every
//!   session's streams reconcile with it (in-place promotion and demotion, holder changes) and
//!   gate input and resize on it at once. A `rea.control` doc event re-reads the document (one read
//!   at a time, one more if events arrived meanwhile); a View never goes back to an older document
//!   version, except after the core reconnected.
//! - Expiry: an entry whose holder has had no open control stream for 30 s is removed
//!   ([`ExpiryTracker`]); every entry found when the arbiter starts gets the same 30 s. A ticker
//!   runs it every second, also while the Hub link is down (the arbiter lives as long as the
//!   daemon, not one session).
//! - Spike obs-1 (the PTY returns to the headless size when its last non-observe viewer leaves): a
//!   channel that loses control is switched to observe, or detached, only once someone else sizes
//!   the PTY: at once when the new holder's control channel is attached here ([`View::claims`]),
//!   else after [`CLAIM_WAIT_MS`] (a holder with no stream yet) or [`HANDBACK_MS`] (control back to
//!   the desktop, which re-attaches within its 500 ms drain tick). Input and resize of that
//!   channel are refused from the moment it lost control. When the holder's browser leaves while it
//!   still holds the lease (a reload, a network blip, the Hub link dropping), its core channel is
//!   kept attached ([`Gate::keep`]: output read and credited, no input) until the holder comes back
//!   (its new channel attaches first), the lease moves on, or it expires: the program never reflows
//!   to the headless size and back for a page reload.

use crate::audit::{Audit, Line};
use crate::core_link::{CoreApi, LocalCore};
use crate::link::{CoreSlot, current};
use rea_protocol::hc::Stream;
use rea_protocol::lease::{self, AutoDecision, AutoInput, ControlDoc, CoreKind, Entry, ExpiryTracker, Holder};
use rea_protocol::wire_connector::{ClientRef, ErrorBody, ErrorCode, ModeReason};
use rea_protocol::{CasError, CasStep, HERDR_APP_DOC, REA_CONTROL_DOC, cas_update, herdr_app, labels, limits, sanitize};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};

/// A channel that lost control to the local desktop keeps sizing the PTY this long (the desktop
/// re-attaches without observe within one 500 ms drain tick plus a `doc.get`).
pub const HANDBACK_MS: u64 = 1500;
/// A channel that lost control to a remote holder with no control channel here yet keeps sizing
/// the PTY this long (as the Hub's book announces a take no stream claimed after 2 s).
pub const CLAIM_WAIT_MS: u64 = 2000;
/// The arbiter's ticker (expiry is checked every second).
pub const TICK_MS: u64 = 250;

/// The newest control channel attached here for an address.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Claim {
    pub epoch: u64,
    pub at: Instant,
}

/// What the arbiter knows of `rea.control` now: what streams gate input and resize on, and
/// reconcile their mode with.
#[derive(Clone, Debug, Default)]
pub struct View {
    pub doc: ControlDoc,
    /// The core's document version `doc` was read or written at (0: none yet).
    pub version: u64,
    /// The document was read at least once.
    pub known: bool,
    /// Bumped by every publish (claims included).
    pub seq: u64,
    /// Why this arbiter removed or replaced an entry: address → (the epoch it removed, why). An
    /// entry gone with no reason here was removed by the desktop ("Take control").
    pub reasons: BTreeMap<String, (u64, ModeReason)>,
    pub claims: BTreeMap<String, Claim>,
    /// Capability `control` is off here (review S10): no entry counts, whatever the document still
    /// says, so input and resize are refused at once and every control stream is demoted, while
    /// the arbiter clears the document (retried until it lands).
    pub disabled: bool,
}

impl View {
    /// (client, Hub session, epoch) holds `address` now.
    pub fn current(&self, address: &str, client: &str, session: &str, epoch: u64) -> bool {
        !self.disabled
            && self.doc.entry(address).is_some_and(|e| e.holder.same_client(client, session) && e.epoch == epoch)
    }

    /// Why a stream that held `address` at `epoch` lost it.
    pub fn reason_lost(&self, address: &str, epoch: Option<u64>) -> ModeReason {
        if self.disabled {
            return ModeReason::Released;
        }
        if self.doc.entry(address).is_some() {
            return ModeReason::Taken;
        }
        match self.reasons.get(address) {
            Some((e, r)) if Some(*e) == epoch => *r,
            _ => ModeReason::LocalTake,
        }
    }

    /// Whether a channel that lost control of `address` at `lost_at` may stop sizing the PTY now
    /// (spike obs-1): the new remote holder's control channel is attached here, or the wait passed.
    pub fn may_let_go(&self, address: &str, lost_at: Instant, now: Instant) -> bool {
        // Control off: the entry (and its holder's own claim) may still be in the document until
        // the clear lands; the PTY goes back to the desktop.
        if self.disabled {
            return now >= lost_at + Duration::from_millis(HANDBACK_MS);
        }
        match self.doc.entry(address) {
            Some(e) => self.claims.get(address).is_some_and(|c| c.epoch == e.epoch) || now >= lost_at + Duration::from_millis(CLAIM_WAIT_MS),
            None => now >= lost_at + Duration::from_millis(HANDBACK_MS),
        }
    }
}

/// What [`Arbiter::decide_open`] decided for a `stream.open` with `want:'control'`.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Opening {
    /// Attach as the controller with this epoch; `wrote`: this open granted it (undone if the
    /// attach fails).
    Control { epoch: u64, wrote: bool },
    /// Attach with observe:true; the current entry (None: the desktop controls, or unknown).
    Observe { entry: Option<Entry> },
}

/// What the streams of a session need from the arbiter (object-safe, so `Streams` stays
/// independent of the core type).
pub trait Gate: Send + Sync {
    fn view(&self) -> Arc<View>;
    /// A control channel of (client, session) attached on `address` at `epoch`.
    fn attached(&self, address: &str, client: &str, session: &str, epoch: u64);
    /// That control stream ended or was demoted (its 30 s expiry clock starts when it was the last).
    fn detached(&self, address: &str, client: &str, session: &str);
    /// The holder's stream left while it still holds the lease: keep its core channel attached
    /// (read and credited, never written to) until someone else sizes the PTY.
    fn keep(&self, k: Kept);
}

/// A holder's core channel kept after its stream left.
pub struct Kept {
    pub address: String,
    pub client: String,
    pub session: String,
    pub epoch: u64,
    pub channel: u32,
    pub rx: mpsc::UnboundedReceiver<Stream>,
    /// The stream had already lost control at this instant (its channel still sized the PTY
    /// while the new controller attached): released by [`View::may_let_go`] from then.
    pub lost_at: Option<Instant>,
}

struct Keeper {
    address: String,
    client: String,
    session: String,
    epoch: u64,
    channel: u32,
    since: Instant,
    lost_at: Option<Instant>,
    alive: Arc<AtomicBool>,
    task: tokio::task::JoinHandle<()>,
}

struct St {
    tracker: ExpiryTracker,
    keepers: Vec<Keeper>,
    reading: bool,
    again: bool,
    /// A forced read was asked for while another read ran (the core reconnected).
    again_force: bool,
    last_expiry: Instant,
    last_read: Instant,
    /// Capability `control` went off: the document is cleared, retried until it lands.
    clear_pending: bool,
    last_clear: Option<Instant>,
}

/// The arbiter of this connector's core (one per daemon).
pub struct Arbiter<C: CoreApi> {
    slot: CoreSlot<C>,
    audit: Arc<Audit>,
    tx: watch::Sender<Arc<View>>,
    /// Serializes this arbiter's writes (and their decisions).
    ops: tokio::sync::Mutex<()>,
    st: Mutex<St>,
    /// A session reached the Hub at least once: before that the arbiter never touches the core
    /// (a connector that never got online makes no core call at all).
    online: AtomicBool,
}

fn now_ms() -> u64 {
    crate::paths::now_ms()
}

fn err(code: ErrorCode, m: impl Into<String>) -> ErrorBody {
    ErrorBody::new(code, m)
}

fn lease_err(e: CasError<lease::LeaseError>) -> ErrorBody {
    match e {
        CasError::Refused(lease::LeaseError::NotHolder) => err(ErrorCode::NotHolder, "only the holder releases"),
        CasError::Refused(lease::LeaseError::Held) => err(ErrorCode::NotHolder, "another client holds it"),
        CasError::Refused(lease::LeaseError::Full) => err(ErrorCode::TooLarge, "rea.control is full"),
        CasError::Refused(e) => err(ErrorCode::Invalid, sanitize::msg(&e.to_string())),
        CasError::Exhausted(_) => err(ErrorCode::ConflictExhausted, "rea.control kept changing; nothing was written"),
        CasError::Store(rea_protocol::StoreError::Unavailable(_)) => err(ErrorCode::CoreUnavailable, "the local core is unavailable"),
        CasError::Store(e) => err(ErrorCode::Internal, sanitize::msg(&format!("{e:?}"))),
    }
}

fn core_err(e: anyhow::Error) -> ErrorBody {
    if e.downcast_ref::<rea_protocol::hc::Unavailable>().is_some() {
        return err(ErrorCode::CoreUnavailable, "the local core is unavailable");
    }
    match rea_protocol::hc::error_kind(&e) {
        Some("not_found") => err(ErrorCode::NotFound, "no such terminal"),
        _ => err(ErrorCode::Internal, sanitize::msg(&format!("{e:#}"))),
    }
}

/// The holder written for a remote client.
pub fn holder_of(client: &ClientRef) -> Holder {
    Holder::remote(&client.client_id, &client.session, client.device_id.as_deref(), &client.label)
}

/// The live terminals of this core (for pruning); None when the list fails (nothing pruned).
async fn live_set<C: CoreApi>(core: &LocalCore<C>) -> Option<BTreeSet<String>> {
    let list = core.list(None).await.ok()?;
    Some(list.iter().filter_map(|t| t.get("address").and_then(Value::as_str).map(str::to_owned)).collect())
}

impl<C: CoreApi> Arbiter<C> {
    /// A new arbiter: every entry it finds gets the 30 s grace from now.
    pub fn new(slot: CoreSlot<C>, audit: Arc<Audit>) -> Arc<Arbiter<C>> {
        let now = Instant::now();
        let (tx, _) = watch::channel(Arc::new(View::default()));
        Arc::new(Arbiter {
            slot,
            audit,
            tx,
            ops: tokio::sync::Mutex::new(()),
            st: Mutex::new(St {
                tracker: ExpiryTracker::new(now_ms()),
                keepers: Vec::new(),
                reading: false,
                again: false,
                again_force: false,
                last_expiry: now,
                last_read: now,
                clear_pending: false,
                last_clear: None,
            }),
            online: AtomicBool::new(false),
        })
    }

    /// A session is online (hello.ack): from now on the arbiter reads, expires and clears.
    pub fn went_online(&self) {
        self.online.store(true, Ordering::Relaxed);
    }

    /// Capability `control` in force now (the session calls it at start and on every policy
    /// change, synchronously, before anything else of that change). Off: the View is disabled at
    /// once (input refused, streams demoted, no grant or take) and the document is cleared by the
    /// ticker until it lands; on again: entries count again.
    pub fn set_control(&self, allowed: bool) {
        let changed = self.tx.send_if_modified(|v| {
            if v.disabled != allowed {
                return false;
            }
            let mut n = (**v).clone();
            n.disabled = !allowed;
            n.seq += 1;
            *v = Arc::new(n);
            true
        });
        let mut s = self.st();
        if !allowed && changed {
            s.clear_pending = true;
            s.last_clear = None;
        } else if allowed {
            s.clear_pending = false;
        }
    }

    pub fn subscribe(&self) -> watch::Receiver<Arc<View>> {
        self.tx.subscribe()
    }

    fn st(&self) -> std::sync::MutexGuard<'_, St> {
        self.st.lock().unwrap_or_else(|e| e.into_inner())
    }

    /// Publishes a document read or written at `version` (refused when older than the one
    /// shown, unless `force`: the core reconnected and its versions start again).
    fn publish_doc(&self, doc: ControlDoc, version: u64, reasons: &[(String, u64, ModeReason)], force: bool) {
        self.tx.send_if_modified(|v| {
            if !force && v.known && version < v.version {
                return false;
            }
            let mut n = (**v).clone();
            n.doc = doc;
            n.version = version;
            n.known = true;
            n.seq += 1;
            for (a, e, r) in reasons {
                n.reasons.insert(a.clone(), (*e, *r));
            }
            // Reasons of addresses with an entry again are stale.
            let doc = &n.doc;
            n.reasons.retain(|a, _| doc.entry(a).is_none());
            *v = Arc::new(n);
            true
        });
    }

    /// Reads `rea.control` (repaired when this build can read it).
    async fn read(core: &LocalCore<C>) -> Result<(ControlDoc, u64), ErrorBody> {
        let (v, version) = core.doc_get(REA_CONTROL_DOC).await.map_err(core_err)?;
        let r = ControlDoc::parse_repairing(&v).map_err(|e| err(ErrorCode::Invalid, sanitize::msg(&e.to_string())))?;
        Ok((r.doc, version))
    }

    /// A `rea.control` doc event (or a core reconnect, `force`): read it again. One read at a time;
    /// events during a read cause one more.
    pub async fn refresh(&self, force: bool) {
        let mut force = force;
        {
            let mut s = self.st();
            if s.reading {
                s.again = true;
                s.again_force |= force;
                return;
            }
            s.reading = true;
        }
        loop {
            if let Some(core) = current(&self.slot) {
                // A forced read skips the "never older" check, so it must not interleave with a
                // write (review S10: a take publishing N+1 between this read of N and its publish
                // would be undone): it holds the writers' lock for its read and publish.
                let _g = if force { Some(self.ops.lock().await) } else { None };
                if let Ok((doc, version)) = Self::read(&core).await {
                    self.publish_doc(doc, version, &[], force);
                }
            }
            let mut s = self.st();
            s.last_read = Instant::now();
            if s.again {
                s.again = false;
                force = std::mem::take(&mut s.again_force);
                continue;
            }
            s.reading = false;
            break;
        }
    }

    /// One CAS transition of `rea.control`; `decide` sees the fresh (repaired) document and
    /// returns the next document (None: nothing to write) and its result. Publishes what it wrote.
    async fn write<T, F>(&self, core: &LocalCore<C>, mut decide: F, reasons: impl FnOnce(&T) -> Vec<(String, u64, ModeReason)>) -> Result<T, ErrorBody>
    where
        F: FnMut(&ControlDoc) -> Result<(Option<ControlDoc>, T), lease::LeaseError>,
    {
        let mut store = core.doc(REA_CONTROL_DOC);
        let mut wrote: Option<ControlDoc> = None;
        let mut seen: Option<ControlDoc> = None;
        let r = cas_update(&mut store, limits::LEASE_CAS_ATTEMPTS, |v: &Value, _| {
            let rep = ControlDoc::parse_repairing(v)?;
            let (next, t) = decide(&rep.doc)?;
            seen = Some(rep.doc.clone());
            Ok(match next {
                Some(n) => {
                    wrote = Some(n.clone());
                    CasStep::Write(n.to_value(), t)
                }
                // A repaired document is healed by the next write even when nothing changes.
                None if rep.needs_write() => {
                    wrote = Some(rep.doc.clone());
                    CasStep::Write(rep.doc.to_value(), t)
                }
                None => {
                    wrote = None;
                    CasStep::Done(t)
                }
            })
        })
        .await;
        let (version, t) = r.map_err(lease_err)?;
        let reasons = reasons(&t);
        if let Some(doc) = wrote.or(seen) {
            self.publish_doc(doc, version, &reasons, false);
        }
        Ok(t)
    }

    /// `stream.open` with `want:'control'` (the gate already checked capability `control`).
    pub async fn decide_open(&self, core: &LocalCore<C>, address: &str, rec: &Value, client: &ClientRef, epoch: Option<u64>, resumed: bool) -> Opening {
        let _g = self.ops.lock().await;
        let (doc, version) = match Self::read(core).await {
            Ok(x) => x,
            // Unreadable: watch (fail closed), holder unknown.
            Err(_) => return Opening::Observe { entry: None },
        };
        self.publish_doc(doc.clone(), version, &[], false);
        // Capability `control` went off while this open waited: it watches.
        if self.view().disabled {
            return Opening::Observe { entry: doc.entry(address).cloned() };
        }
        // The epoch a lease.take just gave this client (mode=take), or a resume of it.
        if let Some(e) = epoch
            && let Some(entry) = doc.entry(address)
            && entry.holder.same_client(&client.client_id, &client.session)
            && entry.epoch == e
        {
            return Opening::Control { epoch: e, wrote: false };
        }
        let in_layout = match core.doc_get(HERDR_APP_DOC).await {
            Ok((v, _)) => herdr_app::is_placed(&v, address),
            // Unknown: the desktop may show it (fail closed: no silent grant).
            Err(_) => true,
        };
        let labels = labels::from_record(rec);
        let rea_by = labels.get(labels::REA_BY).cloned();
        let created_ms = rec.get("created_ms").and_then(Value::as_u64);
        let input = AutoInput {
            core: CoreKind::Desktop,
            in_layout,
            rea_by: rea_by.as_deref(),
            client: &client.client_id,
            session: &client.session,
            resume_epoch: if resumed { epoch } else { None },
            created_ms,
            now_ms: now_ms(),
        };
        match lease::auto_decide(&doc, address, &input) {
            AutoDecision::Keep { epoch } => Opening::Control { epoch, wrote: false },
            AutoDecision::Observe { .. } => Opening::Observe { entry: doc.entry(address).cloned() },
            AutoDecision::Grant => {
                let live = live_set(core).await;
                let holder = holder_of(client);
                let r = self
                    .write(
                        core,
                        |d| {
                            let now = now_ms();
                            let input = AutoInput { now_ms: now, ..input };
                            match lease::auto_decide(d, address, &input) {
                                AutoDecision::Grant => {
                                    let g = lease::grant(d, address, holder.clone(), now, |a| live.as_ref().is_none_or(|l| l.contains(a)))?;
                                    Ok((Some(g.doc), Ok(g.epoch)))
                                }
                                AutoDecision::Keep { epoch } => Ok((None, Ok(epoch))),
                                AutoDecision::Observe { .. } => Ok((None, Err(d.entry(address).cloned()))),
                            }
                        },
                        |_| Vec::new(),
                    )
                    .await;
                match r {
                    Ok(Ok(epoch)) => {
                        self.audit.write(&Line::new("lease_taken", "ok").client(None, &client.client_id, &client.label).address(address).detail("auto"));
                        Opening::Control { epoch, wrote: true }
                    }
                    Ok(Err(entry)) => Opening::Observe { entry },
                    Err(_) => Opening::Observe { entry: None },
                }
            }
        }
    }

    /// `lease.take`: writes `{holder, epoch:new}` (always a new epoch). The previous holder (a
    /// remote stream here, or the local desktop when it sees the doc event) is demoted in place.
    pub async fn take(&self, core: &LocalCore<C>, address: &str, client: &ClientRef, op_id: Option<&str>) -> Result<u64, ErrorBody> {
        let _g = self.ops.lock().await;
        if self.view().disabled {
            return Err(err(ErrorCode::CapabilityDisabled, "control is turned off on this machine"));
        }
        let rec = core.get(address).await.map_err(core_err)?;
        if rec.get("machine").is_some() || rec.get("address").and_then(Value::as_str).is_some_and(|a| a != address) {
            return Err(err(ErrorCode::NotFound, "no such terminal"));
        }
        let live = live_set(core).await;
        let holder = holder_of(client);
        let (epoch, previous) = self
            .write(
                core,
                |d| {
                    let g = lease::take(d, address, holder.clone(), now_ms(), |a| live.as_ref().is_none_or(|l| l.contains(a)))?;
                    Ok((Some(g.doc), (g.epoch, g.previous)))
                },
                |(_, prev): &(u64, Option<Entry>)| prev.iter().map(|p| (address.to_owned(), p.epoch, ModeReason::Taken)).collect(),
            )
            .await?;
        let from = previous.as_ref().map(|p| p.holder.label.clone()).unwrap_or_else(|| "this desktop".into());
        self.audit.write(&Line::new("lease_taken", "ok").client(op_id, &client.client_id, &client.label).address(address).detail(format!("from {from}")));
        Ok(epoch)
    }

    /// `lease.release` by the holder (client, Hub session and epoch).
    pub async fn release(&self, core: &LocalCore<C>, address: &str, client: &ClientRef, epoch: u64) -> Result<(), ErrorBody> {
        let _g = self.ops.lock().await;
        let removed = self
            .write(
                core,
                |d| {
                    let next = lease::release_by(d, address, &client.client_id, &client.session, epoch)?;
                    let had = next.is_some();
                    Ok((next, had))
                },
                |had: &bool| if *had { vec![(address.to_owned(), epoch, ModeReason::Released)] } else { Vec::new() },
            )
            .await?;
        if removed {
            self.audit.write(&Line::new("lease_released", "ok").client(None, &client.client_id, &client.label).address(address));
        }
        Ok(())
    }

    /// Removes (address, client, epoch) if it is still the entry: an expiry, or a grant whose
    /// attach failed.
    pub async fn expire(&self, core: &LocalCore<C>, address: &str, client: &str, epoch: u64, why: &str) -> bool {
        let _g = self.ops.lock().await;
        let r = self
            .write(
                core,
                |d| {
                    let next = lease::expire(d, address, client, epoch);
                    let done = next.is_some();
                    Ok((next, done))
                },
                |done: &bool| {
                    if *done { vec![(address.to_owned(), epoch, ModeReason::Expired)] } else { Vec::new() }
                },
            )
            .await;
        let done = matches!(r, Ok(true));
        if done {
            self.audit.write(&Line::new("lease_expired", why).address(address).detail(epoch.to_string()));
        }
        done
    }

    /// Capability `control` turned off: every remote entry is removed (one write). Err: nothing
    /// was written (no core, CAS exhausted, a store error); the ticker tries again.
    pub async fn clear(&self, why: &str) -> Result<usize, ()> {
        let Some(core) = current(&self.slot) else { return Err(()) };
        let _g = self.ops.lock().await;
        let r = self
            .write(
                &core,
                |d| {
                    let removed: Vec<(String, u64)> = d.terminals.iter().map(|(a, e)| (a.clone(), e.epoch)).collect();
                    Ok((lease::clear_all(d), removed))
                },
                |removed: &Vec<(String, u64)>| removed.iter().map(|(a, e)| (a.clone(), *e, ModeReason::Released)).collect(),
            )
            .await;
        let n = r.map(|v| v.len()).map_err(|_| ())?;
        if n > 0 {
            self.audit.write(&Line::new("lease_cleared", why).detail(n.to_string()));
        }
        Ok(n)
    }

    /// The pending clear of capability `control` off (every tick, at most once a second, until
    /// it lands and no entry is left).
    pub async fn clear_if_pending(&self, now: Instant) {
        let view = self.view();
        let due = {
            let mut s = self.st();
            let wanted = view.disabled && (s.clear_pending || (view.known && !view.doc.terminals.is_empty()));
            if !wanted || s.last_clear.is_some_and(|t| now.duration_since(t) < Duration::from_secs(1)) {
                false
            } else {
                s.last_clear = Some(now);
                true
            }
        };
        if !due {
            return;
        }
        if self.clear("control_off").await.is_ok() {
            let mut s = self.st();
            // Still off (it was not turned on meanwhile): done until an entry shows up again.
            if self.view().disabled {
                s.clear_pending = false;
            }
        }
    }

    /// The ticker: expiry (every second), kept channels, and a read while the document is unknown.
    pub async fn tick(&self) {
        if !self.online.load(Ordering::Relaxed) {
            return;
        }
        let now = Instant::now();
        let view = self.view();
        let (expire_due, read_due) = {
            let s = self.st();
            (now.duration_since(s.last_expiry) >= Duration::from_secs(1), !view.known && now.duration_since(s.last_read) >= Duration::from_secs(2))
        };
        if read_due {
            self.refresh(false).await;
        }
        self.clear_if_pending(now).await;
        if expire_due && view.known {
            let due = {
                let mut s = self.st();
                s.last_expiry = now;
                s.tracker.prune(&view.doc);
                s.tracker.due(&view.doc, now_ms())
            };
            if let Some(core) = current(&self.slot) {
                for e in due {
                    self.expire(&core, &e.address, &e.client, e.epoch, "no_stream_30s").await;
                }
            }
        }
        self.release_keepers(Instant::now()).await;
    }

    /// Detaches kept channels whose holder came back (its new channel attached), whose lease
    /// moved on (once someone else sizes the PTY), or whose channel ended.
    async fn release_keepers(&self, now: Instant) {
        let view = self.view();
        let gone: Vec<Keeper> = {
            let mut s = self.st();
            let mut keep = Vec::new();
            let mut gone = Vec::new();
            for mut k in std::mem::take(&mut s.keepers) {
                let release = if !k.alive.load(Ordering::Relaxed) {
                    true
                } else if k.lost_at.is_none() && view.current(&k.address, &k.client, &k.session, k.epoch) {
                    k.lost_at = None;
                    view.claims.get(&k.address).is_some_and(|c| c.epoch == k.epoch && c.at > k.since)
                } else {
                    let lost = *k.lost_at.get_or_insert(now);
                    view.may_let_go(&k.address, lost, now)
                };
                if release { gone.push(k) } else { keep.push(k) }
            }
            s.keepers = keep;
            gone
        };
        if gone.is_empty() {
            return;
        }
        let core = current(&self.slot);
        for k in gone {
            k.task.abort();
            if let (Some(core), true) = (&core, k.alive.load(Ordering::Relaxed)) {
                let _ = tokio::time::timeout(Duration::from_secs(2), core.detach(k.channel)).await;
            }
        }
    }

    /// Kept channels now (tests, status).
    pub fn kept(&self) -> usize {
        self.st().keepers.len()
    }

    /// Daemon end: every kept channel is detached.
    pub async fn shutdown(&self) {
        let all: Vec<Keeper> = std::mem::take(&mut self.st().keepers);
        let core = current(&self.slot);
        for k in all {
            k.task.abort();
            if let Some(core) = &core {
                let _ = tokio::time::timeout(Duration::from_millis(500), core.detach(k.channel)).await;
            }
        }
    }
}

impl<C: CoreApi> Gate for Arbiter<C> {
    fn view(&self) -> Arc<View> {
        self.tx.borrow().clone()
    }

    fn attached(&self, address: &str, client: &str, session: &str, epoch: u64) {
        self.st().tracker.stream_opened_by(address, client, session);
        let at = Instant::now();
        self.tx.send_modify(|v| {
            let mut n = (**v).clone();
            n.seq += 1;
            n.claims.insert(address.to_owned(), Claim { epoch, at });
            *v = Arc::new(n);
        });
    }

    fn detached(&self, address: &str, client: &str, session: &str) {
        self.st().tracker.stream_closed_by(address, client, session, now_ms());
    }

    fn keep(&self, k: Kept) {
        let Some(core) = current(&self.slot) else { return };
        let alive = Arc::new(AtomicBool::new(true));
        let (channel, mut rx) = (k.channel, k.rx);
        let flag = alive.clone();
        let drain_core = core.clone();
        // Output is read and credited (the core never waits on a kept channel); nothing is ever
        // written to it.
        let task = tokio::spawn(async move {
            while let Some(item) = rx.recv().await {
                match item {
                    Stream::Data(b) => drain_core.credit(channel, b.len()).await,
                    Stream::Resize { .. } => {}
                    Stream::Closed(_) | Stream::Lost => break,
                }
            }
            flag.store(false, Ordering::Relaxed);
        });
        let kind = if k.lost_at.is_some() { "handback" } else { "ok" };
        self.audit.write(&Line::new("lease_kept", kind).address(&k.address).detail(k.epoch.to_string()));
        self.st().keepers.push(Keeper { address: k.address, client: k.client, session: k.session, epoch: k.epoch, channel, since: Instant::now(), lost_at: k.lost_at, alive, task });
    }
}

/// The ticker task (one per daemon), until `stop` turns true.
pub async fn run_ticker<C: CoreApi>(arbiter: Arc<Arbiter<C>>, mut stop: watch::Receiver<bool>) {
    let mut tick = tokio::time::interval(Duration::from_millis(TICK_MS));
    tick.set_missed_tick_behavior(tokio::time::MissedTickBehavior::Delay);
    loop {
        tokio::select! {
            _ = tick.tick() => arbiter.tick().await,
            r = stop.changed() => if r.is_err() || *stop.borrow() { break },
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const A: &str = "cl_0000000000000000000000000a";
    const B: &str = "cl_0000000000000000000000000b";

    fn doc_with(address: &str, client: &str, epoch: u64) -> ControlDoc {
        let mut d = ControlDoc { epoch, ..ControlDoc::default() };
        d.terminals.insert(address.into(), Entry { holder: Holder::remote(client, "0011aabb", None, "Browser"), epoch, since_ms: 1 });
        d
    }

    #[test]
    fn a_lost_channel_lets_go_once_someone_else_sizes_the_pty() {
        let t0 = Instant::now();
        // Taken by a remote client: at once when its control channel is attached here, else 2 s.
        let mut v = View { doc: doc_with("t1", B, 20), known: true, ..View::default() };
        assert!(!v.may_let_go("t1", t0, t0 + Duration::from_millis(100)));
        assert!(v.may_let_go("t1", t0, t0 + Duration::from_millis(CLAIM_WAIT_MS)));
        v.claims.insert("t1".into(), Claim { epoch: 19, at: t0 });
        assert!(!v.may_let_go("t1", t0, t0), "a claim of an older epoch is not the new holder's");
        v.claims.insert("t1".into(), Claim { epoch: 20, at: t0 });
        assert!(v.may_let_go("t1", t0, t0));
        // Back to the desktop: after the hand-back wait.
        let v = View { known: true, ..View::default() };
        assert!(!v.may_let_go("t1", t0, t0 + Duration::from_millis(HANDBACK_MS - 1)));
        assert!(v.may_let_go("t1", t0, t0 + Duration::from_millis(HANDBACK_MS)));
    }

    #[test]
    fn reasons_name_who_ended_a_lease() {
        let mut v = View { known: true, ..View::default() };
        assert_eq!(v.reason_lost("t1", Some(5)), ModeReason::LocalTake, "removed by someone else: the desktop");
        v.reasons.insert("t1".into(), (5, ModeReason::Released));
        assert_eq!(v.reason_lost("t1", Some(5)), ModeReason::Released);
        assert_eq!(v.reason_lost("t1", Some(6)), ModeReason::LocalTake, "another epoch's reason does not apply");
        v.doc = doc_with("t1", B, 9);
        assert_eq!(v.reason_lost("t1", Some(5)), ModeReason::Taken);
        assert!(v.current("t1", B, "0011aabb", 9) && !v.current("t1", A, "0011aabb", 9) && !v.current("t1", B, "ffffffff", 9) && !v.current("t1", B, "0011aabb", 8));
    }

    /// Review S10: capability `control` off disables every entry at once, whatever the document
    /// still says (input refused, streams demoted), and the PTY is handed back to the desktop.
    #[test]
    fn a_disabled_view_holds_nothing() {
        let t0 = Instant::now();
        let mut v = View { doc: doc_with("t1", B, 9), known: true, ..View::default() };
        v.claims.insert("t1".into(), Claim { epoch: 9, at: t0 });
        assert!(v.current("t1", B, "0011aabb", 9));
        v.disabled = true;
        assert!(!v.current("t1", B, "0011aabb", 9));
        assert_eq!(v.reason_lost("t1", Some(9)), ModeReason::Released);
        assert!(!v.may_let_go("t1", t0, t0), "the holder's own claim does not release it");
        assert!(v.may_let_go("t1", t0, t0 + Duration::from_millis(HANDBACK_MS)));
    }
}
