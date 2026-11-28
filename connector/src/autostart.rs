//! Opt-in per-user autostart ("Keep remote access after sign-in"; contract pairing_flow 7):
//! - Linux with systemd: `$XDG_CONFIG_HOME/systemd/user/<unit>.service` plus its
//!   `default.target.wants` link (what `systemctl --user enable` writes); otherwise
//!   `$XDG_CONFIG_HOME/autostart/<unit>.desktop`;
//! - Windows: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `HerdrREAConnector`.
//!
//! The unit runs `herdr-rea-connector run --home <app home> --session <session>`. systemd restarts
//! it after a crash, but not after a deliberate stop that needs the user (exit status
//! `daemon::EXIT_STOPPED`: auth_required, identity_conflict, update_needed, ...). The default
//! app home uses the plain name `herdr-rea-connector`; another home gets its tag appended, so two
//! homes never share an entry. Packages never install autostart.

use crate::paths::Home;
use anyhow::{Context, Result};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

fn unit_name(home: &Home) -> String {
    if home.app_home == crate::paths::default_app_home() { "herdr-rea-connector".into() } else { format!("herdr-rea-connector-{}", home.home_tag()) }
}

#[cfg(not(windows))]
fn config_dir() -> PathBuf {
    std::env::var_os("XDG_CONFIG_HOME").filter(|v| !v.is_empty()).map(PathBuf::from).unwrap_or_else(|| std::env::home_dir().unwrap_or_else(|| "/".into()).join(".config"))
}

/// systemd quoting: double quotes, with `\`, `"` escaped and `%` doubled.
fn systemd_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%"))
}

/// Desktop-entry Exec quoting: double quotes, with `"`, `` ` ``, `$` and `\` escaped.
fn desktop_quote(s: &str) -> String {
    let mut o = String::from("\"");
    for c in s.chars() {
        if matches!(c, '"' | '`' | '$' | '\\') {
            o.push('\\');
        }
        o.push(c);
    }
    o.push('"');
    o
}

#[cfg(not(windows))]
fn has_systemd() -> bool {
    Path::new("/run/systemd/system").is_dir()
}

/// Writes the autostart entry for this home and session.
pub fn enable(home: &Home, session: &str) -> Result<Value> {
    let exe = std::env::current_exe().context("cannot find this program")?;
    // Linux: resolved like /proc/self/exe. Windows: canonicalize would add `\\?\`, which neither a
    // Run value nor the desktop's spelling of the home uses.
    #[cfg(not(windows))]
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    // The home as this process names it (made absolute, not canonicalized): the daemon autostart
    // starts then resolves the same entry name (the default home's plain name, or `-<tag>`),
    // so revocation and `autostart status` from that daemon find this entry.
    let app_home = std::path::absolute(&home.app_home).unwrap_or_else(|_| home.app_home.clone());
    enable_with(home, session, &exe, &app_home)
}

#[cfg(not(windows))]
fn enable_with(home: &Home, session: &str, exe: &Path, app_home: &Path) -> Result<Value> {
    let name = unit_name(home);
    let cfg = config_dir();
    if has_systemd() {
        let dir = cfg.join("systemd/user");
        std::fs::create_dir_all(dir.join("default.target.wants"))?;
        let unit = dir.join(format!("{name}.service"));
        let text = format!(
            "# Written by herdr-rea-connector autostart enable (Keep remote access after sign-in).\n[Unit]\nDescription=Herdr REA connector\n# Skipped, not restarted every 10 s, once the program is gone (package removed).\nConditionFileIsExecutable={}\n\n[Service]\nType=simple\nExecStart={} run --home {} --session {}\nRestart=on-failure\nRestartSec=10\nRestartPreventExitStatus={}\nKillMode=process\n\n[Install]\nWantedBy=default.target\n",
            exe.to_string_lossy().replace('%', "%%"),
            systemd_quote(&exe.to_string_lossy()),
            systemd_quote(&app_home.to_string_lossy()),
            systemd_quote(session),
            crate::daemon::EXIT_STOPPED
        );
        crate::paths::write_atomic(&unit, text.as_bytes())?;
        let link = dir.join("default.target.wants").join(format!("{name}.service"));
        let _ = std::fs::remove_file(&link);
        #[cfg(unix)]
        std::os::unix::fs::symlink(format!("../{name}.service"), &link)?;
        Ok(json!({"kind": "systemd", "unit": crate::paths::display_path(&unit)}))
    } else {
        let dir = cfg.join("autostart");
        std::fs::create_dir_all(&dir)?;
        let file = dir.join(format!("{name}.desktop"));
        let text = format!(
            "[Desktop Entry]\nType=Application\nName=Herdr REA connector\nExec={} run --home {} --session {}\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
            desktop_quote(&exe.to_string_lossy()),
            desktop_quote(&app_home.to_string_lossy()),
            desktop_quote(session)
        );
        crate::paths::write_atomic(&file, text.as_bytes())?;
        Ok(json!({"kind": "xdg-autostart", "file": crate::paths::display_path(&file)}))
    }
}

/// Removes the autostart entry for this home (missing entries are fine).
#[cfg(not(windows))]
pub fn disable(home: &Home) -> Result<Value> {
    let name = unit_name(home);
    let cfg = config_dir();
    let mut removed = Vec::new();
    for p in [
        cfg.join("systemd/user/default.target.wants").join(format!("{name}.service")),
        cfg.join("systemd/user").join(format!("{name}.service")),
        cfg.join("autostart").join(format!("{name}.desktop")),
    ] {
        if std::fs::symlink_metadata(&p).is_ok() {
            std::fs::remove_file(&p)?;
            removed.push(crate::paths::display_path(&p));
        }
    }
    Ok(json!({"removed": removed}))
}

#[cfg(not(windows))]
pub fn enabled(home: &Home) -> bool {
    let name = unit_name(home);
    let cfg = config_dir();
    cfg.join("systemd/user").join(format!("{name}.service")).exists() || cfg.join("autostart").join(format!("{name}.desktop")).exists()
}

#[cfg(windows)]
mod win {
    #![allow(unsafe_code)]
    use anyhow::{Result, bail};
    use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW};

    const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

    fn wide(s: &str) -> Vec<u16> {
        s.encode_utf16().chain(std::iter::once(0)).collect()
    }

    fn open(access: u32) -> Result<HKEY> {
        let mut h: HKEY = std::ptr::null_mut();
        // SAFETY: the subkey is NUL-terminated and `h` is written by the call.
        let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, wide(RUN).as_ptr(), 0, access, &mut h) };
        if rc != 0 {
            bail!("cannot open the Run key ({rc})");
        }
        Ok(h)
    }

    pub fn set(value: &str, data: &str) -> Result<()> {
        let h = open(KEY_SET_VALUE)?;
        let d = wide(data);
        // SAFETY: `d` is a NUL-terminated UTF-16 buffer of the given byte length.
        let rc = unsafe { RegSetValueExW(h, wide(value).as_ptr(), 0, REG_SZ, d.as_ptr() as *const u8, (d.len() * 2) as u32) };
        unsafe { RegCloseKey(h) };
        if rc != 0 {
            bail!("cannot write the Run value ({rc})");
        }
        Ok(())
    }

    pub fn delete(value: &str) -> Result<()> {
        let h = open(KEY_SET_VALUE)?;
        // SAFETY: the value name is NUL-terminated.
        let rc = unsafe { RegDeleteValueW(h, wide(value).as_ptr()) };
        unsafe { RegCloseKey(h) };
        if rc != 0 && rc != 2 {
            bail!("cannot delete the Run value ({rc})");
        }
        Ok(())
    }

    pub fn exists(value: &str) -> bool {
        let Ok(h) = open(KEY_QUERY_VALUE) else { return false };
        // SAFETY: only the presence is asked for (null type, data and size).
        let rc = unsafe { RegQueryValueExW(h, wide(value).as_ptr(), std::ptr::null(), std::ptr::null_mut(), std::ptr::null_mut(), std::ptr::null_mut()) };
        unsafe { RegCloseKey(h) };
        rc == 0
    }
}

#[cfg(windows)]
fn value_name(home: &Home) -> String {
    if home.app_home == crate::paths::default_app_home() { "HerdrREAConnector".into() } else { format!("HerdrREAConnector-{}", home.home_tag()) }
}

#[cfg(windows)]
fn enable_with(home: &Home, session: &str, exe: &Path, app_home: &Path) -> Result<Value> {
    let q = |s: &str| format!("\"{}\"", s.replace('"', ""));
    let data = format!("{} run --home {} --session {}", q(&exe.to_string_lossy()), q(&app_home.to_string_lossy()), q(session));
    win::set(&value_name(home), &data)?;
    Ok(json!({"kind": "hkcu-run", "value": value_name(home)}))
}

#[cfg(windows)]
pub fn disable(home: &Home) -> Result<Value> {
    win::delete(&value_name(home))?;
    Ok(json!({"removed": [value_name(home)]}))
}

#[cfg(windows)]
pub fn enabled(home: &Home) -> bool {
    win::exists(&value_name(home))
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn quoting_keeps_arguments_whole() {
        assert_eq!(systemd_quote("/home/a b/50%\"x\\"), "\"/home/a b/50%%\\\"x\\\\\"");
        assert_eq!(desktop_quote("/opt/$x `y`"), "\"/opt/\\$x \\`y\\`\"");
    }
}
