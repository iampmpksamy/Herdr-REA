//! The daemon (`run`): one per app home (the `connector.lock` single-instance lock), started
//! detached by `ensure-running` (setsid on Linux; on Windows DETACHED_PROCESS,
//! CREATE_NEW_PROCESS_GROUP, CREATE_BREAKAWAY_FROM_JOB and CREATE_NO_WINDOW, inheriting
//! `\\.\NUL` alone: detach.rs), or in the foreground by an autostart entry. A detached daemon has
//! no console at all (Windows ignores CREATE_NO_WINDOW next to DETACHED_PROCESS), so every console
//! program it starts (`hc connect`, `hc --version`, git) is started with CREATE_NO_WINDOW itself;
//! without it Windows would open a visible console window for that program.
//!
//! It waits for pairing approval when a request is pending, then keeps one session with the Hub:
//! reconnecting with backoff (1, 2, 4, 8, 16, 30, 60 s, ±20%, reset after 60 s online), acting on
//! close codes, and keeping its own link to the local core (reconnected 0.5 s to 30 s). It polls
//! policy.json and the inbox every 500 ms (the kill switch acts within 2 s), and on SIGTERM,
//! SIGINT, SIGHUP (Windows: close, logoff, shutdown, Ctrl-C), `stop`, `disable` or remote access
//! turned off it shuts down gracefully: bye, leases cleared, close 1000, lock released, within
//! 3 s. It never kills a terminal.
//!
//! Exit status of `run`: 0 when it stopped normally (stop, signal, remote access off, revoked,
//! nothing to do), [`EXIT_STOPPED`] when it stopped on purpose and needs the user (auth_required,
//! server_identity_changed, identity_conflict, update_needed, an unconfirmed revocation, no core,
//! no key; status.json says which), 1 for an unexpected failure. The systemd unit does not
//! restart [`EXIT_STOPPED`] (`RestartPreventExitStatus`).

use crate::audit::{Audit, Line};
use crate::core_link::{CoreApi, CoreConnector, EventSource, HcConnector, LocalCore};
use crate::http::HubUrl;
use crate::keystore::{CfAccess, Keys, Slot};
use crate::link::{self, Control, CoreMsg, CoreSlot, Ended, LinkSettings, SessionCtx};
use crate::paths::{self, Home};
use crate::state::DeviceFile;
use crate::status::{DeviceView, HubView, State, Status, StatusWriter};
use crate::{autostart, pairing, policy, tls};
use anyhow::{Context, Result};
use rea_protocol::hc::EventItem;
use rea_protocol::limits;
use rea_protocol::wire_connector::{OpDedupe, close, reason};
use serde::Deserialize;
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicU32;
use std::sync::{Arc, Mutex, RwLock};
use std::time::{Duration, Instant};
use tokio::sync::{mpsc, watch};

/// `run` stopped on purpose and needs the user; autostart must not restart it.
pub const EXIT_STOPPED: i32 = 3;

// ---- the single-instance lock -----------------------------------------------------------------

/// `connector.lock`, held for the daemon's lifetime (it holds the daemon's pid).
pub struct Lock {
    _file: std::fs::File,
}

/// Windows: the one byte of `connector.lock` that is locked, far past the pid at its start. A lock
/// on Windows is mandatory for the range it covers, and std's `try_lock` covers the whole file, so
/// no other handle could read the pid while the daemon ran: `status` and `ensure-running` said
/// pid 0 (S17's first Windows run, `the_lock_admits_one_daemon_per_home`). Locking past the end of
/// a file is allowed; 1 GiB (SQLite's lock bytes sit there too) also fits a FAT32 volume. An older
/// connector's whole-file lock still overlaps this byte, so the two exclude each other.
#[cfg(windows)]
const LOCK_BYTE: u64 = 0x4000_0000;

/// Takes the single-instance lock on `f` without waiting: on Linux the whole file (flock, which
/// leaves the file readable), on Windows [`LOCK_BYTE`].
#[cfg(not(windows))]
fn try_lock(f: &std::fs::File) -> Result<(), std::fs::TryLockError> {
    f.try_lock()
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn try_lock(f: &std::fs::File) -> Result<(), std::fs::TryLockError> {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Foundation::{ERROR_IO_PENDING, ERROR_LOCK_VIOLATION};
    use windows_sys::Win32::Storage::FileSystem::LockFile;
    // SAFETY: the handle belongs to `f`, which outlives the call; LockFile takes no pointers.
    if unsafe { LockFile(f.as_raw_handle() as _, LOCK_BYTE as u32, (LOCK_BYTE >> 32) as u32, 1, 0) } != 0 {
        return Ok(());
    }
    // As std's own `try_lock` reads LockFileEx's answer.
    let e = std::io::Error::last_os_error();
    match e.raw_os_error() {
        Some(c) if c == ERROR_LOCK_VIOLATION as i32 || c == ERROR_IO_PENDING as i32 => Err(std::fs::TryLockError::WouldBlock),
        _ => Err(std::fs::TryLockError::Error(e)),
    }
}

/// Releases what [`try_lock`] took (closing the file releases it as well).
#[cfg(not(windows))]
fn unlock(f: &std::fs::File) {
    let _ = f.unlock();
}

#[cfg(windows)]
#[allow(unsafe_code)]
fn unlock(f: &std::fs::File) {
    use std::os::windows::io::AsRawHandle;
    use windows_sys::Win32::Storage::FileSystem::UnlockFile;
    // SAFETY: the handle belongs to `f`, which outlives the call; UnlockFile takes no pointers.
    unsafe { UnlockFile(f.as_raw_handle() as _, LOCK_BYTE as u32, (LOCK_BYTE >> 32) as u32, 1, 0) };
}

/// Released as the daemon ends (and by the system if it dies): explicitly, so a `stop` waiting
/// for the lock sees it free at once on Windows too.
impl Drop for Lock {
    fn drop(&mut self) {
        unlock(&self._file);
    }
}

impl Lock {
    /// Ok(None): another daemon of this home holds it. A `status` or `stop` that probes the
    /// lock ([`Lock::holder`]) holds it for an instant, so a busy lock is retried for 250 ms
    /// before this daemon believes another one runs.
    pub fn acquire(home: &Home) -> Result<Option<Lock>> {
        let mut f = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(home.lock()).context("cannot open connector.lock")?;
        let deadline = Instant::now() + Duration::from_millis(250);
        loop {
            match try_lock(&f) {
                Ok(()) => {
                    let _ = f.set_len(0);
                    let _ = write!(f, "{}", std::process::id());
                    return Ok(Some(Lock { _file: f }));
                }
                Err(std::fs::TryLockError::WouldBlock) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(10)),
                Err(std::fs::TryLockError::WouldBlock) => return Ok(None),
                Err(std::fs::TryLockError::Error(e)) => return Err(e).context("cannot lock connector.lock"),
            }
        }
    }

    /// The running daemon's pid, if one holds the lock (0 when its pid cannot be read: a daemon
    /// that has not written it yet, or an older one that locks the whole file on Windows).
    pub fn holder(home: &Home) -> Option<u32> {
        let f = std::fs::OpenOptions::new().read(true).write(true).open(home.lock()).ok()?;
        match try_lock(&f) {
            Ok(()) => {
                unlock(&f);
                None
            }
            Err(_) => Some(std::fs::read_to_string(home.lock()).ok().and_then(|s| s.trim().parse().ok()).unwrap_or(0)),
        }
    }
}

/// Starts `<this exe> run --home <home> --session <session> [--hc <hc>]` detached, without
/// waiting for it. stdin, stdout and stderr are null; HC_TERMINAL_ID and HC_SOCKET are removed.
/// On Windows the daemon holds no handle of its caller's: `detach::spawn` lets it inherit
/// `\\.\NUL` alone (std's `Command` passes every inheritable handle, so the daemon held this
/// command's output pipes and a caller reading them to their end waited until the daemon ended:
/// S17, ci-connector run 46112286738). On Linux it holds none of its caller's stdin, stdout or
/// stderr: descriptors 0-2 become /dev/null and every descriptor std opens is close-on-exec, but a
/// descriptor of 3 or more that a caller passed to this command without close-on-exec still
/// reaches the daemon (not closed here; node, std and the desktop set close-on-exec on them).
#[allow(unsafe_code)]
pub fn spawn_detached(home: &Home, session: &str, hc: Option<&Path>) -> Result<u32> {
    use std::ffi::OsStr;
    let exe = std::env::current_exe().context("cannot find this program")?;
    let mut args = vec![OsStr::new("run"), OsStr::new("--home"), home.app_home.as_os_str(), OsStr::new("--session"), OsStr::new(session)];
    if let Some(h) = hc {
        args.extend([OsStr::new("--hc"), h.as_os_str()]);
    }
    #[cfg(unix)]
    {
        use std::os::unix::process::CommandExt;
        let mut cmd = std::process::Command::new(exe);
        cmd.args(&args).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        cmd.env_remove("HC_TERMINAL_ID").env_remove("HC_SOCKET").current_dir(&home.dir);
        // SAFETY: setsid is async-signal-safe and touches no memory of the parent.
        unsafe {
            cmd.pre_exec(|| if libc::setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
        }
        Ok(cmd.spawn().context("cannot start the connector daemon")?.id())
    }
    #[cfg(windows)]
    {
        use windows_sys::Win32::System::Threading::{CREATE_BREAKAWAY_FROM_JOB, CREATE_NEW_PROCESS_GROUP, CREATE_NO_WINDOW, DETACHED_PROCESS};
        // CREATE_NO_WINDOW does nothing next to DETACHED_PROCESS (Windows ignores it): the daemon
        // has no console, and gives each console program it starts CREATE_NO_WINDOW itself
        // (rea_protocol::hc, core_link.rs, git.rs, files/mod.rs). Kept so the flags stay those the Windows
        // runs and scripts/ci/job-survival.ps1 used.
        let flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW;
        let remove =["HC_TERMINAL_ID", "HC_SOCKET"];
        crate::detach::spawn(&exe, &args, &home.dir, &remove, flags | CREATE_BREAKAWAY_FROM_JOB)
            // A job that forbids breakaway: start without it (the job may then end us with it).
            .or_else(|_| crate::detach::spawn(&exe, &args, &home.dir, &remove, flags))
            .context("cannot start the connector daemon")
    }
}

// ---- backoff -----------------------------------------------------------------------------------

/// A delay with ±`pct`% jitter; `unit` is uniform in [-1, 1].
pub fn jittered(base_ms: u64, pct: u64, unit: f64) -> Duration {
    let j = (base_ms as f64) * (pct as f64 / 100.0) * unit.clamp(-1.0, 1.0);
    Duration::from_millis(((base_ms as f64) + j).max(0.0) as u64)
}

fn unit() -> f64 {
    rand::random::<f64>() * 2.0 - 1.0
}

/// Hub reconnect backoff: 1, 2, 4, 8, 16, 30, 60 s with ±20% jitter.
#[derive(Debug, Default)]
pub struct Backoff {
    attempt: usize,
}

impl Backoff {
    pub fn next(&mut self, unit: f64) -> Duration {
        let base = limits::BACKOFF_S[self.attempt.min(limits::BACKOFF_S.len() - 1)] * 1000;
        self.attempt += 1;
        jittered(base, limits::BACKOFF_JITTER_PCT, unit)
    }

    pub fn reset(&mut self) {
        self.attempt = 0;
    }

    /// After a session: reset when it was online for 60 s or more.
    pub fn after(&mut self, online_for: Option<Duration>) {
        if online_for.is_some_and(|d| d >= Duration::from_millis(limits::BACKOFF_RESET_MS)) {
            self.reset();
        }
    }
}

// ---- the policy and inbox watcher -----------------------------------------------------------

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct InboxCmd {
    cmd: String,
    #[serde(default)]
    dry_run: Option<bool>,
    /// `prefs-resolve`: the key and the side kept (`server` or `local`).
    #[serde(default)]
    key: Option<String>,
    #[serde(default, rename = "use")]
    use_: Option<String>,
    /// `prefs-resolve`: the CLI's request id (hex), under which the outcome is noted.
    #[serde(default)]
    id: Option<String>,
}

/// Writes a command to the daemon's inbox (CLI side): `inbox/<random>.json`, atomically.
pub fn post_inbox(home: &Home, cmd: &str, dry_run: Option<bool>) -> Result<()> {
    home.ensure()?;
    let mut v = serde_json::json!({"cmd": cmd});
    if let Some(d) = dry_run {
        v["dry_run"] = d.into();
    }
    paths::write_json(&home.inbox_dir().join(format!("{}.json", paths::random_hex(16))), &v)
}

/// `prefs resolve` while the daemon runs: `{cmd:'prefs-resolve', key, use, id}` in the inbox.
/// Returns the request id: the daemon notes the outcome under it in status.json
/// (`prefs_resolved`).
pub fn post_prefs_resolve(home: &Home, key: &str, use_: crate::prefs::Use) -> Result<String> {
    home.ensure()?;
    let id = paths::random_hex(8);
    let v = serde_json::json!({"cmd": "prefs-resolve", "key": key, "use": use_.as_str(), "id": id});
    paths::write_json(&home.inbox_dir().join(format!("{}.json", paths::random_hex(16))), &v)?;
    Ok(id)
}

/// A request id as the CLI writes it (hex, 32 characters at most).
fn request_id(id: Option<String>) -> Option<String> {
    id.filter(|i| !i.is_empty() && i.len() <= 32 && i.bytes().all(|b| b.is_ascii_hexdigit()))
}

fn read_inbox(home: &Home) -> Vec<Control> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(home.inbox_dir()) else { return out };
    let mut files: Vec<PathBuf> = rd.filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.extension().is_some_and(|x| x == "json") && !p.file_name().is_some_and(|n| n.to_string_lossy().starts_with('.'))).collect();
    files.sort();
    for f in files.into_iter().take(64) {
        let cmd = paths::read_json::<InboxCmd>(&f, 4096).ok().flatten();
        let _ = std::fs::remove_file(&f);
        let Some(cmd) = cmd else { continue };
        out.push(match cmd.cmd.as_str() {
            "sync-now" => Control::SyncNow,
            "stop" => Control::Shutdown(reason::BYE_STOP),
            "rotate" => Control::Rotate,
            "repair" => Control::Repair { dry_run: cmd.dry_run.unwrap_or(false) },
            "prefs-resolve" => match (cmd.key.filter(|k| rea_protocol::prefs::is_settings_key(k)), cmd.use_.as_deref().and_then(crate::prefs::Use::parse)) {
                (Some(key), Some(use_)) => Control::PrefsResolve { key, use_, id: request_id(cmd.id) },
                _ => continue,
            },
            _ => continue,
        });
    }
    out
}

/// Polls policy.json, the desktop's settings.json (shared preferences edited here) and the inbox
/// every 500 ms.
pub async fn watch_files(home: Home, tx: mpsc::Sender<Control>) {
    let mut last = serde_json::to_value(policy::effective(&home)).unwrap_or_default();
    let mut settings = crate::prefs::signature(&home);
    let mut tick = tokio::time::interval(Duration::from_millis(limits::POLICY_POLL_MS));
    loop {
        tick.tick().await;
        let p = policy::effective(&home);
        let v = serde_json::to_value(&p).unwrap_or_default();
        if v != last {
            last = v;
            if tx.send(Control::Policy(Box::new(p))).await.is_err() {
                return;
            }
        }
        let s = crate::prefs::signature(&home);
        if s != settings {
            settings = s;
            if tx.send(Control::Settings).await.is_err() {
                return;
            }
        }
        for c in read_inbox(&home) {
            if tx.send(c).await.is_err() {
                return;
            }
        }
    }
}

/// SIGTERM, SIGINT, SIGHUP (Windows: close, logoff, shutdown, Ctrl-C) → graceful shutdown.
async fn watch_signals(tx: mpsc::Sender<Control>) {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{SignalKind, signal};
        let (Ok(mut term), Ok(mut int), Ok(mut hup)) = (signal(SignalKind::terminate()), signal(SignalKind::interrupt()), signal(SignalKind::hangup())) else { return };
        tokio::select! {
            _ = term.recv() => {}
            _ = int.recv() => {}
            _ = hup.recv() => {}
        }
    }
    #[cfg(windows)]
    {
        use tokio::signal::windows::{ctrl_c, ctrl_close, ctrl_logoff, ctrl_shutdown};
        let (Ok(mut a), Ok(mut b), Ok(mut c), Ok(mut d)) = (ctrl_c(), ctrl_close(), ctrl_logoff(), ctrl_shutdown()) else { return };
        tokio::select! {
            _ = a.recv() => {}
            _ = b.recv() => {}
            _ = c.recv() => {}
            _ = d.recv() => {}
        }
    }
    let _ = tx.send(Control::Shutdown(reason::BYE_SIGNAL)).await;
}

// ---- the core supervisor ------------------------------------------------------------------------

/// Keeps the core link up: connect (backoff 0.5 s to 30 s), subscribe, forward lines, report
/// Up/Down. Lines the session does not read in time are dropped and reported as Overflow.
pub async fn supervise<K: CoreConnector>(connector: Arc<K>, slot: CoreSlot<K::Core>, tx: mpsc::Sender<CoreMsg<K::Core>>, mut stop: watch::Receiver<bool>) {
    let mut delay = limits::CORE_BACKOFF_MIN_MS;
    let mut was_up = false;
    loop {
        if *stop.borrow() {
            return;
        }
        let up = match connector.connect().await {
            Ok(c) => match c.subscribe().await {
                Ok((events, _)) => Some((LocalCore::new(c), events)),
                Err(e) => {
                    crate::warn!("events.subscribe failed: {e:#}");
                    None
                }
            },
            Err(e) => {
                crate::warn!("cannot reach the local core: {e:#}");
                None
            }
        };
        if let Some((core, mut events)) = up {
            delay = limits::CORE_BACKOFF_MIN_MS;
            *slot.write().unwrap_or_else(|e| e.into_inner()) = Some(core.clone());
            crate::info!("core link up");
            if was_up {
                let _ = tx.try_send(CoreMsg::Up(core.clone()));
            }
            was_up = true;
            let mut overflow = false;
            loop {
                tokio::select! {
                    item = events.next() => match item {
                        Some(EventItem::Line(l)) => {
                            if overflow {
                                if tx.try_send(CoreMsg::Overflow).is_ok() {
                                    overflow = false;
                                }
                            } else if tx.try_send(CoreMsg::Line(l)).is_err() {
                                overflow = true;
                            }
                        }
                        _ => break,
                    },
                    _ = stop.changed() => return,
                }
            }
            *slot.write().unwrap_or_else(|e| e.into_inner()) = None;
            crate::warn!("core link down");
            if tx.try_send(CoreMsg::Down).is_err() {
                let _ = tokio::time::timeout(Duration::from_secs(1), tx.send(CoreMsg::Down)).await;
            }
        }
        let wait = jittered(delay, limits::BACKOFF_JITTER_PCT, unit());
        delay = (delay * 2).min(limits::CORE_BACKOFF_MAX_MS);
        tokio::select! {
            _ = tokio::time::sleep(wait) => {}
            _ = stop.changed() => return,
        }
    }
}

// ---- the daemon -------------------------------------------------------------------------------

pub struct DaemonArgs {
    pub home: Home,
    pub session: String,
    pub hc: Option<PathBuf>,
}

/// How long to wait before the next session, or None to stop.
enum Next {
    After(Duration),
    Stop,
}

/// `run`: the daemon's whole life. Returns the process exit code.
pub async fn run(args: DaemonArgs) -> i32 {
    let home = args.home.clone();
    if let Err(e) = home.ensure() {
        eprintln!("herdr-rea-connector: {e:#}");
        return 1;
    }
    let _lock = match Lock::acquire(&home) {
        Ok(Some(l)) => l,
        Ok(None) => return 0,
        Err(e) => {
            eprintln!("herdr-rea-connector: {e:#}");
            return 1;
        }
    };
    crate::log::init(&home);
    crate::info!("daemon {} started (pid {})", crate::VERSION, std::process::id());
    let audit = Arc::new(Audit::new(&home));
    let mut status = StatusWriter::new(&home, Status::load(&home).unwrap_or_else(|| Status::new(State::Local)));
    let (ctl_tx, mut ctl_rx) = mpsc::channel::<Control>(64);
    tokio::spawn(watch_signals(ctl_tx.clone()));
    tokio::spawn(watch_files(home.clone(), ctl_tx.clone()));
    let code = run_inner(&args, &home, &audit, &mut status, &mut ctl_rx).await;
    crate::info!("daemon stopped");
    code
}

async fn run_inner(args: &DaemonArgs, home: &Home, audit: &Arc<Audit>, status: &mut StatusWriter, ctl_rx: &mut mpsc::Receiver<Control>) -> i32 {
    if DeviceFile::load(home).ok().flatten().is_none() {
        if home.pairing_json().exists() {
            match pairing::collect(home, status, ctl_rx, audit).await {
                pairing::Collected::Approved => {}
                _ => return 0,
            }
        } else {
            status.set(State::Local, None);
            return 0;
        }
    }
    let connector = match crate::core_link::find_hc(args.hc.as_deref()) {
        Ok(hc) => Arc::new(HcConnector { hc, session: args.session.clone() }),
        Err(e) => {
            status.set(State::Error, Some(("no_core", &format!("{e:#}"))));
            return EXIT_STOPPED;
        }
    };
    paired(connector, &args.session, home, audit, status, ctl_rx).await
}

/// The paired daemon: sessions with the Hub until stopped, revoked or refused.
pub async fn paired<K: CoreConnector>(connector: Arc<K>, session: &str, home: &Home, audit: &Arc<Audit>, status: &mut StatusWriter, ctl_rx: &mut mpsc::Receiver<Control>) -> i32 {
    let mut device = match DeviceFile::load(home) {
        Ok(Some(d)) => d,
        _ => {
            status.set(State::Error, Some(("bad_device", "device.json is missing or malformed")));
            return EXIT_STOPPED;
        }
    };
    let mut pol = policy::effective(home);
    if !pol.remote_access {
        status.set(State::Disabled, None);
        return 0;
    }
    let keys = Keys::new(device.key_store, &device.hub_id, home);
    let (url, tls_cfg) = match (HubUrl::parse(&device.hub_url, device.insecure_loopback), tls::client_config(device.ca_file.as_deref().map(Path::new))) {
        (Ok(u), Ok(t)) => (u, t),
        (Err(e), _) => {
            status.set(State::Error, Some(("bad_url", &format!("{e:#}"))));
            return EXIT_STOPPED;
        }
        // The CA file chosen at pairing is gone or unusable (open item 13: code `tls`).
        (_, Err(e)) => {
            status.set(State::Error, Some(("tls", &format!("{e:#}"))));
            return EXIT_STOPPED;
        }
    };
    let settings = LinkSettings { url, tls: tls_cfg, cf_access: CfAccess::load(&keys).await, session: session.to_owned() };
    status.status.hub = Some(HubView { url: device.hub_url.clone(), id: device.hub_id.clone(), name: device.hub_name.clone(), version: String::new(), fpr: device.hub_fpr() });
    status.status.device = Some(DeviceView { id: device.device_id.clone(), name: device.display_name() });
    status.status.machine_id = Some(device.machine_id.clone());
    status.status.fingerprint = None;
    status.status.expires_at = None;

    let slot: CoreSlot<K::Core> = Arc::new(RwLock::new(None));
    let (core_tx, mut core_rx) = mpsc::channel::<CoreMsg<K::Core>>(1024);
    let (stop_tx, stop_rx) = watch::channel(false);
    let sup = tokio::spawn(supervise(connector, slot.clone(), core_tx, stop_rx.clone()));
    // The lease arbiter lives as long as this daemon (expiry and kept channels go on while the
    // Hub link is down); its ticker stops with the supervisor.
    let leases = crate::leases::Arbiter::new(slot.clone(), audit.clone());
    leases.set_control(pol.capabilities.control);
    let ticker = tokio::spawn(crate::leases::run_ticker(leases.clone(), stop_rx));
    let dedupe = Arc::new(Mutex::new(OpDedupe::default()));
    let inflight = Arc::new(AtomicU32::new(0));
    let layout = Arc::new(tokio::sync::Mutex::new(()));
    let answered = Arc::new(crate::answers::Answered::open(home));
    // Uploads under way (S14): they outlive a session, so a link that comes back can finish one
    // (while its folder is still shared). Temporary files a crashed run left are removed now.
    let files = Arc::new(crate::files::Transfers::open(home.uploads_json()));
    // Shared preferences: edits made while the daemon was not running are found now, and what
    // waited for a topic turned off meanwhile (`policy set` while stopped) is dropped (review S12).
    let mut prefs = crate::prefs::Prefs::open(home);
    prefs.policy_changed(&pol);
    prefs_status(status, &mut prefs, audit);
    let mut backoff = Backoff::default();
    let mut auth_failures = 0u32;
    // The Hub refused 'next' on the last try: use 'current' (which offers 'next' again).
    let mut next_refused = false;
    let mut exit = 0;
    // Leases are only ever written while a session is online.
    let mut ever_online = false;
    'sessions: loop {
        // The core first: hello carries its identity.
        if link::current(&slot).is_none() {
            status.status.core = Some("down".into());
            status.set(State::Offline, Some(("core_unavailable", "waiting for the local core")));
            let deadline = Instant::now() + Duration::from_secs(3600);
            while link::current(&slot).is_none() && Instant::now() < deadline {
                tokio::select! {
                    _ = tokio::time::sleep(Duration::from_millis(200)) => {}
                    Some(c) = ctl_rx.recv() => match c {
                        Control::Shutdown(_) => break 'sessions,
                        Control::Policy(p) if !p.remote_access => { status.set(State::Disabled, None); break 'sessions; }
                        Control::Policy(p) => {
                            files.policy_changed(&pol, &p);
                            pol = *p;
                            leases.set_control(pol.capabilities.control);
                            prefs.policy_changed(&pol);
                            prefs_status(status, &mut prefs, audit);
                        }
                        c => offline_prefs(c, &pol, &mut prefs, status, audit),
                    },
                }
            }
            continue;
        }
        // Crash recovery of a rotation: 'next' first (unless the Hub refused it last time), then
        // 'current'. A key in 'next' is never deleted for an unproven refusal: a session on
        // 'current' offers it to the Hub again (device.rotate) and promotes it on rotate.ack.
        let next = keys.key(Slot::Next).await.ok().flatten();
        let using_next = next.is_some() && !next_refused;
        let next_waiting = next.is_some() && !using_next;
        let mut key = match next.filter(|_| using_next) {
            Some(k) => k,
            None => match current_key(home, &keys, audit).await {
                Ok(Some(k)) => k,
                Ok(None) => {
                    status.set(State::AuthRequired, Some(("no_key", "the device key is missing from the key store; pair again")));
                    exit = EXIT_STOPPED;
                    break;
                }
                Err(e) => {
                    status.set(State::Error, Some(("no_secure_store", &format!("{e:#}"))));
                    match wait(Duration::from_secs(30), ctl_rx, &mut pol, &files, &mut prefs, status, audit, Vec::new()).await {
                        true => continue,
                        false => break,
                    }
                }
            },
        };
        status.set(State::Connecting, None);
        // `using_next` after the session: false once 'next' was promoted on a verified welcome.
        let (ended, using_next, leftover) = {
            let mut ctx = SessionCtx {
                home,
                settings: &settings,
                keys: &keys,
                key: &mut key,
                using_next,
                next_waiting,
                device: &mut device,
                policy: &mut pol,
                core_slot: slot.clone(),
                core_rx: &mut core_rx,
                control: &mut *ctl_rx,
                status: &mut *status,
                audit: audit.clone(),
                dedupe: dedupe.clone(),
                inflight: inflight.clone(),
                layout: layout.clone(),
                leases: leases.clone(),
                answered: answered.clone(),
                files: files.clone(),
                prefs: &mut prefs,
                online_since: None,
                leftover: Vec::new(),
            };
            let ended = link::run(&mut ctx).await;
            let online_for = ctx.online_since.map(|t| t.elapsed());
            if online_for.is_some() {
                auth_failures = 0;
                ever_online = true;
            }
            backoff.after(online_for);
            (ended, ctx.using_next, std::mem::take(&mut ctx.leftover))
        };
        crate::info!("session ended: {ended:?}");
        let next = match ended {
            Ended::Shutdown(why) => {
                if why == reason::BYE_REMOTE_ACCESS_OFF {
                    status.set(State::Disabled, None);
                } else {
                    status.set(State::Offline, Some(("stopped", why)));
                }
                Next::Stop
            }
            // Proven: a revocation after the welcome, or one signed over this handshake's nonce.
            Ended::Revoked | Ended::Closed { code: close::REVOKED, .. } => {
                revoke_local(home, &keys, audit).await;
                // That Hub's preferences went with their files: status.json shows none of them
                // (review S12 round 2: its pending count and conflicts stayed until a new pairing).
                // The daemon stops here, so the preferences in memory are never used again.
                status.status.clear_prefs();
                status.set(State::Revoked, None);
                Next::Stop
            }
            // Unproven (TM-02): any TLS-valid endpoint can send it. Nothing is deleted; the
            // connector stops until the user runs `forget` or starts it again.
            Ended::PreAuthClosed { code: close::REVOKED, reason: why } => {
                audit.write(&Line::new("revocation_unconfirmed", "keys_kept").detail(why));
                status.set(State::Revoked, Some(("revoked_unconfirmed", "the Hub refused this computer as revoked before proving its identity; the keys are kept (forget removes them, a restart tries again)")));
                exit = EXIT_STOPPED;
                Next::Stop
            }
            Ended::IdentityChanged(m) => {
                audit.write(&Line::new("hub_identity_refused", "closed").detail(reason::SERVER_IDENTITY_CHANGED));
                status.set(State::AuthRequired, Some((reason::SERVER_IDENTITY_CHANGED, &m)));
                exit = EXIT_STOPPED;
                Next::Stop
            }
            Ended::Closed { code: close::AUTH, reason: why } | Ended::PreAuthClosed { code: close::AUTH, reason: why } => {
                if using_next {
                    // 'next' was refused: 'current' at once. 'next' stays (a refusal before the
                    // welcome proves nothing); the session on 'current' offers it again.
                    next_refused = true;
                    Next::After(Duration::ZERO)
                } else {
                    // The next round tries 'next' first again (the Hub may hold only it).
                    next_refused = false;
                    auth_failures += 1;
                    // The first try plus AUTH_RETRIES retries.
                    if why == reason::CREDENTIAL_EXPIRED || auth_failures > limits::AUTH_RETRIES {
                        status.set(State::AuthRequired, Some((if why.is_empty() { "auth_failed" } else { &why }, "the Hub refused this computer's credential")));
                        exit = EXIT_STOPPED;
                        Next::Stop
                    } else {
                        status.set(State::Offline, Some(("auth_failed", &why)));
                        Next::After(backoff.next(unit()))
                    }
                }
            }
            Ended::Http(404) | Ended::Closed { code: close::DISABLED, .. } | Ended::PreAuthClosed { code: close::DISABLED, .. } => {
                status.set(State::ServerDisabled, None);
                Next::After(Duration::from_millis(limits::DISABLED_RETRY_MS))
            }
            Ended::Closed { code: close::CONFLICT, reason: why } => {
                status.set(State::IdentityConflict, Some((if why.is_empty() { reason::IDENTITY_CONFLICT } else { &why }, "another connection or machine claims this identity")));
                exit = EXIT_STOPPED;
                Next::Stop
            }
            Ended::Closed { code: close::UPGRADE_REQUIRED, .. } => {
                status.set(State::UpdateNeeded, None);
                exit = EXIT_STOPPED;
                Next::Stop
            }
            // The Hub's certificate was refused, or the handshake failed: offline with the code
            // the Ecosystem page explains (open item 13); try again later.
            Ended::Tls { code, message } => {
                status.set(State::Offline, Some((code, &message)));
                Next::After(backoff.next(unit()))
            }
            // 4409, 4426 and the rest before the welcome are unproven: back off and try again.
            other => {
                let msg = format!("{other:?}");
                status.set(State::Offline, Some(("offline", &msg)));
                Next::After(backoff.next(unit()))
            }
        };
        match next {
            Next::Stop => break,
            Next::After(d) => {
                if !wait(d, ctl_rx, &mut pol, &files, &mut prefs, status, audit, leftover).await {
                    if !pol.remote_access {
                        status.set(State::Disabled, None);
                    }
                    break;
                }
            }
        }
    }
    // Leaving: no remote client keeps a lease on this machine's terminals.
    if let Some(core) = link::current(&slot).filter(|_| ever_online) {
        let _ = tokio::time::timeout(Duration::from_secs(2), link::clear_leases(&core)).await;
    }
    leases.shutdown().await;
    // Uploads under way end with the daemon (their temporary files removed, the journal empty).
    files.clear();
    let _ = stop_tx.send(true);
    let _ = tokio::time::timeout(Duration::from_secs(1), ticker).await;
    let _ = tokio::time::timeout(Duration::from_secs(1), sup).await;
    exit
}

/// Waits `d`, or less when told to stop. False: stop (shutdown, or remote access turned off).
/// Shared preferences edited meanwhile are recorded (they wait in `prefs-pending.json`). The
/// commands the last session took and did not handle (`leftover`) come first, in order.
#[allow(clippy::too_many_arguments)]
async fn wait(d: Duration, ctl_rx: &mut mpsc::Receiver<Control>, pol: &mut rea_protocol::wire_connector::LocalPolicy, files: &crate::files::Transfers, prefs: &mut crate::prefs::Prefs, status: &mut StatusWriter, audit: &Audit, leftover: Vec<Control>) -> bool {
    // An edit noticed while a session was dialling (its command waited for the session and went
    // with it) is recorded now.
    if prefs.scan(pol) {
        prefs_status(status, prefs, audit);
    }
    let sleep = tokio::time::sleep(d);
    tokio::pin!(sleep);
    let mut leftover = leftover.into_iter();
    loop {
        let c = match leftover.next() {
            Some(c) => c,
            None => tokio::select! {
                _ = &mut sleep => return true,
                Some(c) = ctl_rx.recv() => c,
            },
        };
        match c {
            Control::Shutdown(_) => return false,
            Control::Policy(p) => {
                // Offline too: uploads under way end when Files went off or the roots changed.
                files.policy_changed(pol, &p);
                *pol = *p;
                if !pol.remote_access {
                    return false;
                }
                prefs.policy_changed(pol);
                prefs_status(status, prefs, audit);
            }
            // Offline: a sync or repair request means "try now".
            Control::SyncNow | Control::Repair { dry_run: false } => return true,
            c => offline_prefs(c, pol, prefs, status, audit),
        }
    }
}

/// status.json's preference fields; what the preferences noted for the audit is written.
fn prefs_status(status: &mut StatusWriter, prefs: &mut crate::prefs::Prefs, audit: &Audit) {
    prefs.audit_events(audit);
    prefs.to_status(&mut status.status);
    status.flush();
}

/// Preference commands while no session runs: edits are recorded, conflicts resolved locally
/// (a `local` choice is published when the link is back).
fn offline_prefs(c: Control, pol: &rea_protocol::wire_connector::LocalPolicy, prefs: &mut crate::prefs::Prefs, status: &mut StatusWriter, audit: &Audit) {
    match c {
        Control::Settings => {
            prefs.scan(pol);
        }
        Control::PrefsResolve { key, use_, id } => {
            let r = prefs.resolve(&key, use_);
            match &r {
                Ok(()) => audit.write(&Line::new("prefs_resolved", use_.as_str()).detail(&key)),
                Err(e) => crate::warn!("prefs resolve: {e}"),
            }
            status.status.note_resolve(id.as_deref(), &key, use_.as_str(), &r);
        }
        _ => return,
    }
    prefs_status(status, prefs, audit);
}

/// The 'current' key. When it is missing but 'pending' holds one, the approval was saved
/// (device.json) and its key promote failed: finish it now.
async fn current_key(home: &Home, keys: &Keys, audit: &Audit) -> Result<Option<rea_protocol::auth::KeyPair>> {
    if let Some(k) = keys.key(Slot::Current).await? {
        return Ok(Some(k));
    }
    if keys.get(Slot::Pending).await?.is_none() {
        return Ok(None);
    }
    keys.promote(Slot::Pending, Slot::Current).await?;
    let _ = paths::remove(&home.pairing_json());
    audit.write(&Line::new("pairing_approved", "ok").detail("key promoted at start"));
    keys.key(Slot::Current).await
}

/// After revocation: keys and device.json deleted, autostart removed (terminals keep running).
pub async fn revoke_local(home: &Home, keys: &Keys, audit: &Audit) {
    let _ = keys.delete_all().await;
    let _ = paths::remove(&home.device_json());
    let _ = paths::remove(&home.pairing_json());
    // Revs of that Hub mean nothing to the next one: a new pairing starts its preferences afresh.
    let _ = paths::remove(&home.prefs_applied_json());
    let _ = paths::remove(&home.prefs_pending_json());
    let _ = autostart::disable(home);
    audit.write(&Line::new("device_revoked", "ok"));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn backoff_steps_jitter_and_reset() {
        let mut b = Backoff::default();
        let plain: Vec<u64> = (0..9).map(|_| b.next(0.0).as_millis() as u64).collect();
        assert_eq!(plain, vec![1000, 2000, 4000, 8000, 16000, 30000, 60000, 60000, 60000]);
        b.after(Some(Duration::from_secs(59)));
        assert_eq!(b.next(0.0), Duration::from_secs(60), "under 60 s online: no reset");
        b.after(Some(Duration::from_secs(60)));
        assert_eq!(b.next(0.0), Duration::from_secs(1));
        let mut b = Backoff::default();
        assert_eq!(b.next(1.0), Duration::from_millis(1200));
        let mut b = Backoff::default();
        assert_eq!(b.next(-1.0), Duration::from_millis(800));
        for _ in 0..1000 {
            let d = jittered(30_000, 20, unit());
            assert!((24_000..=36_000).contains(&(d.as_millis() as u64)));
        }
    }

    #[test]
    fn the_inbox_takes_known_commands_only() {
        let home = Home::resolve(Some(&std::env::temp_dir().join(format!("rea-conn-inbox-{}", paths::random_hex(4)))));
        post_inbox(&home, "sync-now", None).unwrap();
        post_inbox(&home, "repair", Some(true)).unwrap();
        post_inbox(&home, "exec", None).unwrap();
        std::fs::write(home.inbox_dir().join("x.json"), "{\"cmd\":\"stop\",\"extra\":1}").unwrap();
        let got = read_inbox(&home);
        assert_eq!(got.len(), 2, "{got:?}");
        assert!(got.iter().any(|c| matches!(c, Control::SyncNow)));
        assert!(got.iter().any(|c| matches!(c, Control::Repair { dry_run: true })));
        assert!(std::fs::read_dir(home.inbox_dir()).unwrap().next().is_none(), "every file is consumed");
        std::fs::remove_dir_all(&home.app_home).unwrap();
    }

    #[test]
    fn the_lock_admits_one_daemon_per_home() {
        let home = Home::resolve(Some(&std::env::temp_dir().join(format!("rea-conn-lock-{}", paths::random_hex(4)))));
        home.ensure().unwrap();
        assert!(Lock::holder(&home).is_none());
        let l = Lock::acquire(&home).unwrap().unwrap();
        assert!(Lock::acquire(&home).unwrap().is_none());
        // Another handle reads the pid while the lock is held (S17's first Windows run: a
        // whole-file lock made it unreadable there, and status said pid 0).
        assert_eq!(std::fs::read_to_string(home.lock()).unwrap().trim(), std::process::id().to_string());
        assert_eq!(Lock::holder(&home), Some(std::process::id()));
        drop(l);
        assert!(Lock::holder(&home).is_none());
        std::fs::remove_dir_all(&home.app_home).unwrap();
    }
}
