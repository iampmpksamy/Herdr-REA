//! S14 narrowing (approved 2026-11-28), end to end under a throwaway home folder: this binary's
//! one test sets `HOME`, `XDG_CONFIG_HOME` and `XDG_DATA_HOME` under the sandbox root
//! (`M08_SANDBOX_ROOT`, default `.tools/m08/s14n`) before anything else runs, so the connector's
//! own [`files::Private::new`] and its git read that home and its hostile global config, never the
//! person's.
//!
//! - the Files write denylist: every write op (mkdir, create, upload begin and finish, rename and
//!   move by source and destination, duplicate by source and by every copied entry, trash) naming a
//!   dotfile, a dot-folder, `git~1` or an 8.3 short name answers `protected_path` and changes
//!   nothing; reads of them stay as they were;
//! - bug 7 (GNU stow `--dotfiles`): a dotfiles folder whose names carry no dot, linked from the
//!   home folder, is never written;
//! - `git_write`: off by default, an old policy file without the key reads as off, writes refused
//!   (`capability_disabled`) through the link and in `git::execute`, reads still answered; on: the
//!   writes run;
//! - submodules never run anything: a repository with a dirty submodule whose `.gitattributes`
//!   asks for a textconv driver, a filter and an external diff that a hostile global config
//!   defines (with `diff.submodule=diff`, `submodule.recurse=true`, `status.submoduleSummary=true`,
//!   `diff.ignoreSubmodules=none`): status, diff (of the submodule, path-less, staged), stage and
//!   commit through the connector run none of them. The positive control: plain git with the same
//!   home runs the textconv and the filter. S14 narrowing review B4: a submodule that is dirty but
//!   not moved on (and a folder holding one) is never staged, and before the first commit never
//!   unstaged (`git add` and `git rm --cached` without -f ran its clean filter: the controls, with
//!   the connector's own argv, show it); plain files around them stage and unstage (`-f`).
#![cfg(target_os = "linux")]

mod common;

use common::*;
use herdr_rea_connector::files::{self, Transfers};
use herdr_rea_connector::paths::Home;
use herdr_rea_connector::{git, paths, policy};
use rea_protocol::wire_connector::{FilesParams, GitParams, LocalPolicy, Root};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;

const CLIENT: &str = "cl_01hzx4mmq2k7d9f3b8c6v5n4r2";

/// git for the fixtures: the throwaway home, no system config.
fn sh_git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git").arg("-C").arg(dir).args(args).env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

fn repo(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    sh_git(dir, &["init", "-q", "-b", "main"]);
    for (k, v) in [("user.name", "S14N"), ("user.email", "s14n@example.invalid"), ("commit.gpgsign", "false"), ("core.hooksPath", "/dev/null")] {
        sh_git(dir, &["config", k, v]);
    }
}

fn fp(path: &str, to: Option<&str>) -> FilesParams {
    FilesParams { root: "r1".into(), path: path.into(), to: to.map(str::to_owned), transfer: None, offset: None, data: None }
}

fn gp() -> GitParams {
    GitParams { root: "r1".into(), paths: None, message: None, name: None, base: None, path: None, staged: None }
}

fn code(r: &Result<Value, files::Fail>) -> String {
    match r {
        Ok(_) => "ok".into(),
        Err(f) => f.code.as_str().into(),
    }
}

fn protected(r: &Result<Value, files::Fail>) -> bool {
    matches!(r, Err(f) if f.code.as_str() == "protected_path" && f.refused && f.message.starts_with("refused: "))
}

/// Every entry under `dir` (names and contents), for "nothing changed" checks.
fn tree(dir: &Path) -> Vec<(PathBuf, Option<Vec<u8>>)> {
    let mut v = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).unwrap().flatten() {
            let p = e.path();
            let m = std::fs::symlink_metadata(&p).unwrap();
            if m.is_dir() {
                stack.push(p.clone());
                v.push((p, None));
            } else if m.is_file() {
                v.push((p.clone(), Some(std::fs::read(&p).unwrap())));
            } else {
                v.push((p, None));
            }
        }
    }
    v.sort();
    v
}

struct Fx {
    root: PathBuf,
    trash: PathBuf,
    app_home: PathBuf,
    policy: LocalPolicy,
    transfers: Transfers,
}

impl Fx {
    fn run(&self, op: &str, p: FilesParams) -> Result<Value, files::Fail> {
        files::run_with(op, &p, &self.policy, &self.transfers, CLIENT, Some(&self.trash), Some(&self.app_home))
    }

    fn op(&self, op: &str, path: &str) -> Result<Value, files::Fail> {
        self.run(op, fp(path, None))
    }

    fn op_to(&self, op: &str, path: &str, to: &str) -> Result<Value, files::Fail> {
        self.run(op, fp(path, Some(to)))
    }
}

/// The denylist: every write op, every protected spelling, nothing changed; reads unchanged.
fn every_protected_write_is_refused(fx: &Fx) {
    let root = &fx.root;
    std::fs::create_dir_all(root.join(".config/fish")).unwrap();
    std::fs::create_dir_all(root.join("plain/sub")).unwrap();
    std::fs::create_dir_all(root.join("holds/deep/er")).unwrap();
    std::fs::write(root.join(".gitattributes"), "*.bin binary\n").unwrap();
    std::fs::write(root.join(".bashrc"), "# rc\n").unwrap();
    std::fs::write(root.join("plain/a.txt"), "a\n").unwrap();
    std::fs::write(root.join("plain/sub/b.txt"), "b\n").unwrap();
    std::fs::write(root.join("holds/deep/er/.envrc"), "echo hi\n").unwrap();
    std::fs::write(root.join("x.txt"), "x\n").unwrap();
    repo(&root.join("proj"));
    let before = tree(root);
    let names = [
        ".git",
        ".git/config",
        ".git/hooks/pre-commit",
        ".gitattributes",
        ".gitmodules",
        ".gitignore",
        "plain/.gitattributes",
        "proj/.git/config",
        "proj/.gitattributes",
        ".config",
        ".config/fish/config.fish",
        ".ssh",
        ".ssh/authorized_keys",
        ".bashrc",
        ".profile",
        ".envrc",
        "plain/.hidden/x",
        "GIT~1",
        "git~1/config",
        "GITIGN~1",
        "plain/BASHRC~1",
    ];
    for n in names {
        // Every op that names a path for writing, by source and by destination.
        let tries: Vec<(&str, Result<Value, files::Fail>)> = vec![
            ("mkdir", fx.op("mkdir", n)),
            ("create", fx.op("create", n)),
            ("write_begin", fx.op("write_begin", n)),
            ("write_finish", {
                let mut p = fp(n, None);
                p.transfer = Some("tr_0123456789abcdef".into());
                fx.run("write_finish", p)
            }),
            ("rename to", fx.op_to("rename", "x.txt", n)),
            ("rename from", fx.op_to("rename", n, "y.txt")),
            ("move to", fx.op_to("move", "x.txt", &format!("plain/{n}"))),
            ("move from", fx.op_to("move", n, "plain/moved.txt")),
            ("duplicate", fx.op("duplicate", n)),
            ("trash", fx.op("trash", n)),
        ];
        for (what, r) in tries {
            assert!(protected(&r), "{what} {n:?}: {r:?}");
        }
    }
    // A duplicate of a folder holding a dotfile anywhere in it: refused, nothing copied.
    for n in ["holds", "holds/deep", ".config"] {
        let r = fx.op("duplicate", n);
        assert!(protected(&r), "duplicate {n}: {r:?}");
    }
    assert!(fx.op("duplicate", "holds").unwrap_err().message.contains("holds a name starting with '.'"));
    let r = fx.op("duplicate", "proj");
    assert!(protected(&r) || matches!(&r, Err(f) if f.refused), "a repository folder (holds .git): {r:?}");
    assert_eq!(tree(root), before, "nothing changed");
    // Reads stay as they were.
    let v = fx.op("list", "").unwrap();
    let listed: Vec<&str> = v["entries"].as_array().unwrap().iter().filter_map(|e| e["name"].as_str()).collect();
    assert!(listed.contains(&".gitattributes") && listed.contains(&".config") && listed.contains(&".bashrc"), "{listed:?}");
    assert_eq!(fx.op("preview", ".gitattributes").unwrap()["text"], "*.bin binary\n");
    assert_eq!(fx.op("stat", ".config").unwrap()["kind"], "folder");
    // The controls: the same ops on plain names work.
    fx.op("mkdir", "plain/new").unwrap();
    fx.op("create", "plain/new.txt").unwrap();
    fx.op_to("rename", "plain/new.txt", "plain/renamed.txt").unwrap();
    fx.op_to("move", "plain/renamed.txt", "moved.txt").unwrap();
    assert_eq!(fx.op("duplicate", "plain").unwrap()["path"], "plain copy");
    fx.op("trash", "moved.txt").unwrap();
    let v = fx.op("write_begin", "plain/up.txt").unwrap();
    let mut p = fp("plain/up.txt", None);
    p.transfer = v["transfer"].as_str().map(str::to_owned);
    p.offset = Some(0);
    p.data = Some(rea_protocol::ids::b64u_encode(b"up\n"));
    fx.run("write_chunk", p.clone()).unwrap();
    p.data = None;
    fx.run("write_finish", p).unwrap();
    assert_eq!(std::fs::read(root.join("plain/up.txt")).unwrap(), b"up\n");
}

/// Bug 7: a GNU stow `--dotfiles` folder (names without a dot) linked from the home folder:
/// never written, whatever the name; its unlinked files are.
fn stow_targets_are_never_written(home: &Path, trash: &Path, app_home: &Path) {
    let dot = home.join("dotfiles");
    std::fs::create_dir_all(dot.join("vim")).unwrap();
    std::fs::create_dir_all(dot.join("nvim/dot-config/nvim")).unwrap();
    std::fs::create_dir_all(dot.join("tmux")).unwrap();
    std::fs::write(dot.join("vim/dot-vimrc"), "set nu\n").unwrap();
    std::fs::write(dot.join("nvim/dot-config/nvim/init.lua"), "-- init\n").unwrap();
    std::fs::write(dot.join("tmux/tmux.conf"), "set -g mouse on\n").unwrap();
    std::fs::write(dot.join("README"), "mine\n").unwrap();
    // What stow makes: ~/.vimrc -> a file, ~/.config/nvim -> a folder (folded), and one link a
    // level deeper (~/.config/tmux/tmux.conf -> a file).
    std::os::unix::fs::symlink("dotfiles/vim/dot-vimrc", home.join(".vimrc")).unwrap();
    std::fs::create_dir_all(home.join(".config/tmux")).unwrap();
    std::os::unix::fs::symlink("../dotfiles/nvim/dot-config/nvim", home.join(".config/nvim")).unwrap();
    std::os::unix::fs::symlink("../../dotfiles/tmux/tmux.conf", home.join(".config/tmux/tmux.conf")).unwrap();
    let mut policy = LocalPolicy::default();
    policy.capabilities.files = true;
    policy.roots = vec![Root { id: "r1".into(), label: "Dotfiles".into(), path: dot.to_string_lossy().into_owned() }];
    let fx = Fx { root: dot.clone(), trash: trash.to_path_buf(), app_home: app_home.to_path_buf(), policy, transfers: Transfers::new() };
    let before = tree(&dot);
    let linked = |r: &Result<Value, files::Fail>| matches!(r, Err(f) if f.refused && f.message.contains("dotfiles links here"));
    for (what, r) in [
        ("trash vim/dot-vimrc", fx.op("trash", "vim/dot-vimrc")),
        ("rename vim/dot-vimrc", fx.op_to("rename", "vim/dot-vimrc", "vim/old")),
        ("create in the folded folder", fx.op("create", "nvim/dot-config/nvim/plugin.lua")),
        ("trash the folded folder's file", fx.op("trash", "nvim/dot-config/nvim/init.lua")),
        ("trash the folded folder", fx.op("trash", "nvim/dot-config/nvim")),
        ("trash a deeper link's target", fx.op("trash", "tmux/tmux.conf")),
        ("move into the folded folder", fx.op_to("move", "README", "nvim/dot-config/nvim/README")),
        ("upload in the folded folder", fx.op("write_begin", "nvim/dot-config/nvim/after.lua")),
    ] {
        assert!(linked(&r), "{what}: {r:?}");
    }
    assert_eq!(tree(&dot), before, "the dotfiles never changed");
    // A folder holding a target is never moved or deleted either.
    assert!(matches!(fx.op("trash", "vim"), Err(f) if f.refused), "the package folder");
    // The control: a file no dotfile links to.
    fx.op_to("rename", "README", "README.md").unwrap();
    // The policy warns about the folder (what `policy set roots` answers).
    let w = policy::root_warnings_for(&fx.policy, app_home, &files::Places::current());
    assert!(w.iter().any(|w| w.contains("dot-vimrc") || w.contains("dotfiles")), "{w:?}");
}

/// `git_write`: off by default (and in an old policy file), refused in `git::execute`; reads stay.
async fn git_writes_need_git_write(fx: &Fx, home: &Path) {
    let root = &fx.root;
    repo(root);
    std::fs::write(root.join("a.txt"), "a\n").unwrap();
    // An old policy file: no git_write key.
    let app = Home::resolve(Some(&home.join("policy-app")));
    app.ensure().unwrap();
    let mut caps = serde_json::to_value(LocalPolicy::default().capabilities).unwrap();
    caps["git"] = json!(true);
    caps["files"] = json!(true);
    assert!(caps.get("git_write").is_none(), "left out while off");
    let old = json!({"v": 1, "remote_access": true, "capabilities": caps, "roots": [], "start_roots": [], "sync": {"prefs": false, "theme": false, "fonts": false, "terminal": false}, "autostart": false});
    std::fs::write(app.policy_json(), old.to_string()).unwrap();
    let loaded = policy::load(&app).expect("an old policy file still loads");
    assert!(loaded.capabilities.git && !loaded.capabilities.git_write, "an old policy reads as off");
    let mut set = loaded.clone();
    policy::set(&mut set, "capabilities.git_write=true").unwrap();
    assert!(set.capabilities.git_write);
    policy::save(&app, &set).unwrap();
    assert!(policy::load(&app).unwrap().capabilities.git_write);
    // Off: every write refused, nothing staged; reads answered.
    let mut off = fx.policy.clone();
    off.capabilities.git = true;
    off.capabilities.git_write = false;
    let mut stage = gp();
    stage.paths = Some(vec!["a.txt".into()]);
    let mut commit = gp();
    commit.message = Some("m".into());
    let mut wt = gp();
    wt.name = Some("feature".into());
    for (op, p) in [("stage", stage.clone()), ("unstage", stage.clone()), ("commit", commit.clone()), ("worktree_add", wt.clone())] {
        let r = git::execute(op, &p, &off, &fx.app_home).await;
        assert_eq!(code(&r), "capability_disabled", "{op}: {r:?}");
        assert!(r.unwrap_err().message.starts_with("Commits are off on this machine"));
    }
    assert!(sh_git(root, &["diff", "--cached", "--name-only"]).is_empty(), "nothing staged");
    for (op, p) in [("status", gp()), ("diff", gp()), ("branch", gp()), ("worktree_list", gp())] {
        let r = git::execute(op, &p, &off, &fx.app_home).await;
        assert!(r.is_ok(), "{op}: {r:?}");
    }
    // On: the writes run.
    let mut on = off.clone();
    on.capabilities.git_write = true;
    git::execute("stage", &stage, &on, &fx.app_home).await.unwrap();
    let c = git::execute("commit", &commit, &on, &fx.app_home).await.unwrap();
    assert!(c["commit"].as_str().is_some_and(|s| !s.is_empty()), "{c}");
}

/// `git_write` through the link: the gate answers `capability_disabled` before anything runs.
async fn git_write_through_the_link(fx: &Fx) {
    let root = &fx.root;
    repo(root);
    std::fs::write(root.join("b.txt"), "b\n").unwrap();
    let mut policy = fx.policy.clone();
    policy.capabilities.git = true;
    policy.capabilities.git_write = false;
    let mut env = start(policy.clone(), "s14n-gw").await;
    let (mut conn, hello, _) = env.online().await;
    assert!(hello.policy.capabilities.git && !hello.policy.capabilities.git_write);
    conn.request(1, "git.stage", json!({"root": "r1", "paths": ["b.txt"]}), Some(&op_id()), now()).await;
    let r = conn.res(1).await;
    assert_eq!(r.error.as_ref().map(|e| e.code.as_str()), Some("capability_disabled"), "{r:?}");
    assert!(r.error.unwrap().message.contains("git_write"));
    conn.request(2, "git.commit", json!({"root": "r1", "message": "m"}), Some(&op_id()), now()).await;
    assert_eq!(conn.res(2).await.error.map(|e| e.code.as_str().to_owned()).as_deref(), Some("capability_disabled"));
    conn.request(3, "git.worktree_add", json!({"root": "r1", "name": "wt1"}), Some(&op_id()), now()).await;
    assert_eq!(conn.res(3).await.error.map(|e| e.code.as_str().to_owned()).as_deref(), Some("capability_disabled"));
    conn.request(4, "git.status", json!({"root": "r1"}), None, now()).await;
    assert!(conn.res(4).await.ok, "reads stay under git");
    // A Files write of a dotfile through the link: protected_path.
    conn.request(5, "files.create", json!({"root": "r1", "path": ".gitattributes2"}), Some(&op_id()), now()).await;
    assert_eq!(conn.res(5).await.error.map(|e| e.code.as_str().to_owned()).as_deref(), Some("protected_path"));
    assert!(sh_git(root, &["diff", "--cached", "--name-only"]).is_empty(), "nothing staged");
    // On (the local policy changed): the stage runs.
    policy.capabilities.git_write = true;
    herdr_rea_connector::policy::save(&env.home, &policy).unwrap();
    let mut ok = false;
    for i in 0..40 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        conn.request(10 + i, "git.stage", json!({"root": "r1", "paths": ["b.txt"]}), Some(&op_id()), now()).await;
        if conn.res(10 + i).await.ok {
            ok = true;
            break;
        }
    }
    assert!(ok, "git_write on within 4 s");
    assert_eq!(sh_git(root, &["diff", "--cached", "--name-only"]).trim(), "b.txt");
    let audit = env.audit();
    assert!(audit.iter().any(|l| l["kind"] == "op_refused" && l["detail"] == "files.create"), "{audit:?}");
    env.stop().await;
}

/// Submodules never run anything (a hostile global config in the throwaway home).
async fn submodules_never_run_anything(base: &Path, home: &Path, app_home: &Path) {
    let marks = base.join("marks");
    std::fs::create_dir_all(&marks).unwrap();
    let m = marks.display();
    // Each driver a script that leaves its mark (a script: ';' starts a comment in a config value).
    let script = |name: &str, body: &str| -> PathBuf {
        let p = base.join(format!("{name}.sh"));
        std::fs::write(&p, format!("#!/bin/sh\ntouch {m}/{name}\n{body}\n")).unwrap();
        assert!(Command::new("chmod").arg("755").arg(&p).status().unwrap().success());
        p
    };
    let ext = script("external", "");
    let textconv = script("textconv", "cat \"$1\"");
    let clean = script("clean", "cat");
    let smudge = script("smudge", "cat");
    // The submodule's own repository, with attributes asking for every driver.
    let sub_src = base.join("sub-src");
    repo(&sub_src);
    std::fs::write(sub_src.join(".gitattributes"), "* diff=evil filter=evil\n").unwrap();
    std::fs::write(sub_src.join("s.txt"), "one\n").unwrap();
    sh_git(&sub_src, &["add", "."]);
    sh_git(&sub_src, &["commit", "-q", "-m", "sub"]);
    let root = base.join("super");
    repo(&root);
    std::fs::write(root.join("top.txt"), "top\n").unwrap();
    sh_git(&root, &["add", "top.txt"]);
    sh_git(&root, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", &sub_src.to_string_lossy(), "sub"]);
    // S14 narrowing review B4: a folder holding a submodule (libs/inner) next to a plain file.
    std::fs::create_dir_all(root.join("libs")).unwrap();
    std::fs::write(root.join("libs/readme"), "libs\n").unwrap();
    sh_git(&root, &["add", "libs/readme"]);
    sh_git(&root, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", &sub_src.to_string_lossy(), "libs/inner"]);
    sh_git(&root, &["commit", "-q", "-m", "with sub"]);
    // B4: a repository with no commit yet, a submodule and a file staged (unstage takes
    // `rm --cached` there).
    let nohead = base.join("nohead");
    repo(&nohead);
    std::fs::write(nohead.join("x.txt"), "x\n").unwrap();
    sh_git(&nohead, &["add", "x.txt"]);
    sh_git(&nohead, &["-c", "protocol.file.allow=always", "submodule", "add", "-q", &sub_src.to_string_lossy(), "sub"]);
    // The hostile global config, written after the fixture (git above ran without it).
    let cfg = format!(
        "[diff \"evil\"]\n\ttextconv = {t}\n\tcommand = {e}\n[filter \"evil\"]\n\tclean = {c}\n\tsmudge = {s}\n[diff]\n\texternal = {e}\n\tsubmodule = diff\n\tignoreSubmodules = none\n[status]\n\tsubmoduleSummary = true\n[submodule]\n\trecurse = true\n[core]\n\tfsmonitor = {e}\n[user]\n\tname = S14N\n\temail = s14n@example.invalid\n",
        e = ext.display(),
        t = textconv.display(),
        c = clean.display(),
        s = smudge.display()
    );
    std::fs::write(home.join(".gitconfig"), &cfg).unwrap();
    // The submodules dirty (a changed file and a new one), their HEAD not moved on yet; the staged
    // file of `nohead` changed after it was staged.
    let sub = root.join("sub");
    std::fs::write(sub.join("s.txt"), "two\n").unwrap();
    std::fs::write(sub.join("n.txt"), "new\n").unwrap();
    std::fs::write(root.join("libs/inner/s.txt"), "two\n").unwrap();
    std::fs::write(nohead.join("sub/s.txt"), "two\n").unwrap();
    std::fs::write(nohead.join("x.txt"), "x changed after it was staged\n").unwrap();
    let ran = || -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&marks).unwrap().flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    };
    let mut policy = LocalPolicy::default();
    policy.capabilities.git = true;
    policy.capabilities.git_write = true;
    policy.roots = vec![
        Root { id: "r1".into(), label: "Super".into(), path: root.to_string_lossy().into_owned() },
        Root { id: "r2".into(), label: "No commit yet".into(), path: nohead.to_string_lossy().into_owned() },
    ];
    let x = |op: &'static str, p: GitParams| {
        let (policy, app_home) = (policy.clone(), app_home.to_path_buf());
        async move { git::execute(op, &p, &policy, &app_home).await }
    };
    let st = x("status", gp()).await.unwrap();
    assert!(ran().is_empty(), "status ran {:?}", ran());
    let files: Vec<&str> = st["files"].as_array().unwrap().iter().filter_map(|f| f["path"].as_str()).collect();
    assert!(!files.contains(&"sub/s.txt") && !files.contains(&"sub/n.txt"), "never looks inside: {files:?}");
    let mut d = gp();
    d.path = Some("sub".into());
    let v = x("diff", d.clone()).await.unwrap();
    assert!(ran().is_empty(), "diff of the submodule ran {:?}", ran());
    assert!(!v["diff"].as_str().unwrap().contains("two"), "no diff from inside the submodule: {v}");
    x("diff", gp()).await.unwrap();
    assert!(ran().is_empty(), "path-less diff ran {:?}", ran());
    // S14 narrowing review B4: dirty, not moved on. `git add` of the submodule (or of a folder
    // holding one) checks its work tree with a status inside it, which runs its clean filter; so
    // does `git rm --cached` without -f before the first commit. The connector refuses those paths
    // before git runs (ls-files reads the index only) and unstages with -f.
    let sub_refused = |r: &Result<Value, files::Fail>| matches!(r, Err(f) if f.refused && f.message.contains("submodule"));
    let paths_of = |root_id: &str, p: &[&str]| {
        let mut g = gp();
        g.root = root_id.into();
        g.paths = Some(p.iter().map(|s| (*s).to_owned()).collect());
        g
    };
    let index_before = (sh_git(&root, &["-c", "core.fsmonitor=false", "ls-files", "-s"]), sh_git(&nohead, &["-c", "core.fsmonitor=false", "ls-files", "-s"]));
    for (op, root_id, p) in [("stage", "r1", "sub"), ("stage", "r1", "libs"), ("stage", "r1", "libs/inner"), ("unstage", "r2", "sub")] {
        let r = x(op, paths_of(root_id, &[p])).await;
        assert!(sub_refused(&r), "{op} {p}: {r:?}");
        assert!(ran().is_empty(), "{op} {p} ran {:?}", ran());
    }
    let index_after = (sh_git(&root, &["-c", "core.fsmonitor=false", "ls-files", "-s"]), sh_git(&nohead, &["-c", "core.fsmonitor=false", "ls-files", "-s"]));
    assert_eq!(index_after, index_before, "nothing staged or unstaged");
    // Around them: a plain file stages, and the staged file changed since is unstaged (`-f`).
    std::fs::write(root.join("libs/readme"), "libs 2\n").unwrap();
    x("stage", paths_of("r1", &["libs/readme"])).await.unwrap();
    x("unstage", paths_of("r1", &["libs/readme"])).await.unwrap();
    x("unstage", paths_of("r2", &["x.txt"])).await.unwrap();
    assert!(ran().is_empty(), "plain stage and unstage ran {:?}", ran());
    assert!(!sh_git(&nohead, &["-c", "core.fsmonitor=false", "ls-files"]).lines().any(|l| l == "x.txt"), "x.txt unstaged");
    // The controls: the connector's own git argv without the check runs the clean filter.
    let o = git::run(&root, &["add", "--", "sub"], false).await.unwrap();
    let add_control = ran();
    assert!(!add_control.is_empty(), "the control: `git add -- sub` of a dirty submodule runs its drivers ({add_control:?}; {})", o.stderr);
    let _ = std::fs::remove_dir_all(&marks);
    std::fs::create_dir_all(&marks).unwrap();
    let o = git::run(&nohead, &["rm", "--cached", "-r", "-q", "--", "sub"], false).await.unwrap();
    let rm_control = ran();
    assert!(!rm_control.is_empty(), "the control: `git rm --cached` without -f of a dirty submodule runs its drivers ({rm_control:?}; {})", o.stderr);
    // Moved on: a new commit in the submodule; status and diff run nothing, a stage of it is still
    // refused; staged by the person (update-index reads no work tree), the staged diff, the commit
    // and the unstage run nothing either.
    sh_git(&sub, &["-c", "core.hooksPath=/dev/null", "-c", "user.name=S", "-c", "user.email=s@example.invalid", "commit", "-q", "-a", "-m", "moved"]);
    let moved = sh_git(&sub, &["-c", "core.fsmonitor=false", "rev-parse", "HEAD"]).trim().to_owned();
    let _ = std::fs::remove_dir_all(&marks);
    std::fs::create_dir_all(&marks).unwrap();
    x("status", gp()).await.unwrap();
    x("diff", d.clone()).await.unwrap();
    let mut stage = gp();
    stage.paths = Some(vec!["sub".into()]);
    assert!(sub_refused(&x("stage", stage.clone()).await), "a moved-on submodule is not staged from the Hub either");
    sh_git(&root, &["-c", "core.fsmonitor=false", "update-index", "--cacheinfo", &format!("160000,{moved},sub")]);
    d.staged = Some(true);
    let v = x("diff", d).await.unwrap();
    assert!(v["diff"].as_str().unwrap().contains("Subproject commit") || v["diff"].as_str().unwrap().contains("Submodule sub"), "the submodule's commit, short: {v}");
    let mut commit = gp();
    commit.message = Some("bump sub".into());
    x("commit", commit).await.unwrap();
    x("unstage", stage).await.unwrap();
    assert!(ran().is_empty(), "the connector's git ran a program: {:?}", ran());
    // The positive control: plain git with the same hostile home runs the drivers.
    std::fs::write(sub.join("s.txt"), "three\n").unwrap();
    // Without fsmonitor and the external diff at the top: git looks inside the submodule
    // (`diff.submodule=diff`, its dirty check) and runs the drivers its attributes name.
    let o = Command::new("git").arg("-C").arg(&root).args(["-c", "core.fsmonitor=false", "-c", "diff.external=", "diff", "--no-ext-diff"]).env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
    let control = ran();
    assert!(control.iter().any(|c| c == "textconv" || c == "clean" || c == "smudge"), "the control: plain git with this home runs the submodule's drivers ({control:?}; {})", String::from_utf8_lossy(&o.stderr));
}

/// S14 narrowing review B3: files a shell startup file reads with `source` or `.` (literal `~/`,
/// `$HOME/` or absolute paths, recursively; also ones that do not exist yet) are never written,
/// and `policy` warns about the folder holding them; a relative target is left out; files nothing
/// sources stay writable, and once the startup file stops sourcing one it is writable again.
fn sourced_files_are_never_written(home: &Path, trash: &Path, app_home: &Path) {
    let proj = home.join("proj");
    std::fs::create_dir_all(proj.join("bin")).unwrap();
    std::fs::create_dir_all(proj.join("deeper")).unwrap();
    std::fs::write(proj.join("aliases.sh"), "alias ll='ls -l'\n").unwrap();
    std::fs::write(proj.join("bin/env.sh"), format!(". {}\n", proj.join("deeper/more.sh").display())).unwrap();
    std::fs::write(proj.join("deeper/more.sh"), "export X=1\n").unwrap();
    std::fs::write(proj.join("other.sh"), "echo other\n").unwrap();
    std::fs::write(proj.join("relative.sh"), "echo relative\n").unwrap();
    std::fs::write(
        home.join(".bashrc"),
        "# the person's\n[ -f ~/proj/aliases.sh ] && . ~/proj/aliases.sh\nif [ -n \"$PS1\" ]; then source \"$HOME/proj/bin/env.sh\"; fi\nsource ${HOME}/proj/later.sh\n. ./relative.sh # a relative path: left out\n",
    )
    .unwrap();
    let mut policy = LocalPolicy::default();
    policy.capabilities.files = true;
    policy.roots = vec![Root { id: "r1".into(), label: "Proj".into(), path: proj.to_string_lossy().into_owned() }];
    let fx = Fx { root: proj.clone(), trash: trash.to_path_buf(), app_home: app_home.to_path_buf(), policy, transfers: Transfers::new() };
    let before = tree(&proj);
    let startup = |r: &Result<Value, files::Fail>| matches!(r, Err(f) if f.refused && f.message.contains("signs in"));
    for (what, r) in [
        ("trash aliases.sh", fx.op("trash", "aliases.sh")),
        ("rename aliases.sh", fx.op_to("rename", "aliases.sh", "a2.sh")),
        ("trash bin/env.sh", fx.op("trash", "bin/env.sh")),
        ("trash a file the sourced file sources", fx.op("trash", "deeper/more.sh")),
        ("trash the folder holding one", fx.op("trash", "deeper")),
        ("create a sourced file that does not exist yet", fx.op("create", "later.sh")),
        ("upload it", fx.op("write_begin", "later.sh")),
        ("move a file to its name", fx.op_to("move", "other.sh", "later.sh")),
    ] {
        assert!(startup(&r), "{what}: {r:?}");
    }
    assert_eq!(tree(&proj), before, "nothing changed");
    // The controls: a relative target and a file nothing sources.
    fx.op_to("rename", "relative.sh", "relative2.sh").unwrap();
    fx.op_to("rename", "other.sh", "other2.sh").unwrap();
    let w = policy::root_warnings_for(&fx.policy, app_home, &files::Places::current());
    assert!(w.iter().any(|w| w.contains("source") && (w.contains("aliases.sh") || w.contains("env.sh") || w.contains("later.sh") || w.contains("more.sh"))), "{w:?}");
    // The startup file no longer sources them: writable again.
    std::fs::write(home.join(".bashrc"), "# nothing sourced\n").unwrap();
    fx.op("create", "later.sh").unwrap();
    std::fs::remove_file(home.join(".bashrc")).unwrap();
}

/// S14 narrowing review B2, B6, F10: the dotfile link walk. B6: a `$XDG_CONFIG_HOME` without a dot
/// inside the home folder is looked through. B2: cache-like folders are skipped, `~/.config` comes
/// first, and past the cap (links, not entries) every write in a shared folder under the home
/// folder is refused (fail closed), said by `policy` and the view the Hub gets, and lifted once
/// fewer links are left. F10: the walk's result is reused while no folder it read changed, and
/// walked again once one did.
fn dotfile_link_walk(base: &Path, home: &Path, trash: &Path, app_home: &Path) {
    let targets = base.join("targets");
    std::fs::create_dir_all(&targets).unwrap();
    let planned = |p: &Path| files::planned(p);
    // B6: `$XDG_CONFIG_HOME=~/xcfg` (no dot): the home walk alone never reaches it.
    let xdg = home.join("xcfg");
    std::fs::create_dir_all(xdg.join("app")).unwrap();
    std::os::unix::fs::symlink(targets.join("xdg-target"), xdg.join("app/conf")).unwrap();
    let (with, _) = files::walk_dotfile_links(home, Some(&xdg), 4096, 200_000);
    let (without, _) = files::walk_dotfile_links(home, None, 4096, 200_000);
    assert!(with.targets.contains(&planned(&targets.join("xdg-target"))) && !with.capped, "{with:?}");
    assert!(!without.targets.contains(&planned(&targets.join("xdg-target"))), "the control: the home walk alone misses it");
    // B2: cache-like folders are never looked into.
    for d in [".npm", ".cache", ".cargo/registry", ".rustup", ".var", ".mozilla"] {
        std::fs::create_dir_all(home.join(d)).unwrap();
        std::os::unix::fs::symlink(targets.join(d.replace(['.', '/'], "_")), home.join(d).join("l")).unwrap();
    }
    let (all, _) = files::walk_dotfile_links(home, None, 4096, 200_000);
    for d in [".npm", ".cache", ".cargo/registry", ".rustup", ".var", ".mozilla"] {
        assert!(!all.targets.contains(&planned(&targets.join(d.replace(['.', '/'], "_")))), "{d} is skipped: {all:?}");
    }
    // B2: ~/.config first: with room for one link, its link is the one found.
    for i in 0..5 {
        std::os::unix::fs::symlink(targets.join(format!("top{i}")), home.join(format!(".top{i}"))).unwrap();
    }
    std::os::unix::fs::symlink(targets.join("first"), home.join(".config/first")).unwrap();
    let (one, _) = files::walk_dotfile_links(home, None, 1, 200_000);
    // (~/.config also holds the stow step's `nvim` link: either of its links, never a top one.)
    let in_config = [planned(&targets.join("first")), planned(&home.join("dotfiles/nvim/dot-config/nvim"))];
    assert!(one.capped && one.targets.len() == 1 && in_config.contains(&one.targets[0]), "{one:?}");
    let (few, _) = files::walk_dotfile_links(home, None, 4096, 3);
    assert!(few.capped, "past the entries cap too: {few:?}");
    // B2: past 4096 links, fail closed.
    let many = home.join(".config/many");
    std::fs::create_dir_all(&many).unwrap();
    for i in 0..=files::DOTFILE_LINKS_MAX {
        std::os::unix::fs::symlink(targets.join(format!("m{i}")), many.join(format!("l{i}"))).unwrap();
    }
    let under = home.join("proj2");
    let away = base.join("away");
    std::fs::create_dir_all(&under).unwrap();
    std::fs::create_dir_all(&away).unwrap();
    let mut policy = LocalPolicy::default();
    policy.capabilities.files = true;
    policy.roots = vec![Root { id: "r1".into(), label: "Under".into(), path: under.to_string_lossy().into_owned() }, Root { id: "r2".into(), label: "Away".into(), path: away.to_string_lossy().into_owned() }];
    let fx = Fx { root: under.clone(), trash: trash.to_path_buf(), app_home: app_home.to_path_buf(), policy: policy.clone(), transfers: Transfers::new() };
    assert!(files::dotfile_links(&files::Places::current()).capped);
    let r = fx.op("create", "a.txt");
    assert!(protected(&r) && r.as_ref().unwrap_err().message.contains("more dotfile links"), "{r:?}");
    assert!(fx.op("list", "").is_ok(), "reads stay");
    let mut p = fp("b.txt", None);
    p.root = "r2".into();
    fx.run("create", p).unwrap();
    let w = policy::root_warnings_for(&policy, app_home, &files::Places::current());
    assert!(w.iter().any(|w| w.contains(&*under.to_string_lossy()) && w.contains("more dotfile links")), "{w:?}");
    let view = policy::hub_view(&policy, app_home);
    assert!(view.read_only.get("r1").is_some_and(|w| w.contains("more dotfile links")) && !view.read_only.contains_key("r2"), "{view:?}");
    // Fewer links: writable again (~/.config changed, so the walk runs again).
    std::fs::remove_dir_all(&many).unwrap();
    fx.op("create", "a.txt").unwrap();
    // F10: folders whose time lies well in the past vouch for the walk: the result is reused (a
    // link added whose folder keeps its old time is not seen), and walked again once that
    // folder's time moves.
    let old = std::time::SystemTime::now() - std::time::Duration::from_secs(3600);
    let set_time = |d: &Path, t: std::time::SystemTime| std::fs::File::open(d).and_then(|f| f.set_modified(t)).unwrap();
    let (_, dirs) = files::walk_dotfile_links(home, Some(&home.join(".config")), files::DOTFILE_LINKS_MAX, 200_000);
    for (d, _) in &dirs {
        set_time(d, old);
    }
    let places = files::Places::current();
    let first = files::dotfile_links(&places);
    assert_eq!(files::dotfile_links(&places), first);
    let size = || std::fs::symlink_metadata(home.join(".config")).unwrap().len();
    let size_before = size();
    std::os::unix::fs::symlink(targets.join("late"), home.join(".config/late")).unwrap();
    set_time(&home.join(".config"), old);
    // (On a file system whose folder size counts its names, the size moved: walked again then.)
    if size() == size_before {
        assert!(!files::dotfile_links(&places).targets.contains(&planned(&targets.join("late"))), "reused while no folder it read changed (F10)");
    }
    set_time(&home.join(".config"), std::time::SystemTime::now());
    assert!(files::dotfile_links(&places).targets.contains(&planned(&targets.join("late"))), "walked again once ~/.config changed");
    // Clean up what the later steps should not see.
    for d in [".npm", ".cache", ".cargo", ".rustup", ".var", ".mozilla", "xcfg"] {
        let _ = std::fs::remove_dir_all(home.join(d));
    }
    for i in 0..5 {
        let _ = std::fs::remove_file(home.join(format!(".top{i}")));
    }
    let _ = std::fs::remove_file(home.join(".config/first"));
    let _ = std::fs::remove_file(home.join(".config/late"));
}

#[test]
fn the_narrowing_holds_end_to_end() {
    let repo_root = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("..");
    let sandbox = std::env::var_os("M08_SANDBOX_ROOT").map(PathBuf::from).unwrap_or_else(|| repo_root.join(".tools/m08/s14n"));
    let base = sandbox.join(format!("narrowing-{}", paths::random_hex(4)));
    let home = base.join("home");
    std::fs::create_dir_all(home.join(".config")).unwrap();
    std::fs::create_dir_all(home.join(".local/share")).unwrap();
    let base = std::fs::canonicalize(&base).unwrap();
    let home = base.join("home");
    // SAFETY: the only test of this binary sets these first, before it starts a runtime or any
    // thread of its own; nothing else in this process reads the environment meanwhile.
    unsafe {
        std::env::set_var("HOME", &home);
        std::env::set_var("XDG_CONFIG_HOME", home.join(".config"));
        std::env::set_var("XDG_DATA_HOME", home.join(".local/share"));
        std::env::set_var("GIT_CONFIG_NOSYSTEM", "1");
        std::env::remove_var("XDG_STATE_HOME");
        std::env::remove_var("ZDOTDIR");
    }
    let app_home = base.join("apphome");
    let trash = base.join("trash");
    std::fs::create_dir_all(&trash).unwrap();
    let mk = |tag: &str| -> Fx {
        let root = base.join(tag);
        std::fs::create_dir_all(&root).unwrap();
        let mut policy = LocalPolicy::default();
        policy.capabilities.files = true;
        policy.roots = vec![Root { id: "r1".into(), label: "Work".into(), path: root.to_string_lossy().into_owned() }];
        Fx { root, trash: trash.clone(), app_home: app_home.clone(), policy, transfers: Transfers::new() }
    };
    every_protected_write_is_refused(&mk("deny"));
    stow_targets_are_never_written(&home, &trash, &app_home);
    sourced_files_are_never_written(&home, &trash, &app_home);
    dotfile_link_walk(&base, &home, &trash, &app_home);
    let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
    rt.block_on(async {
        git_writes_need_git_write(&mk("gitw"), &home).await;
        git_write_through_the_link(&mk("gitl")).await;
        submodules_never_run_anything(&base, &home, &app_home).await;
    });
    drop(rt);
    let _ = std::fs::remove_dir_all(&base);
}
