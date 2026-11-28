//! Herdr REA: the identity of this build, kept in one place.
//!
//! Herdr REA is a distinct, independently installed product built from the
//! Apache-2.0 herdr-app source. It is not an official Herdr release. It keeps
//! its own home folder and its own herdr-core session so it can run beside an
//! installed official Herdr without reading, changing or stopping it.

/// Shown in the window title, the taskbar and messages.
pub const PRODUCT: &str = "Herdr REA";
/// The folder under `~/.config` (or `$XDG_CONFIG_HOME`) holding settings, layouts, keys and mods.
pub const HOME_FOLDER: &str = "herdr-rea";
/// The window class / app id the OS groups windows by (taskbar, dock).
pub const APP_ID: &str = "herdr-rea";
/// The herdr-core session (`HC_SESSION`) Herdr REA uses unless one is set:
/// its own core process, terminals and state directory, separate from the
/// default session an official Herdr or `hc` in a shell uses.
pub const CORE_SESSION: &str = "herdr-rea";

/// The folder holding the herdr-core an installed Herdr REA ships with:
/// `core\` beside the app's executable, when it exists.
pub fn bundled_core_dir() -> Option<std::path::PathBuf> {
    let exe = std::env::current_exe().ok()?;
    let dir = exe.parent()?.join("core");
    dir.is_dir().then_some(dir)
}

/// HERDR REA M08: the connector's program name, installed beside the app's executable.
pub const CONNECTOR: &str = if cfg!(windows) { "herdr-rea-connector.exe" } else { "herdr-rea-connector" };

/// HERDR REA M08: `herdr-rea-connector` beside the app's executable, when it is there (MSI,
/// ZIP, DEB, TAR and the m06-gui.sh run layout all put it there).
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

/// Selects Herdr REA's own core session when the environment names none, and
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
    // so a mod's exec("herdr-rea-connector") finds it in every install layout.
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
/// daemon (`herdr-rea-connector ensure-running`) when the app opens, so remote access never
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
        assert_ne!(super::HOME_FOLDER, "herdr-app");
        assert_ne!(super::APP_ID, "herdr-app");
        assert!(super::PRODUCT.contains("REA"));
    }

    #[test]
    fn the_connector_folder_follows_the_bundled_core_on_path() {
        use std::path::PathBuf;
        let (core, exe) = (PathBuf::from("/opt/herdr-rea/core"), PathBuf::from("/opt/herdr-rea"));
        let path = std::env::join_paths(["/usr/bin", "/opt/herdr-rea", "/bin"]).unwrap();
        let split = |p: std::ffi::OsString| std::env::split_paths(&p).collect::<Vec<_>>();
        assert_eq!(split(super::path_with_first(&[core.clone(), exe.clone()], &path).unwrap()), [core.clone(), exe.clone(), "/usr/bin".into(), "/bin".into()]);
        // No connector beside the executable: PATH is what 0.6.0 made it.
        assert_eq!(split(super::path_with_first(std::slice::from_ref(&core), &path).unwrap()), [core.clone(), "/usr/bin".into(), exe.clone(), "/bin".into()]);
        // A connector beside a build without a bundled core (m06-gui.sh): its folder alone.
        assert_eq!(split(super::path_with_first(std::slice::from_ref(&exe), &path).unwrap()), [exe.clone(), "/usr/bin".into(), "/bin".into()]);
        assert_eq!(split(super::path_with_first(&[exe.clone(), exe.clone()], &path).unwrap()), [exe, "/usr/bin".into(), "/bin".into()]);
        assert!(super::CONNECTOR.starts_with("herdr-rea-connector"));
    }
}
