//! The Hub's own core as the sync bus sees it (M08 slice S5; contract components "core watcher",
//! docs/HUB-ARCHITECTURE.md "Core watcher, bus and leases").
//!
//! - One unfiltered `events.subscribe` on the Hub core, re-subscribed after any loss (backoff
//!   0.5 s up to 30 s). Its snapshot and every `missed` snapshot are diffed against what the Hub
//!   holds, so clients get exactly the changes.
//! - Terminal events of the Hub core and of its Hub-SSH machines (events carrying `machine`)
//!   update the terminal facts and are published as `terminals` events: lifecycle, status and turn
//!   at once, title/size/foreground at most 4 per second per terminal. Status events are stamped
//!   from `terminal.get` (contract amendment: core status events carry no `status_ms`).
//! - Doc events: `herdr-app` is re-read 100 ms after the last event (`workspaces` events carry
//!   only the version; clients GET the document), `rea.control` goes to the LeaseBook (at most one
//!   re-read per core at a time, TM-21). A `missed` re-reads every document.
//! - `machine.list` every 5 s: registry rows for the Hub-SSH machines (machines.rs) and their
//!   states, published as `machines` events. The core emits no machine-state events. A line is
//!   bound to its row (alias → core) only when the row is not held: an alias that answers with
//!   another core id, or a returning forgotten core, is never bound until the owner acts (TM-08),
//!   so nothing of that core reaches the sync state, the workspace cache or `rea.control`. When an
//!   alias leaves `machine.list` (or is held), its core goes offline and its terminals and inbox
//!   items are removed; when a line comes online its terminals are read again.
//!
//! [`Watch`] holds the result in memory only (rebuilt from the core after a restart).

use crate::bus::Bus;
use crate::core::Core;
use crate::machines::{self, HubCoreFacts, SshLine, SshUpsert};
use crate::{AppState, db};
use rea_protocol::hc::{EventItem, error_kind};
use rea_protocol::wire_connector::{Adapter, CoreEvent, CoreLine, EvKind, TerminalFacts, project_event};
use rea_protocol::wire_sync::{InboxItem, LeaseInfo, MachineState, TerminalView, Topic, WorkspaceSummary};
use rea_protocol::lease::ControlDoc;
use rea_protocol::wire_sync::{HolderKindView, LeaseHolder, LeaseView};
use rea_protocol::{HERDR_APP_DOC, REA_CONTROL_DOC, herdr_app, ids, limits};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

/// One Hub-owned core: the Hub container core (`on: None`) or a Hub-SSH machine.
#[derive(Clone, Debug, Default)]
pub struct OwnedCore {
    pub machine_id: String,
    pub on: Option<String>,
    pub online: bool,
    /// Terminals read at least once (until then nothing is pruned as "not live").
    pub known: bool,
    pub terminals: BTreeMap<String, TerminalFacts>,
    pub layout: Arc<Value>,
    pub layout_version: u64,
    pub layout_read: bool,
    /// Why the document is not editable (validation code), if it is not.
    pub read_only_reason: Option<String>,
    pub fetched_ms: u64,
    /// A desktop's core reached through its connector link (S7): the connector is the lease
    /// arbiter, the Hub only mirrors its `rea.control` ([`OwnedCore::control`]).
    pub connector: bool,
    /// The connector's `rea.control`, as last forwarded (connector cores only).
    pub control: ControlDoc,
    /// The desktop follows `rea.control` (connector cores; Hub-owned cores ignore it).
    pub enforced: bool,
    /// The connector's policy refuses layout edits (capability `layout_edit` off, S8): the
    /// workspace is shown read-only. Always false for Hub-owned cores.
    pub layout_locked: bool,
    /// The verified answer adapters the connector listed in its hello (S11; none in release
    /// builds). Hub-owned cores have none.
    pub adapters: Vec<Adapter>,
    /// The connector's policy allows answers (remote access, `agent_answer` and `control`).
    pub answers: bool,
}

impl OwnedCore {
    /// Approve/Deny may be offered for this terminal (ADR-18): a connector core whose policy
    /// allows answers and whose adapters match the terminal's 7501 report.
    pub fn answerable(&self, f: &TerminalFacts) -> bool {
        self.connector && self.answers && rea_protocol::wire_connector::adapter_for(&self.adapters, f.status.as_ref()).is_some()
    }
}

#[derive(Default)]
struct WatchState {
    hub_core: Option<String>,
    cores: BTreeMap<String, OwnedCore>,
    aliases: BTreeMap<String, String>,
    /// Terminal ref → its current inbox item id.
    inbox: BTreeMap<String, String>,
    /// Inbox item id → core id, for the items of connector cores whose link is gone (S11): an
    /// answer or Mark seen to one of them is `503 machine_offline`, not a changed prompt. Cleared
    /// when that core's link binds again; at most [`OFFLINE_ITEMS_MAX`].
    offline_items: BTreeMap<String, String>,
}

/// Remembered inbox items of offline machines, at most.
const OFFLINE_ITEMS_MAX: usize = 4096;

/// What the Hub knows of its own cores, in memory.
#[derive(Default)]
pub struct Watch {
    inner: Mutex<WatchState>,
    /// Wakes the watcher for a `machine.list` poll before its 5 s tick (S13: a machine the owner
    /// just added is bound at once).
    poll: tokio::sync::Notify,
    /// S13 review: alias changes on the Hub core being decided (an add whose core is checked
    /// before it is kept, a rebind adding an alias again): (epoch, in flight). The epoch moves at
    /// every start and end, so a poll can tell whether its `machine.list` overlapped one.
    alias_changes: Mutex<(u64, usize)>,
    /// Aliases the Hub added and could not remove again (the undo's `machine.rm` failed): a row
    /// made of one waits for the owner's review. Dropped once the alias leaves `machine.list`.
    held_aliases: Mutex<BTreeSet<String>>,
    /// S14 review round 4: every alias the Hub core lists, with the core it answers with, whatever
    /// the watcher made of the line (a row's alias, a held one, another route's core, a second
    /// alias of one core): what the M07 routes check an alias against
    /// ([`crate::endpoint::alias_route`]). A settled poll replaces it; another adds to it.
    listed_aliases: Mutex<BTreeMap<String, String>>,
}

/// An alias change on the Hub core under way ([`Watch::alias_change`]); it ends when dropped.
pub struct AliasChange<'a> {
    watch: &'a Watch,
}

impl Drop for AliasChange<'_> {
    fn drop(&mut self) {
        let mut c = self.watch.alias_changes.lock().unwrap_or_else(|p| p.into_inner());
        c.0 += 1;
        c.1 = c.1.saturating_sub(1);
    }
}

/// Aliases held for review, at most.
const HELD_ALIASES_MAX: usize = 64;

impl Watch {
    fn lock(&self) -> std::sync::MutexGuard<'_, WatchState> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// The Hub container core's id and machine id.
    pub fn hub(&self) -> Option<(String, String)> {
        let s = self.lock();
        let id = s.hub_core.clone()?;
        let m = s.cores.get(&id)?.machine_id.clone();
        Some((id, m))
    }

    /// (machine_id, on) of a Hub-owned core.
    pub fn route(&self, core_id: &str) -> Option<(String, Option<String>)> {
        self.lock().cores.get(core_id).map(|c| (c.machine_id.clone(), c.on.clone()))
    }

    /// The core id of a Hub-owned machine, and its alias for `hub-ssh`.
    pub fn machine_core(&self, machine_id: &str) -> Option<(String, Option<String>)> {
        self.lock().cores.iter().find(|(_, c)| c.machine_id == machine_id).map(|(id, c)| (id.clone(), c.on.clone()))
    }

    pub fn alias_core(&self, alias: &str) -> Option<String> {
        self.lock().aliases.get(alias).cloned()
    }

    pub fn online(&self, core_id: &str) -> bool {
        self.lock().cores.get(core_id).is_some_and(|c| c.online)
    }

    /// The live terminals of a core, None until they were read once.
    pub fn live(&self, core_id: &str) -> Option<BTreeSet<String>> {
        let s = self.lock();
        let c = s.cores.get(core_id).filter(|c| c.known)?;
        Some(c.terminals.iter().filter(|(_, f)| f.state != "finished").map(|(a, _)| a.clone()).collect())
    }

    pub fn facts(&self, core_id: &str, address: &str) -> Option<TerminalFacts> {
        self.lock().cores.get(core_id)?.terminals.get(address).cloned()
    }

    /// The terminal is in a pane of its core's `herdr-app`.
    pub fn in_layout(&self, core_id: &str, address: &str) -> bool {
        self.lock().cores.get(core_id).is_some_and(|c| herdr_app::is_placed(&c.layout, address))
    }

    /// The client view of one terminal with the given lease.
    pub fn view(&self, core_id: &str, address: &str, lease: LeaseInfo) -> Option<TerminalView> {
        let s = self.lock();
        let c = s.cores.get(core_id)?;
        let f = c.terminals.get(address)?;
        Some(TerminalView::from_facts(f, &c.machine_id, core_id, &c.layout, lease))
    }

    /// Every terminal of every Hub-owned core: (core_id, address).
    pub fn terminal_refs(&self) -> Vec<(String, String)> {
        self.lock().cores.iter().flat_map(|(id, c)| c.terminals.keys().map(move |a| (id.clone(), a.clone()))).collect()
    }

    pub fn core(&self, core_id: &str) -> Option<OwnedCore> {
        self.lock().cores.get(core_id).cloned()
    }

    /// Every Hub-owned core id.
    pub fn core_ids(&self) -> Vec<String> {
        self.lock().cores.keys().cloned().collect()
    }

    /// The Hub-SSH cores whose line is connected.
    pub fn ssh_cores_online(&self) -> Vec<String> {
        self.lock().cores.iter().filter(|(_, c)| c.on.is_some() && c.online).map(|(id, _)| id.clone()).collect()
    }

    fn summary(core_id: &str, c: &OwnedCore) -> WorkspaceSummary {
        WorkspaceSummary { core_id: core_id.to_owned(), version: c.layout_version, stale: !c.online || !c.layout_read, editable: c.online && c.layout_read && c.read_only_reason.is_none() && !c.layout_locked }
    }

    /// `workspaces` of the snapshot: machine_id → summary.
    pub fn workspaces(&self) -> BTreeMap<String, WorkspaceSummary> {
        self.lock().cores.iter().map(|(id, c)| (c.machine_id.clone(), Self::summary(id, c))).collect()
    }

    pub fn workspace(&self, core_id: &str) -> Option<(String, WorkspaceSummary)> {
        self.lock().cores.get(core_id).map(|c| (c.machine_id.clone(), Self::summary(core_id, c)))
    }

    /// The inbox items of every terminal the Hub knows (Approve/Deny only where
    /// [`OwnedCore::answerable`]; never on Hub-owned cores, which have no verified adapters).
    pub fn inbox(&self) -> Vec<InboxItem> {
        let s = self.lock();
        let mut out = Vec::new();
        for (id, c) in &s.cores {
            for f in c.terminals.values() {
                let space = herdr_app::locate_terminal(&c.layout, &f.address).map(|l| l.space_id);
                if let Some(item) = rea_protocol::wire_sync::inbox_item(f, &c.machine_id, id, space.as_deref(), c.answerable(f)) {
                    out.push(item);
                }
            }
        }
        out
    }

    // ---- connector cores (S7) ---------------------------------------------------------------

    /// A connector link bound `core_id` to `machine_id` (the desktop's own core), with the
    /// adapters of its hello and whether its policy allows answers. True when the adapters or
    /// the answers setting changed (the inbox items of that core change their actions).
    pub fn set_connector_core(&self, core_id: &str, machine_id: &str, enforced: bool, layout_edit: bool, adapters: &[Adapter], answers: bool) -> bool {
        let mut s = self.lock();
        let c = s.cores.entry(core_id.to_owned()).or_default();
        c.machine_id = machine_id.to_owned();
        c.on = None;
        c.connector = true;
        c.enforced = enforced;
        c.layout_locked = !layout_edit;
        let changed = c.adapters != adapters || c.answers != answers;
        c.adapters = adapters.to_vec();
        c.answers = answers;
        // Its link is back: its items are current again (or gone for real).
        s.offline_items.retain(|_, core| core != core_id);
        changed
    }

    /// The connector's policy changed whether answers are allowed. True when it changed (every
    /// inbox item of that core is published again: its actions changed).
    pub fn set_answers(&self, core_id: &str, answers: bool) -> bool {
        let mut s = self.lock();
        match s.cores.get_mut(core_id).filter(|c| c.connector) {
            Some(c) if c.answers != answers => {
                c.answers = answers;
                true
            }
            _ => false,
        }
    }

    /// A connector core's link is gone: its inbox items are remembered as offline (their
    /// terminals leave the sync state until the next snapshot).
    pub fn inbox_offline(&self, core_id: &str) {
        let mut s = self.lock();
        let prefix = format!("{core_id}/");
        let ids: Vec<String> = s.inbox.iter().filter(|(k, _)| k.starts_with(&prefix)).map(|(_, v)| v.clone()).collect();
        for id in ids {
            if s.offline_items.len() >= OFFLINE_ITEMS_MAX
                && let Some(first) = s.offline_items.keys().next().cloned()
            {
                s.offline_items.remove(&first);
            }
            s.offline_items.insert(id, core_id.to_owned());
        }
    }

    /// The core of an inbox item that left with its machine's link (see [`Self::inbox_offline`]).
    pub fn offline_item(&self, id: &str) -> Option<String> {
        self.lock().offline_items.get(id).cloned()
    }

    /// The terminal ref (core_id, address) of a current inbox item id.
    pub fn inbox_ref(&self, id: &str) -> Option<(String, String)> {
        let s = self.lock();
        let (key, _) = s.inbox.iter().find(|(_, v)| v.as_str() == id)?;
        let (core, address) = key.split_once('/')?;
        Some((core.to_owned(), address.to_owned()))
    }

    /// The connector's policy changed `layout_edit` (policy.changed). True when the workspace
    /// summary changed.
    pub fn set_layout_edit(&self, core_id: &str, layout_edit: bool) -> bool {
        let mut s = self.lock();
        match s.cores.get_mut(core_id).filter(|c| c.connector) {
            Some(c) if c.layout_locked == layout_edit => {
                c.layout_locked = !layout_edit;
                true
            }
            _ => false,
        }
    }

    /// Asks the watcher for a `machine.list` poll now.
    pub fn poll_soon(&self) {
        self.poll.notify_one();
    }

    /// Starts an alias change on the Hub core: until the guard drops (and for every poll whose
    /// `machine.list` overlapped it), lines of aliases no registry row has are left for a later
    /// poll, so a line the change may still remove never becomes a row (S13 review).
    pub fn alias_change(&self) -> AliasChange<'_> {
        let mut c = self.alias_changes.lock().unwrap_or_else(|p| p.into_inner());
        c.0 += 1;
        c.1 += 1;
        AliasChange { watch: self }
    }

    /// The alias change epoch, read before a `machine.list`.
    pub fn alias_epoch(&self) -> u64 {
        self.alias_changes.lock().unwrap_or_else(|p| p.into_inner()).0
    }

    /// No alias change was under way at any time since `epoch` was read.
    pub fn aliases_settled(&self, epoch: u64) -> bool {
        let c = self.alias_changes.lock().unwrap_or_else(|p| p.into_inner());
        c.1 == 0 && c.0 == epoch
    }

    /// An alias the Hub could not remove again: a row made of it waits for the owner's review.
    pub fn hold_alias(&self, alias: &str) {
        let mut h = self.held_aliases.lock().unwrap_or_else(|p| p.into_inner());
        if h.len() < HELD_ALIASES_MAX {
            h.insert(alias.to_owned());
        }
    }

    pub fn alias_held(&self, alias: &str) -> bool {
        self.held_aliases.lock().unwrap_or_else(|p| p.into_inner()).contains(alias)
    }

    /// The core the Hub core last listed `alias` with ([`Watch::listed_aliases`]).
    pub fn listed_core(&self, alias: &str) -> Option<String> {
        self.listed_aliases.lock().unwrap_or_else(|p| p.into_inner()).get(alias).cloned()
    }

    /// Records the aliases of one `machine.list`: `settled`, they are all of them.
    fn set_listed(&self, lines: &[SshLine], settled: bool) {
        let mut m = self.listed_aliases.lock().unwrap_or_else(|p| p.into_inner());
        if settled {
            m.clear();
        }
        for l in lines {
            m.insert(l.alias.clone(), l.core_id.clone());
        }
    }

    /// Held aliases the Hub core no longer lists are dropped.
    fn keep_held_aliases(&self, listed: &BTreeSet<&str>) {
        self.held_aliases.lock().unwrap_or_else(|p| p.into_inner()).retain(|a| listed.contains(a.as_str()));
    }

    /// Drops a core the Hub no longer routes (its machine was forgotten, merged or rebound), with
    /// any alias that led to it; never the Hub's own core. True when it was known.
    pub fn forget_core(&self, core_id: &str) -> bool {
        let mut s = self.lock();
        if s.hub_core.as_deref() == Some(core_id) {
            return false;
        }
        s.aliases.retain(|_, c| c != core_id);
        s.cores.remove(core_id).is_some()
    }

    /// Drops a connector core the Hub no longer routes (its machine was rebound to a new core).
    pub fn forget_connector_core(&self, core_id: &str) -> bool {
        let mut s = self.lock();
        if s.cores.get(core_id).is_some_and(|c| c.connector) {
            s.cores.remove(core_id);
            return true;
        }
        false
    }

    /// Whether `core_id` is a desktop core reached through a connector.
    pub fn is_connector(&self, core_id: &str) -> bool {
        self.lock().cores.get(core_id).is_some_and(|c| c.connector)
    }

    /// The cores the Hub watches itself (its container core and its Hub-SSH machines).
    pub fn hub_owned_core_ids(&self) -> Vec<String> {
        self.lock().cores.iter().filter(|(_, c)| !c.connector).map(|(id, _)| id.clone()).collect()
    }

    /// Stores a connector core's `rea.control`; returns the addresses whose entry changed.
    pub fn set_control(&self, core_id: &str, doc: ControlDoc) -> Vec<String> {
        let mut s = self.lock();
        let Some(c) = s.cores.get_mut(core_id).filter(|c| c.connector) else { return Vec::new() };
        let addrs: BTreeSet<String> = c.control.terminals.keys().chain(doc.terminals.keys()).cloned().collect();
        let changed = addrs.into_iter().filter(|a| c.control.entry(a) != doc.entry(a)).collect();
        c.control = doc;
        changed
    }

    /// The lease of a connector terminal as clients see it, with the holder's session tag.
    pub fn connector_lease(&self, core_id: &str, address: &str) -> Option<(LeaseInfo, Option<String>)> {
        let s = self.lock();
        let c = s.cores.get(core_id).filter(|c| c.connector)?;
        Some(match c.control.entry(address) {
            Some(e) => (
                LeaseInfo { holder: Some(LeaseHolder { label: e.holder.label.clone(), kind: HolderKindView::Remote, you: false }), epoch: Some(e.epoch), enforced: c.enforced },
                Some(e.holder.session.clone()),
            ),
            None => (LeaseInfo { holder: None, epoch: None, enforced: c.enforced }, None),
        })
    }

    /// Every held lease of every connector core (the snapshot's `leases`), with the holder's
    /// session tag.
    pub fn connector_leases(&self) -> Vec<(LeaseView, String)> {
        let s = self.lock();
        let mut out = Vec::new();
        for (id, c) in s.cores.iter().filter(|(_, c)| c.connector) {
            for (addr, e) in &c.control.terminals {
                let holder = Some(LeaseHolder { label: e.holder.label.clone(), kind: HolderKindView::Remote, you: false });
                out.push((LeaseView { terminal_ref: format!("{id}/{addr}"), holder, epoch: Some(e.epoch), enforced: c.enforced }, e.holder.session.clone()));
            }
        }
        out
    }

    // ---- changes (the watcher) ----------------------------------------------------------------

    pub fn set_core(&self, core_id: &str, machine_id: &str, on: Option<&str>, hub: bool) {
        let mut s = self.lock();
        if hub {
            s.hub_core = Some(core_id.to_owned());
        }
        if let Some(a) = on {
            // One alias per Hub-SSH core and one core per alias (a renamed alias drops the old).
            s.aliases.retain(|alias, id| (alias != a || id == core_id) && (alias == a || id != core_id));
            s.aliases.insert(a.to_owned(), core_id.to_owned());
        }
        let c = s.cores.entry(core_id.to_owned()).or_default();
        c.machine_id = machine_id.to_owned();
        c.on = on.map(str::to_owned);
    }

    pub fn forget_alias(&self, alias: &str) {
        self.lock().aliases.remove(alias);
    }

    /// Sets a core's online flag; true when it changed.
    pub fn set_online(&self, core_id: &str, online: bool) -> bool {
        let mut s = self.lock();
        match s.cores.get_mut(core_id) {
            Some(c) if c.online != online => {
                c.online = online;
                true
            }
            _ => false,
        }
    }

    /// Replaces a core's terminals with a snapshot: (changed or new, removed).
    pub fn replace_terminals(&self, core_id: &str, list: Vec<TerminalFacts>) -> (Vec<String>, Vec<String>) {
        let mut s = self.lock();
        let Some(c) = s.cores.get_mut(core_id) else { return (Vec::new(), Vec::new()) };
        let new: BTreeMap<String, TerminalFacts> = list.into_iter().map(|f| (f.address.clone(), f)).collect();
        let removed: Vec<String> = c.terminals.keys().filter(|a| !new.contains_key(*a)).cloned().collect();
        let changed: Vec<String> = new.iter().filter(|(a, f)| c.terminals.get(*a) != Some(f)).map(|(a, _)| a.clone()).collect();
        c.terminals = new;
        c.known = true;
        (changed, removed)
    }

    /// Inserts or replaces one terminal; true when it changed.
    pub fn upsert_terminal(&self, core_id: &str, f: TerminalFacts) -> bool {
        let mut s = self.lock();
        let Some(c) = s.cores.get_mut(core_id) else { return false };
        if c.terminals.get(&f.address) == Some(&f) {
            return false;
        }
        c.terminals.insert(f.address.clone(), f);
        true
    }

    /// [`Self::upsert_terminal`] for a connector core, which holds at most `cap` terminals: a new
    /// address beyond it is refused (None) and nothing changes.
    pub fn upsert_terminal_capped(&self, core_id: &str, f: TerminalFacts, cap: usize) -> Option<bool> {
        let mut s = self.lock();
        let Some(c) = s.cores.get_mut(core_id) else { return Some(false) };
        if c.terminals.get(&f.address) == Some(&f) {
            return Some(false);
        }
        if !c.terminals.contains_key(&f.address) && c.terminals.len() >= cap {
            return None;
        }
        c.terminals.insert(f.address.clone(), f);
        Some(true)
    }

    /// Changes one known terminal; true when it changed.
    pub fn update_terminal(&self, core_id: &str, address: &str, change: impl FnOnce(&mut TerminalFacts)) -> bool {
        let mut s = self.lock();
        let Some(f) = s.cores.get_mut(core_id).and_then(|c| c.terminals.get_mut(address)) else { return false };
        let before = f.clone();
        change(f);
        *f != before
    }

    pub fn remove_terminal(&self, core_id: &str, address: &str) -> bool {
        self.lock().cores.get_mut(core_id).is_some_and(|c| c.terminals.remove(address).is_some())
    }

    /// Stores a read of `herdr-app`; true when the version or editability changed.
    pub fn set_layout(&self, core_id: &str, value: Value, version: u64, read_only_reason: Option<String>, now: u64) -> bool {
        let mut s = self.lock();
        let Some(c) = s.cores.get_mut(core_id) else { return false };
        let changed = !c.layout_read || c.layout_version != version || c.read_only_reason != read_only_reason;
        c.layout = Arc::new(value);
        c.layout_version = version;
        c.read_only_reason = read_only_reason;
        c.layout_read = true;
        c.fetched_ms = now;
        changed
    }

    /// Records the inbox item id of a terminal; returns the id it replaces (to delete).
    fn set_inbox(&self, key: &str, id: Option<&str>) -> Option<String> {
        let mut s = self.lock();
        let old = match id {
            Some(i) => s.inbox.insert(key.to_owned(), i.to_owned()),
            None => s.inbox.remove(key),
        };
        old.filter(|o| Some(o.as_str()) != id)
    }
}

// ---- publishing ----------------------------------------------------------------------------------

/// Publishes one terminal's view (and its inbox item) on the bus.
pub fn publish_terminal(st: &AppState, core_id: &str, address: &str) {
    let key = format!("{core_id}/{address}");
    let (info, holder) = st.leases.info(core_id, address);
    let Some(view) = st.watch.view(core_id, address, info) else { return };
    st.bus.upsert(Topic::Terminals, &key, None, serde_json::to_value(&view).expect("serializable"), holder);
    let item = st.watch.core(core_id).and_then(|c| {
        let f = c.terminals.get(address)?;
        rea_protocol::wire_sync::inbox_item(f, &c.machine_id, core_id, view.space_id.as_deref(), c.answerable(f))
    });
    if let Some(old) = st.watch.set_inbox(&key, item.as_ref().map(|i| i.id.as_str())) {
        st.bus.delete(Topic::Inbox, &old);
    }
    if let Some(i) = item {
        let id = i.id.clone();
        st.bus.upsert(Topic::Inbox, &id, None, serde_json::to_value(i).expect("serializable"), None);
    }
}

pub fn publish_removed(st: &AppState, core_id: &str, address: &str) {
    let key = format!("{core_id}/{address}");
    st.bus.delete(Topic::Terminals, &key);
    if let Some(old) = st.watch.set_inbox(&key, None) {
        st.bus.delete(Topic::Inbox, &old);
    }
}

pub fn publish_workspace(bus: &Bus, watch: &Watch, core_id: &str) {
    if let Some((machine_id, s)) = watch.workspace(core_id) {
        let v = json!({"machine_id": machine_id, "core_id": s.core_id, "version": s.version, "stale": s.stale, "editable": s.editable});
        bus.upsert(Topic::Workspaces, &machine_id, Some(s.version), v, None);
    }
}

pub fn publish_machine(st: &AppState, machine_id: &str) {
    let row = machines::get(&st.db.lock(), machine_id);
    match row {
        Ok(Some(m)) if m.deleted.is_none() => {
            let rev = m.rev;
            st.bus.upsert(Topic::Machines, machine_id, Some(rev), serde_json::to_value(m.view()).expect("serializable"), None);
        }
        Ok(_) => {
            st.bus.delete(Topic::Machines, machine_id);
        }
        Err(e) => tracing::warn!("machine {machine_id}: {e:#}"),
    }
}

// ---- the watcher ---------------------------------------------------------------------------------

/// A record or event of a Hub-SSH machine as if it were local: `machine` removed and
/// `<alias>/tN` addresses cut to `tN`.
pub fn localize(v: &Value, alias: &str) -> Value {
    let mut v = v.clone();
    let cut = |s: &str| s.strip_prefix(alias).and_then(|r| r.strip_prefix('/')).map(str::to_owned);
    if let Some(o) = v.as_object_mut() {
        o.remove("machine");
        for k in ["terminal", "address"] {
            if let Some(t) = o.get(k).and_then(Value::as_str).and_then(cut) {
                o.insert(k.into(), json!(t));
            }
        }
        if let Some(d) = o.get_mut("data").and_then(Value::as_object_mut) {
            d.remove("machine");
            if let Some(t) = d.get("address").and_then(Value::as_str).and_then(cut) {
                d.insert("address".into(), json!(t));
            }
        }
    }
    v
}

/// The alias of a Hub-SSH record (`machine` field, or an `<alias>/tN` address); None for local.
pub fn alias_of(record: &Value) -> Option<String> {
    if let Some(m) = record.get("machine").and_then(Value::as_str) {
        return Some(m.to_owned());
    }
    let a = record.get("address").or_else(|| record.get("terminal")).and_then(Value::as_str)?;
    ids::parse_hub_ssh_address(a).map(|(alias, _)| alias.to_owned())
}

/// Title, size and foreground events: at most one publish per terminal every 250 ms.
#[derive(Default)]
struct Coalesce {
    last: HashMap<(String, String), Instant>,
    dirty: BTreeSet<(String, String)>,
}

const COALESCE: Duration = Duration::from_millis(1000 / limits::COALESCE_PER_SEC as u64);

impl Coalesce {
    fn now_or_later(&mut self, st: &AppState, core_id: &str, address: &str, immediate: bool) {
        let key = (core_id.to_owned(), address.to_owned());
        let due = immediate || self.last.get(&key).is_none_or(|t| t.elapsed() >= COALESCE);
        if due {
            self.dirty.remove(&key);
            self.last.insert(key, Instant::now());
            publish_terminal(st, core_id, address);
        } else {
            self.dirty.insert(key);
        }
    }

    fn flush(&mut self, st: &AppState) {
        let ready: Vec<(String, String)> = self.dirty.iter().filter(|k| self.last.get(*k).is_none_or(|t| t.elapsed() >= COALESCE)).cloned().collect();
        for k in ready {
            self.dirty.remove(&k);
            self.last.insert(k.clone(), Instant::now());
            publish_terminal(st, &k.0, &k.1);
        }
        if self.last.len() > 4096 {
            self.last.retain(|_, t| t.elapsed() < COALESCE * 4);
        }
    }
}

struct Session {
    core: Arc<Core>,
    hub_core: String,
    coalesce: Coalesce,
    /// (core_id) → when its herdr-app is due to be re-read.
    docs_due: HashMap<String, Instant>,
    cache_written: HashMap<String, Instant>,
    cache_dirty: BTreeSet<String>,
}

/// Runs the watcher for the life of the Hub.
pub fn spawn(st: AppState) {
    tokio::spawn(async move {
        let mut backoff = Duration::from_millis(limits::CORE_BACKOFF_MIN_MS);
        loop {
            let started = Instant::now();
            match session(&st).await {
                Ok(()) => {}
                Err(e) => tracing::warn!("core watcher: {e:#}"),
            }
            mark_offline(&st);
            if started.elapsed() > Duration::from_secs(60) {
                backoff = Duration::from_millis(limits::CORE_BACKOFF_MIN_MS);
            }
            tokio::time::sleep(backoff).await;
            backoff = (backoff * 2).min(Duration::from_millis(limits::CORE_BACKOFF_MAX_MS));
        }
    });
}

fn mark_offline(st: &AppState) {
    // Hub-SSH machines are reached through the Hub core: they go offline with it (connector
    // cores do not: their links are their own).
    for core_id in st.watch.hub_owned_core_ids() {
        if st.watch.set_online(&core_id, false) {
            if let Some((machine_id, _)) = st.watch.route(&core_id) {
                let why = Some("the Hub lost its core");
                if machines::set_state(&st.db.lock(), &machine_id, MachineState::Offline, why, db::now_ms()).unwrap_or(false) {
                    publish_machine(st, &machine_id);
                }
            }
            publish_workspace(&st.bus, &st.watch, &core_id);
        }
    }
}

async fn session(st: &AppState) -> anyhow::Result<()> {
    let core = st.core.get().await?;
    let core_id = core.core_id().to_owned();
    // The core's name is derived from its host name (server.status core.name).
    let core_name = core.hello.pointer("/core/name").and_then(Value::as_str).map(|n| rea_protocol::sanitize::display(n, limits::DEVICE_NAME_MAX_CHARS)).unwrap_or_default();
    let facts = HubCoreFacts {
        core_id: core_id.clone(),
        hostname: if core_name.is_empty() { db::host_name() } else { core_name.clone() },
        core_name,
        core_version: core.hello.get("version").and_then(Value::as_str).unwrap_or("").to_owned(),
    };
    let machine = {
        let mut conn = st.db.lock();
        machines::ensure_hub_container(&mut conn, &facts, &st.hub.name(), db::now_ms())?
    };
    let Some((machine_id, changed)) = machine else { anyhow::bail!("the Hub core's id is held by another machine") };
    st.watch.set_core(&core_id, &machine_id, None, true);
    st.watch.set_online(&core_id, true);
    if changed {
        publish_machine(st, &machine_id);
    }
    let (_channel, mut events, snap) = core.subscribe(json!({})).await?;
    let mut s = Session { core: core.clone(), hub_core: core_id.clone(), coalesce: Coalesce::default(), docs_due: HashMap::new(), cache_written: HashMap::new(), cache_dirty: BTreeSet::new() };
    poll_machines(st, &mut s).await;
    apply_snapshot(st, &mut s, snap.get("terminals").cloned().unwrap_or(Value::Null));
    read_layout(st, &mut s, &core_id).await;
    refresh_leases(st, &core_id);
    publish_workspace(&st.bus, &st.watch, &core_id);
    tracing::info!("core watcher: subscribed to core {} (machine {machine_id})", &core_id[..8.min(core_id.len())]);
    let mut poll = tokio::time::interval(Duration::from_millis(limits::MACHINE_LIST_POLL_MS));
    poll.tick().await;
    let mut tick = tokio::time::interval(Duration::from_millis(50));
    loop {
        tokio::select! {
            item = events.next() => match item {
                Some(EventItem::Line(CoreLine::Event(p))) => on_event(st, &mut s, p).await,
                Some(EventItem::Line(CoreLine::Missed(p))) => {
                    tracing::info!("core watcher: missed events; applying a fresh snapshot");
                    apply_snapshot(st, &mut s, p.get("terminals").cloned().unwrap_or(Value::Null));
                    for c in st.watch.hub_owned_core_ids() {
                        s.docs_due.insert(c.clone(), Instant::now());
                        refresh_leases(st, &c);
                    }
                }
                Some(EventItem::Line(CoreLine::Heartbeat)) => {}
                Some(EventItem::Closed(v)) => anyhow::bail!("the core ended the subscription: {v}"),
                Some(EventItem::Lost) | None => anyhow::bail!("lost the core"),
            },
            _ = poll.tick() => poll_machines(st, &mut s).await,
            () = st.watch.poll.notified() => poll_machines(st, &mut s).await,
            _ = tick.tick() => {
                s.coalesce.flush(st);
                let due: Vec<String> = s.docs_due.iter().filter(|(_, t)| **t <= Instant::now()).map(|(c, _)| c.clone()).collect();
                for c in due {
                    s.docs_due.remove(&c);
                    read_layout(st, &mut s, &c).await;
                }
                flush_cache(st, &mut s, false);
            }
        }
    }
}

/// Re-reads a core's `rea.control` soon (coalesced per core: leases.rs `refresh_soon`).
fn refresh_leases(st: &AppState, core_id: &str) {
    st.leases.refresh_soon(core_id);
}

/// (core_id, on) of a record's machine, if it is a Hub-owned core this Hub knows.
fn owner_of(st: &AppState, s: &Session, alias: Option<&str>) -> Option<(String, Option<String>)> {
    match alias {
        None => Some((s.hub_core.clone(), None)),
        Some(a) => st.watch.alias_core(a).map(|c| (c, Some(a.to_owned()))),
    }
}

fn apply_snapshot(st: &AppState, s: &mut Session, terminals: Value) {
    let mut by_core: BTreeMap<String, Vec<TerminalFacts>> = BTreeMap::new();
    by_core.entry(s.hub_core.clone()).or_default();
    // A connected Hub-SSH machine's terminals are in the snapshot too (`<alias>/tN`): an empty
    // list for it means they are all gone. Machines not connected are left as they were.
    for core_id in st.watch.ssh_cores_online() {
        by_core.entry(core_id).or_default();
    }
    for r in terminals.as_array().into_iter().flatten() {
        let alias = alias_of(r);
        let Some((core_id, _)) = owner_of(st, s, alias.as_deref()) else { continue };
        let local = match &alias {
            Some(a) => localize(r, a),
            None => r.clone(),
        };
        if let Some(f) = TerminalFacts::from_core(&local) {
            by_core.entry(core_id).or_default().push(f);
        }
    }
    for (core_id, list) in by_core {
        let (changed, removed) = st.watch.replace_terminals(&core_id, list);
        for a in removed {
            publish_removed(st, &core_id, &a);
        }
        for a in changed {
            publish_terminal(st, &core_id, &a);
        }
    }
}

async fn refresh_terminal(st: &AppState, s: &mut Session, core_id: &str, on: Option<&str>, address: &str) -> bool {
    let target = match on {
        Some(a) => format!("{a}/{address}"),
        None => address.to_owned(),
    };
    match s.core.get(&target).await {
        Ok(r) => {
            let local = match on {
                Some(a) => localize(&r, a),
                None => r,
            };
            match TerminalFacts::from_core(&local) {
                Some(f) if f.address == address => st.watch.upsert_terminal(core_id, f),
                _ => false,
            }
        }
        Err(e) if error_kind(&e) == Some("not_found") => {
            if st.watch.remove_terminal(core_id, address) {
                publish_removed(st, core_id, address);
            }
            false
        }
        Err(_) => false,
    }
}

async fn on_event(st: &AppState, s: &mut Session, p: Value) {
    let alias = p.get("machine").and_then(Value::as_str).map(str::to_owned);
    let Some((core_id, on)) = owner_of(st, s, alias.as_deref()) else {
        // A machine this Hub has not listed yet: the next poll learns it.
        return;
    };
    let local = match &alias {
        Some(a) => localize(&p, a),
        None => p,
    };
    match project_event(&local) {
        CoreEvent::Doc { name, .. } if name == HERDR_APP_DOC => {
            s.docs_due.insert(core_id, Instant::now() + Duration::from_millis(limits::DOC_FORWARD_DELAY_MS));
        }
        CoreEvent::Doc { name, .. } if name == REA_CONTROL_DOC => refresh_leases(st, &core_id),
        CoreEvent::Doc { .. } | CoreEvent::Ignore => {}
        CoreEvent::Status(ev) => {
            refresh_terminal(st, s, &core_id, on.as_deref(), &ev.address).await;
            s.coalesce.now_or_later(st, &core_id, &ev.address, true);
        }
        CoreEvent::Terminal(ev) => {
            let a = ev.address.clone();
            let immediate = !ev.kind.coalesced();
            let changed = match ev.kind {
                EvKind::Created | EvKind::Restarted => match serde_json::from_value::<TerminalFacts>(ev.data.clone()) {
                    Ok(f) => st.watch.upsert_terminal(&core_id, f),
                    Err(_) => refresh_terminal(st, s, &core_id, on.as_deref(), &a).await,
                },
                EvKind::Removed => {
                    if st.watch.remove_terminal(&core_id, &a) {
                        publish_removed(st, &core_id, &a);
                    }
                    return;
                }
                EvKind::Lost | EvKind::Finished => {
                    let got = refresh_terminal(st, s, &core_id, on.as_deref(), &a).await;
                    if !got && ev.kind == EvKind::Finished {
                        st.watch.update_terminal(&core_id, &a, |f| {
                            f.state = "finished".into();
                            f.exit_code = ev.data.get("exit_code").and_then(Value::as_i64);
                            f.reason = ev.data.get("reason").and_then(Value::as_str).map(str::to_owned);
                        })
                    } else {
                        got
                    }
                }
                EvKind::Turn => st.watch.update_terminal(&core_id, &a, |f| f.turn = ev.data.get("turn").and_then(Value::as_u64).unwrap_or(f.turn)),
                EvKind::Keep => st.watch.update_terminal(&core_id, &a, |f| f.keep = ev.data.get("keep").and_then(Value::as_bool).unwrap_or(f.keep)),
                EvKind::Labels => {
                    let labels = ev.data.get("labels").and_then(Value::as_object).map(|m| rea_protocol::labels::filter(m.iter())).unwrap_or_default();
                    st.watch.update_terminal(&core_id, &a, |f| f.labels = labels)
                }
                EvKind::Title => {
                    let t = ev.data.get("title").and_then(Value::as_str).unwrap_or("").to_owned();
                    st.watch.update_terminal(&core_id, &a, |f| f.title = t)
                }
                EvKind::Size => st.watch.update_terminal(&core_id, &a, |f| {
                    f.cols = ev.data.get("cols").and_then(Value::as_u64).and_then(|n| u16::try_from(n).ok()).unwrap_or(f.cols);
                    f.rows = ev.data.get("rows").and_then(Value::as_u64).and_then(|n| u16::try_from(n).ok()).unwrap_or(f.rows);
                }),
                EvKind::Foreground => {
                    let fg = serde_json::from_value(ev.data.clone()).ok();
                    st.watch.update_terminal(&core_id, &a, |f| f.foreground = fg)
                }
                EvKind::Status => refresh_terminal(st, s, &core_id, on.as_deref(), &a).await,
            };
            if changed || immediate {
                s.coalesce.now_or_later(st, &core_id, &a, immediate);
            }
        }
    }
}

/// Re-reads `herdr-app` of one Hub-owned core; publishes a `workspaces` event (and the terminals
/// whose placement may have changed) when its version or editability changed.
async fn read_layout(st: &AppState, s: &mut Session, core_id: &str) {
    let Some((_, on)) = st.watch.route(core_id) else { return };
    match s.core.doc_get(HERDR_APP_DOC, on.as_deref()).await {
        Ok((value, version)) => {
            let reason = herdr_app::validate(&value).err().map(|e| e.code().to_owned());
            if st.watch.set_layout(core_id, value, version, reason, db::now_ms()) {
                publish_workspace(&st.bus, &st.watch, core_id);
                for (c, a) in st.watch.terminal_refs().into_iter().filter(|(c, _)| c == core_id) {
                    publish_terminal(st, &c, &a);
                }
                s.cache_dirty.insert(core_id.to_owned());
                flush_cache(st, s, false);
            }
        }
        Err(e) => tracing::debug!("herdr-app of core {}: {e:#}", &core_id[..8.min(core_id.len())]),
    }
}

/// Writes `workspace_cache` rows (offline display only), at most once per 10 s per machine.
fn flush_cache(st: &AppState, s: &mut Session, force: bool) {
    let ready: Vec<String> = s
        .cache_dirty
        .iter()
        .filter(|c| force || s.cache_written.get(*c).is_none_or(|t| t.elapsed() >= Duration::from_millis(limits::WORKSPACE_CACHE_WRITE_MS)))
        .cloned()
        .collect();
    for core_id in ready {
        s.cache_dirty.remove(&core_id);
        s.cache_written.insert(core_id.clone(), Instant::now());
        let Some(c) = st.watch.core(&core_id) else { continue };
        if !c.layout_read || c.read_only_reason.is_some() {
            continue;
        }
        let text = c.layout.to_string();
        let sha = ids::sha256_hex(text.as_bytes());
        let r = st.db.lock().execute(
            "INSERT INTO workspace_cache (machine_id, core_id, version, value, sha256, fetched) VALUES (?1, ?2, ?3, ?4, ?5, ?6)
             ON CONFLICT(machine_id) DO UPDATE SET core_id = excluded.core_id, version = excluded.version, value = excluded.value, sha256 = excluded.sha256, fetched = excluded.fetched",
            rusqlite::params![c.machine_id, core_id, c.layout_version as i64, text, sha, c.fetched_ms as i64],
        );
        if let Err(e) = r {
            tracing::warn!("workspace_cache: {e}");
        }
    }
}

/// `machine.list` on the Hub core: registry rows and states of its Hub-SSH machines.
async fn poll_machines(st: &AppState, s: &mut Session) {
    let epoch = st.watch.alias_epoch();
    let r = match s.core.call("machine.list", json!({}), Duration::from_millis(limits::TIMEOUT_DOC_MS)).await {
        Ok(r) => r,
        Err(e) => {
            tracing::debug!("machine.list: {e:#}");
            return;
        }
    };
    let lines: Vec<SshLine> = r.get("machines").and_then(Value::as_array).into_iter().flatten().filter_map(SshLine::from_core).collect();
    let settled = st.watch.aliases_settled(epoch);
    for core_id in apply_lines(st, &lines, db::now_ms(), settled) {
        // Came online: its documents and terminals are read again.
        s.docs_due.insert(core_id.clone(), Instant::now());
        refresh_leases(st, &core_id);
        reload_terminals(st, s, &core_id).await;
    }
}

/// A Hub-SSH core the Hub no longer reaches through its alias (the alias left `machine.list`, or
/// its row is held): offline, and its terminals and their inbox items leave the sync state.
fn unroute(st: &AppState, core_id: &str) {
    let changed = st.watch.set_online(core_id, false);
    let (_, removed) = st.watch.replace_terminals(core_id, Vec::new());
    for a in removed {
        publish_removed(st, core_id, &a);
    }
    if changed {
        publish_workspace(&st.bus, &st.watch, core_id);
    }
}

/// One line per core (S13 review): when the Hub core lists one core under several aliases (the
/// same server added again with another spelling of its target outside the owner's flow, or an
/// undo whose `machine.rm` failed), only one is applied: the alias that core's row already has,
/// else the first by name. Applying each would rewrite the row's alias at every poll.
fn one_alias_per_core<'a>(db: &rusqlite::Connection, lines: &'a [SshLine]) -> Vec<&'a SshLine> {
    let mut by_core: BTreeMap<&str, Vec<&SshLine>> = BTreeMap::new();
    for l in lines {
        by_core.entry(l.core_id.as_str()).or_default().push(l);
    }
    let mut keep: BTreeSet<(&str, &str)> = BTreeSet::new();
    for (core, mut ls) in by_core {
        if ls.len() > 1 {
            let own = machines::by_core(db, core).ok().flatten().and_then(|m| m.hub_alias);
            ls.sort_by_key(|l| (own.as_deref() != Some(l.alias.as_str()), l.alias.clone()));
            tracing::debug!("core {core} is listed under {} aliases: {} applied", ls.len(), ls[0].alias);
        }
        keep.insert((core, ls[0].alias.as_str()));
    }
    lines.iter().filter(|l| keep.contains(&(l.core_id.as_str(), l.alias.as_str()))).collect()
}

/// Registry rows, Watch bindings and states for one `machine.list`; returns the cores that came
/// online (their documents and terminals are to be read again). `settled`: no alias change was
/// under way while this `machine.list` was read; otherwise lines of aliases no row has are left for
/// the next poll (the change may still remove them: an add's undo, a forget or merge whose row is
/// gone by now), and so are lines whose alias row has another core (S13 review round 2: an add's
/// alias that collides with a registry name, or a rebind's re-add, would hold that row as
/// `identity_conflict` naming the other core), the Hub core's sightings are kept as they are and
/// no row is marked `no_route`.
pub(crate) fn apply_lines(st: &AppState, lines: &[SshLine], now: u64, settled: bool) -> Vec<String> {
    let mut seen = BTreeSet::new();
    let mut online_now = Vec::new();
    // S13: lines whose core is another route's machine are sightings of the Hub container.
    let mut sighted: Vec<rea_protocol::wire_connector::Sighting> = Vec::new();
    let rows_before = if settled { Vec::new() } else { machines::list(&st.db.lock()).unwrap_or_default() };
    let known: BTreeMap<&str, Option<&str>> = rows_before.iter().filter(|m| m.route == "hub-ssh").filter_map(|m| m.hub_alias.as_deref().map(|a| (a, m.core_id.as_deref()))).collect();
    let applied = one_alias_per_core(&st.db.lock(), lines);
    st.watch.keep_held_aliases(&lines.iter().map(|l| l.alias.as_str()).collect());
    st.watch.set_listed(lines, settled);
    for line in applied {
        if !settled && known.get(line.alias.as_str()) != Some(&Some(line.core_id.as_str())) {
            continue;
        }
        let held = st.watch.alias_held(&line.alias);
        let up = machines::upsert_line(&mut st.db.lock(), line, now, held);
        match up {
            Ok(SshUpsert::Row(id, changed)) => {
                seen.insert(id.clone());
                st.watch.set_core(&line.core_id, &id, Some(&line.alias), false);
                let online = machines::line_state(&line.state) == MachineState::Online;
                if st.watch.set_online(&line.core_id, online) || changed {
                    publish_machine(st, &id);
                    publish_workspace(&st.bus, &st.watch, &line.core_id);
                    if online {
                        online_now.push(line.core_id.clone());
                    }
                }
            }
            Ok(SshUpsert::Held(id, changed)) => {
                // Never bound: whatever core answers on this alias is not routed, watched or
                // cached until the owner accepts it. A core the alias led to before is unreachable
                // through it now.
                seen.insert(id.clone());
                if let Some(c) = st.watch.alias_core(&line.alias) {
                    st.watch.forget_alias(&line.alias);
                    unroute(st, &c);
                }
                if st.watch.route(&line.core_id).is_some_and(|(_, on)| on.is_some()) {
                    unroute(st, &line.core_id);
                }
                if changed {
                    publish_machine(st, &id);
                }
            }
            Ok(SshUpsert::OtherRoute(_)) => sighted.push(rea_protocol::wire_connector::Sighting {
                alias: line.alias.clone(),
                core_id: Some(line.core_id.clone()),
                host: line.host.clone(),
                target: line.target.clone(),
                version: line.version.clone(),
                state: line.state.clone(),
                since_ms: None,
                why: line.why.clone(),
            }),
            Err(e) => tracing::warn!("registry row for {}: {e:#}", line.alias),
        }
    }
    if !settled {
        return online_now;
    }
    if let Some((_, hub_machine)) = st.watch.hub()
        && let Err(e) = crate::import::record_sightings(&mut st.db.lock(), &hub_machine, &sighted, now)
    {
        tracing::warn!("sightings of the Hub core: {e:#}");
    }
    // Hub-SSH rows whose alias the Hub core no longer lists: no route.
    let rows = machines::list(&st.db.lock()).unwrap_or_default();
    for m in rows.iter().filter(|m| m.route == "hub-ssh" && !seen.contains(&m.id)) {
        if let Some(a) = &m.hub_alias
            && let Some(c) = st.watch.alias_core(a)
            && !lines.iter().any(|l| &l.alias == a)
        {
            st.watch.forget_alias(a);
            unroute(st, &c);
        }
        if machines::set_state(&st.db.lock(), &m.id, MachineState::NoRoute, Some("not on the Hub core"), now).unwrap_or(false) {
            publish_machine(st, &m.id);
        }
    }
    online_now
}

/// Reads the terminals of a Hub-SSH core again (`terminal.list` on the Hub core, its `<alias>/tN`
/// records): it came (back) online.
async fn reload_terminals(st: &AppState, s: &mut Session, core_id: &str) {
    let Some((_, Some(alias))) = st.watch.route(core_id) else { return };
    let r = match s.core.call("terminal.list", json!({}), Duration::from_millis(limits::TIMEOUT_DOC_MS)).await {
        Ok(r) => r,
        Err(e) => {
            tracing::debug!("terminal.list for {alias}: {e:#}");
            return;
        }
    };
    let list: Vec<TerminalFacts> = r
        .get("terminals")
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter(|t| alias_of(t).as_deref() == Some(alias.as_str()))
        .filter_map(|t| TerminalFacts::from_core(&localize(t, &alias)))
        .collect();
    let (changed, removed) = st.watch.replace_terminals(core_id, list);
    for a in removed {
        publish_removed(st, core_id, &a);
    }
    for a in changed {
        publish_terminal(st, core_id, &a);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const CORE: &str = "0123456789abcdef0123456789abcdef";

    fn facts(a: &str, title: &str) -> TerminalFacts {
        TerminalFacts::from_core(&json!({"address": a, "state": "live", "pid": 7, "created_ms": 1, "cwd": "/", "title": title, "argv": ["sh"], "cols": 80, "rows": 24, "labels": {}})).unwrap()
    }

    #[test]
    fn snapshots_are_diffed_and_live_sets_appear_once_read() {
        let w = Watch::default();
        w.set_core(CORE, "mc_x", None, true);
        assert_eq!(w.live(CORE), None, "nothing is pruned before the first read");
        let (changed, removed) = w.replace_terminals(CORE, vec![facts("t1", "a"), facts("t2", "b")]);
        assert_eq!((changed.len(), removed.len()), (2, 0));
        let (changed, removed) = w.replace_terminals(CORE, vec![facts("t1", "a"), facts("t3", "c")]);
        assert_eq!((changed, removed), (vec!["t3".to_owned()], vec!["t2".to_owned()]));
        assert_eq!(w.live(CORE).unwrap(), BTreeSet::from(["t1".to_owned(), "t3".to_owned()]));
        assert!(w.update_terminal(CORE, "t1", |f| f.title = "z".into()));
        assert!(!w.update_terminal(CORE, "t1", |f| f.title = "z".into()), "no change, no event");
        assert!(w.update_terminal(CORE, "t1", |f| f.state = "finished".into()));
        assert!(!w.live(CORE).unwrap().contains("t1"), "a finished terminal is not live");
        assert_eq!(w.hub(), Some((CORE.to_owned(), "mc_x".to_owned())));
    }

    #[test]
    fn hub_ssh_records_are_localized() {
        let ev = json!({"type": "created", "machine": "nas", "terminal": "nas/t4", "seq": 3, "data": {"address": "nas/t4", "machine": "nas", "state": "live", "cwd": "/", "argv": ["sh"], "cols": 80, "rows": 24, "labels": {}, "created_ms": 2}});
        assert_eq!(alias_of(&ev), Some("nas".into()));
        let l = localize(&ev, "nas");
        assert!(l.get("machine").is_none() && l["terminal"] == "t4" && l["data"]["address"] == "t4" && l["data"].get("machine").is_none());
        assert!(matches!(project_event(&l), CoreEvent::Terminal(e) if e.address == "t4" && e.kind == EvKind::Created));
        assert_eq!(alias_of(&json!({"address": "t4"})), None);
        assert_eq!(alias_of(&json!({"address": "nas/t9"})), Some("nas".into()));
        // A deeper path is not a Hub-SSH address.
        assert_eq!(alias_of(&json!({"address": "a/b/t9"})), None);
    }

    const C2: &str = "22222222222222222222222222222222";
    const C3: &str = "33333333333333333333333333333333";

    fn line(alias: &str, core: &str, state: &str) -> SshLine {
        SshLine { alias: alias.into(), core_id: core.into(), host: alias.into(), target: format!("rea@{alias}"), version: "0.1.22".into(), state: state.into(), why: None }
    }

    /// TM-08: an alias that answers with a new core id is held, and the new core is never bound:
    /// its terminals stay out of the sync state and its layout out of the workspace cache. An
    /// alias that leaves machine.list takes its terminals with it.
    #[test]
    fn a_held_line_is_never_bound_and_a_gone_alias_takes_its_terminals_along() {
        let dir = crate::db::tests::temp("cw-held");
        let st = crate::State::for_tests(&dir, false);
        // `unreachable`: no "came online" reads are due (nothing in this test contacts a core).
        assert!(apply_lines(&st, &[line("nas", C2, "unreachable")], 1, true).is_empty());
        let (mid, on) = st.watch.route(C2).unwrap();
        assert_eq!(on.as_deref(), Some("nas"));
        st.watch.replace_terminals(C2, vec![facts("t1", "old")]);
        // The alias now answers with C3: held, the alias forgotten, C2 offline and its terminals gone.
        let head = st.bus.head();
        assert!(apply_lines(&st, &[line("nas", C3, "connected")], 2, true).is_empty(), "nothing of C3 is read");
        assert_eq!(st.watch.alias_core("nas"), None);
        assert!(st.watch.route(C3).is_none(), "C3 is not a Hub-owned core");
        assert!(st.watch.terminal_refs().is_empty());
        assert!(st.watch.workspaces().get(&mid).is_some_and(|w| w.core_id == C2 && w.stale), "the summary is still the old core's");
        let row = machines::get(&st.db.lock(), &mid).unwrap().unwrap();
        assert_eq!((row.state.as_str(), row.core_id.as_deref()), ("identity_conflict", Some(C2)));
        // The snapshot shows no terminal of either core under the held machine.
        let s = crate::sync_ws::snapshot(&st, st.bus.head(), "0011aabb");
        assert!(s.terminals.is_empty() && st.bus.head() > head, "the removal was published");
        let cached: i64 = st.db.lock().query_row("SELECT COUNT(*) FROM workspace_cache", [], |r| r.get(0)).unwrap();
        assert_eq!(cached, 0, "no layout of C3 cached for the machine");
        // A healthy alias that leaves machine.list: no route, its terminals leave the sync state.
        assert!(apply_lines(&st, &[line("box", C2.replace('2', "4").as_str(), "unreachable")], 3, true).is_empty());
        let c4 = C2.replace('2', "4");
        st.watch.replace_terminals(&c4, vec![facts("t7", "x")]);
        assert_eq!(st.watch.terminal_refs().len(), 1);
        apply_lines(&st, &[], 4, true);
        assert!(st.watch.terminal_refs().is_empty() && st.watch.alias_core("box").is_none() && !st.watch.online(&c4));
        let _ = std::fs::remove_dir_all(dir);
    }

    /// S13 review (findings 1, 4 and 5): a `machine.list` read while an alias change was under
    /// way never turns an alias no row has into a row (the change may still remove it), keeps the
    /// Hub core's sightings and marks nothing `no_route`; a settled poll does. One core listed under
    /// two aliases updates its row from its own alias only (its alias and rev stay put). An alias
    /// the Hub could not remove again comes in held for review.
    #[test]
    fn alias_changes_and_second_aliases_never_rewrite_the_registry() {
        let dir = crate::db::tests::temp("cw-alias-change");
        let st = crate::State::for_tests(&dir, false);
        apply_lines(&st, &[line("nas", C2, "unreachable")], 1, true);
        let (nas, _) = st.watch.route(C2).unwrap();
        // An add is being decided: its new alias (C3) is not made a row, nas is not no_route.
        let epoch = st.watch.alias_epoch();
        {
            let _change = st.watch.alias_change();
            assert!(!st.watch.aliases_settled(epoch));
            apply_lines(&st, &[line("new", C3, "unreachable")], 2, st.watch.aliases_settled(epoch));
        }
        assert!(!st.watch.aliases_settled(epoch), "a list read before the change ended is still unsettled");
        assert!(machines::by_core(&st.db.lock(), C3).unwrap().is_none(), "no row for an alias under decision");
        assert_eq!(machines::get(&st.db.lock(), &nas).unwrap().unwrap().state, "unreachable", "nothing marked no_route");
        assert!(st.watch.aliases_settled(st.watch.alias_epoch()));
        // A second alias of nas's core (another spelling of its target): nas keeps its alias and rev.
        let rev = machines::get(&st.db.lock(), &nas).unwrap().unwrap().rev;
        for t in 3..6 {
            let lines = if t % 2 == 0 { [line("zz-second", C2, "unreachable"), line("nas", C2, "unreachable")] } else { [line("nas", C2, "unreachable"), line("a-second", C2, "unreachable")] };
            apply_lines(&st, &lines, t, true);
        }
        let row = machines::get(&st.db.lock(), &nas).unwrap().unwrap();
        assert_eq!((row.hub_alias.as_deref(), row.rev), (Some("nas"), rev), "no alias flip, no rev bump");
        assert_eq!(machines::list(&st.db.lock()).unwrap().len(), 1);
        // An alias the Hub could not remove again: its new core waits for the review.
        st.watch.hold_alias("left");
        apply_lines(&st, &[line("nas", C2, "unreachable"), line("left", C3, "connected")], 7, true);
        let left = machines::by_core(&st.db.lock(), C3).unwrap().unwrap();
        assert_eq!((left.state.as_str(), left.reviewed), ("pending_review", false));
        assert!(st.watch.route(C3).is_none(), "never bound");
        apply_lines(&st, &[line("nas", C2, "unreachable")], 8, true);
        assert!(!st.watch.alias_held("left"), "dropped once the Hub core no longer lists it");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// S13 review round 2 (finding 3): a forget (or merge) of a Hub-SSH machine is an alias change.
    /// A poll that read `machine.list` while the alias was still listed, and applies it after the
    /// forget removed the alias and wrote the tombstone, makes no row of it: without the change
    /// (a settled poll) the forgotten core would come back as a `pending_review` row of an alias
    /// the Hub core no longer has, a ghost card no later poll removes. During a change, a line
    /// whose alias row has another core leaves that row alone too (no `identity_conflict` naming
    /// a core an add is about to remove again).
    #[test]
    fn a_forget_or_add_under_way_never_makes_a_ghost_row() {
        let dir = crate::db::tests::temp("cw-forget-change");
        let st = crate::State::for_tests(&dir, false);
        apply_lines(&st, &[line("nas", C2, "unreachable")], 1, true);
        let (nas, _) = st.watch.route(C2).unwrap();
        let listed = [line("nas", C2, "unreachable")];
        let epoch = st.watch.alias_epoch();
        {
            let _change = st.watch.alias_change();
            machines::forget(&mut st.db.lock(), &nas, "", 2).unwrap();
        }
        apply_lines(&st, &listed, 3, st.watch.aliases_settled(epoch));
        assert!(machines::list(&st.db.lock()).unwrap().is_empty(), "no ghost row of the forgotten alias");
        // Why forget takes the change: the same lines applied as settled make that row.
        apply_lines(&st, &listed, 4, true);
        let ghost = machines::list(&st.db.lock()).unwrap();
        assert_eq!((ghost.len(), ghost[0].state.as_str()), (1, "pending_review"));
        // During a change, an alias whose row has another core: that row is left alone.
        let c4 = C3.replace('3', "4");
        apply_lines(&st, &[line("box", C3, "unreachable")], 5, true);
        let (bx, _) = st.watch.route(C3).unwrap();
        let before = machines::get(&st.db.lock(), &bx).unwrap().unwrap();
        let epoch = st.watch.alias_epoch();
        {
            let _change = st.watch.alias_change();
            apply_lines(&st, &[line("box", &c4, "connected")], 6, st.watch.aliases_settled(epoch));
        }
        assert_eq!(machines::get(&st.db.lock(), &bx).unwrap().unwrap(), before, "not held as identity_conflict naming an add's core");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// TM-21: a connector core holds at most its cap of terminals; known addresses still update.
    #[test]
    fn connector_terminals_are_capped() {
        let w = Watch::default();
        let _ = w.set_connector_core(CORE, "mc_x", true, true, &[], false);
        assert_eq!(w.upsert_terminal_capped(CORE, facts("t1", "a"), 2), Some(true));
        assert_eq!(w.upsert_terminal_capped(CORE, facts("t2", "b"), 2), Some(true));
        assert_eq!(w.upsert_terminal_capped(CORE, facts("t3", "c"), 2), None, "a new address over the cap");
        assert_eq!(w.upsert_terminal_capped(CORE, facts("t2", "b2"), 2), Some(true), "a known one changes");
        assert_eq!(w.upsert_terminal_capped(CORE, facts("t2", "b2"), 2), Some(false), "no change");
        assert_eq!(w.terminal_refs().len(), 2);
        assert_eq!(w.upsert_terminal_capped("ffffffffffffffffffffffffffffffff", facts("t1", "a"), 2), Some(false), "an unbound core keeps nothing");
    }

    #[test]
    fn workspace_summaries_follow_reads_and_online_state() {
        let w = Watch::default();
        w.set_core(CORE, "mc_x", None, true);
        let (_, s) = w.workspace(CORE).unwrap();
        assert!(s.stale && !s.editable, "not read yet");
        w.set_online(CORE, true);
        assert!(w.set_layout(CORE, json!({"spaces": []}), 4, None, 1));
        assert!(!w.set_layout(CORE, json!({"spaces": []}), 4, None, 2), "same version: no event");
        let (_, s) = w.workspace(CORE).unwrap();
        assert_eq!((s.version, s.stale, s.editable), (4, false, true));
        assert!(w.set_layout(CORE, json!({"spaces": [{"id": "x"}]}), 5, Some("bad_shape".into()), 3));
        assert!(!w.workspace(CORE).unwrap().1.editable);
        w.set_online(CORE, false);
        assert!(w.workspace(CORE).unwrap().1.stale);
    }

    /// S8: a desktop whose policy turns layout edits off is read-only on the web.
    #[test]
    fn a_connector_core_without_layout_edit_is_read_only() {
        let w = Watch::default();
        let _ = w.set_connector_core(CORE, "mc_x", true, false, &[], false);
        w.set_online(CORE, true);
        assert!(w.set_layout(CORE, json!({"spaces": []}), 2, None, 1));
        assert!(!w.workspace(CORE).unwrap().1.editable);
        assert!(w.set_layout_edit(CORE, true), "turned on: the summary changed");
        assert!(!w.set_layout_edit(CORE, true), "no change");
        assert!(w.workspace(CORE).unwrap().1.editable);
        assert!(w.set_layout_edit(CORE, false) && !w.workspace(CORE).unwrap().1.editable);
        assert!(!w.set_layout_edit("ffffffffffffffffffffffffffffffff", true), "not a connector core");
    }
}
