//! The controller lease (contract controller_lease): the `rea.control` CAS document on each core
//! that owns terminals, and the pure transitions every arbiter (connector, Hub) and the desktop's
//! "Take control" use.
//!
//! ```text
//! {v:1, epoch:u64, terminals:{"tN":{holder:{kind:"remote", client:"cl_…", session:"<8hex>",
//!                                          device:null|"dv_…", label:"…"}, epoch:u64, since_ms:u64}}}
//! ```
//!
//! - No document, a null value, or no entry for tN: implicit local control (the desktop on a
//!   desktop core; free on the Hub container core and Hub-SSH machines).
//! - An entry: exactly that remote client (client_id plus Hub session) controls the terminal.
//! - A grant's epoch is `max(doc.epoch + 1, now_ms)` and becomes `doc.epoch`, so epochs only
//!   increase, across restarts and deletions. Releases, expiries and desktop takes remove the entry
//!   and keep `doc.epoch`.
//! - Writes happen only on grant, release, expiry, a desktop take and graceful shutdown: never
//!   periodic renewals.

use crate::{ids, limits, sanitize};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

pub const DOC_NAME: &str = crate::REA_CONTROL_DOC;
pub const VERSION: u32 = 1;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum HolderKind {
    Remote,
}

/// Who holds a lease.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Holder {
    pub kind: HolderKind,
    /// `cl_` + 26: one per browser tab.
    pub client: String,
    /// First 8 hex of SHA-256(Hub session id).
    pub session: String,
    /// The device whose client this is (future mobile), else null.
    pub device: Option<String>,
    /// Sanitized, 64 characters or fewer.
    pub label: String,
}

impl Holder {
    pub fn remote(client: &str, session: &str, device: Option<&str>, label: &str) -> Holder {
        Holder { kind: HolderKind::Remote, client: client.into(), session: session.into(), device: device.map(Into::into), label: sanitize::holder_label(label) }
    }

    pub fn check(&self) -> Result<(), LeaseError> {
        let bad = |m: &str| Err(LeaseError::Invalid(m.into()));
        if !ids::is_id(ids::IdKind::Client, &self.client) {
            return bad("holder.client is not a client id");
        }
        if !ids::is_session_tag(&self.session) {
            return bad("holder.session is not an 8-hex session tag");
        }
        if self.device.as_deref().is_some_and(|d| !ids::is_id(ids::IdKind::Device, d)) {
            return bad("holder.device is not a device id");
        }
        if self.label.chars().count() > limits::HOLDER_LABEL_MAX_CHARS || sanitize::has_controls(&self.label) {
            return bad("holder.label is not a sanitized label");
        }
        Ok(())
    }

    /// The same remote client in the same Hub session.
    pub fn same_client(&self, client: &str, session: &str) -> bool {
        self.client == client && self.session == session
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Entry {
    pub holder: Holder,
    pub epoch: u64,
    pub since_ms: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ControlDoc {
    pub v: u32,
    pub epoch: u64,
    #[serde(default)]
    pub terminals: BTreeMap<String, Entry>,
}

impl Default for ControlDoc {
    fn default() -> Self {
        ControlDoc { v: VERSION, epoch: 0, terminals: BTreeMap::new() }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error)]
pub enum LeaseError {
    #[error("rea.control is not valid: {0}")]
    Invalid(String),
    #[error("rea.control v{0} is newer than this build")]
    Unsupported(u64),
    #[error("not the holder")]
    NotHolder,
    #[error("held by another client")]
    Held,
    #[error("rea.control is full ({limit} entries)", limit = limits::REA_CONTROL_MAX_ENTRIES)]
    Full,
    #[error("{0:?} is not a terminal address")]
    BadAddress(String),
}

impl LeaseError {
    /// The rea-connector.v1 error code.
    pub fn code(&self) -> &'static str {
        match self {
            LeaseError::Invalid(_) | LeaseError::Unsupported(_) | LeaseError::BadAddress(_) => "invalid",
            LeaseError::NotHolder => "not_holder",
            LeaseError::Held => "held",
            LeaseError::Full => "too_large",
        }
    }
}

impl ControlDoc {
    /// Reads a `doc.get` value. Null means no document (implicit local control everywhere).
    /// A document this build cannot fully read is an error: arbiters then write nothing.
    pub fn parse(value: &Value) -> Result<ControlDoc, LeaseError> {
        if value.is_null() {
            return Ok(ControlDoc::default());
        }
        if let Some(v) = value.get("v").and_then(Value::as_u64)
            && v != VERSION as u64
        {
            return Err(LeaseError::Unsupported(v));
        }
        let doc: ControlDoc = serde_json::from_value(value.clone()).map_err(|e| LeaseError::Invalid(e.to_string()))?;
        doc.check()?;
        Ok(doc)
    }

    /// The arbiters' reader. Like [`parse`](Self::parse), except that a document this build can
    /// read is repaired instead of refused, so one bad entry cannot freeze every lease on the
    /// core:
    /// - entries with a non-canonical address, a holder that does not validate (bad client or
    ///   session, a label with control characters, unknown fields) are dropped;
    /// - `epoch` becomes max(doc.epoch, every entry epoch), so grants stay monotonic;
    /// - over 512 entries, the newest 512 (by epoch) are kept;
    /// - unknown top-level fields, a missing or non-numeric epoch, a non-object `terminals` or a
    ///   document that is not an object are repaired to the nearest valid document.
    ///
    /// Every repair is listed in [`Repaired::repairs`]: the arbiter audits them, and when there
    /// are any it writes the repaired document with its next CAS write (even when the transition
    /// itself has nothing to write), which heals the document. Only a newer version
    /// (`Unsupported`) is refused: this build never rewrites what it cannot read. Tests and
    /// fixtures keep the strict [`parse`](Self::parse).
    pub fn parse_repairing(value: &Value) -> Result<Repaired, LeaseError> {
        let mut repairs: Vec<(String, String)> = Vec::new();
        let mut note = |what: &str, why: String| repairs.push((what.to_owned(), why));
        if value.is_null() {
            return Ok(Repaired { doc: ControlDoc::default(), repairs: Vec::new() });
        }
        if let Some(v) = value.get("v").and_then(Value::as_u64)
            && v != VERSION as u64
        {
            return Err(LeaseError::Unsupported(v));
        }
        let Some(obj) = value.as_object() else {
            note("*", "the document is not an object".into());
            return Ok(Repaired { doc: ControlDoc::default(), repairs });
        };
        if obj.get("v").and_then(Value::as_u64).is_none() {
            note("v", "missing or not a number: set to 1".into());
        }
        for k in obj.keys().filter(|k| !matches!(k.as_str(), "v" | "epoch" | "terminals")) {
            note(k, "unknown field dropped".into());
        }
        let mut epoch = match obj.get("epoch").and_then(Value::as_u64) {
            Some(e) => e,
            None => {
                note("epoch", "missing or not a number".into());
                0
            }
        };
        let mut entries: Vec<(String, Entry)> = Vec::new();
        match obj.get("terminals") {
            None => {}
            Some(Value::Object(m)) => {
                for (addr, raw) in m {
                    if !ids::is_terminal_address(addr) {
                        note(addr, "not a terminal address: entry dropped".into());
                        continue;
                    }
                    let entry = match serde_json::from_value::<Entry>(raw.clone()) {
                        Ok(e) => e,
                        Err(e) => {
                            note(addr, format!("entry dropped: {e}"));
                            continue;
                        }
                    };
                    if let Err(e) = entry.holder.check() {
                        note(addr, format!("entry dropped: {e}"));
                        continue;
                    }
                    entries.push((addr.clone(), entry));
                }
            }
            Some(_) => note("terminals", "not an object: emptied".into()),
        }
        let newest = entries.iter().map(|(_, e)| e.epoch).max().unwrap_or(0);
        if newest > epoch {
            note("epoch", format!("{epoch} is below an entry epoch: raised to {newest}"));
            epoch = newest;
        }
        if entries.len() > limits::REA_CONTROL_MAX_ENTRIES {
            entries.sort_by(|a, b| b.1.epoch.cmp(&a.1.epoch).then_with(|| a.0.cmp(&b.0)));
            for (addr, _) in entries.drain(limits::REA_CONTROL_MAX_ENTRIES..) {
                note(&addr, "over 512 entries: the oldest grants dropped".into());
            }
        }
        let doc = ControlDoc { v: VERSION, epoch, terminals: entries.into_iter().collect() };
        debug_assert!(doc.check().is_ok());
        Ok(Repaired { doc, repairs })
    }

    pub fn check(&self) -> Result<(), LeaseError> {
        if self.v != VERSION {
            return Err(LeaseError::Unsupported(self.v as u64));
        }
        if self.terminals.len() > limits::REA_CONTROL_MAX_ENTRIES {
            return Err(LeaseError::Full);
        }
        for (addr, e) in &self.terminals {
            if !ids::is_terminal_address(addr) {
                return Err(LeaseError::BadAddress(addr.clone()));
            }
            e.holder.check()?;
            if e.epoch > self.epoch {
                return Err(LeaseError::Invalid(format!("{addr}: entry epoch above the document epoch")));
            }
        }
        Ok(())
    }

    pub fn to_value(&self) -> Value {
        serde_json::to_value(self).expect("serializable")
    }

    pub fn entry(&self, address: &str) -> Option<&Entry> {
        self.terminals.get(address)
    }

    /// Whether (client, epoch) is the current holder of `address`: the endpoint forwards input,
    /// resize and answers only then.
    pub fn is_current(&self, address: &str, client: &str, epoch: u64) -> bool {
        self.entry(address).is_some_and(|e| e.holder.client == client && e.epoch == epoch)
    }
}

/// A document [`ControlDoc::parse_repairing`] read.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Repaired {
    /// A document that passes [`ControlDoc::check`].
    pub doc: ControlDoc,
    /// (entry address or field, what was done): empty when the document was valid as read.
    pub repairs: Vec<(String, String)>,
}

impl Repaired {
    /// The stored document differs from `doc`: write `doc` (after the transition) to heal it.
    pub fn needs_write(&self) -> bool {
        !self.repairs.is_empty()
    }
}

/// `max(doc.epoch + 1, now_ms)`.
pub fn grant_epoch(doc_epoch: u64, now_ms: u64) -> u64 {
    doc_epoch.saturating_add(1).max(now_ms)
}

/// What kind of core a terminal lives on (it decides who controls an entry-less terminal).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum CoreKind {
    /// A desktop's core: no entry means the local desktop controls.
    Desktop,
    /// The Hub container core: no desktop, no entry means free.
    HubContainer,
    /// A Hub-SSH machine: no desktop, no entry means free.
    HubSsh,
}

/// What a viewer sees of the holder.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct HolderView {
    pub label: String,
}

/// The decision for an attach with mode=auto.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AutoDecision {
    /// Write a grant (CAS) and attach as controller.
    Grant,
    /// This client already holds it: attach as controller with this epoch, no write.
    Keep { epoch: u64 },
    /// Attach with observe:true. `holder` None: the local desktop controls.
    Observe { holder: Option<HolderView> },
}

/// Inputs of the auto rule (controller_lease OPERATIONS 1).
#[derive(Clone, Copy, Debug)]
pub struct AutoInput<'a> {
    pub core: CoreKind,
    /// The terminal appears in a pane of that core's `herdr-app`.
    pub in_layout: bool,
    /// The terminal's `rea.by` label.
    pub rea_by: Option<&'a str>,
    pub client: &'a str,
    pub session: &'a str,
}

/// Grant without an explicit take only if there is no entry and (the core has no desktop, or the
/// terminal is in no pane, or this client started it). Otherwise observe.
pub fn auto_decide(doc: &ControlDoc, address: &str, input: &AutoInput) -> AutoDecision {
    match doc.entry(address) {
        Some(e) if e.holder.same_client(input.client, input.session) => AutoDecision::Keep { epoch: e.epoch },
        Some(e) => AutoDecision::Observe { holder: Some(HolderView { label: e.holder.label.clone() }) },
        None => {
            let free = matches!(input.core, CoreKind::HubContainer | CoreKind::HubSsh) || !input.in_layout || input.rea_by == Some(input.client);
            if free { AutoDecision::Grant } else { AutoDecision::Observe { holder: None } }
        }
    }
}

/// A re-attach with resumed=1 keeps the lease with no write when the same client presents the
/// current epoch (page reloads, network blips, Hub restarts within the 30 s grace).
pub fn resume(doc: &ControlDoc, address: &str, client: &str, session: &str, epoch: u64) -> bool {
    doc.entry(address).is_some_and(|e| e.holder.same_client(client, session) && e.epoch == epoch)
}

/// A successful grant.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Granted {
    /// The document to write (CAS at the version read).
    pub doc: ControlDoc,
    pub epoch: u64,
    /// The entry it replaced (a remote holder demoted in place).
    pub previous: Option<Entry>,
}

/// An explicit take (or the auto rule's grant): writes `{holder, epoch:new}`. The current holder
/// taking again is a no-op (returns its epoch, `doc` unchanged). Entries of terminals that are not
/// live are pruned on the way.
pub fn take(doc: &ControlDoc, address: &str, holder: Holder, now_ms: u64, is_live: impl Fn(&str) -> bool) -> Result<Granted, LeaseError> {
    if !ids::is_terminal_address(address) {
        return Err(LeaseError::BadAddress(address.into()));
    }
    holder.check()?;
    doc.check()?;
    if let Some(e) = doc.entry(address)
        && e.holder.same_client(&holder.client, &holder.session)
    {
        return Ok(Granted { doc: doc.clone(), epoch: e.epoch, previous: None });
    }
    let mut next = doc.clone();
    next.terminals.retain(|a, _| a == address || is_live(a));
    let previous = next.terminals.remove(address);
    if next.terminals.len() >= limits::REA_CONTROL_MAX_ENTRIES {
        return Err(LeaseError::Full);
    }
    let epoch = grant_epoch(doc.epoch, now_ms);
    next.epoch = epoch;
    next.terminals.insert(address.into(), Entry { holder, epoch, since_ms: now_ms });
    Ok(Granted { doc: next, epoch, previous })
}

/// The auto rule's grant: only when there is still no entry (re-checked on the fresh value of
/// every CAS attempt).
pub fn grant(doc: &ControlDoc, address: &str, holder: Holder, now_ms: u64, is_live: impl Fn(&str) -> bool) -> Result<Granted, LeaseError> {
    match doc.entry(address) {
        Some(e) if !e.holder.same_client(&holder.client, &holder.session) => Err(LeaseError::Held),
        _ => take(doc, address, holder, now_ms, is_live),
    }
}

/// Release by the holder only. `Ok(None)`: nothing to write (no entry).
pub fn release(doc: &ControlDoc, address: &str, client: &str, epoch: u64) -> Result<Option<ControlDoc>, LeaseError> {
    match doc.entry(address) {
        None => Ok(None),
        Some(e) if e.holder.client == client && e.epoch == epoch => {
            let mut next = doc.clone();
            next.terminals.remove(address);
            Ok(Some(next))
        }
        Some(_) => Err(LeaseError::NotHolder),
    }
}

/// Expiry: removes the entry only if it is still (client, epoch); a newer grant is left alone.
pub fn expire(doc: &ControlDoc, address: &str, client: &str, epoch: u64) -> Option<ControlDoc> {
    doc.is_current(address, client, epoch).then(|| {
        let mut next = doc.clone();
        next.terminals.remove(address);
        next
    })
}

/// The desktop's "Take control": removes any entry. None: nothing to write.
pub fn desktop_take(doc: &ControlDoc, address: &str) -> Option<ControlDoc> {
    doc.entry(address).map(|_| {
        let mut next = doc.clone();
        next.terminals.remove(address);
        next
    })
}

/// Graceful shutdown (or revoke): removes every remote entry this arbiter wrote, in one write.
pub fn clear_all(doc: &ControlDoc) -> Option<ControlDoc> {
    (!doc.terminals.is_empty()).then(|| ControlDoc { terminals: BTreeMap::new(), ..doc.clone() })
}

/// The desktop's view of one terminal (`herdr-app ls` reports it as control mine/theirs/free).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DesktopMode {
    /// No entry: the desktop controls (implicit local control).
    Mine,
    /// A remote client controls; the desktop watches.
    Theirs { label: String },
}

pub fn desktop_mode(doc: &ControlDoc, address: &str) -> DesktopMode {
    match doc.entry(address) {
        None => DesktopMode::Mine,
        Some(e) => DesktopMode::Theirs { label: e.holder.label.clone() },
    }
}

/// A due expiry.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Expiry {
    pub address: String,
    pub client: String,
    pub epoch: u64,
}

/// Tracks which remote holders still have a control stream, to expire the others 30 s after
/// their last stream closed. On arbiter start every existing entry gets that same grace.
#[derive(Clone, Debug)]
pub struct ExpiryTracker {
    started_ms: u64,
    open: BTreeMap<(String, String), u32>,
    closed_at: BTreeMap<(String, String), u64>,
}

impl ExpiryTracker {
    pub fn new(now_ms: u64) -> Self {
        ExpiryTracker { started_ms: now_ms, open: BTreeMap::new(), closed_at: BTreeMap::new() }
    }

    pub fn stream_opened(&mut self, address: &str, client: &str) {
        *self.open.entry((address.into(), client.into())).or_default() += 1;
    }

    pub fn stream_closed(&mut self, address: &str, client: &str, now_ms: u64) {
        let key = (address.to_owned(), client.to_owned());
        if let Some(n) = self.open.get_mut(&key) {
            *n -= 1;
            if *n == 0 {
                self.open.remove(&key);
                self.closed_at.insert(key, now_ms);
            }
        }
    }

    /// Entries whose holder has had no control stream for 30 s.
    pub fn due(&self, doc: &ControlDoc, now_ms: u64) -> Vec<Expiry> {
        doc.terminals
            .iter()
            .filter(|(a, e)| {
                let key = ((*a).clone(), e.holder.client.clone());
                if self.open.contains_key(&key) {
                    return false;
                }
                let since = self.started_ms.max(e.since_ms).max(self.closed_at.get(&key).copied().unwrap_or(0));
                now_ms >= since.saturating_add(limits::LEASE_EXPIRY_MS)
            })
            .map(|(a, e)| Expiry { address: a.clone(), client: e.holder.client.clone(), epoch: e.epoch })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    const A: &str = "cl_0000000000000000000000000a";
    const B: &str = "cl_0000000000000000000000000b";

    fn holder(c: &str) -> Holder {
        Holder::remote(c, "0011aabb", None, &format!("Browser {}", &c[c.len() - 1..]))
    }

    #[test]
    fn null_and_empty_documents_mean_local_control() {
        let d = ControlDoc::parse(&Value::Null).unwrap();
        assert_eq!(d, ControlDoc::default());
        assert_eq!(desktop_mode(&d, "t1"), DesktopMode::Mine);
        assert_eq!(d.to_value(), json!({"v": 1, "epoch": 0, "terminals": {}}));
    }

    #[test]
    fn grant_epoch_is_monotonic_across_clock_and_deletions() {
        assert_eq!(grant_epoch(0, 1_000), 1_000);
        assert_eq!(grant_epoch(5_000, 1_000), 5_001, "a clock behind the document still increases");
        let g = take(&ControlDoc::default(), "t1", holder(A), 1_000, |_| true).unwrap();
        assert_eq!((g.epoch, g.doc.epoch), (1_000, 1_000));
        let r = release(&g.doc, "t1", A, 1_000).unwrap().unwrap();
        assert_eq!(r.epoch, 1_000, "deletion keeps the document epoch");
        let g2 = take(&r, "t1", holder(B), 900, |_| true).unwrap();
        assert_eq!(g2.epoch, 1_001);
    }

    #[test]
    fn take_demotes_the_previous_holder_and_repeats_are_noops() {
        let g = take(&ControlDoc::default(), "t3", holder(A), 10, |_| true).unwrap();
        let again = take(&g.doc, "t3", holder(A), 20, |_| true).unwrap();
        assert_eq!((again.epoch, &again.doc), (10, &g.doc));
        let b = take(&g.doc, "t3", holder(B), 30, |_| true).unwrap();
        assert_eq!(b.previous.unwrap().holder.client, A);
        assert!(b.doc.is_current("t3", B, b.epoch) && !b.doc.is_current("t3", A, 10));
        assert_eq!(b.epoch, 30);
    }

    #[test]
    fn auto_rule() {
        let empty = ControlDoc::default();
        let inp = |core, in_layout, rea_by| AutoInput { core, in_layout, rea_by, client: A, session: "0011aabb" };
        assert_eq!(auto_decide(&empty, "t1", &inp(CoreKind::Desktop, true, None)), AutoDecision::Observe { holder: None });
        assert_eq!(auto_decide(&empty, "t1", &inp(CoreKind::Desktop, false, None)), AutoDecision::Grant);
        assert_eq!(auto_decide(&empty, "t1", &inp(CoreKind::Desktop, true, Some(A))), AutoDecision::Grant);
        assert_eq!(auto_decide(&empty, "t1", &inp(CoreKind::Desktop, true, Some(B))), AutoDecision::Observe { holder: None });
        assert_eq!(auto_decide(&empty, "t1", &inp(CoreKind::HubContainer, true, None)), AutoDecision::Grant);
        assert_eq!(auto_decide(&empty, "t1", &inp(CoreKind::HubSsh, true, None)), AutoDecision::Grant);
        let held = take(&empty, "t1", holder(B), 5, |_| true).unwrap().doc;
        assert_eq!(auto_decide(&held, "t1", &inp(CoreKind::HubContainer, false, Some(A))), AutoDecision::Observe { holder: Some(HolderView { label: "Browser b".into() }) });
        let mine = take(&empty, "t1", holder(A), 5, |_| true).unwrap().doc;
        assert_eq!(auto_decide(&mine, "t1", &inp(CoreKind::Desktop, true, None)), AutoDecision::Keep { epoch: 5 });
        assert!(grant(&held, "t1", holder(A), 6, |_| true).is_err_and(|e| e == LeaseError::Held));
    }

    #[test]
    fn release_expire_desktop_take_and_shutdown() {
        let g = take(&ControlDoc::default(), "t1", holder(A), 100, |_| true).unwrap().doc;
        assert_eq!(release(&g, "t1", B, 100), Err(LeaseError::NotHolder));
        assert_eq!(release(&g, "t1", A, 99), Err(LeaseError::NotHolder), "a stale epoch is not the holder");
        assert_eq!(release(&g, "t2", A, 100), Ok(None));
        assert!(expire(&g, "t1", A, 99).is_none(), "a newer grant is left alone");
        assert!(expire(&g, "t1", A, 100).unwrap().terminals.is_empty());
        let d = desktop_take(&g, "t1").unwrap();
        assert_eq!((d.terminals.len(), d.epoch), (0, 100));
        assert_eq!(desktop_mode(&g, "t1"), DesktopMode::Theirs { label: "Browser a".into() });
        assert!(desktop_take(&d, "t1").is_none());
        let two = take(&g, "t2", holder(B), 200, |_| true).unwrap().doc;
        let cleared = clear_all(&two).unwrap();
        assert!(cleared.terminals.is_empty() && cleared.epoch == 200);
        assert!(clear_all(&cleared).is_none());
    }

    #[test]
    fn non_live_entries_are_pruned_and_the_document_is_bounded() {
        let mut d = ControlDoc::default();
        for i in 1..=limits::REA_CONTROL_MAX_ENTRIES {
            d = take(&d, &format!("t{i}"), holder(A), i as u64, |_| true).unwrap().doc;
        }
        assert_eq!(take(&d, "t9999", holder(B), 10_000, |_| true), Err(LeaseError::Full));
        let pruned = take(&d, "t9999", holder(B), 10_000, |a| a == "t1").unwrap().doc;
        assert_eq!(pruned.terminals.keys().cloned().collect::<Vec<_>>(), vec!["t1".to_string(), "t9999".to_string()]);
    }

    #[test]
    fn parsing_is_strict() {
        let ok = json!({"v":1,"epoch":7,"terminals":{"t1":{"holder":{"kind":"remote","client":A,"session":"0011aabb","device":null,"label":"x"},"epoch":7,"since_ms":1}}});
        assert!(ControlDoc::parse(&ok).is_ok());
        assert_eq!(ControlDoc::parse(&json!({"v":2,"epoch":1})), Err(LeaseError::Unsupported(2)));
        for bad in [
            json!({"v":1,"epoch":7,"terminals":{"x/t1": ok["terminals"]["t1"]}}),
            json!({"v":1,"epoch":7,"terminals":{"t1": ok["terminals"]["t1"]}, "extra": 1}),
            json!({"v":1,"epoch":6,"terminals":{"t1": ok["terminals"]["t1"]}}),
            json!({"v":1,"epoch":7,"terminals":{"t1":{"holder":{"kind":"local","client":A,"session":"0011aabb","device":null,"label":"x"},"epoch":7,"since_ms":1}}}),
            json!({"v":1,"epoch":7,"terminals":{"t1":{"holder":{"kind":"remote","client":"me","session":"0011aabb","device":null,"label":"x"},"epoch":7,"since_ms":1}}}),
            json!({"v":1,"epoch":7,"terminals":{"t1":{"holder":{"kind":"remote","client":A,"session":"0011aabb","device":null,"label":"a\u{202E}b"},"epoch":7,"since_ms":1}}}),
            json!([1]),
        ] {
            assert!(ControlDoc::parse(&bad).is_err(), "{bad}");
        }
    }

    #[test]
    fn a_malformed_document_is_repaired_for_arbiters_and_the_next_write_heals_it() {
        let good = |c: &str, e: u64| json!({"holder": {"kind": "remote", "client": c, "session": "0011aabb", "device": null, "label": "x"}, "epoch": e, "since_ms": 1});
        // The review's case: one entry above the document epoch froze every transition.
        let ahead = json!({"v": 1, "epoch": 7, "terminals": {"t1": good(A, 5), "t2": good(B, 8)}});
        assert!(ControlDoc::parse(&ahead).is_err());
        let r = ControlDoc::parse_repairing(&ahead).unwrap();
        assert_eq!((r.doc.epoch, r.doc.terminals.len()), (8, 2));
        assert!(r.needs_write() && r.doc.check().is_ok());
        let g = take(&r.doc, "t3", holder(A), 9, |_| true).unwrap();
        assert!(g.epoch > 8 && g.doc.check().is_ok());
        assert!(release(&r.doc, "t2", B, 8).unwrap().is_some(), "the holder can release again");
        assert!(desktop_take(&r.doc, "t1").is_some());
        assert!(clear_all(&r.doc).is_some());

        // Bad entries are dropped one by one; the rest survive.
        let mixed = json!({"v": 1, "epoch": 9, "extra": true, "terminals": {
            "t1": good(A, 9),
            "x/t2": good(A, 3),
            "t3": {"holder": {"kind": "remote", "client": A, "session": "0011aabb", "device": null, "label": "a\u{202E}b"}, "epoch": 2, "since_ms": 1},
            "t4": {"holder": {"kind": "remote", "client": "desktop", "session": "0011aabb", "device": null, "label": "x"}, "epoch": 2, "since_ms": 1},
            "t5": {"holder": {"kind": "remote", "client": A, "session": "0011aabb", "device": null, "label": "x", "admin": true}, "epoch": 2, "since_ms": 1},
            "t6": "garbage"}});
        let r = ControlDoc::parse_repairing(&mixed).unwrap();
        assert_eq!(r.doc.terminals.keys().collect::<Vec<_>>(), ["t1"]);
        assert_eq!(r.repairs.len(), 6, "{:?}", r.repairs);
        assert_eq!(r.doc.epoch, 9);

        // Shapes beyond repair become the nearest valid document; a newer version is refused.
        for (v, epoch) in [(json!([1]), 0), (json!({"v": 1, "terminals": []}), 0), (json!({"epoch": "x", "terminals": {"t1": good(A, 4)}}), 4)] {
            let r = ControlDoc::parse_repairing(&v).unwrap();
            assert!(r.needs_write() && r.doc.check().is_ok() && r.doc.epoch == epoch, "{v}");
        }
        assert_eq!(ControlDoc::parse_repairing(&json!({"v": 2, "epoch": 1})), Err(LeaseError::Unsupported(2)));
        let fine = ControlDoc::parse_repairing(&take(&ControlDoc::default(), "t1", holder(A), 5, |_| true).unwrap().doc.to_value()).unwrap();
        assert!(!fine.needs_write());
        assert!(!ControlDoc::parse_repairing(&Value::Null).unwrap().needs_write());

        // Over 512 entries: the newest are kept.
        let mut terminals = serde_json::Map::new();
        for i in 1..=600u64 {
            terminals.insert(format!("t{i}"), good(A, i));
        }
        let r = ControlDoc::parse_repairing(&json!({"v": 1, "epoch": 600, "terminals": terminals})).unwrap();
        assert_eq!(r.doc.terminals.len(), limits::REA_CONTROL_MAX_ENTRIES);
        assert!(r.doc.terminals.contains_key("t600") && !r.doc.terminals.contains_key("t88"));
        assert!(r.doc.check().is_ok());
    }

    #[test]
    fn expiry_waits_30s_after_the_last_control_stream_and_grants_grace_on_start() {
        let d = take(&ControlDoc::default(), "t1", holder(A), 1_000, |_| true).unwrap().doc;
        let mut t = ExpiryTracker::new(50_000);
        assert!(t.due(&d, 79_999).is_empty(), "arbiter start grace");
        assert_eq!(t.due(&d, 80_000), vec![Expiry { address: "t1".into(), client: A.into(), epoch: 1_000 }]);
        t.stream_opened("t1", A);
        assert!(t.due(&d, 200_000).is_empty());
        t.stream_opened("t1", A);
        t.stream_closed("t1", A, 210_000);
        assert!(t.due(&d, 300_000).is_empty(), "a second stream is still open");
        t.stream_closed("t1", A, 220_000);
        assert!(t.due(&d, 249_999).is_empty());
        assert_eq!(t.due(&d, 250_000).len(), 1);
    }
}
