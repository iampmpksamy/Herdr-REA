//! S14 review round 4, findings 1 and 2, end to end under a stand-in home folder: this binary's
//! one test sets `HOME` (and the XDG folders) before anything else runs, so the connector's own
//! [`files::Private::new`], its git and its agents check all use that home, never the person's.
//!
//! - finding 1: the common recipe `[includeIf "gitdir:~/work/"] path = ~/work/.gitconfig` with
//!   `~/work` and `~/work/proj` shared: the included file is never created, uploaded, renamed over
//!   or trashed through Files, so `git.status` and `git.stage` with a client's `.gitattributes`
//!   run nothing. The positive control: the same include planted locally runs its filter through
//!   the connector's own git command on a status (a read op).
//! - finding 2: a shared home folder with Files on and `start` off: the login shell's startup
//!   files are never written, and `agents.detect` runs no shell at all. The control: with `start`
//!   on, `agents.detect` runs the login shell, which reads the file the person wrote.
#![cfg(target_os = "linux")]

mod common;

use common::*;
use herdr_rea_connector::files::{self, Transfers};
use herdr_rea_connector::{agents, git, paths};
use rea_protocol::wire_connector::{FilesParams, GitParams, LocalPolicy, Root};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

const CLIENT: &str = "cl_01hzx4mmq2k7d9f3b8c6v5n4r2";

fn sh_git(dir: &Path, args: &[&str]) {
    let o = Command::new("git").arg("-C").arg(dir).args(args).output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
}

fn fp(root: &str, path: &str, to: Option<&str>) -> FilesParams {
    FilesParams { root: root.into(), path: path.into(), to: to.map(str::to_owned), transfer: None, offset: None, data: None }
}

fn refused(r: &Result<Value, files::Fail>, why: &str) -> bool {
    matches!(r, Err(f) if f.refused && f.message.contains(why))
}

/// S14 narrowing: a dotfile or dot-folder is refused first, as a protected path.
fn prot(r: &Result<Value, files::Fail>) -> bool {
    matches!(r, Err(f) if f.refused && f.code.as_str() == "protected_path")
}

/// An upload of `bytes` to `path` (begin, one chunk, finish).
fn upload(policy: &LocalPolicy, transfers: &Transfers, app_home: &Path, root: &str, path: &str, bytes: &[u8]) -> Result<Value, files::Fail> {
    let v = files::run("write_begin", &fp(root, path, None), policy, transfers, CLIENT, app_home)?;
    let mut p = fp(root, path, None);
    p.transfer = v["transfer"].as_str().map(str::to_owned);
    p.offset = Some(0);
    p.data = Some(rea_protocol::ids::b64u_encode(bytes));
    files::run("write_chunk", &p, policy, transfers, CLIENT, app_home)?;
    p.data = None;
    files::run("write_finish", &p, policy, transfers, CLIENT, app_home)
}

fn gp(root: &str) -> GitParams {
    GitParams { root: root.into(), paths: None, message: None, name: None, base: None, path: None, staged: None }
}

async fn planted_includes_never_reach_git(base: &Path, home: &Path) {
    let work = home.join("work");
    let proj = work.join("proj");
    std::fs::create_dir_all(&proj).unwrap();
    sh_git(&proj, &["init", "-q", "-b", "main"]);
    for (k, v) in [("user.name", "S14"), ("user.email", "s14@example.invalid"), ("commit.gpgsign", "false")] {
        sh_git(&proj, &["config", k, v]);
    }
    std::fs::write(proj.join("data.txt"), "one\n").unwrap();
    sh_git(&proj, &["add", "data.txt"]);
    sh_git(&proj, &["commit", "-q", "-m", "first"]);
    // The person's global config: the common recipe for work repositories.
    std::fs::write(home.join(".gitconfig"), "[includeIf \"gitdir:~/work/\"]\n\tpath = ~/work/.gitconfig\n").unwrap();
    let marker = base.join("filter-ran");
    let planted = format!("[filter \"x\"]\n\tclean = touch {} && cat\n", marker.display());
    // The positive control: planted locally, the connector's own git command runs the filter on a
    // status (the file was rewritten with the same size since its commit, so git reads it through
    // the clean filter to compare).
    std::fs::write(work.join(".gitconfig"), &planted).unwrap();
    std::fs::write(proj.join(".gitattributes"), "* filter=x\n").unwrap();
    std::fs::write(proj.join("data.txt"), "two\n").unwrap();
    let o = git::run(&proj, &["status", "--porcelain=v2"], true).await.unwrap();
    assert!(o.ok && marker.exists(), "the control: the included file's filter runs on a status ({})", o.stderr);
    std::fs::remove_file(&marker).unwrap();
    std::fs::remove_file(work.join(".gitconfig")).unwrap();
    std::fs::remove_file(proj.join(".gitattributes")).unwrap();
    // Through Files, with ~/work and ~/work/proj shared, Files and Git on.
    let mut policy = LocalPolicy::default();
    policy.capabilities.files = true;
    policy.capabilities.git = true;
    // S14 narrowing: the stage below is a git write.
    policy.capabilities.git_write = true;
    policy.roots = vec![
        Root { id: "work".into(), label: "Work".into(), path: work.to_string_lossy().into_owned() },
        Root { id: "proj".into(), label: "Proj".into(), path: proj.to_string_lossy().into_owned() },
    ];
    let transfers = Transfers::new();
    let app_home = base.join("apphome");
    std::fs::write(work.join("y.txt"), &planted).unwrap();
    let tries = [
        files::run("create", &fp("work", ".gitconfig", None), &policy, &transfers, CLIENT, &app_home),
        upload(&policy, &transfers, &app_home, "work", ".gitconfig", planted.as_bytes()),
        files::run("rename", &fp("work", "y.txt", Some(".gitconfig")), &policy, &transfers, CLIENT, &app_home),
        files::run("move", &fp("work", "y.txt", Some(".gitconfig")), &policy, &transfers, CLIENT, &app_home),
    ];
    for (i, r) in tries.iter().enumerate() {
        assert!(refused(r, "git's own settings") || prot(r), "{i}: {r:?}");
    }
    // Once the person made it: never renamed away or trashed (to put another under its name).
    std::fs::write(work.join(".gitconfig"), "[user]\n\tname = P\n").unwrap();
    for r in [files::run("trash", &fp("work", ".gitconfig", None), &policy, &transfers, CLIENT, &app_home), files::run("rename", &fp("work", ".gitconfig", Some("old")), &policy, &transfers, CLIENT, &app_home)] {
        assert!(refused(&r, "git's own settings") || prot(&r), "{r:?}");
    }
    assert_eq!(std::fs::read_to_string(work.join(".gitconfig")).unwrap(), "[user]\n\tname = P\n");
    std::fs::remove_file(work.join(".gitconfig")).unwrap();
    // S14 narrowing: `.gitattributes` is no longer the client's to write; put there by the person,
    // with no driver planted it runs nothing.
    assert!(prot(&upload(&policy, &transfers, &app_home, "proj", ".gitattributes", b"* filter=x\n")));
    std::fs::write(proj.join(".gitattributes"), "* filter=x\n").unwrap();
    let status = git::execute("status", &gp("proj"), &policy, &app_home).await.unwrap();
    assert!(status["files"].as_array().unwrap().iter().any(|f| f["path"] == "data.txt"), "{status}");
    let mut stage = gp("proj");
    stage.paths = Some(vec!["data.txt".into(), ".gitattributes".into()]);
    git::execute("stage", &stage, &policy, &app_home).await.unwrap();
    let mut diff = gp("proj");
    diff.staged = Some(true);
    git::execute("diff", &diff, &policy, &app_home).await.unwrap();
    assert!(!marker.exists(), "git.status, git.stage and git.diff ran no planted filter");
    assert!(!work.join(".gitconfig").exists());
}

async fn startup_files_never_run_on_demand(base: &Path, home: &Path) {
    let marker = base.join("profile-ran");
    // The person's own login file (as they wrote it).
    std::fs::write(home.join(".bash_profile"), format!("touch {}\n", marker.display())).unwrap();
    std::fs::write(home.join("x.txt"), "touch /tmp/never\n").unwrap();
    let shell_env = || vec![("HOME".into(), home.as_os_str().to_owned()), ("SHELL".into(), "/bin/bash".into()), ("PATH".into(), "/usr/bin:/bin".into()), ("ENV".into(), std::ffi::OsString::new())];
    // A shared home folder (the person opted in), Files on, start off.
    let mut policy = LocalPolicy::default();
    policy.capabilities.files = true;
    policy.roots = vec![Root { id: "home".into(), label: "Home".into(), path: home.to_string_lossy().into_owned() }];
    let (transfers, app_home) = (Transfers::new(), base.join("apphome"));
    let tries = [
        files::run("create", &fp("home", ".bashrc", None), &policy, &transfers, CLIENT, &app_home),
        upload(&policy, &transfers, &app_home, "home", ".profile", b"touch /tmp/never\n"),
        files::run("rename", &fp("home", ".bash_profile", Some("old_profile")), &policy, &transfers, CLIENT, &app_home),
        files::run("trash", &fp("home", ".bash_profile", None), &policy, &transfers, CLIENT, &app_home),
        files::run("rename", &fp("home", "x.txt", Some(".bash_login")), &policy, &transfers, CLIENT, &app_home),
        files::run("mkdir", &fp("home", ".config/fish", None), &policy, &transfers, CLIENT, &app_home),
    ];
    for (i, r) in tries.iter().enumerate() {
        assert!(refused(r, "signs in") || prot(r) || (i == 5 && r.is_err()), "{i}: {r:?}");
    }
    // S14 narrowing review F4: round 4's startup list alone (no dot name): `$XDG_CONFIG_HOME` is
    // `~/cfg` here, so its fish, autostart and systemd folders are refused by that list, not by the
    // denylist; the rest of `~/cfg` stays writable (the positive control).
    for d in ["cfg/fish", "cfg/autostart", "cfg/systemd"] {
        let r = files::run("mkdir", &fp("home", d, None), &policy, &transfers, CLIENT, &app_home);
        assert!(refused(&r, "signs in") && !prot(&r), "{d}: {r:?}");
    }
    files::run("mkdir", &fp("home", "cfg/editor", None), &policy, &transfers, CLIENT, &app_home).unwrap();
    assert!(!home.join(".bashrc").exists() && !home.join(".profile").exists() && !home.join(".bash_login").exists());
    // agents.detect with start off: no shell runs (the hello's answer: cached or PATH).
    agents::set_test_env(shell_env());
    let mut off = policy.clone();
    off.capabilities.start = false;
    let mut env = start(off, "s14r4off").await;
    let (mut conn, _, _) = env.online().await;
    conn.request(1, "agents.detect", json!({}), None, now()).await;
    let r = conn.res(1).await;
    assert!(r.ok, "{r:?}");
    assert!(!marker.exists(), "agents.detect ran the login shell although start is off");
    env.stop().await;
    // The control: with start on, agents.detect asks the login shell, which runs the file.
    agents::set_test_env(shell_env());
    let mut on = policy.clone();
    on.capabilities.start = true;
    let mut env = start(on, "s14r4on").await;
    let (mut conn, _, _) = env.online().await;
    conn.request(1, "agents.detect", json!({}), None, now()).await;
    let r = conn.res(1).await;
    assert!(r.ok, "{r:?}");
    assert!(marker.exists(), "the control: with start on the login shell ran the person's .bash_profile");
    env.stop().await;
}

#[test]
fn shared_folders_never_plant_what_git_or_a_login_shell_runs() {
    let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("person-home-{}", paths::random_hex(4)));
    let home = base.join("home");
    std::fs::create_dir_all(home.join(".config")).unwrap();
    std::fs::create_dir_all(home.join("cfg")).unwrap();
    let base = std::fs::canonicalize(&base).unwrap();
    let home = base.join("home");
    // SAFETY: the only test of this binary sets these first, before it starts a runtime or any
    // thread of its own; nothing else in this process reads the environment meanwhile.
    unsafe {
        std::env::set_var("HOME", &home);
        // A config folder without a dot (S14 narrowing review F4: round 4's list alone).
        std::env::set_var("XDG_CONFIG_HOME", home.join("cfg"));
        std::env::set_var("XDG_DATA_HOME", home.join(".local/share"));
        std::env::remove_var("XDG_STATE_HOME");
        std::env::remove_var("ZDOTDIR");
    }
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    rt.block_on(async {
        planted_includes_never_reach_git(&base, &home).await;
        startup_files_never_run_on_demand(&base, &home).await;
    });
    drop(rt);
    let _ = std::fs::remove_dir_all(&base);
}
