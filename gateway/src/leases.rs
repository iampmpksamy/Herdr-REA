//! The controller lease for Hub-owned cores (M08 slice S5; contract controller_lease,
//! docs/SESSION-CONTINUITY.md): the Hub is the arbiter of `rea.control` on its own container core
//! and on its Hub-SSH machines (`doc.get`/`doc.set` with `on: <alias>`).
//!
//! - Leases are keyed by the canonical `(core_id, tN)` taken from `terminal.get`, never by the
//!   address a client typed: `/attach/t3` and `/attach/<name of t3>` are one terminal (this
//!   closes the M07 bypass, where they counted as two). `rea-terminal.v1` (ws.rs) and
//!   `rea-terminal.v2` (attach_v2.rs) share this book, so they can never both control a terminal.
//! - Every write is CAS (`doc.get`, transition, `doc.set{version}`; up to 5 attempts on
//!   `conflict`), the document is read with `ControlDoc::parse_repairing` and the repaired document
//!   is written back when `needs_write()`, and entries of terminals that are not live are pruned on
//!   every write (an entry granted in the last 10 s is kept: the watcher may not have seen its
//!   terminal yet). Writes happen only on grant, take, release, expiry and v1 close.
//! - The book keeps a mirror of each document (`truth`, what input and resize are gated on) and an
//!   announced copy streams watch for demotions (`published`). A grant or take is marked pending
//!   for its address before its write; the truth changes at once, but that address keeps its old
//!   announced entry until the taker's stream controls ([`LeaseBook::announce`] for that address
//!   and epoch) or 2 s have passed (the 1 s ticker). Other addresses are announced as usual. So a
//!   take by a client with a stream never leaves the PTY without a controller (spike obs-1: a PTY
//!   with no non-observe viewer reflows to the headless size). A take with no stream of the taker
//!   (`POST .../lease` while it has none) is announced after 2 s and the PTY may reflow then.
//! - Expiry: a remote entry goes 30 s after its holder's last control stream closed (`ExpiryTracker`
//!   from the crate); every entry found at Hub start gets the same 30 s grace, except entries of
//!   rea-terminal.v1 connections of an earlier Hub process: a v1 stream has no client id to resume
//!   with, so its entry is released as soon as the stream closes (M07 behaviour: the next viewer
//!   controls), and one left by a crash is removed on this process's first read of the document.
//! - `rea.control` doc events re-read the document at most once at a time per core (one more read
//!   when events arrived meanwhile), so a flood of doc events never queues reads (TM-21).
//! - A watching stream never needs the document: when it cannot be read, the stream observes with
//!   the holder unknown. On a Hub-SSH machine (leases `enforced:false`) a document that cannot be
//!   read or written falls back to a lease kept by the Hub only.
//! - Lease changes are published on the bus (`leases` topic, and the `terminals` view's `lease`).

use crate::bus::Bus;
use crate::core::CoreHandle;
use crate::corewatch::Watch;
use crate::db::{self, Audit, Db};
use rea_protocol::lease::{self, AutoDecision, AutoInput, ControlDoc, CoreKind, ExpiryTracker, Holder, LeaseError};
use rea_protocol::wire_connector::StreamMode;
use rea_protocol::wire_sync::{HolderKindView, LeaseHolder, LeaseInfo, LeaseView, Topic};
use rea_protocol::{StoreError, ids, limits};
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex, RwLock};
use tokio::sync::watch;

pub type BoxFut<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// The `rea.control` document of one core as a CAS store.
pub trait LeaseStore: Send + Sync {
    fn get(&self) -> BoxFut<'_, Result<(Value, u64), StoreError>>;
    fn set<'a>(&'a self, version: u64, value: &'a Value) -> BoxFut<'a, Result<u64, StoreError>>;
}

/// A core call's error as a store error: `conflict`; a lost core and the machine-offline error
/// kinds (`unavailable`, `machine_unknown`, `needs_update`) are `Unavailable` (REST: 503
/// `machine_offline`); anything else is `Other`. Shared with endpoint.rs.
pub(crate) fn store_error(e: anyhow::Error) -> StoreError {
    if rea_protocol::hc::error_kind(&e) == Some("conflict") {
        StoreError::Conflict
    } else if e.downcast_ref::<rea_protocol::hc::Unavailable>().is_some() || matches!(rea_protocol::hc::error_kind(&e), Some("unavailable" | "machine_unknown" | "needs_update")) {
        StoreError::Unavailable(format!("{e:#}"))
    } else {
        StoreError::Other(format!("{e:#}"))
    }
}

/// `rea.control` on the Hub core (`on: None`) or on one of its Hub-SSH machines.
pub struct CoreStore {
    pub handle: Arc<CoreHandle>,
    pub on: Option<String>,
}

impl LeaseStore for CoreStore {
    fn get(&self) -> BoxFut<'_, Result<(Value, u64), StoreError>> {
        Box::pin(async move {
            let core = self.handle.get().await.map_err(|e| StoreError::Unavailable(format!("{e:#}")))?;
            core.doc_get(lease::DOC_NAME, self.on.as_deref()).await.map_err(store_error)
        })
    }
    fn set<'a>(&'a self, version: u64, value: &'a Value) -> BoxFut<'a, Result<u64, StoreError>> {
        Box::pin(async move {
            let core = self.handle.get().await.map_err(|e| StoreError::Unavailable(format!("{e:#}")))?;
            core.doc_set(lease::DOC_NAME, self.on.as_deref(), version, value).await.map_err(store_error)
        })
    }
}

/// No core at all (a book without a core handle): every call is unavailable.
struct NoStore;

impl LeaseStore for NoStore {
    fn get(&self) -> BoxFut<'_, Result<(Value, u64), StoreError>> {
        Box::pin(async { Err(StoreError::Unavailable("no core".into())) })
    }
    fn set<'a>(&'a self, _version: u64, _value: &'a Value) -> BoxFut<'a, Result<u64, StoreError>> {
        Box::pin(async { Err(StoreError::Unavailable("no core".into())) })
    }
}

/// The last characters of every client id the Hub makes up for a rea-terminal.v1 connection (v1
/// has no client id of its own, so such an entry can never be resumed). A random v2 client id
/// ends like this with probability 32^-6; its entry would then lose the 30 s start grace, nothing
/// more.
const V1_CLIENT_SUFFIX: &str = "v1v1v1";

/// A client id for one rea-terminal.v1 connection (`cl_` + 26, ending in [`V1_CLIENT_SUFFIX`]).
pub fn v1_client_id() -> String {
    let random = ids::new_id(ids::IdKind::Client);
    format!("{}{V1_CLIENT_SUFFIX}", &random[..random.len() - V1_CLIENT_SUFFIX.len()])
}

/// Whether `client` is a client id this Hub made up for a rea-terminal.v1 connection.
pub fn is_v1_client(client: &str) -> bool {
    ids::is_id(ids::IdKind::Client, client) && client.ends_with(V1_CLIENT_SUFFIX)
}

/// `doc` without the entries of v1 connections granted before `started_ms` (by an earlier Hub
/// process; TM-22), and how many there were.
fn without_v1_orphans(doc: &ControlDoc, started_ms: u64) -> (ControlDoc, usize) {
    let mut next = doc.clone();
    next.terminals.retain(|_, e| !(is_v1_client(&e.holder.client) && e.since_ms < started_ms));
    let n = doc.terminals.len() - next.terminals.len();
    (next, n)
}

/// The book's copy of one core's document.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Mirror {
    pub doc: ControlDoc,
    pub version: u64,
    /// Read from the core at least once.
    pub loaded: bool,
}

/// Who attaches: one browser tab (`client`) in one Hub session (`session`, the 8-hex tag).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ClientIdent {
    pub client: String,
    pub session: String,
    pub label: String,
    /// A rea-terminal.v1 connection (a client id made up for it; released when it closes).
    pub v1: bool,
    /// The client's address (trusted-proxy aware), for audit rows.
    pub ip: String,
}

impl ClientIdent {
    pub fn holder(&self) -> Holder {
        Holder::remote(&self.client, &self.session, None, &self.label)
    }
}

/// What a stream asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Want {
    Auto,
    Observe,
    Take,
}

/// The mode a stream attaches with.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Decision {
    pub mode: StreamMode,
    /// The epoch this stream controls with (control), or the current holder's (observe).
    pub epoch: Option<u64>,
    /// The holder's label (observe), when someone holds it.
    pub holder: Option<String>,
    /// A grant or take was written: [`LeaseBook::announce`] once the stream is attached.
    pub wrote: bool,
}

/// Why a lease operation failed.
#[derive(Debug)]
pub enum LeaseFail {
    Store(StoreError),
    Lease(LeaseError),
    Exhausted,
}

impl std::fmt::Display for LeaseFail {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            LeaseFail::Store(e) => write!(f, "rea.control: {e}"),
            LeaseFail::Lease(e) => write!(f, "{e}"),
            LeaseFail::Exhausted => write!(f, "rea.control kept changing ({} attempts)", limits::LEASE_CAS_ATTEMPTS),
        }
    }
}

impl LeaseFail {
    pub fn code(&self) -> &'static str {
        match self {
            LeaseFail::Store(StoreError::Unavailable(_)) => "core_unavailable",
            LeaseFail::Store(_) => "internal",
            LeaseFail::Lease(e) => e.code(),
            LeaseFail::Exhausted => "conflict_exhausted",
        }
    }
}

enum Step<T> {
    Write(ControlDoc, T),
    Done(T),
}

/// A grant or take of one address not announced yet: `epoch` is None while its write runs.
#[derive(Clone, Debug)]
struct Pending {
    token: u64,
    epoch: Option<u64>,
    since: u64,
}

/// How long a written grant may wait for its stream's announcement before the ticker makes it.
const ANNOUNCE_GRACE_MS: u64 = 2_000;
/// A pending mark whose write never finished (it always does, or is abandoned) is dropped after.
const PENDING_STUCK_MS: u64 = 30_000;
/// An entry granted this recently is kept by pruning although the watcher does not list its
/// terminal (yet).
const PRUNE_GRACE_MS: u64 = 10_000;

/// One Hub-owned core's leases.
pub struct CoreLeases {
    pub core_id: String,
    pub kind: CoreKind,
    pub on: Option<String>,
    store: Box<dyn LeaseStore>,
    /// Serializes this book's writes to the document (CAS conflicts then come only from others).
    write: tokio::sync::Mutex<()>,
    truth: RwLock<Arc<Mirror>>,
    published: watch::Sender<Arc<Mirror>>,
    /// Serializes [`LeaseBook::publish`] (its read of `published` and its replacement).
    publishing: Mutex<()>,
    tracker: Mutex<ExpiryTracker>,
    repaired_logged: AtomicBool,
    /// (address, epoch) grants a stream already controls with: a grant made without a stream
    /// (`POST .../lease {action:'take'}`) promotes one observing stream of that client, once.
    claimed: Mutex<BTreeSet<(String, u64)>>,
    /// Address → its grant or take not announced yet (it keeps its announced entry meanwhile).
    pending: Mutex<BTreeMap<String, Pending>>,
    tokens: AtomicU64,
    started_ms: u64,
    /// The first read removed v1 entries an earlier Hub process left.
    orphans_checked: AtomicBool,
    /// Hub-SSH: the document could not be used, leases are kept by the Hub only (logged once).
    local_logged: AtomicBool,
    /// A re-read of the document is running / was asked for while it ran.
    refresh_busy: AtomicBool,
    refresh_again: AtomicBool,
}

impl CoreLeases {
    fn new(core_id: &str, kind: CoreKind, on: Option<String>, store: Box<dyn LeaseStore>, started_ms: u64) -> CoreLeases {
        let empty = Arc::new(Mirror::default());
        CoreLeases {
            core_id: core_id.to_owned(),
            kind,
            on,
            store,
            write: tokio::sync::Mutex::new(()),
            truth: RwLock::new(empty.clone()),
            published: watch::channel(empty).0,
            publishing: Mutex::new(()),
            tracker: Mutex::new(ExpiryTracker::new(started_ms)),
            repaired_logged: AtomicBool::new(false),
            claimed: Mutex::new(BTreeSet::new()),
            pending: Mutex::new(BTreeMap::new()),
            tokens: AtomicU64::new(0),
            started_ms,
            orphans_checked: AtomicBool::new(false),
            local_logged: AtomicBool::new(false),
            refresh_busy: AtomicBool::new(false),
            refresh_again: AtomicBool::new(false),
        }
    }

    /// A stream controls `address` with `epoch`: true the first time (only one stream may).
    pub fn claim(&self, address: &str, epoch: u64) -> bool {
        let doc = self.mirror().doc.clone();
        let mut c = self.claimed.lock().unwrap_or_else(|p| p.into_inner());
        c.retain(|(a, e)| doc.entry(a).is_some_and(|x| x.epoch == *e));
        c.insert((address.to_owned(), epoch))
    }

    /// The current document as this book knows it (what input and resize are gated on).
    pub fn mirror(&self) -> Arc<Mirror> {
        self.truth.read().unwrap_or_else(|p| p.into_inner()).clone()
    }

    /// The announced document (what streams demote on).
    pub fn shown(&self) -> Arc<Mirror> {
        self.published.borrow().clone()
    }

    fn set_truth(&self, m: Mirror) {
        *self.truth.write().unwrap_or_else(|p| p.into_inner()) = Arc::new(m);
    }

    /// Announcements: streams demote or promote on them.
    pub fn subscribe(&self) -> watch::Receiver<Arc<Mirror>> {
        self.published.subscribe()
    }

    /// Whether (client, session, epoch) holds `address` now: input and resize are forwarded only
    /// then.
    pub fn is_current(&self, address: &str, who: &ClientIdent, epoch: u64) -> bool {
        self.mirror().doc.entry(address).is_some_and(|e| e.holder.same_client(&who.client, &who.session) && e.epoch == epoch)
    }

    /// Whether a control stream of (client, session, epoch) keeps its core channel: it holds the
    /// lease, or it held it and the take that ended that is not announced yet (its input is
    /// refused meanwhile: [`CoreLeases::is_current`]).
    pub fn holds(&self, address: &str, who: &ClientIdent, epoch: u64) -> bool {
        self.is_current(address, who, epoch) || self.shown().doc.entry(address).is_some_and(|e| e.holder.same_client(&who.client, &who.session) && e.epoch == epoch)
    }

    /// Enforced by everything that can type into this core (false on Hub-SSH machines: desktops
    /// may reach them through their own `machine.add`; controller_lease TRUST BOUNDARY).
    pub fn enforced(&self) -> bool {
        self.kind == CoreKind::HubContainer
    }

    /// The lease as `viewer` (if any) sees it.
    pub fn info(&self, address: &str, viewer: Option<&ClientIdent>) -> LeaseInfo {
        info_of(&self.mirror().doc, address, viewer, self.enforced())
    }

    /// Marks `address` pending before a grant or take is written; returns the mark's token.
    fn begin(&self, address: &str, now: u64) -> u64 {
        let token = self.tokens.fetch_add(1, Ordering::Relaxed) + 1;
        self.pending.lock().unwrap_or_else(|p| p.into_inner()).insert(address.to_owned(), Pending { token, epoch: None, since: now });
        token
    }

    /// The write of mark `token` landed with `epoch`.
    fn wrote(&self, address: &str, token: u64, epoch: u64, now: u64) {
        if let Some(p) = self.pending.lock().unwrap_or_else(|p| p.into_inner()).get_mut(address)
            && p.token == token
        {
            p.epoch = Some(epoch);
            p.since = now;
        }
    }

    /// Nothing was written for mark `token`.
    fn abandon(&self, address: &str, token: u64) {
        let mut p = self.pending.lock().unwrap_or_else(|p| p.into_inner());
        if p.get(address).is_some_and(|x| x.token == token) {
            p.remove(address);
        }
    }

    async fn cas<T>(&self, live: &(dyn Fn(&str) -> bool + Sync), now: u64, mut decide: impl FnMut(&ControlDoc) -> Result<Step<T>, LeaseError>) -> Result<T, LeaseFail> {
        for _ in 0..limits::LEASE_CAS_ATTEMPTS {
            let (value, version) = match self.store.get().await {
                Ok(x) => x,
                Err(e) => return self.local(live, now, &mut decide, e),
            };
            let rep = ControlDoc::parse_repairing(&value).map_err(LeaseFail::Lease)?;
            if rep.needs_write() && !self.repaired_logged.swap(true, Ordering::Relaxed) {
                tracing::warn!("rea.control on core {} needed repair ({} items); the next write heals it", short(&self.core_id), rep.repairs.len());
            }
            let mut dirty = rep.needs_write();
            let mut base = rep.doc;
            let orphans = !self.orphans_checked.load(Ordering::Relaxed);
            if orphans {
                let (cleaned, n) = without_v1_orphans(&base, self.started_ms);
                if n > 0 {
                    tracing::info!("rea.control on core {}: removing {n} lease(s) of rea-terminal.v1 connections of an earlier Hub process", short(&self.core_id));
                    base = cleaned;
                    dirty = true;
                }
            }
            let (write, out) = match decide(&base).map_err(LeaseFail::Lease)? {
                Step::Write(doc, t) => (Some(doc), t),
                Step::Done(t) => (dirty.then(|| base.clone()), t),
            };
            let Some(doc) = write else {
                if orphans {
                    self.orphans_checked.store(true, Ordering::Relaxed);
                }
                // Unchanged (our own write's doc event): keep the same mirror.
                let cur = self.mirror();
                if !(cur.loaded && cur.version == version && cur.doc == base) {
                    self.set_truth(Mirror { doc: base, version, loaded: true });
                }
                return Ok(out);
            };
            let recent: BTreeSet<String> = doc.terminals.iter().filter(|(_, e)| now.saturating_sub(e.since_ms) < PRUNE_GRACE_MS).map(|(a, _)| a.clone()).collect();
            let doc = doc.pruned(|a| live(a) || recent.contains(a));
            match self.store.set(version, &doc.to_value()).await {
                Ok(v) => {
                    if orphans {
                        self.orphans_checked.store(true, Ordering::Relaxed);
                    }
                    self.set_truth(Mirror { doc, version: v, loaded: true });
                    return Ok(out);
                }
                Err(StoreError::Conflict) => continue,
                Err(e) if self.kind == CoreKind::HubSsh => {
                    self.log_local(&e);
                    let cur = self.mirror();
                    self.set_truth(Mirror { doc, version: cur.version, loaded: true });
                    return Ok(out);
                }
                Err(e) => return Err(LeaseFail::Store(e)),
            }
        }
        Err(LeaseFail::Exhausted)
    }

    fn log_local(&self, e: &StoreError) {
        if !self.local_logged.swap(true, Ordering::Relaxed) {
            tracing::warn!("rea.control on Hub-SSH machine core {} cannot be used ({e}); its leases are kept by the Hub only (cooperative, enforced:false)", short(&self.core_id));
        }
    }

    /// The document could not be read. A Hub-SSH machine's leases (cooperative) are then decided
    /// on the Hub's own copy; the Hub container core's are not decided at all.
    fn local<T>(&self, live: &(dyn Fn(&str) -> bool + Sync), now: u64, decide: &mut impl FnMut(&ControlDoc) -> Result<Step<T>, LeaseError>, e: StoreError) -> Result<T, LeaseFail> {
        if self.kind != CoreKind::HubSsh {
            return Err(LeaseFail::Store(e));
        }
        self.log_local(&e);
        let cur = self.mirror();
        match decide(&cur.doc).map_err(LeaseFail::Lease)? {
            Step::Write(doc, t) => {
                let recent: BTreeSet<String> = doc.terminals.iter().filter(|(_, e)| now.saturating_sub(e.since_ms) < PRUNE_GRACE_MS).map(|(a, _)| a.clone()).collect();
                self.set_truth(Mirror { doc: doc.pruned(|a| live(a) || recent.contains(a)), version: cur.version, loaded: true });
                Ok(t)
            }
            Step::Done(t) => {
                if !cur.loaded {
                    self.set_truth(Mirror { loaded: true, ..(*cur).clone() });
                }
                Ok(t)
            }
        }
    }
}

/// `live`, and also every address whose entry in `doc` was granted in the last 10 s (the watcher
/// may not have seen that terminal's `created` event yet).
fn alive<'a>(doc: &'a ControlDoc, now: u64, live: &'a (dyn Fn(&str) -> bool + Sync)) -> impl Fn(&str) -> bool + 'a {
    move |a| live(a) || doc.entry(a).is_some_and(|e| now.saturating_sub(e.since_ms) < PRUNE_GRACE_MS)
}

fn short(core_id: &str) -> &str {
    &core_id[..core_id.len().min(8)]
}

/// The lease of `address` in `doc` as `viewer` sees it.
pub fn info_of(doc: &ControlDoc, address: &str, viewer: Option<&ClientIdent>, enforced: bool) -> LeaseInfo {
    match doc.entry(address) {
        Some(e) => LeaseInfo {
            holder: Some(LeaseHolder { label: e.holder.label.clone(), kind: HolderKindView::Remote, you: viewer.is_some_and(|v| e.holder.same_client(&v.client, &v.session)) }),
            epoch: Some(e.epoch),
            enforced,
        },
        None => LeaseInfo { holder: None, epoch: None, enforced },
    }
}

/// The Hub's lease arbiter for every Hub-owned core.
pub struct LeaseBook {
    handle: Option<Arc<CoreHandle>>,
    bus: Arc<Bus>,
    watch: Arc<Watch>,
    db: Option<Arc<Db>>,
    cores: Mutex<HashMap<String, Arc<CoreLeases>>>,
    started_ms: u64,
    clock: Box<dyn Fn() -> u64 + Send + Sync>,
    /// Input bytes messages dropped at the Hub (observer streams, stale epochs).
    pub input_refused: AtomicU64,
    last_refused_audit: AtomicU64,
}

impl LeaseBook {
    pub fn new(handle: Arc<CoreHandle>, bus: Arc<Bus>, watch: Arc<Watch>, db: Arc<Db>) -> LeaseBook {
        LeaseBook {
            handle: Some(handle),
            bus,
            watch,
            db: Some(db),
            cores: Mutex::new(HashMap::new()),
            started_ms: db::now_ms(),
            clock: Box::new(db::now_ms),
            input_refused: AtomicU64::new(0),
            last_refused_audit: AtomicU64::new(0),
        }
    }

    /// A book with no core behind it, for tests: cores are added with [`LeaseBook::insert`].
    #[cfg(test)]
    pub fn detached(bus: Arc<Bus>, watch: Arc<Watch>, clock: Box<dyn Fn() -> u64 + Send + Sync>) -> LeaseBook {
        let started_ms = clock();
        LeaseBook { handle: None, bus, watch, db: None, cores: Mutex::new(HashMap::new()), started_ms, clock, input_refused: AtomicU64::new(0), last_refused_audit: AtomicU64::new(0) }
    }

    /// Adds a core with its own store (tests).
    #[cfg(test)]
    pub fn insert(&self, core_id: &str, kind: CoreKind, store: Box<dyn LeaseStore>) -> Arc<CoreLeases> {
        let on = (kind == CoreKind::HubSsh).then(|| "nas".to_owned());
        let c = Arc::new(CoreLeases::new(core_id, kind, on, store, self.started_ms));
        self.cores.lock().unwrap().insert(core_id.to_owned(), c.clone());
        c
    }

    fn now(&self) -> u64 {
        (self.clock)()
    }

    /// The leases of a Hub-owned core the core watcher knows (the Hub core, or a Hub-SSH machine).
    pub fn core(&self, core_id: &str) -> Option<Arc<CoreLeases>> {
        let mut cores = self.cores.lock().unwrap_or_else(|p| p.into_inner());
        if let Some(c) = cores.get(core_id) {
            return Some(c.clone());
        }
        let handle = self.handle.clone()?;
        // A desktop's core: its connector is the arbiter (the Hub only mirrors its document).
        if self.watch.is_connector(core_id) {
            return None;
        }
        let (_, on) = self.watch.route(core_id)?;
        let kind = if on.is_some() { CoreKind::HubSsh } else { CoreKind::HubContainer };
        let c = Arc::new(CoreLeases::new(core_id, kind, on.clone(), Box::new(CoreStore { handle, on }), self.started_ms));
        cores.insert(core_id.to_owned(), c.clone());
        Some(c)
    }

    /// The leases of a Hub-owned core whose route the caller resolved (`on` for Hub-SSH).
    pub fn core_with(&self, core_id: &str, on: Option<String>) -> Arc<CoreLeases> {
        if let Some(c) = self.core(core_id) {
            return c;
        }
        let mut cores = self.cores.lock().unwrap_or_else(|p| p.into_inner());
        cores
            .entry(core_id.to_owned())
            .or_insert_with(|| {
                let kind = if on.is_some() { CoreKind::HubSsh } else { CoreKind::HubContainer };
                let store: Box<dyn LeaseStore> = match &self.handle {
                    Some(h) => Box::new(CoreStore { handle: h.clone(), on: on.clone() }),
                    None => Box::new(NoStore),
                };
                Arc::new(CoreLeases::new(core_id, kind, on, store, self.started_ms))
            })
            .clone()
    }

    /// Every core with leases known.
    pub fn cores(&self) -> Vec<Arc<CoreLeases>> {
        self.cores.lock().unwrap_or_else(|p| p.into_inner()).values().cloned().collect()
    }

    fn live(&self, core_id: &str, keep: &str) -> impl Fn(&str) -> bool + Sync + use<> {
        let live: Option<BTreeSet<String>> = self.watch.live(core_id);
        let keep = keep.to_owned();
        move |a: &str| a == keep || live.as_ref().is_none_or(|l| l.contains(a))
    }

    /// The lease as clients see it, for a terminal view (`None` when the core has no book yet:
    /// free).
    pub fn info(&self, core_id: &str, address: &str) -> (LeaseInfo, Option<String>) {
        let c = self.cores.lock().unwrap_or_else(|p| p.into_inner()).get(core_id).cloned();
        match c {
            Some(c) => {
                let m = c.mirror();
                (info_of(&m.doc, address, None, c.enforced()), m.doc.entry(address).map(|e| e.holder.session.clone()))
            }
            None => match self.watch.connector_lease(core_id, address) {
                Some(x) => x,
                None => (LeaseInfo { holder: None, epoch: None, enforced: self.watch.route(core_id).is_some_and(|(_, on)| on.is_none()) }, None),
            },
        }
    }

    /// Every held lease of every Hub-owned core (the snapshot's `leases`), with the holder's
    /// session tag for `you`.
    pub fn views(&self) -> Vec<(LeaseView, String)> {
        let mut out = Vec::new();
        for c in self.cores() {
            let m = c.mirror();
            for (addr, e) in &m.doc.terminals {
                let mut info = info_of(&m.doc, addr, None, c.enforced());
                if let Some(h) = info.holder.as_mut() {
                    h.you = false;
                }
                out.push((LeaseView { terminal_ref: format!("{}/{addr}", c.core_id), holder: info.holder, epoch: info.epoch, enforced: c.enforced() }, e.holder.session.clone()));
            }
        }
        // Desktop cores: the leases their connectors forward.
        out.extend(self.watch.connector_leases());
        out
    }

    /// Re-reads the document of `core_id` (Hub start, a core coming online) and announces what
    /// changed, except addresses whose grant is pending. Repairs are written back.
    pub async fn refresh(&self, core_id: &str) -> Result<(), LeaseFail> {
        let Some(c) = self.core(core_id) else { return Ok(()) };
        self.refresh_core(&c).await
    }

    async fn refresh_core(&self, c: &Arc<CoreLeases>) -> Result<(), LeaseFail> {
        {
            let _w = c.write.lock().await;
            let live = self.live(&c.core_id, "");
            c.cas(&live, self.now(), |_| Ok(Step::Done(()))).await?;
        }
        self.publish(c);
        Ok(())
    }

    /// [`LeaseBook::refresh`] for a `rea.control` doc event: at most one re-read per core runs at
    /// a time, and events that arrive meanwhile cause exactly one more (TM-21: a flood of doc
    /// events never queues reads, nor delays grants and takes behind them).
    pub fn refresh_soon(self: &Arc<Self>, core_id: &str) {
        let Some(c) = self.core(core_id) else { return };
        c.refresh_again.store(true, Ordering::SeqCst);
        if c.refresh_busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let book = self.clone();
        tokio::spawn(async move {
            loop {
                c.refresh_again.store(false, Ordering::SeqCst);
                if let Err(e) = book.refresh_core(&c).await {
                    tracing::debug!("leases of core {}: {e}", short(&c.core_id));
                }
                if c.refresh_again.load(Ordering::SeqCst) {
                    continue;
                }
                c.refresh_busy.store(false, Ordering::SeqCst);
                // An event between the check and the release: run once more unless another task
                // took over.
                if c.refresh_again.load(Ordering::SeqCst) && !c.refresh_busy.swap(true, Ordering::SeqCst) {
                    continue;
                }
                break;
            }
        });
    }

    /// The stream that wrote the grant or take of (`address`, `epoch`) controls now: announce it
    /// (the previous holder's stream demotes). Without an epoch, only what is not pending.
    pub fn announce(&self, c: &CoreLeases, address: &str, epoch: Option<u64>) {
        if let Some(e) = epoch {
            let mut p = c.pending.lock().unwrap_or_else(|p| p.into_inner());
            if p.get(address).is_some_and(|x| x.epoch == Some(e)) {
                p.remove(address);
            }
        }
        self.publish(c);
    }

    /// Wakes the streams of this core without announcing anything: an observing stream of the
    /// client a grant was written for (`POST .../lease` take) claims it and is promoted, then
    /// announces it.
    pub fn nudge(&self, c: &CoreLeases) {
        c.published.send_modify(|_| {});
    }

    /// Announces the truth, except pending addresses (they keep their announced entry), and puts
    /// `leases` (and `terminals`) events on the bus for every address whose announced entry
    /// changed.
    fn publish(&self, c: &CoreLeases) {
        let _p = c.publishing.lock().unwrap_or_else(|p| p.into_inner());
        let truth = c.mirror();
        let before = c.shown();
        let doc = {
            let pending = c.pending.lock().unwrap_or_else(|p| p.into_inner());
            let mut d = truth.doc.clone();
            for a in pending.keys() {
                match before.doc.entry(a) {
                    Some(e) => {
                        d.terminals.insert(a.clone(), e.clone());
                    }
                    None => {
                        d.terminals.remove(a);
                    }
                }
            }
            d
        };
        if before.loaded == truth.loaded && before.doc == doc {
            return;
        }
        let now = Arc::new(Mirror { doc, version: truth.version, loaded: truth.loaded });
        c.published.send_replace(now.clone());
        let addrs: BTreeSet<&String> = before.doc.terminals.keys().chain(now.doc.terminals.keys()).collect();
        for addr in addrs {
            let (old, new) = (before.doc.entry(addr), now.doc.entry(addr));
            if old == new {
                continue;
            }
            let key = format!("{}/{addr}", c.core_id);
            match new {
                Some(e) => {
                    let info = info_of(&now.doc, addr, None, c.enforced());
                    let view = LeaseView { terminal_ref: key.clone(), holder: info.holder, epoch: info.epoch, enforced: c.enforced() };
                    self.bus.upsert(Topic::Leases, &key, Some(e.epoch), serde_json::to_value(view).expect("serializable"), Some(e.holder.session.clone()));
                }
                None => {
                    self.bus.delete(Topic::Leases, &key);
                }
            }
            let info = info_of(&now.doc, addr, None, c.enforced());
            if let Some(view) = self.watch.view(&c.core_id, addr, info) {
                self.bus.upsert(Topic::Terminals, &key, None, serde_json::to_value(view).expect("serializable"), new.map(|e| e.holder.session.clone()));
            }
        }
    }

    fn audit(&self, event: &str, detail: &str, ip: &str) {
        if let Some(db) = &self.db {
            let _ = db::audit(&db.lock(), &Audit { event, detail, actor: "owner", machine_id: None, ip });
        }
    }

    /// The mode a new stream of `who` attaches with (controller_lease OPERATIONS 1 and 2). A
    /// grant or take is written but not yet announced (`Decision::wrote`).
    pub async fn decide(&self, c: &Arc<CoreLeases>, address: &str, who: &ClientIdent, want: Want, resume_epoch: Option<u64>, created_ms: Option<u64>) -> Result<Decision, LeaseFail> {
        match want {
            Want::Observe => {
                if !c.mirror().loaded {
                    let _w = c.write.lock().await;
                    if let Err(e) = c.cas(&self.live(&c.core_id, address), self.now(), |_| Ok(Step::Done(()))).await {
                        // Watching never needs the lease: observe, the holder unknown.
                        tracing::debug!("rea.control of core {} not readable for an observer: {e}", short(&c.core_id));
                        return Ok(Decision { mode: StreamMode::Observe, epoch: None, holder: None, wrote: false });
                    }
                }
                let m = c.mirror();
                let e = m.doc.entry(address);
                Ok(Decision { mode: StreamMode::Observe, epoch: e.map(|e| e.epoch), holder: e.map(|e| e.holder.label.clone()), wrote: false })
            }
            Want::Take => {
                let epoch = self.take(c, address, who).await?;
                Ok(Decision { mode: StreamMode::Control, epoch: Some(epoch), holder: None, wrote: true })
            }
            Want::Auto => {
                let out = {
                    let _w = c.write.lock().await;
                    let now = self.now();
                    let in_layout = self.watch.in_layout(&c.core_id, address);
                    let rea_by = self.watch.facts(&c.core_id, address).and_then(|f| rea_protocol::labels::started_by(&f.labels).map(str::to_owned));
                    let input = AutoInput { core: c.kind, in_layout, rea_by: rea_by.as_deref(), client: &who.client, session: &who.session, resume_epoch, created_ms, now_ms: now };
                    let holder = who.holder();
                    let live = self.live(&c.core_id, address);
                    let token = c.begin(address, now);
                    let r = c
                        .cas(&live, now, |doc| {
                            Ok(match lease::auto_decide(doc, address, &input) {
                                AutoDecision::Grant => {
                                    let g = lease::grant(doc, address, holder.clone(), now, alive(doc, now, &live))?;
                                    Step::Write(g.doc, (Decision { mode: StreamMode::Control, epoch: Some(g.epoch), holder: None, wrote: true }, true))
                                }
                                AutoDecision::Keep { epoch } => Step::Done((Decision { mode: StreamMode::Control, epoch: Some(epoch), holder: None, wrote: false }, false)),
                                AutoDecision::Observe { holder } => {
                                    Step::Done((Decision { mode: StreamMode::Observe, epoch: doc.entry(address).map(|e| e.epoch), holder: holder.map(|h| h.label), wrote: false }, false))
                                }
                            })
                        })
                        .await;
                    match r {
                        Ok((d, true)) => {
                            c.wrote(address, token, d.epoch.unwrap_or(0), now);
                            self.audit("lease_taken", &format!("{}/{address} {}", c.core_id, d.epoch.unwrap_or(0)), &who.ip);
                            Ok((d, true))
                        }
                        other => {
                            c.abandon(address, token);
                            other
                        }
                    }
                };
                match out {
                    Ok((d, granted)) => {
                        if !granted {
                            // A repair or an orphan removal may have changed other addresses.
                            self.publish(c);
                        }
                        Ok(d)
                    }
                    Err(e) => {
                        self.publish(c);
                        Err(e)
                    }
                }
            }
        }
    }

    /// An explicit take: a new epoch for `who` (written, not yet announced: the caller attaches as
    /// controller, then calls [`LeaseBook::announce`]). Returns the epoch.
    pub async fn take(&self, c: &Arc<CoreLeases>, address: &str, who: &ClientIdent) -> Result<u64, LeaseFail> {
        let r = {
            let _w = c.write.lock().await;
            let now = self.now();
            let holder = who.holder();
            let live = self.live(&c.core_id, address);
            let token = c.begin(address, now);
            match c.cas(&live, now, |doc| lease::take(doc, address, holder.clone(), now, alive(doc, now, &live)).map(|g| Step::Write(g.doc, g.epoch))).await {
                Ok(epoch) => {
                    c.wrote(address, token, epoch, now);
                    Ok(epoch)
                }
                Err(e) => {
                    c.abandon(address, token);
                    Err(e)
                }
            }
        };
        match r {
            Ok(epoch) => {
                self.audit("lease_taken", &format!("{}/{address} {epoch}", c.core_id), &who.ip);
                Ok(epoch)
            }
            Err(e) => {
                self.publish(c);
                Err(e)
            }
        }
    }

    /// Release by the holder (client, session and epoch). True when an entry was removed.
    pub async fn release(&self, c: &Arc<CoreLeases>, address: &str, who: &ClientIdent, epoch: u64) -> Result<bool, LeaseFail> {
        let removed = {
            let _w = c.write.lock().await;
            let live = self.live(&c.core_id, address);
            c.cas(&live, self.now(), |doc| {
                Ok(match lease::release_by(doc, address, &who.client, &who.session, epoch)? {
                    Some(next) => Step::Write(next, true),
                    None => Step::Done(false),
                })
            })
            .await?
        };
        if removed {
            self.audit("lease_released", &format!("{}/{address} {epoch}", c.core_id), &who.ip);
        }
        self.publish(c);
        Ok(removed)
    }

    /// A control stream of `who` is open on `address` (expiry counts these).
    pub fn control_opened(&self, c: &CoreLeases, address: &str, who: &ClientIdent) {
        c.tracker.lock().unwrap_or_else(|p| p.into_inner()).stream_opened_by(address, &who.client, &who.session);
    }

    /// A control stream of `who` closed (or was demoted). A v1 stream's lease is released at once.
    pub async fn control_closed(&self, c: &Arc<CoreLeases>, address: &str, who: &ClientIdent, epoch: u64) {
        c.tracker.lock().unwrap_or_else(|p| p.into_inner()).stream_closed_by(address, &who.client, &who.session, self.now());
        if who.v1
            && c.is_current(address, who, epoch)
            && let Err(e) = self.release(c, address, who, epoch).await
        {
            tracing::warn!("releasing a closed v1 stream's lease: {e}");
        }
    }

    /// Input (or a resize) refused at the Hub: counted, audited at most once a minute.
    pub fn refused(&self, ip: &str) {
        let n = self.input_refused.fetch_add(1, Ordering::Relaxed) + 1;
        let now = self.now();
        let last = self.last_refused_audit.load(Ordering::Relaxed);
        if now.saturating_sub(last) >= limits::INPUT_REFUSED_AUDIT_MS && self.last_refused_audit.compare_exchange(last, now, Ordering::Relaxed, Ordering::Relaxed).is_ok() {
            self.audit("input_refused", &format!("{n} total"), ip);
        }
    }

    /// Expires remote entries whose holder has had no control stream for 30 s, announces grants
    /// whose stream did not within 2 s, and anything else that changed. Runs every second.
    pub async fn tick(&self) {
        for c in self.cores() {
            let m = c.mirror();
            if m.loaded {
                let due = c.tracker.lock().unwrap_or_else(|p| p.into_inner()).due(&m.doc, self.now());
                for x in due {
                    let _w = c.write.lock().await;
                    let live = self.live(&c.core_id, "");
                    match c
                        .cas(&live, self.now(), |doc| {
                            Ok(match lease::expire(doc, &x.address, &x.client, x.epoch) {
                                Some(next) => Step::Write(next, true),
                                None => Step::Done(false),
                            })
                        })
                        .await
                    {
                        Ok(true) => self.audit("lease_expired", &format!("{}/{} {}", c.core_id, x.address, x.epoch), ""),
                        Ok(false) => {}
                        Err(e) => tracing::debug!("lease expiry on core {}: {e}", short(&c.core_id)),
                    }
                }
                let doc = c.mirror().doc.clone();
                c.tracker.lock().unwrap_or_else(|p| p.into_inner()).prune(&doc);
            }
            let now = self.now();
            c.pending.lock().unwrap_or_else(|p| p.into_inner()).retain(|_, p| now.saturating_sub(p.since) < if p.epoch.is_some() { ANNOUNCE_GRACE_MS } else { PENDING_STUCK_MS });
            self.publish(&c);
        }
    }

    pub fn spawn_ticker(self: &Arc<Self>) {
        let book = Arc::downgrade(self);
        tokio::spawn(async move {
            let mut every = tokio::time::interval(std::time::Duration::from_secs(1));
            loop {
                every.tick().await;
                let Some(b) = book.upgrade() else { return };
                b.tick().await;
            }
        });
    }
}

#[cfg(test)]
pub mod tests {
    use super::*;
    use serde_json::json;
    use std::sync::atomic::AtomicU64;

    /// An in-memory `rea.control` whose writes can be made to race with another writer.
    #[derive(Default)]
    pub struct MemStore {
        pub doc: tokio::sync::Mutex<(Value, u64)>,
        /// Writes to apply just before our next `set` (another writer landing first).
        pub interfere: Mutex<Vec<Value>>,
        pub sets: AtomicU64,
        pub gets: AtomicU64,
        /// Every call fails (a core that cannot serve `doc.*`).
        pub broken: AtomicBool,
    }

    impl LeaseStore for Arc<MemStore> {
        fn get(&self) -> BoxFut<'_, Result<(Value, u64), StoreError>> {
            Box::pin(async move {
                self.gets.fetch_add(1, Ordering::Relaxed);
                if self.broken.load(Ordering::Relaxed) {
                    return Err(StoreError::Other("method not found".into()));
                }
                Ok(self.doc.lock().await.clone())
            })
        }
        fn set<'a>(&'a self, version: u64, value: &'a Value) -> BoxFut<'a, Result<u64, StoreError>> {
            Box::pin(async move {
                self.sets.fetch_add(1, Ordering::Relaxed);
                if self.broken.load(Ordering::Relaxed) {
                    return Err(StoreError::Other("method not found".into()));
                }
                let mut d = self.doc.lock().await;
                if let Some(v) = self.interfere.lock().unwrap().pop() {
                    *d = (v, d.1 + 1);
                }
                if d.1 != version {
                    return Err(StoreError::Conflict);
                }
                *d = (value.clone(), version + 1);
                Ok(version + 1)
            })
        }
    }

    pub const CORE: &str = "0123456789abcdef0123456789abcdef";

    pub fn ident(n: u8, session: &str) -> ClientIdent {
        ClientIdent { client: rea_protocol::ids::encode_id(rea_protocol::ids::IdKind::Client, [n; 16]), session: session.into(), label: format!("Client {n}"), v1: false, ip: "127.0.0.1".into() }
    }

    pub fn book(clock: Arc<AtomicU64>) -> (LeaseBook, Arc<MemStore>, Arc<CoreLeases>) {
        book_of(clock, CoreKind::HubContainer, Arc::new(Watch::default()))
    }

    fn book_of(clock: Arc<AtomicU64>, kind: CoreKind, watch: Arc<Watch>) -> (LeaseBook, Arc<MemStore>, Arc<CoreLeases>) {
        let store = Arc::new(MemStore::default());
        let c2 = clock.clone();
        let b = LeaseBook::detached(Arc::new(Bus::new()), watch, Box::new(move || c2.load(Ordering::Relaxed)));
        let c = b.insert(CORE, kind, Box::new(store.clone()));
        (b, store, c)
    }

    #[tokio::test]
    async fn the_first_viewer_controls_the_next_observes_and_take_moves_control() {
        let clock = Arc::new(AtomicU64::new(1_764_000_000_000));
        let (b, store, c) = book(clock.clone());
        let (a, x) = (ident(1, "0011aabb"), ident(2, "0011aabb"));
        let mut rx = c.subscribe();
        let d = b.decide(&c, "t3", &a, Want::Auto, None, None).await.unwrap();
        assert_eq!((d.mode, d.wrote), (StreamMode::Control, true));
        let ea = d.epoch.unwrap();
        assert!(c.is_current("t3", &a, ea));
        assert!(c.shown().doc.entry("t3").is_none(), "a grant is announced only after the attach");
        b.announce(&c, "t3", Some(ea));
        assert!(rx.has_changed().unwrap() && c.shown().doc.is_current("t3", &a.client, ea));
        rx.mark_unchanged();
        let o = b.decide(&c, "t3", &x, Want::Auto, None, None).await.unwrap();
        assert_eq!((o.mode, o.holder.as_deref(), o.epoch), (StreamMode::Observe, Some("Client 1"), Some(ea)));
        // The stored document has exactly that entry.
        let stored = ControlDoc::parse(&store.doc.lock().await.0).unwrap();
        assert!(stored.is_current("t3", &a.client, ea));
        clock.fetch_add(10, Ordering::Relaxed);
        let ex = b.take(&c, "t3", &x).await.unwrap();
        assert!(ex > ea && c.is_current("t3", &x, ex) && !c.is_current("t3", &a, ea), "the old holder's input and resize are refused at once");
        assert!(c.holds("t3", &a, ea), "but it keeps its core channel until the take is announced");
        b.announce(&c, "t3", Some(ex));
        assert!(rx.has_changed().unwrap());
        assert!(!c.holds("t3", &a, ea), "announced: the old holder demotes");
        assert!(c.info("t3", Some(&x)).holder.unwrap().you);
        assert!(!c.info("t3", Some(&a)).holder.unwrap().you);
        // Bus: lease events for the grant and the take.
        assert!(b.bus.head() >= 2);
    }

    #[tokio::test]
    async fn a_take_is_announced_after_its_stream_or_2_s_and_only_for_its_address() {
        let clock = Arc::new(AtomicU64::new(1_764_000_000_000));
        let (b, _store, c) = book(clock.clone());
        let (a, x) = (ident(1, "0011aabb"), ident(2, "0011aabb"));
        let ea = b.decide(&c, "t3", &a, Want::Auto, None, None).await.unwrap().epoch.unwrap();
        b.announce(&c, "t3", Some(ea));
        let mut rx = c.subscribe();
        rx.mark_unchanged();
        let ex = b.take(&c, "t3", &x).await.unwrap();
        // The core's doc event for that write arrives (refresh) and the ticker runs: neither
        // demotes the old holder yet.
        b.refresh(CORE).await.unwrap();
        b.tick().await;
        assert!(c.shown().doc.is_current("t3", &a.client, ea), "not announced before the taker controls");
        assert!(c.is_current("t3", &x, ex) && !c.is_current("t3", &a, ea), "input is gated at once");
        // A take of another terminal of the same core, announced by its own stream, does not
        // announce t3's.
        let e5 = b.take(&c, "t5", &a).await.unwrap();
        b.announce(&c, "t5", Some(e5));
        let shown = c.shown();
        assert!(shown.doc.is_current("t5", &a.client, e5) && shown.doc.is_current("t3", &a.client, ea), "t5 announced, t3 still pending");
        // An announcement for a stale epoch of t3 leaves the pending take alone.
        b.announce(&c, "t3", Some(ea));
        assert!(c.shown().doc.is_current("t3", &a.client, ea));
        b.announce(&c, "t3", Some(ex));
        assert!(c.shown().doc.is_current("t3", &x.client, ex));
        // A grant nobody announces is announced by the ticker after 2 s.
        let ea2 = b.take(&c, "t3", &a).await.unwrap();
        clock.fetch_add(ANNOUNCE_GRACE_MS - 1, Ordering::Relaxed);
        b.tick().await;
        assert!(c.shown().doc.is_current("t3", &x.client, ex));
        clock.fetch_add(1, Ordering::Relaxed);
        b.tick().await;
        assert!(c.shown().doc.is_current("t3", &a.client, ea2));
    }

    #[tokio::test]
    async fn resume_with_the_current_epoch_keeps_the_lease_without_a_write() {
        let clock = Arc::new(AtomicU64::new(1_764_000_000_000));
        let (b, store, c) = book(clock);
        let a = ident(1, "0011aabb");
        let e = b.decide(&c, "t1", &a, Want::Auto, None, None).await.unwrap().epoch.unwrap();
        let sets = store.sets.load(Ordering::Relaxed);
        let k = b.decide(&c, "t1", &a, Want::Auto, Some(e), None).await.unwrap();
        assert_eq!((k.mode, k.epoch, k.wrote), (StreamMode::Control, Some(e), false));
        assert_eq!(store.sets.load(Ordering::Relaxed), sets, "no write");
        // Without the epoch (or from another Hub session) it observes; an explicit take writes.
        assert_eq!(b.decide(&c, "t1", &a, Want::Auto, None, None).await.unwrap().mode, StreamMode::Observe);
        assert_eq!(b.decide(&c, "t1", &ident(1, "ffffffff"), Want::Auto, Some(e), None).await.unwrap().mode, StreamMode::Observe);
    }

    #[tokio::test]
    async fn fifty_take_races_leave_exactly_one_holder_with_increasing_epochs() {
        let clock = Arc::new(AtomicU64::new(1_764_000_000_000));
        let (b, store, c) = book(clock.clone());
        let b = Arc::new(b);
        let (x, y) = (ident(1, "0011aabb"), ident(2, "22334455"));
        let mut last = 0;
        for _ in 0..50 {
            let (b1, b2, c1, c2, x1, y1) = (b.clone(), b.clone(), c.clone(), c.clone(), x.clone(), y.clone());
            let (r1, r2) = tokio::join!(tokio::spawn(async move { b1.take(&c1, "t7", &x1).await }), tokio::spawn(async move { b2.take(&c2, "t7", &y1).await }));
            let (e1, e2) = (r1.unwrap().unwrap(), r2.unwrap().unwrap());
            assert_ne!(e1, e2);
            let holders = [(&x, e1), (&y, e2)].iter().filter(|(w, e)| c.is_current("t7", w, *e)).count();
            assert_eq!(holders, 1, "exactly one holds");
            let doc = ControlDoc::parse(&store.doc.lock().await.0).unwrap();
            let e = doc.entry("t7").unwrap();
            assert!(e.epoch > last && e.epoch == e1.max(e2), "epochs strictly increase");
            last = e.epoch;
            clock.fetch_add(1, Ordering::Relaxed);
        }
    }

    #[tokio::test]
    async fn another_writer_in_between_is_a_cas_conflict_and_the_intent_is_re_applied() {
        let clock = Arc::new(AtomicU64::new(1_000_000));
        let (b, store, c) = book(clock);
        let other = ident(9, "99999999");
        let theirs = lease::take(&ControlDoc::default(), "t2", other.holder(), 2_000_000, |_| true).unwrap().doc;
        store.interfere.lock().unwrap().push(theirs.to_value());
        let a = ident(1, "0011aabb");
        let e = b.take(&c, "t1", &a).await.unwrap();
        let doc = ControlDoc::parse(&store.doc.lock().await.0).unwrap();
        assert!(doc.is_current("t1", &a.client, e) && doc.entry("t2").is_some(), "both writes survive");
        assert!(e > 2_000_000, "the epoch follows the other writer's");
        // The auto rule re-decides on the fresh document: t2 is held, so observe.
        assert_eq!(b.decide(&c, "t2", &a, Want::Auto, None, None).await.unwrap().mode, StreamMode::Observe);
    }

    #[tokio::test]
    async fn release_needs_the_holder_and_expiry_waits_30_s_after_the_last_control_stream() {
        let clock = Arc::new(AtomicU64::new(1_764_000_000_000));
        let (b, store, c) = book(clock.clone());
        let a = ident(1, "0011aabb");
        let e = b.decide(&c, "t1", &a, Want::Auto, None, None).await.unwrap().epoch.unwrap();
        b.control_opened(&c, "t1", &a);
        assert!(b.release(&c, "t1", &ident(1, "ffffffff"), e).await.is_err(), "same client id, other session");
        assert!(b.release(&c, "t1", &a, e - 1).await.is_err(), "stale epoch");
        clock.fetch_add(120_000, Ordering::Relaxed);
        b.tick().await;
        assert!(c.is_current("t1", &a, e), "an open control stream keeps it");
        b.control_closed(&c, "t1", &a, e).await;
        clock.fetch_add(29_000, Ordering::Relaxed);
        b.tick().await;
        assert!(c.is_current("t1", &a, e), "within the grace");
        clock.fetch_add(1_000, Ordering::Relaxed);
        b.tick().await;
        assert!(c.mirror().doc.entry("t1").is_none(), "expired");
        assert!(c.shown().doc.entry("t1").is_none(), "and announced");
        assert!(ControlDoc::parse(&store.doc.lock().await.0).unwrap().terminals.is_empty());
        // Releasing by the holder removes it.
        let e2 = b.take(&c, "t1", &a).await.unwrap();
        assert!(b.release(&c, "t1", &a, e2).await.unwrap());
        assert!(!b.release(&c, "t1", &a, e2).await.unwrap(), "nothing left to release");
    }

    #[tokio::test]
    async fn a_v1_stream_releases_when_it_closes_and_entries_found_at_start_get_30_s() {
        let clock = Arc::new(AtomicU64::new(1_764_000_000_000));
        let (b, store, c) = book(clock.clone());
        let v1 = ClientIdent { v1: true, client: v1_client_id(), ..ident(5, "0011aabb") };
        let e = b.decide(&c, "t1", &v1, Want::Auto, None, None).await.unwrap().epoch.unwrap();
        b.control_opened(&c, "t1", &v1);
        b.control_closed(&c, "t1", &v1, e).await;
        assert!(c.mirror().doc.entry("t1").is_none(), "the next v1 viewer controls (M07 behaviour)");
        // A Hub restart: a new book finds an entry it did not grant; the holder has 30 s.
        let a = ident(1, "0011aabb");
        let left = lease::take(&ControlDoc::default(), "t4", a.holder(), clock.load(Ordering::Relaxed), |_| true).unwrap().doc;
        *store.doc.lock().await = (left.to_value(), 50);
        clock.fetch_add(1_000, Ordering::Relaxed);
        let b2 = LeaseBook::detached(Arc::new(Bus::new()), Arc::new(Watch::default()), Box::new({
            let k = clock.clone();
            move || k.load(Ordering::Relaxed)
        }));
        let c2 = b2.insert(CORE, CoreKind::HubContainer, Box::new(store.clone()));
        b2.refresh(CORE).await.unwrap();
        assert!(c2.mirror().loaded && c2.mirror().doc.entry("t4").is_some());
        clock.fetch_add(29_000, Ordering::Relaxed);
        b2.tick().await;
        assert!(c2.mirror().doc.entry("t4").is_some());
        clock.fetch_add(1_000, Ordering::Relaxed);
        b2.tick().await;
        assert!(c2.mirror().doc.entry("t4").is_none());
    }

    #[tokio::test]
    async fn v1_entries_an_earlier_hub_left_are_removed_on_the_first_read() {
        let clock = Arc::new(AtomicU64::new(1_764_000_000_000));
        let (v1, a) = (ClientIdent { v1: true, client: v1_client_id(), ..ident(5, "0011aabb") }, ident(1, "0011aabb"));
        assert!(is_v1_client(&v1.client) && !is_v1_client(&a.client) && ids::is_id(ids::IdKind::Client, &v1.client));
        // An earlier process granted t1 to a v1 connection and t2 to a v2 client, then crashed.
        let g = lease::take(&ControlDoc::default(), "t1", v1.holder(), clock.load(Ordering::Relaxed), |_| true).unwrap().doc;
        let g = lease::take(&g, "t2", a.holder(), clock.load(Ordering::Relaxed), |_| true).unwrap().doc;
        clock.fetch_add(5_000, Ordering::Relaxed);
        let (b, store, c) = book(clock.clone());
        *store.doc.lock().await = (g.to_value(), 9);
        // The M07 client reconnects (auto) before anything else read the document: it controls.
        let other_v1 = ClientIdent { client: v1_client_id(), ..v1.clone() };
        let d = b.decide(&c, "t1", &other_v1, Want::Auto, None, None).await.unwrap();
        assert_eq!(d.mode, StreamMode::Control, "not an observer of a lease nobody can resume");
        let stored = ControlDoc::parse(&store.doc.lock().await.0).unwrap();
        assert!(stored.is_current("t1", &other_v1.client, d.epoch.unwrap()) && stored.entry("t2").is_some(), "the v2 entry keeps its 30 s grace");
        // Entries this process grants are never removed as orphans.
        let sets = store.sets.load(Ordering::Relaxed);
        b.refresh(CORE).await.unwrap();
        assert_eq!(store.sets.load(Ordering::Relaxed), sets);
    }

    #[tokio::test]
    async fn a_flood_of_doc_events_reads_the_document_at_most_twice() {
        let clock = Arc::new(AtomicU64::new(1_764_000_000_000));
        let (b, store, c) = book(clock);
        let b = Arc::new(b);
        for _ in 0..200 {
            b.refresh_soon(CORE);
        }
        for _ in 0..200 {
            tokio::task::yield_now().await;
            if !c.refresh_busy.load(Ordering::SeqCst) {
                break;
            }
        }
        let n = store.gets.load(Ordering::Relaxed);
        assert!((1..=2).contains(&n), "{n} reads for 200 events");
        assert!(c.mirror().loaded);
        // An event after that is not lost.
        b.refresh_soon(CORE);
        for _ in 0..200 {
            tokio::task::yield_now().await;
            if !c.refresh_busy.load(Ordering::SeqCst) {
                break;
            }
        }
        assert_eq!(store.gets.load(Ordering::Relaxed), n + 1);
    }

    #[tokio::test]
    async fn an_observer_attaches_without_the_document_and_hub_ssh_leases_fall_back_to_the_hub() {
        let clock = Arc::new(AtomicU64::new(1_764_000_000_000));
        let (b, store, c) = book(clock.clone());
        store.broken.store(true, Ordering::Relaxed);
        let a = ident(1, "0011aabb");
        let d = b.decide(&c, "t1", &a, Want::Observe, None, None).await.unwrap();
        assert_eq!((d.mode, d.epoch, d.holder), (StreamMode::Observe, None, None), "watching never needs rea.control");
        assert!(b.decide(&c, "t1", &a, Want::Auto, None, None).await.is_err(), "the Hub container core's leases are not decided blind");
        // A Hub-SSH machine whose core cannot serve doc.*: cooperative leases kept by the Hub.
        let (b, store, c) = book_of(clock.clone(), CoreKind::HubSsh, Arc::new(Watch::default()));
        store.broken.store(true, Ordering::Relaxed);
        let x = ident(2, "0011aabb");
        let d = b.decide(&c, "t1", &a, Want::Auto, None, None).await.unwrap();
        assert_eq!(d.mode, StreamMode::Control);
        assert!(c.is_current("t1", &a, d.epoch.unwrap()) && !c.enforced());
        assert_eq!(b.decide(&c, "t1", &x, Want::Auto, None, None).await.unwrap().mode, StreamMode::Observe);
        let ex = b.take(&c, "t1", &x).await.unwrap();
        assert!(c.is_current("t1", &x, ex));
        assert!(b.release(&c, "t1", &x, ex).await.unwrap());
    }

    #[tokio::test]
    async fn a_new_grant_survives_pruning_until_the_watcher_lists_its_terminal() {
        let clock = Arc::new(AtomicU64::new(1_764_000_000_000));
        let watch = Arc::new(Watch::default());
        watch.set_core(CORE, "mc_x", None, true);
        let f = |a: &str| rea_protocol::wire_connector::TerminalFacts::from_core(&json!({"address": a, "state": "live", "pid": 7, "created_ms": 1, "cwd": "/", "argv": ["sh"], "cols": 80, "rows": 24, "labels": {}})).unwrap();
        watch.replace_terminals(CORE, vec![f("t1")]);
        let (b, store, c) = book_of(clock.clone(), CoreKind::HubContainer, watch);
        let (a, x) = (ident(1, "0011aabb"), ident(2, "0011aabb"));
        // t9 was just started: granted before the watcher saw its `created` event.
        let e9 = b.take(&c, "t9", &a).await.unwrap();
        // Another write lands meanwhile: t9 is kept.
        b.take(&c, "t1", &x).await.unwrap();
        assert!(ControlDoc::parse(&store.doc.lock().await.0).unwrap().is_current("t9", &a.client, e9));
        // Long after, an entry of a terminal the watcher does not list is pruned.
        clock.fetch_add(PRUNE_GRACE_MS, Ordering::Relaxed);
        b.take(&c, "t1", &a).await.unwrap();
        assert!(ControlDoc::parse(&store.doc.lock().await.0).unwrap().entry("t9").is_none());
    }

    #[tokio::test]
    async fn a_malformed_document_is_repaired_by_the_next_write() {
        let clock = Arc::new(AtomicU64::new(1_764_000_000_000));
        let (b, store, c) = book(clock);
        *store.doc.lock().await = (json!({"v": 1, "epoch": 3, "junk": true, "terminals": {"bad/t1": {}, "t2": "x"}}), 7);
        let a = ident(1, "0011aabb");
        let e = b.take(&c, "t5", &a).await.unwrap();
        let (v, ver) = store.doc.lock().await.clone();
        let doc = ControlDoc::parse(&v).expect("strictly valid again");
        assert!(doc.is_current("t5", &a.client, e) && ver == 8 && v.get("junk").is_none());
    }
}
