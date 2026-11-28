//! Shared preferences on this desktop (M08 slice S12; contract decisions 17, conflict_and_offline
//! "Hub unreachable from a desktop", data_model `prefs-applied.json` / `prefs-pending.json`).
//!
//! The Hub holds each allow-listed preference with a rev of its own. This connector:
//! - applies the Hub's values to `<app home>/settings.json` for the keys this person shares from
//!   this computer (`policy.sync.prefs` and the key's topic: `theme`, `fonts`, `terminal`), with
//!   compare-before-write: a key is written only when its value in the file is still the one last
//!   applied (otherwise the person changed it here, and that edit is published instead), only when
//!   it differs, and only its own bytes change (`settings_file`). The desktop reloads the file. A
//!   settings.json kept as a symlink stays one: the link's target is edited. A Hub value that
//!   could not be written (the file missing, unreadable, invalid or changing) is written once it
//!   can: the next change of the file and a retry every 2 s apply the Hub's latest values. The
//!   connector never creates settings.json (the desktop does, with its defaults), and a missing
//!   file is not read as "every shared key reset" (review S12 round 3);
//! - notices edits of those keys in the file (polled every 500 ms by the daemon) and publishes
//!   them with `prefs.local {key, value, base_rev}`, `base_rev` being the rev it last applied;
//!   while the Hub cannot be reached they wait in `prefs-pending.json`, one per key, the latest
//!   wins, and go out when the link is back (the only offline queue in M08). One send per key is
//!   in flight at a time and only its own `prefs.result` ends it;
//! - lists a rev mismatch (the Hub kept another value) as a conflict in status.json
//!   (`conflicts:[{key, local, server, server_rev}]`) and keeps this computer's value until the
//!   person chooses: `prefs resolve --key <k> --use server|local`. It never chooses silently. The
//!   file going back to the very value an apply (or a "Use server" choice) replaced within
//!   [`limits::PREFS_SETTLE_MS`] (the desktop rewriting settings.json from memory before it
//!   reloaded) is listed too, never published as an edit.
//!
//! Device-local keys (zoom, core, font_size, sounds, option_as_alt, terminal_scroll_speed,
//! telemetry, clipboard_write) are never read, written or published. `favorites` is the Hub's own:
//! it is kept in `prefs-applied.json` for the desktop's Shared preferences page, never written to
//! settings.json. A value the Hub sends that the desktop would refuse (`rea_protocol::prefs::
//! check_value`, TM-11) is never written or listed, wherever it comes from (a push, a refusal's
//! `current`, a stored conflict); a value here that the Hub would refuse is not shared and status
//! says so (`prefs_unsupported`). What a push names outside the allow-list (or with a refused
//! value, or without a rev) is dropped when it arrives (TM-09: nothing of it is kept for the
//! session, one audit line per push, one log line per session; review S12 round 2).

use crate::audit::{Audit, Line};
use crate::paths::{self, Home};
use crate::settings_file;
use crate::status::Conflict;
use rea_protocol::limits;
use rea_protocol::prefs as rp;
use rea_protocol::wire_connector::{LocalPolicy, PrefChange, PrefResult, PrefsPush};
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime};

/// A Hub value that could not be written is tried again this often while the link is up.
pub const WRITE_RETRY: Duration = Duration::from_secs(2);

/// `prefs-applied.json`: the rev and value of each key as last applied here (or published from
/// here and accepted). A key never synced counts as rev 0, not set.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Applied {
    #[serde(default)]
    pub revs: BTreeMap<String, u64>,
    #[serde(default)]
    pub values: Map<String, Value>,
}

/// What the Hub answered for a refused edit: its value then.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ConflictInfo {
    pub server: Value,
    pub server_rev: u64,
}

/// One entry of `prefs-pending.json`: this computer's value of a key, against the rev it was
/// changed from. `conflict` is set once the Hub refused it (another value is there now); such an
/// entry is not sent again until the person chooses.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Pending {
    pub key: String,
    pub value: Value,
    pub base_rev: u64,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub conflict: Option<ConflictInfo>,
}

/// Why a resolve did not happen (`prefs resolve`'s error code and message).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ResolveError {
    /// `no_conflict` (nothing to choose any more), `not_applied` (settings.json could not take
    /// the Hub's value: the conflict stays) or `changed` (settings.json no longer holds the value
    /// the conflict listed: nothing was written, the conflict now lists the file's value).
    pub code: &'static str,
    pub message: String,
}

impl std::fmt::Display for ResolveError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.message)
    }
}

/// Which side a conflict's resolution keeps.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Use {
    Server,
    Local,
}

impl Use {
    pub fn parse(s: &str) -> Option<Use> {
        match s {
            "server" => Some(Use::Server),
            "local" => Some(Use::Local),
            _ => None,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            Use::Server => "server",
            Use::Local => "local",
        }
    }
}

/// Whether this computer shares `key` under `policy`: `sync.prefs` and the key's topic.
pub fn shared(policy: &LocalPolicy, key: &str) -> bool {
    let s = &policy.sync;
    s.prefs
        && match rp::topic(key) {
            Some(rp::Topic::Theme) => s.theme,
            Some(rp::Topic::Fonts) => s.fonts,
            Some(rp::Topic::Terminal) => s.terminal,
            None => false,
        }
}

/// The desktop's settings file of this app home.
pub fn settings_path(home: &Home) -> PathBuf {
    home.app_home.join("settings.json")
}

/// A cheap change signature of settings.json (length and modification time), polled by the
/// daemon's file watcher.
pub fn signature(home: &Home) -> Option<(u64, SystemTime)> {
    let m = std::fs::metadata(settings_path(home)).ok()?;
    Some((m.len(), m.modified().ok()?))
}

/// The file a write of `path` replaces: symlinks are followed (relative ones and a dangling last
/// link included), as the desktop's own writer does (`src/persist.rs` `resolve_target`), so a
/// settings.json kept as a link stays one.
pub fn resolve_target(path: &Path) -> std::io::Result<PathBuf> {
    let mut target = path.to_path_buf();
    for _ in 0..40 {
        match std::fs::symlink_metadata(&target) {
            Ok(m) if m.file_type().is_symlink() => {
                let link = std::fs::read_link(&target)?;
                target = target.parent().unwrap_or(Path::new("")).join(link);
            }
            Ok(_) => return Ok(target),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(target),
            Err(e) => return Err(e),
        }
    }
    Err(std::io::Error::other("too many symlinks"))
}

/// Why settings.json cannot be used now (it is then neither read for edits nor written).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Unreadable {
    /// It does not exist. The desktop writes it (with its defaults) when it loads its settings;
    /// until then nothing is recorded or written: a briefly absent file (an editor that renames
    /// the original away before writing, an app home not mounted yet) is not "every shared key
    /// reset", and the connector never creates the desktop's file (review S12 round 3).
    Missing,
    /// Not one JSON object, over [`limits::SETTINGS_FILE_MAX`], or not readable.
    Invalid,
}

impl Unreadable {
    /// status.json's `prefs_error` for a file that cannot be read.
    fn reason(self) -> &'static str {
        match self {
            Unreadable::Missing => MISSING,
            Unreadable::Invalid => "settings.json cannot be read as one JSON object; shared preferences wait until it can",
        }
    }

    /// Why a write did not happen.
    fn write_error(self) -> String {
        match self {
            Unreadable::Missing => MISSING.into(),
            Unreadable::Invalid => "settings.json cannot be read as one JSON object".into(),
        }
    }
}

/// settings.json does not exist (scan and write; status.json `prefs_error`).
pub const MISSING: &str = "settings.json is missing; shared preferences wait until the desktop writes it";

/// The file's text and members, when it can be read as one JSON object.
fn read_settings(path: &Path) -> Result<(String, Map<String, Value>), Unreadable> {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Unreadable::Missing),
        Err(_) => return Err(Unreadable::Invalid),
    };
    if meta.len() > limits::SETTINGS_FILE_MAX {
        return Err(Unreadable::Invalid);
    }
    let text = match std::fs::read_to_string(path) {
        Ok(t) => t,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Err(Unreadable::Missing),
        Err(_) => return Err(Unreadable::Invalid),
    };
    match serde_json::from_str::<Value>(&text) {
        Ok(Value::Object(m)) => Ok((text, m)),
        _ => Err(Unreadable::Invalid),
    }
}

/// The file's bytes now (`None`: it does not exist).
fn bytes_now(path: &Path) -> std::io::Result<Option<Vec<u8>>> {
    match std::fs::read(path) {
        Ok(b) => Ok(Some(b)),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(e),
    }
}

/// The value of `key` in a settings object, as a preference.
fn local_value(m: &Map<String, Value>, key: &str) -> Value {
    rp::normalize(key, m.get(key).unwrap_or(&Value::Null))
}

/// A value this desktop may hold for `key` (a settings key, and a value it accepts).
fn acceptable(key: &str, v: &Value) -> bool {
    rp::is_settings_key(key) && rp::check_value(key, v).is_ok()
}

/// The person's shared preferences on this computer.
#[derive(Debug)]
pub struct Prefs {
    home: Home,
    path: PathBuf,
    pub applied: Applied,
    pending: BTreeMap<String, Pending>,
    /// Sent in this session and not answered yet: the value sent. Only the key's own
    /// `prefs.result` (or the end of the session) ends it, so an answer is never matched to a
    /// later send of the same key.
    inflight: BTreeMap<String, Value>,
    /// The Hub's last push in this session (None until one arrives: nothing is sent before it).
    server: Option<PrefsPush>,
    /// The highest rev of each key heard from the Hub in this session (pushes and answers): a
    /// lower one arriving later is stale and never applied. Allow-listed keys only.
    seen: BTreeMap<String, u64>,
    /// The Hub sent something this desktop does not take in this session (a push naming other
    /// keys, a refusal carrying a refused value): logged once per session, audited every time
    /// (the audit's noisy budget), so a Hub cannot flood connector.log (review S12 round 2).
    hub_junk_logged: bool,
    /// Tests: how many of those log lines were written.
    #[cfg(test)]
    hub_junk_lines: usize,
    /// settings.json cannot be read as one JSON object (scan; reported once per change).
    read_error: Option<String>,
    /// The Hub's values could not be written (reconcile): tried again on the next change of the
    /// file and every [`WRITE_RETRY`].
    write_error: Option<String>,
    write_tried: Option<Instant>,
    /// Shared keys whose value here cannot be shared (the Hub would refuse it).
    unsupported: BTreeSet<String>,
    /// Keys an apply wrote lately: the value it replaced, and when.
    replaced: BTreeMap<String, (Value, Instant)>,
    /// Audit lines (kind, result, key) waiting for the caller ([`Prefs::take_events`]).
    events: Vec<(&'static str, &'static str, String)>,
    /// Tests: runs once the new file is prepared, before the file is read again.
    #[cfg(test)]
    after_prepare: Option<fn(&Path)>,
}

impl Prefs {
    /// Loads `prefs-applied.json` and `prefs-pending.json` (missing or unreadable: empty). Entries
    /// of other keys or with values this desktop refuses are dropped; a stored conflict whose
    /// server value it refuses is no conflict (the edit is sent again).
    pub fn open(home: &Home) -> Prefs {
        let applied = paths::read_json::<Applied>(&home.prefs_applied_json(), 4 * 1024 * 1024).ok().flatten().unwrap_or_default();
        let list = paths::read_json::<Vec<Pending>>(&home.prefs_pending_json(), 4 * 1024 * 1024).ok().flatten().unwrap_or_default();
        let pending = list
            .into_iter()
            .filter(|p| acceptable(&p.key, &p.value))
            .map(|mut p| {
                if p.conflict.as_ref().is_some_and(|c| !acceptable(&p.key, &c.server)) {
                    p.conflict = None;
                }
                (p.key.clone(), p)
            })
            .collect();
        Prefs {
            home: home.clone(),
            path: settings_path(home),
            applied,
            pending,
            inflight: BTreeMap::new(),
            server: None,
            seen: BTreeMap::new(),
            hub_junk_logged: false,
            #[cfg(test)]
            hub_junk_lines: 0,
            read_error: None,
            write_error: None,
            write_tried: None,
            unsupported: BTreeSet::new(),
            replaced: BTreeMap::new(),
            events: Vec::new(),
            #[cfg(test)]
            after_prepare: None,
        }
    }

    fn save(&self) {
        if let Err(e) = paths::write_json(&self.home.prefs_applied_json(), &self.applied) {
            crate::warn!("prefs-applied.json: {e:#}");
        }
        let list: Vec<&Pending> = self.pending.values().collect();
        if let Err(e) = paths::write_json(&self.home.prefs_pending_json(), &list) {
            crate::warn!("prefs-pending.json: {e:#}");
        }
    }

    /// S13: this computer's values of the keys it shares (`sync.prefs` and the key's topic),
    /// normalized, for the Hub's migration review (`prefs.offer`, sent once a session): `null` for
    /// a shared key not set here; a value the Hub would refuse is left out. None when nothing is
    /// shared or settings.json cannot be read (missing or not one JSON object). The Hub keeps it
    /// only while the owner has not reviewed this machine and never applies it.
    pub fn offer(&self, policy: &LocalPolicy) -> Option<Map<String, Value>> {
        let keys: Vec<&str> = rp::PREFS_FROM_SETTINGS.iter().copied().filter(|k| shared(policy, k)).collect();
        if keys.is_empty() {
            return None;
        }
        let target = resolve_target(&self.path).ok()?;
        let (_, m) = read_settings(&target).ok()?;
        Some(
            keys.into_iter()
                .filter_map(|k| {
                    let v = local_value(&m, k);
                    acceptable(k, &v).then(|| (k.to_owned(), v))
                })
                .collect(),
        )
    }

    /// The key's value in settings.json now, normalized (None: the file cannot be read).
    fn file_value(&self, key: &str) -> Option<Value> {
        let target = resolve_target(&self.path).ok()?;
        read_settings(&target).ok().map(|(_, m)| local_value(&m, key))
    }

    fn applied_of(&self, key: &str) -> (u64, Value) {
        (self.applied.revs.get(key).copied().unwrap_or(0), self.applied.values.get(key).cloned().unwrap_or(Value::Null))
    }

    fn set_applied(&mut self, key: &str, rev: u64, value: &Value) {
        self.applied.revs.insert(key.to_owned(), rev);
        self.applied.values.insert(key.to_owned(), rp::normalize(key, value));
    }

    fn heard(&mut self, key: &str, rev: u64) {
        if !rp::is_synced_pref(key) {
            return;
        }
        let s = self.seen.entry(key.to_owned()).or_insert(rev);
        *s = (*s).max(rev);
    }

    /// Something the Hub sent was not taken: one log line per session, one audit line each time.
    fn hub_junk(&mut self, log: impl FnOnce() -> String, detail: String) {
        if !self.hub_junk_logged {
            self.hub_junk_logged = true;
            crate::warn!("{}", log());
            #[cfg(test)]
            {
                self.hub_junk_lines += 1;
            }
        }
        self.events.push(("hub_protocol_error", "ignored", detail));
    }

    fn set_write_error(&mut self, e: Option<String>) {
        if let Some(m) = e.as_deref().filter(|m| self.write_error.as_deref() != Some(*m)) {
            crate::warn!("shared preferences not applied: {m}");
        }
        self.write_error = e;
    }

    /// Pending edits waiting to be sent or answered (conflicts not counted).
    pub fn pending_count(&self) -> u64 {
        self.pending.values().filter(|p| p.conflict.is_none()).count() as u64
    }

    /// status.json's `conflicts`.
    pub fn conflicts(&self) -> Vec<Conflict> {
        self.pending.values().filter_map(|p| p.conflict.as_ref().map(|c| Conflict { key: p.key.clone(), local: p.value.clone(), server: c.server.clone(), server_rev: c.server_rev })).collect()
    }

    /// The pending entry of a key (tests, the CLI).
    pub fn pending(&self, key: &str) -> Option<&Pending> {
        self.pending.get(key)
    }

    /// Why shared preferences wait (status.json `prefs_error`): settings.json cannot be read as
    /// one JSON object, or the Hub's values could not be written into it yet.
    pub fn error(&self) -> Option<String> {
        self.read_error.clone().or_else(|| self.write_error.clone())
    }

    /// Shared keys whose value here is not one the Hub accepts (status.json `prefs_unsupported`):
    /// they stay this computer's own until the value changes.
    pub fn unsupported(&self) -> Vec<String> {
        self.unsupported.iter().cloned().collect()
    }

    /// status.json's `pending_prefs`, `conflicts`, `prefs_error` and `prefs_unsupported`.
    pub fn to_status(&self, st: &mut crate::status::Status) {
        st.pending_prefs = self.pending_count();
        st.conflicts = self.conflicts();
        st.prefs_error = self.error();
        st.prefs_unsupported = self.unsupported();
    }

    /// The audit lines (kind, result, key) since the last call.
    pub fn take_events(&mut self) -> Vec<(&'static str, &'static str, String)> {
        std::mem::take(&mut self.events)
    }

    /// Writes the waiting audit lines (keys only, never values).
    pub fn audit_events(&mut self, audit: &Audit) {
        for (kind, result, key) in self.take_events() {
            audit.write(&Line::new(kind, result).detail(key));
        }
    }

    /// Whether a Hub value that could not be written is due for another try.
    pub fn retry_due(&self) -> bool {
        self.server.is_some() && self.write_error.is_some() && self.write_tried.is_none_or(|t| t.elapsed() >= WRITE_RETRY)
    }

    /// Drops the pending edits and conflicts of keys no longer shared (in memory only). Returns
    /// whether any went. A send in flight stays in flight: its answer still comes.
    pub fn drop_unshared(&mut self, policy: &LocalPolicy) -> bool {
        let before = self.pending.len();
        self.pending.retain(|k, _| shared(policy, k));
        self.unsupported.retain(|k| shared(policy, k));
        self.pending.len() != before
    }

    /// Records edits made in settings.json since the last look: a shared key whose value differs
    /// from the one last applied is pending against that rev (the latest value wins). A value
    /// the Hub would refuse is not shared (an earlier edit of the key waiting to go out is
    /// dropped: the file no longer holds it). A file that is missing or cannot be read records
    /// nothing (status says why). Nothing shared from this computer: the file is not read.
    /// Returns whether anything changed.
    pub fn scan(&mut self, policy: &LocalPolicy) -> bool {
        if !rp::PREFS_FROM_SETTINGS.iter().any(|k| shared(policy, k)) {
            self.read_error = None;
            self.unsupported.clear();
            return false;
        }
        let file = match read_settings(&self.path) {
            Ok((_, file)) => file,
            Err(why) => {
                let e = why.reason();
                if self.read_error.as_deref() != Some(e) {
                    crate::warn!("{e}");
                    self.read_error = Some(e.to_owned());
                }
                return false;
            }
        };
        self.read_error = None;
        let window = Duration::from_millis(limits::PREFS_SETTLE_MS);
        self.replaced.retain(|_, (_, t)| t.elapsed() < window);
        let mut changed = false;
        for key in rp::PREFS_FROM_SETTINGS {
            if !shared(policy, key) {
                self.unsupported.remove(key);
                continue;
            }
            let local = local_value(&file, key);
            if rp::check_value(key, &local).is_err() {
                // Not shareable (the Hub would refuse it): it stays this computer's own, and
                // status says so. What waited for this key is not what the file holds any more.
                if self.unsupported.insert(key.to_owned()) {
                    crate::warn!("{key}: this computer's value is not one the Hub accepts; it is not shared");
                }
                if !self.inflight.contains_key(key) && self.pending.remove(key).is_some() {
                    changed = true;
                }
                continue;
            }
            self.unsupported.remove(key);
            let (rev, applied) = self.applied_of(key);
            match self.pending.get_mut(key) {
                Some(p) => {
                    if let Some(c) = p.conflict.clone().filter(|c| rp::same(key, &local, &c.server)) {
                        // The person made this computer's value the Hub's: nothing to choose any more.
                        self.pending.remove(key);
                        self.set_applied(key, c.server_rev, &c.server);
                        changed = true;
                    } else if !rp::same(key, &p.value, &local) {
                        if rp::same(key, &local, &applied) && p.conflict.is_none() && !self.inflight.contains_key(key) {
                            // Changed back to what was applied: nothing to publish any more.
                            self.pending.remove(key);
                        } else {
                            p.value = local;
                        }
                        changed = true;
                    }
                }
                None => {
                    if !rp::same(key, &local, &applied) {
                        // The file is back to the very value an apply just replaced: most likely the
                        // desktop wrote its settings from memory before it reloaded them. That is
                        // never published as an edit (it would undo the change everywhere): the
                        // person chooses (review S12 round 1).
                        let stale = self.replaced.remove(key).is_some_and(|(old, _)| rp::same(key, &local, &old));
                        let conflict = stale.then(|| ConflictInfo { server: applied.clone(), server_rev: rev });
                        if stale {
                            self.events.push(("prefs_conflict", "listed", key.to_owned()));
                        }
                        self.pending.insert(key.to_owned(), Pending { key: key.to_owned(), value: local, base_rev: rev, conflict });
                        changed = true;
                    }
                }
            }
        }
        if changed {
            self.save();
        }
        changed
    }

    /// The edits to send now (`prefs.local`), marked in flight: shared keys with no conflict and
    /// no answer awaited, once the Hub's preferences of this session are known.
    pub fn to_send(&mut self, policy: &LocalPolicy) -> Vec<PrefChange> {
        if self.server.is_none() || !policy.sync.prefs {
            return Vec::new();
        }
        let mut out = Vec::new();
        for p in self.pending.values() {
            if p.conflict.is_none() && !self.inflight.contains_key(&p.key) && shared(policy, &p.key) && out.len() < limits::PREFS_CHANGES_MAX {
                out.push(PrefChange { key: p.key.clone(), value: p.value.clone(), base_rev: p.base_rev });
            }
        }
        for c in &out {
            self.inflight.insert(c.key.clone(), c.value.clone());
        }
        out
    }

    /// The Hub's preferences (`{t:'prefs'}`, after hello and after every change): applied where
    /// this computer shares the key and has no edit of its own. Returns the keys written to
    /// settings.json.
    ///
    /// Only allow-listed keys with a value this desktop accepts and a rev are kept; anything else
    /// the push names is dropped here, before it reaches the session's memory (`seen`, the stored
    /// push that every later reconcile walks), with one `hub_protocol_error` audit line per push
    /// and one log line per session (TM-09/TM-11; review S12 round 2: a Hub could grow both
    /// without limit and flood connector.log with one warning per key and reconcile).
    pub fn on_push(&mut self, push: PrefsPush, policy: &LocalPolicy) -> Vec<String> {
        let PrefsPush { values, revs } = push;
        let offered = values.keys().chain(revs.keys()).collect::<BTreeSet<_>>().len();
        let mut kept = PrefsPush { values: Map::new(), revs: BTreeMap::new() };
        for (k, v) in values {
            if let Some(&rev) = revs.get(&k)
                && rp::check_value(&k, &v).is_ok()
            {
                kept.revs.insert(k.clone(), rev);
                kept.values.insert(k, v);
            }
        }
        let ignored = offered - kept.values.len();
        if ignored > 0 {
            self.hub_junk(|| format!("the Hub's preferences named {ignored} entries this desktop does not take (not shared, a refused value or no rev); ignored"), format!("prefs {ignored}"));
        }
        for (k, &rev) in &kept.revs {
            self.heard(k, rev);
        }
        self.server = Some(kept);
        self.reconcile(policy)
    }

    /// Applies the last push of this session under `policy` (also after the policy changed, after
    /// settings.json changed and while an earlier write waits for another try).
    pub fn reconcile(&mut self, policy: &LocalPolicy) -> Vec<String> {
        // Edits made here and not noticed yet are found first: they are never overwritten.
        self.scan(policy);
        let Some(push) = self.server.clone() else { return Vec::new() };
        // (key, the Hub's value, the value last applied: the file must still hold it)
        let mut writes: Vec<(String, Value, Option<Value>)> = Vec::new();
        let mut changed = false;
        for (key, value) in &push.values {
            let Some(&rev) = push.revs.get(key) else { continue };
            if self.seen.get(key).is_some_and(|&s| rev < s) {
                // Older than what this session already heard of the key: never applied.
                continue;
            }
            if rp::check_value(key, value).is_err() {
                // Never kept by on_push (which reported it once): a defence only.
                continue;
            }
            if key == rp::PREF_FAVORITES {
                if policy.sync.prefs && self.applied_of(key) != (rev, value.clone()) {
                    self.applied.revs.insert(key.clone(), rev);
                    self.applied.values.insert(key.clone(), value.clone());
                    changed = true;
                }
                continue;
            }
            if !rp::is_settings_key(key) || !shared(policy, key) {
                continue;
            }
            if let Some(p) = self.pending.get_mut(key) {
                if rp::same(key, &p.value, value) {
                    // The Hub holds this computer's value already: nothing to choose or send. A
                    // send still in flight stays so until its own answer comes.
                    self.pending.remove(key);
                    self.set_applied(key, rev, value);
                    changed = true;
                } else if let Some(c) = p.conflict.as_mut()
                    && (c.server_rev != rev || !rp::same(key, &c.server, value))
                {
                    c.server = value.clone();
                    c.server_rev = rev;
                    changed = true;
                }
                continue;
            }
            let (arev, avalue) = self.applied_of(key);
            if arev != rev || !rp::same(key, &avalue, value) {
                writes.push((key.clone(), value.clone(), Some(avalue)));
            }
        }
        let mut written = Vec::new();
        if writes.is_empty() {
            self.set_write_error(None);
        } else {
            self.write_tried = Some(Instant::now());
            match self.write_settings(&writes) {
                Ok((keys, edited_here)) => {
                    let now = Instant::now();
                    for (key, value, expected) in writes.iter().filter(|(k, _, _)| !edited_here.contains(k)) {
                        let rev = push.revs[key];
                        self.set_applied(key, rev, value);
                        if let Some(old) = expected.as_ref().filter(|_| keys.contains(key)) {
                            self.replaced.insert(key.clone(), (old.clone(), now));
                        }
                    }
                    written = keys;
                    changed = true;
                    self.set_write_error(None);
                    if !edited_here.is_empty() {
                        // Edited here between the look and the write: published, never overwritten.
                        self.scan(policy);
                    }
                }
                Err(e) => self.set_write_error(Some(e)),
            }
        }
        if changed {
            self.save();
        }
        written
    }

    /// The Hub's answer to `prefs.local`. Returns the keys now listed as conflicts.
    pub fn on_result(&mut self, results: &[PrefResult]) -> Vec<String> {
        let mut conflicts = Vec::new();
        let mut changed = false;
        let mut refused_keys: BTreeSet<&str> = BTreeSet::new();
        for r in results {
            if !self.inflight.contains_key(&r.key) {
                continue;
            }
            let current = r.current.clone().unwrap_or(Value::Null);
            if !r.ok && !acceptable(&r.key, &current) {
                // TM-11: a Hub value this desktop refuses is never listed (one click would write
                // it). The send stays in flight: not sent again in this session. Reported once
                // per key and message (a message may repeat it many times).
                if refused_keys.insert(&r.key) {
                    let key = r.key.clone();
                    self.hub_junk(|| format!("the Hub answered {key:?} with a value this desktop does not accept; ignored"), format!("prefs.result {}", r.key));
                }
                continue;
            }
            let Some(sent) = self.inflight.remove(&r.key) else { continue };
            self.heard(&r.key, r.rev);
            changed = true;
            let unsupported = self.unsupported.contains(&r.key);
            let Some(p) = self.pending.get_mut(&r.key) else {
                if r.ok {
                    self.set_applied(&r.key, r.rev, &sent);
                }
                continue;
            };
            if r.ok {
                if rp::same(&r.key, &p.value, &sent) {
                    self.pending.remove(&r.key);
                } else {
                    // Edited again while on its way: the newer value goes against the new rev.
                    p.base_rev = r.rev;
                }
                self.set_applied(&r.key, r.rev, &sent);
            } else if rp::same(&r.key, &p.value, &current) {
                self.pending.remove(&r.key);
                self.set_applied(&r.key, r.rev, &current);
            } else if unsupported {
                // The file holds a value that is not shared any more: nothing to choose between.
                self.pending.remove(&r.key);
            } else {
                p.conflict = Some(ConflictInfo { server: current, server_rev: r.rev });
                conflicts.push(r.key.clone());
                self.events.push(("prefs_conflict", "listed", r.key.clone()));
            }
        }
        if changed {
            self.save();
        }
        conflicts
    }

    /// The session ended: nothing is in flight any more (it is sent again next time); the Hub's
    /// values are learned again from its next push.
    pub fn session_ended(&mut self) {
        self.inflight.clear();
        self.server = None;
        self.seen.clear();
        self.hub_junk_logged = false;
        self.write_error = None;
        self.write_tried = None;
    }

    /// The person's choice for a listed conflict. `Server`: the Hub's value is written to
    /// settings.json and applied, while the file still holds the value the conflict lists as
    /// this computer's (compare-before-write): a newer edit made here since the listing was
    /// never shown to the person, so it is listed instead (`changed`) and nothing is written
    /// (review S12 round 3: a listing read while the daemon was stopped can be old). The value
    /// the write replaced counts as the one an apply replaced: the desktop rewriting it from
    /// memory right after is listed, never published (as after a push). `Local`: this
    /// computer's value is published again against the Hub's rev (a newer change on the Hub
    /// becomes a new conflict, never overwritten).
    pub fn resolve(&mut self, key: &str, use_: Use) -> Result<(), ResolveError> {
        let no_conflict = || ResolveError { code: "no_conflict", message: format!("{key:?} has no conflict to resolve") };
        let Some(p) = self.pending.get(key).cloned() else { return Err(no_conflict()) };
        let Some(c) = p.conflict.clone() else { return Err(no_conflict()) };
        match use_ {
            Use::Server => {
                // write_settings refuses a value this desktop does not accept (TM-11).
                let (keys, edited_here) = self.write_settings(&[(key.to_owned(), c.server.clone(), Some(p.value.clone()))]).map_err(|message| ResolveError { code: "not_applied", message })?;
                if edited_here.iter().any(|k| k == key) {
                    // Listed again with what the file holds now (scan would do the same).
                    if let Some(now) = self.file_value(key).filter(|v| rp::check_value(key, v).is_ok())
                        && let Some(e) = self.pending.get_mut(key)
                    {
                        e.value = now;
                    }
                    self.save();
                    return Err(ResolveError { code: "changed", message: format!("settings.json changed since the conflict of {key:?} was listed; look at it again, then choose") });
                }
                if keys.iter().any(|k| k == key) {
                    self.replaced.insert(key.to_owned(), (rp::normalize(key, &p.value), Instant::now()));
                }
                self.pending.remove(key);
                self.set_applied(key, c.server_rev, &c.server);
            }
            Use::Local => {
                if let Some(p) = self.pending.get_mut(key) {
                    p.base_rev = c.server_rev;
                    p.conflict = None;
                }
            }
        }
        self.save();
        Ok(())
    }

    /// Keys no longer shared lose their pending edits and conflicts (nothing is sent for them);
    /// what was applied is kept as the base for when they are shared again.
    pub fn policy_changed(&mut self, policy: &LocalPolicy) -> Vec<String> {
        if self.drop_unshared(policy) {
            self.save();
        }
        self.reconcile(policy)
    }

    /// Writes these values into settings.json (null or the desktop's default removes the key),
    /// changing only keys whose value differs. With an expected value (compare-before-write), a
    /// key is written only while the file still holds that value: one changed meanwhile is an edit
    /// made here and is left alone (returned second). A value this desktop does not accept is
    /// never written (TM-11). The new file is prepared first (written, synced, its permissions
    /// set); the file is then read again and the rename follows at once, or, when the desktop
    /// wrote it meanwhile, the edit is redone (3 attempts). A symlinked settings.json keeps its
    /// link (the target is replaced). A missing settings.json is never created: the desktop
    /// writes it, and the values wait until then (review S12 round 3). Returns the keys written.
    fn write_settings(&mut self, values: &[(String, Value, Option<Value>)]) -> Result<(Vec<String>, Vec<String>), String> {
        if let Some((k, _, _)) = values.iter().find(|(k, v, _)| !acceptable(k, v)) {
            return Err(format!("{k}: not a value this desktop accepts; not written"));
        }
        let target = resolve_target(&self.path).map_err(|e| format!("settings.json: {e}"))?;
        for _ in 0..3 {
            let (text, file) = read_settings(&target).map_err(Unreadable::write_error)?;
            let mut todo: Vec<(&String, &Value)> = Vec::new();
            let mut edited_here = Vec::new();
            for (k, v, expected) in values {
                let local = local_value(&file, k);
                if rp::same(k, &local, v) {
                    continue;
                }
                match expected {
                    Some(e) if !rp::same(k, &local, e) => edited_here.push(k.clone()),
                    _ => todo.push((k, v)),
                }
            }
            if todo.is_empty() {
                return Ok((Vec::new(), edited_here));
            }
            let before = bytes_now(&target).map_err(|e| format!("settings.json: {e}"))?;
            if before.as_deref() != Some(text.as_bytes()) {
                // Changed (or gone) since it was read: read again.
                continue;
            }
            let rendered: Vec<(String, Option<Value>)> = todo.iter().map(|(k, v)| ((*k).clone(), Some(rp::normalize(k, v)).filter(|v| !v.is_null()))).collect();
            let edits: Vec<settings_file::Edit<'_>> = rendered.iter().map(|(k, v)| (k.as_str(), v.as_ref())).collect();
            let new_text = settings_file::edit(&text, &edits)?;
            let tmp = prepare(&target, new_text.as_bytes()).map_err(|e| format!("{e:#}"))?;
            #[cfg(test)]
            if let Some(f) = self.after_prepare {
                f(&target);
            }
            // The desktop may have written the file since it was read: then read it again.
            let now = bytes_now(&target).map_err(|e| format!("settings.json: {e}"));
            if now.as_ref().ok() != Some(&before) {
                let _ = std::fs::remove_file(&tmp);
                now?;
                continue;
            }
            if let Err(e) = std::fs::rename(&tmp, &target) {
                let _ = std::fs::remove_file(&tmp);
                return Err(format!("cannot write {}: {e}", paths::display_path(&target)));
            }
            return Ok((todo.iter().map(|(k, _)| (*k).clone()).collect(), edited_here));
        }
        Err("settings.json kept changing; the shared preferences are applied on the next change".into())
    }

    /// Audits what happened (keys only, never values).
    pub fn audit(audit: &Audit, kind: &str, keys: &[String]) {
        if !keys.is_empty() {
            audit.write(&Line::new(kind, "ok").detail(keys.join(",")));
        }
    }
}

/// The replacement of `target`, ready to be renamed onto it: a temp file beside it holding `bytes`,
/// synced, with the file's permissions (a new file is private).
fn prepare(target: &Path, bytes: &[u8]) -> anyhow::Result<PathBuf> {
    let mode = std::fs::metadata(target).ok().map(|m| m.permissions());
    let dir = target.parent().filter(|d| !d.as_os_str().is_empty()).unwrap_or(Path::new("."));
    let name = target.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
    let tmp = dir.join(format!(".{name}.rea-{}.tmp", paths::random_hex(6)));
    let r = (|| -> std::io::Result<()> {
        use std::io::Write;
        let mut f = paths::create_private(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        if let Some(p) = mode {
            std::fs::set_permissions(&tmp, p)?;
        }
        Ok(())
    })();
    match r {
        Ok(()) => Ok(tmp),
        Err(e) => {
            let _ = std::fs::remove_file(&tmp);
            Err(anyhow::anyhow!("cannot write {}: {e}", paths::display_path(target)))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    fn home(tag: &str) -> Home {
        let h = Home::resolve(Some(&std::env::temp_dir().join(format!("rea-conn-prefs-{tag}-{}", paths::random_hex(4)))));
        h.ensure().unwrap();
        h
    }

    fn policy(prefs: bool, theme: bool, fonts: bool, terminal: bool) -> LocalPolicy {
        let mut p = LocalPolicy::default();
        p.sync.prefs = prefs;
        p.sync.theme = theme;
        p.sync.fonts = fonts;
        p.sync.terminal = terminal;
        p
    }

    fn push(pairs: &[(&str, Value, u64)]) -> PrefsPush {
        PrefsPush { values: pairs.iter().map(|(k, v, _)| ((*k).to_owned(), v.clone())).collect(), revs: pairs.iter().map(|(k, _, r)| ((*k).to_owned(), *r)).collect() }
    }

    fn settings(h: &Home) -> Value {
        serde_json::from_str(&std::fs::read_to_string(settings_path(h)).unwrap()).unwrap()
    }

    const FILE: &str = "{\n  \"zoom\": 1.5,\n  \"x-mod\": {\"a\": [1, 2.50]},\n  \"theme\": \"graphite\",\n  \"font_size\": 13.0\n}\n";

    #[test]
    fn only_opted_in_keys_are_applied_and_unknown_bytes_stay() {
        let h = home("apply");
        std::fs::write(settings_path(&h), FILE).unwrap();
        let mut p = Prefs::open(&h);
        let all = policy(true, true, true, true);
        // A first sync records the file's own shared values as edits against rev 0.
        p.applied.revs.insert("theme".into(), 1);
        p.applied.values.insert("theme".into(), json!("graphite"));
        let pushed = push(&[("theme", json!("ink"), 2), ("font", json!("Mono"), 1), ("zoom", json!(3), 9), ("favorites", json!([]), 4)]);
        // Opted out (prefs off): nothing is written.
        assert!(p.on_push(pushed.clone(), &policy(false, true, true, true)).is_empty());
        assert_eq!(std::fs::read_to_string(settings_path(&h)).unwrap(), FILE);
        // Theme off: fonts only.
        let written = p.on_push(pushed.clone(), &policy(true, false, true, false));
        assert_eq!(written, vec!["font".to_owned()]);
        assert_eq!(settings(&h)["theme"], "graphite");
        // Theme on: applied; the zoom the Hub sent is never written (device-local).
        let written = p.on_push(pushed, &all);
        assert_eq!(written, vec!["theme".to_owned()]);
        let text = std::fs::read_to_string(settings_path(&h)).unwrap();
        assert_eq!(text, "{\n  \"zoom\": 1.5,\n  \"x-mod\": {\"a\": [1, 2.50]},\n  \"theme\": \"ink\",\n  \"font_size\": 13.0,\n  \"font\": \"Mono\"\n}\n");
        assert_eq!((p.applied.revs["theme"], p.applied.revs["font"], p.applied.values.get("favorites")), (2, 1, Some(&json!([]))));
        assert!(!p.applied.revs.contains_key("zoom"));
        // Applied again: compare-before-write, the file is not touched.
        let before = std::fs::metadata(settings_path(&h)).unwrap().modified().unwrap();
        std::thread::sleep(std::time::Duration::from_millis(20));
        assert!(p.reconcile(&all).is_empty());
        assert_eq!(std::fs::metadata(settings_path(&h)).unwrap().modified().unwrap(), before);
        let _ = std::fs::remove_dir_all(&h.app_home);
    }

    #[test]
    fn a_local_edit_is_never_overwritten_and_becomes_a_conflict_when_the_hub_moved() {
        let h = home("conflict");
        std::fs::write(settings_path(&h), "{\n  \"theme\": \"graphite\"\n}\n").unwrap();
        let mut p = Prefs::open(&h);
        let all = policy(true, true, false, false);
        p.on_push(push(&[("theme", json!("graphite"), 3)]), &all);
        assert_eq!(p.applied.revs["theme"], 3);
        // Offline edit here.
        p.session_ended();
        std::fs::write(settings_path(&h), "{\n  \"theme\": \"moss\"\n}\n").unwrap();
        assert!(p.scan(&all));
        assert_eq!(p.pending("theme").map(|x| (x.value.clone(), x.base_rev)), Some((json!("moss"), 3)));
        assert!(p.to_send(&all).is_empty(), "nothing is sent before the Hub's push of the session");
        // Reconnect: the Hub moved on to "ink" meanwhile; the file keeps "moss".
        assert!(p.on_push(push(&[("theme", json!("ink"), 4)]), &all).is_empty());
        assert_eq!(settings(&h)["theme"], "moss");
        let sent = p.to_send(&all);
        assert_eq!(sent, vec![PrefChange { key: "theme".into(), value: json!("moss"), base_rev: 3 }]);
        assert!(p.to_send(&all).is_empty(), "in flight");
        let c = p.on_result(&[PrefResult { key: "theme".into(), ok: false, rev: 4, current: Some(json!("ink")) }]);
        assert_eq!(c, vec!["theme".to_owned()]);
        assert_eq!(p.conflicts(), vec![Conflict { key: "theme".into(), local: json!("moss"), server: json!("ink"), server_rev: 4 }]);
        assert_eq!(p.pending_count(), 0);
        assert!(p.to_send(&all).is_empty(), "a conflict is not sent again by itself");
        // Kept across a restart.
        let mut p = Prefs::open(&h);
        assert_eq!(p.conflicts().len(), 1);
        // Use server: the Hub's value is written and applied.
        p.resolve("theme", Use::Server).unwrap();
        assert_eq!(settings(&h)["theme"], "ink");
        assert!(p.conflicts().is_empty());
        assert_eq!(p.applied.revs["theme"], 4);
        assert!(p.resolve("theme", Use::Server).is_err(), "no conflict any more");
        let _ = std::fs::remove_dir_all(&h.app_home);
    }

    #[test]
    fn use_local_publishes_again_against_the_hubs_rev() {
        let h = home("local");
        std::fs::write(settings_path(&h), "{\"font\": \"Mono\"}").unwrap();
        let mut p = Prefs::open(&h);
        let all = policy(true, false, true, false);
        // A key never synced, set here: an edit against rev 0, refused (the Hub has rev 2).
        p.on_push(push(&[("font", json!("Other"), 2)]), &all);
        assert_eq!(p.pending("font").map(|x| x.base_rev), Some(0));
        assert_eq!(settings(&h)["font"], "Mono", "this computer's value is kept");
        let sent = p.to_send(&all);
        assert_eq!(sent.len(), 1);
        p.on_result(&[PrefResult { key: "font".into(), ok: false, rev: 2, current: Some(json!("Other")) }]);
        assert_eq!(p.conflicts().len(), 1);
        p.resolve("font", Use::Local).unwrap();
        assert_eq!(p.to_send(&all), vec![PrefChange { key: "font".into(), value: json!("Mono"), base_rev: 2 }]);
        p.on_result(&[PrefResult { key: "font".into(), ok: true, rev: 3, current: None }]);
        assert!(p.pending("font").is_none());
        assert_eq!((p.applied.revs["font"], p.applied.values["font"].clone()), (3, json!("Mono")));
        let _ = std::fs::remove_dir_all(&h.app_home);
    }

    #[test]
    fn equal_values_need_no_choice_and_defaults_are_not_edits() {
        let h = home("equal");
        // The desktop writes its defaults out: none of them is an edit.
        std::fs::write(settings_path(&h), "{\"font_ligatures\": false, \"terminal_line_height\": 1.0, \"copy_on_select\": true, \"zoom\": 2}").unwrap();
        let mut p = Prefs::open(&h);
        let all = policy(true, true, true, true);
        assert!(!p.scan(&all));
        // The same value on both sides: applied without a conflict.
        std::fs::write(settings_path(&h), "{\"theme\": \"ink\"}").unwrap();
        p.on_push(push(&[("theme", json!("ink"), 5)]), &all);
        assert!(p.pending("theme").is_none());
        assert_eq!(p.applied.revs["theme"], 5);
        // A refusal whose current value is ours: settled.
        std::fs::write(settings_path(&h), "{\"theme\": \"moss\"}").unwrap();
        p.scan(&all);
        p.to_send(&all);
        p.on_result(&[PrefResult { key: "theme".into(), ok: false, rev: 6, current: Some(json!("moss")) }]);
        assert!(p.conflicts().is_empty() && p.pending("theme").is_none());
        // Device-local keys are never pending.
        std::fs::write(settings_path(&h), "{\"theme\": \"moss\", \"zoom\": 3, \"font_size\": 20}").unwrap();
        assert!(!p.scan(&all));
        // A value the desktop refuses is not published.
        std::fs::write(settings_path(&h), "{\"theme\": \"moss\", \"font_weight\": 1000}").unwrap();
        assert!(!p.scan(&all));
        let _ = std::fs::remove_dir_all(&h.app_home);
    }

    #[test]
    fn editing_the_file_to_the_hubs_value_settles_a_conflict_and_late_edits_are_never_overwritten() {
        let h = home("settle");
        std::fs::write(settings_path(&h), "{\"theme\": \"moss\"}").unwrap();
        let mut p = Prefs::open(&h);
        let all = policy(true, true, false, false);
        p.on_push(push(&[("theme", json!("ink"), 2)]), &all);
        p.to_send(&all);
        p.on_result(&[PrefResult { key: "theme".into(), ok: false, rev: 2, current: Some(json!("ink")) }]);
        assert_eq!(p.conflicts().len(), 1);
        // The person types the Hub's value into the file: the conflict is gone, nothing to send.
        std::fs::write(settings_path(&h), "{\"theme\": \"ink\"}").unwrap();
        assert!(p.scan(&all));
        assert!(p.conflicts().is_empty() && p.pending("theme").is_none());
        assert_eq!(p.applied.revs["theme"], 2);
        // A write whose expected (last applied) value is no longer in the file leaves it alone.
        std::fs::write(settings_path(&h), "{\"theme\": \"paper\"}").unwrap();
        let (written, edited) = p.write_settings(&[("theme".into(), json!("graphite"), Some(json!("ink")))]).unwrap();
        assert!(written.is_empty());
        assert_eq!(edited, vec!["theme".to_owned()]);
        assert_eq!(settings(&h)["theme"], "paper");
        let (written, _) = p.write_settings(&[("theme".into(), json!("graphite"), None)]).unwrap();
        assert_eq!(written, vec!["theme".to_owned()], "a resolve writes whatever the file holds");
        assert_eq!(settings(&h)["theme"], "graphite");
        let _ = std::fs::remove_dir_all(&h.app_home);
    }

    #[test]
    fn opting_out_drops_pending_edits_and_an_unreadable_file_is_never_touched() {
        let h = home("optout");
        std::fs::write(settings_path(&h), "{\"theme\": \"moss\"}").unwrap();
        let mut p = Prefs::open(&h);
        p.scan(&policy(true, true, false, false));
        assert_eq!(p.pending_count(), 1);
        p.policy_changed(&policy(true, false, false, false));
        assert_eq!(p.pending_count(), 0);
        let raw = "{\"theme\": \"moss\", ";
        std::fs::write(settings_path(&h), raw).unwrap();
        let all = policy(true, true, true, true);
        assert!(p.on_push(push(&[("theme", json!("ink"), 1)]), &all).is_empty());
        assert_eq!(std::fs::read_to_string(settings_path(&h)).unwrap(), raw);
        assert!(p.error().is_some());
        // A missing file is never created (review S12 round 3: the desktop writes it); the Hub's
        // value waits and lands once the desktop wrote the file.
        std::fs::remove_file(settings_path(&h)).unwrap();
        assert!(p.on_push(push(&[("theme", json!("ink"), 1)]), &all).is_empty());
        assert!(!settings_path(&h).exists());
        assert_eq!(p.error().as_deref(), Some(MISSING));
        std::fs::write(settings_path(&h), "{\n  \"zoom\": 1.0\n}\n").unwrap();
        assert_eq!(p.reconcile(&all), vec!["theme".to_owned()]);
        assert_eq!(std::fs::read_to_string(settings_path(&h)).unwrap(), "{\n  \"zoom\": 1.0,\n  \"theme\": \"ink\"\n}\n");
        assert!(p.error().is_none());
        let _ = std::fs::remove_dir_all(&h.app_home);
    }

    // ---- review S12 round 1 ------------------------------------------------------------------

    fn send(p: &mut Prefs, all: &LocalPolicy) -> Vec<PrefChange> {
        p.to_send(all)
    }

    fn refusal(key: &str, rev: u64, current: Value) -> PrefResult {
        PrefResult { key: key.into(), ok: false, rev, current: Some(current) }
    }

    /// Finding 1 (TM-11): a refusal whose `current` this desktop would refuse is never listed as
    /// a conflict (one "Use server" would have written it), the edit stays unsent in this session,
    /// and nothing writes such a value, whatever asks (resolve online or offline, a stored file).
    #[test]
    fn a_hub_value_the_desktop_refuses_is_never_listed_or_written() {
        let h = home("tm11");
        std::fs::write(settings_path(&h), "{\"theme\": \"moss\", \"font_weight\": 500}").unwrap();
        let mut p = Prefs::open(&h);
        let all = policy(true, true, true, false);
        p.on_push(push(&[("theme", json!("graphite"), 1), ("font_weight", json!(400), 1)]), &all);
        assert_eq!(send(&mut p, &all).len(), 2);
        for bad in [json!("../../outside"), json!(42), json!("x".repeat(70_000))] {
            let c = p.on_result(&[refusal("theme", 2, bad.clone()), refusal("font_weight", 2, json!("bold"))]);
            assert!(c.is_empty() && p.conflicts().is_empty(), "{bad}: {:?}", p.conflicts());
            assert!(send(&mut p, &all).is_empty(), "the send stays in flight: not sent again in this session");
            assert_eq!(p.take_events().iter().filter(|e| e.0 == "hub_protocol_error").count(), 2);
        }
        assert!(p.resolve("theme", Use::Server).is_err(), "no conflict to resolve");
        assert_eq!(settings(&h)["theme"], "moss");
        // write_settings itself refuses such values (resolve(Server) online and offline goes there).
        for (k, v) in [("theme", json!("../../outside")), ("theme", json!(7)), ("zoom", json!(2)), ("favorites", json!([]))] {
            assert!(p.write_settings(&[(k.into(), v, None)]).is_err(), "{k}");
        }
        assert_eq!(settings(&h), json!({"theme": "moss", "font_weight": 500}));
        // A stored conflict with such a server value (an older build, a hand edit) is no conflict.
        std::fs::write(h.prefs_pending_json(), r#"[{"key":"theme","value":"moss","base_rev":1,"conflict":{"server":"../../outside","server_rev":2}},{"key":"zoom","value":3,"base_rev":0}]"#).unwrap();
        let mut p = Prefs::open(&h);
        assert!(p.conflicts().is_empty());
        assert_eq!((p.pending("theme").map(|x| x.value.clone()), p.pending("zoom").is_some()), (Some(json!("moss")), false));
        assert!(p.resolve("theme", Use::Server).is_err());
        assert_eq!(settings(&h)["theme"], "moss");
        let _ = std::fs::remove_dir_all(&h.app_home);
    }

    /// Finding 2: a settings.json kept as a symlink (a chain, a dangling last link) stays one; the
    /// target changes, after an apply and after "Use server".
    #[cfg(unix)]
    #[test]
    fn a_symlinked_settings_json_keeps_its_links() {
        use std::os::unix::fs::symlink;
        let h = home("symlink");
        let dot = h.app_home.join("dot");
        std::fs::create_dir_all(dot.join("deep")).unwrap();
        std::fs::write(dot.join("deep/settings.json"), "{\n  \"theme\": \"graphite\",\n  \"zoom\": 2\n}\n").unwrap();
        symlink("deep/settings.json", dot.join("link.json")).unwrap();
        symlink("dot/link.json", settings_path(&h)).unwrap();
        let all = policy(true, true, false, false);
        let mut p = Prefs::open(&h);
        p.applied.revs.insert("theme".into(), 1);
        p.applied.values.insert("theme".into(), json!("graphite"));
        assert_eq!(p.on_push(push(&[("theme", json!("ink"), 2)]), &all), vec!["theme".to_owned()]);
        assert!(std::fs::symlink_metadata(settings_path(&h)).unwrap().file_type().is_symlink());
        assert!(std::fs::symlink_metadata(dot.join("link.json")).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(dot.join("deep/settings.json")).unwrap(), "{\n  \"theme\": \"ink\",\n  \"zoom\": 2\n}\n");
        // A conflict resolved with the Hub's value goes through the links as well.
        std::fs::write(settings_path(&h), "{\n  \"theme\": \"moss\",\n  \"zoom\": 2\n}\n").unwrap();
        p.scan(&all);
        assert_eq!(p.to_send(&all).len(), 1);
        p.on_result(&[refusal("theme", 3, json!("paper"))]);
        p.resolve("theme", Use::Server).unwrap();
        assert!(std::fs::symlink_metadata(settings_path(&h)).unwrap().file_type().is_symlink());
        assert_eq!(settings(&h)["theme"], "paper");
        assert_eq!(std::fs::read_dir(dot.join("deep")).unwrap().count(), 1, "no temp file left beside the target");
        // A dangling link: nothing is created (review S12 round 3); once the desktop wrote the
        // file it names (through the link), the value lands there and the link stays.
        let h2 = home("dangling");
        std::fs::create_dir_all(h2.app_home.join("dot")).unwrap();
        symlink("dot/settings.json", settings_path(&h2)).unwrap();
        let mut p = Prefs::open(&h2);
        assert!(p.on_push(push(&[("theme", json!("ink"), 1)]), &all).is_empty());
        assert!(!h2.app_home.join("dot/settings.json").exists() && p.error().as_deref() == Some(MISSING));
        std::fs::write(h2.app_home.join("dot/settings.json"), "{}\n").unwrap();
        assert_eq!(p.reconcile(&all), vec!["theme".to_owned()]);
        assert!(std::fs::symlink_metadata(settings_path(&h2)).unwrap().file_type().is_symlink());
        assert_eq!(std::fs::read_to_string(h2.app_home.join("dot/settings.json")).unwrap(), "{\n  \"theme\": \"ink\"\n}\n");
        let _ = std::fs::remove_dir_all(&h.app_home);
        let _ = std::fs::remove_dir_all(&h2.app_home);
    }

    /// Finding 3: a Hub value that could not be written (the file invalid, then fixed) is written
    /// once the file can be edited, without another push; the error is reported meanwhile.
    #[test]
    fn a_hub_value_that_could_not_be_written_lands_once_the_file_is_fine() {
        let h = home("retry");
        std::fs::write(settings_path(&h), "{\"theme\": \"ink\"}").unwrap();
        let mut p = Prefs::open(&h);
        let all = policy(true, true, false, false);
        p.on_push(push(&[("theme", json!("ink"), 1)]), &all);
        std::fs::write(settings_path(&h), "{\"theme\": \"ink\", ").unwrap();
        assert!(p.on_push(push(&[("theme", json!("paper"), 2)]), &all).is_empty());
        assert!(p.error().is_some());
        assert!(!p.retry_due(), "not before the retry gap");
        std::fs::write(settings_path(&h), "{\"theme\": \"ink\"}").unwrap();
        // The next look at the file (Control::Settings, or the retry tick) applies the push.
        assert_eq!(p.reconcile(&all), vec!["theme".to_owned()]);
        assert_eq!(settings(&h)["theme"], "paper");
        assert!(p.error().is_none() && p.pending_count() == 0);
        // A write that keeps failing is retried after WRITE_RETRY.
        std::fs::write(settings_path(&h), "[1]").unwrap();
        p.on_push(push(&[("theme", json!("moss"), 3)]), &all);
        p.write_tried = Some(Instant::now() - WRITE_RETRY);
        assert!(p.retry_due());
        p.session_ended();
        assert!(!p.retry_due() && p.error().is_some(), "offline: nothing to apply, the file's own error stays");
        let _ = std::fs::remove_dir_all(&h.app_home);
    }

    /// Finding 6: a desktop write that lands while the new file is being prepared (written and
    /// synced) is never replaced by text built from the older file: the file is read again after
    /// the temp file is ready, and the edit redone.
    #[test]
    fn a_desktop_write_during_the_prepare_is_kept() {
        static HITS: std::sync::atomic::AtomicUsize = std::sync::atomic::AtomicUsize::new(0);
        fn desktop_writes(target: &Path) {
            if HITS.fetch_add(1, std::sync::atomic::Ordering::SeqCst) == 0 {
                std::fs::write(target, "{\n  \"theme\": \"graphite\",\n  \"zoom\": 1.75\n}\n").unwrap();
            }
        }
        let h = home("prepare");
        std::fs::write(settings_path(&h), "{\n  \"theme\": \"graphite\",\n  \"zoom\": 1.5\n}\n").unwrap();
        let mut p = Prefs::open(&h);
        p.after_prepare = Some(desktop_writes);
        let (written, _) = p.write_settings(&[("theme".into(), json!("ink"), Some(json!("graphite")))]).unwrap();
        assert_eq!(written, vec!["theme".to_owned()]);
        assert_eq!(std::fs::read_to_string(settings_path(&h)).unwrap(), "{\n  \"theme\": \"ink\",\n  \"zoom\": 1.75\n}\n", "the desktop's zoom stays");
        assert_eq!(HITS.load(std::sync::atomic::Ordering::SeqCst), 2, "prepared twice");
        assert_eq!(std::fs::read_dir(&h.app_home).unwrap().filter_map(|e| e.ok()).filter(|e| e.file_name().to_string_lossy().ends_with(".tmp")).count(), 0);
        let _ = std::fs::remove_dir_all(&h.app_home);
    }

    /// Finding 7 (defence in depth): within a session, a push older than what was already heard
    /// of a key (an answer or an earlier push) is never applied.
    #[test]
    fn an_older_rev_arriving_later_is_never_applied() {
        let h = home("order");
        std::fs::write(settings_path(&h), "{\"theme\": \"ink\"}").unwrap();
        let mut p = Prefs::open(&h);
        let all = policy(true, true, false, false);
        p.on_push(push(&[("theme", json!("ink"), 3)]), &all);
        std::fs::write(settings_path(&h), "{\"theme\": \"moss\"}").unwrap();
        p.scan(&all);
        p.to_send(&all);
        p.on_result(&[PrefResult { key: "theme".into(), ok: true, rev: 4, current: None }]);
        assert!(p.on_push(push(&[("theme", json!("ink"), 3)]), &all).is_empty(), "rev 3 after rev 4");
        assert_eq!(settings(&h)["theme"], "moss");
        assert!(p.on_push(push(&[("theme", json!("paper"), 5)]), &all) == vec!["theme".to_owned()]);
        assert!(p.on_push(push(&[("theme", json!("ink"), 4)]), &all).is_empty(), "rev 4 after rev 5");
        assert_eq!((settings(&h)["theme"].clone(), p.applied.revs["theme"]), (json!("paper"), 5));
        // A new session learns again (a restored Hub may count from lower revs).
        p.session_ended();
        assert_eq!(p.on_push(push(&[("theme", json!("ink"), 2)]), &all), vec!["theme".to_owned()]);
        let _ = std::fs::remove_dir_all(&h.app_home);
    }

    /// Finding 8: the push that settles an edit does not end its send; the edit made meanwhile
    /// waits for the first answer and is then answered on its own (a refusal is listed).
    #[test]
    fn an_answer_is_never_matched_to_a_later_send() {
        let h = home("inflight");
        std::fs::write(settings_path(&h), "{\"theme\": \"graphite\"}").unwrap();
        let mut p = Prefs::open(&h);
        let all = policy(true, true, false, false);
        p.on_push(push(&[("theme", json!("graphite"), 1)]), &all);
        std::fs::write(settings_path(&h), "{\"theme\": \"moss\"}").unwrap();
        p.scan(&all);
        assert_eq!(send(&mut p, &all).len(), 1);
        // The Hub's push of the new value comes before its answer.
        p.on_push(push(&[("theme", json!("moss"), 2)]), &all);
        assert!(p.pending("theme").is_none());
        // Edited again between the two frames: it waits for the first answer.
        std::fs::write(settings_path(&h), "{\"theme\": \"paper\"}").unwrap();
        p.scan(&all);
        assert!(send(&mut p, &all).is_empty(), "the first send is still in flight");
        p.on_result(&[PrefResult { key: "theme".into(), ok: true, rev: 2, current: None }]);
        assert_eq!(send(&mut p, &all), vec![PrefChange { key: "theme".into(), value: json!("paper"), base_rev: 2 }]);
        // Its own answer: another writer moved the key; listed, never lost.
        assert_eq!(p.on_result(&[refusal("theme", 3, json!("ink"))]), vec!["theme".to_owned()]);
        assert_eq!(p.conflicts(), vec![Conflict { key: "theme".into(), local: json!("paper"), server: json!("ink"), server_rev: 3 }]);
        p.on_push(push(&[("theme", json!("ink"), 3)]), &all);
        assert_eq!(settings(&h)["theme"], "paper", "the other writer's push never overwrites the edit");
        let _ = std::fs::remove_dir_all(&h.app_home);
    }

    /// Finding 9: the file going back to the value an apply replaced within PREFS_SETTLE_MS (the
    /// desktop wrote its settings from memory) is listed, never published as an edit; later it
    /// is an ordinary edit.
    #[test]
    fn the_desktops_stale_rewrite_after_an_apply_is_listed_not_published() {
        let h = home("stale");
        std::fs::write(settings_path(&h), "{\"theme\": \"graphite\"}").unwrap();
        let mut p = Prefs::open(&h);
        let all = policy(true, true, false, false);
        p.on_push(push(&[("theme", json!("graphite"), 1)]), &all);
        assert_eq!(p.on_push(push(&[("theme", json!("ink"), 2)]), &all), vec!["theme".to_owned()]);
        std::fs::write(settings_path(&h), "{\"theme\": \"graphite\"}").unwrap();
        assert!(p.scan(&all));
        assert_eq!(p.conflicts(), vec![Conflict { key: "theme".into(), local: json!("graphite"), server: json!("ink"), server_rev: 2 }]);
        assert!(send(&mut p, &all).is_empty(), "never published by itself");
        assert_eq!(p.take_events(), vec![("prefs_conflict", "listed", "theme".to_owned())]);
        p.resolve("theme", Use::Server).unwrap();
        assert_eq!(settings(&h)["theme"], "ink");
        // Outside the window it is an ordinary edit.
        assert_eq!(p.on_push(push(&[("theme", json!("paper"), 3)]), &all), vec!["theme".to_owned()]);
        for v in p.replaced.values_mut() {
            v.1 -= Duration::from_millis(limits::PREFS_SETTLE_MS + 10);
        }
        std::fs::write(settings_path(&h), "{\"theme\": \"ink\"}").unwrap();
        p.scan(&all);
        assert!(p.conflicts().is_empty());
        assert_eq!(send(&mut p, &all), vec![PrefChange { key: "theme".into(), value: json!("ink"), base_rev: 3 }]);
        let _ = std::fs::remove_dir_all(&h.app_home);
    }

    /// Findings 10-12: a value here the Hub would refuse is not shared and is reported; an older
    /// edit of the key waiting to go out is dropped (the file no longer holds it), a conflict too
    /// (review round 2: the conflict case is exercised, so "Use this computer" can never publish
    /// the stale value).
    #[test]
    fn an_unshareable_local_value_drops_the_stale_edit_and_is_reported() {
        let h = home("unsupported");
        std::fs::write(settings_path(&h), "{\"theme\": \"moss\"}").unwrap();
        let mut p = Prefs::open(&h);
        let all = policy(true, true, true, false);
        // A conflict first: "moss" here, the Hub refused it (it holds "paper" at rev 2).
        p.on_push(push(&[("theme", json!("graphite"), 1)]), &all);
        assert_eq!(send(&mut p, &all).len(), 1);
        p.on_result(&[refusal("theme", 2, json!("paper"))]);
        assert_eq!(p.conflicts().len(), 1);
        // The person writes a theme the Hub would refuse: the conflict goes with the stale value.
        std::fs::write(settings_path(&h), "{\"theme\": \"a/b\"}").unwrap();
        assert!(p.scan(&all));
        assert!(p.conflicts().is_empty() && p.pending("theme").is_none(), "{:?}", p.conflicts());
        assert_eq!(p.resolve("theme", Use::Local).map_err(|e| e.code), Err("no_conflict"), "nothing stale to publish");
        assert!(send(&mut p, &all).is_empty());
        assert_eq!(p.unsupported(), vec!["theme".to_owned()]);
        let stored: Value = serde_json::from_str(&std::fs::read_to_string(h.prefs_pending_json()).unwrap()).unwrap();
        assert_eq!(stored, json!([]), "dropped from prefs-pending.json too");
        p.session_ended();
        // A plain pending edit goes the same way.
        std::fs::write(settings_path(&h), "{\"theme\": \"ink\"}").unwrap();
        p.scan(&all);
        assert_eq!(p.pending("theme").map(|x| x.value.clone()), Some(json!("ink")));
        // A theme name no file system accepts (or a weight out of range): not shared.
        std::fs::write(settings_path(&h), "{\"theme\": \"a/b\", \"font_weight\": 5000}").unwrap();
        assert!(p.scan(&all));
        assert!(p.pending("theme").is_none(), "'ink' is no longer this computer's value: never sent");
        assert_eq!(p.unsupported(), vec!["font_weight".to_owned(), "theme".to_owned()]);
        p.on_push(push(&[("theme", json!("paper"), 1)]), &all);
        assert!(send(&mut p, &all).is_empty());
        assert_eq!(settings(&h)["theme"], "a/b", "the person's own value stays");
        // Back to a shareable value: published, the report clears.
        std::fs::write(settings_path(&h), "{\"theme\": \"Rosé Pine\"}").unwrap();
        p.scan(&all);
        assert!(p.unsupported().is_empty());
        assert_eq!(send(&mut p, &all).len(), 1);
        // A key no longer shared: its report goes, and drop_unshared clears its edits in memory.
        std::fs::write(settings_path(&h), "{\"theme\": \"Rosé Pine\", \"font_weight\": 5000}").unwrap();
        p.scan(&all);
        assert_eq!(p.unsupported(), vec!["font_weight".to_owned()]);
        assert!(p.drop_unshared(&policy(true, false, false, false)));
        assert!(p.pending("theme").is_none() && p.unsupported().is_empty());
        let _ = std::fs::remove_dir_all(&h.app_home);
    }

    // ---- review S12 round 2 ------------------------------------------------------------------

    /// Finding 1 (TM-09/TM-11): a push naming keys outside the allow-list, values this desktop
    /// refuses or keys without a rev keeps nothing of them: the session's memory (`seen`, the
    /// stored push every reconcile walks) holds allow-listed keys only, each push is audited once
    /// (not once per key), connector.log gets one line per session, and later reconciles report
    /// nothing again.
    #[test]
    fn a_push_of_unknown_keys_or_refused_values_keeps_nothing_of_them() {
        let h = home("junk");
        std::fs::write(settings_path(&h), "{\"theme\": \"ink\"}").unwrap();
        let mut p = Prefs::open(&h);
        let all = policy(true, true, true, true);
        let junk = |i: usize| {
            let mut pairs: Vec<(String, Value, u64)> = (0..2_000).map(|n| (format!("junk{i}-{n}"), json!(n), 1)).collect();
            pairs.extend([("zoom".to_owned(), json!(2), 1), ("theme".to_owned(), json!("../../outside"), 3), ("font".to_owned(), json!("Mono"), 1)]);
            let mut push = PrefsPush { values: pairs.iter().map(|(k, v, _)| (k.clone(), v.clone())).collect(), revs: pairs.iter().map(|(k, _, r)| (k.clone(), *r)).collect() };
            push.values.insert("ui_font".into(), json!("Geist"));
            push.revs.insert("font_weight".into(), 7);
            push
        };
        assert_eq!(p.on_push(junk(0), &all), vec!["font".to_owned()], "the one acceptable key is applied");
        assert_eq!(settings(&h), json!({"theme": "ink", "font": "Mono"}));
        let kept = |p: &Prefs| (p.seen.keys().cloned().collect::<Vec<_>>(), p.server.as_ref().map(|s| (s.values.keys().cloned().collect::<Vec<_>>(), s.revs.keys().cloned().collect::<Vec<_>>())));
        assert_eq!(kept(&p), (vec!["font".to_owned()], Some((vec!["font".to_owned()], vec!["font".to_owned()]))));
        assert_eq!(p.take_events(), vec![("hub_protocol_error", "ignored", "prefs 2004".to_owned())], "one line per push, not per key");
        for i in 1..50 {
            p.on_push(junk(i), &all);
        }
        for _ in 0..20 {
            p.reconcile(&all);
        }
        assert_eq!(kept(&p).0, vec!["font".to_owned()], "nothing grows");
        assert_eq!(p.take_events().len(), 49, "one per push; reconciles add none");
        assert_eq!(p.hub_junk_lines, 1, "connector.log: one line per session");
        // A refusal carrying a refused value, repeated within one answer: one line for the key.
        std::fs::write(settings_path(&h), "{\"theme\": \"moss\", \"font\": \"Mono\"}").unwrap();
        p.scan(&all);
        assert_eq!(send(&mut p, &all).len(), 1);
        let many: Vec<PrefResult> = (0..500).map(|_| refusal("theme", 9, json!("../x"))).collect();
        p.on_result(&many);
        assert_eq!(p.take_events(), vec![("hub_protocol_error", "ignored", "prefs.result theme".to_owned())]);
        assert_eq!(p.hub_junk_lines, 1);
        // A new session logs again (once).
        p.session_ended();
        assert!(p.seen.is_empty());
        p.on_push(junk(99), &all);
        assert_eq!(p.hub_junk_lines, 2);
        let _ = std::fs::remove_dir_all(&h.app_home);
    }

    /// Finding 3: a resolve that cannot be applied says why (`not_applied` with the reason; the
    /// conflict stays), and one with nothing to choose says `no_conflict`.
    #[test]
    fn a_resolve_that_cannot_be_applied_says_why() {
        let h = home("resolveerr");
        std::fs::write(settings_path(&h), "{\"theme\": \"moss\"}").unwrap();
        let mut p = Prefs::open(&h);
        let all = policy(true, true, false, false);
        p.on_push(push(&[("theme", json!("graphite"), 1)]), &all);
        assert_eq!(send(&mut p, &all).len(), 1);
        p.on_result(&[refusal("theme", 2, json!("ink"))]);
        std::fs::write(settings_path(&h), "{\"theme\": \"moss\",").unwrap();
        let e = p.resolve("theme", Use::Server).unwrap_err();
        assert_eq!(e.code, "not_applied");
        assert!(e.message.contains("settings.json"), "{e}");
        assert_eq!(p.conflicts().len(), 1, "the conflict stays");
        assert_eq!(p.resolve("font", Use::Server).unwrap_err().code, "no_conflict");
        let _ = std::fs::remove_dir_all(&h.app_home);
    }

    // ---- review S12 round 3 ------------------------------------------------------------------

    /// A conflict listed with "moss" here and "ink" on the Hub (rev 2), the Hub having been at
    /// "graphite" rev 1 before.
    fn listed_conflict(tag: &str) -> (Home, Prefs, LocalPolicy) {
        let h = home(tag);
        std::fs::write(settings_path(&h), "{\n  \"theme\": \"graphite\",\n  \"zoom\": 1.5\n}\n").unwrap();
        let mut p = Prefs::open(&h);
        let all = policy(true, true, false, false);
        p.on_push(push(&[("theme", json!("graphite"), 1)]), &all);
        std::fs::write(settings_path(&h), "{\n  \"theme\": \"moss\",\n  \"zoom\": 1.5\n}\n").unwrap();
        p.scan(&all);
        assert_eq!(send(&mut p, &all).len(), 1);
        p.on_result(&[refusal("theme", 2, json!("ink"))]);
        assert_eq!(p.conflicts(), vec![Conflict { key: "theme".into(), local: json!("moss"), server: json!("ink"), server_rev: 2 }]);
        p.take_events();
        (h, p, all)
    }

    /// Finding 1: "Use server" counts as an apply for the desktop's stale rewrite. The desktop
    /// writing its in-memory settings (the zoom keys) before it reloaded puts "moss" back; that
    /// is listed again (the person rejected "moss" a moment ago), never published at the rev
    /// just applied, where the Hub would take it and send it to every sharing desktop.
    #[test]
    fn the_desktops_stale_rewrite_after_use_server_is_listed_not_published() {
        let (h, mut p, all) = listed_conflict("r3stale");
        p.resolve("theme", Use::Server).unwrap();
        assert_eq!(settings(&h)["theme"], "ink");
        assert_eq!((p.applied.revs["theme"], p.pending("theme").is_none()), (2, true));
        // The desktop's zoom key: its whole Person from memory, the old theme included.
        std::fs::write(settings_path(&h), "{\n  \"theme\": \"moss\",\n  \"zoom\": 1.75\n}\n").unwrap();
        assert!(p.scan(&all));
        assert!(send(&mut p, &all).is_empty(), "never published by itself");
        assert_eq!(p.conflicts(), vec![Conflict { key: "theme".into(), local: json!("moss"), server: json!("ink"), server_rev: 2 }]);
        assert_eq!(p.take_events(), vec![("prefs_conflict", "listed", "theme".to_owned())]);
        // A "Use server" that wrote nothing (the file held the Hub's value already) leaves no
        // window: a later edit back is the person's own.
        let (h2, mut q, all2) = listed_conflict("r3same");
        std::fs::write(settings_path(&h2), "{\n  \"theme\": \"ink\",\n  \"zoom\": 1.5\n}\n").unwrap();
        q.resolve("theme", Use::Server).unwrap();
        assert!(q.replaced.is_empty());
        std::fs::write(settings_path(&h2), "{\n  \"theme\": \"moss\",\n  \"zoom\": 1.5\n}\n").unwrap();
        q.scan(&all2);
        assert_eq!(send(&mut q, &all2), vec![PrefChange { key: "theme".into(), value: json!("moss"), base_rev: 2 }]);
        let _ = std::fs::remove_dir_all(&h.app_home);
        let _ = std::fs::remove_dir_all(&h2.app_home);
    }

    /// Finding 6: a listing read while nothing scanned the file (the daemon stopped: `prefs status`
    /// and status.json keep the last list) can be older than the file. "Use server" then writes
    /// nothing over an edit the person never saw: `changed`, the conflict stays and now lists the
    /// file's value; chosen again on that listing, it applies.
    #[test]
    fn use_server_on_an_old_listing_never_overwrites_a_newer_edit() {
        let (h, mut p, all) = listed_conflict("r3listing");
        let newer = "{\n  \"theme\": \"paper\",\n  \"zoom\": 1.5\n}\n";
        std::fs::write(settings_path(&h), newer).unwrap();
        let e = p.resolve("theme", Use::Server).unwrap_err();
        assert_eq!(e.code, "changed", "{e}");
        assert_eq!(std::fs::read_to_string(settings_path(&h)).unwrap(), newer, "nothing written");
        assert_eq!(p.conflicts(), vec![Conflict { key: "theme".into(), local: json!("paper"), server: json!("ink"), server_rev: 2 }]);
        // Stored so: the CLI's offline path and a restarted daemon list the same.
        assert_eq!(Prefs::open(&h).conflicts(), p.conflicts());
        assert!(send(&mut p, &all).is_empty());
        p.resolve("theme", Use::Server).unwrap();
        assert_eq!(settings(&h)["theme"], "ink");
        assert!(p.conflicts().is_empty());
        // "Use this computer" is unaffected: the next scan publishes what the file holds.
        let (h2, mut q, all2) = listed_conflict("r3local");
        std::fs::write(settings_path(&h2), newer).unwrap();
        q.resolve("theme", Use::Local).unwrap();
        q.scan(&all2);
        assert_eq!(send(&mut q, &all2), vec![PrefChange { key: "theme".into(), value: json!("paper"), base_rev: 2 }]);
        let _ = std::fs::remove_dir_all(&h.app_home);
        let _ = std::fs::remove_dir_all(&h2.app_home);
    }

    /// Finding 3: settings.json briefly absent (an editor that renames the original away before
    /// writing) is not "every shared key reset": nothing is recorded or published, status says
    /// why, and the file coming back with its values changes nothing. With nothing shared the
    /// file is not looked at.
    /// S13: the offer names the shared keys only (`null` where not set here), normalized, and
    /// leaves out a value the Hub would refuse; nothing when nothing is shared or the file is
    /// missing.
    #[test]
    fn the_offer_names_only_shared_keys_with_values_the_hub_takes() {
        let h = home("offer");
        let p = Prefs::open(&h);
        assert_eq!(p.offer(&policy(true, true, false, false)), None, "no settings.json: no offer");
        std::fs::write(settings_path(&h), r#"{"theme":"bad/name","appearance":"dark","font":"Mono","terminal_line_height":1.0,"zoom":2}"#).unwrap();
        let theme = p.offer(&policy(true, true, false, false)).unwrap();
        assert_eq!(Value::Object(theme), json!({"appearance": "dark", "colors": null}), "theme refused (a path), fonts not shared, zoom never");
        let all = p.offer(&policy(true, true, true, true)).unwrap();
        assert_eq!((all.get("font"), all.get("terminal_line_height"), all.len()), (Some(&json!("Mono")), Some(&Value::Null), 12), "the default is not set");
        assert_eq!(p.offer(&policy(false, true, true, true)), None, "sync.prefs off: nothing is offered");
    }

    #[test]
    fn a_missing_settings_json_publishes_nothing() {
        let h = home("r3missing");
        let file = "{\n  \"theme\": \"ink\",\n  \"font\": \"Mono\",\n  \"font_weight\": 600\n}\n";
        std::fs::write(settings_path(&h), file).unwrap();
        let mut p = Prefs::open(&h);
        let all = policy(true, true, true, false);
        p.on_push(push(&[("theme", json!("ink"), 3), ("font", json!("Mono"), 2), ("font_weight", json!(600), 1)]), &all);
        assert_eq!((p.pending_count(), p.error()), (0, None));
        std::fs::remove_file(settings_path(&h)).unwrap();
        assert!(!p.scan(&all));
        assert!(p.reconcile(&all).is_empty());
        assert_eq!((p.pending_count(), p.conflicts().len(), p.error().as_deref()), (0, 0, Some(MISSING)));
        assert!(send(&mut p, &all).is_empty(), "no nulls go out");
        assert!(!settings_path(&h).exists(), "never created");
        let stored: Value = serde_json::from_str(&std::fs::read_to_string(h.prefs_pending_json()).unwrap_or_else(|_| "[]".into())).unwrap();
        assert_eq!(stored, json!([]), "nothing waits offline either");
        // Back with its values: nothing to publish, the reason clears.
        std::fs::write(settings_path(&h), file).unwrap();
        assert!(!p.scan(&all));
        assert_eq!((p.pending_count(), p.error()), (0, None));
        assert!(send(&mut p, &all).is_empty());
        // Back with the desktop's defaults (the person reset them): that is an edit, published.
        std::fs::remove_file(settings_path(&h)).unwrap();
        p.scan(&all);
        std::fs::write(settings_path(&h), "{\n  \"zoom\": 1.0,\n  \"font_ligatures\": false\n}\n").unwrap();
        assert!(p.scan(&all));
        let mut sent: Vec<(String, Value)> = send(&mut p, &all).into_iter().map(|c| (c.key, c.value)).collect();
        sent.sort_by(|a, b| a.0.cmp(&b.0));
        assert_eq!(sent, vec![("font".to_owned(), Value::Null), ("font_weight".to_owned(), Value::Null), ("theme".to_owned(), Value::Null)]);
        // Nothing shared: a missing file is no reason to wait.
        std::fs::remove_file(settings_path(&h)).unwrap();
        p.scan(&policy(false, true, true, true));
        assert_eq!(p.error(), None);
        let _ = std::fs::remove_dir_all(&h.app_home);
    }
}
