//! Git inside the local policy's roots (M08 slice S14; contract connector_protocol `git.*`,
//! docs/ECOSYSTEM-SECURITY.md TM-19).
//!
//! Each op runs `git` itself (no shell) with a fixed argv:
//! `git -C <canonical root> -c core.fsmonitor=false -c core.pager=cat -c diff.external=
//! -c core.quotePath=false -c color.ui=false -c safe.bareRepository=explicit
//! -c diff.submodule=short -c diff.ignoreSubmodules=dirty -c status.submoduleSummary=false
//! -c submodule.recurse=false -c fetch.recurseSubmodules=false --no-pager --literal-pathspecs
//! <subcommand>`, plus `--no-ext-diff --no-textconv --submodule=short --ignore-submodules=dirty`
//! for diffs and `--ignore-submodules=dirty` for status (S14 narrowing: no git ever runs inside a
//! submodule, so its filters, textconv and hooks never run); client paths
//! always come after `--` and are literal (no pathspec magic or globs). The environment drops
//! every `GIT_*` variable the connector was started with (a `GIT_DIR`, `GIT_CONFIG_*` or
//! `GIT_EXTERNAL_DIFF` cannot redirect it) and sets `GIT_CEILING_DIRECTORIES=<parent of the
//! root>`.
//!
//! Before every op the repository must be the root itself ([`repo_is_root`]):
//! `rev-parse --show-toplevel` is the root (the ceiling alone fails when the parent's path holds
//! its separator, ':' or ';'; a `core.worktree` elsewhere is refused too) and the git dir is
//! `<root>/.git`, a real folder, or a `.git` file (a linked worktree, a submodule, a `.bare`
//! layout) whose git and common dirs lie under the policy's folders **and cannot be written
//! through Files**: they hold `HEAD` (Files never writes inside a folder that holds one, nor
//! creates, copies or moves one: S14 review rounds 2 and 3) or lie outside every shared folder. The op then runs on
//! exactly that repository: `--git-dir=<the checked git dir> --work-tree=<root>` (no discovery
//! again: a folder swapped in at the root's path after the check is never taken for a repository,
//! and Files never moves a shared folder or one that holds one). A root inside a larger
//! repository, or whose `.git` file names a repository elsewhere, answers "not a git repository".
//!
//! A shared folder in the app home or holding it is not offered for Git (S14 review round 4: a
//! stage then a staged diff reads any work-tree file, the app home's keys and consent too), and
//! the files git's own settings include are never written by Files ([`files::Private`]), so a
//! client cannot plant an include git reads.
//!
//! S14 narrowing (2026-11-28): reads (status, diff, branch and worktree lists) need the `git`
//! capability; writes (stage, unstage, commit, worktree add, which also makes a branch) need
//! `git_write` as well, default off ([`rea_protocol::wire_connector::GIT_WRITE_OFF`]); and Files
//! never writes a dotfile or dot-folder (`.gitattributes`, `.gitmodules`, `.git`), so a client can
//! no longer plant what makes git run a program.
//!
//! What this does **not** cover (open item 27 (h)): the repository's own configured programs
//! (hooks, filter and diff drivers, included config) run as the person configured them, and when
//! such a program lives in the work tree (`filter.x.clean = sh tools/clean.sh`, husky's
//! `.husky/*`), a client with Files and Git can replace it and the next stage, diff, status or
//! commit runs it. No prompt, no editor, no pager. A commit runs only for the request that asks for it (an interactive op: the
//! op_id is deduplicated, a replay gets the first answer and never commits again). Nothing here
//! fetches, pushes, resets, checks out over changes or deletes a branch.

use crate::files::{self, Fail, R};
use rea_protocol::wire_connector::{ErrorCode, GitParams, LocalPolicy};
use rea_protocol::{limits, sanitize};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::time::Duration;
use tokio::io::{AsyncRead, AsyncReadExt};

/// git is ended after this (the op's own deadline is 60 s).
pub const GIT_TIMEOUT: Duration = Duration::from_secs(45);
/// Output read from one git run; past it git is ended and the answer says `truncated`.
pub const OUT_MAX: usize = 8 * 1024 * 1024;
/// Files a status answers at most.
pub const STATUS_MAX: usize = 5_000;
/// Paths one stage or unstage names at most.
pub const PATHS_MAX: usize = 256;
/// Branches one listing answers at most.
pub const BRANCHES_MAX: usize = 2_000;

const NOT_A_REPO: &str = "this shared folder is not a git repository (a repository around it is not used)";
/// The refusal for staging or unstaging (before the first commit) a submodule or a folder holding
/// one (S14 narrowing review B4).
pub const SUBMODULE_STAGE: &str = "it is, or holds, a submodule: git would look inside the submodule (and run what its settings name), so a submodule is never staged or unstaged from the Hub; stage the files around it one by one, or the submodule on the machine itself";

/// The paths among `paths` that are, or hold, a submodule: index entries of mode 160000 under
/// them (`git ls-files -s -z`, which reads the index only and runs nothing). S14 narrowing review
/// B4: `git add` of one (and `git rm --cached` without `-f`) checks the submodule's work tree with a
/// `git status` inside it, which runs its clean filter when its HEAD did not move but its files
/// changed (a client can change them through Files).
async fn submodules_under(repo: &Repo, paths: &[String]) -> R<Vec<String>> {
    let mut args = vec!["ls-files", "-s", "-z", "--"];
    args.extend(paths.iter().map(String::as_str));
    let o = ok(repo, &args, true).await?;
    Ok(gitlinks(&String::from_utf8_lossy(&o.stdout)))
}

/// The paths of the mode-160000 (gitlink) records of `git ls-files -s -z` output.
pub fn gitlinks(out: &str) -> Vec<String> {
    out.split('\0').filter_map(|r| r.strip_prefix("160000 ")).filter_map(|r| r.split_once('\t').map(|(_, p)| p.to_owned())).collect()
}

/// The path as git on this OS takes it (`\\?\` prefixes dropped on Windows).
pub fn plain(p: &Path) -> PathBuf {
    #[cfg(windows)]
    {
        let s = p.to_string_lossy();
        if let Some(rest) = s.strip_prefix(r"\\?\UNC\") {
            return PathBuf::from(format!(r"\\{rest}"));
        }
        if let Some(rest) = s.strip_prefix(r"\\?\") {
            return PathBuf::from(rest);
        }
    }
    p.to_path_buf()
}

/// `GIT_CEILING_DIRECTORIES` for a canonical root: its parent (the root itself when it has none).
pub fn ceiling(root: &Path) -> PathBuf {
    plain(root.parent().unwrap_or(root))
}

/// The fixed part of every git command line (before the subcommand).
pub fn base_args(root: &Path) -> Vec<std::ffi::OsString> {
    let mut v: Vec<std::ffi::OsString> = vec!["-C".into(), plain(root).into_os_string()];
    for c in [
        "core.fsmonitor=false",
        "core.pager=cat",
        "diff.external=",
        "core.quotePath=false",
        "color.ui=false",
        "safe.bareRepository=explicit",
        // S14 narrowing: submodules never run anything. No git runs inside a submodule (its dirty
        // check would run its filters, a `--submodule=diff` its textconv): its commit is compared,
        // never its work tree, and nothing recurses into it.
        "diff.submodule=short",
        "diff.ignoreSubmodules=dirty",
        "status.submoduleSummary=false",
        "submodule.recurse=false",
        "fetch.recurseSubmodules=false",
    ] {
        v.push("-c".into());
        v.push(c.into());
    }
    v.push("--no-pager".into());
    v.push("--literal-pathspecs".into());
    v
}

/// A repository checked for an op ([`check_repo`]): the root and its git dir, both canonical.
/// Every git run of the op names them (`--git-dir`, `--work-tree`), so git never looks for a
/// repository again.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Repo {
    pub root: PathBuf,
    pub git_dir: PathBuf,
}

/// The command for `args` in `root` (in `repo` when given: `--git-dir`, `--work-tree`), with the
/// environment described in the module doc.
pub fn command(root: &Path, repo: Option<&Repo>, args: &[&str], read_only: bool) -> tokio::process::Command {
    let mut c = tokio::process::Command::new("git");
    c.args(base_args(root));
    if let Some(r) = repo {
        let mut g = std::ffi::OsString::from("--git-dir=");
        g.push(plain(&r.git_dir));
        let mut w = std::ffi::OsString::from("--work-tree=");
        w.push(plain(&r.root));
        c.arg(g).arg(w);
    }
    c.args(args);
    for (k, _) in std::env::vars_os() {
        if k.to_string_lossy().to_ascii_uppercase().starts_with("GIT_") {
            c.env_remove(k);
        }
    }
    c.env("GIT_CEILING_DIRECTORIES", ceiling(root))
        .env("GIT_TERMINAL_PROMPT", "0")
        .env("GIT_EDITOR", "true")
        .env("GIT_SEQUENCE_EDITOR", "true")
        .env("GIT_PAGER", "cat")
        .env("LC_ALL", "C");
    if read_only {
        // Reads never take index.lock (the desktop's own git may be busy).
        c.env("GIT_OPTIONAL_LOCKS", "0");
    }
    c.stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).kill_on_drop(true);
    #[cfg(unix)]
    c.process_group(0);
    #[cfg(windows)]
    c.creation_flags(0x0800_0000); // CREATE_NO_WINDOW
    c
}

/// What one git run gave.
#[derive(Debug, Default)]
pub struct Out {
    pub ok: bool,
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub truncated: bool,
}

fn end(child: &mut tokio::process::Child) {
    #[cfg(target_os = "linux")]
    if let Some(pid) = child.id().and_then(|p| i32::try_from(p).ok()).and_then(rustix::process::Pid::from_raw) {
        // The process group (hooks git started too).
        let _ = rustix::process::kill_process_group(pid, rustix::process::Signal::KILL);
    }
    let _ = child.start_kill();
}

/// Reads everything, keeping the first `keep` bytes.
async fn drain<T: AsyncRead + Unpin>(mut r: T, keep: usize) -> Vec<u8> {
    let mut v = Vec::new();
    let mut buf = vec![0u8; 16 * 1024];
    while let Ok(n) = r.read(&mut buf).await {
        if n == 0 {
            break;
        }
        let room = keep.saturating_sub(v.len());
        v.extend_from_slice(&buf[..n.min(room)]);
    }
    v
}

/// Runs git in `root`, finding the repository there (the check; tests). A run past
/// [`GIT_TIMEOUT`] is ended with its process group: a read answers `internal`, a write
/// `outcome_unknown` (it may have happened).
pub async fn run(root: &Path, args: &[&str], read_only: bool) -> R<Out> {
    spawn(command(root, None, args, read_only), read_only).await
}

/// Runs git on a checked repository ([`Repo`]: no discovery).
pub async fn run_in(repo: &Repo, args: &[&str], read_only: bool) -> R<Out> {
    spawn(command(&repo.root, Some(repo), args, read_only), read_only).await
}

async fn spawn(mut cmd: tokio::process::Command, read_only: bool) -> R<Out> {
    let mut child = cmd.spawn().map_err(|e| {
        if e.kind() == std::io::ErrorKind::NotFound { Fail::new(ErrorCode::NotFound, "git is not installed on this machine") } else { Fail::new(ErrorCode::Internal, "git could not be started on this machine") }
    })?;
    let (Some(so), Some(se)) = (child.stdout.take(), child.stderr.take()) else {
        end(&mut child);
        return Err(Fail::new(ErrorCode::Internal, "git could not be started on this machine"));
    };
    // Each pipe is read in its own task: stderr is drained while stdout is read, and stdout stops
    // at its cap, after which git (and what it started) is ended at once, so a capped output never
    // waits for the timeout (git would block on its full pipe).
    let out_task = tokio::spawn(async move {
        let mut v = Vec::new();
        let _ = so.take(OUT_MAX as u64 + 1).read_to_end(&mut v).await;
        v
    });
    let err_task = tokio::spawn(drain(se, 64 * 1024));
    let timed_out = |child: &mut tokio::process::Child| {
        end(child);
        if read_only { Fail::new(ErrorCode::Internal, "git did not finish in time") } else { Fail::new(ErrorCode::OutcomeUnknown, "git did not finish in time; look at the repository before you try again") }
    };
    let mut stdout = match tokio::time::timeout(GIT_TIMEOUT, out_task).await {
        Ok(Ok(v)) => v,
        _ => {
            err_task.abort();
            return Err(timed_out(&mut child));
        }
    };
    let truncated = stdout.len() > OUT_MAX;
    if truncated {
        stdout.truncate(OUT_MAX);
        end(&mut child);
    }
    let stderr = match tokio::time::timeout(Duration::from_secs(5), err_task).await {
        Ok(Ok(v)) => v,
        _ => {
            end(&mut child);
            Vec::new()
        }
    };
    let status = match tokio::time::timeout(Duration::from_secs(5), child.wait()).await {
        Ok(Ok(s)) => s,
        _ => return Err(timed_out(&mut child)),
    };
    Ok(Out { ok: status.success() || truncated, stdout, stderr: String::from_utf8_lossy(&stderr).into_owned(), truncated })
}

/// git's own reason for a failure, for a person (its last message line, sanitized).
fn failure(o: &Out) -> Fail {
    let text = if o.stderr.trim().is_empty() { String::from_utf8_lossy(&o.stdout).into_owned() } else { o.stderr.clone() };
    if text.contains("not a git repository") {
        return Fail::new(ErrorCode::NotFound, NOT_A_REPO);
    }
    let line = text.lines().map(str::trim).rfind(|l| !l.is_empty()).unwrap_or("git failed");
    let line = line.strip_prefix("fatal: ").or_else(|| line.strip_prefix("error: ")).unwrap_or(line);
    Fail::new(ErrorCode::Invalid, sanitize::msg(line))
}

async fn ok(repo: &Repo, args: &[&str], read_only: bool) -> R<Out> {
    let o = run_in(repo, args, read_only).await?;
    if !o.ok {
        return Err(failure(&o));
    }
    Ok(o)
}

/// Text cut at a character boundary to fit `budget` bytes of JSON.
fn fit(mut text: String, budget: usize) -> (String, bool) {
    let mut cut = false;
    while serde_json::to_string(&text).map(|s| s.len()).unwrap_or(usize::MAX) > budget && !text.is_empty() {
        let mut at = text.len() * 3 / 4;
        while !text.is_char_boundary(at) {
            at -= 1;
        }
        text.truncate(at);
        cut = true;
    }
    (text, cut)
}

/// `git status --porcelain=v2 --branch -z` records: ordinary (`1`), renamed or copied (`2`,
/// followed by the original path), unmerged (`u `: a merge or rebase conflict), untracked (`?`).
/// At most [`STATUS_MAX`] files and the reply within [`files::REPLY_BUDGET`] (then `truncated`).
pub fn parse_status(out: &str) -> Value {
    let (mut branch, mut oid, mut upstream, mut ahead, mut behind) = (Value::Null, Value::Null, Value::Null, Value::Null, Value::Null);
    let mut files = Vec::new();
    let mut truncated = false;
    // The branch fields and the envelope (a branch name is at most 255 bytes, escaped at most 6x).
    let mut size = 8 * 1024;
    let mut recs = out.split('\0').peekable();
    while let Some(r) = recs.next() {
        if r.is_empty() {
            continue;
        }
        if files.len() >= STATUS_MAX || size > files::REPLY_BUDGET {
            truncated = true;
            break;
        }
        let before = files.len();
        let xy = |f: &str| -> Option<(String, String)> {
            let mut c = f.chars();
            Some((c.next()?.to_string(), c.next()?.to_string()))
        };
        if let Some(b) = r.strip_prefix("# branch.head ") {
            branch = json!(b);
        } else if let Some(b) = r.strip_prefix("# branch.oid ") {
            oid = json!(b);
        } else if let Some(b) = r.strip_prefix("# branch.upstream ") {
            upstream = json!(b);
        } else if let Some(b) = r.strip_prefix("# branch.ab ") {
            let mut it = b.split(' ');
            ahead = json!(it.next().and_then(|a| a.trim_start_matches('+').parse::<u64>().ok()));
            behind = json!(it.next().and_then(|a| a.trim_start_matches('-').parse::<u64>().ok()));
        } else if let Some(rest) = r.strip_prefix("1 ") {
            let f: Vec<&str> = rest.splitn(8, ' ').collect();
            if let (8, Some((i, w))) = (f.len(), xy(f[0])) {
                files.push(json!({"path": f[7], "index": i, "worktree": w}));
            }
        } else if let Some(rest) = r.strip_prefix("2 ") {
            let f: Vec<&str> = rest.splitn(9, ' ').collect();
            let from = recs.next().unwrap_or_default();
            if let (9, Some((i, w))) = (f.len(), xy(f[0])) {
                files.push(json!({"path": f[8], "from": from, "index": i, "worktree": w}));
            }
        } else if let Some(rest) = r.strip_prefix("u ") {
            // u <XY> <sub> <m1> <m2> <m3> <mW> <h1> <h2> <h3> <path>
            let f: Vec<&str> = rest.splitn(10, ' ').collect();
            if let (10, Some((i, w))) = (f.len(), xy(f[0])) {
                files.push(json!({"path": f[9], "index": i, "worktree": w, "unmerged": true}));
            }
        } else if let Some(p) = r.strip_prefix("? ") {
            files.push(json!({"path": p, "index": "?", "worktree": "?"}));
        }
        if let Some(last) = files.last().filter(|_| files.len() > before) {
            let n = serde_json::to_string(last).map(|s| s.len()).unwrap_or(usize::MAX) + 1;
            if size + n > files::REPLY_BUDGET {
                files.pop();
                truncated = true;
                break;
            }
            size += n;
        }
    }
    json!({"branch": branch, "oid": oid, "upstream": upstream, "ahead": ahead, "behind": behind, "files": files, "truncated": truncated})
}

/// `git worktree list --porcelain` blocks.
pub fn parse_worktrees(out: &str) -> Vec<Value> {
    out.split("\n\n")
        .filter(|b| !b.trim().is_empty())
        .map(|b| {
            let get = |k: &str| b.lines().find_map(|l| l.strip_prefix(k)).map(str::to_owned);
            let has = |k: &str| b.lines().any(|l| l == k || l.starts_with(&format!("{k} ")));
            json!({
                "path": get("worktree "),
                "head": get("HEAD "),
                "branch": get("branch ").map(|b| b.trim_start_matches("refs/heads/").to_owned()),
                "bare": has("bare"),
                "detached": has("detached"),
                "locked": has("locked"),
                "prunable": has("prunable"),
            })
        })
        .collect()
}

/// Where the desktop puts worktrees: settings.json `worktrees.directory` (default
/// `~/.herdr/worktrees`; the defaults/mods/worktree convention), absolute after `~`.
pub fn worktrees_dir(app_home: &Path) -> Option<PathBuf> {
    let raw = std::fs::read(app_home.join("settings.json")).ok();
    let set = raw.as_deref().and_then(|b| serde_json::from_slice::<Value>(b).ok()).and_then(|v| v.pointer("/worktrees/directory").and_then(Value::as_str).map(str::to_owned));
    let dir = set.unwrap_or_else(|| "~/.herdr/worktrees".into());
    let dir = dir.replace('\\', "/");
    let path = if dir == "~" || dir.starts_with("~/") { std::env::home_dir()?.join(dir.trim_start_matches('~').trim_start_matches('/')) } else { PathBuf::from(dir) };
    path.is_absolute().then_some(path)
}

/// Whether `p` (which may not exist yet) lies under one of the policy's roots or start roots:
/// its deepest existing ancestor, canonical, must.
pub fn under_policy(policy: &LocalPolicy, p: &Path) -> bool {
    let Some(existing) = p.ancestors().find(|a| a.exists()) else { return false };
    let Ok(c) = std::fs::canonicalize(existing) else { return false };
    policy.roots.iter().map(|r| r.path.as_str()).chain(policy.start_roots.iter().map(String::as_str)).filter_map(|r| std::fs::canonicalize(r).ok()).any(|r| crate::policy::within(&c, &r))
}

/// A path git printed, canonical (a relative one is relative to the root, where git ran).
fn canonical_from_git(root: &Path, printed: &str) -> Option<PathBuf> {
    let p = Path::new(printed);
    std::fs::canonicalize(if p.is_absolute() { p.to_path_buf() } else { root.join(p) }).ok()
}

/// Whether `p` lies under one of the policy's shared folders (`roots`: where Files writes).
pub fn under_files(policy: &LocalPolicy, p: &Path) -> bool {
    policy.roots.iter().filter_map(|r| std::fs::canonicalize(&r.path).ok()).any(|r| crate::policy::within(p, &r))
}

/// Whether a folder holds a `HEAD` entry (not followed): Files writes nothing inside it.
pub fn holds_head(p: &Path) -> bool {
    std::fs::symlink_metadata(p.join("HEAD")).is_ok()
}

/// What `rev-parse --is-inside-work-tree --show-toplevel --absolute-git-dir --git-common-dir`
/// printed, judged (pure, for the tests): the repository must be the root itself; its canonical
/// git dir, or None.
/// - a work tree (outside one `git diff` would act as `diff --no-index` on its paths);
/// - its top level is the root (not a repository around it: `GIT_CEILING_DIRECTORIES` alone is
///   not enough when the root's parent holds the ceiling's separator, ':' or ';', and a
///   `core.worktree` elsewhere is refused too);
/// - `dotgit` (`<root>/.git`, not followed) is a real folder and the git dir is exactly it (and
///   its common dir the same, or `protected`), or a real file (a linked worktree, a submodule, a
///   `.bare` layout: `gitdir: ...`) whose git dir and common dir are both `protected`: under the
///   policy's folders and out of Files' reach (S14 review rounds 1 and 2: a `.git` file naming a
///   repository anywhere else, or one whose config a client could write, is refused).
pub fn repo_is_root(root: &Path, out: &str, dotgit: Option<std::fs::FileType>, protected: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let lines: Vec<&str> = out.lines().collect();
    let [inside, top, git_dir, common] = lines[..] else { return None };
    if inside != "true" || canonical_from_git(root, top).as_deref() != Some(root) {
        return None;
    }
    let (git_dir, common) = (canonical_from_git(root, git_dir)?, canonical_from_git(root, common)?);
    let ok = match dotgit {
        Some(t) if t.is_dir() => std::fs::canonicalize(root.join(".git")).is_ok_and(|d| d == git_dir) && (common == git_dir || protected(&common)),
        Some(t) if t.is_file() => protected(&git_dir) && protected(&common),
        _ => false,
    };
    ok.then_some(git_dir)
}

/// The root must be its own repository ([`repo_is_root`]); otherwise `404 not_found` "not a git
/// repository", for every op. The answer pins the repository for the op's git runs.
pub async fn check_repo(root: &Path, policy: &LocalPolicy) -> R<Repo> {
    let o = run(root, &["rev-parse", "--is-inside-work-tree", "--show-toplevel", "--absolute-git-dir", "--git-common-dir"], true).await?;
    let dotgit = std::fs::symlink_metadata(root.join(".git")).ok().map(|m| m.file_type());
    // Under the policy, and Files cannot write it: it holds HEAD, or no shared folder holds it.
    let protected = |p: &Path| under_policy(policy, p) && (holds_head(p) || !under_files(policy, p));
    let git_dir = o.ok.then(|| repo_is_root(root, &String::from_utf8_lossy(&o.stdout), dotgit, protected)).flatten();
    git_dir.map(|git_dir| Repo { root: root.to_path_buf(), git_dir }).ok_or_else(|| Fail::new(ErrorCode::NotFound, NOT_A_REPO))
}

/// Runs one git op.
pub async fn execute(op: &str, p: &GitParams, policy: &LocalPolicy, app_home: &Path) -> R<Value> {
    // S14 narrowing: git writes need `git_write` (the gate checks it first; again here for every
    // caller).
    if rea_protocol::wire_connector::GIT_WRITE_OPS.contains(&op) && !policy.capabilities.git_write {
        return Err(Fail::new(ErrorCode::CapabilityDisabled, rea_protocol::wire_connector::GIT_WRITE_OFF));
    }
    for x in p.paths.iter().flatten().chain(p.path.iter()) {
        files::lexical(x)?;
    }
    let root = files::root_path(policy, &p.root)?;
    // S14 review round 4: a shared folder in the app home, or one that holds it, is not offered for
    // Git at all: a stage and then a staged diff (or a path-less diff, a commit, a stage of a parent
    // folder) reads any file of the work tree, the app home's keys and consent too.
    let home = app_home.to_path_buf();
    let private = tokio::task::spawn_blocking(move || files::Private::new(Some(&home))).await.map_err(|_| Fail::new(ErrorCode::Internal, "the op failed on this machine"))?;
    if let Some(why) = private.git_refuses(&root) {
        return Err(files::refused(why));
    }
    let repo = check_repo(&root, policy).await?;
    let paths = || -> R<Vec<String>> {
        let v = p.paths.clone().unwrap_or_default();
        if v.is_empty() || v.len() > PATHS_MAX {
            return Err(files::invalid(format!("name 1 to {PATHS_MAX} paths")));
        }
        // The gate checked each lexically; git takes them relative to the root, literally.
        Ok(v.iter().map(|x| files::joined(&files::components(x))).filter(|x| !x.is_empty()).collect())
    };
    match op {
        "status" => {
            let o = ok(&repo, &["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all", "--ignore-submodules=dirty"], true).await?;
            let mut v = parse_status(&String::from_utf8_lossy(&o.stdout));
            if o.truncated {
                v["truncated"] = json!(true);
            }
            Ok(v)
        }
        "diff" => {
            let mut args = vec!["diff", "--no-color", "--no-ext-diff", "--no-textconv", "--submodule=short", "--ignore-submodules=dirty"];
            if p.staged == Some(true) {
                args.push("--cached");
            }
            let path = p.path.as_deref().map(|x| files::joined(&files::components(x))).filter(|x| !x.is_empty());
            args.push("--");
            if let Some(path) = &path {
                args.push(path);
            }
            let o = ok(&repo, &args, true).await?;
            let (diff, cut) = fit(String::from_utf8_lossy(&o.stdout).into_owned(), files::REPLY_BUDGET);
            Ok(json!({"path": path, "staged": p.staged == Some(true), "diff": diff, "truncated": cut || o.truncated}))
        }
        "stage" => {
            let paths = paths()?;
            if !submodules_under(&repo, &paths).await?.is_empty() {
                return Err(files::refused(SUBMODULE_STAGE));
            }
            let mut args = vec!["add", "--"];
            args.extend(paths.iter().map(String::as_str));
            ok(&repo, &args, false).await?;
            Ok(json!({"staged": paths}))
        }
        "unstage" => {
            let paths = paths()?;
            let head = run_in(&repo, &["rev-parse", "--verify", "--quiet", "HEAD"], true).await?;
            // No commit yet: the index entries are removed (the files stay). `-f`: no "local
            // changes" check, which for a submodule ran a status inside it (B4); and no submodule
            // is unstaged that way at all.
            if !head.ok && !submodules_under(&repo, &paths).await?.is_empty() {
                return Err(files::refused(SUBMODULE_STAGE));
            }
            let mut args = if head.ok { vec!["restore", "--staged", "--"] } else { vec!["rm", "--cached", "-r", "-q", "-f", "--"] };
            args.extend(paths.iter().map(String::as_str));
            ok(&repo, &args, false).await?;
            Ok(json!({"unstaged": paths}))
        }
        "commit" => {
            let message = p.message.as_deref().map(str::trim).filter(|m| !m.is_empty()).ok_or_else(|| files::invalid("type a commit message"))?;
            if message.len() > limits::TASK_MAX_BYTES {
                return Err(files::invalid("the commit message is 4 KiB or less"));
            }
            ok(&repo, &["commit", "-q", "-m", message], false).await?;
            let h = ok(&repo, &["rev-parse", "--short", "HEAD"], true).await?;
            Ok(json!({"commit": String::from_utf8_lossy(&h.stdout).trim()}))
        }
        "branch" => {
            let cur = run_in(&repo, &["symbolic-ref", "--short", "-q", "HEAD"], true).await?;
            let o = ok(&repo, &["for-each-ref", "--format=%(refname:short)%00%(HEAD)%00%(upstream:short)%00%(objectname:short)", "refs/heads"], true).await?;
            let text = String::from_utf8_lossy(&o.stdout).into_owned();
            let branches: Vec<Value> = text
                .lines()
                .take(BRANCHES_MAX)
                .filter_map(|l| {
                    let f: Vec<&str> = l.split('\0').collect();
                    (f.len() == 4).then(|| json!({"name": f[0], "current": f[1] == "*", "upstream": (!f[2].is_empty()).then_some(f[2]), "head": f[3]}))
                })
                .collect();
            let current = cur.ok.then(|| String::from_utf8_lossy(&cur.stdout).trim().to_owned()).filter(|c| !c.is_empty());
            Ok(json!({"current": current, "branches": branches, "truncated": text.lines().count() > BRANCHES_MAX}))
        }
        "worktree_list" => {
            let o = ok(&repo, &["worktree", "list", "--porcelain"], true).await?;
            Ok(json!({"worktrees": parse_worktrees(&String::from_utf8_lossy(&o.stdout))}))
        }
        "worktree_add" => {
            let name = p.name.as_deref().ok_or_else(|| files::invalid("name is required"))?;
            rea_protocol::paths::check_ref_name(name, true).map_err(files::invalid)?;
            if let Some(b) = &p.base {
                rea_protocol::paths::check_ref_name(b, false).map_err(files::invalid)?;
            }
            let folder = root.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "repo".into());
            let base_dir = worktrees_dir(app_home).ok_or_else(|| files::invalid("this computer's worktrees.directory is not an absolute path"))?;
            let dir = base_dir.join(&folder).join(name);
            // Every folder a client makes stays under the policy's folders (TM-19), and none in the
            // app's own folder or git's own settings (S14 review round 3: a worktree's files are
            // whatever its branch holds).
            if !under_policy(policy, &dir) {
                return Err(Fail::new(
                    ErrorCode::CapabilityDisabled,
                    "new worktrees go to this computer's worktrees folder, which is not one of its shared or start folders; add it there to create worktrees from the Hub",
                ));
            }
            if let Some(why) = private.keeps(&files::planned(&dir)) {
                return Err(files::refused(why));
            }
            if dir.exists() {
                return Err(files::invalid(format!("{} already exists", files::shown(&dir.to_string_lossy()))));
            }
            let d = plain(&dir).to_string_lossy().into_owned();
            let exists = run_in(&repo, &["show-ref", "--verify", "--quiet", &format!("refs/heads/{name}")], true).await?.ok;
            let args: Vec<&str> = match (p.base.as_deref(), exists) {
                (Some(_), true) => return Err(files::invalid(format!("the branch {} exists already; add it without a base", files::shown(name)))),
                (Some(base), false) => vec!["worktree", "add", "-b", name, "--", &d, base],
                (None, true) => vec!["worktree", "add", "--", &d, name],
                (None, false) => vec!["worktree", "add", "-b", name, "--", &d, "HEAD"],
            };
            ok(&repo, &args, false).await?;
            Ok(json!({"path": d, "branch": name}))
        }
        other => Err(files::invalid(format!("unknown git op {other:?}"))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_lists_conflicts_as_unmerged() {
        let out = "# branch.oid abc\0# branch.head main\0# branch.upstream origin/main\0# branch.ab +2 -1\0u UU N... 100644 100644 100644 100644 aaaa bbbb cccc src/conflict.rs\x001 .M N... 100644 100644 100644 dddd eeee notes.md\x002 R. N... 100644 100644 100644 ffff gggg R100 new name.rs\0old.rs\0? new.txt\0";
        let v = parse_status(out);
        assert_eq!((v["branch"].as_str(), v["upstream"].as_str(), v["ahead"].as_u64(), v["behind"].as_u64()), (Some("main"), Some("origin/main"), Some(2), Some(1)));
        let files = v["files"].as_array().unwrap();
        assert_eq!(files.len(), 4);
        assert_eq!((files[0]["path"].as_str(), files[0]["unmerged"].as_bool(), files[0]["index"].as_str()), (Some("src/conflict.rs"), Some(true), Some("U")));
        assert_eq!((files[1]["path"].as_str(), files[1]["worktree"].as_str()), (Some("notes.md"), Some("M")));
        assert_eq!((files[2]["path"].as_str(), files[2]["from"].as_str()), (Some("new name.rs"), Some("old.rs")));
        assert_eq!(files[3]["index"], "?");
    }

    #[test]
    fn the_argv_is_fixed_and_paths_are_literal() {
        let a: Vec<String> = base_args(Path::new("/w/repo")).iter().map(|s| s.to_string_lossy().into_owned()).collect();
        assert_eq!(&a[..2], &["-C", "/w/repo"]);
        for want in [
            "core.fsmonitor=false",
            "core.pager=cat",
            "diff.external=",
            "safe.bareRepository=explicit",
            "diff.submodule=short",
            "diff.ignoreSubmodules=dirty",
            "status.submoduleSummary=false",
            "submodule.recurse=false",
            "--no-pager",
            "--literal-pathspecs",
        ] {
            assert!(a.iter().any(|x| x == want), "{want}");
        }
        assert_eq!(ceiling(Path::new("/w/repo")), PathBuf::from("/w"));
        assert_eq!(ceiling(Path::new("/")), PathBuf::from("/"));
        // S14 review round 2: an op's runs name the checked repository (no discovery again).
        let repo = Repo { root: PathBuf::from("/w/repo"), git_dir: PathBuf::from("/w/.bare/worktrees/repo") };
        let c = command(&repo.root, Some(&repo), &["status"], true);
        let args: Vec<String> = c.as_std().get_args().map(|a| a.to_string_lossy().into_owned()).collect();
        let pos = |x: &str| args.iter().position(|a| a == x);
        assert!(pos("--git-dir=/w/.bare/worktrees/repo").is_some() && pos("--work-tree=/w/repo").is_some(), "{args:?}");
        assert!(pos("--work-tree=/w/repo") < pos("status"), "global options before the subcommand");
        let c = command(&repo.root, None, &["status"], true);
        assert!(!c.as_std().get_args().any(|a| a.to_string_lossy().starts_with("--git-dir")), "the check itself discovers");
    }

    /// S14 review: 5,000 long paths stay within the reply budget (`truncated`), never past the
    /// link's 1 MiB message limit.
    #[test]
    fn a_status_of_long_paths_fits_the_reply() {
        let long = "d/".repeat(90);
        let out: String = (0..STATUS_MAX).map(|i| format!("? {long}{i:05}.txt\0")).collect();
        let v = parse_status(&format!("# branch.head main\0{out}"));
        let text = serde_json::to_string(&v).unwrap();
        assert!(text.len() <= files::REPLY_BUDGET, "{} bytes", text.len());
        assert_eq!(v["truncated"], true);
        assert!(v["files"].as_array().unwrap().len() > 3500);
        // Exactly the cap of short paths is complete.
        let out: String = (0..STATUS_MAX).map(|i| format!("? {i}\0")).collect();
        let v = parse_status(&out);
        assert_eq!((v["files"].as_array().unwrap().len(), v["truncated"].as_bool()), (STATUS_MAX, Some(false)));
    }

    /// S14 review: the repository must be the root itself; round 2: a linked worktree's (or a
    /// `.bare` layout's) git and common dirs must be out of Files' reach (`protected`), and the
    /// common dir of a `.git` folder too when it is elsewhere.
    #[cfg(unix)]
    #[test]
    fn the_repository_must_be_the_root_itself() {
        let base = std::env::temp_dir().join(format!("rea-git-root-{}", crate::paths::random_hex(4)));
        std::fs::create_dir_all(base.join("root/.git")).unwrap();
        std::fs::create_dir_all(base.join("other/.git/worktrees/x")).unwrap();
        std::fs::create_dir_all(base.join("wt")).unwrap();
        std::fs::create_dir_all(base.join("common")).unwrap();
        std::fs::write(base.join("wt/.git"), "gitdir: x").unwrap();
        let base = std::fs::canonicalize(&base).unwrap();
        let (root, other, wt, common) = (base.join("root"), base.join("other"), base.join("wt"), base.join("common"));
        let dir = std::fs::symlink_metadata(root.join(".git")).ok().map(|m| m.file_type());
        let file = std::fs::symlink_metadata(wt.join(".git")).ok().map(|m| m.file_type());
        let r = root.display();
        let yes = |_: &Path| true;
        let no = |_: &Path| false;
        assert_eq!(repo_is_root(&root, &format!("true\n{r}\n{r}/.git\n.git\n"), dir, no), Some(root.join(".git")), "its own .git");
        assert!(repo_is_root(&root, &format!("false\n{r}\n{r}/.git\n.git\n"), dir, yes).is_none(), "not a work tree");
        assert!(repo_is_root(&root, &format!("true\n{}\n{}/.git\n.git\n", base.display(), base.display()), dir, yes).is_none(), "a repository around it");
        assert!(repo_is_root(&root, &format!("true\n{r}\n{}/.git\n{}/.git\n", other.display(), other.display()), dir, yes).is_none(), "a .git folder but another git dir");
        assert!(repo_is_root(&root, &format!("true\n{r}\n{r}/.git\n"), dir, yes).is_none(), "short output");
        // A `.git` folder whose common dir is elsewhere (a `commondir` file in it): only a
        // protected one.
        let c = common.display();
        assert!(repo_is_root(&root, &format!("true\n{r}\n{r}/.git\n{c}\n"), dir, |p: &Path| p == common).is_some(), "its common dir protected");
        assert!(repo_is_root(&root, &format!("true\n{r}\n{r}/.git\n{c}\n"), dir, no).is_none(), "its common dir writable");
        let w = wt.display();
        let o = other.display();
        let linked = format!("true\n{w}\n{o}/.git/worktrees/x\n{o}/.git\n");
        assert_eq!(repo_is_root(&wt, &linked, file, yes), Some(other.join(".git/worktrees/x")), "a linked worktree of a protected repository");
        assert!(repo_is_root(&wt, &linked, file, no).is_none(), "a .git file naming a repository outside the policy or writable through Files");
        assert!(repo_is_root(&wt, &linked, file, |p: &Path| p == other.join(".git/worktrees/x")).is_none(), "its common dir writable");
        assert!(repo_is_root(&wt, &linked, None, yes).is_none(), "no .git at the root");
        // holds_head: what protects a folder from Files.
        assert!(!holds_head(&common));
        std::fs::write(common.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        assert!(holds_head(&common));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn worktree_blocks_parse() {
        let v = parse_worktrees("worktree /w/repo\nHEAD abc\nbranch refs/heads/main\n\nworktree /w/wt/x\nHEAD def\ndetached\nlocked reason\n");
        assert_eq!(v.len(), 2);
        assert_eq!((v[0]["branch"].as_str(), v[1]["detached"].as_bool(), v[1]["locked"].as_bool()), (Some("main"), Some(true), Some(true)));
    }
}
