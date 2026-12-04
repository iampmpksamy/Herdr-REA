//! OpTermix M09 (S2): the one-time move of the 0.8.0 app home (`~/.config/herdr-rea`) to
//! `~/.config/optermix` (design M1), and the pinned home tag that keeps a paired device's
//! key-store items reachable after the move (design M2). Std only, so the desktop (`herdr-app`)
//! and the connector cannot migrate differently: both call [`migrate`] first thing in `main`, and
//! both resolve the default home afterwards with [`locate`].
//!
//! The rules (docs/MILESTONE-09-PLAN.md, M1 and M2):
//! - only the default home moves. `HERDR_APP_HOME` (or the connector's `--home` naming another
//!   folder) is used as given, migrates nothing and never gets a pinned tag;
//! - the new folder exists: it is used. Neither exists: a fresh install, the new folder;
//! - only the old folder exists: under a lock, a running 0.8.0 connector is asked to stop (its
//!   inbox), an old window still serving `herdr-app.sock` defers the move to a later start, the
//!   old home tag is written to `connector/home_tag.pinned`, then the folder is renamed (atomic
//!   on one file system). When the rename fails (another file system, a Windows sharing
//!   violation) the folder is copied to `optermix.partial`, compared file by file (size and
//!   SHA-256), renamed into place, and the old folder is kept as `herdr-rea.migrated-<stamp>`.
//!   On any error the partial copy is removed and the old folder is used in place this run;
//! - nothing is ever deleted except our own partial copy, and **no secret is read, copied or
//!   rewritten**: the key-store items keep their names because the tag is pinned.
//!
//! Every outcome is a [`Report`]: the home to use and why. A move writes `migrated-from.json` in
//! the new home and appends a `home_migrated` line to `connector/audit.jsonl`.

#![forbid(unsafe_code)]

use std::fs::{self, File, OpenOptions};
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

/// The app home folder from 0.9.0 (src/rea.rs `HOME_FOLDER`).
pub const HOME_FOLDER: &str = "optermix";
/// The 0.8.0 app home folder (src/rea.rs `LEGACY_HOME_FOLDER`).
pub const LEGACY_HOME_FOLDER: &str = "herdr-rea"; // name-check: keep (0.8.0 home, M1 migration)
/// The 0.8.0 product name, for the notices about an old window.
pub const LEGACY_PRODUCT: &str = "Herdr REA"; // name-check: keep (the 0.8.0 name, for migration notices)
/// `<home>/connector/home_tag.pinned`: 16 lowercase hex characters, the tag of the home before
/// the move (M2).
pub const PIN_FILE: &str = "home_tag.pinned";
/// `<new home>/migrated-from.json`.
pub const RECORD_FILE: &str = "migrated-from.json";
/// The move lock, beside the two folders (not inside the old one: on Windows an open handle in a
/// folder stops that folder's rename).
pub const LOCK_FILE: &str = ".optermix-migrate.lock";
/// Held inside the old folder by a 0.9.0 window that had to use it in place
/// ([`Report::hold_in_use`]): no other start moves the folder under it.
pub const IN_USE_FILE: &str = ".optermix-in-use.lock";
/// `<config>/optermix.partial`: the copy under way (ours; removed on failure).
pub const PARTIAL_NAME: &str = "optermix.partial";
/// `<config>/herdr-rea.migrated-<stamp>`: the old folder after a copy (kept, never deleted).
pub const KEPT_PREFIX: &str = "herdr-rea.migrated-"; // name-check: keep (0.8.0 home kept after a copy, M1)
/// The desktop's control socket inside a home (src/control.rs).
pub const SOCKET: &str = "herdr-app.sock";

/// How long a 0.8.0 connector is given to stop (M1 step 3).
pub const STOP_WAIT: Duration = Duration::from_secs(10);
/// How long a start waits for another start's move (a copy of a large home included).
pub const LOCK_WAIT: Duration = Duration::from_secs(60);

// ---- where the homes are ------------------------------------------------------------------------

/// What decides the default home: `HERDR_APP_HOME`, else `$XDG_CONFIG_HOME`, else `~/.config`.
/// Tests build it by hand, so they never read the process environment.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Env {
    /// `HERDR_APP_HOME` when set and not empty: used as given, nothing migrates.
    pub explicit_home: Option<PathBuf>,
    /// `$XDG_CONFIG_HOME`, else `<home>/.config` (on every OS, Windows included, as in 0.8.0).
    pub config_dir: PathBuf,
}

impl Env {
    /// The environment of this process.
    pub fn from_process() -> Env {
        let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
        Env {
            explicit_home: var("HERDR_APP_HOME"),
            config_dir: var("XDG_CONFIG_HOME").unwrap_or_else(|| std::env::home_dir().unwrap_or_else(|| "/".into()).join(".config")),
        }
    }

    /// `<config>/optermix`.
    pub fn new_home(&self) -> PathBuf {
        self.config_dir.join(HOME_FOLDER)
    }

    /// `<config>/herdr-rea`.
    pub fn legacy_home(&self) -> PathBuf {
        self.config_dir.join(LEGACY_HOME_FOLDER)
    }
}

/// The app home to use, without moving anything: `HERDR_APP_HOME`; else the new folder when it
/// exists (and is not an empty folder beside the old one); else the old folder when it exists
/// (a move not done yet or deferred: the fallback read); else the new folder.
pub fn locate(env: &Env) -> PathBuf {
    if let Some(h) = &env.explicit_home {
        return h.clone();
    }
    let (new, legacy) = (env.new_home(), env.legacy_home());
    if legacy.is_dir() && (!exists(&new) || is_empty_dir(&new)) { legacy } else { new }
}

/// Whether `home` names one of the two default homes (the connector's `--home` as an autostart
/// entry of 0.8.0 spells it): compared as absolute paths, and canonically when both exist.
pub fn is_default_home(env: &Env, home: &Path) -> bool {
    let abs = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    let given = abs(home);
    [env.new_home(), env.legacy_home()].iter().any(|d| {
        let d = abs(d);
        d == given || matches!((fs::canonicalize(&d), fs::canonicalize(&given)), (Ok(a), Ok(b)) if a == b)
    })
}

/// The folders that belong to the default home `app_home` names: the new and old homes, our
/// partial copy and the kept old folders beside it. A home named otherwise is alone. The
/// connector refuses to share any of them (M1: the refused-roots check covers both names).
pub fn related_homes(app_home: &Path) -> Vec<PathBuf> {
    let mut out = vec![app_home.to_path_buf()];
    let (Some(parent), Some(name)) = (app_home.parent(), app_home.file_name().and_then(|n| n.to_str())) else { return out };
    if name != HOME_FOLDER && name != LEGACY_HOME_FOLDER {
        return out;
    }
    let mut add = |p: PathBuf| {
        if !out.contains(&p) {
            out.push(p);
        }
    };
    for n in [HOME_FOLDER, LEGACY_HOME_FOLDER, PARTIAL_NAME] {
        add(parent.join(n));
    }
    if let Ok(rd) = fs::read_dir(parent) {
        let mut kept: Vec<PathBuf> = rd.flatten().filter(|e| e.file_name().to_str().is_some_and(|n| n.starts_with(KEPT_PREFIX))).map(|e| parent.join(e.file_name())).collect();
        kept.sort();
        for k in kept {
            add(k);
        }
    }
    out
}

// ---- the home tag (M2) --------------------------------------------------------------------------

/// The tag of a home by its location: the first 16 hex characters of SHA-256 of the canonical
/// path (the path as given when it cannot be resolved). The 0.8.0 rule, unchanged.
pub fn path_tag(app_home: &Path) -> String {
    let canonical = fs::canonicalize(app_home).unwrap_or_else(|_| app_home.to_path_buf());
    sha256_hex(canonical.to_string_lossy().as_bytes())[..16].to_owned()
}

/// The pinned tag of a home: `connector/home_tag.pinned` holding exactly 16 lowercase hex
/// characters (surrounding white space allowed). Anything else is no pin.
pub fn read_pin(app_home: &Path) -> Option<String> {
    let path = app_home.join("connector").join(PIN_FILE);
    let f = File::open(path).ok()?;
    let mut buf = Vec::new();
    f.take(64).read_to_end(&mut buf).ok()?;
    let t = std::str::from_utf8(&buf).ok()?.trim();
    (t.len() == 16 && t.bytes().all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))).then(|| t.to_owned())
}

/// The tag that keys a home's items in the OS key store: the pinned tag of a moved home, else
/// [`path_tag`].
pub fn home_tag(app_home: &Path) -> String {
    read_pin(app_home).unwrap_or_else(|| path_tag(app_home))
}

// ---- the move -----------------------------------------------------------------------------------

/// Whether an old window is serving the control socket at a path: Some(true) it answers,
/// Some(false) it does not, None this program cannot tell (std has no Unix sockets on Windows;
/// the desktop passes its own probe there).
pub type WindowProbe = fn(&Path) -> Option<bool>;

/// The std probe: a Unix socket connect.
pub fn socket_answers(sock: &Path) -> Option<bool> {
    #[cfg(unix)]
    {
        Some(std::os::unix::net::UnixStream::connect(sock).is_ok())
    }
    #[cfg(not(unix))]
    {
        let _ = sock;
        None
    }
}

/// Who migrates, and how long it waits.
#[derive(Clone, Debug)]
pub struct Options {
    /// `herdr-app` or the connector's program name, for `migrated-from.json`.
    pub by: &'static str,
    /// That program's version.
    pub version: &'static str,
    pub window_alive: WindowProbe,
    pub stop_wait: Duration,
    pub lock_wait: Duration,
}

impl Options {
    pub fn new(by: &'static str, version: &'static str) -> Options {
        Options { by, version, window_alive: socket_answers, stop_wait: STOP_WAIT, lock_wait: LOCK_WAIT }
    }
}

/// How the folder moved.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Method {
    Rename,
    Copy,
}

impl Method {
    pub fn name(self) -> &'static str {
        match self {
            Method::Rename => "rename",
            Method::Copy => "copy",
        }
    }
}

/// Why the old folder is used in place this run (the fallback read).
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Deferred {
    /// An old window answers on the old folder's `herdr-app.sock`.
    OldWindowOpen,
    /// The old folder has a `herdr-app.sock` and this program cannot check it (Windows connector).
    WindowUnknown,
    /// A 0.9.0 window uses the old folder in place ([`Report::hold_in_use`]).
    InUse,
    /// A connector of the old folder did not stop within the wait.
    ConnectorBusy,
    /// Another start holds the move lock past the wait.
    LockBusy,
    /// The move failed and was rolled back; the text says why.
    Failed(String),
}

/// What [`migrate`] found or did.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Outcome {
    /// `HERDR_APP_HOME` is set: used as given.
    Explicit,
    /// Neither folder exists.
    Fresh,
    /// The new folder exists and the old one does not.
    Current,
    /// Both exist and the new one is not empty: the new one is used, the old one is left as it is.
    BothExist,
    /// Moved this run.
    Moved { method: Method, pinned_home_tag: Option<String>, legacy_kept_as: Option<PathBuf> },
    /// The old folder is used in place this run; a later start moves it.
    Deferred(Deferred),
}

/// The home to use and how it was decided.
#[derive(Debug)]
pub struct Report {
    pub home: PathBuf,
    pub outcome: Outcome,
    /// Whether this start asked a running connector of the old folder to stop and it did. The
    /// caller then starts one for the home to use, unless its command manages the connector itself
    /// (nothing else restarts it: a stop through the inbox is a clean exit).
    pub stopped_connector: bool,
    guard: Option<File>,
}

impl Report {
    fn new(home: PathBuf, outcome: Outcome) -> Report {
        Report { home, outcome, stopped_connector: false, guard: None }
    }

    /// Whether the old folder is used in place this run.
    pub fn is_deferred(&self) -> bool {
        matches!(self.outcome, Outcome::Deferred(_))
    }

    /// A one-line notice for the person, when there is something to say.
    pub fn notice(&self) -> Option<String> {
        let later = "the old settings folder is used until then";
        Some(match &self.outcome {
            Outcome::Moved { method: Method::Copy, legacy_kept_as: None, .. } => format!("Moved the settings folder to {HOME_FOLDER} by copying it; the old folder {LEGACY_HOME_FOLDER} could not be renamed and is left as it was"),
            Outcome::Moved { method: Method::Copy, .. } => format!("Moved the settings folder to {HOME_FOLDER} by copying it; the old folder is kept beside it as {KEPT_PREFIX}<date>"),
            Outcome::Moved { .. } => format!("Moved the settings folder from {LEGACY_HOME_FOLDER} to {HOME_FOLDER}"),
            Outcome::BothExist => format!("Both settings folders exist: {HOME_FOLDER} is used and {LEGACY_HOME_FOLDER} is left as it is"),
            Outcome::Deferred(Deferred::OldWindowOpen) => format!("Close the old {LEGACY_PRODUCT} window to finish moving its settings folder; {later}"),
            Outcome::Deferred(Deferred::WindowUnknown) => format!("An old {LEGACY_PRODUCT} window may be open, so the settings folder moves at a later start; {later}"),
            Outcome::Deferred(Deferred::InUse) => format!("Another window uses the old settings folder, so it moves at a later start; {later}"),
            Outcome::Deferred(Deferred::ConnectorBusy) => format!("The old connector did not stop, so the settings folder moves at a later start; {later}"),
            Outcome::Deferred(Deferred::LockBusy) => format!("Another start is moving the settings folder; {later}"),
            Outcome::Deferred(Deferred::Failed(why)) => format!("The settings folder could not be moved ({why}); nothing was deleted and {later}"),
            Outcome::Explicit | Outcome::Fresh | Outcome::Current => return None,
        })
    }

    /// A window that uses the old folder in place keeps it from moving under it, for as long as
    /// this report lives (a lock on `<old>/.optermix-in-use.lock`). Nothing for other outcomes.
    pub fn hold_in_use(&mut self) {
        if !self.is_deferred() || self.guard.is_some() {
            return;
        }
        let f = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(self.home.join(IN_USE_FILE));
        if let Ok(f) = f
            && f.try_lock().is_ok()
        {
            self.guard = Some(f);
        }
    }
}

/// The file operations a move uses, so tests can make them fail (another file system, a Windows
/// sharing violation, a failed copy).
pub trait Ops {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        fs::rename(from, to)
    }
    fn copy_file(&self, from: &Path, to: &Path) -> io::Result<u64> {
        fs::copy(from, to)
    }
}

/// The real file system.
pub struct RealOps;
impl Ops for RealOps {}

/// The one-time move of the default home (M1, M2). Call it first thing in `main`, before any
/// thread, socket or lock of the home. Never panics; every failure is a deferred outcome.
pub fn migrate(env: &Env, opts: &Options) -> Report {
    migrate_with(env, opts, &RealOps)
}

/// [`migrate`] with the given file operations.
pub fn migrate_with(env: &Env, opts: &Options, ops: &dyn Ops) -> Report {
    if let Some(h) = &env.explicit_home {
        return Report::new(h.clone(), Outcome::Explicit);
    }
    let (new, legacy) = (env.new_home(), env.legacy_home());
    if let Some(r) = settled(&new, &legacy) {
        return r;
    }
    let lock_path = env.config_dir.join(LOCK_FILE);
    let lock = match take_lock(&lock_path, opts.lock_wait) {
        Ok(Some(f)) => f,
        // Still held: the other start may have finished the move in the meantime.
        Ok(None) => return settled(&new, &legacy).unwrap_or_else(|| Report::new(legacy, Outcome::Deferred(Deferred::LockBusy))),
        // Another start may have moved the folder meanwhile (the old one is then gone).
        Err(e) => return settled(&new, &legacy).unwrap_or_else(|| Report::new(legacy, Outcome::Deferred(Deferred::Failed(format!("cannot take the move lock: {e}"))))),
    };
    // Another start may have moved it while this one waited.
    let report = settled(&new, &legacy).unwrap_or_else(|| move_locked(env, opts, ops, &new, &legacy));
    // The lock file stays (an empty file beside the two folders): removing it would let a start
    // that waited on the removed file and one that opened a new file at the path both hold "the"
    // lock (on Windows too: std opens files with FILE_SHARE_DELETE, so the removal succeeds).
    let _ = lock.unlock();
    drop(lock);
    report
}

/// The outcomes that need no move: None when the old folder exists and the new one does not (or
/// is an empty folder).
fn settled(new: &Path, legacy: &Path) -> Option<Report> {
    let legacy_dir = legacy.is_dir();
    if exists(new) {
        if legacy_dir && is_empty_dir(new) {
            return None;
        }
        return Some(Report::new(new.to_path_buf(), if legacy_dir { Outcome::BothExist } else { Outcome::Current }));
    }
    if !legacy_dir {
        return Some(Report::new(new.to_path_buf(), Outcome::Fresh));
    }
    None
}

fn move_locked(env: &Env, opts: &Options, ops: &dyn Ops, new: &Path, legacy: &Path) -> Report {
    let defer = |d: Deferred| Report::new(legacy.to_path_buf(), Outcome::Deferred(d));
    // A 0.9.0 window already uses the old folder in place.
    if lock_held(&legacy.join(IN_USE_FILE)) {
        return defer(Deferred::InUse);
    }
    // An old window still serves the old folder (M1 step 3): never move under it.
    let sock = legacy.join(SOCKET);
    if fs::symlink_metadata(&sock).is_ok() {
        match (opts.window_alive)(&sock) {
            Some(true) => return defer(Deferred::OldWindowOpen),
            None => return defer(Deferred::WindowUnknown),
            Some(false) => {}
        }
    }
    // A running 0.8.0 (or orphaned) connector: ask it to stop through its inbox, as `stop` does.
    let conn = legacy.join("connector");
    let conn_lock = conn.join("connector.lock");
    let stopped_connector = lock_held(&conn_lock);
    if stopped_connector {
        let _ = post_stop(&conn.join("inbox"));
        let deadline = Instant::now() + opts.stop_wait;
        while lock_held(&conn_lock) {
            if Instant::now() >= deadline {
                return defer(Deferred::ConnectorBusy);
            }
            std::thread::sleep(Duration::from_millis(50));
        }
    }
    // M2: the tag the key-store items were written under, pinned before the move.
    let pinned = if conn.is_dir() {
        let tag = path_tag(legacy);
        if let Err(e) = write_atomic(&conn.join(PIN_FILE), format!("{tag}\n").as_bytes()) {
            return Report { stopped_connector, ..defer(Deferred::Failed(format!("cannot pin the home tag: {e}"))) };
        }
        Some(tag)
    } else {
        None
    };
    // An empty new folder (created by hand or by a tool) is replaced; a non-empty one never.
    if exists(new) {
        let _ = fs::remove_dir(new);
    }
    let (method, legacy_kept_as) = match ops.rename(legacy, new) {
        Ok(()) => (Method::Rename, None),
        Err(rename_err) => match copy_move(ops, legacy, new, &env.config_dir) {
            Ok(kept) => (Method::Copy, kept),
            Err(copy_err) => {
                // The old folder is gone: something else moved it; use what is there now.
                let mut r = (!legacy.exists()).then(|| settled(new, legacy)).flatten().unwrap_or_else(|| defer(Deferred::Failed(format!("rename: {rename_err}; copy: {copy_err}"))));
                r.stopped_connector = stopped_connector;
                return r;
            }
        },
    };
    // The in-use marker of an earlier deferred start came along; nobody holds it (checked above).
    let _ = fs::remove_file(new.join(IN_USE_FILE));
    let outcome = Outcome::Moved { method, pinned_home_tag: pinned, legacy_kept_as };
    let _ = write_record(new, legacy, &outcome, opts);
    let _ = append_audit(new, method);
    Report { stopped_connector, ..Report::new(new.to_path_buf(), outcome) }
}

/// The copy path (M1 step 5): `<config>/optermix.partial`, compared with the old folder, renamed
/// into place; then the old folder is renamed to `herdr-rea.migrated-<stamp>` (Ok(None) when that
/// rename fails: the old folder then stays as it was). On error the partial copy is removed.
fn copy_move(ops: &dyn Ops, legacy: &Path, new: &Path, config: &Path) -> io::Result<Option<PathBuf>> {
    let partial = config.join(PARTIAL_NAME);
    // A copy an interrupted start left behind is ours: start over.
    if fs::symlink_metadata(&partial).is_ok() {
        fs::remove_dir_all(&partial)?;
    }
    let done = (|| {
        copy_tree(ops, legacy, &partial)?;
        let (want, got) = (manifest(legacy)?, manifest(&partial)?);
        if want != got {
            return Err(io::Error::other(format!("the copy does not match the old folder ({} entries, {} copied)", want.len(), got.len())));
        }
        sync_dir(&partial);
        ops.rename(&partial, new)
    })();
    if let Err(e) = done {
        let _ = fs::remove_dir_all(&partial);
        return Err(e);
    }
    sync_dir(config);
    let kept = config.join(format!("{KEPT_PREFIX}{}", stamp(SystemTime::now())));
    Ok(ops.rename(legacy, &kept).ok().map(|_| kept))
}

/// Copies a folder tree: folders, regular files (content, permissions, modified time, synced)
/// and symbolic links (as links). Sockets and other special files are skipped.
fn copy_tree(ops: &dyn Ops, from: &Path, to: &Path) -> io::Result<()> {
    fs::create_dir(to)?;
    let meta = fs::symlink_metadata(from)?;
    let mut entries: Vec<_> = fs::read_dir(from)?.collect::<io::Result<_>>()?;
    entries.sort_by_key(|e| e.file_name());
    for e in entries {
        let (src, dst) = (e.path(), to.join(e.file_name()));
        let m = fs::symlink_metadata(&src)?;
        if m.is_dir() {
            copy_tree(ops, &src, &dst)?;
        } else if m.is_file() {
            ops.copy_file(&src, &dst)?;
            if let Ok(f) = OpenOptions::new().write(true).open(&dst) {
                if let Ok(t) = m.modified() {
                    let _ = f.set_modified(t);
                }
                let _ = f.sync_all();
            } else if let Ok(f) = File::open(&dst) {
                let _ = f.sync_all();
            }
        } else if m.file_type().is_symlink() {
            copy_link(&src, &dst)?;
        }
    }
    fs::set_permissions(to, meta.permissions())?;
    Ok(())
}

#[cfg(unix)]
fn copy_link(src: &Path, dst: &Path) -> io::Result<()> {
    std::os::unix::fs::symlink(fs::read_link(src)?, dst)
}

#[cfg(windows)]
fn copy_link(src: &Path, dst: &Path) -> io::Result<()> {
    let target = fs::read_link(src)?;
    if fs::metadata(src).is_ok_and(|m| m.is_dir()) { std::os::windows::fs::symlink_dir(target, dst) } else { std::os::windows::fs::symlink_file(target, dst) }
}

#[cfg(not(any(unix, windows)))]
fn copy_link(_src: &Path, _dst: &Path) -> io::Result<()> {
    Err(io::Error::other("symbolic links are not supported here"))
}

/// One entry of a folder tree, for comparing a copy with its source.
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub struct Entry {
    pub path: String,
    pub kind: &'static str,
    pub size: u64,
    pub sha256: String,
}

/// Every folder, regular file (size and SHA-256) and link (its target) under `root`, by
/// relative path. Special files are left out, as the copy leaves them out.
pub fn manifest(root: &Path) -> io::Result<Vec<Entry>> {
    let mut out = Vec::new();
    walk(root, root, &mut out)?;
    out.sort();
    Ok(out)
}

fn walk(root: &Path, dir: &Path, out: &mut Vec<Entry>) -> io::Result<()> {
    for e in fs::read_dir(dir)? {
        let e = e?;
        let p = e.path();
        let rel = p.strip_prefix(root).unwrap_or(&p).to_string_lossy().replace('\\', "/");
        let m = fs::symlink_metadata(&p)?;
        if m.is_dir() {
            out.push(Entry { path: rel, kind: "dir", size: 0, sha256: String::new() });
            walk(root, &p, out)?;
        } else if m.is_file() {
            out.push(Entry { path: rel, kind: "file", size: m.len(), sha256: file_sha256(&p)? });
        } else if m.file_type().is_symlink() {
            let target = fs::read_link(&p)?.to_string_lossy().into_owned();
            out.push(Entry { path: rel, kind: "link", size: 0, sha256: sha256_hex(target.as_bytes()) });
        }
    }
    Ok(())
}

fn file_sha256(p: &Path) -> io::Result<String> {
    let mut f = File::open(p)?;
    let mut h = Sha256::new();
    let mut buf = vec![0u8; 64 * 1024];
    loop {
        let n = f.read(&mut buf)?;
        if n == 0 {
            break;
        }
        h.update(&buf[..n]);
    }
    Ok(hex(&h.finish()))
}

// ---- locks, the stop request and the records ----------------------------------------------------

/// Takes the move lock, waiting up to `wait`. Ok(None): still held by another start.
///
/// The lock file is never removed by a start (see [`migrate_with`]). Should it be removed anyway
/// (by hand), a start that waited on the removed file could lock it while another locks a new file
/// at `path`; on Unix the lock therefore only counts when the locked file is still the one at
/// `path` (same device and inode), otherwise the path is opened again.
fn take_lock(path: &Path, wait: Duration) -> io::Result<Option<File>> {
    let deadline = Instant::now() + wait;
    loop {
        let f = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(path)?;
        loop {
            match f.try_lock() {
                Ok(()) if still_at(&f, path) => return Ok(Some(f)),
                Ok(()) => break,
                Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(50)),
                Err(fs::TryLockError::WouldBlock) => return Ok(None),
                Err(fs::TryLockError::Error(e)) => return Err(e),
            }
        }
        if Instant::now() >= deadline {
            return Ok(None);
        }
    }
}

/// Whether the open file `f` is still the file at `path`.
fn still_at(f: &File, path: &Path) -> bool {
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        matches!((f.metadata(), fs::metadata(path)), (Ok(a), Ok(b)) if a.dev() == b.dev() && a.ino() == b.ino())
    }
    #[cfg(not(unix))]
    {
        let _ = (f, path);
        true
    }
}

/// Whether another process holds a lock on the file (the connector's `connector.lock`: flock on
/// Unix, a byte range on Windows, both of which a whole-file probe meets). A missing file is free.
pub fn lock_held(path: &Path) -> bool {
    let Ok(f) = OpenOptions::new().read(true).write(true).open(path) else { return false };
    match f.try_lock() {
        Ok(()) => {
            let _ = f.unlock();
            false
        }
        Err(fs::TryLockError::WouldBlock) => true,
        Err(fs::TryLockError::Error(_)) => false,
    }
}

/// `{"cmd":"stop"}` in a connector inbox, in the 0.8.0 format (`<16 hex>.json`, written atomically).
fn post_stop(inbox: &Path) -> io::Result<()> {
    fs::create_dir_all(inbox)?;
    write_atomic(&inbox.join(format!("{}.json", random_hex())), br#"{"cmd":"stop"}"#)
}

/// `migrated-from.json` in the new home (0600).
fn write_record(new: &Path, legacy: &Path, outcome: &Outcome, opts: &Options) -> io::Result<()> {
    let Outcome::Moved { method, pinned_home_tag, legacy_kept_as } = outcome else { return Ok(()) };
    let s = |p: &Path| json_str(&p.to_string_lossy());
    let opt = |v: Option<String>| v.unwrap_or_else(|| "null".into());
    let text = format!(
        "{{\"from\":{},\"to\":{},\"at\":{},\"by\":{},\"version\":{},\"pinned_home_tag\":{},\"method\":{},\"legacy_kept_as\":{}}}\n",
        s(legacy),
        s(new),
        json_str(&rfc3339(SystemTime::now())),
        json_str(opts.by),
        json_str(opts.version),
        opt(pinned_home_tag.as_deref().map(json_str)),
        json_str(method.name()),
        opt(legacy_kept_as.as_deref().map(s)),
    );
    write_atomic(&new.join(RECORD_FILE), text.as_bytes())
}

/// A `home_migrated` line in `connector/audit.jsonl` (the connector's audit format), when the
/// home has a connector folder.
fn append_audit(new: &Path, method: Method) -> io::Result<()> {
    let dir = new.join("connector");
    if !dir.is_dir() {
        return Ok(());
    }
    let ms = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_millis()).unwrap_or(0);
    let detail = format!("{LEGACY_HOME_FOLDER} -> {HOME_FOLDER} ({}), home tag pinned", method.name());
    let line = format!("{{\"ts\":{ms},\"kind\":\"home_migrated\",\"op_id\":null,\"client_label\":null,\"client_id\":null,\"result\":\"ok\",\"detail\":{}}}\n", json_str(&detail));
    let mut o = OpenOptions::new();
    o.create(true).append(true);
    #[cfg(unix)]
    std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
    let mut f = o.open(dir.join("audit.jsonl"))?;
    f.write_all(line.as_bytes())?;
    f.sync_all()
}

/// A temporary file in the same folder (a dot name, never read as an inbox entry), synced, then
/// renamed over `path`. Mode 0600 on Unix.
fn write_atomic(path: &Path, bytes: &[u8]) -> io::Result<()> {
    let dir = path.parent().ok_or_else(|| io::Error::other("no folder"))?;
    let tmp = dir.join(format!(".{}.tmp", random_hex()));
    let r = (|| {
        let mut o = OpenOptions::new();
        o.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut o, 0o600);
        let mut f = o.open(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        fs::rename(&tmp, path)
    })();
    if r.is_err() {
        let _ = fs::remove_file(&tmp);
    }
    r
}

fn sync_dir(_dir: &Path) {
    #[cfg(unix)]
    if let Ok(f) = File::open(_dir) {
        let _ = f.sync_all();
    }
}

fn exists(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok()
}

fn is_empty_dir(p: &Path) -> bool {
    fs::symlink_metadata(p).is_ok_and(|m| m.is_dir()) && fs::read_dir(p).is_ok_and(|mut rd| rd.next().is_none())
}

/// 16 hex characters that differ per call and per process (names of our own temporary files).
fn random_hex() -> String {
    use std::sync::atomic::{AtomicU64, Ordering};
    static N: AtomicU64 = AtomicU64::new(0);
    let t = SystemTime::now().duration_since(UNIX_EPOCH).map(|d| d.as_nanos()).unwrap_or(0);
    let seed = format!("{t}/{}/{}/{:p}", std::process::id(), N.fetch_add(1, Ordering::Relaxed), &N);
    sha256_hex(seed.as_bytes())[..16].to_owned()
}

fn json_str(s: &str) -> String {
    let mut o = String::with_capacity(s.len() + 2);
    o.push('"');
    for c in s.chars() {
        match c {
            '"' => o.push_str("\\\""),
            '\\' => o.push_str("\\\\"),
            '\n' => o.push_str("\\n"),
            '\r' => o.push_str("\\r"),
            '\t' => o.push_str("\\t"),
            c if (c as u32) < 0x20 => o.push_str(&format!("\\u{:04x}", c as u32)),
            c => o.push(c),
        }
    }
    o.push('"');
    o
}

/// Days since 1970-01-01 to (year, month, day), proleptic Gregorian (H. Hinnant's algorithm).
fn civil(days: i64) -> (i64, u32, u32) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = (if mp < 10 { mp + 3 } else { mp - 9 }) as u32;
    (yoe + era * 400 + i64::from(m <= 2), m, d)
}

fn parts(t: SystemTime) -> (i64, u32, u32, u64, u64, u64) {
    let secs = t.duration_since(UNIX_EPOCH).map(|d| d.as_secs()).unwrap_or(0);
    let (y, m, d) = civil((secs / 86_400) as i64);
    let s = secs % 86_400;
    (y, m, d, s / 3600, s % 3600 / 60, s % 60)
}

/// `2026-11-29T07:12:11Z`.
pub fn rfc3339(t: SystemTime) -> String {
    let (y, m, d, hh, mm, ss) = parts(t);
    format!("{y:04}-{m:02}-{d:02}T{hh:02}:{mm:02}:{ss:02}Z")
}

/// `20261129T071211Z`: the suffix of a kept old folder.
pub fn stamp(t: SystemTime) -> String {
    let (y, m, d, hh, mm, ss) = parts(t);
    format!("{y:04}{m:02}{d:02}T{hh:02}{mm:02}{ss:02}Z")
}

// ---- SHA-256 (FIPS 180-4), std only -------------------------------------------------------------

const K: [u32; 64] = [
    0x428a2f98, 0x71374491, 0xb5c0fbcf, 0xe9b5dba5, 0x3956c25b, 0x59f111f1, 0x923f82a4, 0xab1c5ed5, 0xd807aa98, 0x12835b01, 0x243185be, 0x550c7dc3, 0x72be5d74, 0x80deb1fe, 0x9bdc06a7, 0xc19bf174, 0xe49b69c1, 0xefbe4786, 0x0fc19dc6, 0x240ca1cc, 0x2de92c6f, 0x4a7484aa, 0x5cb0a9dc, 0x76f988da, 0x983e5152, 0xa831c66d, 0xb00327c8, 0xbf597fc7, 0xc6e00bf3, 0xd5a79147, 0x06ca6351, 0x14292967, 0x27b70a85, 0x2e1b2138, 0x4d2c6dfc, 0x53380d13, 0x650a7354, 0x766a0abb, 0x81c2c92e, 0x92722c85, 0xa2bfe8a1, 0xa81a664b, 0xc24b8b70, 0xc76c51a3, 0xd192e819, 0xd6990624, 0xf40e3585, 0x106aa070, 0x19a4c116, 0x1e376c08, 0x2748774c, 0x34b0bcb5, 0x391c0cb3, 0x4ed8aa4a, 0x5b9cca4f, 0x682e6ff3, 0x748f82ee, 0x78a5636f, 0x84c87814, 0x8cc70208, 0x90befffa, 0xa4506ceb, 0xbef9a3f7, 0xc67178f2,
];

/// A streaming SHA-256.
pub struct Sha256 {
    h: [u32; 8],
    buf: [u8; 64],
    len: usize,
    total: u64,
}

impl Default for Sha256 {
    fn default() -> Self {
        Sha256::new()
    }
}

impl Sha256 {
    pub fn new() -> Sha256 {
        Sha256 { h: [0x6a09e667, 0xbb67ae85, 0x3c6ef372, 0xa54ff53a, 0x510e527f, 0x9b05688c, 0x1f83d9ab, 0x5be0cd19], buf: [0; 64], len: 0, total: 0 }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.total = self.total.wrapping_add(data.len() as u64);
        while !data.is_empty() {
            let n = (64 - self.len).min(data.len());
            self.buf[self.len..self.len + n].copy_from_slice(&data[..n]);
            self.len += n;
            data = &data[n..];
            if self.len == 64 {
                let block = self.buf;
                self.block(&block);
                self.len = 0;
            }
        }
    }

    pub fn finish(mut self) -> [u8; 32] {
        let bits = self.total.wrapping_mul(8);
        self.update(&[0x80]);
        while self.len != 56 {
            self.update(&[0]);
        }
        self.update(&bits.to_be_bytes());
        let mut out = [0u8; 32];
        for (i, w) in self.h.iter().enumerate() {
            out[i * 4..i * 4 + 4].copy_from_slice(&w.to_be_bytes());
        }
        out
    }

    fn block(&mut self, b: &[u8; 64]) {
        let mut w = [0u32; 64];
        for i in 0..16 {
            w[i] = u32::from_be_bytes([b[i * 4], b[i * 4 + 1], b[i * 4 + 2], b[i * 4 + 3]]);
        }
        for i in 16..64 {
            let s0 = w[i - 15].rotate_right(7) ^ w[i - 15].rotate_right(18) ^ (w[i - 15] >> 3);
            let s1 = w[i - 2].rotate_right(17) ^ w[i - 2].rotate_right(19) ^ (w[i - 2] >> 10);
            w[i] = w[i - 16].wrapping_add(s0).wrapping_add(w[i - 7]).wrapping_add(s1);
        }
        let [mut a, mut bb, mut c, mut d, mut e, mut f, mut g, mut h] = self.h;
        for i in 0..64 {
            let s1 = e.rotate_right(6) ^ e.rotate_right(11) ^ e.rotate_right(25);
            let ch = (e & f) ^ (!e & g);
            let t1 = h.wrapping_add(s1).wrapping_add(ch).wrapping_add(K[i]).wrapping_add(w[i]);
            let s0 = a.rotate_right(2) ^ a.rotate_right(13) ^ a.rotate_right(22);
            let maj = (a & bb) ^ (a & c) ^ (bb & c);
            let t2 = s0.wrapping_add(maj);
            h = g;
            g = f;
            f = e;
            e = d.wrapping_add(t1);
            d = c;
            c = bb;
            bb = a;
            a = t1.wrapping_add(t2);
        }
        for (s, v) in self.h.iter_mut().zip([a, bb, c, d, e, f, g, h]) {
            *s = s.wrapping_add(v);
        }
    }
}

fn hex(b: &[u8]) -> String {
    b.iter().map(|x| format!("{x:02x}")).collect()
}

/// Lowercase hex SHA-256 of `data`.
pub fn sha256_hex(data: &[u8]) -> String {
    let mut h = Sha256::new();
    h.update(data);
    hex(&h.finish())
}

#[cfg(test)]
mod tests;
