//! Files and Git for the browser, inside the configured workspace roots only. Every operation is
//! a fixed program run through herdr-core's `machine.exec` (argv, no shell parsing of names) on
//! the machine that owns the files, so confinement is enforced there, not only in the gateway.
//! File changes use the desktop's own hardened remote script (defaults/mods/files/ops.js REMOTE).
//!
//! Git (M08 S14, the same hardening as the connector's native git): every command goes through
//! [`GIT`], which resolves the root physically, drops every `GIT_*` variable of the core's
//! environment, sets `GIT_CEILING_DIRECTORIES` to the root's parent, requires the root to be a
//! work tree (outside one `git diff` would act as `--no-index`) **whose repository is the root
//! itself** (S14 review: `rev-parse --show-toplevel` is the root, so a workspace inside a larger
//! repository answers "not a git repository" even when the parent's path holds ':', and the git
//! dir is `<root>/.git`, a real folder, or a `.git` file whose git and common dirs lie under that
//! machine's workspace roots), and runs git with `core.fsmonitor=false`, `core.pager=cat`, no
//! external diff and `--literal-pathspecs` (paths after `--` are names, never globs or
//! `:(magic)`); diffs add `--no-ext-diff --no-textconv`; status is porcelain v2 with `u `
//! unmerged records. Reads take no optional locks. S14 review round 2: the git dir and common dir
//! must hold `HEAD` too (Files never writes inside such a folder, nor copies or moves one:
//! [`GUARD`], S14 review round 3), the op runs on
//! exactly the checked repository (`GIT_DIR`, `GIT_WORK_TREE`: no discovery again) with
//! `safe.bareRepository=explicit`. The repository's own configured programs (hooks, filter and
//! diff drivers, includes the person set up) still run as they would for the person (open item
//! 27 (h)); what keeps a client from planting one is that Files never writes into a git directory
//! ([`change`]: no `.git`, no `HEAD`, nothing in a folder that holds one, never through a link
//! into one; `rea_protocol::paths::check_write_path` on the v2 routes) and never moves a
//! workspace root (or a folder holding one) of that machine.
//!
//! A program that runs out of time (the core ends it) or is ended by a signal is
//! [`OutcomeUnknown`]: a write may have happened (S14 review).

use crate::config::Root;
use crate::import::CoreCalls;
use anyhow::{Result, anyhow, bail};
use base64::Engine;
use serde::Serialize;
use serde_json::{Value, json};
use std::sync::LazyLock;
use std::time::Duration;

/// The desktop's remote Files script, taken from the source at build time so it never drifts.
pub static REMOTE: LazyLock<String> = LazyLock::new(|| {
    let src = include_str!("../../defaults/mods/files/ops.js");
    let body = src.split("export const REMOTE = String.raw`\n").nth(1).expect("REMOTE in ops.js");
    body.split("`.replaceAll").next().expect("end of REMOTE").replace("\\${", "${")
});

/// List or preview inside a root, with the same rules as REMOTE: lexical containment, no `.`/`..`,
/// and the resolved (physical) folder must be inside the resolved root.
const BROWSE: &str = r#"set -eu
op=$1; root=${2%/}; p=${3%/}; max=${4:-0}
die() { printf '%s\n' "$*" >&2; exit 3; }
proot=$(cd -P -- "$root" 2>/dev/null && pwd -P) || die "the workspace folder is missing"
case "$p" in "$root"|"$root"/*) ;; *) die "refused: outside the workspace" ;; esac
case "/$p/" in */../*|*/./*) die "refused: . or .. in the path" ;; esac
if [ "$op" = list ]; then d=$p; else d=${p%/*}; fi
r=$(cd -P -- "$d" 2>/dev/null && pwd -P) || die "it no longer exists"
case "$r" in "$proot"|"$proot"/*) ;; *) die "refused: a linked folder outside the workspace" ;; esac
if [ "$op" = list ]; then
  cd -P -- "$r"
  for f in .* *; do
    [ "$f" = . ] || [ "$f" = .. ] && continue
    [ -e "$f" ] || [ -L "$f" ] || continue
    if [ -L "$f" ]; then t=l; elif [ -d "$f" ]; then t=d; else t=f; fi
    s=0; [ "$t" = f ] && s=$(wc -c < "$f" | tr -d ' ')
    printf '%s\t%s\t%s\0' "$t" "$s" "$f"
  done
else
  f=$r/${p##*/}
  [ -L "$f" ] && die "refused: a link"
  [ -f "$f" ] || die "not a file"
  head -c "$max" -- "$f"
fi
"#;

pub const PREVIEW_MAX: usize = 1024 * 1024;

#[derive(Debug, Serialize)]
pub struct Entry {
    pub name: String,
    pub kind: &'static str,
    pub size: u64,
}

/// The configured root a path is in, refusing everything else before anything runs.
pub fn root_for<'a>(roots: &'a [Root], machine: Option<&str>, path: &str) -> Result<&'a Root> {
    if !path.starts_with('/') || path.contains('\0') || path.split('/').any(|s| s == ".." || s == ".") || path.len() > 4096 {
        bail!("refused: not an absolute path inside a workspace");
    }
    roots
        .iter()
        .filter(|r| r.machine.as_deref() == machine)
        .find(|r| path == r.path || path.starts_with(&format!("{}/", r.path.trim_end_matches('/'))) || r.path == "/")
        .ok_or_else(|| anyhow!("refused: outside the configured workspaces"))
}

/// A program that ran out of time (the core ended it) or was ended by a signal: a write's outcome
/// is unknown (it may have happened).
#[derive(Debug)]
pub struct OutcomeUnknown(pub String);

impl std::fmt::Display for OutcomeUnknown {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str(&self.0)
    }
}

impl std::error::Error for OutcomeUnknown {}

/// What `machine.exec` answered (hc-openrpc 0.1.22 `ExecResult`).
#[derive(Debug, Default, PartialEq)]
pub struct ExecOut {
    /// None when a signal ended it (or the time limit did).
    pub code: Option<i64>,
    pub stdout: Vec<u8>,
    pub stderr: String,
    pub timed_out: bool,
    /// More was written than the core kept (the first 8 MB): the output is cut (S14 review
    /// round 2: said so, never shown as complete).
    pub truncated: bool,
}

/// [`ExecOut`] of a `machine.exec` result.
pub fn exec_result(r: &Value) -> ExecOut {
    let b64 = |k: &str| -> Vec<u8> { r.get(k).and_then(Value::as_str).and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok()).unwrap_or_default() };
    ExecOut {
        code: r.get("code").or_else(|| r.get("exit_code")).and_then(Value::as_i64),
        stdout: b64("stdout"),
        stderr: String::from_utf8_lossy(&b64("stderr")).trim().to_owned(),
        timed_out: r.get("timed_out").and_then(Value::as_bool).unwrap_or(false),
        truncated: r.get("truncated").and_then(Value::as_bool).unwrap_or(false),
    }
}

/// Runs a fixed argv on a machine through the core.
pub async fn exec_full<C: CoreCalls>(core: &C, machine: Option<&str>, argv: Vec<String>, cwd: Option<&str>, timeout: u64) -> Result<ExecOut> {
    let r = core.rpc("machine.exec", json!({"argv": argv, "on": machine, "cwd": cwd, "timeout": timeout}), Duration::from_secs(timeout + 10)).await?;
    Ok(exec_result(&r))
}

/// Runs a fixed argv on a machine through the core; Ok((code, stdout, stderr)), code -1 when it
/// timed out or a signal ended it.
pub async fn exec<C: CoreCalls>(core: &C, machine: Option<&str>, argv: Vec<String>, cwd: Option<&str>, timeout: u64) -> Result<(i64, Vec<u8>, String)> {
    let o = exec_full(core, machine, argv, cwd, timeout).await?;
    Ok((o.code.unwrap_or(-1), o.stdout, o.stderr))
}

/// A script run that must exit 0: its stdout and whether the core cut it; one that timed out or
/// was ended by a signal is [`OutcomeUnknown`]; another exit is the script's last message line.
async fn script_cut<C: CoreCalls>(core: &C, machine: Option<&str>, argv: Vec<String>, timeout: u64) -> Result<(Vec<u8>, bool)> {
    let o = exec_full(core, machine, argv, None, timeout).await?;
    match o.code {
        _ if o.timed_out => Err(OutcomeUnknown("it did not finish in time on the machine; look before you try again".into()).into()),
        None => Err(OutcomeUnknown("it was ended on the machine before it finished; look before you try again".into()).into()),
        Some(0) => Ok((o.stdout, o.truncated)),
        Some(c) => Err(failed(c, &o.stderr)),
    }
}

/// [`script_cut`]'s stdout.
async fn script<C: CoreCalls>(core: &C, machine: Option<&str>, argv: Vec<String>, timeout: u64) -> Result<Vec<u8>> {
    Ok(script_cut(core, machine, argv, timeout).await?.0)
}

/// NUL-terminated records of an output; when the output was cut, its last record may be cut too
/// and is dropped (S14 review round 2).
fn nul_records(out: &[u8], truncated: bool) -> Vec<&[u8]> {
    let mut recs: Vec<&[u8]> = out.split(|b| *b == 0).collect();
    // The piece after the last NUL: empty when the output ended on a whole record.
    if truncated {
        recs.pop();
    }
    recs.into_iter().filter(|r| !r.is_empty()).collect()
}

fn sh(script: &str, args: &[&str]) -> Vec<String> {
    let mut v = vec!["sh".to_owned(), "-c".to_owned(), script.to_owned(), "sh".to_owned()];
    v.extend(args.iter().map(|s| s.to_string()));
    v
}

fn failed(code: i64, stderr: &str) -> anyhow::Error {
    anyhow!("{}", stderr.lines().last().filter(|l| !l.is_empty()).map(str::to_owned).unwrap_or_else(|| format!("failed ({code})")))
}

/// A folder's entries, and whether the listing was cut (the core keeps 8 MB of output).
pub async fn list<C: CoreCalls>(core: &C, root: &Root, path: &str) -> Result<(Vec<Entry>, bool)> {
    let (out, cut) = script_cut(core, root.machine.as_deref(), sh(BROWSE, &["list", &root.path, path]), 30).await?;
    Ok((parse_list(&out, cut), cut))
}

fn parse_list(out: &[u8], cut: bool) -> Vec<Entry> {
    let mut entries: Vec<Entry> = nul_records(out, cut)
        .into_iter()
        .filter_map(|rec| {
            let rec = String::from_utf8_lossy(rec);
            let mut it = rec.splitn(3, '\t');
            let kind = match it.next()? { "d" => "folder", "l" => "link", _ => "file" };
            let size = it.next()?.parse().unwrap_or(0);
            Some(Entry { kind, size, name: it.next()?.to_owned() })
        })
        .collect();
    entries.sort_by_key(|a| (a.kind != "folder", a.name.to_lowercase()));
    entries
}

pub async fn preview<C: CoreCalls>(core: &C, root: &Root, path: &str) -> Result<Vec<u8>> {
    let max = PREVIEW_MAX.to_string();
    script(core, root.machine.as_deref(), sh(BROWSE, &["read", &root.path, path, &max]), 30).await
}

/// An absolute `path` under `root`, relative to it (`/`-separated).
fn rel_to<'a>(root: &Root, path: &'a str) -> &'a str {
    let base = root.path.trim_end_matches('/');
    path.strip_prefix(base).unwrap_or(path).trim_start_matches('/')
}

/// The crate's rules for a write's path below the root (`rea_protocol::paths::check_write_path`:
/// no `.git` component in any spelling, no `HEAD` as its last name, no upload temporary mark).
pub fn check_write(root: &Root, path: &str) -> Result<()> {
    let rel = rel_to(root, path);
    if rel.is_empty() {
        return Ok(());
    }
    rea_protocol::paths::check_write_path(rel).map_err(|e| anyhow!("refused: {e}"))
}

/// Runs in the same `sh` before the desktop's REMOTE script (S14 review round 2, TM-19), on the
/// machine itself, with REMOTE's arguments (`$1` op, `$2` root, `$3` path, `$4` to, `$5` its url)
/// followed by `$6` the count of that machine's workspace roots and those roots:
/// - no folder above the root, the root, or any folder from the root down to the physical parent
///   of the path (and of `to` for rename/move) is a git directory (it holds `HEAD` or
///   `commondir`) or named `.git` (resolved physically: an in-root link into `.git` is caught);
/// - a rename, move or delete never takes a workspace root of that machine, or a folder holding
///   one (physically; moving a link itself moves no folder);
/// - S14 review round 3: a rename, move or delete never takes a git directory (a folder that holds
///   `HEAD` or `commondir`), and a duplicate never copies a folder that is or holds one (`find`,
///   not following links, any case): REMOTE's `cp -R` builds the copy at its final name, so a
///   copy of the person's `.bare` could be given a client's `config` before its `HEAD` arrived.
///
/// Exit 3 with "refused: ..." on stderr. REMOTE's own checks (inside the root, physical parent,
/// never overwrite) follow. Hub machines have no content-writing route, and these checks and the
/// change run one after the other in one script: a concurrent rename that swaps a folder for a
/// person's link between them is a residual risk there (open item 27).
pub const GUARD: &str = r#"
gdie() { printf '%s\n' "$*" >&2; exit 3; }
gphys() { (cd -P -- "$1" 2>/dev/null && pwd -P); }
gmark() { [ -e "$1/HEAD" ] || [ -L "$1/HEAD" ] || [ -e "$1/commondir" ] || [ -L "$1/commondir" ]; }
gdot() { case "$(printf '%s' "${1##*/}" | tr 'A-Z' 'a-z')" in .git|git~1) return 0;; esac; return 1; }
gin="refused: it is inside a git repository's own folder (one that holds HEAD, or .git): nothing in it is created, changed, moved or deleted from the Hub"
grt=$(gphys "${2%/}") || gdie "the workspace folder is missing"
ga=$grt
while :; do
  gmark "$ga" && gdie "$gin"
  [ "$ga" = / ] && break
  ga=${ga%/*}; [ -n "$ga" ] || ga=/
done
gchk() {
  [ -n "$1" ] || return 0
  gd=$(gphys "${1%/*}") || return 0
  case "$gd" in "$grt"|"$grt"/*) ;; *) return 0 ;; esac
  while [ "$gd" != "$grt" ]; do
    gdot "$gd" && gdie "$gin"
    gmark "$gd" && gdie "$gin"
    gd=${gd%/*}; [ -n "$gd" ] || gd=/
  done
}
gchk "$3"
case "$1" in rename|move) gchk "$4" ;; esac
gtake() {
  gt=$1; shift; shift 5
  gn=${1:-0}; shift || true
  while [ "$gn" -gt 0 ] && [ $# -gt 0 ]; do
    if gr=$(gphys "$1"); then
      case "$gr" in "$gt"|"$gt"/*) gdie "refused: a workspace folder of this machine, or a folder that holds one, is never moved or deleted from the Hub" ;; esac
    fi
    shift; gn=$((gn-1))
  done
}
case "$1" in rename|move|delete) if [ ! -L "$3" ] && gt=$(gphys "$3"); then gtake "$gt" "$@"; fi ;; esac
gholds() { [ -n "$(find "$1" \( -name '[Hh][Ee][Aa][Dd]' -o -name '[Cc][Oo][Mm][Mm][Oo][Nn][Dd][Ii][Rr]' \) -print 2>/dev/null | head -n 1)" ]; }
if [ ! -L "$3" ] && [ -d "$3" ]; then
  case "$1" in
    rename|move|delete) gmark "$3" && gdie "refused: it is a git repository's own folder (it holds HEAD): it is never renamed, moved or deleted from the Hub" ;;
    duplicate) gholds "$3" && gdie "refused: it is, or holds, a git repository's own folder (one that holds HEAD): it is never duplicated from the Hub; copy it on that machine" ;;
  esac
fi
"#;

/// [`GUARD`] then the desktop's REMOTE script, in one `sh`.
static GUARDED_REMOTE: LazyLock<String> = LazyLock::new(|| format!("set -eu\n{GUARD}\n{}", *REMOTE));

/// One Files change (new-file, new-folder, rename, move, duplicate, delete-to-trash) with the
/// desktop's script: never overwrites, trash instead of delete, physical-parent confinement.
/// Nothing in a git directory is ever created, changed, moved or deleted, no entry named `HEAD`
/// or holding an upload's temporary mark is created or renamed (S14 review rounds 1 and 2, TM-19:
/// git would trust a planted config or gitdir file, and a folder with `HEAD` is a repository),
/// and no workspace root of the machine (`roots`: every configured root, the machine's are used)
/// is moved or deleted ([`GUARD`]).
pub async fn change<C: CoreCalls>(core: &C, root: &Root, roots: &[Root], op: &str, path: &str, to: Option<&str>) -> Result<String> {
    if !["new-file", "new-folder", "rename", "move", "duplicate", "delete"].contains(&op) {
        bail!("unknown file operation");
    }
    if let Some(t) = to {
        root_for(std::slice::from_ref(root), root.machine.as_deref(), t)?;
    }
    if op != "new-file" && op != "new-folder" && path == root.path {
        bail!("refused: the workspace folder itself");
    }
    for p in std::iter::once(path).chain(to) {
        check_write(root, p)?;
    }
    let url = path.replace('%', "%25").replace(' ', "%20");
    let same: Vec<String> = roots.iter().filter(|r| r.machine == root.machine).map(|r| r.path.clone()).collect();
    let mut args: Vec<&str> = vec![op, &root.path, path, to.unwrap_or(""), &url];
    let n = same.len().to_string();
    args.push(&n);
    args.extend(same.iter().map(String::as_str));
    let out = script(core, root.machine.as_deref(), sh(&GUARDED_REMOTE, &args), 60).await?;
    Ok(match op {
        "duplicate" => String::from_utf8_lossy(&out).trim().to_owned(),
        _ => to.unwrap_or(path).to_owned(),
    })
}

// ---- Git: fixed commands, run where the repository is (only the root's own repository; external
// diff, textconv, fsmonitor and the pager switched off; hooks and filter drivers the person
// configured still run, and Files never writes into `.git`, so a client cannot plant one).

/// The git wrapper run on the machine that owns the repository: `$1` the root, `$2` `ro` or `rw`,
/// `$3` how many workspace roots of that machine follow (a linked worktree's or submodule's
/// repository must lie under one of them), those roots, then git's own arguments (see the module
/// doc). Exit 3: refused (its message on stderr).
pub const GIT: &str = r#"set -euf
root=$1; mode=$2; n=$3; shift 3
die() { printf '%s\n' "$*" >&2; exit 3; }
nr="not a git repository (only the workspace folder's own repository is used, never one around it or elsewhere)"
phys() { (cd -P -- "$1" 2>/dev/null && pwd -P); }
r=$(phys "$root") || die "the workspace folder is missing"
nl='
'
allowed=
while [ "$n" -gt 0 ]; do
  if a=$(phys "$1"); then allowed="$allowed$a$nl"; fi
  shift; n=$((n-1))
done
under() {
  ifs=$IFS; IFS=$nl
  for a in $allowed; do
    IFS=$ifs
    case "$1" in "$a"|"$a"/*) return 0;; esac
    [ "$a" = / ] && return 0
  done
  IFS=$ifs; return 1
}
for v in $(env | sed -n 's/^\(GIT_[A-Za-z0-9_]*\)=.*/\1/p'); do unset "$v" 2>/dev/null || true; done
p=${r%/*}; [ -n "$p" ] || p=/
GIT_CEILING_DIRECTORIES=$p GIT_TERMINAL_PROMPT=0 GIT_EDITOR=true GIT_SEQUENCE_EDITOR=true GIT_PAGER=cat LC_ALL=C
export GIT_CEILING_DIRECTORIES GIT_TERMINAL_PROMPT GIT_EDITOR GIT_SEQUENCE_EDITOR GIT_PAGER LC_ALL
if [ "$mode" = ro ]; then GIT_OPTIONAL_LOCKS=0; export GIT_OPTIONAL_LOCKS; fi
sb="-c safe.bareRepository=explicit"
[ "$(git -C "$r" $sb rev-parse --is-inside-work-tree 2>/dev/null)" = true ] || die "$nr"
t=$(git -C "$r" $sb rev-parse --show-toplevel 2>/dev/null) && t=$(phys "$t") || die "$nr"
[ "$t" = "$r" ] || die "$nr"
g=$(git -C "$r" $sb rev-parse --absolute-git-dir 2>/dev/null) && g=$(phys "$g") || die "$nr"
c=$(git -C "$r" $sb rev-parse --git-common-dir 2>/dev/null) || die "$nr"
case "$c" in /*) ;; *) c=$r/$c ;; esac
c=$(phys "$c") || die "$nr"
held() { [ -e "$1/HEAD" ] || [ -L "$1/HEAD" ]; }
if [ -d "$r/.git" ] && [ ! -L "$r/.git" ]; then
  [ "$g" = "$r/.git" ] || die "$nr"
  [ "$c" = "$g" ] || { under "$c" && held "$c"; } || die "$nr"
elif [ -f "$r/.git" ] && [ ! -L "$r/.git" ]; then
  under "$g" && under "$c" && held "$g" && held "$c" || die "$nr"
else
  die "$nr"
fi
GIT_DIR=$g GIT_WORK_TREE=$r
export GIT_DIR GIT_WORK_TREE
exec git -C "$r" -c core.fsmonitor=false -c core.pager=cat -c diff.external= -c core.quotePath=false -c color.ui=false -c safe.bareRepository=explicit --no-pager --literal-pathspecs "$@"
"#;

/// The wrapper's argv: the root, the mode, the workspace roots of the same machine, git's args.
fn git(root: &Root, roots: &[Root], read_only: bool, args: &[&str]) -> Vec<String> {
    let same: Vec<String> = roots.iter().filter(|r| r.machine == root.machine).map(|r| r.path.clone()).collect();
    let mut v = vec!["sh".to_owned(), "-c".to_owned(), GIT.to_owned(), "sh".to_owned(), root.path.clone(), if read_only { "ro" } else { "rw" }.to_owned(), same.len().to_string()];
    v.extend(same);
    v.extend(args.iter().map(|s| s.to_string()));
    v
}

/// A path inside the repository as git takes it: relative, no options, no `..`.
pub fn repo_path(p: &str) -> Result<&str> {
    if p.is_empty() || p.starts_with('-') || p.starts_with('/') || p.contains('\0') || p.split('/').any(|s| s == ".." || s.is_empty()) {
        bail!("refused: not a path inside the repository");
    }
    Ok(p)
}

/// git's output through the wrapper, and whether the core cut it (8 MB).
async fn run_git_cut<C: CoreCalls>(core: &C, root: &Root, roots: &[Root], read_only: bool, args: &[&str]) -> Result<(Vec<u8>, bool)> {
    script_cut(core, root.machine.as_deref(), git(root, roots, read_only, args), 60).await
}

async fn run_git<C: CoreCalls>(core: &C, root: &Root, roots: &[Root], read_only: bool, args: &[&str]) -> Result<String> {
    let (out, _) = run_git_cut(core, root, roots, read_only, args).await?;
    Ok(String::from_utf8_lossy(&out).into_owned())
}

/// `roots`: every configured workspace root (the wrapper keeps those of `root`'s machine).
pub async fn git_status<C: CoreCalls>(core: &C, root: &Root, roots: &[Root]) -> Result<Value> {
    let (out, cut) = run_git_cut(core, root, roots, true, &["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all"]).await?;
    Ok(parse_status(&out, cut))
}

/// `git status --porcelain=v2 -z` records: ordinary (1), renamed or copied (2, followed by the
/// original path), unmerged (u: a merge or rebase conflict) and untracked (?). `cut`: the core
/// kept only the first 8 MB (`truncated`; a last record that may be cut is dropped, and so is a
/// rename whose original path was cut off).
fn parse_status(out: &[u8], cut: bool) -> Value {
    let mut branch = Value::Null;
    let mut files = Vec::new();
    let recs: Vec<String> = nul_records(out, cut).into_iter().map(|r| String::from_utf8_lossy(r).into_owned()).collect();
    let mut recs = recs.iter().map(String::as_str).peekable();
    while let Some(r) = recs.next() {
        if let Some(b) = r.strip_prefix("# branch.head ") {
            branch = json!(b);
        } else if let Some(rest) = r.strip_prefix("1 ") {
            let f: Vec<&str> = rest.splitn(8, ' ').collect();
            if f.len() == 8 {
                files.push(json!({"path": f[7], "index": &f[0][0..1], "worktree": &f[0][1..2]}));
            }
        } else if let Some(rest) = r.strip_prefix("2 ") {
            let f: Vec<&str> = rest.splitn(9, ' ').collect();
            let Some(from) = recs.next() else { break };
            if f.len() == 9 {
                files.push(json!({"path": f[8], "from": from, "index": &f[0][0..1], "worktree": &f[0][1..2]}));
            }
        } else if let Some(rest) = r.strip_prefix("u ") {
            // u <XY> <sub> <m1> <m2> <m3> <mW> <h1> <h2> <h3> <path>
            let f: Vec<&str> = rest.splitn(10, ' ').collect();
            if f.len() == 10 {
                files.push(json!({"path": f[9], "index": &f[0][0..1], "worktree": &f[0][1..2], "unmerged": true}));
            }
        } else if let Some(p) = r.strip_prefix("? ") {
            files.push(json!({"path": p, "index": "?", "worktree": "?"}));
        }
    }
    json!({"branch": branch, "files": files, "truncated": cut})
}

/// A diff and whether the core cut it (8 MB).
pub async fn git_diff<C: CoreCalls>(core: &C, root: &Root, roots: &[Root], path: &str, staged: bool) -> Result<(String, bool)> {
    let p = repo_path(path)?;
    let mut args = vec!["diff", "--no-color", "--no-ext-diff", "--no-textconv"];
    if staged {
        args.push("--cached");
    }
    args.extend(["--", p]);
    let (out, cut) = run_git_cut(core, root, roots, true, &args).await?;
    Ok((String::from_utf8_lossy(&out).into_owned(), cut))
}

pub async fn git_stage<C: CoreCalls>(core: &C, root: &Root, roots: &[Root], path: &str, stage: bool) -> Result<()> {
    let p = repo_path(path)?;
    if stage {
        run_git(core, root, roots, false, &["add", "--", p]).await?;
    } else {
        run_git(core, root, roots, false, &["restore", "--staged", "--", p]).await?;
    }
    Ok(())
}

/// A commit of what is staged, only on the person's explicit action. Never pushes. The short
/// hash, or None when the commit ran but its hash could not be read afterwards (S14 review: the
/// commit happened; it is never reported as a failure).
pub async fn git_commit<C: CoreCalls>(core: &C, root: &Root, roots: &[Root], message: &str) -> Result<Option<String>> {
    if message.trim().is_empty() || message.len() > 10_000 || message.contains('\0') {
        bail!("Type a commit message");
    }
    run_git(core, root, roots, false, &["commit", "-q", "-m", message]).await?;
    Ok(run_git(core, root, roots, true, &["rev-parse", "--short", "HEAD"]).await.ok().map(|h| h.trim().to_owned()).filter(|h| !h.is_empty()))
}

pub async fn worktrees<C: CoreCalls>(core: &C, root: &Root, roots: &[Root]) -> Result<Vec<Value>> {
    let out = run_git(core, root, roots, true, &["worktree", "list", "--porcelain"]).await?;
    Ok(out
        .split("\n\n")
        .filter(|b| !b.trim().is_empty())
        .map(|b| {
            let get = |k: &str| b.lines().find_map(|l| l.strip_prefix(k)).map(str::to_owned);
            json!({"path": get("worktree "), "head": get("HEAD "), "branch": get("branch ").map(|b| b.trim_start_matches("refs/heads/").to_owned())})
        })
        .collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn status_lists_conflicts_as_unmerged() {
        let out = "# branch.head main\0u UU N... 100644 100644 100644 100644 aaaa bbbb cccc src/conflict.rs\x001 .M N... 100644 100644 100644 dddd eeee notes.md\0? new.txt\0";
        let v = parse_status(out.as_bytes(), false);
        assert_eq!(v["branch"], "main");
        let files = v["files"].as_array().unwrap();
        assert_eq!(files.len(), 3);
        assert_eq!(files[0]["path"], "src/conflict.rs");
        assert_eq!(files[0]["unmerged"], true);
        assert_eq!(files[0]["index"], "U");
        assert_eq!(files[1]["path"], "notes.md");
        assert!(files[1].get("unmerged").is_none());
        assert_eq!(files[2]["index"], "?");
    }

    #[test]
    fn the_remote_script_is_the_desktops_with_the_m06_symlink_fix() {
        assert!(REMOTE.starts_with("set -eu\n"));
        assert!(REMOTE.contains("pwd -P") && REMOTE.contains("linked folder outside"), "M06 physical-parent check present");
        assert!(!REMOTE.contains("\\${"), "JS escapes removed");
    }

    #[test]
    fn only_paths_in_configured_roots_pass() {
        let roots = crate::config::parse_roots("/srv/work,box:/home/rea/work").unwrap();
        assert!(root_for(&roots, None, "/srv/work/a.txt").is_ok());
        assert!(root_for(&roots, None, "/srv/work").is_ok());
        for bad in ["/srv/workshop/x", "/srv/work/../etc", "relative", "/etc/passwd", "/srv/work/./x"] {
            assert!(root_for(&roots, None, bad).is_err(), "{bad}");
        }
        assert!(root_for(&roots, Some("box"), "/home/rea/work/x").is_ok());
        assert!(root_for(&roots, None, "/home/rea/work/x").is_err(), "a remote root is not a local one");
        assert!(root_for(&roots, Some("other"), "/home/rea/work/x").is_err());
    }

    #[test]
    fn repository_paths_cannot_be_options_or_escape() {
        assert!(repo_path("src/main.rs").is_ok());
        for bad in ["-p", "--output=/tmp/x", "/etc/passwd", "../x", "a//b", ""] {
            assert!(repo_path(bad).is_err(), "{bad}");
        }
    }

    /// Runs the GIT wrapper with sh, as machine.exec does: root, mode, the machine's roots, args.
    #[cfg(unix)]
    fn wrapped(root: &std::path::Path, mode: &str, roots: &[&std::path::Path], args: &[&str], env: &[(&str, &str)]) -> std::process::Output {
        let mut c = std::process::Command::new("sh");
        c.args(["-c", GIT, "sh"]).arg(root).arg(mode).arg(roots.len().to_string()).args(roots).args(args);
        for (k, v) in env {
            c.env(k, v);
        }
        c.output().unwrap()
    }

    #[cfg(unix)]
    fn plain(dir: &std::path::Path, args: &[&str]) -> String {
        let o = std::process::Command::new("git").arg("-C").arg(dir).args(args).env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
        assert!(o.status.success(), "{args:?}: {}", String::from_utf8_lossy(&o.stderr));
        String::from_utf8_lossy(&o.stdout).into_owned()
    }

    #[cfg(unix)]
    fn repo(dir: &std::path::Path) {
        std::fs::create_dir_all(dir).unwrap();
        plain(dir, &["init", "-q", "-b", "main"]);
        for (k, v) in [("user.name", "S14"), ("user.email", "s14@example.invalid"), ("commit.gpgsign", "false"), ("core.hooksPath", "/dev/null")] {
            plain(dir, &["config", k, v]);
        }
    }

    /// S14: the M07 git path has the connector's hardening: a workspace inside a larger
    /// repository is not a repository, textconv and external diffs never run (with positive
    /// controls: plain git runs them), `GIT_DIR` from the core's environment is dropped,
    /// pathspecs are literal.
    #[cfg(unix)]
    #[test]
    fn the_git_wrapper_uses_only_the_root_itself_without_textconv_or_external_diff() {
        let base = std::env::temp_dir().join(format!("rea-gw-git-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(base.join("outer/inner")).unwrap();
        let base = std::fs::canonicalize(&base).unwrap();
        let outer = base.join("outer");
        repo(&outer);
        std::fs::write(outer.join("inner/a.bin"), "one\n").unwrap();
        std::fs::write(outer.join(".gitattributes"), "*.bin diff=evil\n").unwrap();
        let marker = base.join("textconv-ran");
        let ext = base.join("external-ran");
        plain(&outer, &["config", "diff.evil.textconv", &format!("touch {}; cat", marker.display())]);
        plain(&outer, &["config", "diff.external", &format!("sh -c 'touch {}' sh", ext.display())]);
        plain(&outer, &["add", "."]);
        plain(&outer, &["commit", "-q", "-m", "c1"]);
        std::fs::write(outer.join("inner/a.bin"), "two\n").unwrap();
        // The workspace inside the larger repository: not a repository here.
        let inner = outer.join("inner");
        let o = wrapped(&inner, "ro", &[&inner], &["status", "--porcelain=v2"], &[]);
        assert_eq!(o.status.code(), Some(3));
        assert!(String::from_utf8_lossy(&o.stderr).contains("not a git repository"));
        // GIT_DIR in the core's environment does not lead it there either.
        let o = wrapped(&inner, "ro", &[&inner], &["status", "--porcelain=v2"], &[("GIT_DIR", &outer.join(".git").to_string_lossy()), ("GIT_WORK_TREE", &outer.to_string_lossy())]);
        assert_eq!(o.status.code(), Some(3), "GIT_DIR dropped");
        // The repository itself: a diff with neither textconv nor the external diff.
        let o = wrapped(&outer, "ro", &[&outer], &["diff", "--no-color", "--no-ext-diff", "--no-textconv", "--", "inner/a.bin"], &[]);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        assert!(String::from_utf8_lossy(&o.stdout).contains("-one\n+two"));
        assert!(!marker.exists() && !ext.exists(), "no textconv or external diff ran");
        // The positive controls, each on its own (S14 review): plain git runs the textconv
        // driver without the external diff, and the external diff otherwise.
        let _ = std::process::Command::new("git").arg("-C").arg(&outer).args(["diff", "--no-ext-diff", "--", "inner/a.bin"]).output().unwrap();
        assert!(marker.exists() && !ext.exists(), "the textconv control is real");
        let _ = std::process::Command::new("git").arg("-C").arg(&outer).args(["diff", "--", "inner/a.bin"]).output().unwrap();
        assert!(ext.exists(), "the external-diff control is real");
        // Literal pathspecs: '*' is a name, not a glob.
        std::fs::write(outer.join("*"), "star").unwrap();
        assert!(wrapped(&outer, "rw", &[&outer], &["add", "--", "*"], &[]).status.success());
        assert_eq!(plain(&outer, &["diff", "--cached", "--name-only"]).trim(), "*");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// S14 review: the repository must be the root itself: a ':' in the parent's path (git splits
    /// GIT_CEILING_DIRECTORIES there and walks up), a planted `.git` file naming a repository
    /// elsewhere, or a `core.worktree` elsewhere are "not a git repository"; a linked worktree of
    /// a repository under that machine's roots works.
    #[cfg(unix)]
    #[test]
    fn the_git_wrapper_refuses_any_repository_but_the_roots_own() {
        let base = std::env::temp_dir().join(format!("rea-gw-git2-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let base = std::fs::canonicalize(&base).unwrap();
        // ':' in the parent.
        let outer = base.join("c:x/outer");
        repo(&outer);
        std::fs::create_dir_all(outer.join("inner")).unwrap();
        std::fs::write(outer.join("inner/i.txt"), "i\n").unwrap();
        plain(&outer, &["add", "."]);
        plain(&outer, &["commit", "-q", "-m", "outer"]);
        let inner = outer.join("inner");
        let o = std::process::Command::new("git").arg("-C").arg(&inner).args(["rev-parse", "--show-toplevel"]).env("GIT_CEILING_DIRECTORIES", &outer).output().unwrap();
        assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), outer.to_string_lossy(), "the control is real: the ceiling alone fails");
        let o = wrapped(&inner, "rw", &[&inner], &["commit", "-q", "--allow-empty", "-m", "never"], &[]);
        assert_eq!(o.status.code(), Some(3), "{}", String::from_utf8_lossy(&o.stderr));
        assert_eq!(plain(&outer, &["rev-list", "--count", "HEAD"]).trim(), "1");
        // A planted gitdir file.
        let secret = base.join("secret");
        repo(&secret);
        std::fs::write(secret.join("s.txt"), "TOPSECRET\n").unwrap();
        plain(&secret, &["add", "."]);
        plain(&secret, &["commit", "-q", "-m", "s"]);
        let ws = base.join("ws");
        std::fs::create_dir_all(&ws).unwrap();
        std::fs::write(ws.join(".git"), format!("gitdir: {}/.git\n", secret.display())).unwrap();
        assert!(plain(&ws, &["diff"]).contains("-TOPSECRET"), "the control is real");
        let o = wrapped(&ws, "ro", &[&ws], &["diff"], &[]);
        assert_eq!(o.status.code(), Some(3));
        assert!(!String::from_utf8_lossy(&o.stdout).contains("TOPSECRET"));
        // core.worktree elsewhere.
        let wtcfg = base.join("wtcfg");
        repo(&wtcfg);
        plain(&wtcfg, &["config", "core.worktree", &secret.to_string_lossy()]);
        assert_eq!(wrapped(&wtcfg, "ro", &[&wtcfg], &["status"], &[]).status.code(), Some(3));
        // core.worktree = the folder around the root: the git dir is `<root>/.git`, but git
        // would act on the parent's files.
        let wtp = base.join("wtp");
        let b = wtp.join("b");
        repo(&b);
        std::fs::write(wtp.join("parent.txt"), "parent\n").unwrap();
        plain(&b, &["config", "core.worktree", &wtp.to_string_lossy()]);
        assert_eq!(plain(&b, &["rev-parse", "--show-toplevel"]).trim(), wtp.to_string_lossy(), "the control is real");
        let o = wrapped(&b, "ro", &[&b], &["status", "--porcelain=v2", "--untracked-files=all"], &[]);
        assert_eq!(o.status.code(), Some(3), "{}", String::from_utf8_lossy(&o.stdout));
        // A linked worktree: its repository must be under the machine's roots.
        let main = base.join("main");
        repo(&main);
        std::fs::write(main.join("m.txt"), "m\n").unwrap();
        plain(&main, &["add", "."]);
        plain(&main, &["commit", "-q", "-m", "m"]);
        let wt = base.join("wt");
        plain(&main, &["worktree", "add", "-q", "-b", "feature", &wt.to_string_lossy()]);
        assert_eq!(wrapped(&wt, "ro", &[&wt], &["status"], &[]).status.code(), Some(3), "its repository is not a root");
        let o = wrapped(&wt, "ro", &[&wt, &main], &["status", "--porcelain=v2", "--branch"], &[]);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        assert!(String::from_utf8_lossy(&o.stdout).contains("# branch.head feature"));
        // The root's own repository works, of course.
        assert!(wrapped(&main, "ro", &[&main], &["status"], &[]).status.success());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// S14 review round 2: the core keeps 8 MB of output and says `truncated`: a listing or a
    /// status says so too and drops its last record, which may be cut; a complete output keeps
    /// every record.
    #[test]
    fn cut_outputs_say_so_and_drop_their_last_record() {
        let r = exec_result(&json!({"code": 0, "stdout": "", "stderr": "", "truncated": true, "timed_out": false, "ms": 3}));
        assert!(r.truncated);
        assert!(!exec_result(&json!({"code": 0, "stdout": ""})).truncated);
        let list = b"f\t1\ta.txt\0d\t0\tdir\0f\t9\tpart";
        let names = |v: Vec<Entry>| v.into_iter().map(|e| e.name).collect::<Vec<_>>();
        assert_eq!(names(parse_list(list, true)), vec!["dir", "a.txt"]);
        assert_eq!(names(parse_list(b"f\t1\ta.txt\0d\t0\tdir\0", false)), vec!["dir", "a.txt"]);
        // Cut exactly after a record: nothing is lost.
        assert_eq!(names(parse_list(b"f\t1\ta.txt\0d\t0\tdir\0", true)), vec!["dir", "a.txt"]);
        let status = b"# branch.head main\0? one.txt\0? two-cut";
        let v = parse_status(status, true);
        assert_eq!((v["truncated"].as_bool(), v["files"].as_array().unwrap().len()), (Some(true), 1), "{v}");
        let v = parse_status(b"# branch.head main\0? one.txt\x002 R. N... 100644 100644 100644 aaaa bbbb R100 new.txt\0", true);
        assert_eq!(v["files"].as_array().unwrap().len(), 1, "a rename whose original path was cut is dropped: {v}");
        let v = parse_status(b"? one.txt\0? two.txt\0", false);
        assert_eq!((v["truncated"].as_bool(), v["files"].as_array().unwrap().len()), (Some(false), 2));
    }

    /// Runs [`GUARDED_REMOTE`] (or REMOTE alone, the control) with sh, as machine.exec does:
    /// op, root, path, to, url, then the machine's roots.
    #[cfg(unix)]
    fn guarded(script: &str, op: &str, root: &std::path::Path, path: &std::path::Path, to: Option<&std::path::Path>, roots: &[&std::path::Path], trash: &std::path::Path) -> std::process::Output {
        let mut c = std::process::Command::new("sh");
        let to = to.map(|t| t.to_string_lossy().into_owned()).unwrap_or_default();
        c.args(["-c", script, "sh", op]).arg(root).arg(path).arg(&to).arg(path).arg(roots.len().to_string()).args(roots).env("XDG_DATA_HOME", trash);
        c.output().unwrap()
    }

    /// S14 review round 2: on Hub machines too, no change reaches a git directory: not through an
    /// in-root link into `.git`, not inside a folder that holds `HEAD` (a `.bare` repository),
    /// not in a root that lies inside one; and no workspace root (or a folder holding one) is
    /// moved or deleted. Each with its control: the desktop's REMOTE script alone does it.
    #[cfg(unix)]
    #[test]
    fn the_guard_keeps_changes_out_of_git_directories_and_workspace_roots() {
        let base = std::env::temp_dir().join(format!("rea-gw-guard-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let base = std::fs::canonicalize(&base).unwrap();
        let (ws, trash) = (base.join("ws"), base.join("data"));
        repo(&ws);
        std::fs::create_dir_all(&trash).unwrap();
        std::os::unix::fs::symlink(".git", ws.join("g")).unwrap();
        let bare = ws.join(".bare");
        std::fs::create_dir_all(bare.join("objects")).unwrap();
        std::fs::create_dir_all(bare.join("refs")).unwrap();
        std::fs::write(bare.join("HEAD"), "ref: refs/heads/main\n").unwrap();
        std::fs::write(bare.join("config"), "[core]\n").unwrap();
        let inner = ws.join("a/repo");
        std::fs::create_dir_all(&inner).unwrap();
        let reset = |names: &[&str]| {
            for n in names {
                std::fs::write(ws.join(n), n).unwrap();
            }
        };
        reset(&["a.txt", "b.txt", "c.txt"]);
        let roots = [ws.as_path(), inner.as_path()];
        let g = |op: &str, path: &str, to: Option<&str>| guarded(&GUARDED_REMOTE, op, &ws, &ws.join(path), to.map(|t| ws.join(t)).as_deref(), &roots, &trash);
        let plain = |op: &str, path: &str, to: Option<&str>| guarded(&REMOTE, op, &ws, &ws.join(path), to.map(|t| ws.join(t)).as_deref(), &roots, &trash);
        let refused = |o: &std::process::Output| o.status.code() == Some(3) && String::from_utf8_lossy(&o.stderr).contains("refused");
        // Through the link into .git, into .bare, and taking a workspace root or its folder.
        for (op, path, to) in [
            ("move", "a.txt", Some("g/a.txt")),
            ("new-file", "g/planted", None),
            ("rename", ".bare/config", Some(".bare/config.old")),
            ("new-file", ".bare/x", None),
            ("move", "b.txt", Some(".bare/b.txt")),
            ("delete", ".bare/config", None),
            ("duplicate", ".bare/config", None),
            ("rename", "a", Some("b")),
            ("move", "a/repo", Some("repo")),
            ("delete", "a", None),
            ("delete", "a/repo", None),
        ] {
            let o = g(op, path, to);
            assert!(refused(&o), "{op} {path}: {:?} {}", o.status.code(), String::from_utf8_lossy(&o.stderr));
        }
        assert!(ws.join("a.txt").is_file() && ws.join("b.txt").is_file() && !ws.join(".git/a.txt").exists() && !ws.join(".git/planted").exists());
        assert_eq!(std::fs::read_to_string(bare.join("config")).unwrap(), "[core]\n");
        assert!(inner.is_dir());
        // Other changes still work.
        assert!(g("new-file", "n.txt", None).status.success() && ws.join("n.txt").is_file());
        assert!(g("rename", "n.txt", Some("m.txt")).status.success() && ws.join("m.txt").is_file());
        assert!(g("delete", "m.txt", None).status.success() && !ws.join("m.txt").exists());
        // The controls: the desktop's script alone does each.
        assert!(plain("move", "a.txt", Some("g/a.txt")).status.success() && ws.join(".git/a.txt").is_file(), "the link route is real");
        assert!(plain("move", "b.txt", Some(".bare/b.txt")).status.success() && bare.join("b.txt").is_file(), "writing into .bare is real");
        assert!(plain("rename", "a", Some("b")).status.success() && ws.join("b/repo").is_dir(), "moving a root's folder is real");
        // A root inside a git directory: nothing in it is written.
        let hooks = bare.join("hooks");
        std::fs::create_dir_all(&hooks).unwrap();
        let o = guarded(&GUARDED_REMOTE, "new-file", &hooks, &hooks.join("pre-commit"), None, &[&hooks], &trash);
        assert!(refused(&o) && !hooks.join("pre-commit").exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// S14 review round 3: on Hub machines too, a duplicate never copies a folder that is or holds
    /// a git directory (REMOTE's `cp -R` builds the copy at its final name, where a client's
    /// rename could add its own `config` before `HEAD` arrived), and a git directory is never
    /// renamed, moved or deleted. The control: REMOTE alone copies and moves it.
    #[cfg(unix)]
    #[test]
    fn the_guard_never_copies_or_moves_a_git_directory() {
        let base = std::env::temp_dir().join(format!("rea-gw-dupgit-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let base = std::fs::canonicalize(&base).unwrap();
        let (ws, trash) = (base.join("ws"), base.join("data"));
        std::fs::create_dir_all(&trash).unwrap();
        for (bare, marker) in [(ws.join(".bare"), "HEAD"), (ws.join("proj/deeper/inner.git"), "HEAD"), (ws.join("wt.git"), "commondir")] {
            std::fs::create_dir_all(bare.join("objects")).unwrap();
            std::fs::write(bare.join(marker), "ref: refs/heads/main\n").unwrap();
            std::fs::write(bare.join("config"), "[core]\n").unwrap();
        }
        std::fs::create_dir_all(ws.join("plain")).unwrap();
        std::fs::write(ws.join("plain/HEAD.txt"), "just a file\n").unwrap();
        let roots = [ws.as_path()];
        let g = |op: &str, path: &str, to: Option<&str>| guarded(&GUARDED_REMOTE, op, &ws, &ws.join(path), to.map(|t| ws.join(t)).as_deref(), &roots, &trash);
        let plain = |op: &str, path: &str, to: Option<&str>| guarded(&REMOTE, op, &ws, &ws.join(path), to.map(|t| ws.join(t)).as_deref(), &roots, &trash);
        let refused = |o: &std::process::Output, why: &str| o.status.code() == Some(3) && String::from_utf8_lossy(&o.stderr).contains(why);
        for (op, path, to) in [("duplicate", ".bare", None), ("duplicate", "proj", None), ("duplicate", "wt.git", None)] {
            let o = g(op, path, to);
            assert!(refused(&o, "never duplicated"), "{op} {path}: {:?} {}", o.status.code(), String::from_utf8_lossy(&o.stderr));
        }
        for (op, path, to) in [("rename", ".bare", Some(".bare.orig")), ("move", ".bare", Some("plain/.bare")), ("delete", ".bare", None), ("rename", "wt.git", Some("x.git")), ("delete", "proj/deeper/inner.git", None)] {
            let o = g(op, path, to);
            assert!(refused(&o, "never renamed, moved or deleted"), "{op} {path}: {:?} {}", o.status.code(), String::from_utf8_lossy(&o.stderr));
        }
        assert!(!ws.join(".bare copy").exists() && !ws.join("proj copy").exists() && !ws.join("wt.git copy").exists() && ws.join(".bare/HEAD").is_file() && ws.join("wt.git/commondir").is_file());
        // Other folders still copy and move, a folder holding a repository moves as a whole.
        let o = g("duplicate", "plain", None);
        assert!(o.status.success() && ws.join("plain copy/HEAD.txt").is_file(), "{}", String::from_utf8_lossy(&o.stderr));
        assert!(g("rename", "proj", Some("proj2")).status.success() && ws.join("proj2/deeper/inner.git/HEAD").is_file());
        // The controls: the desktop's script alone copies and moves a git directory.
        assert!(plain("duplicate", ".bare", None).status.success() && ws.join(".bare copy/HEAD").is_file(), "the copy route is real");
        assert!(plain("rename", ".bare", Some(".bare.orig")).status.success() && ws.join(".bare.orig/HEAD").is_file(), "the rename route is real");
        let _ = std::fs::remove_dir_all(&base);
    }

    /// S14 review round 2: the wrapper runs git on exactly the repository it checked
    /// (`GIT_DIR` = the checked git dir: no discovery again), with `safe.bareRepository=explicit`;
    /// a `.bare` layout (`.git: gitdir: ./.bare`) works since `.bare` holds HEAD.
    #[cfg(unix)]
    #[test]
    fn the_git_wrapper_pins_the_checked_repository() {
        let base = std::env::temp_dir().join(format!("rea-gw-git3-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(&base).unwrap();
        let base = std::fs::canonicalize(&base).unwrap();
        let ws = base.join("ws");
        repo(&ws);
        std::fs::write(ws.join("a.txt"), "a\n").unwrap();
        plain(&ws, &["add", "a.txt"]);
        plain(&ws, &["commit", "-q", "-m", "c1"]);
        let o = wrapped(&ws, "ro", &[&ws], &["rev-parse", "--git-dir"], &[]);
        assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
        assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), ws.join(".git").to_string_lossy(), "the checked git dir, named");
        assert!(plain(&ws, &["rev-parse", "--git-dir"]).trim() == ".git", "the control: discovery names it relatively");
        assert!(GIT.contains("safe.bareRepository=explicit") && GIT.contains("export GIT_DIR GIT_WORK_TREE"));
        // The `.bare` layout.
        let one = base.join("one");
        std::fs::create_dir_all(&one).unwrap();
        plain(&one, &["clone", "-q", "--bare", &ws.to_string_lossy(), ".bare"]);
        std::fs::write(one.join(".git"), "gitdir: ./.bare\n").unwrap();
        plain(&one, &["config", "core.bare", "false"]);
        plain(&one, &["reset", "-q", "--hard"]);
        let o = wrapped(&one, "ro", &[&one], &["status", "--porcelain=v2", "--branch"], &[]);
        assert!(o.status.success() && String::from_utf8_lossy(&o.stdout).contains("# branch.head main"), "{}", String::from_utf8_lossy(&o.stderr));
        let _ = std::fs::remove_dir_all(&base);
    }

    #[test]
    fn git_folder_paths_are_found_below_the_root() {
        let root = Root { machine: None, path: "/srv/work".into() };
        for bad in ["/srv/work/.git", "/srv/work/.git/config", "/srv/work/a/.GIT/x", "/srv/work/git~1", "/srv/work/HEAD", "/srv/work/a/head", "/srv/work/.x.rea-upload-tr_1", "/srv/work/commondir", "/srv/work/a/CommonDir", "/srv/work/.y.rea-dup-0a/z"] {
            assert!(check_write(&root, bad).is_err(), "{bad}");
        }
        for ok in ["/srv/work", "/srv/work/.gitignore", "/srv/work/a/.github/x", "/srv/work/HEAD/x", "/srv/work/heads"] {
            assert!(check_write(&root, ok).is_ok(), "{ok}");
        }
        assert!(check_write(&Root { machine: None, path: "/home/u/.git-stuff/w".into() }, "/home/u/.git-stuff/w/a").is_ok());
    }

    /// S14 review: a program the core ended at its time limit, or a signal, is no plain failure.
    #[test]
    fn exec_results_say_when_the_time_ran_out() {
        let r = exec_result(&json!({"code": null, "stdout": "", "stderr": "", "truncated": false, "timed_out": true, "ms": 60000}));
        assert_eq!((r.code, r.timed_out), (None, true));
        let r = exec_result(&json!({"code": 0, "stdout": "aGk=", "stderr": "", "truncated": false, "timed_out": false, "ms": 3}));
        assert_eq!((r.code, r.stdout.as_slice(), r.timed_out), (Some(0), &b"hi"[..], false));
    }

    #[cfg(unix)]
    #[test]
    fn browse_refuses_symlinked_folders_out_of_the_root() {
        // Runs the BROWSE script itself with sh, as machine.exec does.
        let base = std::env::temp_dir().join(format!("rea-gw-browse-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&base);
        let (root, outside) = (base.join("ws"), base.join("outside"));
        std::fs::create_dir_all(&root).unwrap();
        std::fs::create_dir_all(&outside).unwrap();
        std::fs::write(outside.join("secret"), "s").unwrap();
        std::fs::write(root.join("ok.txt"), "hello").unwrap();
        std::os::unix::fs::symlink(&outside, root.join("link")).unwrap();
        let run = |args: &[&str]| std::process::Command::new("sh").args(["-c", BROWSE, "sh"]).args(args).output().unwrap();
        let r = root.to_str().unwrap();
        let ok = run(&["list", r, r]);
        assert!(ok.status.success());
        assert!(String::from_utf8_lossy(&ok.stdout).contains("f\t5\tok.txt"));
        let esc = run(&["list", r, &format!("{r}/link")]);
        assert_eq!(esc.status.code(), Some(3));
        let read = run(&["read", r, &format!("{r}/link/secret"), "100"]);
        assert_eq!(read.status.code(), Some(3));
        assert!(read.stdout.is_empty());
        let _ = std::fs::remove_dir_all(base);
    }
}
