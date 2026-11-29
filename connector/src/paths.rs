//! Where the connector keeps its state: `<app home>/connector/` (mode 0700), with the app home
//! found by the same rule as the desktop's `src/mods.rs` `app_dir()`: `HERDR_APP_HOME`, else
//! `$XDG_CONFIG_HOME/<folder>`, else `~/.config/<folder>`, where `<folder>` is
//! `app_home_folder()` (the 0.8.0 folder until M09 S2 moves it).
//!
//! Every file is written atomically (a temporary file in the same folder, then a rename), with
//! mode 0600 on Unix. Nothing here holds a secret except `device.key`, which exists only with the
//! opt-in file key store.

use anyhow::{Context, Result};
use serde::Serialize;
use serde::de::DeserializeOwned;
use std::path::{Path, PathBuf};

// HERDR REA M09 (S1): the identity names the connector shares with the desktop. They mirror
// src/rea.rs (a test below compares them), since the connector is its own crate.

/// The product name (src/rea.rs PRODUCT).
pub const PRODUCT: &str = "OpTermix";
/// The 0.8.0 product name (src/rea.rs LEGACY_PRODUCT).
pub const LEGACY_PRODUCT: &str = "Herdr REA"; // name-check: keep (the 0.8.0 name, for migration notices)
/// The desktop's home folder name from 0.9.0 (src/rea.rs HOME_FOLDER).
pub const HOME_FOLDER: &str = "optermix";
/// The 0.8.0 home folder name (src/rea.rs LEGACY_HOME_FOLDER): the M1 move reads it.
pub const LEGACY_HOME_FOLDER: &str = "herdr-rea"; // name-check: keep (0.8.0 home, M1 migration)
/// The connector's program name from 0.9.0 (src/rea.rs CONNECTOR_NAME).
pub const CONNECTOR_NAME: &str = "optermix-connector";
/// The 0.8.0 program name (src/rea.rs LEGACY_CONNECTOR_NAME): 0.8.0 autostart entries name it.
pub const LEGACY_CONNECTOR_NAME: &str = "herdr-rea-connector"; // name-check: keep (0.8.0 binary, autostart migration)

/// The home folder name the connector resolves today (src/rea.rs `app_home_folder()`).
/// HERDR REA M09: S2 switches both to `HOME_FOLDER` with the one-time move and the pinned tag.
pub const fn app_home_folder() -> &'static str {
    LEGACY_HOME_FOLDER
}

/// The app home by the desktop's rule.
pub fn default_app_home() -> PathBuf {
    let env = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    env("HERDR_APP_HOME").unwrap_or_else(|| env("XDG_CONFIG_HOME").unwrap_or_else(|| std::env::home_dir().unwrap_or_else(|| "/".into()).join(".config")).join(app_home_folder()))
}

/// One app home's connector folder.
#[derive(Clone, Debug)]
pub struct Home {
    pub app_home: PathBuf,
    pub dir: PathBuf,
}

impl Home {
    /// `--home` when given, else the desktop's rule.
    pub fn resolve(explicit: Option<&Path>) -> Home {
        let app_home = explicit.map(Path::to_path_buf).unwrap_or_else(default_app_home);
        let dir = app_home.join("connector");
        Home { app_home, dir }
    }

    /// Creates `connector/` (0700) and `connector/inbox/` (0700).
    pub fn ensure(&self) -> Result<()> {
        for d in [&self.dir, &self.inbox_dir()] {
            std::fs::create_dir_all(d).with_context(|| format!("cannot create {}", d.display()))?;
            restrict_dir(d)?;
        }
        Ok(())
    }

    pub fn exists(&self) -> bool {
        self.dir.is_dir()
    }

    /// The first 16 hex characters of SHA-256 of the canonical app home path: it keys this home's
    /// items in the OS key store, so two homes (two sandboxes) never share a device key.
    pub fn home_tag(&self) -> String {
        let canonical = std::fs::canonicalize(&self.app_home).unwrap_or_else(|_| self.app_home.clone());
        rea_protocol::ids::sha256_hex(canonical.to_string_lossy().as_bytes())[..16].to_owned()
    }

    pub fn device_json(&self) -> PathBuf {
        self.dir.join("device.json")
    }
    pub fn pairing_json(&self) -> PathBuf {
        self.dir.join("pairing.json")
    }
    pub fn policy_json(&self) -> PathBuf {
        self.dir.join("policy.json")
    }
    pub fn status_json(&self) -> PathBuf {
        self.dir.join("status.json")
    }
    pub fn registry_json(&self) -> PathBuf {
        self.dir.join("registry.json")
    }
    /// The prompts this connector answered (S11: one answer per prompt, across restarts).
    pub fn answered_json(&self) -> PathBuf {
        self.dir.join("answered.json")
    }
    pub fn audit(&self) -> PathBuf {
        self.dir.join("audit.jsonl")
    }
    pub fn log(&self) -> PathBuf {
        self.dir.join("connector.log")
    }
    pub fn lock(&self) -> PathBuf {
        self.dir.join("connector.lock")
    }
    pub fn inbox_dir(&self) -> PathBuf {
        self.dir.join("inbox")
    }
    /// Shared preferences (S12): the rev and value of each key as last applied here.
    pub fn prefs_applied_json(&self) -> PathBuf {
        self.dir.join("prefs-applied.json")
    }
    /// Shared preferences (S12): this computer's edits not yet accepted by the Hub (the only
    /// offline queue), with the conflicts the person has to resolve.
    pub fn prefs_pending_json(&self) -> PathBuf {
        self.dir.join("prefs-pending.json")
    }
    /// Files (S14 review): the temporary files of uploads under way, removed at the next start
    /// when the connector ended without removing them (a crash, SIGKILL).
    pub fn uploads_json(&self) -> PathBuf {
        self.dir.join("uploads.json")
    }
    /// The opt-in file key store (0600).
    pub fn device_key(&self) -> PathBuf {
        self.dir.join("device.key")
    }
}

#[cfg(unix)]
fn restrict_dir(d: &Path) -> Result<()> {
    use std::os::unix::fs::PermissionsExt;
    std::fs::set_permissions(d, std::fs::Permissions::from_mode(0o700)).with_context(|| format!("cannot restrict {}", d.display()))
}

#[cfg(not(unix))]
fn restrict_dir(_d: &Path) -> Result<()> {
    // Windows: the folder inherits the user-profile ACL.
    Ok(())
}

/// Opens a new file for writing with mode 0600 (Unix), truncating it.
pub fn create_private(path: &Path) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.write(true).create(true).truncate(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)
}

/// Opens a file for appending with mode 0600 (Unix).
pub fn append_private(path: &Path) -> std::io::Result<std::fs::File> {
    let mut o = std::fs::OpenOptions::new();
    o.append(true).create(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        o.mode(0o600);
    }
    o.open(path)
}

/// Writes `bytes` to `path` atomically: a temporary file in the same folder (0600), flushed to
/// disk, then renamed over the target.
pub fn write_atomic(path: &Path, bytes: &[u8]) -> Result<()> {
    use std::io::Write;
    let dir = path.parent().context("no parent folder")?;
    let name = path.file_name().context("no file name")?.to_string_lossy();
    let tmp = dir.join(format!(".{name}.{}.tmp", random_hex(6)));
    let r = (|| -> std::io::Result<()> {
        let mut f = create_private(&tmp)?;
        f.write_all(bytes)?;
        f.sync_all()?;
        drop(f);
        std::fs::rename(&tmp, path)
    })();
    if r.is_err() {
        let _ = std::fs::remove_file(&tmp);
    }
    r.with_context(|| format!("cannot write {}", path.display()))
}

/// Writes a value as pretty JSON, atomically.
pub fn write_json<T: Serialize>(path: &Path, value: &T) -> Result<()> {
    let mut text = serde_json::to_vec_pretty(value)?;
    text.push(b'\n');
    write_atomic(path, &text)
}

/// Reads a JSON file of at most `max` bytes. Ok(None) when it does not exist.
pub fn read_json<T: DeserializeOwned>(path: &Path, max: u64) -> Result<Option<T>> {
    let meta = match std::fs::metadata(path) {
        Ok(m) => m,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e).with_context(|| format!("cannot read {}", path.display())),
    };
    if meta.len() > max {
        anyhow::bail!("{} is larger than {max} bytes", path.display());
    }
    let text = std::fs::read(path).with_context(|| format!("cannot read {}", path.display()))?;
    Ok(Some(serde_json::from_slice(&text).with_context(|| format!("{} is not valid", path.display()))?))
}

/// Removes a file; a missing file is fine.
pub fn remove(path: &Path) -> Result<()> {
    match std::fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(()),
        Err(e) => Err(e).with_context(|| format!("cannot remove {}", path.display())),
    }
}

/// `n` random bytes as lowercase hex.
pub fn random_hex(n: usize) -> String {
    let mut b = vec![0u8; n];
    rand::fill(&mut b[..]);
    rea_protocol::ids::hex_encode(&b)
}

/// Unix time in ms.
pub fn now_ms() -> u64 {
    std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map(|d| d.as_millis() as u64).unwrap_or(0)
}

/// A path for people and logs: the user's home folder shown as `~`.
pub fn display_path(p: &Path) -> String {
    let s = p.to_string_lossy().into_owned();
    match std::env::home_dir() {
        Some(h) if !h.as_os_str().is_empty() && p.starts_with(&h) => format!("~{}", &s[h.to_string_lossy().len()..]),
        _ => s,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn atomic_writes_are_private_and_complete() {
        let dir = std::env::temp_dir().join(format!("rea-conn-paths-{}", random_hex(4)));
        let home = Home::resolve(Some(&dir));
        home.ensure().unwrap();
        write_json(&home.status_json(), &serde_json::json!({"v": 1})).unwrap();
        let v: serde_json::Value = read_json(&home.status_json(), 1024).unwrap().unwrap();
        assert_eq!(v["v"], 1);
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            assert_eq!(std::fs::metadata(home.status_json()).unwrap().permissions().mode() & 0o777, 0o600);
            assert_eq!(std::fs::metadata(&home.dir).unwrap().permissions().mode() & 0o777, 0o700);
        }
        assert!(read_json::<serde_json::Value>(&home.status_json(), 2).is_err(), "size cap");
        assert!(read_json::<serde_json::Value>(&home.device_json(), 1024).unwrap().is_none());
        assert_eq!(home.home_tag().len(), 16);
        assert_ne!(home.home_tag(), Home::resolve(Some(&dir.join("other"))).home_tag());
        assert!(std::fs::read_dir(&home.dir).unwrap().all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".tmp")));
        std::fs::remove_dir_all(&dir).unwrap();
    }

    /// HERDR REA M09 (S1): the connector's identity names are the desktop's (src/rea.rs).
    #[test]
    fn identity_matches_the_desktop() {
        let rea = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../src/rea.rs");
        let Ok(src) = std::fs::read_to_string(&rea) else {
            eprintln!("skipped: {} not found (connector built outside the app tree)", rea.display());
            return;
        };
        let value = |name: &str| {
            let start = format!("pub const {name}: &str = \"");
            let line = src.lines().find(|l| l.starts_with(&start)).unwrap_or_else(|| panic!("src/rea.rs has no {name}"));
            line[start.len()..line[start.len()..].find('"').unwrap() + start.len()].to_owned()
        };
        for (name, ours) in [
            ("PRODUCT", PRODUCT),
            ("LEGACY_PRODUCT", LEGACY_PRODUCT),
            ("HOME_FOLDER", HOME_FOLDER),
            ("LEGACY_HOME_FOLDER", LEGACY_HOME_FOLDER),
            ("CONNECTOR_NAME", CONNECTOR_NAME),
            ("LEGACY_CONNECTOR_NAME", LEGACY_CONNECTOR_NAME),
        ] {
            assert_eq!(value(name), ours, "{name}");
        }
        assert_eq!(PRODUCT, "OpTermix");
        assert_eq!(HOME_FOLDER, "optermix");
        // S1 changes no behaviour: the 0.8.0 folder until S2's move lands.
        assert_eq!(app_home_folder(), LEGACY_HOME_FOLDER);
        assert!(src.contains("pub const fn app_home_folder() -> &'static str {\n    LEGACY_HOME_FOLDER\n}"), "desktop and connector resolve the same folder");
    }
}
