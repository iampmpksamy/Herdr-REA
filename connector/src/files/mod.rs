//! Files inside the local policy's roots (M08 slice S14; contract connector_protocol `files.*`,
//! docs/ECOSYSTEM-SECURITY.md TM-19).
//!
//! Every op names a root by its id (`policy.roots`) and a path relative to it, which the gate has
//! already checked lexically ([`rea_protocol::paths::check_path`]: no `..`, no absolute or UNC
//! path, no `:` stream, no device name, no control character). Here the path is resolved natively
//! against the canonical root, never through a shell:
//!
//! - **Linux** ([`linux`]): the root is opened once per op and every path is resolved from that
//!   descriptor with `openat2(RESOLVE_BENEATH | RESOLVE_NO_MAGICLINKS)`: the kernel refuses any
//!   step (a symlink in a parent or at the end, absolute or with `..`) that would leave the root,
//!   atomically, so a folder swapped for a link while an op runs cannot carry it outside (the
//!   "directory swapped mid-race" case). Writes act on `(parent descriptor, name)` with the `*at`
//!   calls: `O_CREAT|O_EXCL|O_NOFOLLOW`, `mkdirat`, `renameat2(RENAME_NOREPLACE)` (never
//!   overwrites), and a final symlink is refused for every write. Without openat2 (Linux before
//!   5.6, or a sandbox that forbids it) each component is opened with `O_NOFOLLOW`: every link is
//!   refused, which is stricter.
//! - **Windows** ([`windows`]): canonicalize-then-prefix (case-insensitive), the folder a write
//!   acts in pinned (opened without following a reparse point and without `FILE_SHARE_DELETE`)
//!   and checked on its handle's final path, what a write creates checked inside on its own
//!   handle (else deleted again), reads checked again on the opened handle's final path, a final
//!   reparse point (symlink or junction) refused for writes, `MoveFileExW` without
//!   `MOVEFILE_REPLACE_EXISTING`, the Recycle Bin. Its junction, stream, device-name and `\\?\`
//!   tests run on the Windows runner (S17).
//!
//! **The write denylist** (S14 narrowing, approved 2026-11-28): no write (mkdir, create, upload,
//! rename and move with their `to`, duplicate, trash) names a path with a component starting with
//! '.' (any dotfile or dot-folder: `.git`, `.gitattributes`, `.gitmodules`, `.config`, `.ssh`,
//! `.bashrc`), `git~1` or an NTFS 8.3 short name ([`rea_protocol::paths::check_protected_path`]),
//! and a duplicate never copies a folder that holds one ([`HOLDS_PROTECTED`]): answered
//! `protected_path`. Writes act in folders reached without following any link, so these names are
//! the names on disk. Five review rounds each found a new dotfile that made git or a shell run a
//! program; the denylist closes that class. The rules below stay as defence in depth.
//!
//! **Files never writes into, makes, copies or moves a git directory** (TM-19; S14 review rounds 1
//! to 3): git trusts what a git directory holds, so a planted config (a filter driver,
//! `core.fsmonitor`, an include) or a `.git` file naming another repository would run a program,
//! or reach outside the roots, at the next git command (the Hub's, the desktop's own panels', the
//! person's prompt). So:
//! - no write names `.git` ([`rea_protocol::paths::check_write_path`]: any case or spelling, for
//!   mkdir, create, rename and move with their `to`, duplicate, trash and uploads), and none
//!   creates or renames an entry named `HEAD` or `commondir`;
//! - the folder a write acts in is reached from the root without following any link (an in-root
//!   `g -> .git` cannot carry a write into `.git`), and neither it nor any folder above it up to
//!   the root, nor above the root, may be a git directory (it holds `HEAD` or `commondir`: the
//!   person's `.bare`, `proj.git` or worktree folders): checked on each folder's descriptor at
//!   write time on Linux ([`linux::Root::wdir`]), on the pinned folder's final path on Windows;
//! - a duplicate never copies a folder that is or holds a git directory (checked on the source,
//!   on every folder `measure` visits and again on every folder the copy reads), and every copy
//!   is built under a reserved hidden name (`.<name>.rea-dup-<id>`, which no client can name)
//!   and renamed to its copy name only once complete; a failed copy is removed (S14 review round
//!   3: a copy of the person's `.bare` built in the open let a client rename its own `config` or
//!   a `commondir` into it before `HEAD` was copied);
//! - a rename, move or trash never takes a git directory (a folder holding `HEAD` or
//!   `commondir`), one of the policy's shared or start folders, or a folder that holds one (a
//!   nested shared folder git was checked in stays where it was);
//! - names holding `.rea-upload-` (uploads' temporary files) or `.rea-dup-` (copies under way)
//!   are reserved.
//!
//! Together these keep "a folder holding `HEAD`" a folder the person (or their git) made, which is
//! what [`crate::git::check_repo`] relies on. Reads may name `.git` and `HEAD`. The person's own
//! configured programs (hooks, filter and diff drivers, includes) still run as configured: see
//! open item 27 (h).
//!
//! **The app's own folder is never read or written, and what runs programs is never written** (S14
//! review rounds 3 and 4, TM-11): whatever the shared folders hold, no op reads or writes inside
//! the app home (`connector/policy.json` is the person's local consent, `device.key` the opt-in file
//! key store, and the desktop's mods, frame, programs and settings live there), also through a bind
//! mount (reads are checked by device and inode too), and no op writes ([`Private`]) git's own
//! settings (`~/.gitconfig`, git's `~/.config/git`, `/etc/gitconfig`, every file they include,
//! whatever the condition, and the hooks, attributes and excludes paths they name), the shell
//! startup files, fish, autostart, systemd user units, environment.d, herdr-core's settings and
//! `~/.ssh`, or a trash folder. Other dotfiles of a shared home folder stay writable: `policy set
//! roots` refuses a folder that is or holds the home folder unless the person opts in
//! (`--allow-home-root`), and warns about home, config and data folders (docs/ECOSYSTEM-SECURITY.md
//! TM-19).
//!
//! Deletion goes to the OS trash (the freedesktop.org trash on Linux, the Recycle Bin on Windows),
//! never a permanent delete. Preview is 1 MiB or less (and its reply stays under the 1 MiB
//! message limit), uploads 25 MiB or less and downloads 100 MiB or less, both in 256 KiB chunks.
//! Every step of an upload checks the live policy: a shared folder no longer shared (or moved, or
//! the upload's folder moved out of it) drops the upload and its temporary file (`not_found`).
//! A refused path gets the same answer whether it exists or not.

use rea_protocol::wire_connector::{ErrorBody, ErrorCode, FilesParams, LocalPolicy};
use rea_protocol::{ids, limits};
use serde_json::{Value, json};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Mutex;
use std::time::{Duration, Instant};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "linux")]
use linux as sys;
/// Tests: ops on this thread resolve with the fallback walk (as without openat2), or rename with
/// the link-then-unlink fallback (as without `RENAME_NOREPLACE`).
#[cfg(target_os = "linux")]
#[doc(hidden)]
pub use linux::{after_measure_on_this_thread, after_trash_info_on_this_thread, force_fallback_walk_on_this_thread, force_rename_fallback_on_this_thread};
#[cfg(windows)]
mod windows;
#[cfg(windows)]
use windows as sys;

/// Entries one `files.list` answers at most (then `truncated`); the reply also stays under
/// [`REPLY_BUDGET`].
pub const LIST_MAX: usize = 5_000;
/// Entries read from one folder before sorting (a folder with more is answered `truncated`).
pub const LIST_READ_MAX: usize = 50_000;
/// A reply's JSON stays under this (the link's text limit is 1 MiB with the envelope).
pub const REPLY_BUDGET: usize = 900 * 1024;
/// A duplicated folder: entries and bytes at most, and its depth.
pub const DUP_MAX_ENTRIES: u64 = 10_000;
pub const DUP_MAX_BYTES: u64 = 1024 * 1024 * 1024;
pub const DUP_MAX_DEPTH: usize = 64;
/// Uploads at once, and how long an unfinished one waits for its next chunk.
pub const TRANSFERS_MAX: usize = 8;
pub const TRANSFER_IDLE: Duration = Duration::from_secs(600);
/// Bytes a preview reads to decide whether a file is binary (a NUL byte among them).
const BINARY_SNIFF: usize = 8192;

/// Why an op failed: its wire code and message, and whether the path was refused (audited with
/// `path_class: 'refused'`).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Fail {
    pub code: ErrorCode,
    pub message: String,
    pub refused: bool,
}

impl Fail {
    pub fn new(code: ErrorCode, m: impl Into<String>) -> Fail {
        Fail { code, message: m.into(), refused: false }
    }

    pub fn body(&self) -> ErrorBody {
        ErrorBody::new(self.code, self.message.clone())
    }
}

pub type R<T> = Result<T, Fail>;

pub(crate) fn invalid(m: impl Into<String>) -> Fail {
    Fail::new(ErrorCode::Invalid, m)
}

/// A path the confinement refuses: one answer, whatever lies behind it.
pub(crate) fn refused(why: &str) -> Fail {
    Fail { code: ErrorCode::Invalid, message: format!("refused: {why}"), refused: true }
}

/// A write that names a protected path (S14 narrowing 2026-11-28: a dotfile or dot-folder,
/// `git~1`, an 8.3 short name; or a duplicate of a folder holding one): `protected_path`, audited
/// as refused.
pub(crate) fn protected(why: &str) -> Fail {
    Fail { code: ErrorCode::ProtectedPath, message: format!("refused: {why}"), refused: true }
}

/// The refusal for duplicating a folder that holds a dotfile or dot-folder (S14 narrowing).
pub const HOLDS_PROTECTED: &str = "the folder holds a name starting with '.' (a dotfile or dot-folder such as .git, .gitattributes or .config) or a Windows short name: it is never duplicated from the Hub; copy it on the machine itself";

/// Whether a name met while a duplicate reads a folder is protected (S14 narrowing): its copy would
/// be a dotfile or dot-folder written from the Hub.
pub(crate) fn protected_name(name: &str) -> bool {
    rea_protocol::paths::is_protected_component(name)
}

pub(crate) fn not_found() -> Fail {
    Fail::new(ErrorCode::NotFound, "it no longer exists")
}

pub(crate) fn exists(name: &str) -> Fail {
    Fail::new(ErrorCode::Invalid, format!("{} already exists; nothing was overwritten", shown(name)))
}

/// A name as messages show it.
pub(crate) fn shown(name: &str) -> String {
    rea_protocol::sanitize::display(name, 80)
}

/// The refusal for a path that leaves the root (a link out of it, `..` in a link).
pub const OUTSIDE: &str = "the path leads outside this shared folder";
/// The refusal for a write through a link.
pub const LINK: &str = "a link is never written through or changed from the Hub";

/// One answer for an unknown root id: the Hub learns nothing about local folders.
pub const NO_ROOT: &str = "no such shared folder on this machine";

/// The entries that make a folder a git directory for the write check (git's own test needs a
/// valid `HEAD`; a linked worktree's folder also holds `commondir`).
pub const GIT_DIR_MARKERS: [&str; 2] = ["HEAD", "commondir"];
/// The refusal for a write inside a git directory.
pub const IN_GIT_DIR: &str = "it is inside a git repository's own folder (one that holds HEAD): nothing in it is created, changed, moved or deleted from the Hub";
/// The refusal for renaming, moving or trashing a git directory itself (S14 review round 3).
pub const IS_GIT_DIR: &str = "it is a git repository's own folder (it holds HEAD): it is never renamed, moved or deleted from the Hub";
/// The refusal for duplicating a folder that is or holds a git directory (S14 review round 3).
pub const HOLDS_GIT_DIR: &str = "it is, or holds, a git repository's own folder (one that holds HEAD): it is never duplicated from the Hub; copy it on this machine";
/// The refusal for moving or deleting a shared folder (or one that holds one).
pub const SHARED_FOLDER: &str = "a shared or start folder of this machine, or a folder that holds one, is never moved or deleted from the Hub";
/// The refusal for reading or writing the app's own folder (S14 review round 3).
pub const APP_HOME: &str = "it is this app's own folder (its local consent, keys, settings and mods): nothing in it is read or written from the Hub";
/// The refusal for writing git's own settings for this user (S14 review rounds 3 and 4).
pub const GIT_SETTINGS: &str = "it is git's own settings for this computer's user (~/.gitconfig, ~/.config/git, the files they include and the hooks, attributes and excludes files they name): nothing there is created, changed, moved or deleted from the Hub";
/// The refusal for writing what runs programs when this user signs in or a shell, a service or
/// the terminal core starts, or what grants access to this computer (S14 review round 4).
pub const STARTUP: &str = "it is read when this computer's user signs in, or a shell, a service or the terminal core starts, or it grants access to this computer (shell startup files and the files they source, fish, autostart entries, systemd user units, environment.d, herdr-core's settings, ~/.ssh; on Windows the Startup folder and PowerShell profiles): nothing there is created, changed, moved or deleted from the Hub";
/// The refusal for writing in a trash folder (S14 review round 4).
pub const TRASH: &str = "it is a trash folder of this computer (where deleted things go): nothing in it is created, changed, moved or deleted from the Hub";

/// The shell startup files and other entries directly in the home folder that run programs or
/// grant access (S14 review round 4): bash, sh, zsh (also under `$ZDOTDIR`), the X session files,
/// pam_env, and the whole `~/.ssh`.
pub const HOME_STARTUP: [&str; 16] = [
    ".profile", ".bash_profile", ".bash_login", ".bashrc", ".bash_logout", ".zshenv", ".zprofile", ".zshrc", ".zlogin", ".zlogout", ".xprofile", ".xsessionrc", ".xsession", ".xinitrc", ".pam_environment", ".ssh",
];
/// The zsh files read from `$ZDOTDIR` when it is set.
const ZDOTDIR_STARTUP: [&str; 5] = [".zshenv", ".zprofile", ".zshrc", ".zlogin", ".zlogout"];
/// Folders under `$XDG_CONFIG_HOME` (and `~/.config`) that run programs at sign-in or when a shell
/// or the terminal core starts: fish's config, autostart entries (also KDE's scripts), systemd user
/// units (the connector's own among them), environment.d (variables of every user service, an
/// `LD_PRELOAD` too), KDE's sign-in scripts, and herdr-core's settings (its `shell` is the program of
/// every new terminal).
pub const CONFIG_STARTUP: [&str; 7] = ["fish", "autostart", "autostart-scripts", "systemd", "environment.d", "plasma-workspace", "herdr-core"];

/// Where this computer's user keeps what Files protects: the environment the connector runs in
/// ([`Places::current`]), or a stand-in (tests).
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct Places {
    pub home: Option<PathBuf>,
    /// Windows (S17 review): the home folder of git for Windows and Git Bash when it is not
    /// `home` (std's, `%USERPROFILE%`): [`git_home_from`] (`%HOME%`, `%HOMEDRIVE%%HOMEPATH%`).
    /// git reads its global settings there and Git Bash its startup files, and both expand `~`
    /// from it, so it is protected like `home` ([`Places::homes`]). None on Linux (git's home is
    /// `$HOME`, which `home` is) and when the two are one folder.
    pub git_home: Option<PathBuf>,
    /// `$XDG_CONFIG_HOME`, when set and absolute.
    pub xdg_config: Option<PathBuf>,
    /// `$ZDOTDIR`, when set and absolute.
    pub zdotdir: Option<PathBuf>,
    /// git's system config files: `/etc/gitconfig`; on Windows those of the git on PATH
    /// ([`GitInstall`]: `<Git>\etc\gitconfig`, `<Git>\mingw64\etc\gitconfig`, what
    /// `git var GIT_CONFIG_SYSTEM` names) and `%PROGRAMDATA%\Git\config` (S17 review: a Scoop or
    /// portable git's folder is writable by the user).
    pub system_git: Vec<PathBuf>,
    /// Windows (S17 review): the global config files the git on PATH names
    /// (`git var GIT_CONFIG_GLOBAL`, git 2.42 and later). Empty on Linux.
    pub git_global: Vec<PathBuf>,
    /// Windows (S17 review): the folders a POSIX path without a drive (`/etc/x.sh`) lies in for
    /// Git Bash (MSYS2) or Cygwin ([`msys_paths`]): the install folder of the git on PATH
    /// ([`msys_root`]), else `cygpath -w /`. Empty on Linux.
    pub msys_roots: Vec<PathBuf>,
    /// Windows (S14 narrowing review B1): the AppData folders (the known folders RoamingAppData and
    /// LocalAppData, and the `AppData` folder holding them): other programs' settings and data,
    /// some of which run programs. Nothing in them is written from the Hub, and a shared folder
    /// that is or lies in one is read-only (as a home dot-folder is). Empty on Linux.
    pub app_data: Vec<PathBuf>,
    /// Windows (B1): what runs when this user signs in or PowerShell starts: the Startup folder
    /// (known folder Startup) and the PowerShell profile folders (`PowerShell` and
    /// `WindowsPowerShell` in the known folder Documents, which OneDrive can move). Never written.
    /// Empty on Linux.
    pub win_startup: Vec<PathBuf>,
}

impl Places {
    /// This process's: `$HOME`, `$XDG_CONFIG_HOME`, `$ZDOTDIR` (absolute ones only), `/etc/gitconfig`;
    /// on Windows the known folders (B1), git's own home and the git on PATH (S17 review).
    pub fn current() -> Places {
        Places::from_env(std::env::home_dir(), &|k| std::env::var_os(k))
    }

    /// [`Places::current`] for the home folder `home` and the environment `env` (tests give a
    /// stand-in). On Windows the known folders are this user's, and the git on PATH is asked in
    /// this process's environment ([`GitInstall`]); `git_home` is found from `env`.
    pub fn from_env(home: Option<PathBuf>, env: &dyn Fn(&str) -> Option<std::ffi::OsString>) -> Places {
        let abs = |k: &str| env(k).filter(|v| !v.is_empty()).map(PathBuf::from).filter(|p| p.is_absolute());
        let home = home.filter(|h| h.is_absolute());
        #[cfg(windows)]
        let (app_data, win_startup) = sys::known_places(home.as_deref());
        #[cfg(not(windows))]
        let (app_data, win_startup) = (Vec::new(), Vec::new());
        let (git_home, system_git, git_global, msys_roots) = if cfg!(windows) {
            let same = |g: &Path| home.as_deref().is_some_and(|h| crate::policy::within(g, h) && crate::policy::within(h, g));
            let git_home = git_home_from(env, &|p| p.is_dir()).filter(|g| !same(g));
            let git = git_install();
            let mut system = git.system;
            system.extend(abs("PROGRAMDATA").map(|d| d.join("Git").join("config")));
            (git_home, system, git.global, git.roots)
        } else {
            (None, vec![PathBuf::from("/etc/gitconfig")], Vec::new(), Vec::new())
        };
        Places { home, git_home, xdg_config: abs("XDG_CONFIG_HOME"), zdotdir: abs("ZDOTDIR"), system_git, git_global, msys_roots, app_data, win_startup }
    }

    /// The home folders whose `~`, `.gitconfig`, `.config` and shell startup files count: `home`,
    /// then git's own when it differs (Windows, [`Places::git_home`]).
    pub fn homes(&self) -> Vec<PathBuf> {
        self.home.iter().chain(self.git_home.iter()).cloned().collect()
    }

    /// The Windows places (B1) for a user whose known folders are `roaming`, `local`, `documents`
    /// and `startup` (tests build these from a stand-in home; [`Places::current`] asks Windows):
    /// AppData (the two, and the `AppData` folder holding them when they share one) and the
    /// Startup and PowerShell profile folders.
    pub fn windows_places(roaming: Option<&Path>, local: Option<&Path>, documents: Option<&Path>, startup: Option<&Path>) -> (Vec<PathBuf>, Vec<PathBuf>) {
        let mut app_data: Vec<PathBuf> = [roaming, local].into_iter().flatten().map(Path::to_path_buf).collect();
        if let (Some(r), Some(l)) = (roaming.and_then(Path::parent), local.and_then(Path::parent))
            && r == l
            && r.file_name().is_some_and(|n| n.eq_ignore_ascii_case("AppData"))
        {
            app_data.push(r.to_path_buf());
        }
        let mut win_startup: Vec<PathBuf> = startup.into_iter().map(Path::to_path_buf).collect();
        if let Some(d) = documents {
            win_startup.extend(["PowerShell", "WindowsPowerShell"].iter().map(|n| d.join(n)));
        }
        (app_data, win_startup)
    }

    /// The config folders that may be read: `$XDG_CONFIG_HOME` and `~/.config` (both kept: a
    /// program started without the variable reads the second), for each of [`Places::homes`].
    pub fn config_dirs(&self) -> Vec<PathBuf> {
        let mut v: Vec<PathBuf> = self.xdg_config.iter().cloned().collect();
        for h in self.homes() {
            let c = h.join(".config");
            if !v.contains(&c) {
                v.push(c);
            }
        }
        v
    }
}

/// The home folder of git for Windows (and Git Bash) in the environment `env`, found as git's
/// `compat/mingw.c` finds it when it starts (S17 review): `%HOME%` when set; else
/// `%HOMEDRIVE%%HOMEPATH%` when both are set and that is a folder (`is_dir`: a disconnected home
/// share is not); else `%USERPROFILE%`. Only an absolute result counts (a relative `HOME` would be
/// relative to each git's own working folder). Pure apart from `is_dir`: tests run it on every OS.
pub fn git_home_from(env: &dyn Fn(&str) -> Option<std::ffi::OsString>, is_dir: &dyn Fn(&Path) -> bool) -> Option<PathBuf> {
    let set = |k: &str| env(k).filter(|v| !v.is_empty());
    let found = match set("HOME") {
        Some(h) => Some(PathBuf::from(h)),
        None => {
            let share = set("HOMEDRIVE").zip(set("HOMEPATH")).map(|(mut d, p)| {
                d.push(p);
                PathBuf::from(d)
            });
            share.filter(|s| is_dir(s)).or_else(|| set("USERPROFILE").map(PathBuf::from))
        }
    };
    found.filter(|p| win_absolute(&p.to_string_lossy()))
}

/// Whether a Windows path is absolute: on a drive (`C:\x`, `\\?\C:\x`) or a UNC share. Pure
/// string work ([`win_path_key`]).
fn win_absolute(s: &str) -> bool {
    let key = win_path_key(s);
    let root = key.first().map_or("", String::as_str);
    (root.len() == 2 && root.ends_with(':')) || (root.starts_with("\\\\") && root.len() > 2)
}

/// What the git on PATH says about itself (Windows, S17 review; [`git_install`]): the folders
/// `/` means to its Git Bash (MSYS2) or Cygwin, and the system and global config files it reads.
#[derive(Debug, Clone, Default)]
struct GitInstall {
    roots: Vec<PathBuf>,
    system: Vec<PathBuf>,
    global: Vec<PathBuf>,
}

static GIT_INSTALL: Mutex<Option<(Instant, GitInstall)>> = Mutex::new(None);

/// How long [`git_install`]'s answer is reused (git may be updated or moved meanwhile).
const GIT_INSTALL_TTL: Duration = Duration::from_secs(60);

/// [`GitInstall`], asked of the git on PATH as the connector runs git ([`quiet`]):
/// `git --exec-path` gives its install folder ([`msys_root`]: `/` to its Git Bash) and with it
/// the system config files (`<Git>\etc\gitconfig`, and `<Git>\mingw64\etc\gitconfig` of older
/// versions); `git var GIT_CONFIG_SYSTEM` and `git var GIT_CONFIG_GLOBAL` (git 2.42 and later) name
/// the files it reads; without an install folder, `cygpath -w /` (Cygwin) gives `/`. Cached for
/// [`GIT_INSTALL_TTL`]. Only called on Windows.
fn git_install() -> GitInstall {
    let mut cache = GIT_INSTALL.lock().unwrap_or_else(|p| p.into_inner());
    if let Some((at, g)) = cache.as_ref()
        && at.elapsed() < GIT_INSTALL_TTL
    {
        return g.clone();
    }
    let git = std::ffi::OsStr::new("git");
    let text = |program: &std::ffi::OsStr, args: &[&str]| -> Option<String> {
        let args: Vec<&std::ffi::OsStr> = args.iter().map(std::ffi::OsStr::new).collect();
        quiet(program, &args).filter(|(code, _)| *code == Some(0)).map(|(_, out)| String::from_utf8_lossy(&out).into_owned())
    };
    let lines = |args: &[&str]| -> Vec<PathBuf> { text(git, args).map(|t| t.lines().map(str::trim).filter(|l| !l.is_empty()).map(PathBuf::from).collect()).unwrap_or_default() };
    let mut g = GitInstall::default();
    if let Some((root, prefix)) = text(git, &["--exec-path"]).and_then(|t| msys_root(&t)) {
        g.system.extend([Path::new(&root).join("etc").join("gitconfig"), Path::new(&prefix).join("etc").join("gitconfig")]);
        g.roots.push(PathBuf::from(root));
    }
    g.system.extend(lines(&["var", "GIT_CONFIG_SYSTEM"]));
    g.global.extend(lines(&["var", "GIT_CONFIG_GLOBAL"]));
    if g.roots.is_empty()
        && let Some(root) = text(std::ffi::OsStr::new("cygpath"), &["-w", "/"]).map(|t| t.trim().to_owned()).filter(|t| win_absolute(t))
    {
        g.roots.push(PathBuf::from(root));
    }
    for v in [&mut g.roots, &mut g.system, &mut g.global] {
        let mut seen: Vec<PathBuf> = Vec::new();
        v.retain(|p| !seen.contains(p) && {
            seen.push(p.clone());
            true
        });
    }
    *cache = Some((Instant::now(), g.clone()));
    g
}

/// The folder `/` means to the Git Bash (MSYS2) of a git whose `git --exec-path` answers
/// `exec_path`, with its prefix folder: `C:/Program Files/Git/mingw64/libexec/git-core` gives
/// `C:\Program Files\Git` and `C:\Program Files\Git\mingw64` (S17 review). The exec path must end
/// in `\libexec\git-core` below a folder `mingw64`, `mingw32`, `clangarm64`, `clang64`, `ucrt64`
/// or `usr`, on a drive or share; anything else (a Cygwin git answers a POSIX path) is None. Pure
/// string work: tests run it on every OS.
pub fn msys_root(exec_path: &str) -> Option<(String, String)> {
    let t = exec_path.trim().replace('/', "\\");
    let t = t.trim_end_matches('\\');
    // ASCII lower case keeps every byte offset.
    let cut = t.to_ascii_lowercase().strip_suffix("\\libexec\\git-core")?.len();
    let prefix = &t[..cut];
    let (root, last) = prefix.rsplit_once('\\')?;
    if !["mingw64", "mingw32", "clangarm64", "clang64", "ucrt64", "usr"].iter().any(|n| last.eq_ignore_ascii_case(n)) {
        return None;
    }
    // A git installed at a drive's top (`C:\mingw64\...`): `/` is that drive's root.
    let root = if root.len() == 2 && root.ends_with(':') { format!("{root}\\") } else { root.to_owned() };
    win_absolute(&root).then(|| (root, prefix.to_owned()))
}

/// What no Files op touches, whatever the shared folders hold (S14 review rounds 3 and 4, TM-11,
/// TM-19):
/// - `hidden`: never read or written: the app home (the connector's `--home`, which the desktop
///   starts it with): `connector/policy.json` is the person's local consent (a planted one would turn
///   on control, start and agent answers live), `connector/device.key` the opt-in file key store,
///   and the desktop's mods, frame, programs and settings run or configure code;
/// - `kept`: never written, created, moved or deleted (reads are fine): git's own settings:
///   `~/.gitconfig` and git's `~/.config/git` (also `$XDG_CONFIG_HOME/git`), `/etc/gitconfig` (on
///   Windows, S17 review: also under git's own home, [`Places::git_home`], the git install's
///   system config and the files `git var` names), and
///   (round 4) every file they include (`include.path`, `includeIf.<cond>.path`, whatever the
///   condition, recursively, also ones that do not exist yet) and the absolute paths they name in
///   `core.attributesFile`, `core.excludesFile` and `core.hooksPath` ([`git_named`]): the
///   connector's own git and the person's read them, so a planted filter driver, hooks path or
///   include would run at the next git op (a read op included);
/// - `startup` (round 4): never written either: [`HOME_STARTUP`], [`CONFIG_STARTUP`] and the zsh
///   files under `$ZDOTDIR`: a login shell (the person's, and the connector's agent check) runs
///   them, and so do sign-in, user services and the terminal core; since the S14 narrowing review
///   (B3) also every file they `source` or `.` by a literal path ([`startup_sourced`]), and on
///   Windows (B1) the Startup folder and the PowerShell profile folders;
/// - `trash` (round 4): never written either: the home trash ([`home_trash`]); trash folders at a
///   file system's top (`.Trash`, `.Trash-<uid>`) are refused by name ([`is_trash_name`]). A client
///   that could write there could swap a trash op's own `.trashinfo` for a person's file;
/// - `app_data` (B1, Windows): never written: the AppData folders ([`Places::app_data`]).
///
/// Each is kept canonical, or, while it does not exist, as its deepest existing folder made
/// canonical plus the rest (so creating it is refused too); a kept path that is a link is kept as
/// its target too (a dotfiles folder).
#[derive(Debug, Clone, Default)]
pub struct Private {
    pub hidden: Vec<PathBuf>,
    pub kept: Vec<PathBuf>,
    pub startup: Vec<PathBuf>,
    pub trash: Vec<PathBuf>,
    /// S14 narrowing (bug 7): what the user's dotfiles link to ([`dotfile_links`]): a GNU stow or
    /// dotfiles folder (`~/.vimrc -> dotfiles/vim/dot-vimrc`), never written.
    pub linked: Vec<PathBuf>,
    /// S14 narrowing review B2: [`dotfile_links`] stopped at its cap, so `linked` may miss some:
    /// no write in a shared folder that is, holds or lies in the home folder (fail closed).
    pub links_capped: bool,
    /// S14 narrowing review B1 (Windows): the AppData folders ([`Places::app_data`]): never written,
    /// and a shared folder in one is read-only.
    pub app_data: Vec<PathBuf>,
    /// S14 narrowing: the home folder ([`planned`]); a shared folder that lies in one of its
    /// dot-folders (`~/.config`, `~/.local/bin`) is never written ([`Private::read_only_root`]).
    pub home: Option<PathBuf>,
}

/// The refusal for writing in a shared folder that is or lies in a dot-folder directly in the home
/// folder (S14 narrowing): the denylist covers names below a shared folder; this covers the shared
/// folder.
pub const HOME_DOT_FOLDER: &str = "this shared folder is or lies in a dot-folder of the home folder (~/.config, ~/.local and the like): nothing in it is created, changed, moved or deleted from the Hub; share a project folder instead";

/// The refusal for writing in, or in a shared folder that is or lies in, AppData (S14 narrowing
/// review B1, Windows).
pub const APP_DATA: &str = "it is in AppData (other programs' settings and data, some of which run programs): nothing there is created, changed, moved or deleted from the Hub; share a project folder instead";

/// The refusal for writing where one of the user's dotfiles links to (S14 narrowing, bug 7).
pub const DOTFILE_LINK: &str = "one of this computer's user's dotfiles links here (a GNU stow or dotfiles folder: ~/.vimrc -> this, for example): nothing there is created, changed, moved or deleted from the Hub";

/// The refusal for writing in a shared folder under the home folder while [`dotfile_links`] stopped
/// at its cap (S14 narrowing review B2: fail closed).
pub const DOTFILE_LINKS_CAPPED: &str = "this computer's user has more dotfile links than Files checks (4096 links, or a home folder too large to look through), so a link into this shared folder could be missed: nothing in a shared folder under the home folder is created, changed, moved or deleted from the Hub until there are fewer";

/// Links [`dotfile_links`] collects at most: past it the result is `capped` (B2: links, not
/// entries, count; the old cap of 4096 entries was passed by a real home folder, 6,479 entries).
pub const DOTFILE_LINKS_MAX: usize = 4096;
/// Entries [`dotfile_links`] looks at, at most (a home folder this large is `capped` too).
const DOTFILE_ENTRIES_MAX: usize = 200_000;
/// How long a walk's result is reused while none of the folders it read changed.
const DOTFILE_LINKS_TTL: Duration = Duration::from_secs(60);
/// Folders of the home folder [`dotfile_links`] never looks into (B2): caches, package stores and
/// browser or Flatpak data that dotfiles managers do not link from (each name a dotfile, so the
/// denylist covers them), and `~/.ssh` (kept whole).
pub const DOTFILE_SKIP: [&str; 11] = [".cache", ".ssh", ".tmp", ".npm", ".cargo/registry", ".rustup", ".gradle", ".android", ".vscode/extensions", ".mozilla", ".var"];

/// What [`dotfile_links`] found: the targets, and whether it stopped at a cap.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct DotfileLinks {
    pub targets: Vec<PathBuf>,
    pub capped: bool,
}

/// The last walk of [`dotfile_links`]: its places, every folder it read (with its [`Stamp`]), what
/// it found and when (S14 narrowing review F10: reused while nothing changed, not walked for every
/// op and download chunk).
struct LinksWalk {
    key: (Option<PathBuf>, Option<PathBuf>),
    dirs: Vec<(PathBuf, Stamp)>,
    found: DotfileLinks,
    at: Instant,
    /// The clock when the walk began: a folder whose time is this close to it is "racy" (a change
    /// in the same clock tick keeps its time), so the result is not reused (as git's index does).
    started: std::time::SystemTime,
}

/// Whether a folder's [`Stamp`] can vouch for it: its time lies well before the walk began.
fn settled(s: &Stamp, started: std::time::SystemTime) -> bool {
    s.as_ref().and_then(|x| x.1).is_some_and(|m| m + Duration::from_secs(2) < started)
}

static DOTFILE_LINKS: Mutex<Option<LinksWalk>> = Mutex::new(None);

/// What the user's dotfiles link to (S14 narrowing, bug 7: GNU stow, a dotfiles folder): every
/// link among the home folder's entries whose name starts with '.', inside those folders, and one
/// level further (`~/.config/nvim/init.lua`), and in `$XDG_CONFIG_HOME` likewise (also when it is
/// a folder the home walk does not reach: B6), as [`planned`] targets (a dangling link's too).
/// `~/.config`, `~/.local/bin` and `$XDG_CONFIG_HOME` are looked through first (B2); the folders of
/// [`DOTFILE_SKIP`] never. A target that is the home folder or holds it is left out (it would refuse
/// every write). At most [`DOTFILE_LINKS_MAX`] links (and [`DOTFILE_ENTRIES_MAX`] entries): past
/// either, `capped` (B2: writes under the home folder are then refused, fail closed). The denylist
/// already refuses every dot name; this covers the targets whose names have no dot (`stow
/// --dotfiles`' `dot-vimrc`). Cached until a folder it read changes (size, time, inode) or for
/// [`DOTFILE_LINKS_TTL`] at most (F10).
pub fn dotfile_links(places: &Places) -> DotfileLinks {
    let Some(home) = places.home.as_deref() else { return DotfileLinks::default() };
    let key = (places.home.clone(), places.xdg_config.clone());
    let mut cache = DOTFILE_LINKS.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(c) = cache.as_ref()
        && c.key == key
        && c.at.elapsed() < DOTFILE_LINKS_TTL
        && c.dirs.iter().all(|(d, s)| settled(s, c.started) && stamp(d) == *s)
    {
        return c.found.clone();
    }
    let started = std::time::SystemTime::now();
    let (found, dirs) = walk_dotfile_links(home, places.xdg_config.as_deref(), DOTFILE_LINKS_MAX, DOTFILE_ENTRIES_MAX);
    *cache = Some(LinksWalk { key, dirs, found: found.clone(), at: Instant::now(), started });
    found
}

/// The walk of [`dotfile_links`], with its caps (tests use small ones): what it found, and every
/// folder it read with its [`Stamp`].
#[doc(hidden)]
pub fn walk_dotfile_links(home: &Path, xdg_config: Option<&Path>, links_max: usize, entries_max: usize) -> (DotfileLinks, Vec<(PathBuf, Stamp)>) {
    let home_c = planned(home);
    let skip: Vec<PathBuf> = DOTFILE_SKIP.iter().map(|s| home.join(s)).collect();
    // (folder, the level of its entries below the home folder, only names starting with '.')
    let mut queue: std::collections::VecDeque<(PathBuf, usize, bool)> = std::collections::VecDeque::new();
    let mut queued: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    let mut push = |q: &mut std::collections::VecDeque<(PathBuf, usize, bool)>, dir: PathBuf, level: usize, only_dot: bool| {
        if queued.insert(dir.clone()) {
            q.push_back((dir, level, only_dot));
        }
    };
    // Where dotfiles managers link most first (B2), then $XDG_CONFIG_HOME wherever it is (B6),
    // then the home folder's own dot entries.
    push(&mut queue, home.join(".config"), 2, false);
    push(&mut queue, home.join(".local").join("bin"), 3, false);
    if let Some(x) = xdg_config {
        push(&mut queue, x.to_path_buf(), 2, false);
    }
    push(&mut queue, home.to_path_buf(), 1, true);
    let (mut entries, mut capped) = (0usize, false);
    let mut out: Vec<PathBuf> = Vec::new();
    let mut seen: std::collections::HashSet<PathBuf> = std::collections::HashSet::new();
    let mut dirs: Vec<(PathBuf, Stamp)> = Vec::new();
    'walk: while let Some((dir, level, only_dot)) = queue.pop_front() {
        let Ok(rd) = std::fs::read_dir(&dir) else { continue };
        dirs.push((dir.clone(), stamp(&dir)));
        for e in rd.flatten() {
            let name = e.file_name();
            if only_dot && !name.to_string_lossy().starts_with('.') {
                continue;
            }
            let path = e.path();
            if skip.contains(&path) {
                continue;
            }
            entries += 1;
            if entries > entries_max {
                capped = true;
                break 'walk;
            }
            let Ok(ft) = e.file_type() else { continue };
            if ft.is_symlink() {
                let target = std::fs::canonicalize(&path).ok().or_else(|| std::fs::read_link(&path).ok().map(|t| planned(&dir.join(t))));
                if let Some(t) = target.filter(|t| !crate::policy::within(&home_c, t))
                    && seen.insert(t.clone())
                {
                    if out.len() >= links_max {
                        capped = true;
                        break 'walk;
                    }
                    out.push(t);
                }
            } else if ft.is_dir() && level < 3 {
                push(&mut queue, path, level + 1, false);
            }
        }
    }
    (DotfileLinks { targets: out, capped }, dirs)
}

/// Files a shell startup file reads with `source` or `.` (S14 narrowing review B3): a planted one
/// runs at the next login or shell like the startup file itself. Literal targets only: `~/...`,
/// `$HOME/...` and `${HOME}/...` from the home folder, and absolute paths; a relative path or
/// another variable is left out. Each sourced file that exists is read in turn (recursively, at
/// most [`GIT_INCLUDES_MAX`] files, [`GIT_INCLUDE_DEPTH`] deep). `homes` and `roots` as
/// [`sourced_targets`] takes them. Cached like [`git_named`].
pub fn startup_sourced(starts: &[PathBuf], homes: &[PathBuf], roots: &[PathBuf]) -> Vec<PathBuf> {
    let context: Vec<PathBuf> = homes.iter().chain([PathBuf::new()].iter()).chain(roots).cloned().collect();
    let mut cache = SOURCED.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(c) = cache.as_ref()
        && c.starts == starts
        && c.context == context
        && c.files.iter().all(|(f, s)| stamp(f) == *s)
    {
        return c.named.clone();
    }
    let mut queue: std::collections::VecDeque<(PathBuf, usize)> = starts.iter().map(|p| (p.clone(), 0)).collect();
    let (mut files, mut named): (Vec<(PathBuf, Stamp)>, Vec<PathBuf>) = (Vec::new(), Vec::new());
    while let Some((f, depth)) = queue.pop_front() {
        let f = readable(&f).into_owned();
        if files.len() >= GIT_INCLUDES_MAX || files.iter().any(|(x, _)| *x == f) {
            continue;
        }
        let s = stamp(&f);
        files.push((f.clone(), s));
        if !f.is_file() {
            continue;
        }
        let Ok(text) = read_capped(&f, 256 * 1024) else { continue };
        for t in sourced_targets(&text, homes, roots) {
            if !named.contains(&t) {
                named.push(t.clone());
            }
            if depth < GIT_INCLUDE_DEPTH {
                queue.push_back((t, depth + 1));
            }
        }
    }
    *cache = Some(GitNamed { starts: starts.to_vec(), context, files, named: named.clone() });
    named
}

static SOURCED: Mutex<Option<GitNamed>> = Mutex::new(None);

/// At most `max` bytes of a file, as text (lossy).
fn read_capped(p: &Path, max: u64) -> std::io::Result<String> {
    let mut b = Vec::new();
    std::io::Read::read_to_end(&mut std::io::Read::take(std::fs::File::open(p)?, max), &mut b)?;
    Ok(String::from_utf8_lossy(&b).into_owned())
}

/// The literal targets of `source <file>` and `. <file>` in shell text (B3): each command of a line
/// (split at `;`, `&&`, `||` and `|`, after `then`, `do`, `else`, `{`, `(` or `!`) whose first word is
/// `source` or `.`; its next word, unquoted, expanded when it is `~/...`, `$HOME/...`,
/// `${HOME}/...` (from each of `homes`: the user's and, on Windows, git's own when it differs,
/// fail closed) or absolute. Comments are skipped.
///
/// An absolute target is a POSIX one (`/etc/x.sh`) on every OS. On Windows (S17's first Windows
/// run) the shell that reads the home folder's `.bashrc` and `.bash_profile` is Git Bash (MSYS2) or
/// Cygwin, so such a target is read as that shell reads it ([`msys_paths`]: `/c/x.sh` and
/// `/cygdrive/c/x.sh` are `C:\x.sh`, `//srv/share/x.sh` a UNC share, any other `/...` lies in each
/// of `roots`, the folders `/` means to that shell, and also on the current drive), and a Windows
/// absolute path (`C:/x.sh`, `C:\x.sh`, which Git Bash also takes) is followed as well. Linux is
/// unchanged: there a target starting with `/` is the absolute path itself, and `roots` is unused.
pub fn sourced_targets(text: &str, homes: &[PathBuf], roots: &[PathBuf]) -> Vec<PathBuf> {
    let roots: Vec<String> = roots.iter().map(|r| r.to_string_lossy().into_owned()).collect();
    let roots: Vec<&str> = roots.iter().map(String::as_str).collect();
    let mut out = Vec::new();
    for line in text.lines() {
        let line = line.trim();
        if line.starts_with('#') {
            continue;
        }
        let line = line.replace("&&", ";").replace("||", ";").replace('|', ";");
        for cmd in line.split(';') {
            let mut words = shell_words(cmd).into_iter();
            let mut first = words.next();
            while first.as_deref().is_some_and(|w| ["then", "do", "else", "{", "(", "!", "elif", "if"].contains(&w)) {
                first = words.next();
            }
            if !first.as_deref().is_some_and(|w| w == "source" || w == ".") {
                continue;
            }
            let Some(target) = words.next() else { continue };
            let expanded: Vec<PathBuf> = if let Some(rest) = target.strip_prefix("~/").or_else(|| target.strip_prefix("$HOME/")).or_else(|| target.strip_prefix("${HOME}/")) {
                // Windows: `\` (a `\?\` home takes `/` literally, and no name holds one).
                homes.iter().map(|h| h.join(if cfg!(windows) { rest.replace('/', "\\") } else { rest.to_owned() })).collect()
            } else if target.contains('$') {
                Vec::new()
            } else if target.starts_with('/') {
                if cfg!(windows) { msys_paths(&target, &roots).into_iter().map(PathBuf::from).collect() } else { vec![PathBuf::from(&target)] }
            } else if Path::new(&target).is_absolute() {
                vec![PathBuf::from(&target)]
            } else {
                Vec::new()
            };
            for t in expanded {
                if !t.as_os_str().is_empty() && !out.contains(&t) {
                    out.push(t);
                }
            }
        }
    }
    out
}

/// The words of one shell command: whitespace-separated, a `"..."` or `'...'` part kept whole
/// (quotes removed), a `#` at a word's start ends the command.
fn shell_words(cmd: &str) -> Vec<String> {
    let (mut words, mut cur, mut quote, mut started) = (Vec::new(), String::new(), None::<char>, false);
    for ch in cmd.chars() {
        match quote {
            Some(q) if ch == q => quote = None,
            Some(_) => cur.push(ch),
            None if ch == '"' || ch == '\'' => {
                quote = Some(ch);
                started = true;
            }
            None if ch.is_whitespace() => {
                if started {
                    words.push(std::mem::take(&mut cur));
                    started = false;
                }
            }
            None if ch == '#' && !started => break,
            None => {
                cur.push(ch);
                started = true;
            }
        }
    }
    if started {
        words.push(cur);
    }
    words
}

/// A POSIX absolute path as Git Bash (MSYS2) and Cygwin read it on Windows (S17's first Windows
/// run, [`sourced_targets`]): `/c` and `/c/...` (a single drive letter, Git Bash) and `/cygdrive/c/...`
/// (Cygwin) are that drive's root and path (`C:\...`); `//srv/share/...` is a UNC share
/// (`\\srv\share\...`). Any other `/...` lies in the folder `/` means to that shell (S17 review):
/// Git Bash's install folder (`/etc/x.sh` is `<Git>\etc\x.sh`; a Scoop or portable git's is
/// writable by the user), Cygwin's (`C:\cygwin64`): one path in each of `roots`
/// ([`Places::msys_roots`]), then the current drive's (`\...`) as well, fail closed (a shell
/// whose root was not found). `/tmp` is `%TEMP%` to Git Bash, which lies in AppData (never written
/// on Windows). Pure string work, so tests run it on every OS.
pub fn msys_paths(target: &str, roots: &[&str]) -> Vec<String> {
    let drive = |rest: &str| -> Option<String> {
        let mut parts = rest.splitn(2, '/');
        let letter = parts.next().filter(|l| l.len() == 1 && l.as_bytes()[0].is_ascii_alphabetic())?;
        Some(format!("{}:\\{}", letter.to_ascii_uppercase(), parts.next().unwrap_or("").replace('/', "\\")))
    };
    if let Some(unc) = target.strip_prefix("//").filter(|r| !r.starts_with('/')) {
        return vec![format!("\\\\{}", unc.replace('/', "\\"))];
    }
    if let Some(d) = target.strip_prefix("/cygdrive/").and_then(drive) {
        return vec![d];
    }
    if let Some(d) = target.strip_prefix('/').and_then(drive) {
        return vec![d];
    }
    let rest = target.trim_start_matches('/').replace('/', "\\");
    let mut out: Vec<String> = roots.iter().map(|r| format!("{}\\{rest}", r.trim_end_matches(['\\', '/']))).collect();
    out.push(target.replace('/', "\\"));
    out
}

// ---- Windows path spellings (S17's first Windows run, SEC-09) ----------------------------------
//
// `std::fs::canonicalize` and a handle's final path spell a path `\\?\C:\...`; a person, git's own
// settings, the known folders and the home folder spell it `C:\...`, in any case, with `/` or `\`.
// Each comparison of a protected path on Windows goes through [`win_within`] (it is
// [`crate::policy::within`] there), and git is given the plain spelling ([`win_plain`]): git for
// Windows refuses to open a `\\?\` path (its NTFS protection reads `?` and the second `:` as
// illegal characters), so the git settings it was asked to read through one were never read and
// the hooks folder they name was not kept (S17 run 46102454309, tests/windows.rs: the test's
// canonical stand-in home; a production home comes from `%USERPROFILE%`, plain, and was read).
// Names compare as Windows compares them ([`win_fold`]: the system's upcase table). 8.3 short
// names are resolved by canonicalize wherever the entry exists; a kept path whose missing part
// spells one is kept from the folder above it ([`short_name_cut`]).

/// A Windows path without its verbatim or device prefix, as Win32 and git spell it: `\\?\C:\x`,
/// `\??\C:\x` and `\\.\C:\x` are `C:\x`; `\\?\UNC\srv\x` (also after `\??\` and `\\.\`) is `\\srv\x`.
/// Other prefixes (`\\?\Volume{...}\`, `\\.\pipe\`) are kept. `/` counts as `\` in the prefix.
/// Pure string work: tests run it on every OS.
pub fn win_plain(s: &str) -> std::borrow::Cow<'_, str> {
    let b = s.as_bytes();
    let sep = |i: usize| b.get(i).is_some_and(|&c| c == b'\\' || c == b'/');
    let device = b.len() >= 4 && sep(0) && sep(3) && ((sep(1) && (b[2] == b'?' || b[2] == b'.')) || (b[1] == b'?' && b[2] == b'?'));
    if device {
        let rest = &s[4..];
        let r = rest.as_bytes();
        if r.len() >= 2 && r[0].is_ascii_alphabetic() && r[1] == b':' && (r.len() == 2 || r[2] == b'\\' || r[2] == b'/') {
            return std::borrow::Cow::Borrowed(rest);
        }
        if r.len() >= 4 && r[..3].eq_ignore_ascii_case(b"UNC") && (r[3] == b'\\' || r[3] == b'/') {
            return std::borrow::Cow::Owned(format!("\\\\{}", &rest[4..]));
        }
    }
    std::borrow::Cow::Borrowed(s)
}

/// One character in the upper case of Unicode's simple case mapping (UnicodeData field 12: one
/// character for one, the Greek letters with ypogegrammeni included, `ß` kept), inside the Basic
/// Multilingual Plane, except `ı` (U+0131) and `ſ` (U+017F), which Windows keeps apart from `I`
/// and `S` (as .NET's ordinal casing does, which follows it). The pure stand-in for Windows' own
/// upcase table ([`win_fold`]) where that table is not at hand: on Linux, where only tests use
/// Windows paths (S17 review: `char::to_uppercase` is the full mapping, which folds `ı` and `ſ`
/// and leaves `ᾀ` alone, so it is not this).
#[cfg_attr(all(windows, not(test)), allow(dead_code))]
fn ntfs_upper(c: char) -> char {
    match u32::from(c) {
        0x0131 | 0x017F => return c,
        // Full upper case is two characters (`ἈΙ`), simple upper case the capital with
        // prosgegrammeni.
        0x1F80..=0x1F87 | 0x1F90..=0x1F97 | 0x1FA0..=0x1FA7 => return char::from_u32(u32::from(c) + 8).unwrap_or(c),
        0x1FB3 | 0x1FC3 | 0x1FF3 => return char::from_u32(u32::from(c) + 9).unwrap_or(c),
        n if n > 0xFFFF => return c,
        _ => {}
    }
    let mut u = c.to_uppercase();
    match (u.next(), u.next()) {
        (Some(x), None) if u32::from(x) <= 0xFFFF => x,
        _ => c,
    }
}

/// A name as Windows compares names: on Windows each UTF-16 unit through the system's upcase
/// table (`RtlUpcaseUnicodeChar`, the table NTFS compares names with; each volume keeps the copy
/// it was formatted with), elsewhere [`ntfs_upper`] (tests).
fn win_fold(name: &str) -> String {
    #[cfg(windows)]
    {
        sys::upcase(name)
    }
    #[cfg(not(windows))]
    {
        name.chars().map(ntfs_upper).collect()
    }
}

/// The comparison key of a Windows path: [`win_plain`], `/` read as `\`, empty and `.` components
/// dropped (`..` is kept: canonical paths hold none), every name case-folded as Windows compares
/// names ([`win_fold`]). The first element is the root: `C:` for a drive (`C:.` for a path
/// relative to a drive's current folder), `\\SRV\SHARE` for a UNC share, `\` for a path from the
/// current drive's root, empty for a relative path. Pure string work apart from Windows' upcase
/// table: tests run it on every OS.
pub fn win_path_key(s: &str) -> Vec<String> {
    let t = win_plain(s).replace('/', "\\");
    let fold = win_fold;
    let names = |rest: &str| rest.split('\\').filter(|c| !c.is_empty() && *c != ".").map(fold).collect::<Vec<String>>();
    let b = t.as_bytes();
    if let Some(unc) = t.strip_prefix("\\\\") {
        let mut it = unc.split('\\').filter(|c| !c.is_empty());
        let root = match (it.next(), it.next()) {
            (Some(srv), Some(share)) => format!("\\\\{}\\{}", fold(srv), fold(share)),
            (Some(srv), None) => format!("\\\\{}", fold(srv)),
            _ => "\\\\".to_owned(),
        };
        let rest: Vec<&str> = it.collect();
        let mut key = vec![root];
        key.extend(names(&rest.join("\\")));
        return key;
    }
    if b.len() >= 2 && b[0].is_ascii_alphabetic() && b[1] == b':' {
        let letter = (b[0] as char).to_ascii_uppercase();
        let root = if b.get(2) == Some(&b'\\') { format!("{letter}:") } else { format!("{letter}:.") };
        let mut key = vec![root];
        key.extend(names(&t[2..]));
        return key;
    }
    let mut key = vec![if t.starts_with('\\') { "\\".to_owned() } else { String::new() }];
    key.extend(names(&t));
    key
}

/// Whether the Windows path `p` is `root` or lies below it, whatever the spelling of either
/// ([`win_path_key`]: with or without `\\?\`, any case, `/` or `\`). [`crate::policy::within`] on
/// Windows. Pure string work: tests run it on every OS.
pub fn win_within(p: &str, root: &str) -> bool {
    win_path_key(p).starts_with(&win_path_key(root))
}

/// Whether a file name has the form of an NTFS 8.3 short name with a numeric tail (`PROGRA~1`,
/// `MYHOOK~1`, `AB12C~12.SH`): at most 8 characters before an optional extension of 1 to 3, and a
/// `~` followed by digits only at the end of the part before the dot. Windows gives one to each
/// long name (where 8.3 names are on), and a path that spells it reaches the long-named entry.
pub fn short_name_like(name: &str) -> bool {
    let (base, ext) = match name.rsplit_once('.') {
        Some((b, e)) => (b, Some(e)),
        None => (name, None),
    };
    if base.is_empty() || base.chars().count() > 8 || ext.is_some_and(|e| e.is_empty() || e.chars().count() > 3) {
        return false;
    }
    base.rsplit_once('~').is_some_and(|(_, digits)| !digits.is_empty() && digits.bytes().all(|b| b.is_ascii_digit()))
}

/// For a kept path ([`planned_tail`]: `p`, whose last `missing` components do not exist yet): when
/// one of those spells an 8.3 short name ([`short_name_like`]), the folder above the first such
/// component. A short name only reaches its long-named entry once that exists, and the Hub could
/// create the long name (`myhooks`, whose short name is `MYHOOK~1`) under a name nothing else
/// keeps; keeping the folder above refuses that (fail closed). Windows only ([`planned_all`]).
pub fn short_name_cut(p: &Path, missing: usize) -> Option<PathBuf> {
    let comps: Vec<std::path::Component<'_>> = p.components().collect();
    let first_missing = comps.len().checked_sub(missing)?;
    let at = (first_missing..comps.len()).find(|&i| matches!(comps[i], std::path::Component::Normal(n) if short_name_like(&n.to_string_lossy())))?;
    Some(comps[..at].iter().collect())
}

/// Whether a path component names a trash folder at a file system's top (`.Trash`, `.Trash-<uid>`;
/// the freedesktop.org trash specification): no client write goes there (S14 review round 4).
pub fn is_trash_name(c: &str) -> bool {
    c == ".Trash" || c.strip_prefix(".Trash-").is_some_and(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
}

/// A file's identity for the cache of [`git_named`]: its size, modification time and inode (each
/// for the link and for what it names), or None while it does not exist.
pub type Stamp = Option<(u64, Option<std::time::SystemTime>, u64, u64, Option<std::time::SystemTime>, u64)>;

fn stamp(p: &Path) -> Stamp {
    #[cfg(unix)]
    let ino = |m: &std::fs::Metadata| std::os::unix::fs::MetadataExt::ino(m);
    #[cfg(not(unix))]
    let ino = |_: &std::fs::Metadata| 0u64;
    let l = std::fs::symlink_metadata(p).ok()?;
    let f = std::fs::metadata(p).ok();
    Some((l.len(), l.modified().ok(), ino(&l), f.as_ref().map_or(0, |m| m.len()), f.as_ref().and_then(|m| m.modified().ok()), f.as_ref().map_or(0, ino)))
}

/// What [`git_named`] read: every config file it visited (with its [`Stamp`]) and the paths found.
struct GitNamed {
    starts: Vec<PathBuf>,
    /// What else the answer depends on: the home folders (and the MSYS roots).
    context: Vec<PathBuf>,
    files: Vec<(PathBuf, Stamp)>,
    named: Vec<PathBuf>,
}

static GIT_NAMED: Mutex<Option<GitNamed>> = Mutex::new(None);

/// Config files read at most (includes of includes), and how deep.
const GIT_INCLUDES_MAX: usize = 64;
const GIT_INCLUDE_DEPTH: usize = 10;

/// The entries of one git config file (not its includes) that name paths: `include.path`,
/// `includeIf.<cond>.path`, `core.attributesFile`, `core.excludesFile`, `core.hooksPath`, as
/// (key, value). Asked of git itself (`git config -f <file> --null --get-regexp`, the connector's
/// git environment: no `GIT_*` variable), which parses its own syntax; nothing runs. On Windows
/// the file is given in its plain spelling ([`win_plain`]): git for Windows does not open a `\\?\`
/// path, and the settings it was asked to read through one were left out (S17's first Windows run).
/// When git does not answer (not on PATH, as on a Windows computer whose git comes with GitHub
/// Desktop or Visual Studio; ended after 5 s; any exit but 0 or 1, "no such key"), the file is
/// read by [`scan_config_paths`] instead (S17 review: fail closed, not nothing kept).
fn git_config_paths(file: &Path) -> Vec<(String, String)> {
    git_config_paths_with(std::ffi::OsStr::new("git"), file)
}

/// [`git_config_paths`] with the git program `git` (tests give one that cannot start).
fn git_config_paths_with(git: &std::ffi::OsStr, file: &Path) -> Vec<(String, String)> {
    let spelled = if cfg!(windows) { file.to_str().map(|s| PathBuf::from(win_plain(s).as_ref())) } else { None };
    let regexp = std::ffi::OsStr::new(r"^(include(if\..*)?\.path|core\.(attributesfile|excludesfile|hookspath))$");
    let args: [&std::ffi::OsStr; 6] = ["config".as_ref(), "-f".as_ref(), spelled.as_deref().unwrap_or(file).as_os_str(), "--null".as_ref(), "--get-regexp".as_ref(), regexp];
    match quiet(git, &args) {
        Some((Some(0), out)) => String::from_utf8_lossy(&out).split('\0').filter_map(|r| r.split_once('\n')).map(|(k, v)| (k.to_ascii_lowercase(), v.to_owned())).collect(),
        Some((Some(1), _)) => Vec::new(),
        _ => read_capped(file, CONFIG_SCAN_MAX).map(|t| scan_config_paths(&t)).unwrap_or_default(),
    }
}

/// Bytes of a config file [`scan_config_paths`] reads at most.
const CONFIG_SCAN_MAX: u64 = 1024 * 1024;

/// Runs `program` with `args` as the connector runs git for itself: no `GIT_*` variable,
/// `LC_ALL=C`, stdin closed, stderr dropped, no console window on Windows; ended after 5 s (a git
/// that hangs). Its exit code and output (4 MiB at most), or None when it could not start or did
/// not end in time.
fn quiet(program: &std::ffi::OsStr, args: &[&std::ffi::OsStr]) -> Option<(Option<i32>, Vec<u8>)> {
    let mut c = std::process::Command::new(program);
    c.args(args);
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().to_ascii_uppercase().starts_with("GIT_") {
            c.env_remove(k);
        }
    }
    c.env("LC_ALL", "C").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null());
    #[cfg(windows)]
    std::os::windows::process::CommandExt::creation_flags(&mut c, 0x0800_0000);
    let mut child = c.spawn().ok()?;
    // Read while it runs: an answer larger than the pipe's buffer would otherwise hold it.
    let so = child.stdout.take()?;
    let reader = std::thread::spawn(move || {
        let mut out = Vec::new();
        let _ = std::io::Read::read_to_end(&mut std::io::Read::take(so, 4 << 20), &mut out);
        out
    });
    let deadline = Instant::now() + Duration::from_secs(5);
    let status = loop {
        match child.try_wait() {
            Ok(Some(s)) => break Some(s),
            Ok(None) if Instant::now() < deadline => std::thread::sleep(Duration::from_millis(5)),
            _ => {
                let _ = child.kill();
                let _ = child.wait();
                break None;
            }
        }
    };
    let out = reader.join().unwrap_or_default();
    status.map(|s| (s.code(), out))
}

/// A conservative reading of a git config file's text, for when git cannot answer
/// ([`git_config_paths`], S17 review): every `hooksPath`, `excludesFile`, `attributesFile` and
/// `path` key, whatever its section (also one after a section header on the same line), any
/// case, with its value as git reads it (quotes removed, `\\`, `\"`, `\t`, `\n` and `\b` undone,
/// another escape kept as written, a line ending in `\` continued, a `#` or `;` outside quotes
/// ending it, unquoted spaces at its ends dropped), answered as [`git_config_paths`] answers:
/// `path` as `include.path` (followed as an include), the others as `core.<key>`. A `path` of
/// another section (a submodule's) is kept too: more is kept, never less.
fn scan_config_paths(text: &str) -> Vec<(String, String)> {
    let mut out = Vec::new();
    let mut lines = text.lines();
    while let Some(line) = lines.next() {
        let mut rest = line.trim_start();
        if let Some(r) = rest.strip_prefix('[') {
            // The section header ends at the first `]` outside quotes.
            let (mut quoted, mut end, mut it) = (false, None, r.char_indices());
            while let Some((i, c)) = it.next() {
                match c {
                    '"' => quoted = !quoted,
                    '\\' if quoted => {
                        it.next();
                    }
                    ']' if !quoted => {
                        end = Some(i);
                        break;
                    }
                    _ => {}
                }
            }
            let Some(end) = end else { continue };
            rest = r[end + 1..].trim_start();
        }
        let len = rest.find(|c: char| !(c.is_ascii_alphanumeric() || c == '-')).unwrap_or(rest.len());
        let key = match rest[..len].to_ascii_lowercase().as_str() {
            "path" => "include.path",
            "hookspath" => "core.hookspath",
            "excludesfile" => "core.excludesfile",
            "attributesfile" => "core.attributesfile",
            _ => continue,
        };
        let Some(first) = rest[len..].trim_start().strip_prefix('=') else { continue };
        let (mut value, mut spaces, mut quoted, mut part) = (String::new(), String::new(), false, first.to_owned());
        'value: loop {
            let mut continued = false;
            let mut chars = part.chars();
            while let Some(c) = chars.next() {
                match c {
                    '\\' => {
                        let Some(n) = chars.next() else {
                            // A line continued on the next one.
                            continued = true;
                            break;
                        };
                        value.push_str(&std::mem::take(&mut spaces));
                        match n {
                            'n' => value.push('\n'),
                            't' => value.push('\t'),
                            'b' => value.push('\u{8}'),
                            '\\' | '"' => value.push(n),
                            other => {
                                value.push('\\');
                                value.push(other);
                            }
                        }
                    }
                    '"' => {
                        value.push_str(&std::mem::take(&mut spaces));
                        quoted = !quoted;
                    }
                    '#' | ';' if !quoted => break 'value,
                    c if c.is_whitespace() && !quoted => {
                        if !value.is_empty() {
                            spaces.push(c);
                        }
                    }
                    c => {
                        value.push_str(&std::mem::take(&mut spaces));
                        value.push(c);
                    }
                }
            }
            if !continued {
                break;
            }
            match lines.next() {
                Some(l) => part = l.to_owned(),
                None => break,
            }
        }
        out.push((key.to_owned(), value));
    }
    out
}

/// A path value as git expands it: `~` and `~/...` from each of the home folders `homes` (the
/// user's and, on Windows, git's own when it differs: both kept, fail closed); `~user/` and
/// `%(prefix)/` are left out, and so is a relative value (relative to the repository: the
/// work tree's own, open item 27 (h)) unless `base` is given (an include: relative to the including
/// file's folder).
fn git_paths(value: &str, homes: &[PathBuf], base: Option<&Path>) -> Vec<PathBuf> {
    let v = value.trim();
    if v.is_empty() {
        return Vec::new();
    }
    if v == "~" {
        return homes.to_vec();
    }
    if let Some(rest) = v.strip_prefix("~/") {
        return homes.iter().map(|h| h.join(rest)).collect();
    }
    if v.starts_with('~') || v.starts_with("%(") {
        return Vec::new();
    }
    let p = PathBuf::from(v);
    if p.is_absolute() {
        return vec![p];
    }
    base.map(|b| b.join(p)).into_iter().collect()
}

/// `p` as Windows can open it: a `\\?\` spelling that holds `/`, `.` or `..` names nothing on
/// disk (Win32 takes it literally), so its plain spelling ([`win_plain`]) is given, which Win32
/// normalises (a relative include joined to a canonical folder, `~/a/b` on a canonical home; S17
/// review). Anything else, and every path on Linux, as it is.
fn readable(p: &Path) -> std::borrow::Cow<'_, Path> {
    if cfg!(windows)
        && let Some(s) = p.to_str()
        && (s.contains('/') || s.split('\\').any(|c| c == "." || c == ".."))
    {
        return std::borrow::Cow::Owned(PathBuf::from(win_plain(s).as_ref()));
    }
    std::borrow::Cow::Borrowed(p)
}

/// The paths git's own config files name (S14 review round 4): starting from `starts`
/// (`~/.gitconfig`, `<config>/git/config`, `/etc/gitconfig`), every include target, whatever its
/// condition and whether it exists, followed recursively ([`GIT_INCLUDE_DEPTH`],
/// [`GIT_INCLUDES_MAX`]), with the folder of the including file as named and as canonical, and the
/// absolute `core.attributesFile`, `core.excludesFile` and `core.hooksPath`; `~` from each of
/// `homes` ([`git_paths`]). Each file is read in a spelling Windows can open ([`readable`]).
/// Cached until one of the files read changes (size, time, inode, for the link and its target).
pub fn git_named(starts: &[PathBuf], homes: &[PathBuf]) -> Vec<PathBuf> {
    let mut cache = GIT_NAMED.lock().unwrap_or_else(|p| p.into_inner());
    if let Some(c) = cache.as_ref()
        && c.starts == starts
        && c.context == homes
        && c.files.iter().all(|(f, s)| stamp(f) == *s)
    {
        return c.named.clone();
    }
    let mut queue: std::collections::VecDeque<(PathBuf, usize)> = starts.iter().map(|p| (p.clone(), 0)).collect();
    let (mut files, mut named): (Vec<(PathBuf, Stamp)>, Vec<PathBuf>) = (Vec::new(), Vec::new());
    while let Some((f, depth)) = queue.pop_front() {
        let f = readable(&f).into_owned();
        if files.len() >= GIT_INCLUDES_MAX || files.iter().any(|(x, _)| *x == f) {
            continue;
        }
        let s = stamp(&f);
        let exists = s.is_some() && f.is_file();
        files.push((f.clone(), s));
        if !exists {
            continue;
        }
        let dirs: Vec<PathBuf> = [f.parent().map(Path::to_path_buf), std::fs::canonicalize(&f).ok().and_then(|c| c.parent().map(Path::to_path_buf))].into_iter().flatten().collect();
        for (key, value) in git_config_paths(&f) {
            if key.starts_with("include") {
                for d in &dirs {
                    for t in git_paths(&value, homes, Some(d)) {
                        if !named.contains(&t) {
                            named.push(t.clone());
                        }
                        if depth < GIT_INCLUDE_DEPTH {
                            queue.push_back((t, depth + 1));
                        }
                    }
                }
            } else {
                for t in git_paths(&value, homes, None) {
                    if !named.contains(&t) {
                        named.push(t);
                    }
                }
            }
        }
    }
    *cache = Some(GitNamed { starts: starts.to_vec(), context: homes.to_vec(), files, named: named.clone() });
    named
}

/// Every path in `v` as [`planned`], and a link also as itself made absolute (the link's own name
/// stays covered); on Windows also the folder above a missing 8.3 short name ([`short_name_cut`]);
/// without duplicates.
fn planned_all(v: impl IntoIterator<Item = PathBuf>) -> Vec<PathBuf> {
    let mut out: Vec<PathBuf> = Vec::new();
    for p in v {
        let (q, missing) = planned_tail(&p);
        let cut = if cfg!(windows) { short_name_cut(&q, missing) } else { None };
        let link = std::fs::symlink_metadata(&p).ok().filter(|m| m.file_type().is_symlink()).and_then(|_| p.parent().map(|d| planned(d).join(p.file_name().unwrap_or_default())));
        for q in [Some(q), cut, link].into_iter().flatten() {
            if !out.contains(&q) {
                out.push(q);
            }
        }
    }
    out
}

/// `p` below `base` (case-insensitive and whatever the `\\?\` spelling on Windows, as
/// [`crate::policy::within`]), or None. The prefix and root of `p` are skipped, then as many names
/// as `base` has.
fn strip_within<'a>(p: &'a Path, base: &Path) -> Option<&'a Path> {
    use std::path::Component;
    if !crate::policy::within(p, base) {
        return None;
    }
    let name = |c: &Component<'_>| !matches!(c, Component::Prefix(_) | Component::RootDir);
    let n = base.components().filter(name).count();
    let mut c = p.components();
    while c.clone().next().is_some_and(|x| !name(&x)) {
        c.next();
    }
    for _ in 0..n {
        c.next();
    }
    Some(c.as_path())
}

/// `p` canonical, or (while it does not exist) its deepest existing ancestor canonical with the
/// missing components after it.
pub fn planned(p: &Path) -> PathBuf {
    planned_tail(p).0
}

/// [`planned`], and how many of its last components do not exist (they follow the deepest
/// existing folder, made canonical, as given).
fn planned_tail(p: &Path) -> (PathBuf, usize) {
    // Windows: a `\\?\` spelling skips Win32's normalization (`..`, `.` and `/` stay literal, so a
    // relative include joined to a canonical folder named nothing on disk); when it holds one of
    // those, its plain spelling gets it ([`readable`]), and canonicalize adds the prefix back.
    let p = readable(p);
    let p = std::path::absolute(&p).unwrap_or_else(|_| p.to_path_buf());
    let mut rest = Vec::new();
    let mut cur = p.as_path();
    loop {
        if let Ok(c) = std::fs::canonicalize(cur) {
            let mut out = c;
            for r in rest.iter().rev() {
                out.push(r);
            }
            return (out, rest.len());
        }
        match (cur.parent(), cur.file_name()) {
            (Some(up), Some(name)) => {
                rest.push(name.to_os_string());
                cur = up;
            }
            _ => {
                let n = p.components().filter(|c| matches!(c, std::path::Component::Normal(_))).count();
                return (p, n);
            }
        }
    }
}

impl Private {
    /// The app home `app_home` (the connector's; without one, the desktop's default app home), git's
    /// own settings, the startup files and the home trash of this process's user
    /// ([`Places::current`]).
    pub fn new(app_home: Option<&Path>) -> Private {
        Private::for_places(app_home, &Places::current())
    }

    /// [`Private::new`] for the user `places` describes.
    pub fn for_places(app_home: Option<&Path>, places: &Places) -> Private {
        // M09 S2: under both names (and a copy under way, kept old folders), not only this one.
        let hidden = planned_all(crate::paths::related_homes(&app_home.map(Path::to_path_buf).unwrap_or_else(crate::paths::default_app_home)));
        let configs = places.config_dirs();
        // The user's home and, on Windows, git's own when it differs (S17 review): git reads its
        // global settings there and Git Bash its startup files.
        let homes = places.homes();
        let mut git = Vec::new();
        let mut starts = Vec::new();
        for home in &homes {
            git.push(home.join(".gitconfig"));
            starts.push(home.join(".gitconfig"));
        }
        for c in &configs {
            git.push(c.join("git"));
            starts.push(c.join("git").join("config"));
        }
        for f in places.system_git.iter().chain(&places.git_global) {
            starts.push(f.clone());
            git.push(f.clone());
        }
        git.extend(git_named(&starts, &homes));
        let mut startup: Vec<PathBuf> = Vec::new();
        for home in &homes {
            startup.extend(HOME_STARTUP.iter().map(|n| home.join(n)));
        }
        if let Some(z) = &places.zdotdir {
            startup.extend(ZDOTDIR_STARTUP.iter().map(|n| z.join(n)));
        }
        for c in &configs {
            startup.extend(CONFIG_STARTUP.iter().map(|n| c.join(n)));
        }
        // B3: what the startup files source, recursively (fish's config.fish too).
        let mut shells: Vec<PathBuf> = startup.iter().filter(|p| !p.ends_with(".ssh")).cloned().collect();
        shells.extend(configs.iter().map(|c| c.join("fish").join("config.fish")));
        let sourced = startup_sourced(&shells, &homes, &places.msys_roots);
        startup.extend(sourced);
        // B1 (Windows): the Startup folder and the PowerShell profile folders.
        startup.extend(places.win_startup.iter().cloned());
        let links = dotfile_links(places);
        Private {
            hidden,
            kept: planned_all(git),
            startup: planned_all(startup),
            trash: Vec::new(),
            linked: links.targets,
            links_capped: links.capped,
            app_data: planned_all(places.app_data.iter().cloned()),
            home: places.home.as_deref().map(planned),
        }
    }

    /// The home trash `trash` is never written by a client either (S14 review round 4).
    pub fn with_trash(mut self, trash: Option<&Path>) -> Private {
        for t in planned_all(trash.map(Path::to_path_buf)) {
            if !self.trash.contains(&t) {
                self.trash.push(t);
            }
        }
        self
    }

    /// Every kept path with why it is kept: git's own settings, the startup files, the trash, the
    /// dotfile link targets, AppData.
    pub fn kept_all(&self) -> impl Iterator<Item = (&PathBuf, &'static str)> {
        self.kept
            .iter()
            .map(|p| (p, GIT_SETTINGS))
            .chain(self.startup.iter().map(|p| (p, STARTUP)))
            .chain(self.trash.iter().map(|p| (p, TRASH)))
            .chain(self.linked.iter().map(|p| (p, DOTFILE_LINK)))
            .chain(self.app_data.iter().map(|p| (p, APP_DATA)))
    }

    /// Whether the folder `root` (canonical) is or lies in a dot-folder directly in the home folder
    /// (`~/.config`, `~/.local`, `~/.ssh`: its first component below the home folder starts with
    /// '.'): no write in it (S14 narrowing; deeper dot-folders of a shared folder are the
    /// denylist's).
    pub fn in_home_dot_folder(&self, root: &Path) -> bool {
        self.home.as_deref().and_then(|h| strip_within(root, h)).and_then(|rel| rel.components().next()).is_some_and(|c| c.as_os_str().to_string_lossy().starts_with('.'))
    }

    /// Why no write goes into the shared folder `root` (canonical), or None (S14 narrowing and its
    /// review): it is or lies in a dot-folder of the home folder ([`HOME_DOT_FOLDER`]), in AppData
    /// ([`APP_DATA`], Windows, B1), or it is, holds or lies in the home folder while
    /// [`dotfile_links`] stopped at its cap ([`DOTFILE_LINKS_CAPPED`], B2: fail closed).
    pub fn read_only_root(&self, root: &Path) -> Option<&'static str> {
        if self.in_home_dot_folder(root) {
            return Some(HOME_DOT_FOLDER);
        }
        if self.app_data.iter().any(|a| crate::policy::within(root, a)) {
            return Some(APP_DATA);
        }
        if self.links_capped && self.home.as_deref().is_some_and(|h| crate::policy::within(root, h) || crate::policy::within(h, root)) {
            return Some(DOTFILE_LINKS_CAPPED);
        }
        None
    }

    /// Whether `p` (canonical) is in a hidden folder: never read.
    pub fn hides(&self, p: &Path) -> bool {
        self.hidden.iter().any(|h| crate::policy::within(p, h))
    }

    /// Why `p` (canonical) is never written, or None: it lies in a hidden or kept folder.
    pub fn keeps(&self, p: &Path) -> Option<&'static str> {
        if self.hides(p) {
            return Some(APP_HOME);
        }
        self.kept_all().find(|(k, _)| crate::policy::within(p, k)).map(|(_, why)| why)
    }

    /// Why the entry at `p` (canonical) is never moved or deleted (or, when `hidden_only`,
    /// duplicated), or None: it holds a hidden (or kept) folder, or is one.
    pub fn held_by(&self, p: &Path, hidden_only: bool) -> Option<&'static str> {
        if self.hidden.iter().any(|h| crate::policy::within(h, p)) {
            return Some(APP_HOME);
        }
        if hidden_only {
            return None;
        }
        self.kept_all().find(|(k, _)| crate::policy::within(k, p)).map(|(_, why)| why)
    }

    /// Why the folder `root` (canonical) is not offered for Git (S14 review round 4): it lies in
    /// the app home or holds it. git's stage and staged diff read any file of the work tree, so a
    /// repository holding the app home would show its keys and consent.
    pub fn git_refuses(&self, root: &Path) -> Option<&'static str> {
        (self.hides(root) || self.held_by(root, true).is_some()).then_some(GIT_APP_HOME)
    }
}

/// The refusal for Git in a shared folder that holds the app's own folder (S14 review round 4).
pub const GIT_APP_HOME: &str = "this shared folder holds this app's own folder (its local consent, keys and settings): Git is not offered for it";

/// Whether a folder above the root is a git directory (the root lies inside one): every write
/// in that root is refused. Path-based: nothing above a root is written from the Hub.
fn above_root_in_git_dir(root: &Path) -> bool {
    root.ancestors().skip(1).any(|a| GIT_DIR_MARKERS.iter().any(|m| std::fs::symlink_metadata(a.join(m)).is_ok()))
}

/// The policy's shared and start folders, canonical (what a rename, move or trash never takes).
fn protected_folders(policy: &LocalPolicy) -> Vec<PathBuf> {
    policy.roots.iter().map(|r| r.path.as_str()).chain(policy.start_roots.iter().map(String::as_str)).filter_map(|p| std::fs::canonicalize(p).ok()).collect()
}

/// The canonical folder of root `id` (`policy.roots`): it must still be a folder.
pub fn root_path(policy: &LocalPolicy, id: &str) -> R<PathBuf> {
    let r = policy.roots.iter().find(|r| r.id == id).ok_or_else(|| Fail::new(ErrorCode::NotFound, NO_ROOT))?;
    let c = std::fs::canonicalize(&r.path).map_err(|_| Fail::new(ErrorCode::NotFound, "this shared folder is missing on this machine"))?;
    if !c.is_dir() {
        return Err(Fail::new(ErrorCode::NotFound, "this shared folder is missing on this machine"));
    }
    Ok(c)
}

/// The components of a relative path (`/` and `\` separate on every OS; empty and `.` dropped).
/// The gate has refused `..`, absolute paths, streams and device names already.
pub fn components(rel: &str) -> Vec<&str> {
    rel.split(['/', '\\']).filter(|c| !c.is_empty() && *c != ".").collect()
}

/// [`rea_protocol::paths::check_path`] of a client's relative path, as a refusal.
pub fn lexical(rel: &str) -> R<()> {
    rea_protocol::paths::check_path(rel, false).map_err(|e| refused(&e))
}

/// The path as replies name it.
pub fn joined(comps: &[&str]) -> String {
    comps.join("/")
}

/// What `files.list` and `files.stat` say about an entry.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Entry {
    pub name: String,
    /// `folder`, `file`, `link` or `other` (a pipe, socket or device).
    pub kind: &'static str,
    pub size: u64,
    pub mtime_ms: u64,
}

impl Entry {
    fn json(&self) -> Value {
        json!({"name": self.name, "kind": self.kind, "size": self.size, "mtime_ms": self.mtime_ms})
    }
}

/// A file read for a preview or a download chunk.
#[derive(Debug)]
pub struct Read {
    pub bytes: Vec<u8>,
    pub size: u64,
    pub mtime_ms: u64,
}

/// The name of the `n`th copy of `name` (`a copy.txt`, `a copy 2.txt`; folders keep their whole
/// name, as the desktop's Files does).
pub fn copy_name(name: &str, n: u32, folder: bool) -> String {
    let (base, ext) = match name.rfind('.') {
        Some(i) if i > 0 && !folder => (&name[..i], &name[i..]),
        _ => (name, ""),
    };
    let suffix = if n <= 1 { " copy".to_owned() } else { format!(" copy {n}") };
    format!("{base}{suffix}{ext}")
}

/// The hidden name a copy of `name` is built under (S14 review round 3): `.<name>.rea-dup-<id>`, or
/// `.rea-dup-<id>` when that would be too long. No client can name it
/// ([`rea_protocol::paths::is_dup_temp_name`]), so nothing is written into a copy while it is built;
/// it is renamed to its copy name only once complete.
pub fn dup_temp_name(name: &str) -> String {
    let id = crate::paths::random_hex(8);
    if name.len() + id.len() + 10 <= 255 { format!(".{name}{}{id}", rea_protocol::paths::DUP_TEMP_MARK) } else { format!("{}{id}", rea_protocol::paths::DUP_TEMP_MARK) }
}

/// The JSON of a text preview that fits the reply budget: the text is cut at a character
/// boundary until it does (`truncated`).
pub fn preview_reply(path: &str, r: &Read) -> Value {
    let max = limits::PREVIEW_MAX;
    let binary = r.bytes.iter().take(BINARY_SNIFF).any(|b| *b == 0);
    let mut truncated = r.size > r.bytes.len() as u64 || r.bytes.len() > max;
    if binary {
        return json!({"path": path, "size": r.size, "mtime_ms": r.mtime_ms, "binary": true, "truncated": truncated, "text": null});
    }
    let bytes = &r.bytes[..r.bytes.len().min(max)];
    let mut text = String::from_utf8_lossy(bytes).into_owned();
    loop {
        let v = json!({"path": path, "size": r.size, "mtime_ms": r.mtime_ms, "binary": false, "truncated": truncated, "text": text});
        if serde_json::to_string(&v).map(|s| s.len()).unwrap_or(usize::MAX) <= REPLY_BUDGET || text.is_empty() {
            return v;
        }
        let mut cut = text.len() * 3 / 4;
        while !text.is_char_boundary(cut) {
            cut -= 1;
        }
        text.truncate(cut);
        truncated = true;
    }
}

/// The JSON of a listing: folders first, then by name (case-insensitive), within [`LIST_MAX`]
/// entries and the reply budget.
pub fn list_reply(path: &str, mut entries: Vec<Entry>, mut truncated: bool, skipped: u64) -> Value {
    entries.sort_by(|a, b| (a.kind != "folder", a.name.to_lowercase(), &a.name).cmp(&(b.kind != "folder", b.name.to_lowercase(), &b.name)));
    let mut out = Vec::new();
    let mut size = 256 + path.len() * 6;
    for e in entries {
        let v = e.json();
        let n = serde_json::to_string(&v).map(|s| s.len()).unwrap_or(usize::MAX) + 1;
        if out.len() >= LIST_MAX || size + n > REPLY_BUDGET {
            truncated = true;
            break;
        }
        size += n;
        out.push(v);
    }
    json!({"path": path, "entries": out, "truncated": truncated, "skipped": skipped})
}

// ---- transfers (uploads) ------------------------------------------------------------------------

/// One upload under way: a hidden temporary file beside its target, linked in by
/// `write_finish` only if the target name is still free.
struct Transfer {
    /// The root's id, and its canonical folder when the upload began.
    root: String,
    root_path: PathBuf,
    /// The folder of the target, as components under the root.
    parents: Vec<String>,
    path: String,
    client_id: String,
    upload: sys::Upload,
    written: u64,
    last: Instant,
    /// [`Transfers::clear`]'s count when it began: one cleared meanwhile is never put back.
    generation: u64,
}

const NO_UPLOAD: &str = "no such upload (it ended or expired)";
/// Its shared folder is no longer shared, moved, or the upload's folder left it (S14 review).
const UPLOAD_GONE: &str = "no such upload (its shared folder is no longer shared here, or its folder moved); it was dropped";

struct Inner {
    map: HashMap<String, Transfer>,
    generation: u64,
}

/// The uploads of this connector (they outlive a session: a link that drops and comes back can
/// finish one, while its shared folder is still shared). An upload is dropped, with its
/// temporary file, after [`TRANSFER_IDLE`], when Files is turned off, the roots change or remote
/// access goes off (online or offline: [`Transfers::policy_changed`]), when the connector stops
/// ([`Transfers::clear`], and `Drop`), and at the next start after a crash (the journal,
/// [`Transfers::open`]).
pub struct Transfers {
    inner: Mutex<Inner>,
    /// `uploads.json`: the temporary files under way (None in tests without one).
    journal: Option<PathBuf>,
}

impl Default for Transfers {
    fn default() -> Transfers {
        Transfers { inner: Mutex::new(Inner { map: HashMap::new(), generation: 0 }), journal: None }
    }
}

/// The temporary-file names uploads use (`.<name>.rea-upload-tr_<hex>` or `.rea-upload-tr_<hex>`):
/// the only files the start-up sweep ever removes. Clients can never write such a name
/// ([`rea_protocol::paths::is_upload_temp_name`]).
pub fn is_upload_temp(name: &str) -> bool {
    name.starts_with('.') && name.split(".rea-upload-tr_").nth(1).is_some_and(|h| !h.is_empty() && h.bytes().all(|b| b.is_ascii_hexdigit()))
}

/// One temporary file under way, as the journal records it: its path and its device and inode
/// (S14 review round 2: the sweep removes only that very file, never another one put under its
/// name).
#[derive(serde::Serialize, serde::Deserialize, Debug, Clone, PartialEq, Eq)]
pub struct JournalEntry {
    pub path: String,
    pub dev: u64,
    pub ino: u64,
}

impl Transfers {
    pub fn new() -> Transfers {
        Transfers::default()
    }

    /// The uploads of a daemon, with its journal: temporary files an earlier run left behind
    /// (it crashed or was killed) are removed first.
    pub fn open(journal: PathBuf) -> Transfers {
        // An older journal (paths only) is ignored: nothing is removed without its identity.
        let left: Vec<JournalEntry> = crate::paths::read_json(&journal, 64 * 1024).ok().flatten().unwrap_or_default();
        for e in left {
            let p = PathBuf::from(&e.path);
            if p.file_name().and_then(|n| n.to_str()).is_some_and(is_upload_temp) {
                sys::remove_left_temp(&p, (e.dev, e.ino));
            }
        }
        let t = Transfers { inner: Mutex::new(Inner { map: HashMap::new(), generation: 0 }), journal: Some(journal) };
        t.save(&t.lock());
        t
    }

    fn lock(&self) -> std::sync::MutexGuard<'_, Inner> {
        self.inner.lock().unwrap_or_else(|p| p.into_inner())
    }

    /// Writes the journal: the temporary files of the uploads under way.
    fn save(&self, inner: &Inner) {
        if let Some(j) = &self.journal {
            let list: Vec<JournalEntry> = inner
                .map
                .values()
                .filter_map(|t| {
                    let (dev, ino) = t.upload.identity()?;
                    Some(JournalEntry { path: t.upload.temp_path()?.to_string_lossy().into_owned(), dev, ino })
                })
                .collect();
            if let Err(e) = crate::paths::write_json(j, &list) {
                crate::warn!("uploads journal: {e:#}");
            }
        }
    }

    /// Removes uploads idle for too long (their temporary files too).
    pub fn prune(&self) {
        let mut m = self.lock();
        let stale: Vec<String> = m.map.iter().filter(|(_, t)| t.last.elapsed() > TRANSFER_IDLE).map(|(k, _)| k.clone()).collect();
        if stale.is_empty() {
            return;
        }
        for k in stale {
            if let Some(t) = m.map.remove(&k) {
                t.upload.abort();
            }
        }
        self.save(&m);
    }

    /// Uploads under way (tests).
    pub fn len(&self) -> usize {
        self.lock().map.len()
    }

    pub fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Drops every upload (their temporary files too), including one a chunk holds right now
    /// (it is never put back): the files capability or remote access was turned off, the roots
    /// changed, the connector stops.
    pub fn clear(&self) {
        let all: Vec<Transfer> = {
            let mut m = self.lock();
            m.generation += 1;
            let all = m.map.drain().map(|(_, t)| t).collect();
            self.save(&m);
            all
        };
        for t in all {
            t.upload.abort();
        }
    }

    /// A policy replaced `old` (online, offline or re-read from policy.json): uploads end when
    /// remote access or Files went off or the roots changed.
    pub fn policy_changed(&self, old: &LocalPolicy, new: &LocalPolicy) {
        if !new.remote_access || !new.capabilities.files || new.roots != old.roots {
            self.clear();
        }
    }

    fn take(&self, p: &FilesParams, client_id: &str) -> R<(String, Transfer)> {
        let id = p.transfer.clone().ok_or_else(|| invalid("transfer is required"))?;
        let mut m = self.lock();
        let t = m.map.get(&id).ok_or_else(|| Fail::new(ErrorCode::NotFound, NO_UPLOAD))?;
        if t.root != p.root || t.path != joined(&components(&p.path)) || t.client_id != client_id {
            return Err(Fail::new(ErrorCode::NotFound, NO_UPLOAD));
        }
        let t = m.map.remove(&id).expect("checked");
        Ok((id, t))
    }

    /// Puts an upload back after a chunk; one cleared meanwhile ends here (its temporary file
    /// removed) and the chunk is answered `not_found`.
    fn put(&self, id: String, t: Transfer) -> R<()> {
        let mut m = self.lock();
        if t.generation != m.generation {
            drop(m);
            t.upload.abort();
            return Err(Fail::new(ErrorCode::NotFound, UPLOAD_GONE));
        }
        m.map.insert(id, t);
        Ok(())
    }

    /// A new upload (the journal names its temporary file).
    fn begin(&self, id: String, mut t: Transfer) {
        let mut m = self.lock();
        t.generation = m.generation;
        m.map.insert(id, t);
        self.save(&m);
    }

    /// An upload that ended (finished or aborted): the journal forgets it.
    fn ended(&self) {
        let m = self.lock();
        self.save(&m);
    }
}

impl Drop for Transfers {
    fn drop(&mut self) {
        self.clear();
    }
}

/// An upload's shared folder must still be shared, at the same place, and its folder still in
/// it (the live policy, S14 review): else the upload is dropped and answered `not_found`.
fn still_shared(policy: &LocalPolicy, t: &Transfer) -> R<()> {
    let gone = || Fail::new(ErrorCode::NotFound, UPLOAD_GONE);
    let now = root_path(policy, &t.root).map_err(|_| gone())?;
    if now != t.root_path {
        return Err(gone());
    }
    let root = sys::Root::open(&now).map_err(|_| gone())?;
    let parents: Vec<&str> = t.parents.iter().map(String::as_str).collect();
    if !t.upload.in_folder(&root, &parents) {
        return Err(gone());
    }
    Ok(())
}

/// The home trash: `$XDG_DATA_HOME/Trash` (when absolute), else `~/.local/share/Trash` (Linux).
pub fn home_trash() -> Option<PathBuf> {
    std::env::var_os("XDG_DATA_HOME").filter(|v| !v.is_empty() && std::path::Path::new(v).is_absolute()).map(PathBuf::from).or_else(|| std::env::home_dir().map(|h| h.join(".local/share"))).map(|d| d.join("Trash"))
}

/// Runs one files op (blocking: called from `spawn_blocking`). `app_home`: the connector's app
/// home ([`Private`]: never read or written).
pub fn run(op: &str, p: &FilesParams, policy: &LocalPolicy, transfers: &Transfers, client_id: &str, app_home: &Path) -> R<Value> {
    run_with(op, p, policy, transfers, client_id, None, Some(app_home))
}

/// [`run`] with the home trash named (tests keep their trash in their own folder); `None` is
/// [`home_trash`]. Without `app_home`, the desktop's default app home is the one never read or
/// written ([`Private::new`]).
pub fn run_with(op: &str, p: &FilesParams, policy: &LocalPolicy, transfers: &Transfers, client_id: &str, home_trash: Option<&Path>, app_home: Option<&Path>) -> R<Value> {
    run_guarded(op, p, policy, transfers, client_id, home_trash, &Private::new(app_home))
}

/// [`run_with`] with the private folders given (tests stand in their own `.gitconfig` and
/// `.config/git` for the person's).
pub fn run_guarded(op: &str, p: &FilesParams, policy: &LocalPolicy, transfers: &Transfers, client_id: &str, home_trash: Option<&Path>, private: &Private) -> R<Value> {
    // The gate's lexical rules once more: nothing reaches the file system with `..`, an absolute
    // path, a stream or a device name, whoever calls this. A write never names git's own folder
    // (`.git`, any case, any spelling a supported file system takes for it): git trusts what it
    // holds, so a planted config or gitdir file would run programs or reach another repository
    // at the next git op (TM-19, S14 review).
    lexical(&p.path)?;
    if let Some(to) = &p.to {
        lexical(to)?;
    }
    if rea_protocol::wire_connector::FILES_WRITE_OPS.contains(&op) {
        // S14 narrowing: the denylist first (its own code, `protected_path`).
        for x in std::iter::once(&p.path).chain(p.to.iter()) {
            rea_protocol::paths::check_protected_path(x).map_err(|e| protected(&e))?;
        }
        for x in std::iter::once(&p.path).chain(p.to.iter()) {
            rea_protocol::paths::check_write_path(x).map_err(|e| refused(&e))?;
            // A trash folder at a file system's top, by name (S14 review round 4).
            if components(x).iter().any(|c| is_trash_name(c)) {
                return Err(refused(TRASH));
            }
        }
    }
    // The home trash this op would use is never written by a client either (round 4).
    let with_trash;
    let private = if rea_protocol::wire_connector::FILES_WRITE_OPS.contains(&op) {
        with_trash = private.clone().with_trash(home_trash.map(Path::to_path_buf).or_else(self::home_trash).as_deref());
        &with_trash
    } else {
        private
    };
    transfers.prune();
    // A step of an upload under way: its shared folder must still be shared (the live policy).
    match op {
        "write_chunk" => return chunk(p, policy, transfers, client_id),
        "write_finish" => return finish(p, policy, transfers, client_id),
        "write_abort" => {
            let (_, t) = transfers.take(p, client_id)?;
            let shared = still_shared(policy, &t);
            let path = t.path.clone();
            t.upload.abort();
            transfers.ended();
            shared?;
            return Ok(json!({"path": path, "aborted": true}));
        }
        _ => {}
    }
    let root_dir = root_path(policy, &p.root)?;
    let write = rea_protocol::wire_connector::FILES_WRITE_OPS.contains(&op);
    if write && above_root_in_git_dir(&root_dir) {
        return Err(refused(IN_GIT_DIR));
    }
    // The app's own folder, whatever the policy shares (S14 review round 3).
    if private.hides(&root_dir) {
        return Err(refused(APP_HOME));
    }
    // S14 narrowing: a shared folder inside a dot-folder of the home folder is read-only; so is
    // one in AppData (Windows), and one under the home folder while the dotfile links could not
    // all be looked at (review B1, B2).
    if write && let Some(why) = private.read_only_root(&root_dir) {
        return Err(protected(why));
    }
    let root = sys::Root::open(&root_dir)?.with_private(private);
    let comps = components(&p.path);
    let path = joined(&comps);
    let to = |p: &FilesParams| -> R<Vec<String>> {
        let to = p.to.as_deref().ok_or_else(|| invalid("to is required"))?;
        let c: Vec<String> = components(to).into_iter().map(str::to_owned).collect();
        if c.is_empty() {
            return Err(refused("the shared folder itself"));
        }
        Ok(c)
    };
    let entry_op = |what: &str| -> R<()> { if comps.is_empty() { Err(refused(&format!("{what} the shared folder itself"))) } else { Ok(()) } };
    match op {
        "list" => {
            let (entries, truncated, skipped) = root.list(&comps)?;
            Ok(list_reply(&path, entries, truncated, skipped))
        }
        "stat" => {
            let e = root.stat(&comps)?;
            Ok(json!({"path": path, "kind": e.kind, "size": e.size, "mtime_ms": e.mtime_ms}))
        }
        "preview" => {
            entry_op("previewing")?;
            let r = root.read(&comps, 0, limits::PREVIEW_MAX)?;
            Ok(preview_reply(&path, &r))
        }
        "read_chunk" => {
            entry_op("downloading")?;
            let offset = p.offset.unwrap_or(0);
            let r = root.read(&comps, offset, limits::TRANSFER_CHUNK)?;
            if r.size > limits::DOWNLOAD_MAX as u64 {
                return Err(Fail::new(ErrorCode::TooLarge, "downloads are 100 MiB or less"));
            }
            if offset > r.size {
                return Err(invalid("offset is past the end of the file"));
            }
            let eof = offset + r.bytes.len() as u64 >= r.size;
            Ok(json!({"path": path, "size": r.size, "mtime_ms": r.mtime_ms, "offset": offset, "data": ids::b64u_encode(&r.bytes), "eof": eof}))
        }
        "mkdir" => {
            entry_op("making")?;
            root.mkdir(&comps)?;
            Ok(json!({"path": path}))
        }
        "create" => {
            entry_op("making")?;
            root.create(&comps)?;
            Ok(json!({"path": path}))
        }
        "rename" | "move" => {
            entry_op("moving")?;
            let to = to(p)?;
            let to: Vec<&str> = to.iter().map(String::as_str).collect();
            if op == "rename" && to[..to.len() - 1] != comps[..comps.len() - 1] {
                return Err(invalid("rename keeps the folder; use move"));
            }
            if to.starts_with(&comps) {
                return Err(invalid("a folder cannot move into itself"));
            }
            root.rename(&comps, &to, &sys::Protected::new(&protected_folders(policy), private))?;
            Ok(json!({"path": joined(&to), "from": path}))
        }
        "duplicate" => {
            entry_op("duplicating")?;
            let name = root.duplicate(&comps)?;
            let mut c = comps.clone();
            *c.last_mut().expect("not empty") = &name;
            Ok(json!({"path": joined(&c), "from": path}))
        }
        "trash" => {
            entry_op("deleting")?;
            root.trash(&comps, home_trash, &sys::Protected::new(&protected_folders(policy), private))?;
            Ok(json!({"path": path, "trashed": true}))
        }
        "write_begin" => {
            entry_op("uploading over")?;
            if transfers.len() >= TRANSFERS_MAX {
                return Err(Fail::new(ErrorCode::Busy, "too many uploads at once"));
            }
            let id = format!("tr_{}", crate::paths::random_hex(16));
            let upload = root.upload(&comps, &id)?;
            let parents = comps[..comps.len() - 1].iter().map(|c| (*c).to_owned()).collect();
            let t = Transfer { root: p.root.clone(), root_path: root_dir.clone(), parents, path: path.clone(), client_id: client_id.to_owned(), upload, written: 0, last: Instant::now(), generation: 0 };
            transfers.begin(id.clone(), t);
            Ok(json!({"path": path, "transfer": id, "max": limits::UPLOAD_MAX, "chunk": limits::TRANSFER_CHUNK}))
        }
        other => Err(invalid(format!("unknown files op {other:?}"))),
    }
}

fn chunk(p: &FilesParams, policy: &LocalPolicy, transfers: &Transfers, client_id: &str) -> R<Value> {
    let (id, mut t) = transfers.take(p, client_id)?;
    // Dropped (with its temporary file) for good: it never comes back.
    let drop_it = |t: Transfer, e: Fail| -> R<Value> {
        t.upload.abort();
        transfers.ended();
        Err(e)
    };
    if let Err(e) = still_shared(policy, &t) {
        return drop_it(t, e);
    }
    let data = p.data.as_deref().and_then(ids::b64u_decode).ok_or_else(|| invalid("data is base64url without padding"));
    let data = match data {
        Ok(d) => d,
        Err(e) => {
            transfers.put(id, t)?;
            return Err(e);
        }
    };
    if p.offset != Some(t.written) {
        let w = t.written;
        transfers.put(id, t)?;
        return Err(invalid(format!("the next chunk starts at {w}")));
    }
    if data.len() > limits::TRANSFER_CHUNK {
        transfers.put(id, t)?;
        return Err(Fail::new(ErrorCode::TooLarge, "a chunk is 256 KiB or less"));
    }
    if t.written + data.len() as u64 > limits::UPLOAD_MAX as u64 {
        return drop_it(t, Fail::new(ErrorCode::TooLarge, "uploads are 25 MiB or less; the upload was dropped"));
    }
    if let Err(e) = t.upload.write(&data) {
        return drop_it(t, e);
    }
    t.written += data.len() as u64;
    t.last = Instant::now();
    let written = t.written;
    let path = t.path.clone();
    transfers.put(id.clone(), t)?;
    Ok(json!({"path": path, "transfer": id, "written": written}))
}

fn finish(p: &FilesParams, policy: &LocalPolicy, transfers: &Transfers, client_id: &str) -> R<Value> {
    let (_, t) = transfers.take(p, client_id)?;
    let (size, path) = (t.written, t.path.clone());
    let r = match still_shared(policy, &t) {
        Ok(()) => t.upload.finish(),
        Err(e) => {
            t.upload.abort();
            Err(e)
        }
    };
    transfers.ended();
    r?;
    Ok(json!({"path": path, "size": size}))
}

/// Percent-encodes a path for a `.trashinfo` file (RFC 2396: unreserved characters and `/` kept).
pub fn trash_url(path: &[u8]) -> String {
    let mut s = String::with_capacity(path.len());
    for &b in path {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~' | b'/') {
            s.push(b as char);
        } else {
            s.push_str(&format!("%{b:02X}"));
        }
    }
    s
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn copy_names_follow_the_desktop() {
        assert_eq!(copy_name("a.txt", 1, false), "a copy.txt");
        assert_eq!(copy_name("a.txt", 2, false), "a copy 2.txt");
        assert_eq!(copy_name("archive.tar.gz", 1, false), "archive.tar copy.gz");
        assert_eq!(copy_name(".bashrc", 1, false), ".bashrc copy");
        assert_eq!(copy_name("src.d", 3, true), "src.d copy 3");
        assert_eq!(copy_name("naïve.é", 1, false), "naïve copy.é");
    }

    #[test]
    fn components_drop_empty_and_dot() {
        assert_eq!(components(""), Vec::<&str>::new());
        assert_eq!(components("./a//b/./c"), vec!["a", "b", "c"]);
        assert_eq!(components("a\\b"), vec!["a", "b"]);
    }

    #[test]
    fn previews_fit_the_message_limit() {
        // Control characters take 6 bytes each in JSON: 1 MiB of them would not fit.
        let r = Read { bytes: vec![1u8; limits::PREVIEW_MAX], size: limits::PREVIEW_MAX as u64 + 10, mtime_ms: 1 };
        let v = preview_reply("a", &r);
        assert!(serde_json::to_string(&v).unwrap().len() <= REPLY_BUDGET);
        assert_eq!(v["truncated"], true);
        assert_eq!(v["binary"], false);
        let r = Read { bytes: b"hello\0".to_vec(), size: 6, mtime_ms: 1 };
        assert_eq!(preview_reply("a", &r)["binary"], true);
        let r = Read { bytes: "héllo".as_bytes().to_vec(), size: 6, mtime_ms: 1 };
        let v = preview_reply("a", &r);
        assert_eq!((v["text"].as_str(), v["truncated"].as_bool()), (Some("héllo"), Some(false)));
    }

    #[test]
    fn listings_put_folders_first_and_fit() {
        let e = |n: &str, k: &'static str| Entry { name: n.into(), kind: k, size: 1, mtime_ms: 1 };
        let v = list_reply("", vec![e("b", "file"), e("Z", "folder"), e("a", "file"), e("c", "folder")], false, 0);
        let names: Vec<&str> = v["entries"].as_array().unwrap().iter().map(|x| x["name"].as_str().unwrap()).collect();
        assert_eq!(names, vec!["c", "Z", "a", "b"]);
        let many: Vec<Entry> = (0..LIST_MAX + 5).map(|i| e(&format!("{i:06}{}", "x".repeat(200)), "file")).collect();
        let v = list_reply("", many, false, 0);
        assert_eq!(v["truncated"], true);
        assert!(serde_json::to_string(&v).unwrap().len() <= REPLY_BUDGET + 1024);
    }

    /// S14 review: an upload a chunk held while the uploads were cleared (Files turned off, the
    /// roots changed) is never put back: its temporary file is removed and the chunk is
    /// `not_found`.
    #[cfg(target_os = "linux")]
    #[test]
    fn a_cleared_upload_is_never_put_back() {
        let base = std::env::temp_dir().join(format!("rea-gen-{}", crate::paths::random_hex(4)));
        std::fs::create_dir_all(&base).unwrap();
        let base = std::fs::canonicalize(&base).unwrap();
        let mut policy = LocalPolicy::default();
        policy.capabilities.files = true;
        policy.roots = vec![rea_protocol::wire_connector::Root { id: "r1".into(), label: "R".into(), path: base.to_string_lossy().into_owned() }];
        let transfers = Transfers::new();
        let mut p = FilesParams { root: "r1".into(), path: "a.bin".into(), to: None, transfer: None, offset: None, data: None };
        // The home trash: its own folder (S14 review round 4: a client never writes in it).
        // The private folders as a stand-in: the temporary folder may lie in a dot-folder of the
        // person's home (a `TMPDIR` under `~/.tmp`), which the S14 narrowing makes read-only.
        let v = run_guarded("write_begin", &p, &policy, &transfers, "cl_x", Some(&base.join(".trash")), &Private::default()).unwrap();
        p.transfer = v["transfer"].as_str().map(str::to_owned);
        let temps = || std::fs::read_dir(&base).unwrap().flatten().filter(|e| e.file_name().to_string_lossy().contains(".rea-upload-")).count();
        assert_eq!(temps(), 1);
        // As a chunk does: taken out of the map, then the uploads are cleared meanwhile.
        let (id, t) = transfers.take(&p, "cl_x").unwrap();
        transfers.clear();
        let e = transfers.put(id, t).unwrap_err();
        assert_eq!(e.code, ErrorCode::NotFound);
        assert_eq!((temps(), transfers.len()), (0, 0), "dropped with its temporary file");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// S14 narrowing review B3: `source` and `.` with a literal target (`~/`, `$HOME/`, `${HOME}/`,
    /// absolute; quoted or not; after `&&`, `;`, `then`) are found; comments, relative paths,
    /// other variables and other commands are not.
    #[test]
    fn sourced_targets_take_literal_paths_only() {
        let h = Path::new("/home/u");
        let homes = [h.to_path_buf()];
        let text = "# . ~/commented\n[ -f ~/a.sh ] && . ~/a.sh\nif true; then source \"$HOME/b c.sh\"; fi\nsource ${HOME}/d.sh # note\n. /etc/e.sh\n. ./rel.sh\nsource $ZDOTDIR/z.sh\necho . ~/x\nfoo; . '/q/f.sh'\n  . ~/a.sh\n";
        // Windows (S17's first Windows run and its review): POSIX absolute paths as Git Bash reads
        // them, `/etc/e.sh` in its install folder (one of `roots`), then on the current drive.
        let git = PathBuf::from(r"C:\Program Files\Git");
        let t = sourced_targets(text, &homes, std::slice::from_ref(&git));
        let expected: Vec<PathBuf> = if cfg!(windows) {
            vec![h.join("a.sh"), h.join("b c.sh"), h.join("d.sh"), PathBuf::from(r"C:\Program Files\Git\etc\e.sh"), PathBuf::from(r"\etc\e.sh"), PathBuf::from(r"Q:\f.sh")]
        } else {
            vec![h.join("a.sh"), h.join("b c.sh"), h.join("d.sh"), PathBuf::from("/etc/e.sh"), PathBuf::from("/q/f.sh")]
        };
        assert_eq!(t, expected);
        assert_eq!(sourced_targets(". ~/a.sh\n", &[], &[]), Vec::<PathBuf>::new(), "no home: ~ is left out");
        // Two homes (Windows: the user's and git's own, S17 review): `~` from each, fail closed.
        let g = Path::new("/home/g");
        assert_eq!(sourced_targets(". ~/a.sh\n. $HOME/b.sh\n", &[h.to_path_buf(), g.to_path_buf()], &[]), vec![h.join("a.sh"), g.join("a.sh"), h.join("b.sh"), g.join("b.sh")]);
        // A Windows absolute path is followed on Windows (Git Bash takes it); on Linux it is a
        // relative path and left out, as before. A `$` anywhere leaves a target out.
        let w = sourced_targets(". C:/tools/env.sh\nsource /x/$V.sh\n", &homes, &[]);
        assert_eq!(w, if cfg!(windows) { vec![PathBuf::from("C:/tools/env.sh")] } else { Vec::new() });
    }

    /// S17's first Windows run (item 2) and its review: a POSIX absolute target as Git Bash (MSYS2)
    /// and Cygwin read it on Windows: drive letters, `/cygdrive`, UNC shares; any other path in each
    /// folder `/` means to that shell, then on the current drive's root (fail closed).
    #[test]
    fn msys_paths_map_drives_cygdrive_unc_and_the_install_folder() {
        for (posix, win) in [("/c/Users/u/env.sh", r"C:\Users\u\env.sh"), ("/q/f.sh", r"Q:\f.sh"), ("/D", r"D:\"), ("/cygdrive/e/x/y.sh", r"E:\x\y.sh"), ("//srv/share/z.sh", r"\\srv\share\z.sh")] {
            assert_eq!(msys_paths(posix, &[r"C:\Program Files\Git"]), vec![win.to_owned()], "{posix}");
        }
        for (posix, rooted, bare) in [("/etc/e.sh", r"etc\e.sh", r"\etc\e.sh"), ("/cd/x.sh", r"cd\x.sh", r"\cd\x.sh"), ("/usr/share/x", r"usr\share\x", r"\usr\share\x"), ("/", "", r"\")] {
            assert_eq!(msys_paths(posix, &[]), vec![bare.to_owned()], "{posix}");
            let scoop = r"C:\Users\u\scoop\apps\git\current\";
            assert_eq!(msys_paths(posix, &[scoop, "C:/cygwin64"]), vec![format!(r"C:\Users\u\scoop\apps\git\current\{rooted}"), format!(r"C:/cygwin64\{rooted}"), bare.to_owned()], "{posix}");
        }
        // `git --exec-path` gives the install folder.
        for (exec, root, prefix) in [
            ("C:/Program Files/Git/mingw64/libexec/git-core\n", r"C:\Program Files\Git", r"C:\Program Files\Git\mingw64"),
            (r"C:\Users\u\scoop\apps\git\2.47.1\MINGW64\libexec\git-core\", r"C:\Users\u\scoop\apps\git\2.47.1", r"C:\Users\u\scoop\apps\git\2.47.1\MINGW64"),
            ("D:/PortableGit/clangarm64/libexec/git-core", r"D:\PortableGit", r"D:\PortableGit\clangarm64"),
            ("C:/msys64/usr/libexec/git-core", r"C:\msys64", r"C:\msys64\usr"),
            ("C:/mingw64/libexec/git-core", r"C:\", r"C:\mingw64"),
            ("//srv/tools/git/mingw64/libexec/git-core", r"\\srv\tools\git", r"\\srv\tools\git\mingw64"),
        ] {
            assert_eq!(msys_root(exec), Some((root.to_owned(), prefix.to_owned())), "{exec}");
        }
        for exec in ["/usr/libexec/git-core", "/usr/lib/git-core", "C:/Program Files/Git/libexec/git-core", "C:/tools/git-core", "mingw64/libexec/git-core", ""] {
            assert_eq!(msys_root(exec), None, "{exec}");
        }
    }

    /// S17 review: git for Windows' home folder as its `compat/mingw.c` finds it: `%HOME%`, else
    /// `%HOMEDRIVE%%HOMEPATH%` when that is a folder, else `%USERPROFILE%`; absolute ones only.
    #[test]
    fn git_finds_its_home_as_git_for_windows_does() {
        let env = |pairs: &'static [(&'static str, &'static str)]| move |k: &str| pairs.iter().find(|(n, _)| *n == k).map(|(_, v)| std::ffi::OsString::from(*v));
        let yes = |_: &Path| true;
        let no = |_: &Path| false;
        let all: &[(&str, &str)] = &[("HOME", r"D:\msys\home\u"), ("HOMEDRIVE", "H:"), ("HOMEPATH", r"\"), ("USERPROFILE", r"C:\Users\u")];
        assert_eq!(git_home_from(&env(all), &yes), Some(PathBuf::from(r"D:\msys\home\u")), "HOME first");
        let share: &[(&str, &str)] = &[("HOMEDRIVE", "H:"), ("HOMEPATH", r"\u"), ("USERPROFILE", r"C:\Users\u")];
        assert_eq!(git_home_from(&env(share), &yes), Some(PathBuf::from(r"H:\u")), "the home share when it is a folder");
        assert_eq!(git_home_from(&env(share), &no), Some(PathBuf::from(r"C:\Users\u")), "a disconnected share: USERPROFILE");
        let half: &[(&str, &str)] = &[("HOMEDRIVE", "H:"), ("HOME", ""), ("USERPROFILE", r"C:\Users\u")];
        assert_eq!(git_home_from(&env(half), &yes), Some(PathBuf::from(r"C:\Users\u")), "HOMEDRIVE without HOMEPATH, HOME empty");
        let unc: &[(&str, &str)] = &[("HOME", "//srv/homes/u")];
        assert_eq!(git_home_from(&env(unc), &yes), Some(PathBuf::from("//srv/homes/u")));
        let relative: &[(&str, &str)] = &[("HOME", "/c/Users/u"), ("USERPROFILE", r"C:\Users\u")];
        assert_eq!(git_home_from(&env(relative), &yes), None, "a HOME without a drive is relative to each git's own drive");
        assert_eq!(git_home_from(&env(&[]), &yes), None);
    }

    /// S17 review: when git cannot answer (not on PATH: a Windows git bundled with another
    /// program), the settings that name paths are still found, by a conservative reading of the
    /// file, so the hooks folder is kept (fail closed).
    #[test]
    fn git_settings_are_read_even_without_git() {
        let base = std::env::temp_dir().join(format!("rea-nogit-{}", crate::paths::random_hex(4)));
        std::fs::create_dir_all(&base).unwrap();
        let file = base.join(".gitconfig");
        std::fs::write(&file, "[user]\n\tname = x\n[core]\n\thooksPath = D:/hooks # the team's\n").unwrap();
        let missing = base.join("no-such-git");
        assert_eq!(git_config_paths_with(missing.as_os_str(), &file), vec![("core.hookspath".to_owned(), "D:/hooks".to_owned())]);
        // The git on PATH (where there is one) answers the same.
        let found = git_config_paths(&file);
        assert!(found.contains(&("core.hookspath".to_owned(), "D:/hooks".to_owned())), "{found:?}");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// The conservative reading of git config text: the four keys in any section and case, a key
    /// after the section header, quotes, escapes, comments and continued lines.
    #[test]
    fn config_text_is_read_conservatively() {
        let text = "[core]\n\thooksPath = \"D:/team hooks\" ; why\n\texcludesfile=~/x.ignore\n\tAttributesFile = C:\\\\attrs # c\n[include] path = inc/one.inc\n[includeIf \"gitdir:~/w]x/\"]\n  path = \"two\\\".inc\"\n[submodule \"s\"]\n\tpath = lib\n[core]\n\thooksPath = E:/long\\\n/hooks\n\tsshCommand = ssh\n\thooksPath\n# path = commented\n";
        let got = scan_config_paths(text);
        let want: Vec<(String, String)> = [
            ("core.hookspath", "D:/team hooks"),
            ("core.excludesfile", "~/x.ignore"),
            ("core.attributesfile", r"C:\attrs"),
            ("include.path", "inc/one.inc"),
            ("include.path", "two\".inc"),
            ("include.path", "lib"),
            ("core.hookspath", "E:/long/hooks"),
        ]
        .iter()
        .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
        .collect();
        assert_eq!(got, want);
    }

    /// S17 review: the pure stand-in for Windows' upcase table is Unicode's simple upper case
    /// (not `to_uppercase`'s full mapping), without folding `ı` and `ſ`. On Windows the system's
    /// table decides ([`win_fold`]), so only this function is checked there.
    #[test]
    fn the_pure_ntfs_fold_is_simple_upper_case() {
        for (c, up) in [('a', 'A'), ('é', 'É'), ('д', 'Д'), ('ÿ', 'Ÿ'), ('µ', '\u{39C}'), ('\u{1F80}', '\u{1F88}'), ('\u{1F97}', '\u{1F9F}'), ('\u{1FA7}', '\u{1FAF}'), ('\u{1FB3}', '\u{1FBC}'), ('\u{1FC3}', '\u{1FCC}'), ('\u{1FF3}', '\u{1FFC}')] {
            assert_eq!(ntfs_upper(c), up, "{c:?}");
        }
        for c in ['A', 'ß', 'ı', 'ſ', 'İ', '\u{1F88}', '\u{1FBC}', 'ﬀ', 'ŉ', '\u{10428}', '1', '~'] {
            assert_eq!(ntfs_upper(c), c, "{c:?} stays");
        }
        if cfg!(not(windows)) {
            assert!(!win_within(r"C:\data\ılk\x", r"C:\data\Ilk"), "a dotless i is another name");
            assert!(!win_within(r"C:\data\ſrc\x", r"C:\data\Src"), "a long s is another name");
            assert!(win_within("C:\\\u{1F80}\\x", "C:\\\u{1F88}"), "simple upper case folds ᾀ");
        }
    }

    /// S17's first Windows run (item 1, SEC-09): the spellings Windows gives one path compare equal
    /// (pure string work, so this runs on Linux too): canonicalize's `\\?\`, `\??\`, `\\.\`, UNC
    /// with and without `\\?\UNC\`, any case (NTFS's simple upper case), `/` or `\`, doubled
    /// separators, `.`; different paths, a sibling sharing a prefix and other drives do not.
    #[test]
    fn windows_spellings_compare_as_one_path() {
        let hooks = r"\\?\C:\Users\runneradmin\AppData\Local\Temp\rea-s17-b1-65309d96\myhooks";
        for root in [
            hooks,
            r"C:\Users\runneradmin\AppData\Local\Temp\rea-s17-b1-65309d96\myhooks",
            "C:/Users/runneradmin/AppData/Local/Temp/rea-s17-b1-65309d96/myhooks",
            r"c:\USERS\RunnerAdmin\appdata\local\temp\REA-S17-B1-65309D96\MyHooks\",
            r"\??\C:\Users\runneradmin\AppData\Local\Temp\rea-s17-b1-65309d96\myhooks",
            r"\\.\c:\Users\runneradmin\AppData\Local\Temp\rea-s17-b1-65309d96\.\myhooks",
            r"//?/C:/Users//runneradmin/AppData/Local/Temp/rea-s17-b1-65309d96/myhooks",
        ] {
            assert!(win_within(&format!(r"{hooks}\pre-commit"), root), "{root}");
            assert!(win_within(r"C:\Users\runneradmin\AppData\Local\Temp\rea-s17-b1-65309d96\MYHOOKS\pre-commit", root), "{root}");
            assert!(win_within(root, hooks) && win_within(hooks, root), "the same folder: {root}");
            assert!(!win_within(r"\\?\C:\Users\runneradmin\AppData\Local\Temp\rea-s17-b1-65309d96\myhooks2\pre-commit", root), "a sibling with the same prefix: {root}");
            assert!(!win_within(r"\\?\D:\Users\runneradmin\AppData\Local\Temp\rea-s17-b1-65309d96\myhooks\pre-commit", root), "another drive: {root}");
            assert!(!win_within(r"\\?\C:\Users\runneradmin\AppData\Local\Temp\rea-s17-b1-65309d96", root), "the folder above: {root}");
        }
        assert!(win_within(r"\\?\UNC\Srv\Share\proj\.git\hooks", r"\\srv\share\PROJ"));
        assert!(win_within(r"\\srv\share\proj\x", r"\\?\unc\SRV\share\proj"));
        assert!(!win_within(r"\\srv\other\proj\x", r"\\srv\share"));
        assert!(win_within(r"C:\x", r"C:\") && !win_within(r"C:x", r"C:\") && !win_within(r"\x", r"C:\"), "a drive's root only holds absolute paths on it");
        // NTFS's case folding: non-ASCII letters too (simple, one character for one).
        assert!(win_within(r"\\?\C:\Users\ÉLODIE\Документы\x", r"C:\Users\élodie\документы"));
        assert!(!win_within(r"C:\Strasse\x", r"C:\Straße"), "no full case folding (ß is not SS)");
        // The prefix alone is undone, and only before a drive or UNC.
        assert_eq!(win_plain(r"\\?\C:\x"), r"C:\x");
        assert_eq!(win_plain(r"\\?\UNC\srv\share\x"), r"\\srv\share\x");
        assert_eq!(win_plain(r"\\?\Volume{0b1c}\x"), r"\\?\Volume{0b1c}\x");
        assert_eq!(win_plain(r"\\.\pipe\x"), r"\\.\pipe\x");
        assert_eq!(win_plain(r"C:\x"), r"C:\x");
        assert_eq!(win_path_key(r"\\?\C:\Users\X\"), vec!["C:", "USERS", "X"]);
        assert_eq!(win_path_key(r"\\?\UNC\srv\share\a"), vec![r"\\SRV\SHARE", "A"]);
    }

    /// S17's first Windows run (item 1): a kept path whose missing part spells an 8.3 short name is
    /// kept from the folder above it; long names and existing parts are not cut.
    #[test]
    fn short_names_in_a_missing_kept_path_keep_the_folder_above() {
        for n in ["MYHOOK~1", "myhook~1", "PROGRA~1", "AB12C~12.SH", "x~1.a"] {
            assert!(short_name_like(n), "{n}");
        }
        for n in ["myhooks", "pre-commit", "a~", "a~b", "toolongname~1", "MYHOOK~1.long", ".bashrc", "git~x"] {
            assert!(!short_name_like(n), "{n}");
        }
        let p = Path::new("/base/proj/MYHOOK~1/pre-commit");
        assert_eq!(short_name_cut(p, 2), Some(PathBuf::from("/base/proj")));
        assert_eq!(short_name_cut(p, 1), None, "the short name exists (canonicalize resolved it)");
        assert_eq!(short_name_cut(Path::new("/base/newdir/MYHOOK~1"), 2), Some(PathBuf::from("/base/newdir")));
        assert_eq!(short_name_cut(Path::new("/base/myhooks/pre-commit"), 2), None);
        assert_eq!(short_name_cut(Path::new("/base"), 5), None, "more missing than components");
    }

    /// The part of a path below a folder: the prefix and root of the path are skipped, then as many
    /// names as the folder has.
    #[test]
    fn strip_within_skips_the_folders_names() {
        let base = std::env::temp_dir().join(format!("rea-sw-{}", crate::paths::random_hex(4)));
        std::fs::create_dir_all(base.join("home/.config/y")).unwrap();
        let base = std::fs::canonicalize(&base).unwrap();
        assert_eq!(strip_within(&base.join("home/.config/y"), &base.join("home")), Some(Path::new(".config/y")));
        assert_eq!(strip_within(&base.join("home"), &base.join("home")), Some(Path::new("")));
        assert_eq!(strip_within(&base.join("elsewhere"), &base.join("home")), None);
        let p = Private { home: Some(base.join("home")), ..Default::default() };
        assert!(p.in_home_dot_folder(&base.join("home/.config/y")) && !p.in_home_dot_folder(&base.join("home")));
        let _ = std::fs::remove_dir_all(&base);
    }

    /// S14 narrowing review B1: the Windows places from the known folders: AppData (Roaming, Local
    /// and the folder holding both), the Startup folder and the PowerShell profile folders in
    /// Documents wherever it is (OneDrive).
    #[test]
    fn windows_places_cover_app_data_startup_and_powershell() {
        let (roaming, local) = (Path::new("/u/AppData/Roaming"), Path::new("/u/AppData/Local"));
        let startup = Path::new("/u/AppData/Roaming/Microsoft/Windows/Start Menu/Programs/Startup");
        let (a, s) = Places::windows_places(Some(roaming), Some(local), Some(Path::new("/u/OneDrive/Documents")), Some(startup));
        assert_eq!(a, vec![roaming.to_path_buf(), local.to_path_buf(), PathBuf::from("/u/AppData")]);
        assert_eq!(s, vec![startup.to_path_buf(), PathBuf::from("/u/OneDrive/Documents/PowerShell"), PathBuf::from("/u/OneDrive/Documents/WindowsPowerShell")]);
        let (a, s) = Places::windows_places(Some(Path::new("/r/Roaming")), Some(Path::new("/l/Local")), None, None);
        assert_eq!((a.len(), s.len()), (2, 0), "no common AppData folder, no Documents");
    }

    /// S14 narrowing review B1/B2: a shared folder in AppData is read-only and nothing in AppData is
    /// written; with the links capped, a shared folder under the home folder (or holding it) is
    /// read-only, one elsewhere is not.
    #[test]
    fn read_only_roots_cover_app_data_and_capped_links() {
        let base = std::env::temp_dir().join(format!("rea-ro-{}", crate::paths::random_hex(4)));
        for d in ["home/AppData/Roaming/x", "home/proj", "home/.config/y", "elsewhere"] {
            std::fs::create_dir_all(base.join(d)).unwrap();
        }
        let base = std::fs::canonicalize(&base).unwrap();
        let home = base.join("home");
        let mut p = Private { home: Some(home.clone()), app_data: vec![home.join("AppData")], ..Default::default() };
        assert_eq!(p.read_only_root(&home.join("AppData/Roaming/x")), Some(APP_DATA));
        assert_eq!(p.read_only_root(&home.join(".config/y")), Some(HOME_DOT_FOLDER));
        assert_eq!(p.read_only_root(&home.join("proj")), None);
        assert_eq!(p.keeps(&home.join("AppData/Roaming/x/evil.bat")), Some(APP_DATA));
        p.links_capped = true;
        for r in [home.join("proj"), home.clone(), base.clone()] {
            assert_eq!(p.read_only_root(&r), Some(DOTFILE_LINKS_CAPPED), "{r:?}");
        }
        assert_eq!(p.read_only_root(&base.join("elsewhere")), None);
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn trash_urls_escape_everything_but_unreserved() {
        assert_eq!(trash_url(b"/home/u/a b%.txt"), "/home/u/a%20b%25.txt");
        assert_eq!(trash_url("/é".as_bytes()), "/%C3%A9");
    }
}
