//! Files inside the local policy's roots (M08 slice S14; contract connector_protocol `files.*`,
//! docs/ECOSYSTEM-SECURITY.md TM-19).
//!
//! Every op names a root by its id (`policy.roots`) and a path relative to it, which the gate has
//! already checked lexically ([`rea_protocol::paths::check_path`]: no `..`, no absolute or UNC
//! path, no `:` stream, no device name, no control character). Here the path is resolved natively
//! against the canonical root, never through a shell:
//!
//! - **Linux** ([`linux`]): the root is opened once per op and every path is resolved from that
//!   descriptor with `openat2(RESOLVE_BENEATH | RESOLVE_NO_MAGICLINKS)`: the kernel refuses any
//!   step (a symlink in a parent or at the end, absolute or with `..`) that would leave the root,
//!   atomically, so a folder swapped for a link while an op runs cannot carry it outside (the
//!   "directory swapped mid-race" case). Writes act on `(parent descriptor, name)` with the `*at`
//!   calls: `O_CREAT|O_EXCL|O_NOFOLLOW`, `mkdirat`, `renameat2(RENAME_NOREPLACE)` (never
//!   overwrites), and a final symlink is refused for every write. Without openat2 (Linux before
//!   5.6, or a sandbox that forbids it) each component is opened with `O_NOFOLLOW`: every link is
//!   refused, which is stricter.
//! - **Windows** ([`windows`]): canonicalize-then-prefix (case-insensitive), the folder a write
//!   acts in pinned (opened without following a reparse point and without `FILE_SHARE_DELETE`)
//!   and checked on its handle's final path, what a write creates checked inside on its own
//!   handle (else deleted again), reads checked again on the opened handle's final path, a final
//!   reparse point (symlink or junction) refused for writes, `MoveFileExW` without
//!   `MOVEFILE_REPLACE_EXISTING`, the Recycle Bin. Its junction, stream, device-name and `\\?\`
//!   tests run on the Windows runner (S17).
//!
//! **Files never writes into, makes, copies or moves a git directory** (TM-19; S14 review rounds 1
//! to 3): git trusts what a git directory holds, so a planted config (a filter driver,
//! `core.fsmonitor`, an include) or a `.git` file naming another repository would run a program,
//! or reach outside the roots, at the next git command (the Hub's, the desktop's own panels', the
//! person's prompt). So:
//! - no write names `.git` ([`rea_protocol::paths::check_write_path`]: any case or spelling, for
//!   mkdir, create, rename and move with their `to`, duplicate, trash and uploads), and none
//!   creates or renames an entry named `HEAD` or `commondir`;
//! - the folder a write acts in is reached from the root without following any link (an in-root
//!   `g -> .git` cannot carry a write into `.git`), and neither it nor any folder above it up to
//!   the root, nor above the root, may be a git directory (it holds `HEAD` or `commondir`: the
//!   person's `.bare`, `proj.git` or worktree folders): checked on each folder's descriptor at
//!   write time on Linux ([`linux::Root::wdir`]), on the pinned folder's final path on Windows;
//! - a duplicate never copies a folder that is or holds a git directory (checked on the source,
//!   on every folder `measure` visits and again on every folder the copy reads), and every copy
//!   is built under a reserved hidden name (`.<name>.rea-dup-<id>`, which no client can name)
//!   and renamed to its copy name only once complete; a failed copy is removed (S14 review round
//!   3: a copy of the person's `.bare` built in the open let a client rename its own `config` or
//!   a `commondir` into it before `HEAD` was copied);
//! - a rename, move or trash never takes a git directory (a folder holding `HEAD` or
//!   `commondir`), one of the policy's shared or start folders, or a folder that holds one (a
//!   nested shared folder git was checked in stays where it was);
//! - names holding `.rea-upload-` (uploads' temporary files) or `.rea-dup-` (copies under way)
//!   are reserved.
//!
//! Together these keep "a folder holding `HEAD`" a folder the person (or their git) made, which is
//! what [`crate::git::check_repo`] relies on. Reads may name `.git` and `HEAD`. The person's own
//! configured programs (hooks, filter and diff drivers, includes) still run as configured: see
//! open item 27 (h).
//!
//! **The app's own folder is never read or written, and git's own settings never written** (S14
//! review round 3, TM-11): whatever the shared folders hold, no op reads or writes inside the app
//! home (`connector/policy.json` is the person's local consent, `device.key` the opt-in file key
//! store, and the desktop's mods, frame, programs and settings live there) and no op writes
//! `~/.gitconfig` or git's `~/.config/git` (`$XDG_CONFIG_HOME/git`), which the connector's own git
//! reads ([`Private`]). A shared home folder still lets a client with Files write the person's
//! other dotfiles (`.bashrc`, `.profile`, autostart entries) that run programs at the next login:
//! `policy set roots` warns about it (docs/ECOSYSTEM-SECURITY.md TM-19).
//!
//! Deletion goes to the OS trash (the freedesktop.org trash on Linux, the Recycle Bin on Windows),
//! never a permanent delete. Preview is 1 MiB or less (and its reply stays under the 1 MiB
//! message limit), uploads 25 MiB or less and downloads 100 MiB or less, both in 256 KiB chunks.
//! Every step of an upload checks the live policy: a shared folder no longer shared (or moved, or
//! the upload's folder moved out of it) drops the upload and its temporary file (`not_found`).
//! A refused path gets the same answer whether it exists or not.

use rea_protocol::wire_connector::{ErrorBody, ErrorCode, FilesParams, LocalPolicy};
use rea_protocol::{ids, limits};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as sys;
/// Tests: ops on this thread resolve with the fallback walk (as without openat2), or rename with
/// the link-then-unlink fallback (as without `RENAME_NOREPLACE`).
#[cfg(target_os = "linux")]
#[doc(hidden)]
pub use linux::{after_measure_on_this_thread, force_fallback_walk_on_this_thread, force_rename_fallback_on_this_thread};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as sys;

/// Entries one `files.list` answers at most (then `truncated`); the reply also stays under
/// [`REPLY_BUDGET`].
pub const LIST_MAX: usize = 5_000;
/// Entries read from one folder before sorting (a folder with more is answered `truncated`).
pub const LIST_READ_MAX: usize = 50_000;
/// A reply's JSON stays under this (the link's text limit is 1 MiB with the envelope).
pub const REPLY_BUDGET: usize = 900 * 1024;
/// A duplicated folder: entries and bytes at most, and its depth.
pub const DUP_MAX_ENTRIES: u64 = 10_000;
pub const DUP_MAX_BYTES: u64 = 1024 * 1024 * 1024;
pub const DUP_MAX_DEPTH: usize = 64;
/// Uploads at once, and how long an unfinished one waits for its next chunk.
pub const TRANSFERS_MAX: usize = 8;
pub const TRANSFER_IDLE: Duration = Duration::from_secs(600);
/// Bytes a preview reads to decide whether a file is binary (a NUL byte among them).
const BINARY_SNIFF: usize = 8192;

/// Why an op failed: its wire code and message, and whether the path was refused (audited with
/// `path_class: 'refused'`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fail {
    pub code: ErrorCode,
    pub message: String,
    pub refused: bool,
}

impl Fail {
    pub fn new(code: ErrorCode, m: impl Into<String>) -> Fail {
        Fail { code, message: m.into(), refused: false }
    }

    pub fn body(&self) -> ErrorBody {
        ErrorBody::new(self.code, self.message.clone())
    }
}

pub type R<T> = Result<T, Fail>;

pub(crate) fn invalid(m: impl Into<String>) -> Fail {
    Fail::new(ErrorCode::Invalid, m)
}

/// A path the confinement refuses: one answer, whatever lies behind it.
pub(crate) fn refused(why: &str) -> Fail {
    Fail { code: ErrorCode::Invalid, message: format!("refused: {why}"), refused: true }
}

pub(crate) fn not_found() -> Fail {
    Fail::new(ErrorCode::NotFound, "it no longer exists")
}

pub(crate) fn exists(name: &str) -> Fail {
    Fail::new(ErrorCode::Invalid, format!("{} already exists; nothing was overwritten", shown(name)))
}

/// A name as messages show it.
pub(crate) fn shown(name: &str) -> String {
    rea_protocol::sanitize::display(name, 80)
}

/// The refusal for a path that leaves the root (a link out of it, `..` in a link).
pub const OUTSIDE: &str = "the path leads outside this shared folder";
/// The refusal for a write through a link.
pub const LINK: &str = "a link is never written through or changed from the Hub";

/// One answer for an unknown root id: the Hub learns nothing about local folders.
pub const NO_ROOT: &str = "no such shared folder on this machine";

/// The entries that make a folder a git directory for the write check (git's own test needs a
/// valid `HEAD`; a linked worktree's folder also holds `commondir`).
pub const GIT_DIR_MARKERS: [&str; 2] = ["HEAD", "commondir"];
/// The refusal for a write inside a git directory.
pub const IN_GIT_DIR: &str = "it is inside a git repository's own folder (one that holds HEAD): nothing in it is created, changed, moved or deleted from the Hub";
/// The refusal for renaming, moving or trashing a git directory itself (S14 review round 3).
pub const IS_GIT_DIR: &str = "it is a git repository's own folder (it holds HEAD): it is never renamed, moved or deleted from the Hub";
/// The refusal for duplicating a folder that is or holds a git directory (S14 review round 3).
pub const HOLDS_GIT_DIR: &str = "it is, or holds, a git repository's own folder (one that holds HEAD): it is never duplicated from the Hub; copy it on this machine";
/// The refusal for moving or deleting a shared folder (or one that holds one).
pub const SHARED_FOLDER: &str = "a shared or start folder of this machine, or a folder that holds one, is never moved or deleted from the Hub";
/// The refusal for reading or writing the app's own folder (S14 review round 3).
pub const APP_HOME: &str = "it is this app's own folder (its local consent, keys, settings and mods): nothing in it is read or written from the Hub";
/// The refusal for writing git's own settings for this user (S14 review round 3).
pub const GIT_SETTINGS: &str = "it is git's own settings for this computer's user (~/.gitconfig, ~/.config/git): nothing there is created, changed, moved or deleted from the Hub";

/// What no Files op touches, whatever the shared folders hold (S14 review round 3, TM-11, TM-19):
/// - `hidden`: never read or written: the app home (the connector's `--home`, which the desktop
///   starts it with): `connector/policy.json` is the person's local consent (a planted one would turn
///   on control, start and agent answers live), `connector/device.key` the opt-in file key store,
///   and the desktop's mods, frame, programs and settings run or configure code;
/// - `kept`: never written, created, moved or deleted (reads are fine): `~/.gitconfig` and git's
///   `~/.config/git` (also `$XDG_CONFIG_HOME/git`): the connector's own git and the person's read
///   them, so a planted filter driver, hooks path or include would run at the next git op.
///
/// Each is kept canonical, or, while it does not exist, as its deepest existing folder made
/// canonical plus the rest (so creating it is refused too).
#[derive(Debug, Clone, Default)]
pub struct Private {
    pub hidden: Vec<PathBuf>,
    pub kept: Vec<PathBuf>,
}

/// `p` canonical, or (while it does not exist) its deepest existing ancestor canonical with the
/// missing components after it.
pub fn planned(p: &Path) -> PathBuf {
    let p = std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let mut rest = Vec::new();
    let mut cur = p.as_path();
    loop {
        if let Ok(c) = std::fs::canonicalize(cur) {
            let mut out = c;
            for r in rest.iter().rev() {
                out.push(r);
            }
            return out;
        }
        match (cur.parent(), cur.file_name()) {
            (Some(up), Some(name)) => {
                rest.push(name.to_os_string());
                cur = up;
            }
            _ => return p,
        }
    }
}

impl Private {
    /// The app home `app_home` (the connector's; without one, the desktop's default app home) and
    /// git's own settings of this user.
    pub fn new(app_home: Option<&Path>) -> Private {
        let hidden = vec![planned(&app_home.map(Path::to_path_buf).unwrap_or_else(crate::paths::default_app_home))];
        let mut kept = Vec::new();
        if let Some(home) = std::env::home_dir().filter(|h| h.is_absolute()) {
            kept.push(planned(&home.join(".gitconfig")));
            kept.push(planned(&home.join(".config").join("git")));
        }
        if let Some(x) = std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).filter(|p| p.is_absolute()) {
            let c = planned(&x.join("git"));
            if !kept.contains(&c) {
                kept.push(c);
            }
        }
        Private { hidden, kept }
    }

    /// Whether `p` (canonical) is in a hidden folder: never read.
    pub fn hides(&self, p: &Path) -> bool {
        self.hidden.iter().any(|h| crate::policy::within(p, h))
    }

    /// Why `p` (canonical) is never written, or None: it lies in a hidden or kept folder.
    pub fn keeps(&self, p: &Path) -> Option<&'static str> {
        if self.hides(p) {
            return Some(APP_HOME);
        }
        self.kept.iter().any(|k| crate::policy::within(p, k)).then_some(GIT_SETTINGS)
    }

    /// Why the entry at `p` (canonical) is never moved or deleted (or, when `hidden_only`,
    /// duplicated), or None: it holds a hidden (or kept) folder, or is one.
    pub fn held_by(&self, p: &Path, hidden_only: bool) -> Option<&'static str> {
        if self.hidden.iter().any(|h| crate::policy::within(h, p)) {
            return Some(APP_HOME);
        }
        (!hidden_only && self.kept.iter().any(|k| crate::policy::within(k, p))).then_some(GIT_SETTINGS)
    }
}

/// Whether a folder above the root is a git directory (the root lies inside one): every write
/// in that root is refused. Path-based: nothing above a root is written from the Hub.
fn above_root_in_git_dir(root: &Path) -> bool {
    root.ancestors().skip(1).any(|a| GIT_DIR_MARKERS.iter().any(|m| std::fs::symlink_metadata(a.join(m)).is_ok()))
}

/// The policy's shared and start folders, canonical (what a rename, move or trash never takes).
fn protected_folders(policy: &LocalPolicy) -> Vec<PathBuf> {
    policy.roots.iter().map(|r| r.path.as_str()).chain(policy.start_roots.iter().map(String::as_str)).filter_map(|p| std::fs::canonicalize(p).ok()).collect()
}

/// The canonical folder of root `id` (`policy.roots`): it must still be a folder.
pub fn root_path(policy: &LocalPolicy, id: &str) -> R<PathBuf> {
    let r = policy.roots.iter().find(|r| r.id == id).ok_or_else(|| Fail::new(ErrorCode::NotFound, NO_ROOT))?;
    let c = std::fs::canonicalize(&r.path).map_err(|_| Fail::new(ErrorCode::NotFound, "this shared folder is missing on this machine"))?;
    if !c.is_dir() {
        return Err(Fail::new(ErrorCode::NotFound, "this shared folder is missing on this machine"));
    }
    Ok(c)
}

/// The components of a relative path (`/` and `\` separate on every OS; empty and `.` dropped).
/// The gate has refused `..`, absolute paths, streams and device names already.
pub fn components(rel: &str) -> Vec<&str> {
    rel.split(['/', '\\']).filter(|c| !c.is_empty() && *c != ".").collect()
}

/// [`rea_protocol::paths::check_path`] of a client's relative path, as a refusal.
pub fn lexical(rel: &str) -> R<()> {
    rea_protocol::paths::check_path(rel, false).map_err(|e| refused(&e))
}

/// The path as replies name it.
pub fn joined(comps: &[&str]) -> String {
    comps.join("/")
}

/// What `files.list` and `files.stat` say about an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// `folder`, `file`, `link` or `other` (a pipe, socket or device).
    pub kind: &'static str,
    pub size: u64,
    pub mtime_ms: u64,
}

impl Entry {
    fn json(&self) -> Value {
        json!({"name": self.name, "kind": self.kind, "size": self.size, "mtime_ms": self.mtime_ms})
    }
}

/// A file read for a preview or a download chunk.
#[derive(Debug)]
pub struct Read {
    pub bytes: Vec<u8>,
    pub size: u64,
    pub mtime_ms: u64,
}

/// The name of the `n`th copy of `name` (`a copy.txt`, `a copy 2.txt`; folders keep their whole
/// name, as the desktop's Files does).
pub fn copy_name(name: &str, n: u32, folder: bool) -> String {
    let (base, ext) = match name.rfind('.') {
        Some(i) if i > 0 && !folder => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let suffix = if n <= 1 { " copy".to_owned() } else { format!(" copy {n}") };
    format!("{base}{suffix}{ext}")
}

/// The hidden name a copy of `name` is built under (S14 review round 3): `.<name>.rea-dup-<id>`, or
/// `.rea-dup-<id>` when that would be too long. No client can name it
/// ([`rea_protocol::paths::is_dup_temp_name`]), so nothing is written into a copy while it is built;
/// it is renamed to its copy name only once complete.
pub fn dup_temp_name(name: &str) -> String {
    let id = crate::paths::random_hex(8);
    if name.len() + id.len() + 10 <= 255 { format!(".{name}{}{id}", rea_protocol::paths::DUP_TEMP_MARK) } else { format!("{}{id}", rea_protocol::paths::DUP_TEMP_MARK) }
}

/// The JSON of a text preview that fits the reply budget: the text is cut at a character
/// boundary until it does (`truncated`).
pub fn preview_reply(path: &str, r: &Read) -> Value {
    let max = limits::PREVIEW_MAX;
    let binary = r.bytes.iter().take(BINARY_SNIFF).any(|b| *b == 0);
    let mut truncated = r.size > r.bytes.len() as u64 || r.bytes.len() > max;
    if binary {
        return json!({"path": path, "size": r.size, "mtime_ms": r.mtime_ms, "binary": true, "truncated": truncated, "text": null});
    }
    let bytes = &r.bytes[..r.bytes.len().min(max)];
    let mut text = String::from_utf8_lossy(bytes).into_owned();
    loop {
        let v = json!({"path": path, "size": r.size, "mtime_ms": r.mtime_ms, "binary": false, "truncated": truncated, "text": text});
        if serde_json::to_string(&v).map(|s| s.len()).unwrap_or(usize::MAX) <= REPLY_BUDGET || text.is_empty() {
            return v;
        }
        let mut cut = text.len() * 3 / 4;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        truncated = true;
    }
}

/// The JSON of a listing: folders first, then by name (case-insensitive), within [`LIST_MAX`]
/// entries and the reply budget.
pub fn list_reply(path: &str, mut entries: Vec<Entry>, mut truncated: bool, skipped: u64) -> Value {
    entries.sort_by(|a, b| (a.kind != "folder", a.name.to_lowercase(), &a.name).cmp(&(b.kind != "folder", b.name.to_lowercase(), &b.name)));
    let mut out = Vec::new();
    let mut size = 256 + path.len() * 6;
    for e in entries {
        let v = e.json();
        let n = serde_json::to_string(&v).map(|s| s.len()).unwrap_or(usize::MAX) + 1;
        if out.len() >= LIST_MAX || size + n > REPLY_BUDGET {
            truncated = true;
            break;
        }
        size += n;
        out.push(v);
    }
    json!({"path": path, "entries": out, "truncated": truncated, "skipped": skipped})
}

// ---- transfers (uploads) ------------------------------------------------------------------------

/// One upload under way: a hidden temporary file beside its target, linked in by
/// `write_finish` only if the target name is still free.
struct Transfer {
    /// The root's id, and its canonical folder when the upload began.
    root: String,
    root_path: PathBuf,
    /// The folder of the target, as components under the root.
    parents: Vec<String>,
    path: String,
    client_id: String,
    upload: sys::Upload,
    written: u64,
    last: Instant,
    /// [`Transfers::clear`]'s count when it began: one cleared meanwhile is never put back.
    generation: u64,
}

const NO_UPLOAD: &str = "no such upload (it ended or expired)";
/// Its shared folder is no longer shared, moved, or the upload's folder left it (S14 review).
const UPLOAD_GONE: &str = "no such upload (its shared folder is no longer shared here, or its folder moved); it was dropped";

struct Inner {
    map: HashMap<String, Transfer>,
    generation: u64,
}

/// The uploads of this connector (they outlive a session: a link that drops and comes back can
/// finish one, while its shared folder is still shared). An upload is dropped, with its
/// temporary file, after [`TRANSFER_IDLE`], when Files is turned off, the roots change or remote
/// access goes off (online or offline: [`Transfers::policy_changed`]), when the connector stops
/// ([`Transfers::clear`], and `Drop`), and at the next start after a crash (the journal,
/// [`Transfers::open`]).
pub struct Transfers {
    inner: Mutex<Inner>,
    /// `uploads.json`: the temporary files under way (None in tests without one).
    journal: Option<PathBuf>,
}

impl Default for Transfers {
    fn default() -> Transfers {
        Transfers { inner: Mutex::new(Inner { map: HashMap::new(), generation: 0 }), journal: None }
    }
}

/// The temporary-file names uploads use (`.<name>.rea-upload-tr_<hex>` or `.rea-upload-tr_<hex>`):
/// the only files the start-up sweep ever removes. Clients can never write such a name
/// ([`rea_protocol::paths::is_upload_temp_name`]).
pub fn is_upload_temp(name: &str) -> bool {
    name.starts_with('.') && name.split(".rea-upload-tr_").nth(1).is_some_and(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// One temporary file under way, as the journal records it: its path and its device and inode
/// (S14 review round 2: the sweep removes only that very file, never another one put under its
/// name).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct JournalEntry {
    pub path: String,
    pub dev: u64,
    pub ino: u64,
}

impl Transfers {
    pub fn new() -> Transfers {
        Transfers::default()
    }

    /// The uploads of a daemon, with its journal: temporary files an earlier run left behind
    /// (it crashed or was killed) are removed first.
    pub fn open(journal: PathBuf) -> Transfers {
        // An older journal (paths only) is ignored: nothing is removed without its identity.
        let left: Vec<JournalEntry> = crate::paths::read_json(&journal, 64 * 1024).ok().flatten().unwrap_or_default();
        for e in left {
            let p = PathBuf::from(&e.path);
            if p.file_name().and_then(|n| n.to_str()).is_some_and(is_upload_temp) {
                sys::remove_left_temp(&p, (e.dev, e.ino));
            }
        }
        let t = Transfers { inner: Mutex::new(Inner { map: HashMap::new(), generation: 0 }), journal: Some(journal) };
        t.save(&t.lock());
        t
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Writes the journal: the temporary files of the uploads under way.
    fn save(&self, inner: &Inner) {
        if let Some(j) = &self.journal {
            let list: Vec<JournalEntry> = inner
                .map
                .values()
                .filter_map(|t| {
                    let (dev, ino) = t.upload.identity()?;
                    Some(JournalEntry { path: t.upload.temp_path()?.to_string_lossy().into_owned(), dev, ino })
                })
                .collect();
            if let Err(e) = crate::paths::write_json(j, &list) {
                crate::warn!("uploads journal: {e:#}");
            }
        }
    }

    /// Removes uploads idle for too long (their temporary files too).
    pub fn prune(&self) {
        let mut m = self.lock();
        let stale: Vec<String> = m.map.iter().filter(|(_, t)| t.last.elapsed() > TRANSFER_IDLE).map(|(k, _)| k.clone()).collect();
        if stale.is_empty() {
            return;
        }
        for k in stale {
            if let Some(t) = m.map.remove(&k) {
                t.upload.abort();
            }
        }
        self.save(&m);
    }

    /// Uploads under way (tests).
    pub fn len(&self) -> usize {
        self.lock().map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Drops every upload (their temporary files too), including one a chunk holds right now
    /// (it is never put back): the files capability or remote access was turned off, the roots
    /// changed, the connector stops.
    pub fn clear(&self) {
        let all: Vec<Transfer> = {
            let mut m = self.lock();
            m.generation += 1;
            let all = m.map.drain().map(|(_, t)| t).collect();
            self.save(&m);
            all
        };
        for t in all {
            t.upload.abort();
        }
    }

    /// A policy replaced `old` (online, offline or re-read from policy.json): uploads end when
    /// remote access or Files went off or the roots changed.
    pub fn policy_changed(&self, old: &LocalPolicy, new: &LocalPolicy) {
        if !new.remote_access || !new.capabilities.files || new.roots != old.roots {
            self.clear();
        }
    }

    fn take(&self, p: &FilesParams, client_id: &str) -> R<(String, Transfer)> {
        let id = p.transfer.clone().ok_or_else(|| invalid("transfer is required"))?;
        let mut m = self.lock();
        let t = m.map.get(&id).ok_or_else(|| Fail::new(ErrorCode::NotFound, NO_UPLOAD))?;
        if t.root != p.root || t.path != joined(&components(&p.path)) || t.client_id != client_id {
            return Err(Fail::new(ErrorCode::NotFound, NO_UPLOAD));
        }
        let t = m.map.remove(&id).expect("checked");
        Ok((id, t))
    }

    /// Puts an upload back after a chunk; one cleared meanwhile ends here (its temporary file
    /// removed) and the chunk is answered `not_found`.
    fn put(&self, id: String, t: Transfer) -> R<()> {
        let mut m = self.lock();
        if t.generation != m.generation {
            drop(m);
            t.upload.abort();
            return Err(Fail::new(ErrorCode::NotFound, UPLOAD_GONE));
        }
        m.map.insert(id, t);
        Ok(())
    }

    /// A new upload (the journal names its temporary file).
    fn begin(&self, id: String, mut t: Transfer) {
        let mut m = self.lock();
        t.generation = m.generation;
        m.map.insert(id, t);
        self.save(&m);
    }

    /// An upload that ended (finished or aborted): the journal forgets it.
    fn ended(&self) {
        let m = self.lock();
        self.save(&m);
    }
}

impl Drop for Transfers {
    fn drop(&mut self) {
        self.clear();
    }
}

/// An upload's shared folder must still be shared, at the same place, and its folder still in
/// it (the live policy, S14 review): else the upload is dropped and answered `not_found`.
fn still_shared(policy: &LocalPolicy, t: &Transfer) -> R<()> {
    let gone = || Fail::new(ErrorCode::NotFound, UPLOAD_GONE);
    let now = root_path(policy, &t.root).map_err(|_| gone())?;
    if now != t.root_path {
        return Err(gone());
    }
    let root = sys::Root::open(&now).map_err(|_| gone())?;
    let parents: Vec<&str> = t.parents.iter().map(String::as_str).collect();
    if !t.upload.in_folder(&root, &parents) {
        return Err(gone());
    }
    Ok(())
}

/// The home trash: `$XDG_DATA_HOME/Trash` (when absolute), else `~/.local/share/Trash` (Linux).
pub fn home_trash() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty() && std::path::Path::new(v).is_absolute()).map(PathBuf::from).or_else(|| std::env::home_dir().map(|h| h.join(".local/share"))).map(|d| d.join("Trash"))
}

/// Runs one files op (blocking: called from `spawn_blocking`). `app_home`: the connector's app
/// home ([`Private`]: never read or written).
pub fn run(op: &str, p: &FilesParams, policy: &LocalPolicy, transfers: &Transfers, client_id: &str, app_home: &Path) -> R<Value> {
    run_with(op, p, policy, transfers, client_id, None, Some(app_home))
}

/// [`run`] with the home trash named (tests keep their trash in their own folder); `None` is
/// [`home_trash`]. Without `app_home`, the desktop's default app home is the one never read or
/// written ([`Private::new`]).
pub fn run_with(op: &str, p: &FilesParams, policy: &LocalPolicy, transfers: &Transfers, client_id: &str, home_trash: Option<&Path>, app_home: Option<&Path>) -> R<Value> {
    run_guarded(op, p, policy, transfers, client_id, home_trash, &Private::new(app_home))
}

/// [`run_with`] with the private folders given (tests stand in their own `.gitconfig` and
/// `.config/git` for the person's).
pub fn run_guarded(op: &str, p: &FilesParams, policy: &LocalPolicy, transfers: &Transfers, client_id: &str, home_trash: Option<&Path>, private: &Private) -> R<Value> {
    // The gate's lexical rules once more: nothing reaches the file system with `..`, an absolute
    // path, a stream or a device name, whoever calls this. A write never names git's own folder
    // (`.git`, any case, any spelling a supported file system takes for it): git trusts what it
    // holds, so a planted config or gitdir file would run programs or reach another repository
    // at the next git op (TM-19, S14 review).
    lexical(&p.path)?;
    if let Some(to) = &p.to {
        lexical(to)?;
    }
    if rea_protocol::wire_connector::FILES_WRITE_OPS.contains(&op) {
        for x in std::iter::once(&p.path).chain(p.to.iter()) {
            rea_protocol::paths::check_write_path(x).map_err(|e| refused(&e))?;
        }
    }
    transfers.prune();
    // A step of an upload under way: its shared folder must still be shared (the live policy).
    match op {
        "write_chunk" => return chunk(p, policy, transfers, client_id),
        "write_finish" => return finish(p, policy, transfers, client_id),
        "write_abort" => {
            let (_, t) = transfers.take(p, client_id)?;
            let shared = still_shared(policy, &t);
            let path = t.path.clone();
            t.upload.abort();
            transfers.ended();
            shared?;
            return Ok(json!({"path": path, "aborted": true}));
        }
        _ => {}
    }
    let root_dir = root_path(policy, &p.root)?;
    let write = rea_protocol::wire_connector::FILES_WRITE_OPS.contains(&op);
    if write && above_root_in_git_dir(&root_dir) {
        return Err(refused(IN_GIT_DIR));
    }
    // The app's own folder, whatever the policy shares (S14 review round 3).
    if private.hides(&root_dir) {
        return Err(refused(APP_HOME));
    }
    let root = sys::Root::open(&root_dir)?.with_private(private);
    let comps = components(&p.path);
    let path = joined(&comps);
    let to = |p: &FilesParams| -> R<Vec<String>> {
        let to = p.to.as_deref().ok_or_else(|| invalid("to is required"))?;
        let c: Vec<String> = components(to).into_iter().map(str::to_owned).collect();
        if c.is_empty() {
            return Err(refused("the shared folder itself"));
        }
        Ok(c)
    };
    let entry_op = |what: &str| -> R<()> { if comps.is_empty() { Err(refused(&format!("{what} the shared folder itself"))) } else { Ok(()) } };
    match op {
        "list" => {
            let (entries, truncated, skipped) = root.list(&comps)?;
            Ok(list_reply(&path, entries, truncated, skipped))
        }
        "stat" => {
            let e = root.stat(&comps)?;
            Ok(json!({"path": path, "kind": e.kind, "size": e.size, "mtime_ms": e.mtime_ms}))
        }
        "preview" => {
            entry_op("previewing")?;
            let r = root.read(&comps, 0, limits::PREVIEW_MAX)?;
            Ok(preview_reply(&path, &r))
        }
        "read_chunk" => {
            entry_op("downloading")?;
            let offset = p.offset.unwrap_or(0);
            let r = root.read(&comps, offset, limits::TRANSFER_CHUNK)?;
            if r.size > limits::DOWNLOAD_MAX as u64 {
                return Err(Fail::new(ErrorCode::TooLarge, "downloads are 100 MiB or less"));
            }
            if offset > r.size {
                return Err(invalid("offset is past the end of the file"));
            }
            let eof = offset + r.bytes.len() as u64 >= r.size;
            Ok(json!({"path": path, "size": r.size, "mtime_ms": r.mtime_ms, "offset": offset, "data": ids::b64u_encode(&r.bytes), "eof": eof}))
        }
        "mkdir" => {
            entry_op("making")?;
            root.mkdir(&comps)?;
            Ok(json!({"path": path}))
        }
        "create" => {
            entry_op("making")?;
            root.create(&comps)?;
            Ok(json!({"path": path}))
        }
        "rename" | "move" => {
            entry_op("moving")?;
            let to = to(p)?;
            let to: Vec<&str> = to.iter().map(String::as_str).collect();
            if op == "rename" && to[..to.len() - 1] != comps[..comps.len() - 1] {
                return Err(invalid("rename keeps the folder; use move"));
            }
            if to.starts_with(&comps) {
                return Err(invalid("a folder cannot move into itself"));
            }
            root.rename(&comps, &to, &sys::Protected::new(&protected_folders(policy), private))?;
            Ok(json!({"path": joined(&to), "from": path}))
        }
        "duplicate" => {
            entry_op("duplicating")?;
            let name = root.duplicate(&comps)?;
            let mut c = comps.clone();
            *c.last_mut().expect("not empty") = &name;
            Ok(json!({"path": joined(&c), "from": path}))
        }
        "trash" => {
            entry_op("deleting")?;
            root.trash(&comps, home_trash, &sys::Protected::new(&protected_folders(policy), private))?;
            Ok(json!({"path": path, "trashed": true}))
        }
        "write_begin" => {
            entry_op("uploading over")?;
            if transfers.len() >= TRANSFERS_MAX {
                return Err(Fail::new(ErrorCode::Busy, "too many uploads at once"));
            }
            let id = format!("tr_{}", crate::paths::random_hex(16));
            let upload = root.upload(&comps, &id)?;
            let parents = comps[..comps.len() - 1].iter().map(|c| (*c).to_owned()).collect();
            let t = Transfer { root: p.root.clone(), root_path: root_dir.clone(), parents, path: path.clone(), client_id: client_id.to_owned(), upload, written: 0, last: Instant::now(), generation: 0 };
            transfers.begin(id.clone(), t);
            Ok(json!({"path": path, "transfer": id, "max": limits::UPLOAD_MAX, "chunk": limits::TRANSFER_CHUNK}))
        }
        other => Err(invalid(format!("unknown files op {other:?}"))),
    }
}

fn chunk(p: &FilesParams, policy: &LocalPolicy, transfers: &Transfers, client_id: &str) -> R<Value> {
    let (id, mut t) = transfers.take(p, client_id)?;
    // Dropped (with its temporary file) for good: it never comes back.
    let drop_it = |t: Transfer, e: Fail| -> R<Value> {
        t.upload.abort();
        transfers.ended();
        Err(e)
    };
    if let Err(e) = still_shared(policy, &t) {
        return drop_it(t, e);
    }
    let data = p.data.as_deref().and_then(ids::b64u_decode).ok_or_else(|| invalid("data is base64url without padding"));
    let data = match data {
        Ok(d) => d,
        Err(e) => {
            transfers.put(id, t)?;
            return Err(e);
        }
    };
    if p.offset != Some(t.written) {
        let w = t.written;
        transfers.put(id, t)?;
        return Err(invalid(format!("the next chunk starts at {w}")));
    }
    if data.len() > limits::TRANSFER_CHUNK {
        transfers.put(id, t)?;
        return Err(Fail::new(ErrorCode::TooLarge, "a chunk is 256 KiB or less"));
    }
    if t.written + data.len() as u64 > limits::UPLOAD_MAX as u64 {
        return drop_it(t, Fail::new(ErrorCode::TooLarge, "uploads are 25 MiB or less; the upload was dropped"));
    }
    if let Err(e) = t.upload.write(&data) {
        return drop_it(t, e);
    }
    t.written += data.len() as u64;
    t.last = Instant::now();
    let written = t.written;
    let path = t.path.clone();
    transfers.put(id.clone(), t)?;
    Ok(json!({"path": path, "transfer": id, "written": written}))
}

fn finish(p: &FilesParams, policy: &LocalPolicy, transfers: &Transfers, client_id: &str) -> R<Value> {
    let (_, t) = transfers.take(p, client_id)?;
    let (size, path) = (t.written, t.path.clone());
    let r = match still_shared(policy, &t) {
        Ok(()) => t.upload.finish(),
        Err(e) => {
            t.upload.abort();
            Err(e)
        }
    };
    transfers.ended();
    r?;
    Ok(json!({"path": path, "size": size}))
}

/// Percent-encodes a path for a `.trashinfo` file (RFC 2396: unreserved characters and `/` kept).
pub fn trash_url(path: &[u8]) -> String {
    let mut s = String::with_capacity(path.len());
    for &b in path {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/') {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_names_follow_the_desktop() {
        assert_eq!(copy_name("a.txt", 1, false), "a copy.txt");
        assert_eq!(copy_name("a.txt", 2, false), "a copy 2.txt");
        assert_eq!(copy_name("archive.tar.gz", 1, false), "archive.tar copy.gz");
        assert_eq!(copy_name(".bashrc", 1, false), ".bashrc copy");
        assert_eq!(copy_name("src.d", 3, true), "src.d copy 3");
        assert_eq!(copy_name("naïve.é", 1, false), "naïve copy.é");
    }

    #[test]
    fn components_drop_empty_and_dot() {
        assert_eq!(components(""), Vec::<&str>::new());
        assert_eq!(components("./a//b/./c"), vec!["a", "b", "c"]);
        assert_eq!(components("a\\b"), vec!["a", "b"]);
    }

    #[test]
    fn previews_fit_the_message_limit() {
        // Control characters take 6 bytes each in JSON: 1 MiB of them would not fit.
        let r = Read { bytes: vec![1u8; limits::PREVIEW_MAX], size: limits::PREVIEW_MAX as u64 + 10, mtime_ms: 1 };
        let v = preview_reply("a", &r);
        assert!(serde_json::to_string(&v).unwrap().len() <= REPLY_BUDGET);
        assert_eq!(v["truncated"], true);
        assert_eq!(v["binary"], false);
        let r = Read { bytes: b"hello\0".to_vec(), size: 6, mtime_ms: 1 };
        assert_eq!(preview_reply("a", &r)["binary"], true);
        let r = Read { bytes: "héllo".as_bytes().to_vec(), size: 6, mtime_ms: 1 };
        let v = preview_reply("a", &r);
        assert_eq!((v["text"].as_str(), v["truncated"].as_bool()), (Some("héllo"), Some(false)));
    }

    #[test]
    fn listings_put_folders_first_and_fit() {
        let e = |n: &str, k: &'static str| Entry { name: n.into(), kind: k, size: 1, mtime_ms: 1 };
        let v = list_reply("", vec![e("b", "file"), e("Z", "folder"), e("a", "file"), e("c", "folder")], false, 0);
        let names: Vec<&str> = v["entries"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap()).collect();
        assert_eq!(names, vec!["c", "Z", "a", "b"]);
        let many: Vec<Entry> = (0..LIST_MAX + 5).map(|i| e(&format!("{i:06}{}", "x".repeat(200)), "file")).collect();
        let v = list_reply("", many, false, 0);
        assert_eq!(v["truncated"], true);
        assert!(serde_json::to_string(&v).unwrap().len() <= REPLY_BUDGET + 1024);
    }

    /// S14 review: an upload a chunk held while the uploads were cleared (Files turned off, the
    /// roots changed) is never put back: its temporary file is removed and the chunk is
    /// `not_found`.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_cleared_upload_is_never_put_back() {
        let base = std::env::temp_dir().join(format!("rea-gen-{}", crate::paths::random_hex(4)));
        std::fs::create_dir_all(&base).unwrap();
        let base = std::fs::canonicalize(&base).unwrap();
        let mut policy = LocalPolicy::default();
        policy.capabilities.files = true;
        policy.roots = vec![rea_protocol::wire_connector::Root { id: "r1".into(), label: "R".into(), path: base.to_string_lossy().into_owned() }];
        let transfers = Transfers::new();
        let mut p = FilesParams { root: "r1".into(), path: "a.bin".into(), to: None, transfer: None, offset: None, data: None };
        let v = run_with("write_begin", &p, &policy, &transfers, "cl_x", Some(&base), None).unwrap();
        p.transfer = v["transfer"].as_str().map(str::to_owned);
        let temps = || std::fs::read_dir(&base).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(".rea-upload-")).count();
        assert_eq!(temps(), 1);
        // As a chunk does: taken out of the map, then the uploads are cleared meanwhile.
        let (id, t) = transfers.take(&p, "cl_x").unwrap();
        transfers.clear();
        let e = transfers.put(id, t).unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound);
        assert_eq!((temps(), transfers.len()), (0, 0), "dropped with its temporary file");
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn trash_urls_escape_everything_but_unreserved() {
        assert_eq!(trash_url(b"/home/u/a b%.txt"), "/home/u/a%20b%25.txt");
        assert_eq!(trash_url("/é".as_bytes()), "/%C3%A9");
    }
}
