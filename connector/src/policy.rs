//! `connector/policy.json`: the local consent (contract pairing_flow 6). Written once by the
//! connector when the Hub approves this device (only if it does not exist yet), and changed only
//! locally with `policy set`, `enable` and `disable`. The Hub never writes it.
//!
//! A missing, unreadable or invalid policy file denies everything (remote access off): the kill
//! switch fails closed.

use crate::paths::{self, Home};
use anyhow::{Context, Result, bail};
use rea_protocol::wire_connector::{LocalPolicy, Root};
use rea_protocol::{ids, limits, paths as rpaths, sanitize};
use serde_json::Value;
use std::path::{Path, PathBuf};

/// The policy in force: the file's, or `None` (everything denied).
pub fn load(home: &Home) -> Option<LocalPolicy> {
    match paths::read_json::<LocalPolicy>(&home.policy_json(), 256 * 1024) {
        Ok(Some(p)) if p.v == 1 && p.wire().check().is_ok() => Some(p),
        _ => None,
    }
}

/// The policy with remote access off and every capability denied (what a missing file means).
pub fn denied() -> LocalPolicy {
    let mut p = LocalPolicy { remote_access: false, ..LocalPolicy::default() };
    p.capabilities.view = false;
    p.capabilities.layout_edit = false;
    p
}

pub fn effective(home: &Home) -> LocalPolicy {
    load(home).unwrap_or_else(denied)
}

pub fn save(home: &Home, p: &LocalPolicy) -> Result<()> {
    p.wire().check().map_err(anyhow::Error::msg)?;
    paths::write_json(&home.policy_json(), p)
}

/// At approval: writes the default policy only if there is none (never overwrites a choice).
pub fn write_default_if_absent(home: &Home) -> Result<bool> {
    if home.policy_json().exists() {
        return Ok(false);
    }
    save(home, &LocalPolicy::default())?;
    Ok(true)
}

fn parse_bool(v: &str) -> Result<bool> {
    match v {
        "true" | "1" | "on" | "yes" => Ok(true),
        "false" | "0" | "off" | "no" => Ok(false),
        _ => bail!("{v:?} is not true or false"),
    }
}

/// A folder the policy may name: absolute, lexically clean, an existing directory; stored in
/// canonical form.
fn canonical_folder(p: &str) -> Result<String> {
    rpaths::check_path(p, true).map_err(anyhow::Error::msg)?;
    let c = std::fs::canonicalize(p).with_context(|| format!("{p} does not exist"))?;
    if !c.is_dir() {
        bail!("{p} is not a folder");
    }
    Ok(c.to_string_lossy().into_owned())
}

/// `policy set <key>=<value>`: `remote_access`, `capabilities.<name>`, `sync.<topic>`,
/// `autostart` (booleans); `start_roots` (a JSON array of absolute folders) and `roots` (a JSON
/// array of `{id, label, path}`).
pub fn set(p: &mut LocalPolicy, assignment: &str) -> Result<()> {
    let (key, value) = assignment.split_once('=').context("expected <key>=<value>")?;
    let key = key.trim();
    let value = value.trim();
    match key {
        "remote_access" => p.remote_access = parse_bool(value)?,
        "autostart" => p.autostart = parse_bool(value)?,
        "start_roots" => {
            let list: Vec<String> = serde_json::from_str(value).context("start_roots is a JSON array of folders")?;
            if list.len() > limits::HELLO_LIST_MAX {
                bail!("at most {} start roots", limits::HELLO_LIST_MAX);
            }
            p.start_roots = list.iter().map(|f| canonical_folder(f)).collect::<Result<_>>()?;
        }
        "roots" => {
            let list: Vec<Value> = serde_json::from_str(value).context("roots is a JSON array of {id, label, path}")?;
            if list.len() > limits::HELLO_LIST_MAX {
                bail!("at most {} roots", limits::HELLO_LIST_MAX);
            }
            let mut out = Vec::new();
            for r in list {
                let r: Root = serde_json::from_value(r).context("a root is {id, label, path}")?;
                if !ids::is_doc_id(&r.id) || out.iter().any(|x: &Root| x.id == r.id) {
                    bail!("root id {:?} is not a unique id", r.id);
                }
                out.push(Root { id: r.id, label: sanitize::display(&r.label, limits::DISPLAY_NAME_MAX_CHARS), path: canonical_folder(&r.path)? });
            }
            p.roots = out;
        }
        _ => {
            if let Some(cap) = key.strip_prefix("capabilities.") {
                let b = parse_bool(value)?;
                let c = &mut p.capabilities;
                match cap {
                    "view" => c.view = b,
                    "layout_edit" => c.layout_edit = b,
                    "control" => c.control = b,
                    "start" => c.start = b,
                    "end" => c.end = b,
                    "files" => c.files = b,
                    "git" => c.git = b,
                    "agent_answer" => c.agent_answer = b,
                    _ => bail!("unknown capability {cap:?}"),
                }
            } else if let Some(topic) = key.strip_prefix("sync.") {
                let b = parse_bool(value)?;
                let s = &mut p.sync;
                match topic {
                    "prefs" => s.prefs = b,
                    "theme" => s.theme = b,
                    "fonts" => s.fonts = b,
                    "terminal" => s.terminal = b,
                    _ => bail!("unknown sync topic {topic:?}"),
                }
            } else {
                bail!("unknown policy key {key:?}");
            }
        }
    }
    p.wire().check().map_err(anyhow::Error::msg)
}

/// S14 review round 3 (TM-11, TM-19): what sharing a folder with Files means for the app's own
/// folder and the home folder. With `refuse` (the roots were just set), a shared folder at or
/// inside the app home is refused: nothing in it is ever read or written from the Hub (Files
/// refuses it anyway). A shared folder that holds the home folder or the app home is accepted with
/// a warning (the answer): a client with Files can write the person's dotfiles, some of which run
/// programs at the next login; the app's own folder and git's own settings stay out of its reach.
pub fn root_warnings(p: &LocalPolicy, app_home: &Path, refuse: bool) -> Result<Vec<String>> {
    let app = crate::files::planned(app_home);
    let home = std::env::home_dir().filter(|h| h.is_absolute()).map(|h| crate::files::planned(&h));
    let mut warnings = Vec::new();
    for r in &p.roots {
        let root = Path::new(&r.path);
        if within(root, &app) {
            if refuse {
                bail!("{} is inside this app's own folder ({}), which is never shared: nothing in it is read or written from the Hub", r.path, app.display());
            }
            continue;
        }
        if home.as_deref().is_some_and(|h| within(h, root)) {
            warnings.push(format!(
                "{} holds your home folder: with Files on, a client of the Hub can read and change everything in it, your dotfiles included (.bashrc, .profile, autostart entries and others run programs when you next log in). This app's own folder and git's own settings are never read or written from the Hub. Share a project folder instead when you can.",
                r.path
            ));
        } else if within(&app, root) {
            warnings.push(format!("{} holds this app's own folder ({}): nothing in that folder is read or written from the Hub.", r.path, app.display()));
        }
    }
    Ok(warnings)
}

/// The one answer for a folder that is refused: missing, not a folder, or outside the roots all
/// read the same, so a Hub cannot probe which paths exist on this machine.
pub const NOT_UNDER_START_ROOTS: &str = "the folder is not under this machine's start roots";

/// Canonicalizes a client folder and requires it under one of `start_roots` (contract
/// terminal.start cwd and space folders, amendment `Op::start_paths`). Returns the canonical path.
/// (A path is not refused lexically first: folders the desktop wrote may reach a root through a
/// symlink, and the single answer already hides whether a path outside the roots exists.)
pub fn under_start_roots(policy: &LocalPolicy, folder: &str) -> Result<PathBuf, String> {
    rpaths::check_path(folder, true)?;
    let roots: Vec<PathBuf> = policy.start_roots.iter().filter_map(|r| std::fs::canonicalize(r).ok()).collect();
    let canonical = std::fs::canonicalize(folder).map_err(|_| NOT_UNDER_START_ROOTS.to_string())?;
    if canonical.is_dir() && roots.iter().any(|root| within(&canonical, root)) { Ok(canonical) } else { Err(NOT_UNDER_START_ROOTS.into()) }
}

/// Whether `p` is `root` or below it (component-wise; case-insensitive on Windows).
pub fn within(p: &Path, root: &Path) -> bool {
    #[cfg(windows)]
    {
        let lower = |x: &Path| PathBuf::from(x.to_string_lossy().to_lowercase());
        lower(p).starts_with(lower(root))
    }
    #[cfg(not(windows))]
    {
        p.starts_with(root)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn set_parses_keys_and_refuses_unknown_ones() {
        let mut p = LocalPolicy::default();
        set(&mut p, "capabilities.control=true").unwrap();
        set(&mut p, "sync.theme=on").unwrap();
        set(&mut p, "remote_access=false").unwrap();
        assert!(p.capabilities.control && p.sync.theme && !p.remote_access);
        for bad in ["capabilities.root=true", "x=1", "remote_access=maybe", "noequals", "start_roots=[\"relative\"]", "start_roots=[\"/no/such/folder/rea-m08\"]"] {
            assert!(set(&mut p, bad).is_err(), "{bad}");
        }
        let tmp = std::env::temp_dir();
        set(&mut p, &format!("start_roots=[{:?}]", tmp.to_string_lossy())).unwrap();
        assert_eq!(p.start_roots.len(), 1);
        let inside = under_start_roots(&p, &tmp.to_string_lossy());
        assert!(inside.is_ok());
        assert!(under_start_roots(&p, "/").is_err() || tmp == Path::new("/"));
        assert!(under_start_roots(&p, "/etc/../etc").is_err(), "'..' refused lexically");
        // Missing, a file, outside: one answer (no existence oracle for the Hub).
        let file = tmp.join(format!("rea-conn-pol-file-{}", paths::random_hex(4)));
        std::fs::write(&file, "x").unwrap();
        let outside = std::env::current_exe().unwrap();
        for probe in [tmp.join("rea-conn-no-such-folder").to_string_lossy().into_owned(), file.to_string_lossy().into_owned(), outside.to_string_lossy().into_owned(), "/no/such/rea-m08".into()] {
            assert_eq!(under_start_roots(&p, &probe), Err(NOT_UNDER_START_ROOTS.to_string()), "{probe}");
        }
        std::fs::remove_file(&file).unwrap();
        set(&mut p, &format!("roots=[{{\"id\":\"r1\",\"label\":\"T\\u202emp\",\"path\":{:?}}}]", tmp.to_string_lossy())).unwrap();
        assert_eq!(p.roots[0].label, "Tmp");
        assert!(set(&mut p, &format!("roots=[{{\"id\":\"../x\",\"label\":\"x\",\"path\":{:?}}}]", tmp.to_string_lossy())).is_err());
    }

    /// S14 review round 3: a shared folder inside the app home is refused; one holding the home
    /// folder or the app home is accepted with a warning.
    #[test]
    fn shared_folders_around_the_app_home_are_refused_or_warned_about() {
        let base = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("rea-conn-pol-home-{}", paths::random_hex(4)));
        let app = base.join("cfg/herdr-rea");
        std::fs::create_dir_all(app.join("connector")).unwrap();
        std::fs::create_dir_all(base.join("work")).unwrap();
        let mut p = LocalPolicy::default();
        let set_roots = |p: &mut LocalPolicy, path: &Path| set(p, &format!("roots=[{{\"id\":\"r1\",\"label\":\"R\",\"path\":{:?}}}]", path.to_string_lossy())).unwrap();
        set_roots(&mut p, &app.join("connector"));
        let e = root_warnings(&p, &app, true).unwrap_err();
        assert!(format!("{e:#}").contains("never shared"), "{e:#}");
        assert!(root_warnings(&p, &app, false).unwrap().is_empty(), "not refused when only Files is switched");
        set_roots(&mut p, &app);
        assert!(root_warnings(&p, &app, true).is_err(), "the app home itself");
        set_roots(&mut p, &base);
        let w = root_warnings(&p, &app, true).unwrap();
        assert!(w.len() == 1 && w[0].contains("app's own folder"), "{w:?}");
        set_roots(&mut p, &base.join("work"));
        assert!(root_warnings(&p, &app, true).unwrap().is_empty());
        if let Some(home) = std::env::home_dir().and_then(|h| std::fs::canonicalize(h).ok()) {
            set_roots(&mut p, &home);
            let w = root_warnings(&p, &app, true).unwrap();
            assert!(w.len() == 1 && w[0].contains("dotfiles"), "{w:?}");
        }
        std::fs::remove_dir_all(&base).unwrap();
    }

    #[test]
    fn a_missing_policy_denies_everything() {
        let d = denied();
        assert!(!d.remote_access && !d.capabilities.view && !d.capabilities.layout_edit);
        let home = Home::resolve(Some(&std::env::temp_dir().join(format!("rea-conn-pol-{}", paths::random_hex(4)))));
        home.ensure().unwrap();
        assert!(load(&home).is_none());
        std::fs::write(home.policy_json(), "{\"v\":1,\"remote_access\":true").unwrap();
        assert!(load(&home).is_none(), "half-written: denied");
        assert!(write_default_if_absent(&home).is_ok());
        assert!(!write_default_if_absent(&home).unwrap() || load(&home).is_some());
        std::fs::remove_dir_all(&home.app_home).unwrap();
    }
}
