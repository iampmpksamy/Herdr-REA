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

/// Selects Herdr REA's own core session when the environment names none, and
/// puts the bundled core's folder first on PATH so `hc` in its terminals and
/// agents is the same core. Called first thing in `main`, before any thread
/// starts or `hc` is spawned (children inherit both).
pub fn select_core_session() {
    if std::env::var_os("HC_SESSION").is_none_or(|v| v.is_empty()) {
        // SAFETY: called at the top of main, before any other thread exists.
        unsafe { std::env::set_var("HC_SESSION", CORE_SESSION) };
    }
    if let Some(dir) = bundled_core_dir() {
        let path = std::env::var_os("PATH").unwrap_or_default();
        let mut dirs = vec![dir.clone()];
        dirs.extend(std::env::split_paths(&path).filter(|d| *d != dir));
        if let Ok(joined) = std::env::join_paths(dirs) {
            // SAFETY: as above, still single-threaded.
            unsafe { std::env::set_var("PATH", joined) };
        }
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
}
