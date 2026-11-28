//! HERDR REA M08 (R4): this desktop's part in the controller lease.
//!
//! Each core that owns terminals keeps one compare-and-swap document, `rea.control`
//! (protocol/rea-protocol `src/lease.rs` holds the schema and every arbiter transition):
//! `{v:1, epoch, terminals:{"tN":{holder:{kind:"remote", client, session, device, label}, epoch, since_ms}}}`.
//! No document, a null value or no entry for a terminal: this desktop controls it (implicit
//! local control). An entry: that remote client types and sizes it, and this desktop watches.
//!
//! The desktop takes part only in connected mode: paired (`<app home>/connector/device.json`)
//! with remote access on (`connector/policy.json` says `v: 1, remote_access: true`, read as the
//! connector reads it). A standalone desktop never reads or writes `rea.control` and attaches
//! exactly as 0.6.0 does. The desktop's one write is "Take control": remove the entry with CAS,
//! at most 5 attempts; the connector (the arbiter) sees the doc event and demotes the remote
//! stream in place.
//!
//! In connected mode the desktop fails closed: a lease it cannot read (a failed or late
//! `doc.get`, a newer schema) makes its terminals watch, never type, until a read works.

use anyhow::{Result, anyhow, bail};
use serde_json::{Value, json};
use std::collections::{BTreeMap, BTreeSet, HashSet};
use std::io::Read as _;
use std::path::Path;
use std::time::{Duration, Instant};

/// The lease document's name on every core.
pub const DOC: &str = "rea.control";
/// The `rea.control` schema version this build reads and writes.
const VERSION: u64 = 1;
/// CAS attempts of a take before it gives up (contract: at most 5).
const TAKE_ATTEMPTS: usize = 5;
/// Holder labels are shown at most this long (contract: 64 characters).
const LABEL_MAX_CHARS: usize = 64;
/// `policy.json` is read only up to this size (the connector's limit, connector/src/policy.rs).
const POLICY_MAX_BYTES: u64 = 256 * 1024;
/// Who controls every terminal of a core whose `rea.control` is newer than this build.
pub const NEWER_LABEL: &str = "a newer Herdr REA";
/// A failed read is tried again after 0.5 s, then 1 s, 2 s, 4 s, and every 5 s after that.
const RETRY_FIRST: Duration = Duration::from_millis(500);
const RETRY_MAX: Duration = Duration::from_secs(5);

/// Who types into a terminal, as this desktop sees it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Mode {
    /// Connected mode and no entry: this desktop controls it.
    Mine,
    /// A remote client holds the lease (or a newer build's document says who does): this
    /// desktop only watches.
    Theirs { label: String },
    /// The lease does not apply: standalone, or a core that keeps no documents (no arbiter can
    /// write a lease there). The desktop types and sizes it as 0.6.0 does.
    Free,
    /// Connected mode, and that machine's `rea.control` could not be read: watch until it can.
    Unknown,
}

impl Mode {
    /// As `herdr-app ls` reports it.
    pub fn word(&self) -> &'static str {
        match self {
            Mode::Mine => "mine",
            Mode::Theirs { .. } => "theirs",
            Mode::Free => "free",
            Mode::Unknown => "unknown",
        }
    }
}

/// Connected mode, read from the app home's `connector/` folder (start, then every 5 s).
pub fn connected_mode() -> bool {
    connected_in(&crate::mods::app_dir().join("connector"))
}

/// Paired, and remote access on by the connector's own rule (`v` 1, `remote_access` true), so
/// the desktop and the connector agree on connected mode.
fn connected_in(dir: &Path) -> bool {
    dir.join("device.json").is_file() && read_policy(&dir.join("policy.json")).is_some_and(|p| p["v"].as_u64() == Some(VERSION) && p["remote_access"] == true)
}

/// `policy.json` as JSON: a regular file of at most 256 KiB. Never a FIFO or a device (opening
/// one could block the UI thread at start), never an unbounded read.
fn read_policy(path: &Path) -> Option<Value> {
    if !std::fs::metadata(path).ok()?.is_file() {
        return None;
    }
    let file = std::fs::File::open(path).ok()?;
    if !file.metadata().ok()?.is_file() {
        return None;
    }
    let mut bytes = Vec::new();
    file.take(POLICY_MAX_BYTES + 1).read_to_end(&mut bytes).ok()?;
    if bytes.len() as u64 > POLICY_MAX_BYTES {
        return None;
    }
    serde_json::from_slice(&bytes).ok()
}

/// The machine slot and core-local address of a terminal: `t3` is `("", "t3")` on this core,
/// `mac/t3` is `("mac", "t3")`, read with `doc.get {on: "mac"}`.
pub fn slot_of(address: &str) -> (&str, &str) {
    address.split_once('/').unwrap_or(("", address))
}

fn is_address(s: &str) -> bool {
    let b = s.as_bytes();
    (2..=8).contains(&b.len()) && b[0] == b't' && (b'1'..=b'9').contains(&b[1]) && b[2..].iter().all(|c| b"0123456789bcdfghjkmnpqrstvwxyz".contains(c))
}

// The TM-15 display rule, `is_bidi_control`, `is_invisible` and `is_stripped` of
// protocol/rea-protocol src/sanitize.rs, copied as they are there because the desktop does not
// depend on that crate. Keep the two in sync: `the_label_rule_is_the_protocol_crates` compares
// them.

fn is_bidi_control(c: char) -> bool {
    matches!(c, '\u{061C}' | '\u{200E}' | '\u{200F}' | '\u{202A}'..='\u{202E}' | '\u{2066}'..='\u{2069}')
}

fn is_invisible(c: char) -> bool {
    matches!(c,
        '\u{00AD}' | '\u{0600}'..='\u{0605}' | '\u{061C}' | '\u{06DD}' | '\u{070F}' | '\u{0890}'..='\u{0891}' | '\u{08E2}'
        | '\u{180E}' | '\u{200B}' | '\u{200E}' | '\u{200F}' | '\u{2028}' | '\u{2029}' | '\u{202A}'..='\u{202E}'
        | '\u{2060}'..='\u{2064}' | '\u{2066}'..='\u{206F}' | '\u{FEFF}' | '\u{FFF9}'..='\u{FFFB}'
        | '\u{110BD}' | '\u{110CD}' | '\u{13430}'..='\u{1343F}' | '\u{1BCA0}'..='\u{1BCA3}' | '\u{1D173}'..='\u{1D17A}'
        | '\u{E0000}'..='\u{E007F}'
        // Hangul fillers render as blanks.
        | '\u{115F}' | '\u{1160}' | '\u{3164}' | '\u{FFA0}')
}

fn is_stripped(c: char) -> bool {
    let u = c as u32;
    u < 0x20 || u == 0x7f || (0x80..=0x9f).contains(&u) || is_bidi_control(c) || is_invisible(c)
}

/// A holder's label as the banner shows it: the protocol's rule (plus U+200D, which a label
/// does not need), at most 64 characters; nothing visible left: "another device".
fn label(raw: Option<&str>) -> String {
    let shown: String = raw.unwrap_or_default().chars().filter(|c| !is_stripped(*c) && *c != '\u{200D}').take(LABEL_MAX_CHARS).collect();
    if shown.trim().is_empty() { "another device".into() } else { shown }
}

/// Holder labels by core-local terminal address.
pub type Holders = BTreeMap<String, String>;

/// The holders of one `rea.control` value, by core-local address. Lenient on purpose: every
/// entry under an address-shaped key counts (the arbiters repair the rest), so the desktop
/// watches rather than types when in doubt. Err: a newer schema this build cannot read.
pub fn holders(value: &Value) -> Result<Holders, String> {
    if let Some(v) = value.get("v").and_then(Value::as_u64).filter(|v| *v != VERSION) {
        return Err(format!("rea.control v{v} is newer than this build"));
    }
    let terminals = value.get("terminals").and_then(Value::as_object).into_iter().flatten();
    Ok(terminals
        .filter(|(address, entry)| is_address(address) && entry.is_object())
        .map(|(address, entry)| (address.clone(), label(entry.pointer("/holder/label").and_then(Value::as_str))))
        .collect())
}

/// What one good read of a slot's `rea.control` says.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Found {
    /// The holders by core-local address (none: this desktop controls every terminal there).
    Holders(Holders),
    /// A schema newer than this build: it cannot tell who holds what, so every terminal there
    /// watches (and a take refuses to write).
    Newer,
    /// That core keeps no documents (`needs_update`): no arbiter can write a lease there.
    NoDocuments,
}

/// What a `rea.control` value says.
pub fn found(value: &Value) -> Found {
    holders(value).map_or(Found::Newer, Found::Holders)
}

/// One read of a slot's `rea.control`: its version, and what it says.
pub type Read = (u64, Found);

/// One slot's lease, as last read.
#[derive(Debug, Default)]
struct Slot {
    /// The version of the document read (or written by a take).
    version: u64,
    /// The last good read; None until one works (views wait, then watch: fail closed).
    found: Option<Found>,
    /// The last read failed: tried again at `retry_at`, later after each failure in a row.
    failed: bool,
    failures: u32,
    retry_at: Option<Instant>,
    reading: bool,
    /// A change was announced during a read: read once more after it.
    again: bool,
    /// The next read counts whatever its version: after a new core connection, missed events,
    /// or a take that found an older document, that core's `rea.control` may have started
    /// over (a reinstalled or wiped core, a machine name now on another core).
    fresh: bool,
}

/// Every machine slot's lease, in connected mode.
#[derive(Debug, Default)]
pub struct Leases {
    connected: bool,
    slots: BTreeMap<String, Slot>,
}

/// How long after `failures` failed reads in a row the next one is tried.
fn retry_after(failures: u32) -> Duration {
    RETRY_FIRST.saturating_mul(1 << failures.saturating_sub(1).min(4)).min(RETRY_MAX)
}

impl Leases {
    pub fn new(connected: bool) -> Self {
        Leases { connected, slots: BTreeMap::new() }
    }

    pub fn connected(&self) -> bool {
        self.connected
    }

    /// Connected mode as read now; true when it changed (every view's mode may change).
    pub fn set_connected(&mut self, on: bool) -> bool {
        if on == self.connected {
            return false;
        }
        self.connected = on;
        self.slots.clear();
        true
    }

    /// The mode of a terminal (`t3` or `mac/t3`) now: Unknown while its lease is not known.
    pub fn mode_for(&self, address: &str) -> Mode {
        self.known_mode(address).unwrap_or(Mode::Unknown)
    }

    /// The mode once decided. None while connected, its machine's `rea.control` not read yet
    /// and no read failed: a new view waits for it before attaching. A lease that cannot be
    /// read is Unknown (watch), never Free.
    pub fn known_mode(&self, address: &str) -> Option<Mode> {
        if !self.connected {
            return Some(Mode::Free);
        }
        let (slot, local) = slot_of(address);
        let s = self.slots.get(slot)?;
        Some(match &s.found {
            Some(Found::Holders(h)) => h.get(local).map_or(Mode::Mine, |label| Mode::Theirs { label: label.clone() }),
            Some(Found::Newer) => Mode::Theirs { label: NEWER_LABEL.into() },
            Some(Found::NoDocuments) => Mode::Free,
            None if s.failed => Mode::Unknown,
            None => return None,
        })
    }

    /// Whether `slot` needs a read for a new view (connected, never read well, none running).
    pub fn needs_read(&self, slot: &str) -> bool {
        self.connected && self.slots.get(slot).is_none_or(|s| s.found.is_none() && !s.reading)
    }

    /// Slots whose last read failed and whose next try is due at `now`.
    pub fn due(&self, now: Instant) -> Vec<String> {
        self.slots.iter().filter(|(_, s)| s.failed && !s.reading && s.retry_at.is_none_or(|t| t <= now)).map(|(k, _)| k.clone()).collect()
    }

    /// A read is starting; false when one is already running (it reads again after).
    pub fn begin_read(&mut self, slot: &str) -> bool {
        let s = self.slots.entry(slot.to_owned()).or_default();
        if s.reading {
            s.again = true;
            return false;
        }
        s.reading = true;
        true
    }

    /// A read finished: `(version, what it says)`, or the core call failed. Returns whether to
    /// read once more. An older version than one already seen is ignored, unless the slot is
    /// fresh (its document may have started over).
    pub fn finish_read(&mut self, slot: &str, read: Result<Read>) -> bool {
        if !self.connected {
            return false;
        }
        let s = self.slots.entry(slot.to_owned()).or_default();
        s.reading = false;
        match read {
            Ok((version, found)) if s.found.is_none() || s.fresh || version >= s.version => {
                (s.version, s.found, s.failed, s.failures, s.retry_at) = (version, Some(found), false, 0, None);
                // A read asked for meanwhile follows: it counts whatever its version too.
                s.fresh &= s.again;
            }
            Ok(_) => {}
            Err(_) => {
                // Keep the last good read; with none, views watch (Unknown) until one works.
                s.failures = s.failures.saturating_add(1);
                (s.failed, s.retry_at) = (true, Some(Instant::now() + retry_after(s.failures)));
            }
        }
        std::mem::take(&mut s.again)
    }

    /// A change on a slot without views: forget it, so a later view reads it fresh (a read
    /// running now reads once more).
    pub fn forget(&mut self, slot: &str) {
        let Some(s) = self.slots.get_mut(slot) else { return };
        if s.reading {
            s.again = true;
        } else {
            self.slots.remove(slot);
        }
    }

    /// What the event drain saw, given the slots that open views show (`open`): lease writes on
    /// `slots`, or (`all`) events were missed or the subscription is new. Forgets what may be
    /// stale where no view shows it (on `all`, every such slot), and returns the slots to read
    /// now: the changed ones with views (on `all`, every one with views, as fresh reads), plus
    /// failed ones whose retry is due.
    pub fn changed(&mut self, all: bool, slots: &HashSet<String>, open: &BTreeSet<String>, now: Instant) -> Vec<String> {
        if !self.connected {
            return Vec::new();
        }
        let stale: Vec<String> = if all {
            self.slots.keys().filter(|s| !open.contains(*s)).cloned().collect()
        } else {
            slots.iter().filter(|s| !open.contains(*s)).cloned().collect()
        };
        for slot in &stale {
            self.forget(slot);
        }
        let mut read: BTreeSet<String> = if all {
            for slot in open {
                if let Some(s) = self.slots.get_mut(slot) {
                    s.fresh = true;
                }
            }
            open.clone()
        } else {
            slots.iter().filter(|s| open.contains(*s)).cloned().collect()
        };
        read.extend(self.due(now).into_iter().filter(|s| open.contains(s)));
        read.into_iter().collect()
    }

    /// A take wrote `version` without `local`'s entry (or found none at `version`): watch no
    /// more, at once. When the slot holds a newer version, either a newer read already landed
    /// or that core's document started over: the read that follows every take decides,
    /// whatever its version.
    pub fn taken(&mut self, slot: &str, local: &str, version: u64) {
        let Some(s) = self.slots.get_mut(slot) else { return };
        match &mut s.found {
            Some(Found::Holders(h)) if s.fresh || version >= s.version => {
                h.remove(local);
                (s.version, s.fresh) = (version, false);
            }
            _ => s.fresh = true,
        }
    }

    /// A new core connection: slots no view shows are forgotten; the others are read again by
    /// the new subscription, and that read counts whatever its version (views keep their mode
    /// meanwhile).
    pub fn reconnected(&mut self, open: &BTreeSet<String>) {
        self.slots.retain(|slot, _| open.contains(slot));
        for s in self.slots.values_mut() {
            (s.reading, s.again, s.fresh, s.failures, s.retry_at) = (false, false, true, 0, None);
        }
    }
}

/// Reads one slot's `rea.control`: its version, and what it says.
pub fn read(core: &crate::hc::Core, slot: &str) -> Result<Read> {
    let on = (!slot.is_empty()).then_some(slot);
    let got = match core.call_timeout("doc.get", json!({"name": DOC, "on": on}), timeout(slot)) {
        // That machine's core keeps no documents: no arbiter can write a lease there.
        Err(e) if crate::hc::error_kind(&e) == Some("needs_update") => return Ok((0, Found::NoDocuments)),
        got => got?,
    };
    let version = got["version"].as_u64().ok_or_else(|| anyhow!("rea.control has no version"))?;
    Ok((version, found(&got["value"])))
}

/// How long a lease read or write may take: shorter than a new view's wait for its lease
/// (terminal.rs `LEASE_WAIT`), so a read that works is always waited for.
fn timeout(slot: &str) -> Duration {
    Duration::from_secs(if slot.is_empty() { 3 } else { 5 })
}

/// What a take did.
#[derive(Debug, PartialEq, Eq)]
pub struct Taken {
    /// An entry was there and is gone (false: this desktop already controlled it).
    pub removed: bool,
    /// The document's version after the take.
    pub version: u64,
}

/// Whether a `doc.set` was applied, or lost to another writer.
pub enum Cas {
    Written(u64),
    Conflict,
}

/// `value` without the entry of `local`. None: no entry, nothing to write. Everything else in
/// the document (the epoch, other entries, fields of newer builds) is kept as it is.
fn without(value: &Value, local: &str) -> Result<Option<Value>> {
    if let Some(v) = value.get("v").and_then(Value::as_u64).filter(|v| *v != VERSION) {
        bail!("rea.control v{v} is newer than this build: it cannot take control");
    }
    if value.pointer(&format!("/terminals/{local}")).is_none() {
        return Ok(None);
    }
    let mut next = value.clone();
    next["terminals"].as_object_mut().map(|t| t.remove(local));
    Ok(Some(next))
}

/// "Take control" on any store: read, remove the entry, write at the version read; on a
/// conflict read again and decide again, at most 5 times. Nothing is queued or retried later.
pub fn take_with(local: &str, mut get: impl FnMut() -> Result<(Value, u64)>, mut set: impl FnMut(&Value, u64) -> Result<Cas>) -> Result<Taken> {
    if !is_address(local) {
        bail!("{local:?} is not a terminal address");
    }
    for _ in 0..TAKE_ATTEMPTS {
        let (value, version) = get()?;
        let Some(next) = without(&value, local)? else { return Ok(Taken { removed: false, version }) };
        if let Cas::Written(version) = set(&next, version)? {
            return Ok(Taken { removed: true, version });
        }
    }
    bail!("rea.control kept changing: take control gave up after {TAKE_ATTEMPTS} attempts")
}

/// "Take control" of `local` on `slot`'s core (`doc.get`/`doc.set`, with `on` for a machine).
pub fn take(core: &crate::hc::Core, slot: &str, local: &str) -> Result<Taken> {
    let on = (!slot.is_empty()).then_some(slot);
    take_with(
        local,
        || {
            let got = core.call_timeout("doc.get", json!({"name": DOC, "on": on}), timeout(slot))?;
            Ok((got["value"].clone(), got["version"].as_u64().ok_or_else(|| anyhow!("rea.control has no version"))?))
        },
        |value, version| match core.call_timeout("doc.set", json!({"name": DOC, "on": on, "version": version, "value": value}), timeout(slot)) {
            Ok(r) => Ok(Cas::Written(r["version"].as_u64().unwrap_or(version + 1))),
            Err(e) if crate::hc::error_kind(&e) == Some("conflict") => Ok(Cas::Conflict),
            Err(e) => Err(e),
        },
    )
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::path::PathBuf;

    fn read_dir_json(dir: &str, prefix: &str) -> Vec<(String, Value)> {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join(dir);
        let mut out: Vec<(String, Value)> = std::fs::read_dir(&dir)
            .unwrap_or_else(|e| panic!("{}: {e}", dir.display()))
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|x| x == "json") && p.file_name().unwrap().to_string_lossy().starts_with(prefix))
            .map(|p| (p.file_name().unwrap().to_string_lossy().into_owned(), serde_json::from_str(&std::fs::read_to_string(&p).unwrap()).unwrap()))
            .collect();
        out.sort_by(|a, b| a.0.cmp(&b.0));
        out
    }

    /// protocol/rea-protocol/fixtures/rea-control/*.json: the documents the connector and the Hub write.
    fn fixtures() -> Vec<(String, Value)> {
        let out = read_dir_json("protocol/rea-protocol/fixtures/rea-control", "");
        assert!(out.len() >= 4, "{out:?}");
        out
    }

    fn fixture(name: &str) -> Value {
        fixtures().into_iter().find(|(n, _)| n == name).unwrap().1
    }

    fn connected(slot: &str, value: &Value, version: u64) -> Leases {
        let mut l = Leases::new(true);
        assert!(l.begin_read(slot));
        assert!(!l.finish_read(slot, Ok((version, found(value)))));
        l
    }

    fn far() -> Instant {
        Instant::now() + Duration::from_secs(3600)
    }

    #[test]
    fn every_fixture_reads_as_its_holders() {
        for (name, value) in fixtures() {
            let h = holders(&value).unwrap_or_else(|e| panic!("{name}: {e}"));
            let entries = value.get("terminals").and_then(Value::as_object).cloned().unwrap_or_default();
            assert_eq!(h.len(), entries.len(), "{name}");
            for (address, entry) in &entries {
                assert_eq!(h[address], label(entry.pointer("/holder/label").and_then(Value::as_str)), "{name} {address}");
            }
        }
        assert!(holders(&fixture("none.json")).unwrap().is_empty());
        assert!(holders(&fixture("empty.json")).unwrap().is_empty());
        assert_eq!(holders(&fixture("one-holder.json")).unwrap(), BTreeMap::from([("t3".to_owned(), "Firefox · laptop".to_owned())]));
        assert_eq!(holders(&fixture("two-holders.json")).unwrap().keys().collect::<Vec<_>>(), ["t1", "t1b"]);
    }

    /// protocol/rea-protocol/fixtures/malicious/rea-control-*.json: what a hostile or newer
    /// writer can leave in rea.control. The desktop never types because of one, and never
    /// shows a control character.
    #[test]
    fn malicious_fixtures_never_make_the_desktop_type_blindly() {
        let all = read_dir_json("protocol/rea-protocol/fixtures/malicious", "rea-control-");
        let names: Vec<&str> = all.iter().map(|(n, _)| n.as_str()).collect();
        for expected in ["rea-control-bad-client.json", "rea-control-bidi-label.json", "rea-control-epoch-ahead.json", "rea-control-one-hop.json", "rea-control-v2.json"] {
            assert!(names.contains(&expected), "{expected} missing: {names:?}");
        }
        for (name, value) in &all {
            let l = connected("", value, 5);
            let t3 = l.mode_for("t3");
            match name.as_str() {
                // Lenient: an entry the arbiter would repair still counts here; the desktop watches.
                "rea-control-bad-client.json" | "rea-control-epoch-ahead.json" => assert_eq!(t3, Mode::Theirs { label: "x".into() }, "{name}"),
                "rea-control-bidi-label.json" => {
                    assert_eq!(t3, Mode::Theirs { label: "evilgnp.exe".into() }, "{name}");
                    let Mode::Theirs { label } = t3 else { unreachable!() };
                    assert!(!label.contains('\u{202E}'));
                }
                // A key that is not a core-local address is no entry: no holder for t3 (or x/t3).
                "rea-control-one-hop.json" => {
                    assert_eq!(t3, Mode::Mine, "{name}");
                    assert!(holders(value).unwrap().is_empty());
                }
                // A newer schema: every terminal on that core watches; a take refuses to write.
                "rea-control-v2.json" => {
                    assert_eq!(t3, Mode::Theirs { label: NEWER_LABEL.into() }, "{name}");
                    assert_eq!(l.mode_for("t9zz"), Mode::Theirs { label: NEWER_LABEL.into() }, "{name}");
                    assert!(without(value, "t3").is_err());
                }
                _ => {}
            }
            // Any of them: an address-shaped entry always means watch, and no label shows a
            // control or invisible character.
            let entries = value.get("terminals").and_then(Value::as_object).cloned().unwrap_or_default();
            for address in entries.keys().filter(|a| is_address(a)) {
                assert_eq!(l.mode_for(address).word(), "theirs", "{name} {address}");
            }
            if let Ok(h) = holders(value) {
                for label in h.values() {
                    assert!(!label.chars().any(is_stripped), "{name}: {label:?}");
                }
            }
        }
    }

    #[test]
    fn modes_follow_the_fixtures_on_each_machine() {
        let one = fixture("one-holder.json");
        let l = connected("", &one, 4);
        assert_eq!(l.mode_for("t3"), Mode::Theirs { label: "Firefox · laptop".into() });
        assert_eq!(l.mode_for("t1"), Mode::Mine, "no entry: this desktop controls it");
        assert_eq!(l.known_mode("mac/t3"), None, "another machine's lease is not read yet");
        assert_eq!(l.mode_for("mac/t3"), Mode::Unknown, "not read yet: never Free while connected");
        let mut l = connected("mac", &fixture("two-holders.json"), 9);
        assert_eq!(l.mode_for("mac/t1b"), Mode::Theirs { label: "Pixel 9".into() });
        assert_eq!(l.mode_for("mac/t3"), Mode::Mine);
        assert_eq!(l.mode_for("t1"), Mode::Unknown, "this core's lease is not read yet");
        // A newer read wins; an older one that arrives late does not.
        l.begin_read("mac");
        l.finish_read("mac", Ok((10, found(&fixture("empty.json")))));
        assert_eq!(l.mode_for("mac/t1b"), Mode::Mine);
        l.begin_read("mac");
        l.finish_read("mac", Ok((9, found(&fixture("two-holders.json")))));
        assert_eq!(l.mode_for("mac/t1b"), Mode::Mine, "a stale read is ignored");
        for (name, value) in fixtures() {
            let l = connected("", &value, 1);
            for address in holders(&value).unwrap().keys() {
                assert_eq!(l.mode_for(address).word(), "theirs", "{name}");
            }
            assert_eq!(l.mode_for("t9zz").word(), "mine", "{name}");
        }
    }

    #[test]
    fn standalone_never_applies_the_lease() {
        let mut l = Leases::new(false);
        assert_eq!(l.known_mode("t3"), Some(Mode::Free));
        assert!(!l.needs_read(""), "standalone reads nothing");
        assert!(!l.finish_read("", Ok((1, found(&fixture("one-holder.json"))))));
        assert_eq!(l.mode_for("t3"), Mode::Free, "a late read is ignored");
        assert!(l.changed(true, &HashSet::new(), &BTreeSet::from(["".to_owned()]), far()).is_empty());
        assert!(l.set_connected(true));
        assert!(l.needs_read(""));
        assert_eq!(l.known_mode("t3"), None);
        assert!(!l.set_connected(true));
        let mut l = connected("", &fixture("one-holder.json"), 1);
        assert!(l.set_connected(false));
        assert_eq!(l.mode_for("t3"), Mode::Free, "remote access off: the desktop types again");
    }

    #[test]
    fn connected_mode_needs_a_pairing_and_remote_access_on() {
        let dir = crate::test_tmp().join(format!("herdr-lease-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let policy = dir.join("policy.json");
        assert!(!connected_in(&dir));
        std::fs::write(&policy, r#"{"v":1,"remote_access":true}"#).unwrap();
        assert!(!connected_in(&dir), "not paired");
        std::fs::write(dir.join("device.json"), r#"{"v":1}"#).unwrap();
        assert!(connected_in(&dir));
        // The connector's rule (connector/src/policy.rs): v 1 and remote_access true, else off.
        for text in [r#"{"v":1,"remote_access":false}"#, r#"{"v":1}"#, r#"{"remote_access":"true"}"#, r#"{"remote_access":true}"#, r#"{"v":2,"remote_access":true}"#, r#"{"v":1.0,"remote_access":true}"#, "not json"] {
            std::fs::write(&policy, text).unwrap();
            assert!(!connected_in(&dir), "{text}");
        }
        // At most 256 KiB, as the connector reads it.
        let padded = |n: usize| format!(r#"{{"v":1,"remote_access":true,"pad":"{}"}}"#, "x".repeat(n));
        let base = padded(0).len();
        std::fs::write(&policy, padded(POLICY_MAX_BYTES as usize - base)).unwrap();
        assert!(connected_in(&dir), "exactly 256 KiB");
        std::fs::write(&policy, padded(POLICY_MAX_BYTES as usize - base + 1)).unwrap();
        assert!(!connected_in(&dir), "over 256 KiB");
        // A folder in its place is not a policy.
        std::fs::remove_file(&policy).unwrap();
        std::fs::create_dir(&policy).unwrap();
        assert!(!connected_in(&dir));
        std::fs::remove_dir(&policy).unwrap();
        // A FIFO is never opened: opening one would block the UI thread at start.
        #[cfg(unix)]
        {
            use std::os::unix::ffi::OsStrExt as _;
            let c = std::ffi::CString::new(policy.as_os_str().as_bytes()).unwrap();
            // SAFETY: a valid NUL-terminated path; mkfifo only creates a file.
            assert_eq!(unsafe { libc::mkfifo(c.as_ptr(), 0o600) }, 0);
            let (tx, rx) = std::sync::mpsc::channel();
            let d = dir.clone();
            std::thread::spawn(move || tx.send(connected_in(&d)).unwrap());
            assert_eq!(rx.recv_timeout(Duration::from_secs(5)), Ok(false), "a FIFO policy.json must neither block nor count");
            std::fs::remove_file(&policy).unwrap();
        }
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[test]
    fn unreadable_leases_fail_closed() {
        // A newer schema: every terminal there watches, labelled.
        let l = connected("", &json!({"v": 2, "epoch": 1, "terminals": {"t1": {}}}), 3);
        assert_eq!(l.mode_for("t1"), Mode::Theirs { label: NEWER_LABEL.into() });
        assert_eq!(l.mode_for("t2"), Mode::Theirs { label: NEWER_LABEL.into() }, "a newer schema: no terminal there is typed into");
        // The first read fails (an error or a timeout): watch, never Free; retried with backoff.
        let mut l = Leases::new(true);
        assert!(l.begin_read("mac"));
        assert_eq!(l.known_mode("mac/t1"), None, "reading: a new view waits");
        let before = Instant::now();
        l.finish_read("mac", Err(anyhow!("doc.get: no reply from core in 5s")));
        assert_eq!(l.known_mode("mac/t1"), Some(Mode::Unknown), "never read well: watch");
        assert_eq!(l.mode_for("mac/t1").word(), "unknown");
        assert!(l.needs_read("mac"), "a new view asks again at once");
        assert!(l.due(before).is_empty(), "not due at once");
        assert_eq!(l.due(before + Duration::from_millis(600)), ["mac"], "tried again after 0.5 s");
        // Failures in a row back off: 0.5 s, 1 s, 2 s, 4 s, then every 5 s.
        assert_eq!((1..=7).map(retry_after).map(|d| d.as_millis()).collect::<Vec<_>>(), [500, 1000, 2000, 4000, 5000, 5000, 5000]);
        for _ in 0..3 {
            l.begin_read("mac");
            l.finish_read("mac", Err(anyhow!("unavailable")));
        }
        let now = Instant::now();
        assert!(l.due(now + Duration::from_millis(3900)).is_empty() && l.due(now + Duration::from_millis(4100)) == ["mac"]);
        // Then a read works: the mode is known, and nothing is retried.
        l.begin_read("mac");
        l.finish_read("mac", Ok((2, found(&fixture("one-holder.json")))));
        assert_eq!(l.mode_for("mac/t3"), Mode::Theirs { label: "Firefox · laptop".into() });
        assert_eq!(l.mode_for("mac/t1"), Mode::Mine);
        assert!(l.due(far()).is_empty());
        // A later failure keeps the last good read, and is tried again.
        let mut l = connected("", &fixture("one-holder.json"), 5);
        l.begin_read("");
        assert!(!l.begin_read(""), "one read at a time");
        assert!(l.finish_read("", Err(anyhow!("no reply from core"))), "a change came during the read: read again");
        assert_eq!(l.mode_for("t3").word(), "theirs", "a failed read keeps the last good one");
        assert_eq!(l.mode_for("t1").word(), "mine");
        assert_eq!(l.due(far()), [""]);
        // A core that keeps no documents (an older machine): no lease can exist there.
        let mut l = Leases::new(true);
        l.begin_read("old");
        l.finish_read("old", Ok((0, Found::NoDocuments)));
        assert_eq!(l.mode_for("old/t1"), Mode::Free);
    }

    #[test]
    fn labels_are_shown_safely() {
        // Lenient: bad addresses and non-objects are not entries; labels are shown safely.
        let odd = json!({"epoch": "x", "terminals": {"x/t1": {}, "t2": "garbage", "t3": {"holder": {"label": "a\u{202E}b\u{1b}[31m"}}, "t4": {}}});
        let h = holders(&odd).unwrap();
        assert_eq!(h, BTreeMap::from([("t3".to_owned(), "ab[31m".to_owned()), ("t4".to_owned(), "another device".to_owned())]));
        assert_eq!(label(Some("x".repeat(100).as_str())).chars().count(), 64);
        // Invisible-only labels (TM-15): Hangul fillers, a soft hyphen, the Mongolian vowel
        // separator, format characters, tags, a joiner: nothing to show.
        for blank in ["\u{3164}\u{3164}\u{3164}", "\u{115F}\u{1160}\u{FFA0}", "\u{00AD}", "\u{180E}", "\u{0600}\u{06DD}\u{070F}\u{08E2}", "\u{FFF9}\u{FFFB}\u{110BD}\u{13430}\u{1BCA0}\u{1D173}", "\u{E0041}\u{E007F}", "\u{200B}\u{200D}\u{2060}\u{FEFF}", " \u{3164} "] {
            assert_eq!(label(Some(blank)), "another device", "{blank:?}");
        }
        assert_eq!(label(Some("Pixel\u{00AD} 9\u{3164}")), "Pixel 9");
        assert_eq!(label(None), "another device");
    }

    /// The desktop keeps a copy of the protocol crate's display rule: they must not drift.
    #[test]
    fn the_label_rule_is_the_protocol_crates() {
        fn body(src: &str, f: &str) -> String {
            // A Windows checkout may have CRLF line endings.
            let src = &src.replace("\r\n", "\n");
            let start = src.find(&format!("fn {f}(c: char) -> bool {{")).unwrap_or_else(|| panic!("fn {f} not found"));
            let rest = &src[start..];
            rest[..rest.find("\n}\n").unwrap()].split_whitespace().collect::<Vec<_>>().join(" ")
        }
        let root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
        let ours = std::fs::read_to_string(root.join("src/control_lease.rs")).unwrap();
        let theirs = std::fs::read_to_string(root.join("protocol/rea-protocol/src/sanitize.rs")).unwrap();
        for f in ["is_bidi_control", "is_invisible", "is_stripped"] {
            assert_eq!(body(&ours, f), body(&theirs, f), "{f}: keep it as protocol/rea-protocol src/sanitize.rs has it");
        }
    }

    #[test]
    fn slots_without_views_are_forgotten_and_read_fresh() {
        let open = |slots: &[&str]| slots.iter().map(|s| (*s).to_owned()).collect::<BTreeSet<String>>();
        let none = HashSet::<String>::new;
        // Known with a holder, no view on it: missed events (or a new subscription) forget it,
        // so a view opened later waits for a fresh read instead of attaching in the old mode.
        let mut l = connected("mac", &fixture("two-holders.json"), 9);
        l.begin_read("");
        l.finish_read("", Ok((1, found(&fixture("one-holder.json")))));
        assert_eq!(l.changed(true, &none(), &open(&[""]), Instant::now()), [""], "every slot with views is read");
        assert_eq!(l.known_mode("mac/t1b"), None, "no view showed mac: forgotten");
        assert!(l.needs_read("mac"));
        assert_eq!(l.mode_for("t3").word(), "theirs", "a slot with views keeps its mode until the read lands");
        // A lease write on a slot without views: forgotten; with views: read.
        let mut l = connected("mac", &fixture("two-holders.json"), 9);
        assert!(l.changed(false, &HashSet::from(["mac".to_owned()]), &open(&[""]), Instant::now()).is_empty());
        assert_eq!(l.known_mode("mac/t1b"), None);
        let mut l = connected("mac", &fixture("two-holders.json"), 9);
        assert_eq!(l.changed(false, &HashSet::from(["mac".to_owned()]), &open(&["mac"]), Instant::now()), ["mac"]);
        // A read running on a slot that is forgotten reads once more after it.
        let mut l = connected("", &fixture("one-holder.json"), 1);
        l.forget("");
        assert!(l.needs_read("") && l.known_mode("t3").is_none());
        assert!(l.begin_read(""));
        l.forget("");
        assert!(l.finish_read("", Ok((2, found(&fixture("empty.json"))))));
        // Missed events: a read of a slot with views counts whatever its version (that core's
        // document may have started over), and so does a read asked for while it ran.
        let mut l = connected("mac", &fixture("two-holders.json"), 9);
        assert!(l.begin_read("mac"));
        assert_eq!(l.changed(true, &none(), &open(&["mac"]), Instant::now()), ["mac"]);
        assert!(!l.begin_read("mac"), "running: once more after it");
        assert!(l.finish_read("mac", Ok((5, found(&fixture("one-holder.json"))))));
        assert_eq!(l.mode_for("mac/t3").word(), "theirs", "accepted although older than 9");
        assert_eq!(l.mode_for("mac/t1b"), Mode::Mine);
        assert!(l.begin_read("mac"));
        assert!(!l.finish_read("mac", Ok((2, found(&fixture("empty.json"))))));
        assert_eq!(l.mode_for("mac/t3"), Mode::Mine, "the read asked for meanwhile counts too, although older than 5");
        l.begin_read("mac");
        l.finish_read("mac", Ok((1, found(&fixture("one-holder.json")))));
        assert_eq!(l.mode_for("mac/t3"), Mode::Mine, "fresh once: the version guard is back");
        // Failed slots with views are read again when due, on any drain tick.
        let mut l = Leases::new(true);
        l.begin_read("");
        l.finish_read("", Err(anyhow!("unavailable")));
        assert!(l.changed(false, &none(), &open(&[""]), Instant::now()).is_empty(), "not due yet");
        assert_eq!(l.changed(false, &none(), &open(&[""]), far()), [""]);
        assert!(l.changed(false, &none(), &open(&[]), far()).is_empty(), "no view: not read");
    }

    #[test]
    fn a_new_connection_resets_what_is_known() {
        let open = BTreeSet::from(["".to_owned()]);
        // Known at version 9 with a holder; the new core's rea.control is at 2 and empty.
        let mut l = connected("", &fixture("one-holder.json"), 9);
        l.begin_read("mac");
        l.finish_read("mac", Ok((4, found(&fixture("two-holders.json")))));
        assert!(l.begin_read(""), "a read of the old connection was running");
        l.reconnected(&open);
        assert_eq!(l.known_mode("mac/t1b"), None, "no view showed mac: forgotten");
        assert_eq!(l.mode_for("t3").word(), "theirs", "views keep their mode until the read lands");
        assert!(l.begin_read(""), "the old connection's read is gone");
        assert!(!l.finish_read("", Ok((2, found(&fixture("empty.json"))))));
        assert_eq!(l.mode_for("t3"), Mode::Mine, "the first read on the new connection counts");
        l.begin_read("");
        l.finish_read("", Ok((1, found(&fixture("one-holder.json")))));
        assert_eq!(l.mode_for("t3"), Mode::Mine, "then older reads are ignored again");
    }

    #[test]
    fn taking_removes_only_that_entry_with_cas() {
        type Racer = Box<dyn FnMut(&mut Value)>;
        struct Store { value: Value, version: u64, sets: usize, racers: Vec<Racer> }
        let run = |store: &mut Store, local: &str| {
            let cell = std::cell::RefCell::new(&mut *store);
            take_with(local, || { let s = cell.borrow(); Ok((s.value.clone(), s.version)) }, |next, version| {
                let mut s = cell.borrow_mut();
                s.sets += 1;
                if let Some(mut race) = (!s.racers.is_empty()).then(|| s.racers.remove(0)) {
                    race(&mut s.value);
                    s.version += 1;
                }
                if version != s.version { return Ok(Cas::Conflict); }
                (s.value, s.version) = (next.clone(), s.version + 1);
                Ok(Cas::Written(s.version))
            })
        };
        let two = fixture("two-holders.json");
        let mut s = Store { value: two.clone(), version: 7, sets: 0, racers: vec![] };
        assert_eq!(run(&mut s, "t1b").unwrap(), Taken { removed: true, version: 8 });
        let mut expected = two.clone();
        expected["terminals"].as_object_mut().unwrap().remove("t1b");
        assert_eq!(s.value, expected, "the epoch and the other holder are kept");
        assert_eq!(s.value["epoch"], two["epoch"]);
        assert_eq!(run(&mut s, "t1b").unwrap(), Taken { removed: false, version: 8 }, "already mine: no write");
        assert_eq!(s.sets, 1);
        for none in ["none.json", "empty.json"] {
            let mut s = Store { value: fixture(none), version: 2, sets: 0, racers: vec![] };
            assert_eq!(run(&mut s, "t3").unwrap(), Taken { removed: false, version: 2 }, "{none}");
            assert_eq!(s.sets, 0);
        }
        // Another writer gets in first: read again and decide again.
        let mut s = Store { value: fixture("one-holder.json"), version: 1, sets: 0, racers: vec![Box::new(|v: &mut Value| v["epoch"] = json!(1764000000999u64))] };
        assert!(run(&mut s, "t3").unwrap().removed);
        assert_eq!((s.sets, s.value["epoch"].as_u64(), s.value["terminals"].as_object().unwrap().len()), (2, Some(1764000000999), 0));
        // The racer released it meanwhile: nothing left to take, nothing written.
        let mut s = Store { value: fixture("one-holder.json"), version: 1, sets: 0, racers: vec![Box::new(|v: &mut Value| { v["terminals"] = json!({}); })] };
        assert_eq!(run(&mut s, "t3").unwrap(), Taken { removed: false, version: 2 });
        // Five conflicts: give up; nothing queued for later.
        let racers: Vec<Racer> = (0..5).map(|i| Box::new(move |v: &mut Value| v["epoch"] = json!(i)) as Racer).collect();
        let mut s = Store { value: fixture("one-holder.json"), version: 1, sets: 0, racers };
        assert!(run(&mut s, "t3").unwrap_err().to_string().contains("5 attempts"));
        assert_eq!((s.sets, s.value["terminals"]["t3"].is_object()), (5, true));
        // Never a write this build cannot read back, nor an address that is not one.
        let mut s = Store { value: json!({"v": 2, "terminals": {"t3": {}}}), version: 1, sets: 0, racers: vec![] };
        assert!(run(&mut s, "t3").is_err());
        assert!(run(&mut s, "mac/t3").is_err() && run(&mut s, "spk-main").is_err());
        assert_eq!(s.sets, 0);
        // After a take the slot shows Mine at once, and a stale read cannot bring the entry back.
        let mut l = connected("", &fixture("one-holder.json"), 1);
        l.taken("", "t3", 2);
        assert_eq!(l.mode_for("t3"), Mode::Mine);
        l.begin_read("");
        l.finish_read("", Ok((1, found(&fixture("one-holder.json")))));
        assert_eq!(l.mode_for("t3"), Mode::Mine);
        // The core's document started over (wiped, reinstalled): known at 9, the take wrote 2
        // (or found no entry at 2). The read that follows the take decides, whatever its version.
        for (removed_at, follow_up) in [(2, "empty.json"), (1, "none.json")] {
            let mut l = connected("", &fixture("one-holder.json"), 9);
            l.taken("", "t3", removed_at);
            assert_eq!(l.mode_for("t3").word(), "theirs", "not applied over a newer version");
            l.begin_read("");
            l.finish_read("", Ok((removed_at, found(&fixture(follow_up)))));
            assert_eq!(l.mode_for("t3"), Mode::Mine, "the follow-up read is applied");
        }
        // A newer read landed before the take's answer: it stands, and the follow-up decides.
        let mut l = connected("", &fixture("empty.json"), 1);
        l.begin_read("");
        l.finish_read("", Ok((3, found(&fixture("one-holder.json")))));
        l.taken("", "t3", 2);
        assert_eq!(l.mode_for("t3").word(), "theirs");
        // Fresh after a reconnect: the take's version is the new baseline at once.
        let mut l = connected("", &fixture("one-holder.json"), 9);
        l.reconnected(&BTreeSet::from(["".to_owned()]));
        l.taken("", "t3", 2);
        assert_eq!(l.mode_for("t3"), Mode::Mine);
        l.begin_read("");
        l.finish_read("", Ok((1, found(&fixture("one-holder.json")))));
        assert_eq!(l.mode_for("t3"), Mode::Mine, "older than the take: ignored");
    }

    #[test]
    fn slots_are_machine_names() {
        assert_eq!(slot_of("t3"), ("", "t3"));
        assert_eq!(slot_of("mac/t3"), ("mac", "t3"));
        assert!(is_address("t1") && is_address("t1b") && is_address("t9zzzzzz"));
        assert!(!is_address("t0") && !is_address("ta") && !is_address("t1a") && !is_address("t") && !is_address("x/t1") && !is_address("t123456789"));
    }
}
