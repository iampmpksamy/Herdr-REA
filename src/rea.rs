//! OpTermix (until 0.8.0 "Herdr REA"): the identity of this build, kept in one place.
//!
//! OpTermix is a distinct, independently installed product built from the Apache-2.0
//! herdr-app source. It is not an official Herdr release. It keeps its own home folder and its
//! own herdr-core session so it can run beside an installed official Herdr without reading,
//! changing or stopping it.
//!
//! HERDR REA M09 (S1): every name the rename touches is here, with its 0.8.0 value beside it
//! (`LEGACY_*`). S2 moved the home folder (`app_home_folder`), S4 renamed the binaries
//! (`CONNECTOR`), S5 switched the visible name and the window app id (`shown_product`,
//! `window_app_id`). The `LEGACY_*` values stay for the migrations and notices only. Kept
//! identifiers (`CORE_SESSION`, keyring names, env vars, wire names) never change. `connector/src/paths.rs` and `scripts/name-check.mjs` mirror these values.

/// The product name: window title, taskbar, About, `--version`, messages.
pub const PRODUCT: &str = "OpTermix";
/// The name 0.8.0 and earlier shipped under, for notices about an old install (M1: "close the
/// old window to finish the move"). The move's notices come from `optermix_migrate`, which
/// names it itself; the identity test checks that the two agree.
#[allow(dead_code)] // HERDR REA M09 (S5): no longer shown; kept for the migration test
pub const LEGACY_PRODUCT: &str = "Herdr REA"; // name-check: keep (the 0.8.0 name, for migration notices)
/// The folder under `~/.config` (or `$XDG_CONFIG_HOME`) holding settings, layouts, keys and mods.
pub const HOME_FOLDER: &str = "optermix";
/// The 0.8.0 home folder: the one-time move (M1) reads it, and it stays the fallback while a
/// move is impossible.
pub const LEGACY_HOME_FOLDER: &str = "herdr-rea"; // name-check: keep (0.8.0 home, M1 migration)
/// The window class / app id the OS groups windows by (taskbar, dock), and the Linux `.desktop`
/// id and icon name. The owner chose `optermix` over a reverse-DNS id (2026-11-29).
pub const APP_ID: &str = "optermix";
/// The 0.8.0 window class / app id (pinned dock launchers of 0.8.0 point to it). Only the
/// identity test names it: 0.9.0 sets `APP_ID`, and the deb installs no `herdr-rea.desktop`.
#[allow(dead_code)] // HERDR REA M09 (S5): recorded for the migration docs and tests
pub const LEGACY_APP_ID: &str = "herdr-rea"; // name-check: keep (0.8.0 app id)
/// The herdr-core session (`HC_SESSION`) used unless one is set: its own core process, terminals
/// and state directory, separate from the default session an official Herdr or `hc` in a shell
/// uses. Kept from 0.8.0 on purpose: renaming it would orphan running terminals.
pub const CORE_SESSION: &str = "herdr-rea"; // name-check: keep (core session, owner decision)

/// The name the app shows: window title, taskbar, `--version`. HERDR REA M09 (S5): `PRODUCT`;
/// the packaging check of `--version` (`scripts/package-linux.py`) accepts only this name.
pub const fn shown_product() -> &'static str {
    PRODUCT
}

/// The home folder name the app resolves. HERDR REA M09 (S2): the new folder; the 0.8.0 one is
/// moved there once by [`migrate_home`] (with the pinned home tag), and used in place while that
/// move is deferred (`mods::app_dir`).
pub const fn app_home_folder() -> &'static str {
    HOME_FOLDER
}

/// HERDR REA M09 (S2): what the one-time home move found or did at this start.
static HOME_MOVE: std::sync::OnceLock<optermix_migrate::Report> = std::sync::OnceLock::new();

/// Whether an old window answers on a control socket (`control.rs` serves it): std's Unix
/// socket, `uds_windows` on Windows (std has none there).
fn old_window_answers(sock: &std::path::Path) -> Option<bool> {
    #[cfg(windows)]
    {
        Some(uds_windows::UnixStream::connect(sock).is_ok())
    }
    #[cfg(not(windows))]
    {
        optermix_migrate::socket_answers(sock)
    }
}

/// HERDR REA M09 (S2, design M1): moves the 0.8.0 home folder to the new one, first thing in
/// `main` when the window is launched, before any thread, the control socket or the core.
/// Only the default home moves (`HERDR_APP_HOME` is used as given). While the move is deferred
/// (an old window is open, the old connector does not stop, a failure rolled back) the old folder
/// is used in place, and this window keeps any other start from moving it under it.
pub fn migrate_home() {
    // The shared crate moves exactly the folders this identity names.
    debug_assert_eq!((optermix_migrate::HOME_FOLDER, optermix_migrate::LEGACY_HOME_FOLDER), (app_home_folder(), LEGACY_HOME_FOLDER));
    let opts = optermix_migrate::Options { window_alive: old_window_answers, ..optermix_migrate::Options::new("herdr-app", env!("CARGO_PKG_VERSION")) };
    let mut report = optermix_migrate::migrate(&optermix_migrate::Env::from_process(), &opts);
    report.hold_in_use();
    if let Some(notice) = report.notice() {
        eprintln!("herdr-app: {notice}");
    }
    let _ = HOME_MOVE.set(report);
}

/// The notice of the home move at this start, if any, into the log (after logging starts).
pub fn log_home_move() {
    if let Some(r) = HOME_MOVE.get()
        && let Some(notice) = r.notice()
    {
        if r.is_deferred() { tracing::warn!("{notice}") } else { tracing::info!("{notice}") }
    }
}

/// HERDR REA M09 (S2, design M1 step 3): the home-move notice for the person, as a toast in the
/// first window that opens (stderr and the log reach nobody when the window is launched from the
/// menu): the text and the toast level. Given once per process.
pub fn take_home_move_toast() -> Option<(String, &'static str)> {
    static GIVEN: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
    let r = HOME_MOVE.get()?;
    let notice = r.notice()?;
    if GIVEN.swap(true, std::sync::atomic::Ordering::SeqCst) {
        return None;
    }
    Some((notice, if r.is_deferred() { "warning" } else { "info" }))
}

/// HERDR REA M09 (S2, design M1 step 3): a bare launch that only raises the window already open
/// on the old folder (an old 0.8.0 window, which cannot show this start's notice) while the move
/// waits for that window: the person is told outside it. Linux: a desktop notification through
/// `notify-send`, when it is installed (best effort, not waited for). Other OSes: stderr only
/// (recorded as a deviation in the M09 plan).
pub fn notify_move_waits_for_old_window() {
    use optermix_migrate::{Deferred, Outcome};
    let Some(r) = HOME_MOVE.get() else { return };
    if !matches!(r.outcome, Outcome::Deferred(Deferred::OldWindowOpen | Deferred::WindowUnknown)) {
        return;
    }
    let Some(notice) = r.notice() else { return };
    #[cfg(target_os = "linux")]
    {
        use std::process::{Command, Stdio};
        let _ = Command::new("notify-send").arg(PRODUCT).arg(&notice).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn();
    }
    #[cfg(not(target_os = "linux"))]
    let _ = notice;
}

/// The window app id the app sets (`HERDR_APP_ID` overrides it): Wayland app_id and X11 class.
/// HERDR REA M09 (S5): `APP_ID`, matching the deb's `optermix.desktop` (`StartupWMClass`) and
/// icon name, so the dock groups the window with its launcher.
pub const fn window_app_id() -> &'static str {
    APP_ID
}

/// The folder holding the herdr-core an installed OpTermix ships with:
/// `core\` beside the app's executable, when it exists.
pub fn bundled_core_dir() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.join("core");
    dir.is_dir().then_some(dir)
}

/// HERDR REA M09: the connector's program name from 0.9.0 (without `.exe`).
pub const CONNECTOR_NAME: &str = "optermix-connector";
/// The 0.8.0 connector's program name: 0.8.0 autostart entries and the compat links name it.
#[allow(dead_code)] // HERDR REA M09: the desktop only names it in tests; the connector and packages use it
pub const LEGACY_CONNECTOR_NAME: &str = "herdr-rea-connector"; // name-check: keep (0.8.0 binary, autostart migration)

/// HERDR REA M08: the connector's program file, installed beside the app's executable.
/// HERDR REA M09 (S4): the 0.9.0 name. The deb also keeps `/usr/bin/herdr-rea-connector` and
/// `/opt/herdr-rea/herdr-rea-connector` as links for one release; the MSI, ZIP and TAR do not.
pub const CONNECTOR: &str = if cfg!(windows) { "optermix-connector.exe" } else { CONNECTOR_NAME };

/// HERDR REA M08: the connector (`CONNECTOR`) beside the app's executable, when it is there
/// (MSI, ZIP, DEB, TAR and the m06-gui.sh run layout all put it there).
pub fn connector_path() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let path = exe.parent()?.join(CONNECTOR);
    path.is_file().then_some(path)
}

/// `first` (in order, once each), then the rest of `path` without them.
fn path_with_first(first: &[std::path::PathBuf], path: &std::ffi::OsStr) -> Option<std::ffi::OsString> {
    let mut dirs: Vec<std::path::PathBuf> = Vec::new();
    for dir in first {
        if !dirs.contains(dir) {
            dirs.push(dir.clone());
        }
    }
    dirs.extend(std::env::split_paths(path).filter(|d| !first.contains(d)));
    std::env::join_paths(dirs).ok()
}

/// Selects OpTermix's own core session when the environment names none, and
/// puts the bundled core's folder first on PATH so `hc` in its terminals and
/// agents is the same core. Called first thing in `main`, before any thread
/// starts or `hc` is spawned (children inherit both).
pub fn select_core_session() {
    if std::env::var_os("HC_SESSION").is_none_or(|v| v.is_empty()) {
        // SAFETY: called at the top of main, before any other thread exists.
        unsafe { std::env::set_var("HC_SESSION", CORE_SESSION) };
    }
    let mut first: Vec<std::path::PathBuf> = bundled_core_dir().into_iter().collect();
    // HERDR REA M08 (R1): then the executable's own folder, only when the connector is in it,
    // so a mod's exec("optermix-connector") finds it in every install layout.
    first.extend(connector_path().and_then(|p| p.parent().map(std::path::Path::to_path_buf)));
    if !first.is_empty() {
        let path = std::env::var_os("PATH").unwrap_or_default();
        if let Some(joined) = path_with_first(&first, &path) {
            // SAFETY: as above, still single-threaded.
            unsafe { std::env::set_var("PATH", joined) };
        }
    }
}

/// HERDR REA M08 (R2): on a computer paired with remote access on, starts the connector
/// daemon (`optermix-connector ensure-running`) when the app opens, so remote access never
/// depends on a mod being on screen. Null stdio, detached (its own session on Unix; no
/// console, process group or job on Windows), and never waited for: closing the window does
/// not stop it. A standalone desktop (no device.json, or remote access off) starts nothing.
pub fn start_connector() {
    if !crate::control_lease::connected_mode() {
        return;
    }
    let Some(program) = connector_path() else { return };
    let spawn = |breakaway: bool| {
        let mut cmd = crate::spawn::detached_command(&program);
        cmd.arg("ensure-running").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null());
        #[cfg(windows)]
        {
            use std::os::windows::process::CommandExt;
            const DETACHED_PROCESS: u32 = 0x0000_0008;
            const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
            const CREATE_BREAKAWAY_FROM_JOB: u32 = 0x0100_0000;
            const CREATE_NO_WINDOW: u32 = 0x0800_0000;
            let flags = DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP | CREATE_NO_WINDOW;
            cmd.creation_flags(if breakaway { flags | CREATE_BREAKAWAY_FROM_JOB } else { flags });
        }
        #[cfg(not(windows))]
        let _ = breakaway;
        cmd.spawn()
    };
    // A job that forbids breakaway refuses the whole start: then start it inside the job.
    match spawn(true).or_else(|_| spawn(false)) {
        // Reaped off the main thread; ensure-running itself returns at once.
        Ok(mut child) => {
            let _ = std::thread::Builder::new().name("connector-start".into()).spawn(move || {
                let _ = child.wait();
            });
        }
        Err(e) => tracing::warn!("cannot start {}: {e}", program.display()),
    }
}

#[cfg(test)]
mod tests {
    #[test]
    fn identity_is_distinct_from_official_herdr() {
        for name in [super::HOME_FOLDER, super::LEGACY_HOME_FOLDER, super::APP_ID, super::LEGACY_APP_ID, super::CORE_SESSION] {
            assert_ne!(name, "herdr-app");
            assert_ne!(name, "herdr");
            assert_ne!(name, "default");
        }
    }

    #[test]
    fn m09_identity_names_optermix_and_keeps_the_compat_ids() {
        assert_eq!(super::PRODUCT, "OpTermix");
        assert_eq!(super::HOME_FOLDER, "optermix");
        assert_eq!(super::APP_ID, "optermix");
        assert_eq!(super::CONNECTOR_NAME, "optermix-connector");
        // The 0.8.0 values the migrations read: fixed forever.
        assert_eq!(super::LEGACY_PRODUCT, "Herdr REA"); // name-check: keep (0.8.0 name, migration notices)
        assert_eq!(super::LEGACY_HOME_FOLDER, "herdr-rea"); // name-check: keep (0.8.0 home, M1 migration)
        assert_eq!(super::LEGACY_APP_ID, "herdr-rea"); // name-check: keep (0.8.0 app id)
        assert_eq!(super::LEGACY_CONNECTOR_NAME, "herdr-rea-connector"); // name-check: keep (0.8.0 binary, autostart migration)
        // Kept on purpose (owner decision 2026-11-29): running terminals live in this session.
        assert_eq!(super::CORE_SESSION, "herdr-rea"); // name-check: keep (core session, owner decision)
        assert_ne!(super::HOME_FOLDER, super::LEGACY_HOME_FOLDER);
    }

    #[test]
    fn m09_agent_guides_name_this_apps_home_not_official_herdrs() {
        // HERDR REA M09 (S5 review): `--skill`, the installed AGENTS.md and herdr.d.ts told agents
        // the home was official Herdr's folder; an agent following them would edit the other app.
        for (file, text) in [
            ("src/SKILL.md", include_str!("SKILL.md")),
            ("defaults/AGENTS.md", include_str!("../defaults/AGENTS.md")),
            ("defaults/herdr.d.ts", include_str!("../defaults/herdr.d.ts")),
        ] {
            assert!(!text.contains(".config/herdr-app"), "{file} names official Herdr's home");
            assert!(text.contains(".config/optermix"), "{file} should name ~/.config/optermix");
        }
    }

    #[test]
    fn m09_switches_are_done() {
        // S2 (home move), S4 (binaries) and S5 (visible text, app id) switched these; each slice
        // replaced its line here with the new value, so the switch is tested, not only scanned.
        assert_eq!(super::shown_product(), super::PRODUCT);
        assert_eq!(super::app_home_folder(), super::HOME_FOLDER);
        assert_eq!((optermix_migrate::HOME_FOLDER, optermix_migrate::LEGACY_HOME_FOLDER, optermix_migrate::LEGACY_PRODUCT), (super::HOME_FOLDER, super::LEGACY_HOME_FOLDER, super::LEGACY_PRODUCT));
        assert_eq!(super::window_app_id(), super::APP_ID);
        assert_ne!(super::window_app_id(), super::LEGACY_APP_ID);
        assert!(super::CONNECTOR.starts_with(super::CONNECTOR_NAME));
        assert!(!super::CONNECTOR.starts_with(super::LEGACY_CONNECTOR_NAME));
    }

    #[test]
    fn the_connector_folder_follows_the_bundled_core_on_path() {
        use std::path::PathBuf;
        let (core, exe) = (PathBuf::from("/opt/optermix/core"), PathBuf::from("/opt/optermix"));
        let path = std::env::join_paths(["/usr/bin", "/opt/optermix", "/bin"]).unwrap();
        let split = |p: std::ffi::OsString| std::env::split_paths(&p).collect::<Vec<_>>();
        assert_eq!(split(super::path_with_first(&[core.clone(), exe.clone()], &path).unwrap()), [core.clone(), exe.clone(), "/usr/bin".into(), "/bin".into()]);
        // No connector beside the executable: PATH is what 0.6.0 made it.
        assert_eq!(split(super::path_with_first(std::slice::from_ref(&core), &path).unwrap()), [core.clone(), "/usr/bin".into(), exe.clone(), "/bin".into()]);
        // A connector beside a build without a bundled core (m06-gui.sh): its folder alone.
        assert_eq!(split(super::path_with_first(std::slice::from_ref(&exe), &path).unwrap()), [exe.clone(), "/usr/bin".into(), "/bin".into()]);
        assert_eq!(split(super::path_with_first(&[exe.clone(), exe.clone()], &path).unwrap()), [exe, "/usr/bin".into(), "/bin".into()]);
        assert_eq!(super::CONNECTOR, if cfg!(windows) { "optermix-connector.exe" } else { "optermix-connector" });
    }
}
