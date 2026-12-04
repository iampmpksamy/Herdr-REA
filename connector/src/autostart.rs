//! Opt-in per-user autostart ("Keep remote access after sign-in"; contract pairing_flow 7):
//! - Linux with systemd: `$XDG_CONFIG_HOME/systemd/user/<unit>.service` plus its
//!   `default.target.wants` link (what `systemctl --user enable` writes); otherwise
//!   `$XDG_CONFIG_HOME/autostart/<unit>.desktop`;
//! - Windows: `HKCU\Software\Microsoft\Windows\CurrentVersion\Run` value `OpTermixConnector`.
//!
//! The unit runs `optermix-connector run --home <app home> --session <session>`. systemd restarts
//! it after a crash, but not after a deliberate stop that needs the user (exit status
//! `daemon::EXIT_STOPPED`: auth_required, identity_conflict, update_needed, ...). The default
//! app home uses the plain name `optermix-connector`; another home gets its tag appended, so two
//! homes never share an entry. Packages never install autostart.
//!
//! HERDR REA M09 S3 (design M3): 0.8.0 wrote the same entries under the old program name
//! (`paths::LEGACY_CONNECTOR_NAME`, Run value `LEGACY_RUN_VALUE`), holding the old program path
//! and home. [`migrate_legacy`] replaces the default home's entry, once its home has moved (M1):
//! the new entry keeps the session and names this program and the new home; the old one goes. An
//! entry is replaced only when 0.8.0's connector wrote it (the unit's first-line marker; the
//! desktop file's name and command line; a Run value of that name) and it starts this home.
//! Others are left as they are and reported by `autostart status`, as are the entries of
//! non-default homes (`-<tag>`): those keep working through the package's compat link, and their
//! own `autostart enable` or `disable` replaces or removes them.

use crate::paths::{self, Home};
use anyhow::{Context, Result};
use optermix_migrate::Env;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};

/// `""` for the default app home, `-<tag>` for another.
fn suffix(home: &Home) -> String {
    if home.app_home == paths::default_app_home() { String::new() } else { format!("-{}", home.home_tag()) }
}

/// systemd quoting: double quotes, with `\`, `"` escaped and `%` doubled.
#[cfg(any(not(windows), test))]
fn systemd_quote(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\"").replace('%', "%%"))
}

/// Desktop-entry Exec quoting: double quotes, with `"`, `` ` ``, `$` and `\` escaped.
#[cfg(any(not(windows), test))]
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

/// The words of a command line `enable` wrote: double-quoted words, inside which `\` escapes the
/// next character when `escapes` (systemd and desktop entries; a Run value has no escapes).
fn split_words(s: &str, escapes: bool) -> Vec<String> {
    let (mut out, mut cur, mut in_word, mut quoted) = (Vec::new(), String::new(), false, false);
    let mut it = s.chars();
    while let Some(c) = it.next() {
        match c {
            '"' => {
                quoted = !quoted;
                in_word = true;
            }
            '\\' if escapes && quoted => {
                if let Some(n) = it.next() {
                    cur.push(n);
                }
            }
            c if c.is_whitespace() && !quoted => {
                if in_word {
                    out.push(std::mem::take(&mut cur));
                    in_word = false;
                }
            }
            c => {
                cur.push(c);
                in_word = true;
            }
        }
    }
    if in_word {
        out.push(cur);
    }
    out
}

/// What an entry starts: `<program> run --home <home> --session <session>`.
#[derive(Clone, Debug, PartialEq, Eq)]
struct RunLine {
    program: String,
    home: PathBuf,
    session: String,
}

fn parse_run(words: &[String]) -> Option<RunLine> {
    let (program, rest) = words.split_first()?;
    if rest.first().map(String::as_str) != Some("run") {
        return None;
    }
    let get = |k: &str| rest.iter().position(|w| w == k).and_then(|i| rest.get(i + 1)).cloned();
    Some(RunLine { program: program.clone(), home: PathBuf::from(get("--home")?), session: get("--session")? })
}

/// The same folder: equal as absolute paths, or the same existing folder.
fn same_dir(a: &Path, b: &Path) -> bool {
    let abs = |p: &Path| std::path::absolute(p).unwrap_or_else(|_| p.to_path_buf());
    abs(a) == abs(b) || matches!((std::fs::canonicalize(a), std::fs::canonicalize(b)), (Ok(x), Ok(y)) if x == y)
}

/// Whether a 0.8.0 entry starting `entry_home` belongs to `home`: the same folder, or the 0.8.0
/// default folder when `home` is the default folder it moved to (M1).
fn belongs(entry_home: &Path, home: &Home, env: &Env) -> bool {
    same_dir(entry_home, &home.app_home) || (env.explicit_home.is_none() && same_dir(&home.app_home, &env.new_home()) && optermix_migrate::is_default_home(env, entry_home))
}

/// One 0.8.0 entry found under the old name.
#[derive(Debug)]
struct Legacy {
    kind: &'static str,
    /// The file (Linux) or the Run value name (Windows).
    entry: String,
    /// Written by 0.8.0's connector (marker, or the shape it writes).
    owned: bool,
    run: Option<RunLine>,
}

impl Legacy {
    /// The session to keep when this entry is ours and starts `home`; else why it stays.
    fn verdict(&self, home: &Home, env: &Env) -> std::result::Result<String, &'static str> {
        if !self.owned {
            return Err("not written by the connector (no marker): left as it is");
        }
        let Some(run) = &self.run else { return Err("its command line is not one the connector writes: left as it is") };
        if !belongs(&run.home, home, env) {
            return Err("it starts another app home: left as it is");
        }
        Ok(run.session.clone())
    }
}

/// What `autostart status` reports about the 0.8.0 entries of `home` (none once replaced).
fn report(legacy: &[Legacy], home: &Home, env: &Env, default: bool) -> Value {
    let rows: Vec<Value> = legacy
        .iter()
        .map(|l| {
            let why = match l.verdict(home, env) {
                Err(why) => why,
                Ok(_) if default => "replaced at the next start of the connector",
                Ok(_) => "a home other than the default one: left as 0.8.0 wrote it (still started through the compat link; `autostart enable` replaces it, `autostart disable` removes it)",
            };
            json!({"kind": l.kind, "entry": l.entry, "note": why})
        })
        .collect();
    json!(rows)
}

// ---- Linux --------------------------------------------------------------------------------------

#[cfg(not(windows))]
fn has_systemd() -> bool {
    Path::new("/run/systemd/system").is_dir()
}

/// The first line of a unit `enable` wrote, under the program name `program`.
#[cfg(not(windows))]
fn marker(program: &str) -> String {
    format!("# Written by {program} autostart enable")
}

#[cfg(not(windows))]
fn systemd_text(exe: &Path, app_home: &Path, session: &str) -> String {
    format!(
        "{} (Keep remote access after sign-in).\n[Unit]\nDescription={} connector\n# Skipped, not restarted every 10 s, once the program is gone (package removed).\nConditionFileIsExecutable={}\n\n[Service]\nType=simple\nExecStart={} run --home {} --session {}\nRestart=on-failure\nRestartSec=10\nRestartPreventExitStatus={}\nKillMode=process\n\n[Install]\nWantedBy=default.target\n",
        marker(paths::CONNECTOR_NAME),
        paths::PRODUCT,
        exe.to_string_lossy().replace('%', "%%"),
        systemd_quote(&exe.to_string_lossy()),
        systemd_quote(&app_home.to_string_lossy()),
        systemd_quote(session),
        crate::daemon::EXIT_STOPPED
    )
}

#[cfg(not(windows))]
fn desktop_text(exe: &Path, app_home: &Path, session: &str) -> String {
    format!(
        "{} (Keep remote access after sign-in).\n[Desktop Entry]\nType=Application\nName={} connector\nExec={} run --home {} --session {}\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
        marker(paths::CONNECTOR_NAME),
        paths::PRODUCT,
        desktop_quote(&exe.to_string_lossy()),
        desktop_quote(&app_home.to_string_lossy()),
        desktop_quote(session)
    )
}

#[cfg(not(windows))]
fn unit_path(cfg: &Path, name: &str) -> PathBuf {
    cfg.join("systemd/user").join(format!("{name}.service"))
}

#[cfg(not(windows))]
fn wants_link(cfg: &Path, name: &str) -> PathBuf {
    cfg.join("systemd/user/default.target.wants").join(format!("{name}.service"))
}

#[cfg(not(windows))]
fn desktop_path(cfg: &Path, name: &str) -> PathBuf {
    cfg.join("autostart").join(format!("{name}.desktop"))
}

/// Writes the unit `name` and, when `link`, its `default.target.wants` link.
#[cfg(not(windows))]
fn write_unit(cfg: &Path, name: &str, text: &str, link: bool) -> Result<PathBuf> {
    let unit = unit_path(cfg, name);
    std::fs::create_dir_all(cfg.join("systemd/user/default.target.wants"))?;
    paths::write_atomic(&unit, text.as_bytes())?;
    if link {
        let l = wants_link(cfg, name);
        let _ = std::fs::remove_file(&l);
        #[cfg(unix)]
        std::os::unix::fs::symlink(format!("../{name}.service"), &l)?;
    }
    Ok(unit)
}

#[cfg(not(windows))]
fn write_desktop(cfg: &Path, name: &str, text: &str) -> Result<PathBuf> {
    let file = desktop_path(cfg, name);
    std::fs::create_dir_all(cfg.join("autostart"))?;
    paths::write_atomic(&file, text.as_bytes())?;
    Ok(file)
}

/// The value of the first `key=` line.
#[cfg(not(windows))]
fn line_value<'a>(text: &'a str, key: &str) -> Option<&'a str> {
    text.lines().find_map(|l| l.strip_prefix(key)?.strip_prefix('='))
}

/// The 0.8.0 entries named `name` (`<LEGACY_CONNECTOR_NAME>[-<tag>]`) under `cfg`.
#[cfg(not(windows))]
fn legacy_entries(cfg: &Path, name: &str) -> Vec<Legacy> {
    let mut out = Vec::new();
    let unit = unit_path(cfg, name);
    if std::fs::symlink_metadata(&unit).is_ok() {
        let text = std::fs::read_to_string(&unit).unwrap_or_default();
        let owned = text.lines().next().is_some_and(|l| l.starts_with(&marker(paths::LEGACY_CONNECTOR_NAME)));
        let run = line_value(&text, "ExecStart").and_then(|v| parse_run(&split_words(v, true).into_iter().map(|w| w.replace("%%", "%")).collect::<Vec<_>>()));
        out.push(Legacy { kind: "systemd", entry: unit.to_string_lossy().into_owned(), owned, run });
    }
    let file = desktop_path(cfg, name);
    if std::fs::symlink_metadata(&file).is_ok() {
        let text = std::fs::read_to_string(&file).unwrap_or_default();
        let run = line_value(&text, "Exec").and_then(|v| parse_run(&split_words(v, true)));
        // 0.8.0 wrote no marker into desktop files: its name and a command line of its program.
        let owned = line_value(&text, "Name") == Some(&format!("{} connector", paths::LEGACY_PRODUCT))
            && run.as_ref().is_some_and(|r| Path::new(&r.program).file_name().is_some_and(|n| n == paths::LEGACY_CONNECTOR_NAME));
        out.push(Legacy { kind: "xdg-autostart", entry: file.to_string_lossy().into_owned(), owned, run });
    }
    out
}

/// Removes the 0.8.0 entries of `home` (ours, starting this home). Returns what was removed.
#[cfg(not(windows))]
fn retire_legacy(cfg: &Path, legacy_name: &str, home: &Home, env: &Env) -> Result<Vec<String>> {
    let mut removed = Vec::new();
    for l in legacy_entries(cfg, legacy_name) {
        if l.verdict(home, env).is_err() {
            continue;
        }
        let mut files = vec![PathBuf::from(&l.entry)];
        if l.kind == "systemd" {
            files.insert(0, wants_link(cfg, legacy_name));
        }
        for p in files {
            if std::fs::symlink_metadata(&p).is_ok() {
                std::fs::remove_file(&p)?;
                removed.push(paths::display_path(&p));
            }
        }
    }
    Ok(removed)
}

/// Replaces the 0.8.0 entries named `legacy_name` with entries named `name` that start `exe`
/// with `app_home` and the old session. Returns (the JSON report, whether a unit changed).
#[cfg(not(windows))]
fn migrate_in(cfg: &Path, name: &str, legacy_name: &str, home: &Home, env: &Env, exe: &Path, app_home: &Path) -> Result<(Value, bool)> {
    let (mut replaced, mut left, mut units) = (Vec::new(), Vec::new(), false);
    for l in legacy_entries(cfg, legacy_name) {
        let session = match l.verdict(home, env) {
            Ok(s) => s,
            Err(why) => {
                left.push(json!({"kind": l.kind, "entry": paths::display_path(Path::new(&l.entry)), "note": why}));
                continue;
            }
        };
        let old = PathBuf::from(&l.entry);
        let new = match l.kind {
            "systemd" => {
                let old_link = wants_link(cfg, legacy_name);
                let linked = std::fs::symlink_metadata(&old_link).is_ok();
                let unit = unit_path(cfg, name);
                // A unit of the new name already there (written by 0.9.0) is kept as it is.
                if unit.exists() {
                    if linked && std::fs::symlink_metadata(wants_link(cfg, name)).is_err() {
                        #[cfg(unix)]
                        std::os::unix::fs::symlink(format!("../{name}.service"), wants_link(cfg, name))?;
                    }
                } else {
                    write_unit(cfg, name, &systemd_text(exe, app_home, &session), linked)?;
                }
                if linked {
                    std::fs::remove_file(&old_link)?;
                }
                std::fs::remove_file(&old)?;
                units = true;
                unit
            }
            _ => {
                let file = desktop_path(cfg, name);
                if !file.exists() {
                    write_desktop(cfg, name, &desktop_text(exe, app_home, &session))?;
                }
                std::fs::remove_file(&old)?;
                file
            }
        };
        replaced.push(json!({"kind": l.kind, "from": paths::display_path(&old), "to": paths::display_path(&new), "session": session}));
    }
    let (updated, new_units) = refresh_new(cfg, name, home, env, exe, app_home)?;
    Ok((json!({"replaced": replaced, "left": left, "updated": updated}), units || new_units))
}

/// Whether a 0.9.0 entry names the 0.8.0 default folder while `home` is the new default folder
/// it moved to: `enable` wrote it while the M1 move was deferred (the home was the old folder).
fn names_moved_home(entry_home: &Path, home: &Home, env: &Env) -> bool {
    env.explicit_home.is_none() && same_dir(&home.app_home, &env.new_home()) && same_dir(entry_home, &env.legacy_home()) && !same_dir(entry_home, &env.new_home())
}

/// Rewrites this home's own entries (the new name, the new marker) that still name the 0.8.0
/// default folder after the move, so they name `app_home` with the same session (M3: the entry
/// names the new home). A link is left as it is. Returns (what was rewritten, whether a unit changed).
#[cfg(not(windows))]
fn refresh_new(cfg: &Path, name: &str, home: &Home, env: &Env, exe: &Path, app_home: &Path) -> Result<(Vec<Value>, bool)> {
    let (mut updated, mut units) = (Vec::new(), false);
    let ours = |text: &str| text.lines().next().is_some_and(|l| l.starts_with(&marker(paths::CONNECTOR_NAME)));
    let unit = unit_path(cfg, name);
    if let Ok(text) = std::fs::read_to_string(&unit)
        && ours(&text)
        && let Some(run) = line_value(&text, "ExecStart").and_then(|v| parse_run(&split_words(v, true).into_iter().map(|w| w.replace("%%", "%")).collect::<Vec<_>>()))
        && names_moved_home(&run.home, home, env)
    {
        write_unit(cfg, name, &systemd_text(exe, app_home, &run.session), false)?;
        units = true;
        updated.push(json!({"kind": "systemd", "entry": paths::display_path(&unit), "session": run.session}));
    }
    let file = desktop_path(cfg, name);
    if let Ok(text) = std::fs::read_to_string(&file)
        && ours(&text)
        && let Some(run) = line_value(&text, "Exec").and_then(|v| parse_run(&split_words(v, true)))
        && names_moved_home(&run.home, home, env)
    {
        write_desktop(cfg, name, &desktop_text(exe, app_home, &run.session))?;
        updated.push(json!({"kind": "xdg-autostart", "entry": paths::display_path(&file), "session": run.session}));
    }
    Ok((updated, units))
}

/// Whether `cgroup` (the text of /proc/self/cgroup) puts this process in the service of `unit`:
/// a line whose cgroup path ends in `/<unit>.service` (cgroup v2 `0::` and v1 lines alike).
#[cfg(not(windows))]
fn runs_under_unit(cgroup: &str, unit: &str) -> bool {
    let want = format!("{unit}.service");
    cgroup.lines().filter_map(|l| l.splitn(3, ':').nth(2)).any(|p| p.trim_end().rsplit('/').next() == Some(want.as_str()))
}

/// This process's /proc/self/cgroup text (empty when unreadable). Debug builds (the tests' binary)
/// read the file `REA_TEST_PROC_CGROUP` names instead, when set; release builds never do.
#[cfg(not(windows))]
fn own_cgroup() -> String {
    #[cfg(debug_assertions)]
    if let Some(p) = std::env::var_os("REA_TEST_PROC_CGROUP") {
        return std::fs::read_to_string(p).unwrap_or_default();
    }
    std::fs::read_to_string("/proc/self/cgroup").unwrap_or_default()
}

/// `systemctl --user daemon-reload`, best effort, at most 5 s.
#[cfg(not(windows))]
fn daemon_reload() {
    use std::process::{Command, Stdio};
    let Ok(mut c) = Command::new("systemctl").args(["--user", "daemon-reload"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn() else { return };
    for _ in 0..50 {
        if matches!(c.try_wait(), Ok(Some(_))) {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(100));
    }
    let _ = c.kill();
    let _ = c.wait();
}

// ---- the commands -------------------------------------------------------------------------------

/// The program and home an entry names for this process: the program resolved like
/// /proc/self/exe on Linux; the home as this process names it (made absolute, not canonicalized),
/// so the daemon the entry starts resolves the same entry name (the default home's plain name, or
/// `-<tag>`), and revocation and `autostart status` from that daemon find this entry. Windows:
/// canonicalize would add `\\?\`, which neither a Run value nor the desktop's spelling uses.
fn program_and_home(home: &Home) -> Result<(PathBuf, PathBuf)> {
    let exe = std::env::current_exe().context("cannot find this program")?;
    #[cfg(not(windows))]
    let exe = std::fs::canonicalize(&exe).unwrap_or(exe);
    let app_home = std::path::absolute(&home.app_home).unwrap_or_else(|_| home.app_home.clone());
    Ok((exe, app_home))
}

/// Writes the autostart entry for this home and session (and removes this home's 0.8.0 entry).
pub fn enable(home: &Home, session: &str) -> Result<Value> {
    let (exe, app_home) = program_and_home(home)?;
    enable_with(home, session, &exe, &app_home)
}

#[cfg(not(windows))]
fn enable_with(home: &Home, session: &str, exe: &Path, app_home: &Path) -> Result<Value> {
    let env = Env::from_process();
    let cfg = &env.config_dir;
    let sfx = suffix(home);
    let name = format!("{}{sfx}", paths::CONNECTOR_NAME);
    let legacy_name = format!("{}{sfx}", paths::LEGACY_CONNECTOR_NAME);
    let mut v = if has_systemd() {
        let unit = write_unit(cfg, &name, &systemd_text(exe, app_home, session), true)?;
        json!({"kind": "systemd", "unit": paths::display_path(&unit)})
    } else {
        let file = write_desktop(cfg, &name, &desktop_text(exe, app_home, session))?;
        json!({"kind": "xdg-autostart", "file": paths::display_path(&file)})
    };
    let retired = retire_legacy(cfg, &legacy_name, home, &env)?;
    if !retired.is_empty() {
        v["replaced"] = json!(retired);
    }
    Ok(v)
}

/// Removes the autostart entry for this home, and its 0.8.0 entry (missing entries are fine).
#[cfg(not(windows))]
pub fn disable(home: &Home) -> Result<Value> {
    let env = Env::from_process();
    let cfg = &env.config_dir;
    let sfx = suffix(home);
    let name = format!("{}{sfx}", paths::CONNECTOR_NAME);
    let mut removed = Vec::new();
    for p in [wants_link(cfg, &name), unit_path(cfg, &name), desktop_path(cfg, &name)] {
        if std::fs::symlink_metadata(&p).is_ok() {
            std::fs::remove_file(&p)?;
            removed.push(paths::display_path(&p));
        }
    }
    removed.extend(retire_legacy(cfg, &format!("{}{sfx}", paths::LEGACY_CONNECTOR_NAME), home, &env)?);
    Ok(json!({"removed": removed}))
}

/// Whether an entry starts this home: its own, or its 0.8.0 entry not replaced yet.
#[cfg(not(windows))]
pub fn enabled(home: &Home) -> bool {
    let env = Env::from_process();
    let cfg = &env.config_dir;
    let sfx = suffix(home);
    let name = format!("{}{sfx}", paths::CONNECTOR_NAME);
    unit_path(cfg, &name).exists() || desktop_path(cfg, &name).exists() || legacy_entries(cfg, &format!("{}{sfx}", paths::LEGACY_CONNECTOR_NAME)).iter().any(|l| l.verdict(home, &env).is_ok())
}

/// The 0.8.0 entries under this home's name that are still there, and why (`autostart status`).
#[cfg(not(windows))]
pub fn legacy_status(home: &Home) -> Value {
    let env = Env::from_process();
    let sfx = suffix(home);
    report(&legacy_entries(&env.config_dir, &format!("{}{sfx}", paths::LEGACY_CONNECTOR_NAME)), home, &env, sfx.is_empty())
}

/// M09 S3 (design M3): replaces the default home's 0.8.0 entry. The caller (cli.rs) runs it on
/// every start whose home is the default one after the M1 move; with nothing to replace it only
/// looks. A failure leaves the old entry (it still starts the connector through the compat link)
/// and the next start tries again.
///
/// When this process is itself the service of the 0.8.0 unit (the first boot after the upgrade:
/// the 0.8.0 unit starts this program through the compat link), there is no daemon-reload: a
/// reload would turn the running service into a "not-found" unit with default settings (no
/// Restart=on-failure, no KillMode=process) for the rest of the login. systemd reads the new unit
/// and link when the user manager next starts.
#[cfg(not(windows))]
pub fn migrate_legacy(home: &Home) -> Result<Value> {
    let (exe, app_home) = program_and_home(home)?;
    let env = Env::from_process();
    let (mut v, units) = migrate_in(&env.config_dir, paths::CONNECTOR_NAME, paths::LEGACY_CONNECTOR_NAME, home, &env, &exe, &app_home)?;
    if units {
        if runs_under_unit(&own_cgroup(), paths::LEGACY_CONNECTOR_NAME) {
            v["daemon_reload"] = json!("deferred: this connector runs under the 0.8.0 unit; systemd reads the new unit at its next start");
        } else {
            daemon_reload();
            v["daemon_reload"] = json!("done");
        }
    }
    Ok(v)
}

// ---- Windows ------------------------------------------------------------------------------------

#[cfg(windows)]
mod win {
    #![allow(unsafe_code)]
    use anyhow::{Result, bail};
    use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_EXPAND_SZ, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW};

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
        // SAFETY: `h` was opened above and is closed once.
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
        // SAFETY: `h` was opened above and is closed once.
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
        // SAFETY: `h` was opened above and is closed once.
        unsafe { RegCloseKey(h) };
        rc == 0
    }

    /// The text of a string value, or None (missing, or not a string).
    pub fn get(value: &str) -> Option<String> {
        let h = open(KEY_QUERY_VALUE).ok()?;
        let name = wide(value);
        let (mut ty, mut len) = (0u32, 0u32);
        // SAFETY: asks for the type and byte size only; `ty` and `len` outlive the call.
        let rc = unsafe { RegQueryValueExW(h, name.as_ptr(), std::ptr::null(), &mut ty, std::ptr::null_mut(), &mut len) };
        let mut buf = vec![0u16; (len as usize).div_ceil(2) + 1];
        let mut cap = (buf.len() * 2) as u32;
        let rc = if rc == 0 && (ty == REG_SZ || ty == REG_EXPAND_SZ) {
            // SAFETY: `buf` holds `cap` bytes, and the call writes at most `cap` bytes.
            unsafe { RegQueryValueExW(h, name.as_ptr(), std::ptr::null(), &mut ty, buf.as_mut_ptr() as *mut u8, &mut cap) }
        } else {
            1
        };
        // SAFETY: `h` was opened above and is closed once.
        unsafe { RegCloseKey(h) };
        if rc != 0 {
            return None;
        }
        buf.truncate((cap as usize / 2).min(buf.len()));
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        Some(String::from_utf16_lossy(&buf[..end]))
    }
}

/// The Run value name: `OpTermixConnector[-<tag>]`.
#[cfg(windows)]
fn value_name(home: &Home) -> String {
    format!("OpTermixConnector{}", suffix(home))
}

/// The 0.8.0 Run value name.
#[cfg(windows)]
fn legacy_value_name(home: &Home) -> String {
    format!("{}{}", LEGACY_RUN_VALUE, suffix(home))
}

/// 0.8.0's Run value name for the default home.
#[cfg(windows)]
const LEGACY_RUN_VALUE: &str = "HerdrREAConnector"; // name-check: keep (0.8.0 Run value, autostart migration)

/// `"<program>" run --home "<home>" --session "<session>"` (quotes dropped from the words).
#[cfg(windows)]
fn run_data(exe: &Path, app_home: &Path, session: &str) -> String {
    let q = |s: &str| format!("\"{}\"", s.replace('"', ""));
    format!("{} run --home {} --session {}", q(&exe.to_string_lossy()), q(&app_home.to_string_lossy()), q(session))
}

#[cfg(windows)]
fn legacy_entries(value: &str) -> Vec<Legacy> {
    // No marker fits in a Run value: one of 0.8.0's name is the connector's.
    win::get(value).map(|data| Legacy { kind: "hkcu-run", entry: value.to_owned(), owned: true, run: parse_run(&split_words(&data, false)) }).into_iter().collect()
}

#[cfg(windows)]
fn retire_legacy(home: &Home, env: &Env) -> Result<Vec<String>> {
    let mut removed = Vec::new();
    for l in legacy_entries(&legacy_value_name(home)) {
        if l.verdict(home, env).is_ok() {
            win::delete(&l.entry)?;
            removed.push(l.entry);
        }
    }
    Ok(removed)
}

#[cfg(windows)]
fn enable_with(home: &Home, session: &str, exe: &Path, app_home: &Path) -> Result<Value> {
    win::set(&value_name(home), &run_data(exe, app_home, session))?;
    let mut v = json!({"kind": "hkcu-run", "value": value_name(home)});
    let retired = retire_legacy(home, &Env::from_process())?;
    if !retired.is_empty() {
        v["replaced"] = json!(retired);
    }
    Ok(v)
}

#[cfg(windows)]
pub fn disable(home: &Home) -> Result<Value> {
    win::delete(&value_name(home))?;
    let mut removed = vec![value_name(home)];
    removed.extend(retire_legacy(home, &Env::from_process())?);
    Ok(json!({"removed": removed}))
}

#[cfg(windows)]
pub fn enabled(home: &Home) -> bool {
    let env = Env::from_process();
    win::exists(&value_name(home)) || legacy_entries(&legacy_value_name(home)).iter().any(|l| l.verdict(home, &env).is_ok())
}

#[cfg(windows)]
pub fn legacy_status(home: &Home) -> Value {
    let env = Env::from_process();
    report(&legacy_entries(&legacy_value_name(home)), home, &env, suffix(home).is_empty())
}

/// M09 S3 (design M3): replaces the default home's 0.8.0 Run value [`LEGACY_RUN_VALUE`] with
/// `OpTermixConnector` (this program, the same session, this home). See the Linux version.
#[cfg(windows)]
pub fn migrate_legacy(home: &Home) -> Result<Value> {
    let (exe, app_home) = program_and_home(home)?;
    let env = Env::from_process();
    let (mut replaced, mut left) = (Vec::new(), Vec::new());
    for l in legacy_entries(&legacy_value_name(home)) {
        match l.verdict(home, &env) {
            Ok(session) => {
                if !win::exists(&value_name(home)) {
                    win::set(&value_name(home), &run_data(&exe, &app_home, &session))?;
                }
                win::delete(&l.entry)?;
                replaced.push(json!({"kind": l.kind, "from": l.entry, "to": value_name(home), "session": session}));
            }
            Err(why) => left.push(json!({"kind": l.kind, "entry": l.entry, "note": why})),
        }
    }
    // This home's own value, written by `enable` while the M1 move was deferred, still naming the
    // 0.8.0 folder: rewritten to name this home, with the same session.
    let mut updated = Vec::new();
    if let Some(run) = win::get(&value_name(home)).and_then(|d| parse_run(&split_words(&d, false)))
        && names_moved_home(&run.home, home, &env)
    {
        win::set(&value_name(home), &run_data(&exe, &app_home, &run.session))?;
        updated.push(json!({"kind": "hkcu-run", "entry": value_name(home), "session": run.session}));
    }
    Ok(json!({"replaced": replaced, "left": left, "updated": updated}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quoting_keeps_arguments_whole() {
        assert_eq!(systemd_quote("/home/a b/50%\"x\\"), "\"/home/a b/50%%\\\"x\\\\\"");
        assert_eq!(desktop_quote("/opt/$x `y`"), "\"/opt/\\$x \\`y\\`\"");
    }

    /// M09 S3: a command line `enable` writes reads back word for word, whatever the paths hold.
    #[test]
    fn written_command_lines_read_back() {
        let w = |v: &[&str]| v.iter().map(|s| s.to_string()).collect::<Vec<_>>();
        for (prog, home, session) in [("/opt/old/old-connector", "/home/a/.config/old", "rea-m09-s3"), ("/opt/a b/50%\"x\\", "/home/$x `y`/h", "s %% \\ \"q\"")] {
            let unit = format!("{} run --home {} --session {}", systemd_quote(prog), systemd_quote(home), systemd_quote(session));
            let words: Vec<String> = split_words(&unit, true).into_iter().map(|w| w.replace("%%", "%")).collect();
            assert_eq!(words, w(&[prog, "run", "--home", home, "--session", session]), "{unit}");
            let desk = format!("{} run --home {} --session {}", desktop_quote(prog), desktop_quote(home), desktop_quote(session));
            assert_eq!(split_words(&desk, true), w(&[prog, "run", "--home", home, "--session", session]), "{desk}");
        }
        let run = "\"C:\\Users\\a\\AppData\\Local\\Programs\\Old Name\\old-connector.exe\" run --home \"C:\\Users\\a\\.config\\old\" --session \"rea-m09-s3\"";
        let r = parse_run(&split_words(run, false)).unwrap();
        assert_eq!((r.home, r.session.as_str()), (PathBuf::from("C:\\Users\\a\\.config\\old"), "rea-m09-s3"));
        assert!(parse_run(&w(&["/x", "status", "--home", "/h", "--session", "s"])).is_none());
        assert!(parse_run(&w(&["/x", "run", "--home", "/h"])).is_none());
    }
}

/// M09 S3 (design M3) on Linux, in a folder of its own: the config folder and environment are
/// passed in, so the real HOME, XDG folders and the user's systemd are never read or reloaded.
#[cfg(all(test, not(windows)))]
mod linux_tests {
    use super::*;

    const EXE: &str = "/opt/optermix/optermix-connector";

    /// 0.8.0's program path.
    fn old_exe() -> String {
        format!("/opt/{}/{}", paths::LEGACY_HOME_FOLDER, paths::LEGACY_CONNECTOR_NAME)
    }

    /// A 0.8.0 unit, word for word as 0.8.0's `enable` wrote it.
    fn unit_080(exe: &str, home: &Path, session: &str) -> String {
        format!(
            "# Written by {} autostart enable (Keep remote access after sign-in).\n[Unit]\nDescription={} connector\n# Skipped, not restarted every 10 s, once the program is gone (package removed).\nConditionFileIsExecutable={}\n\n[Service]\nType=simple\nExecStart={} run --home {} --session {}\nRestart=on-failure\nRestartSec=10\nRestartPreventExitStatus=3\nKillMode=process\n\n[Install]\nWantedBy=default.target\n",
            paths::LEGACY_CONNECTOR_NAME,
            paths::LEGACY_PRODUCT,
            exe.replace('%', "%%"),
            systemd_quote(exe),
            systemd_quote(&home.to_string_lossy()),
            systemd_quote(session)
        )
    }

    /// A 0.8.0 desktop file, word for word as 0.8.0's `enable` wrote it.
    fn desktop_080(exe: &str, home: &Path, session: &str) -> String {
        format!(
            "[Desktop Entry]\nType=Application\nName={} connector\nExec={} run --home {} --session {}\nNoDisplay=true\nX-GNOME-Autostart-enabled=true\n",
            paths::LEGACY_PRODUCT,
            desktop_quote(exe),
            desktop_quote(&home.to_string_lossy()),
            desktop_quote(session)
        )
    }

    struct Fx {
        base: PathBuf,
        env: Env,
        home: Home,
    }

    impl Drop for Fx {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.base);
        }
    }

    /// The default home after the M1 move, under a fresh config folder.
    fn fx(tag: &str) -> Fx {
        let base = std::env::temp_dir().join(format!("rea-m09-s3-{tag}-{}", paths::random_hex(4)));
        let env = Env { explicit_home: None, config_dir: base.join("config") };
        std::fs::create_dir_all(env.new_home().join("connector")).unwrap();
        let home = Home::resolve(Some(&env.new_home()));
        Fx { base, env, home }
    }

    fn seed_unit(f: &Fx, name: &str, text: &str, link: bool) {
        std::fs::create_dir_all(f.env.config_dir.join("systemd/user/default.target.wants")).unwrap();
        std::fs::write(unit_path(&f.env.config_dir, name), text).unwrap();
        if link {
            std::os::unix::fs::symlink(format!("../{name}.service"), wants_link(&f.env.config_dir, name)).unwrap();
        }
    }

    fn migrate(f: &Fx) -> (Value, bool) {
        migrate_in(&f.env.config_dir, paths::CONNECTOR_NAME, paths::LEGACY_CONNECTOR_NAME, &f.home, &f.env, Path::new(EXE), &f.env.new_home()).unwrap()
    }

    #[test]
    fn the_080_unit_is_replaced_with_its_session_and_link() {
        let f = fx("unit");
        let cfg = &f.env.config_dir;
        seed_unit(&f, paths::LEGACY_CONNECTOR_NAME, &unit_080(&old_exe(), &f.env.legacy_home(), "rea-m09-s3 one"), true);
        let (v, units) = migrate(&f);
        assert!(units, "{v}");
        assert_eq!(v["replaced"].as_array().unwrap().len(), 1, "{v}");
        assert_eq!(v["replaced"][0]["session"], "rea-m09-s3 one");
        let text = std::fs::read_to_string(unit_path(cfg, paths::CONNECTOR_NAME)).unwrap();
        assert!(text.starts_with(&marker(paths::CONNECTOR_NAME)), "{text}");
        assert!(text.contains(&format!("Description={} connector\n", paths::PRODUCT)), "{text}");
        let exec = format!("ExecStart=\"{EXE}\" run --home \"{}\" --session \"rea-m09-s3 one\"\n", f.env.new_home().display());
        assert!(text.contains(&exec), "{text}");
        assert_eq!(std::fs::read_link(wants_link(cfg, paths::CONNECTOR_NAME)).unwrap(), PathBuf::from(format!("../{}.service", paths::CONNECTOR_NAME)));
        assert!(std::fs::symlink_metadata(unit_path(cfg, paths::LEGACY_CONNECTOR_NAME)).is_err());
        assert!(std::fs::symlink_metadata(wants_link(cfg, paths::LEGACY_CONNECTOR_NAME)).is_err());
        // Every later start: nothing more to do, no reload.
        let (v, units) = migrate(&f);
        assert!(!units && v["replaced"].as_array().unwrap().is_empty() && v["left"].as_array().unwrap().is_empty(), "{v}");
        assert_eq!(std::fs::read_to_string(unit_path(cfg, paths::CONNECTOR_NAME)).unwrap(), text);
    }

    #[test]
    fn a_disabled_080_unit_stays_disabled() {
        let f = fx("nolink");
        let cfg = &f.env.config_dir;
        seed_unit(&f, paths::LEGACY_CONNECTOR_NAME, &unit_080(&old_exe(), &f.env.legacy_home(), "rea-m09-s3"), false);
        let (v, _) = migrate(&f);
        assert_eq!(v["replaced"].as_array().unwrap().len(), 1, "{v}");
        assert!(unit_path(cfg, paths::CONNECTOR_NAME).is_file());
        assert!(std::fs::symlink_metadata(wants_link(cfg, paths::CONNECTOR_NAME)).is_err(), "no link where 0.8.0 had none");
    }

    #[test]
    fn units_without_the_marker_or_for_another_home_are_left() {
        let f = fx("left");
        let cfg = &f.env.config_dir;
        // No marker (the person's own unit of that name).
        let mine = unit_080(&old_exe(), &f.env.legacy_home(), "rea-m09-s3").replacen("# Written by", "# Mine, after", 1);
        seed_unit(&f, paths::LEGACY_CONNECTOR_NAME, &mine, true);
        let (v, units) = migrate(&f);
        assert!(!units && v["replaced"].as_array().unwrap().is_empty(), "{v}");
        assert!(v["left"][0]["note"].as_str().unwrap().contains("no marker"), "{v}");
        assert_eq!(std::fs::read_to_string(unit_path(cfg, paths::LEGACY_CONNECTOR_NAME)).unwrap(), mine);
        assert!(std::fs::symlink_metadata(wants_link(cfg, paths::LEGACY_CONNECTOR_NAME)).is_ok());
        assert!(!unit_path(cfg, paths::CONNECTOR_NAME).exists());
        // Marked, but it starts another home (HERDR_APP_HOME of 0.8.0): left too.
        let other = f.base.join("elsewhere");
        seed_unit(&f, paths::LEGACY_CONNECTOR_NAME, &unit_080(&old_exe(), &other, "rea-m09-s3"), false);
        let (v, _) = migrate(&f);
        assert!(v["left"][0]["note"].as_str().unwrap().contains("another app home"), "{v}");
        assert!(unit_path(cfg, paths::LEGACY_CONNECTOR_NAME).is_file() && !unit_path(cfg, paths::CONNECTOR_NAME).exists());
        // Neither is reported as this home's entry, and disable-style retirement keeps them.
        assert!(retire_legacy(cfg, paths::LEGACY_CONNECTOR_NAME, &f.home, &f.env).unwrap().is_empty());
        assert!(unit_path(cfg, paths::LEGACY_CONNECTOR_NAME).is_file());
    }

    #[test]
    fn the_080_desktop_file_is_replaced() {
        let f = fx("xdg");
        let cfg = &f.env.config_dir;
        std::fs::create_dir_all(cfg.join("autostart")).unwrap();
        std::fs::write(desktop_path(cfg, paths::LEGACY_CONNECTOR_NAME), desktop_080(&format!("/usr/bin/{}", paths::LEGACY_CONNECTOR_NAME), &f.env.legacy_home(), "rea-m09-s3 $x")).unwrap();
        let (v, units) = migrate(&f);
        assert!(!units, "no systemd unit changed: no reload");
        assert_eq!(v["replaced"][0]["kind"], "xdg-autostart", "{v}");
        let text = std::fs::read_to_string(desktop_path(cfg, paths::CONNECTOR_NAME)).unwrap();
        assert!(text.starts_with(&marker(paths::CONNECTOR_NAME)), "{text}");
        assert!(text.contains(&format!("Exec=\"{EXE}\" run --home \"{}\" --session \"rea-m09-s3 \\$x\"\n", f.env.new_home().display())), "{text}");
        assert!(!desktop_path(cfg, paths::LEGACY_CONNECTOR_NAME).exists());
        // A desktop file of that name that 0.8.0 did not write is left.
        std::fs::write(desktop_path(cfg, paths::LEGACY_CONNECTOR_NAME), "[Desktop Entry]\nType=Application\nName=Something else\nExec=/usr/bin/true run --home /x --session y\n").unwrap();
        let (v, _) = migrate(&f);
        assert_eq!(v["left"].as_array().unwrap().len(), 1, "{v}");
        assert!(desktop_path(cfg, paths::LEGACY_CONNECTOR_NAME).exists());
    }

    /// A 0.9.0 unit already there is kept; the 0.8.0 one still goes, and its link moves.
    #[test]
    fn an_existing_new_unit_is_kept() {
        let f = fx("both");
        let cfg = &f.env.config_dir;
        seed_unit(&f, paths::LEGACY_CONNECTOR_NAME, &unit_080(&old_exe(), &f.env.legacy_home(), "old-session"), true);
        let mine = systemd_text(Path::new(EXE), &f.env.new_home(), "new-session");
        seed_unit(&f, paths::CONNECTOR_NAME, &mine, false);
        let (v, _) = migrate(&f);
        assert_eq!(v["replaced"].as_array().unwrap().len(), 1, "{v}");
        assert_eq!(std::fs::read_to_string(unit_path(cfg, paths::CONNECTOR_NAME)).unwrap(), mine);
        assert!(std::fs::symlink_metadata(wants_link(cfg, paths::CONNECTOR_NAME)).is_ok());
        assert!(!unit_path(cfg, paths::LEGACY_CONNECTOR_NAME).exists());
    }

    /// M09 S3 review: a 0.9.0 entry that `enable` wrote while the M1 move was deferred names the
    /// 0.8.0 folder; after the move it is rewritten to name the new home, with the same session
    /// and its link as it was. Entries naming another home, or not ours, are left.
    #[test]
    fn a_new_entry_naming_the_old_folder_is_rewritten_after_the_move() {
        let f = fx("stale");
        let cfg = &f.env.config_dir;
        seed_unit(&f, paths::CONNECTOR_NAME, &systemd_text(Path::new(EXE), &f.env.legacy_home(), "rea-m09-s3 kept"), true);
        std::fs::create_dir_all(cfg.join("autostart")).unwrap();
        std::fs::write(desktop_path(cfg, paths::CONNECTOR_NAME), desktop_text(Path::new(EXE), &f.env.legacy_home(), "rea-m09-s3 d")).unwrap();
        let (v, units) = migrate(&f);
        assert!(units, "a unit changed: reload wanted: {v}");
        assert_eq!(v["updated"].as_array().unwrap().len(), 2, "{v}");
        assert!(v["replaced"].as_array().unwrap().is_empty(), "{v}");
        let text = std::fs::read_to_string(unit_path(cfg, paths::CONNECTOR_NAME)).unwrap();
        assert!(text.contains(&format!("ExecStart=\"{EXE}\" run --home \"{}\" --session \"rea-m09-s3 kept\"\n", f.env.new_home().display())), "{text}");
        assert_eq!(std::fs::read_link(wants_link(cfg, paths::CONNECTOR_NAME)).unwrap(), PathBuf::from(format!("../{}.service", paths::CONNECTOR_NAME)));
        let desk = std::fs::read_to_string(desktop_path(cfg, paths::CONNECTOR_NAME)).unwrap();
        assert!(desk.contains(&format!(" run --home \"{}\" --session \"rea-m09-s3 d\"\n", f.env.new_home().display())), "{desk}");
        // Now it names the new home: nothing more to do.
        let (v, units) = migrate(&f);
        assert!(!units && v["updated"].as_array().unwrap().is_empty(), "{v}");
        // A new-name unit for another home, or one without the new marker, is left.
        let other = systemd_text(Path::new(EXE), &f.base.join("elsewhere"), "s");
        std::fs::write(unit_path(cfg, paths::CONNECTOR_NAME), &other).unwrap();
        let unmarked = systemd_text(Path::new(EXE), &f.env.legacy_home(), "s").replacen("# Written by", "# Mine, after", 1);
        std::fs::write(desktop_path(cfg, paths::CONNECTOR_NAME), &unmarked).unwrap();
        let (v, units) = migrate(&f);
        assert!(!units && v["updated"].as_array().unwrap().is_empty(), "{v}");
        assert_eq!(std::fs::read_to_string(unit_path(cfg, paths::CONNECTOR_NAME)).unwrap(), other);
        assert_eq!(std::fs::read_to_string(desktop_path(cfg, paths::CONNECTOR_NAME)).unwrap(), unmarked);
    }

    /// M09 S3 review: the service of the 0.8.0 unit is recognized from /proc/self/cgroup (v2 and
    /// v1 lines); other units, tagged names, scopes and an empty file are not it.
    #[test]
    fn the_080_service_is_recognized_from_the_cgroup() {
        let n = paths::LEGACY_CONNECTOR_NAME;
        let v2 = format!("0::/user.slice/user-1000.slice/user@1000.service/app.slice/{n}.service\n");
        assert!(runs_under_unit(&v2, n));
        let v1 = format!("12:pids:/user.slice\n1:name=systemd:/user.slice/user-1000.slice/user@1000.service/{n}.service\n");
        assert!(runs_under_unit(&v1, n));
        for no in [
            String::new(),
            "0::/user.slice/user-1000.slice/user@1000.service/app.slice/app-gnome-terminal-1.scope\n".to_owned(),
            format!("0::/user.slice/user-1000.slice/user@1000.service/app.slice/{n}-1a2b3c4d.service\n"),
            format!("0::/user.slice/user-1000.slice/user@1000.service/app.slice/{}.service\n", paths::CONNECTOR_NAME),
        ] {
            assert!(!runs_under_unit(&no, n), "{no}");
        }
    }

    /// The new name's report: a non-default home's 0.8.0 entry is reported as left, the default
    /// home's one as replaced at the next start, and someone else's as not ours.
    #[test]
    fn status_reports_what_is_left() {
        let f = fx("report");
        let cfg = &f.env.config_dir;
        let other = Home::resolve(Some(&f.base.join("sandbox")));
        std::fs::create_dir_all(&other.app_home).unwrap();
        let tagged = format!("{}-{}", paths::LEGACY_CONNECTOR_NAME, other.home_tag());
        seed_unit(&f, &tagged, &unit_080(&old_exe(), &other.app_home, "rea-m09-s3"), true);
        let v = report(&legacy_entries(cfg, &tagged), &other, &f.env, false);
        assert!(v[0]["note"].as_str().unwrap().contains("other than the default"), "{v}");
        // Its own retirement (enable or disable of that home) removes it, link included.
        assert_eq!(retire_legacy(cfg, &tagged, &other, &f.env).unwrap().len(), 2);
        assert!(!unit_path(cfg, &tagged).exists() && std::fs::symlink_metadata(wants_link(cfg, &tagged)).is_err());
    }
}
