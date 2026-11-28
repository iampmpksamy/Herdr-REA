//! Files and Git for the browser, inside the configured workspace roots only. Every operation is
//! a fixed program run through herdr-core's `machine.exec` (argv, no shell parsing of names) on
//! the machine that owns the files, so confinement is enforced there, not only in the gateway.
//! File changes use the desktop's own hardened remote script (defaults/mods/files/ops.js REMOTE).

use crate::config::Root;
use crate::core::Core;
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

/// Runs a fixed argv on a machine through the core; Ok((code, stdout, stderr)).
pub async fn exec(core: &Core, machine: Option<&str>, argv: Vec<String>, cwd: Option<&str>, timeout: u64) -> Result<(i64, Vec<u8>, String)> {
    let r = core
        .call("machine.exec", json!({"argv": argv, "on": machine, "cwd": cwd, "timeout": timeout}), Duration::from_secs(timeout + 10))
        .await?;
    let b64 = |k: &str| -> Vec<u8> {
        r.get(k).and_then(Value::as_str).and_then(|s| base64::engine::general_purpose::STANDARD.decode(s).ok()).unwrap_or_default()
    };
    let code = r.get("code").or_else(|| r.get("exit_code")).and_then(Value::as_i64).unwrap_or(-1);
    Ok((code, b64("stdout"), String::from_utf8_lossy(&b64("stderr")).trim().to_owned()))
}

fn sh(script: &str, args: &[&str]) -> Vec<String> {
    let mut v = vec!["sh".to_owned(), "-c".to_owned(), script.to_owned(), "sh".to_owned()];
    v.extend(args.iter().map(|s| s.to_string()));
    v
}

fn failed(code: i64, stderr: &str) -> anyhow::Error {
    anyhow!("{}", stderr.lines().last().filter(|l| !l.is_empty()).map(str::to_owned).unwrap_or_else(|| format!("failed ({code})")))
}

pub async fn list(core: &Core, root: &Root, path: &str) -> Result<Vec<Entry>> {
    let (code, out, err) = exec(core, root.machine.as_deref(), sh(BROWSE, &["list", &root.path, path]), None, 30).await?;
    if code != 0 {
        return Err(failed(code, &err));
    }
    let mut entries: Vec<Entry> = out
        .split(|b| *b == 0)
        .filter(|r| !r.is_empty())
        .filter_map(|rec| {
            let rec = String::from_utf8_lossy(rec);
            let mut it = rec.splitn(3, '\t');
            let kind = match it.next()? { "d" => "folder", "l" => "link", _ => "file" };
            let size = it.next()?.parse().unwrap_or(0);
            Some(Entry { kind, size, name: it.next()?.to_owned() })
        })
        .collect();
    entries.sort_by(|a, b| (a.kind != "folder", a.name.to_lowercase()).cmp(&(b.kind != "folder", b.name.to_lowercase())));
    Ok(entries)
}

pub async fn preview(core: &Core, root: &Root, path: &str) -> Result<Vec<u8>> {
    let max = PREVIEW_MAX.to_string();
    let (code, out, err) = exec(core, root.machine.as_deref(), sh(BROWSE, &["read", &root.path, path, &max]), None, 30).await?;
    if code != 0 {
        return Err(failed(code, &err));
    }
    Ok(out)
}

/// One Files change (new-file, new-folder, rename, move, duplicate, delete-to-trash) with the
/// desktop's script: never overwrites, trash instead of delete, physical-parent confinement.
pub async fn change(core: &Core, root: &Root, op: &str, path: &str, to: Option<&str>) -> Result<String> {
    if !["new-file", "new-folder", "rename", "move", "duplicate", "delete"].contains(&op) {
        bail!("unknown file operation");
    }
    if let Some(t) = to {
        root_for(std::slice::from_ref(root), root.machine.as_deref(), t)?;
    }
    if op != "new-file" && op != "new-folder" && path == root.path {
        bail!("refused: the workspace folder itself");
    }
    let url = path.replace('%', "%25").replace(' ', "%20");
    let (code, out, err) = exec(core, root.machine.as_deref(), sh(&REMOTE, &[op, &root.path, path, to.unwrap_or(""), &url]), None, 60).await?;
    if code != 0 {
        return Err(failed(code, &err));
    }
    Ok(match op {
        "duplicate" => String::from_utf8_lossy(&out).trim().to_owned(),
        _ => to.unwrap_or(path).to_owned(),
    })
}

// ---- Git: fixed commands, run where the repository is, with repo-config execution switched off.

fn git(root: &Root, args: &[&str]) -> Vec<String> {
    let mut v: Vec<String> = ["git", "-C", root.path.as_str(), "-c", "core.fsmonitor=false", "-c", "core.pager=cat", "-c", "diff.external=", "--no-pager"]
        .iter()
        .map(|s| s.to_string())
        .collect();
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

async fn run_git(core: &Core, root: &Root, args: &[&str]) -> Result<String> {
    let (code, out, err) = exec(core, root.machine.as_deref(), git(root, args), None, 60).await?;
    if code != 0 {
        return Err(failed(code, &err));
    }
    Ok(String::from_utf8_lossy(&out).into_owned())
}

pub async fn git_status(core: &Core, root: &Root) -> Result<Value> {
    let out = run_git(core, root, &["status", "--porcelain=v2", "--branch", "-z", "--untracked-files=all"]).await?;
    Ok(parse_status(&out))
}

/// `git status --porcelain=v2 -z` records: ordinary (1), renamed or copied (2, followed by the
/// original path), unmerged (u: a merge or rebase conflict) and untracked (?).
fn parse_status(out: &str) -> Value {
    let mut branch = Value::Null;
    let mut files = Vec::new();
    let mut recs = out.split('\0').peekable();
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
            let from = recs.next().unwrap_or_default();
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
    json!({"branch": branch, "files": files})
}

pub async fn git_diff(core: &Core, root: &Root, path: &str, staged: bool) -> Result<String> {
    let p = repo_path(path)?;
    let mut args = vec!["diff", "--no-color", "--no-ext-diff"];
    if staged {
        args.push("--cached");
    }
    args.extend(["--", p]);
    run_git(core, root, &args).await
}

pub async fn git_stage(core: &Core, root: &Root, path: &str, stage: bool) -> Result<()> {
    let p = repo_path(path)?;
    if stage { run_git(core, root, &["add", "--", p]).await?; } else { run_git(core, root, &["restore", "--staged", "--", p]).await?; }
    Ok(())
}

/// A commit of what is staged, only on the person's explicit action. Never pushes.
pub async fn git_commit(core: &Core, root: &Root, message: &str) -> Result<String> {
    if message.trim().is_empty() || message.len() > 10_000 || message.contains('\0') {
        bail!("Type a commit message");
    }
    run_git(core, root, &["commit", "-m", message]).await?;
    Ok(run_git(core, root, &["rev-parse", "--short", "HEAD"]).await?.trim().to_owned())
}

pub async fn worktrees(core: &Core, root: &Root) -> Result<Vec<Value>> {
    let out = run_git(core, root, &["worktree", "list", "--porcelain"]).await?;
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
        let out = "# branch.head main\0u UU N... 100644 100644 100644 100644 aaaa bbbb cccc src/conflict.rs\01 .M N... 100644 100644 100644 dddd eeee notes.md\0? new.txt\0";
        let v = parse_status(out);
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
