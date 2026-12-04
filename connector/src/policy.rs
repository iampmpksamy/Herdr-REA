//! `connector/policy.json`: the local consent (contract pairing_flow 6). Written once by the
//! connector when the Hub approves this device (only if it does not exist yet), and changed only
//! locally with `policy set`, `enable` and `disable`. The Hub never writes it.
//!
//! A missing, unreadable or invalid policy file denies everything (remote access off): the kill
//! switch fails closed.

use crate::paths::{self, Home};
use anyhow::{Context, Result, bail};
use rea_protocol::wire_connector::{LocalPolicy, Policy, Root};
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
                    "git_write" => c.git_write = b,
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

/// The refusal of a shared folder that is or holds the home folder, without the person's opt-in
/// (S14 review round 4; the default until the owner decides otherwise, open item 27 (i)).
pub const HOME_ROOT: &str = "is your home folder or holds it, which is not shared by default: with Files on, a client of the Hub could read everything in it (keys, tokens, browser profiles) and change every file whose name does not start with '.', some of which run programs (scripts in ~/bin, desktop shortcuts). Share a project folder instead. To share it anyway, run in a terminal: optermix-connector policy set --allow-home-root roots=...";

/// S14 review rounds 3 and 4 (TM-11, TM-19): what `policy set` refuses and says about the shared
/// folders, for this process's user ([`crate::files::Places::current`]). Refused (an error): a
/// shared folder at or inside the app home (nothing in it is ever read or written from the Hub,
/// Files refuses it anyway), when the roots are set (`roots_set`); and a newly added shared folder
/// (its path not among `before`'s) that is or holds the home folder, unless `allow_home` (the
/// person's opt-in on the command line). The answer: warnings for every shared folder (see
/// [`root_warnings_for`]).
pub fn check_roots(p: &LocalPolicy, before: &LocalPolicy, app_home: &Path, roots_set: bool, allow_home: bool) -> Result<Vec<String>> {
    check_roots_for(p, before, app_home, roots_set, allow_home, &crate::files::Places::current())
}

/// [`check_roots`] for the user `places` describes (tests).
pub fn check_roots_for(p: &LocalPolicy, before: &LocalPolicy, app_home: &Path, roots_set: bool, allow_home: bool, places: &crate::files::Places) -> Result<Vec<String>> {
    // M09 S2: the app home under either name (0.9.0 and 0.8.0), a copy under way and kept old
    // folders: all of them hold this app's keys and settings.
    let apps: Vec<PathBuf> = crate::paths::related_homes(app_home).iter().map(|h| crate::files::planned(h)).collect();
    let home = places.home.as_deref().map(crate::files::planned);
    for r in &p.roots {
        let root = Path::new(&r.path);
        if roots_set && let Some(app) = apps.iter().find(|a| within(root, a)) {
            bail!("{} is inside this app's own folder ({}), which is never shared: nothing in it is read or written from the Hub", r.path, app.display());
        }
        let added = !before.roots.iter().any(|b| b.path == r.path);
        if roots_set && added && !allow_home && home.as_deref().is_some_and(|h| within(h, root)) {
            bail!("{} {HOME_ROOT}", r.path);
        }
    }
    Ok(root_warnings_for(p, app_home, places))
}

/// [`root_warnings_for`] this process's user (`policy get`, and the Ecosystem page on load).
pub fn root_warnings(p: &LocalPolicy, app_home: &Path) -> Vec<String> {
    root_warnings_for(p, app_home, &crate::files::Places::current())
}

/// The warnings about each shared folder (S14 review rounds 3 and 4, the S14 narrowing and its
/// review), whatever the capabilities (they say "with Files on" / "with Git on"):
/// - it is read-only from the Hub ([`crate::files::Private::read_only_root`]): it is or lies in a
///   dot-folder of the home folder, in AppData (Windows), or it is under the home folder while the
///   dotfile links could not all be looked at (B2); a client can still read it;
/// - it holds the home folder (the person opted in): a client can read everything in it and change
///   every file whose name does not start with '.', some of which run programs;
/// - it is, holds or lies inside `$XDG_CONFIG_HOME`, `$XDG_DATA_HOME` or `$XDG_STATE_HOME` outside
///   the home folder's dot-folders: other programs' settings and data are readable, and those whose
///   names have no dot writable;
/// - it holds the app home: nothing in it is read or written, and Git is not offered for that
///   folder;
/// - it holds files git's own settings include or name, a startup file or a file one sources (B3),
///   or the target of a dotfile link (a dotfiles folder): never written from the Hub.
///
/// Each names what is never written from the Hub.
pub fn root_warnings_for(p: &LocalPolicy, app_home: &Path, places: &crate::files::Places) -> Vec<String> {
    const NEVER: &str = "Names starting with '.' (dotfiles and dot-folders) and Windows short names, shell startup files and the files they source, the targets of your dotfile links, git's own settings and the files they include, AppData and the Startup folder on Windows, the trash and this app's folder are never written from the Hub.";
    let app = crate::files::planned(app_home);
    let home = places.home.as_deref().map(crate::files::planned);
    let abs = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from).filter(|p| p.is_absolute());
    let mut xdg: Vec<PathBuf> = places.xdg_config.iter().cloned().collect();
    // The data and state folders of this process (tests leave them as they are: outside their
    // stand-in home they warn about nothing there).
    xdg.extend(["XDG_DATA_HOME", "XDG_STATE_HOME"].into_iter().filter_map(abs));
    let xdg: Vec<PathBuf> = xdg.iter().map(|x| crate::files::planned(x)).collect();
    let private = crate::files::Private::for_places(Some(app_home), places);
    let mut warnings = Vec::new();
    for r in &p.roots {
        let root = Path::new(&r.path);
        if within(root, &app) {
            continue;
        }
        let holds_home = home.as_deref().is_some_and(|h| within(h, root));
        let read_only = private.read_only_root(root);
        let in_xdg = xdg.iter().any(|x| within(root, x) || within(x, root));
        if let Some(why) = read_only {
            warnings.push(format!("{} is read-only from the Hub: {why}. With Files on, a client of the Hub can still read everything in it (keys, tokens).", r.path));
        }
        if holds_home {
            warnings.push(format!(
                "{} holds your home folder: with Files on, a client of the Hub can read everything in it (keys, tokens, browser profiles) and change every file whose name does not start with '.', some of which run programs (scripts in ~/bin, desktop shortcuts). {NEVER} Share a project folder instead when you can.",
                r.path
            ));
        } else if read_only.is_none() && in_xdg {
            warnings.push(format!(
                "{} is, holds or lies in your configuration or data folders: with Files on, a client of the Hub can read them (keys, tokens) and change other programs' settings whose names do not start with '.', some of which run programs. {NEVER} Share a project folder instead when you can.",
                r.path
            ));
        }
        if within(&app, root) {
            warnings.push(format!("{} holds this app's own folder ({}): nothing in that folder is read or written from the Hub, and Git is not offered for {}.", r.path, app.display(), r.path));
        }
        // A project or dotfiles folder holding a file git's own settings read, a startup file or a
        // file one sources (B3), or the target of a dotfile link.
        let named: Vec<String> = private.kept_all().filter(|(k, _)| within(k, root)).take(3).map(|(k, _)| k.display().to_string()).collect();
        if !holds_home && read_only.is_none() && !in_xdg && !named.is_empty() {
            warnings.push(format!("{} holds files that git's own settings read, that run when you sign in or a shell starts (or that such a file sources), or that your dotfiles link to ({}): they are never created, changed, moved or deleted from the Hub.", r.path, named.join(", ")));
        }
    }
    warnings
}

/// The shared folders that are read-only from the Hub, with why (S14 narrowing review F9): the
/// policy the Hub sees says so (`Policy.read_only`), and the web disables its write buttons there.
/// Only while Files is on (otherwise nothing is written anyway).
pub fn read_only_roots(p: &LocalPolicy, app_home: &Path) -> std::collections::BTreeMap<String, String> {
    let mut out = std::collections::BTreeMap::new();
    if !p.capabilities.files || p.roots.is_empty() {
        return out;
    }
    let private = crate::files::Private::new(Some(app_home));
    for r in &p.roots {
        if let Ok(c) = std::fs::canonicalize(&r.path)
            && let Some(why) = private.read_only_root(&c)
        {
            out.insert(r.id.clone(), why.to_owned());
        }
    }
    out
}

/// The policy as the Hub sees it, with the shared folders that are read-only from the Hub
/// ([`read_only_roots`], S14 narrowing review F9). Blocking (it may look at the home folder's
/// dotfile links and ask git for its settings' includes).
pub fn hub_view(p: &LocalPolicy, app_home: &Path) -> Policy {
    let mut w = p.wire();
    w.read_only = read_only_roots(p, app_home);
    w
}

/// [`hub_view`] on a blocking thread (the plain view if that thread fails).
pub async fn hub_view_async(p: &LocalPolicy, app_home: &Path) -> Policy {
    let (q, h) = (p.clone(), app_home.to_path_buf());
    tokio::task::spawn_blocking(move || hub_view(&q, &h)).await.unwrap_or_else(|_| p.wire())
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

/// Whether `p` is `root` or below it (component-wise). On Windows whatever the spelling of either
/// ([`crate::files::win_within`]): with or without the `\\?\` prefix canonicalize adds, in any case
/// (NTFS compares names case-insensitively), `/` or `\` (S17's first Windows run: a plain
/// `C:\...` never matched a canonical `\\?\C:\...`).
pub fn within(p: &Path, root: &Path) -> bool {
    #[cfg(windows)]
    {
        crate::files::win_within(&p.to_string_lossy(), &root.to_string_lossy())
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
    fn the_home_root_hint_names_the_program_that_is_installed() {
        // M09 S4 review: the 0.8.0 name has no program on MSI, ZIP or tar.gz installs.
        assert!(HOME_ROOT.ends_with(&format!("{} policy set --allow-home-root roots=...", crate::paths::CONNECTOR_NAME)), "{HOME_ROOT}");
        assert!(!HOME_ROOT.contains(crate::paths::LEGACY_CONNECTOR_NAME));
    }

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

    /// S14 review rounds 3 and 4: a shared folder inside the app home is refused; a new one that is
    /// or holds the home folder is refused without the opt-in (one already shared stays); the
    /// others get warnings: home, configuration and data folders, the app home (Git not offered),
    /// files git's own settings include.
    #[cfg(unix)]
    #[test]
    fn shared_folders_around_the_app_home_and_the_home_folder_are_refused_or_warned_about() {
        let base = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("rea-conn-pol-home-{}", paths::random_hex(4)));
        let home = base.join("home");
        let app = home.join(".config/herdr-rea");
        std::fs::create_dir_all(app.join("connector")).unwrap();
        for d in ["work", ".ssh", ".config/autostart", ".local", "dotfiles", "outer/inner"] {
            std::fs::create_dir_all(home.join(d)).unwrap();
        }
        std::fs::write(home.join(".gitconfig"), "[includeIf \"gitdir:~/work/\"]\n\tpath = ~/work/.gitconfig\n").unwrap();
        let places = crate::files::Places { home: Some(home.clone()), ..Default::default() };
        let roots = |paths: &[&Path]| -> LocalPolicy {
            let mut p = LocalPolicy::default();
            let list: Vec<String> = paths.iter().enumerate().map(|(i, x)| format!("{{\"id\":\"r{i}\",\"label\":\"R\",\"path\":{:?}}}", x.to_string_lossy())).collect();
            set(&mut p, &format!("roots=[{}]", list.join(","))).unwrap();
            p
        };
        let none = LocalPolicy::default();
        let check = |p: &LocalPolicy, before: &LocalPolicy, allow: bool| check_roots_for(p, before, &app, true, allow, &places);
        // Inside the app home: refused, opt-in or not.
        let p = roots(&[&app.join("connector")]);
        assert!(format!("{:#}", check(&p, &none, true).unwrap_err()).contains("never shared"));
        assert!(check_roots_for(&p, &none, &app, false, false, &places).unwrap().is_empty(), "not refused when only a capability is switched");
        assert!(check(&roots(&[&app]), &none, true).is_err(), "the app home itself");
        // The home folder, or a folder holding it: refused without the opt-in; with it, warned.
        for h in [home.as_path(), base.as_path()] {
            let p = roots(&[h]);
            let e = format!("{:#}", check(&p, &none, false).unwrap_err());
            assert!(e.contains("--allow-home-root"), "{e}");
            let w = check(&p, &none, true).unwrap();
            assert!(w.iter().any(|w| w.contains("holds your home folder") && w.contains("does not start with '.'")) && w.iter().any(|w| w.contains("Git is not offered")), "{w:?}");
            // Already shared (the person opted in before): another change keeps it.
            assert!(check(&roots(&[h, &home.join("work")]), &p, false).is_ok());
        }
        // Configuration, data and SSH folders of the home folder: read-only from the Hub (S14
        // narrowing), and said so.
        for d in [".ssh", ".config", ".config/autostart", ".local"] {
            let w = check(&roots(&[&home.join(d)]), &none, false).unwrap();
            assert!(w.iter().any(|w| w.contains("read-only from the Hub") && w.contains("dot-folder of the home folder")), "{d}: {w:?}");
        }
        // A configuration folder without a dot ($XDG_CONFIG_HOME=~/xcfg): warned about, writable.
        std::fs::create_dir_all(home.join("xcfg")).unwrap();
        let xplaces = crate::files::Places { home: Some(home.clone()), xdg_config: Some(home.join("xcfg")), ..Default::default() };
        let w = check_roots_for(&roots(&[&home.join("xcfg")]), &none, &app, true, false, &xplaces).unwrap();
        assert!(w.iter().any(|w| w.contains("configuration or data folders") && w.contains("do not start with '.'")), "{w:?}");
        // S14 narrowing review F9: the view the Hub gets names the read-only shared folders.
        let mut on = roots(&[&home.join(".config/autostart"), &home.join("work")]);
        on.capabilities.files = true;
        let ro: Vec<&str> = on.roots.iter().filter(|r| crate::files::Private::for_places(Some(&app), &places).read_only_root(Path::new(&r.path)).is_some()).map(|r| r.id.as_str()).collect();
        assert_eq!(ro, vec!["r0"]);
        let w = check(&roots(&[&home.join(".config")]), &none, false).unwrap();
        assert!(w.iter().any(|w| w.contains("Git is not offered")), "~/.config holds the app home: {w:?}");
        // A project folder holding a file git's own settings include: warned about; others: nothing.
        let w = check(&roots(&[&home.join("work")]), &none, false).unwrap();
        assert!(w.len() == 1 && w[0].contains("git's own settings read") && w[0].contains("work/.gitconfig"), "{w:?}");
        // A dotfiles folder a startup file links into.
        std::fs::write(home.join("dotfiles/bashrc"), "# rc\n").unwrap();
        std::os::unix::fs::symlink("dotfiles/bashrc", home.join(".bashrc")).unwrap();
        let w = check(&roots(&[&home.join("dotfiles")]), &none, false).unwrap();
        assert!(w.len() == 1 && w[0].contains("dotfiles/bashrc"), "{w:?}");
        assert!(check(&roots(&[&home.join("outer/inner")]), &none, false).unwrap().is_empty());
        std::fs::remove_dir_all(&base).unwrap();
    }

    /// M09 S2: the app home is refused under both names, whichever of them is in use, with a
    /// copy under way and an old folder kept after a copy; a home named otherwise only as itself.
    #[cfg(unix)]
    #[test]
    fn both_app_home_names_and_kept_copies_are_never_shared() {
        let base = std::fs::canonicalize(std::env::temp_dir()).unwrap().join(format!("rea-conn-pol-names-{}", paths::random_hex(4)));
        let cfg = base.join("home/.config");
        let (new, old) = (cfg.join(paths::HOME_FOLDER), cfg.join(paths::LEGACY_HOME_FOLDER));
        let kept = cfg.join(format!("{}20261129T071211Z", optermix_migrate::KEPT_PREFIX));
        let partial = cfg.join(optermix_migrate::PARTIAL_NAME);
        for d in [&new, &old, &kept, &partial, &cfg.join("other")] {
            std::fs::create_dir_all(d.join("connector")).unwrap();
        }
        let places = crate::files::Places { home: Some(base.join("home")), ..Default::default() };
        let none = LocalPolicy::default();
        let roots = |path: &Path| {
            let mut p = LocalPolicy::default();
            set(&mut p, &format!("roots=[{{\"id\":\"r0\",\"label\":\"R\",\"path\":{:?}}}]", path.to_string_lossy())).unwrap();
            p
        };
        for app in [&new, &old] {
            for inside in [&new, &old, &kept, &partial] {
                let e = check_roots_for(&roots(&inside.join("connector")), &none, app, true, true, &places).unwrap_err();
                assert!(format!("{e:#}").contains("never shared"), "{} with the app home {}", inside.display(), app.display());
                assert!(crate::files::Private::for_places(Some(app), &places).hides(&inside.join("connector")), "{} hidden", inside.display());
            }
            assert!(check_roots_for(&roots(&cfg.join("other/connector")), &none, app, true, true, &places).is_ok());
        }
        // A sandbox home (another name) is refused as itself, its neighbours are not.
        let sandbox = base.join("dev/home");
        std::fs::create_dir_all(sandbox.join("x")).unwrap();
        std::fs::create_dir_all(base.join("dev/herdr-rea")).unwrap(); // name-check: keep (a 0.8.0 folder name beside a sandbox, under test)
        assert!(check_roots_for(&roots(&sandbox.join("x")), &none, &sandbox, true, true, &places).is_err());
        assert!(check_roots_for(&roots(&base.join("dev/herdr-rea")), &none, &sandbox, true, true, &places).is_ok()); // name-check: keep (as above)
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
