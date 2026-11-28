//! TM-19 on Linux (M08 slice S14): Files and Git confined to the policy's roots.
//!
//! - traversal (`..`, absolute paths, streams, device names) refused before the file system;
//! - a symlinked final component and a symlinked parent: reads follow a link only while it stays
//!   inside the root, writes never go through (not even one that stays inside) or change a link;
//! - a folder swapped for a link to outside while ops run, and a final entry swapped for a link
//!   (the race): nothing is ever read from or written outside;
//! - no write reaches a git directory: `.git`, a link to it, a `.bare` or `proj.git` repository,
//!   a `HEAD` (a planted bare repository); a nested shared folder is never moved (S14 review
//!   rounds 1 and 2); an upload's temporary name is reserved and only its own file is removed;
//! - round 3: no duplicate copies a git directory (raced by a client's rename into the copy), a
//!   copy is built under a reserved name and never left half-made, a git directory is never
//!   renamed, moved or trashed; the app home is never read or written and git's own settings
//!   never written; the rename fallback of a file system without `RENAME_NOREPLACE` loses no file;
//! - a root inside a larger repository: git never uses the repository around it;
//! - never overwrite, deletion to the trash, uploads and downloads in chunks;
//! - through the link: `files` or `git` off gives `capability_disabled`; a commit runs only for
//!   the request that asks for it and a replay of its op_id never commits again.
//!
//! The Windows junction, stream, device-name and `\\?\` cases run on the Windows runner (S17).
#![cfg(target_os = "linux")]

mod common;

use common::*;
use herdr_rea_connector::files::{self, Transfers};
use rea_protocol::wire_connector::{FilesParams, GitParams, LocalPolicy, Op, Root};
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const CLIENT: &str = "cl_01hzx4mmq2k7d9f3b8c6v5n4r2";

/// A fresh folder for one test: `<tmp>/root` (the shared folder), `<tmp>/outside`, `<tmp>/trash`,
/// and the app home `<tmp>/apphome` (not made; S14 review round 3: never read or written).
struct Fx {
    base: PathBuf,
    root: PathBuf,
    outside: PathBuf,
    trash: PathBuf,
    policy: LocalPolicy,
    transfers: Transfers,
    app_home: PathBuf,
    /// The private folders given as they are (tests of git's own settings), instead of the ones
    /// [`files::Private::new`] finds for `app_home`.
    private: Option<files::Private>,
}

impl Fx {
    fn new(tag: &str) -> Fx {
        let base = PathBuf::from(env!("CARGO_TARGET_TMPDIR")).join(format!("files-{tag}-{}", herdr_rea_connector::paths::random_hex(4)));
        let (root, outside, trash) = (base.join("root"), base.join("outside"), base.join("trash"));
        for d in [&root, &outside, &trash] {
            std::fs::create_dir_all(d).unwrap();
        }
        let base = std::fs::canonicalize(&base).unwrap();
        let root = base.join("root");
        std::fs::write(base.join("outside/secret"), "SECRET").unwrap();
        let mut policy = LocalPolicy::default();
        policy.capabilities.files = true;
        policy.capabilities.git = true;
        // S14 narrowing: git writes need their own capability (these tests stage and commit).
        policy.capabilities.git_write = true;
        policy.roots = vec![Root { id: "r1".into(), label: "Work".into(), path: root.to_string_lossy().into_owned() }];
        Fx { outside: base.join("outside"), trash: base.join("trash"), app_home: base.join("apphome"), base, root, policy, transfers: Transfers::new(), private: None }
    }

    fn params(&self, path: &str) -> FilesParams {
        FilesParams { root: "r1".into(), path: path.into(), to: None, transfer: None, offset: None, data: None }
    }

    fn run(&self, op: &str, p: FilesParams) -> Result<Value, files::Fail> {
        match &self.private {
            Some(private) => files::run_guarded(op, &p, &self.policy, &self.transfers, CLIENT, Some(&self.trash), private),
            None => files::run_with(op, &p, &self.policy, &self.transfers, CLIENT, Some(&self.trash), Some(&self.app_home)),
        }
    }

    fn op(&self, op: &str, path: &str) -> Result<Value, files::Fail> {
        self.run(op, self.params(path))
    }

    fn op_to(&self, op: &str, path: &str, to: &str) -> Result<Value, files::Fail> {
        let mut p = self.params(path);
        p.to = Some(to.into());
        self.run(op, p)
    }

    /// Everything under `outside` (it must never change).
    fn outside_names(&self) -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(&self.outside).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    }
}

impl Drop for Fx {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.base);
    }
}

fn refused(r: &Result<Value, files::Fail>) -> bool {
    matches!(r, Err(f) if f.refused)
}

fn code(r: &Result<Value, files::Fail>) -> String {
    match r {
        Ok(_) => "ok".into(),
        Err(f) => f.code.as_str().into(),
    }
}

#[test]
fn traversal_absolute_paths_streams_and_device_names_are_refused() {
    let fx = Fx::new("trav");
    std::fs::write(fx.root.join("a.txt"), "a").unwrap();
    // The gate (the op allow-list) refuses them before anything runs.
    for bad in ["../outside/secret", "a/../../outside/secret", "/etc/passwd", "a.txt:ads", "CON", "sub/nul.txt", "\\\\?\\C:\\x", "//srv/x", "a\u{0}b", "x."] {
        assert!(Op::parse("files.preview", &json!({"root": "r1", "path": bad})).is_err(), "{bad:?}");
        // And the files module once more, whoever calls it.
        let r = fx.op("preview", bad);
        assert!(refused(&r), "{bad:?}: {r:?}");
        let r = fx.op_to("rename", "a.txt", bad);
        assert!(r.is_err() && std::fs::read_to_string(fx.root.join("a.txt")).unwrap() == "a", "{bad:?}");
    }
    // An unknown root: one answer.
    let mut p = fx.params("a.txt");
    p.root = "nope".into();
    let r = fx.run("preview", p);
    assert_eq!((code(&r), r.unwrap_err().message), ("not_found".into(), files::NO_ROOT.to_owned()));
    // The root itself is never renamed, moved, duplicated or trashed.
    for op in ["rename", "move", "duplicate", "trash"] {
        let r = if op == "rename" || op == "move" { fx.op_to(op, "", "x") } else { fx.op(op, "") };
        assert!(refused(&r), "{op}: {r:?}");
    }
    assert_eq!(fx.outside_names(), vec!["secret"]);
}

#[test]
fn links_are_followed_only_inside_and_never_written_through() {
    let fx = Fx::new("links");
    std::fs::create_dir(fx.root.join("sub")).unwrap();
    std::fs::write(fx.root.join("sub/in.txt"), "inside").unwrap();
    std::os::unix::fs::symlink(fx.outside.join("secret"), fx.root.join("final-out")).unwrap();
    std::os::unix::fs::symlink(&fx.outside, fx.root.join("parent-out")).unwrap();
    std::os::unix::fs::symlink("../outside", fx.root.join("relative-out")).unwrap();
    std::os::unix::fs::symlink("sub/in.txt", fx.root.join("final-in")).unwrap();
    std::os::unix::fs::symlink("sub", fx.root.join("parent-in")).unwrap();
    // A listing shows links as links.
    let v = fx.op("list", "").unwrap();
    let kinds: Vec<(String, String)> = v["entries"].as_array().unwrap().iter().map(|e| (e["name"].as_str().unwrap().into(), e["kind"].as_str().unwrap().into())).collect();
    assert!(kinds.contains(&("final-out".into(), "link".into())) && kinds.contains(&("sub".into(), "folder".into())), "{kinds:?}");
    // Reads: a final link or a linked parent that leaves the root is refused (absolute or relative).
    for p in ["final-out", "parent-out/secret", "relative-out/secret"] {
        let r = fx.op("preview", p);
        assert!(refused(&r), "{p}: {r:?}");
        let mut q = fx.params(p);
        q.offset = Some(0);
        assert!(refused(&fx.run("read_chunk", q)), "{p}");
    }
    for p in ["parent-out", "relative-out"] {
        assert!(refused(&fx.op("list", p)), "{p}");
    }
    // ...while links that stay inside are followed for reads.
    assert_eq!(fx.op("preview", "final-in").unwrap()["text"], "inside");
    assert_eq!(fx.op("preview", "parent-in/in.txt").unwrap()["text"], "inside");
    // Writes through a linked parent that leaves: refused, nothing outside changes.
    for (op, p) in [("create", "parent-out/planted"), ("mkdir", "parent-out/planted-dir"), ("create", "relative-out/planted")] {
        assert!(refused(&fx.op(op, p)), "{op} {p}");
    }
    let mut up = fx.params("parent-out/upload");
    up.transfer = None;
    assert!(refused(&fx.run("write_begin", up)));
    assert!(refused(&fx.op_to("move", "sub/in.txt", "parent-out/moved")));
    // A final link is never changed or written through (rename, move, duplicate, trash), even
    // one that stays inside; creating over it is refused too (O_EXCL never opens a link).
    for op in ["duplicate", "trash"] {
        assert!(refused(&fx.op(op, "final-in")), "{op}");
        assert!(refused(&fx.op(op, "final-out")), "{op}");
    }
    assert!(refused(&fx.op_to("rename", "final-in", "renamed")));
    assert!(refused(&fx.op_to("move", "final-out", "sub/moved")));
    assert_eq!(code(&fx.op("create", "final-out")), "invalid", "exists");
    // S14 review round 2: a write never goes through a link, not even one that stays inside (an
    // in-root `g -> .git` would carry it into git's own folder); the real path works.
    for (op, p) in [("create", "parent-in/new.txt"), ("mkdir", "parent-in/d"), ("write_begin", "parent-in/up.bin")] {
        let r = fx.op(op, p);
        assert!(refused(&r) && r.as_ref().unwrap_err().message.contains("link"), "{op} {p}: {r:?}");
    }
    assert!(refused(&fx.op_to("move", "final-in", "parent-in/moved")));
    assert!(refused(&fx.op_to("rename", "parent-in/in.txt", "parent-in/renamed.txt")));
    assert!(!fx.root.join("sub/new.txt").exists() && !fx.root.join("sub/d").exists() && fx.root.join("sub/in.txt").is_file());
    fx.op("create", "sub/new.txt").unwrap();
    assert!(fx.root.join("sub/new.txt").is_file());
    assert_eq!(fx.outside_names(), vec!["secret"]);
    assert_eq!(std::fs::read_to_string(fx.outside.join("secret")).unwrap(), "SECRET");
}

/// Every file under `dir` (recursively), with its content.
fn contents(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut out = Vec::new();
    let Ok(rd) = std::fs::read_dir(dir) else { return out };
    for e in rd.flatten() {
        let m = std::fs::symlink_metadata(e.path()).unwrap();
        if m.is_dir() {
            out.extend(contents(&e.path()));
        } else if m.is_file() {
            out.push((e.path(), std::fs::read(e.path()).unwrap_or_default()));
        }
    }
    out
}

/// The race's swapper: one thread that, holding `gate` for each cycle, replaces `sub` with a link
/// to `outside` and back, then the final entry `sub/f` with a link to `outside/f` and back (the
/// test takes `gate` to put files into the real `sub`). Returns (folder swaps, final swaps).
fn swapper(fx: &Fx, stop: Arc<AtomicBool>, gate: Arc<Mutex<()>>) -> std::thread::JoinHandle<(u64, u64)> {
    let (root, outside) = (fx.root.clone(), fx.outside.clone());
    std::thread::spawn(move || {
        let (mut swaps, mut finals) = (0u64, 0u64);
        while !stop.load(Ordering::Relaxed) {
            {
                let _g = gate.lock().unwrap();
                if std::fs::rename(root.join("sub"), root.join("sub.real")).is_ok() {
                    let _ = std::os::unix::fs::symlink(&outside, root.join("sub"));
                    // Now and then the link stays a little longer.
                    if swaps % 8 == 0 {
                        std::thread::sleep(std::time::Duration::from_micros(300));
                    } else {
                        std::thread::yield_now();
                    }
                    let _ = std::fs::remove_file(root.join("sub"));
                    let _ = std::fs::rename(root.join("sub.real"), root.join("sub"));
                    swaps += 1;
                }
                let f = root.join("sub/f");
                if std::fs::symlink_metadata(&f).is_ok_and(|m| m.is_file()) && std::fs::rename(&f, root.join("sub/f.real")).is_ok() {
                    let _ = std::os::unix::fs::symlink(outside.join("f"), &f);
                    std::thread::yield_now();
                    if std::fs::symlink_metadata(&f).is_ok_and(|m| m.file_type().is_symlink()) {
                        let _ = std::fs::remove_file(&f);
                    }
                    let _ = std::fs::rename(root.join("sub/f.real"), &f);
                    finals += 1;
                }
            }
            std::thread::yield_now();
        }
        (swaps, finals)
    })
}

/// `rounds` of every op on paths under `sub` while [`swapper`] swaps `sub` (and `sub/f`) for links
/// out. Every name an op acts on also exists under `outside` as a decoy holding "SECRET" (S14
/// review round 2: so an op that resolved a source, a target folder, an upload's temporary file
/// or a final entry through the link would change `outside` or copy a secret in, and the test
/// fails; a name that existed only inside would just be "not found" there). Returns (reads
/// inside, refusals, writes that succeeded) and adds every decoy to `decoys`.
fn race_rounds(fx: &Fx, rounds: usize, tag: &str, decoys: &mut Vec<PathBuf>) -> (usize, usize, usize) {
    let stop = Arc::new(AtomicBool::new(false));
    let gate = Arc::new(Mutex::new(()));
    let swap = swapper(fx, stop.clone(), gate.clone());
    let (mut read_inside, mut refused_n, mut wrote) = (0, 0, 0);
    let ok = |r: &Result<Value, files::Fail>| r.is_ok();
    let mut decoy = |name: &str| {
        let p = fx.outside.join(name);
        std::fs::write(&p, "SECRET").unwrap();
        decoys.push(p);
    };
    for i in 0..rounds {
        let n = format!("{tag}{i}");
        // The real `sub` (the swapper is between cycles): this round's names inside, and the same
        // names under outside.
        {
            let _g = gate.lock().unwrap();
            let sub = fx.root.join("sub");
            assert!(std::fs::symlink_metadata(&sub).unwrap().is_dir(), "{tag}: the real sub");
            for k in ["m", "r", "t", "d"] {
                std::fs::write(sub.join(format!("{k}-{n}")), "inside").unwrap();
            }
            if !sub.join("f").exists() {
                std::fs::write(sub.join("f"), "inside").unwrap();
            }
        }
        for k in ["m", "r", "t", "d"] {
            decoy(&format!("{k}-{n}"));
        }
        match fx.op("preview", "sub/x") {
            Ok(v) => {
                assert_eq!(v["text"], "inside", "{tag}: read outside the root at round {i}");
                read_inside += 1;
            }
            Err(f) => {
                // Refused (a link out), gone (mid-swap), or, rarely with the fallback walk, the
                // link replaced by the folder between its open and the check that names it.
                assert!(f.refused || f.code.as_str() == "not_found" || f.message == "a part of the path is not a folder", "{tag}: {f:?}");
                refused_n += 1;
            }
        }
        if let Ok(v) = fx.op("list", "sub") {
            let names: Vec<&str> = v["entries"].as_array().unwrap().iter().map(|e| e["name"].as_str().unwrap()).collect();
            assert!(!names.contains(&"secret"), "{tag}: listed outside the root at round {i}");
        }
        // Sources resolved (existing()), target folders resolved (parent(to)), both racing.
        if ok(&fx.op_to("rename", &format!("sub/r-{n}"), &format!("sub/r2-{n}"))) {
            wrote += 1;
        }
        if ok(&fx.op_to("move", &format!("sub/m-{n}"), &format!("m-moved-{n}"))) {
            wrote += 1;
            if ok(&fx.op_to("move", &format!("m-moved-{n}"), &format!("sub/m-back-{n}"))) {
                wrote += 1;
            }
        }
        if ok(&fx.op("trash", &format!("sub/t-{n}"))) {
            wrote += 1;
        }
        if let Ok(v) = fx.op("duplicate", &format!("sub/d-{n}")) {
            wrote += 1;
            let _ = fx.op("trash", v["path"].as_str().unwrap());
        }
        if ok(&fx.op("create", &format!("sub/new-{n}"))) {
            wrote += 1;
        }
        let _ = fx.op("mkdir", &format!("sub/dir-{n}"));
        // The final entry swapped for a link: a duplicate never copies what the link names.
        if let Ok(v) = fx.op("duplicate", "sub/f") {
            wrote += 1;
            let _ = fx.op("trash", v["path"].as_str().unwrap());
        }
        // A folder duplicated every 4th round (the trash names a repeated name `<name>.N`).
        if i % 4 == 0
            && let Ok(v) = fx.op("duplicate", "sub/inner")
        {
            wrote += 1;
            let _ = fx.op("trash", v["path"].as_str().unwrap());
        }
        // Uploads: the temporary name gets a decoy under outside once it is known; one upload is
        // finished, one aborted, while the folder is swapped.
        for (k, finish) in [("up", true), ("ab", false)] {
            let path = format!("sub/{k}-{n}");
            let Ok(v) = fx.op("write_begin", &path) else { continue };
            let t = v["transfer"].as_str().unwrap().to_owned();
            decoy(&format!(".{k}-{n}.rea-upload-{t}"));
            let mut p = fx.params(&path);
            p.transfer = Some(t);
            p.offset = Some(0);
            p.data = Some(rea_protocol::ids::b64u_encode(b"uploaded"));
            let chunk_ok = fx.run("write_chunk", p.clone()).is_ok();
            p.data = None;
            p.offset = None;
            if finish && chunk_ok && fx.run("write_finish", p.clone()).is_ok() {
                wrote += 1;
            } else {
                let _ = fx.run("write_abort", p);
            }
        }
    }
    stop.store(true, Ordering::Relaxed);
    let (swaps, finals) = swap.join().unwrap();
    assert!(swaps > 100 && finals > 100, "{tag}: the swaps really raced ({swaps} folder swaps, {finals} final-entry swaps)");
    (read_inside, refused_n, wrote)
}

/// Every file under `outside` but the decoys it started with and was given: nothing else
/// appeared, nothing was removed or changed.
fn outside_unchanged(fx: &Fx, before: &[(PathBuf, Vec<u8>)], decoys: &[PathBuf]) {
    let mut want: Vec<(PathBuf, Vec<u8>)> = before.to_vec();
    want.extend(decoys.iter().map(|p| (p.clone(), b"SECRET".to_vec())));
    want.sort();
    let mut now = contents(&fx.outside);
    now.sort();
    let missing: Vec<&PathBuf> = want.iter().filter(|w| !now.contains(w)).map(|(p, _)| p).collect();
    let extra: Vec<&PathBuf> = now.iter().filter(|n| !want.contains(n)).map(|(p, _)| p).collect();
    assert!(missing.is_empty() && extra.is_empty(), "outside changed: missing or changed {missing:?}, new {extra:?}");
}

/// A folder swapped for a link to outside, and a final entry swapped for one, while every op runs
/// on them: openat2 resolves reads from the root's descriptor atomically, writes walk without
/// following any link (and the fallback walk follows none at all), so nothing outside is ever
/// read, listed, written, renamed, moved, copied, trashed, uploaded into or removed (S14 review:
/// rename, move, duplicate, trash and write_finish raced too, and the fallback walk under the
/// race; round 2: every name an op acts on, sources and upload temporary names included, also
/// exists under outside, and the final entry is swapped too).
#[test]
fn a_folder_swapped_for_a_link_mid_race_never_lets_an_op_out() {
    let fx = Fx::new("race");
    let sub = fx.root.join("sub");
    std::fs::create_dir_all(sub.join("inner")).unwrap();
    std::fs::write(sub.join("x"), "inside").unwrap();
    std::fs::write(sub.join("f"), "inside").unwrap();
    std::fs::write(sub.join("inner/y"), "inside").unwrap();
    std::fs::write(fx.outside.join("x"), "SECRET").unwrap();
    std::fs::write(fx.outside.join("f"), "SECRET").unwrap();
    std::fs::create_dir(fx.outside.join("inner")).unwrap();
    std::fs::write(fx.outside.join("inner/y"), "SECRET").unwrap();
    let outside_before = contents(&fx.outside);
    let rounds: usize = std::env::var("REA_RACE_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(1500);
    let mut decoys = Vec::new();
    let (r1, n1, w1) = race_rounds(&fx, rounds, "a", &mut decoys);
    assert!(r1 > 0 && n1 > 0 && w1 > 0, "openat2: both outcomes were seen: {r1} reads, {n1} refusals, {w1} writes");
    // The same race with the fallback walk (a kernel without openat2) on this thread.
    files::force_fallback_walk_on_this_thread(true);
    let (r2, n2, w2) = race_rounds(&fx, rounds / 2, "b", &mut decoys);
    files::force_fallback_walk_on_this_thread(false);
    assert!(r2 > 0 && n2 > 0 && w2 > 0, "fallback: both outcomes were seen: {r2} reads, {n2} refusals, {w2} writes");
    outside_unchanged(&fx, &outside_before, &decoys);
    // Nothing outside was copied in: no file inside the root or in the trash holds its content.
    let leaked: Vec<PathBuf> = contents(&fx.root).into_iter().chain(contents(&fx.trash)).filter(|(_, c)| c == b"SECRET").map(|(p, _)| p).collect();
    assert!(leaked.is_empty(), "copied from outside: {leaked:?}");
}

#[test]
fn writes_never_overwrite_and_deletion_goes_to_the_trash() {
    let fx = Fx::new("write");
    std::fs::write(fx.root.join("a.txt"), "A").unwrap();
    std::fs::write(fx.root.join("b.txt"), "B").unwrap();
    assert!(fx.op("create", "a.txt").unwrap_err().message.contains("already exists"));
    assert!(fx.op("mkdir", "a.txt").unwrap_err().message.contains("already exists"));
    assert!(fx.op_to("rename", "a.txt", "b.txt").unwrap_err().message.contains("already exists"));
    assert_eq!((std::fs::read_to_string(fx.root.join("a.txt")).unwrap(), std::fs::read_to_string(fx.root.join("b.txt")).unwrap()), ("A".into(), "B".into()));
    // rename keeps the folder; move changes it; a folder never moves into itself.
    fx.op("mkdir", "d").unwrap();
    assert_eq!(code(&fx.op_to("rename", "a.txt", "d/a.txt")), "invalid");
    assert_eq!(fx.op_to("move", "a.txt", "d/a.txt").unwrap()["path"], "d/a.txt");
    assert_eq!(code(&fx.op_to("move", "d", "d/inner")), "invalid");
    assert_eq!(fx.op_to("rename", "d/a.txt", "d/c.txt").unwrap()["path"], "d/c.txt");
    // Duplicates: "<name> copy<ext>", then "copy 2"; a folder with its content.
    assert_eq!(fx.op("duplicate", "b.txt").unwrap()["path"], "b copy.txt");
    assert_eq!(fx.op("duplicate", "b.txt").unwrap()["path"], "b copy 2.txt");
    assert_eq!(fx.op("duplicate", "d").unwrap()["path"], "d copy");
    assert_eq!(std::fs::read_to_string(fx.root.join("d copy/c.txt")).unwrap(), "A");
    // Trash: moved with a .trashinfo, never deleted; the same name twice gets its own entry.
    fx.op("trash", "b copy.txt").unwrap();
    assert!(!fx.root.join("b copy.txt").exists());
    assert_eq!(std::fs::read_to_string(fx.trash.join("files/b copy.txt")).unwrap(), "B");
    let info = std::fs::read_to_string(fx.trash.join("info/b copy.txt.trashinfo")).unwrap();
    assert!(info.starts_with("[Trash Info]\nPath=") && info.contains("b%20copy.txt\n") && info.contains("\nDeletionDate=20"), "{info}");
    std::fs::write(fx.root.join("b copy.txt"), "B2").unwrap();
    fx.op("trash", "b copy.txt").unwrap();
    assert_eq!(std::fs::read_to_string(fx.trash.join("files/b copy.txt.2")).unwrap(), "B2");
    fx.op("trash", "d copy").unwrap();
    assert!(fx.trash.join("files/d copy/c.txt").is_file());
    assert_eq!(code(&fx.op("trash", "gone.txt")), "not_found");
    assert_eq!(fx.outside_names(), vec!["secret"]);
}

#[test]
fn uploads_and_downloads_go_in_chunks_within_their_limits() {
    let fx = Fx::new("xfer");
    let data: Vec<u8> = (0..(600 * 1024)).map(|i| (i % 251) as u8).collect();
    let begin = fx.op("write_begin", "up/file.bin");
    assert_eq!(code(&begin), "not_found", "the folder must exist");
    fx.op("mkdir", "up").unwrap();
    let t = fx.op("write_begin", "up/file.bin").unwrap()["transfer"].as_str().unwrap().to_owned();
    assert_eq!(fx.transfers.len(), 1);
    let chunk = |offset: u64, bytes: &[u8], client: &str| {
        let mut p = fx.params("up/file.bin");
        p.transfer = Some(t.clone());
        p.offset = Some(offset);
        p.data = Some(rea_protocol::ids::b64u_encode(bytes));
        files::run_with("write_chunk", &p, &fx.policy, &fx.transfers, client, Some(&fx.trash), Some(&fx.app_home))
    };
    assert_eq!(code(&chunk(0, &data[..10], "cl_aaaaaaaaaaaaaaaaaaaaaaaaaa")), "not_found", "another client's transfer");
    let mut off = 0;
    for c in data.chunks(256 * 1024) {
        assert_eq!(code(&chunk(off + 1, c, CLIENT)), "invalid", "chunks come in order");
        chunk(off, c, CLIENT).unwrap();
        off += c.len() as u64;
    }
    // The target appears meanwhile: finish refuses to overwrite and removes its temporary file.
    let mut fin = fx.params("up/file.bin");
    fin.transfer = Some(t.clone());
    std::fs::write(fx.root.join("up/file.bin"), "someone else's").unwrap();
    assert!(fx.run("write_finish", fin.clone()).unwrap_err().message.contains("already exists"));
    assert_eq!(std::fs::read_to_string(fx.root.join("up/file.bin")).unwrap(), "someone else's");
    assert_eq!(std::fs::read_dir(fx.root.join("up")).unwrap().count(), 1, "the temporary file is gone");
    std::fs::remove_file(fx.root.join("up/file.bin")).unwrap();
    // Again, finished this time.
    let t = fx.op("write_begin", "up/file.bin").unwrap()["transfer"].as_str().unwrap().to_owned();
    let mut p = fx.params("up/file.bin");
    p.transfer = Some(t.clone());
    let mut off = 0u64;
    for c in data.chunks(256 * 1024) {
        p.offset = Some(off);
        p.data = Some(rea_protocol::ids::b64u_encode(c));
        fx.run("write_chunk", p.clone()).unwrap();
        off += c.len() as u64;
    }
    p.data = None;
    assert_eq!(fx.run("write_finish", p.clone()).unwrap()["size"], data.len() as u64);
    assert_eq!(std::fs::read(fx.root.join("up/file.bin")).unwrap(), data);
    assert!(fx.transfers.is_empty());
    // Abort removes the temporary file.
    let t = fx.op("write_begin", "up/other.bin").unwrap()["transfer"].as_str().unwrap().to_owned();
    let mut p = fx.params("up/other.bin");
    p.transfer = Some(t);
    fx.run("write_abort", p).unwrap();
    assert_eq!(std::fs::read_dir(fx.root.join("up")).unwrap().count(), 1);
    // Downloads: chunks that rebuild the file; over 100 MiB refused.
    let mut got = Vec::new();
    let mut offset = 0u64;
    loop {
        let mut q = fx.params("up/file.bin");
        q.offset = Some(offset);
        let v = fx.run("read_chunk", q).unwrap();
        let bytes = rea_protocol::ids::b64u_decode(v["data"].as_str().unwrap()).unwrap();
        assert!(bytes.len() <= 256 * 1024);
        offset += bytes.len() as u64;
        got.extend(bytes);
        if v["eof"] == true {
            break;
        }
    }
    assert_eq!(got, data);
    let big = std::fs::File::create(fx.root.join("big.bin")).unwrap();
    big.set_len(101 * 1024 * 1024).unwrap();
    let mut q = fx.params("big.bin");
    q.offset = Some(0);
    assert_eq!(code(&fx.run("read_chunk", q)), "too_large");
    // A pipe is refused without blocking.
    let fifo = fx.root.join("pipe");
    assert!(Command::new("mkfifo").arg(&fifo).status().unwrap().success());
    assert_eq!(code(&fx.op("preview", "pipe")), "invalid");
}

// ---- git -------------------------------------------------------------------------------------------

fn git(dir: &Path, args: &[&str]) -> String {
    let o = Command::new("git").arg("-C").arg(dir).args(args).env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
    assert!(o.status.success(), "git {args:?}: {}", String::from_utf8_lossy(&o.stderr));
    String::from_utf8_lossy(&o.stdout).into_owned()
}

/// A repository with its own identity, no hooks and no signing (whatever the person's config).
fn repo(dir: &Path) {
    std::fs::create_dir_all(dir).unwrap();
    git(dir, &["init", "-q", "-b", "main"]);
    for (k, v) in [("user.name", "S14"), ("user.email", "s14@example.invalid"), ("commit.gpgsign", "false"), ("core.hooksPath", "/dev/null")] {
        git(dir, &["config", k, v]);
    }
}

fn gp(root: &str) -> GitParams {
    GitParams { root: root.into(), paths: None, message: None, name: None, base: None, path: None, staged: None }
}

async fn g(fx: &Fx, op: &str, p: GitParams) -> Result<Value, files::Fail> {
    herdr_rea_connector::git::execute(op, &p, &fx.policy, &fx.app_home).await
}

#[tokio::test]
async fn a_root_inside_a_larger_repository_never_uses_it() {
    let fx = Fx::new("encl");
    // The repository is around the root: <base>/.git, root = <base>/root.
    repo(&fx.base);
    std::fs::write(fx.root.join("tracked.txt"), "t").unwrap();
    git(&fx.base, &["add", "root/tracked.txt"]);
    git(&fx.base, &["commit", "-q", "-m", "outer"]);
    // Plain git finds it (the positive control)...
    assert!(git(&fx.root, &["rev-parse", "--show-toplevel"]).trim().ends_with(&*fx.base.file_name().unwrap().to_string_lossy()));
    // ...the connector does not, for any op.
    for op in ["status", "diff", "branch", "worktree_list"] {
        let r = g(&fx, op, gp("r1")).await;
        let e = r.unwrap_err();
        assert_eq!((e.code.as_str(), e.message.contains("not a git repository")), ("not_found", true), "{op}: {e:?}");
    }
    let mut p = gp("r1");
    p.paths = Some(vec!["tracked.txt".into()]);
    assert_eq!(g(&fx, "stage", p).await.unwrap_err().code.as_str(), "not_found");
    let mut p = gp("r1");
    p.message = Some("never".into());
    assert_eq!(g(&fx, "commit", p).await.unwrap_err().code.as_str(), "not_found");
    assert_eq!(git(&fx.base, &["rev-list", "--count", "HEAD"]).trim(), "1", "no commit in the repository around the root");
}

#[tokio::test]
async fn git_runs_a_fixed_argv_without_textconv_external_diff_or_pathspec_magic() {
    let fx = Fx::new("git");
    repo(&fx.root);
    let marker = fx.base.join("textconv-ran");
    let ext = fx.base.join("external-ran");
    git(&fx.root, &["config", "diff.evil.textconv", &format!("touch {}; cat", marker.display())]);
    git(&fx.root, &["config", "diff.external", &format!("sh -c 'touch {}' sh", ext.display())]);
    std::fs::write(fx.root.join(".gitattributes"), "*.bin diff=evil\n").unwrap();
    std::fs::write(fx.root.join("a.bin"), "one\n").unwrap();
    std::fs::write(fx.root.join("b.txt"), "b\n").unwrap();
    git(&fx.root, &["add", "."]);
    git(&fx.root, &["commit", "-q", "-m", "first"]);
    std::fs::write(fx.root.join("a.bin"), "two\n").unwrap();
    std::fs::write(fx.root.join("b.txt"), "bb\n").unwrap();
    std::fs::write(fx.root.join("*"), "star\n").unwrap();
    // Status: porcelain v2 records.
    let s = g(&fx, "status", gp("r1")).await.unwrap();
    assert_eq!(s["branch"], "main");
    let paths: Vec<&str> = s["files"].as_array().unwrap().iter().map(|f| f["path"].as_str().unwrap()).collect();
    assert!(paths.contains(&"a.bin") && paths.contains(&"b.txt") && paths.contains(&"*"), "{paths:?}");
    // Diff: raw, with neither the textconv driver nor the external diff run.
    let mut p = gp("r1");
    p.path = Some("a.bin".into());
    let d = g(&fx, "diff", p).await.unwrap();
    assert!(d["diff"].as_str().unwrap().contains("-one\n+two"), "{d}");
    assert!(!marker.exists() && !ext.exists(), "no textconv or external diff ran");
    // The positive controls, each on its own (S14 review: with both configured, a plain diff runs
    // only the external diff): without the external diff git runs the textconv driver...
    let _ = Command::new("git").arg("-C").arg(&fx.root).args(["diff", "--no-ext-diff", "--", "a.bin"]).output().unwrap();
    assert!(marker.exists() && !ext.exists(), "the textconv control is real");
    // ...and a plain diff runs the external one.
    let _ = Command::new("git").arg("-C").arg(&fx.root).args(["diff", "--", "a.bin"]).output().unwrap();
    assert!(ext.exists(), "the external-diff control is real");
    // Stage the literal '*' only: no glob, b.txt and a.bin stay unstaged.
    let mut p = gp("r1");
    p.paths = Some(vec!["*".into()]);
    g(&fx, "stage", p).await.unwrap();
    let staged = git(&fx.root, &["diff", "--cached", "--name-only"]);
    assert_eq!(staged.trim(), "*", "{staged}");
    // Unstage it again, stage b.txt, commit only on this request.
    let mut p = gp("r1");
    p.paths = Some(vec!["*".into()]);
    g(&fx, "unstage", p).await.unwrap();
    let mut p = gp("r1");
    p.paths = Some(vec!["b.txt".into()]);
    g(&fx, "stage", p).await.unwrap();
    let mut p = gp("r1");
    p.message = Some("   ".into());
    assert_eq!(g(&fx, "commit", p).await.unwrap_err().code.as_str(), "invalid", "an empty message");
    let mut p = gp("r1");
    p.message = Some("second\n\nbody".into());
    let c = g(&fx, "commit", p).await.unwrap();
    assert_eq!(git(&fx.root, &["rev-parse", "--short", "HEAD"]).trim(), c["commit"].as_str().unwrap());
    assert_eq!(git(&fx.root, &["log", "-1", "--format=%s"]).trim(), "second");
    let b = g(&fx, "branch", gp("r1")).await.unwrap();
    assert_eq!(b["current"], "main");
    let w = g(&fx, "worktree_list", gp("r1")).await.unwrap();
    assert_eq!(w["worktrees"][0]["branch"], "main");
}

#[tokio::test]
async fn unmerged_records_and_worktrees_stay_under_the_policy() {
    let fx = Fx::new("merge");
    repo(&fx.root);
    std::fs::write(fx.root.join("c.txt"), "base\n").unwrap();
    git(&fx.root, &["add", "c.txt"]);
    git(&fx.root, &["commit", "-q", "-m", "base"]);
    git(&fx.root, &["checkout", "-q", "-b", "other"]);
    std::fs::write(fx.root.join("c.txt"), "other\n").unwrap();
    git(&fx.root, &["commit", "-q", "-am", "other"]);
    git(&fx.root, &["checkout", "-q", "main"]);
    std::fs::write(fx.root.join("c.txt"), "main\n").unwrap();
    git(&fx.root, &["commit", "-q", "-am", "main"]);
    let _ = Command::new("git").arg("-C").arg(&fx.root).args(["merge", "-q", "other"]).output().unwrap();
    let s = g(&fx, "status", gp("r1")).await.unwrap();
    let f = &s["files"][0];
    assert_eq!((f["path"].as_str(), f["unmerged"].as_bool(), f["index"].as_str()), (Some("c.txt"), Some(true), Some("U")), "{s}");
    git(&fx.root, &["merge", "--abort"]);
    // Worktrees go to the desktop's worktrees folder, only when the policy shares it.
    let wt = fx.base.join("wt");
    std::fs::create_dir_all(&fx.app_home).unwrap();
    std::fs::write(fx.app_home.join("settings.json"), json!({"worktrees": {"directory": wt.to_string_lossy()}}).to_string()).unwrap();
    let mut p = gp("r1");
    p.name = Some("feature-x".into());
    let e = g(&fx, "worktree_add", p.clone()).await.unwrap_err();
    assert_eq!(e.code.as_str(), "capability_disabled", "{e:?}");
    assert!(!wt.exists());
    let mut fx = fx;
    std::fs::create_dir_all(&wt).unwrap();
    fx.policy.start_roots = vec![std::fs::canonicalize(&wt).unwrap().to_string_lossy().into_owned()];
    let v = g(&fx, "worktree_add", p.clone()).await.unwrap();
    assert!(Path::new(v["path"].as_str().unwrap()).join("c.txt").is_file(), "{v}");
    assert_eq!(git(&fx.root, &["branch", "--list", "feature-x"]).trim().trim_start_matches(['*', '+', ' ']), "feature-x");
    assert_eq!(code(&g(&fx, "worktree_add", p).await), "invalid", "it exists");
    // S14 review round 3: never into the app's own folder, even when the policy shares it.
    let mut q = gp("r1");
    q.name = Some("feature-y".into());
    std::fs::write(fx.app_home.join("settings.json"), json!({"worktrees": {"directory": fx.app_home.join("wt").to_string_lossy()}}).to_string()).unwrap();
    fx.policy.start_roots.push(std::fs::canonicalize(&fx.app_home).unwrap().to_string_lossy().into_owned());
    let r = g(&fx, "worktree_add", q).await;
    assert!(refused_for(&r, "app's own folder") && !fx.app_home.join("wt").exists(), "{r:?}");
    let mut p = gp("r1");
    p.name = Some("--upload-pack=x".into());
    assert_eq!(code(&g(&fx, "worktree_add", p).await), "invalid");
}

/// Output over the cap is cut at once (git and its process group ended), never left to the
/// timeout: a status or diff of a huge tree answers `truncated` quickly.
#[tokio::test]
async fn git_output_over_the_cap_is_cut_at_once() {
    let fx = Fx::new("cap");
    repo(&fx.root);
    let big: Vec<u8> = (0..herdr_rea_connector::git::OUT_MAX + 1024 * 1024).map(|i| b'a' + (i % 26) as u8).collect();
    std::fs::write(fx.root.join("big.txt"), &big).unwrap();
    git(&fx.root, &["add", "big.txt"]);
    git(&fx.root, &["commit", "-q", "-m", "big"]);
    let t0 = std::time::Instant::now();
    let o = herdr_rea_connector::git::run(&std::fs::canonicalize(&fx.root).unwrap(), &["show", "HEAD:big.txt"], true).await.unwrap();
    assert!(o.truncated && o.ok, "cut: truncated={} ok={}", o.truncated, o.ok);
    assert_eq!(o.stdout.len(), herdr_rea_connector::git::OUT_MAX);
    assert_eq!(&o.stdout[..], &big[..herdr_rea_connector::git::OUT_MAX]);
    assert!(t0.elapsed() < std::time::Duration::from_secs(20), "cut at once, not at the {:?} timeout ({:?})", herdr_rea_connector::git::GIT_TIMEOUT, t0.elapsed());
}

/// Uploads `bytes` as `path` (begin, one chunk, finish).
fn upload(fx: &Fx, path: &str, bytes: &[u8]) -> Result<Value, files::Fail> {
    let v = fx.op("write_begin", path)?;
    let mut p = fx.params(path);
    p.transfer = v["transfer"].as_str().map(str::to_owned);
    p.offset = Some(0);
    p.data = Some(rea_protocol::ids::b64u_encode(bytes));
    fx.run("write_chunk", p.clone())?;
    p.data = None;
    fx.run("write_finish", p)
}

/// The hidden temporary files of uploads in `dir`.
fn temps(dir: &Path) -> Vec<String> {
    std::fs::read_dir(dir).map(|rd| rd.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).filter(|n| n.contains(".rea-upload-")).collect()).unwrap_or_default()
}

/// S14 review (TM-19, TM-09/TM-11): Files never writes into git's own folder, in any spelling,
/// so a client cannot plant a filter driver (or fsmonitor, or a gitdir file) that git would then
/// run on the next stage, diff or status. The positive control shows the planted config would.
#[tokio::test]
async fn git_folder_writes_are_refused_so_no_filter_can_be_installed() {
    let fx = Fx::new("dotgit");
    repo(&fx.root);
    std::fs::write(fx.root.join("b.txt"), "b\n").unwrap();
    git(&fx.root, &["add", "b.txt"]);
    git(&fx.root, &["commit", "-q", "-m", "c1"]);
    std::fs::write(fx.root.join("b.txt"), "bb\n").unwrap();
    let config = std::fs::read(fx.root.join(".git/config")).unwrap();
    let listing = |d: &str| -> Vec<String> {
        let mut v: Vec<String> = std::fs::read_dir(fx.root.join(d)).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        v.sort();
        v
    };
    let git_before = listing(".git");
    // Uploads (the only way to write content) into .git, any case or spelling.
    for p in [".git/config", ".GIT/config", ".Git/hooks/pre-commit", "git~1/config", ".git", ".git/info/attributes", "sub/.git"] {
        let r = fx.op("write_begin", p);
        assert!(refused(&r) && r.as_ref().unwrap_err().message.contains(".git"), "{p}: {r:?}");
    }
    // The raw finding's chain: move the config away, then write a new one; or move a file in.
    std::fs::write(fx.root.join("evil-config"), "[filter \"x\"]\n\tclean = touch PWNED && cat\n").unwrap();
    for (op, from, to) in [
        ("rename", ".git/config", ".git/config.old"),
        ("move", ".git/config", "config.old"),
        ("move", "evil-config", ".git/config"),
        ("move", "evil-config", ".GIT/config"),
        ("move", "b.txt", ".git/b.txt"),
        ("rename", ".git", ".git2"),
        ("move", ".git", "sub"),
    ] {
        let r = fx.op_to(op, from, to);
        assert!(refused(&r), "{op} {from} -> {to}: {r:?}");
    }
    for (op, p) in [("mkdir", ".git/x"), ("mkdir", ".GIT"), ("mkdir", "sub/.git"), ("create", ".git/info/attributes"), ("create", "a/.git"), ("trash", ".git"), ("trash", ".git/config"), ("duplicate", ".git"), ("duplicate", ".git/config")] {
        let r = fx.op(op, p);
        assert!(refused(&r), "{op} {p}: {r:?}");
    }
    assert_eq!(std::fs::read(fx.root.join(".git/config")).unwrap(), config, ".git/config unchanged");
    assert_eq!(listing(".git"), git_before, "nothing added to or taken from .git");
    // Reads may still name it.
    assert!(fx.op("list", ".git").is_ok() && fx.op("preview", ".git/HEAD").is_ok());
    // S14 narrowing: Files cannot write `.gitattributes` any more; put there by the person (asking
    // for filter x) it runs nothing: only the repository's own config could define the filter, and
    // Files cannot write there.
    assert!(prot(&upload(&fx, ".gitattributes", b"* filter=x\n")));
    std::fs::write(fx.root.join(".gitattributes"), "* filter=x\n").unwrap();
    let mut p = gp("r1");
    p.paths = Some(vec!["b.txt".into()]);
    g(&fx, "stage", p).await.unwrap();
    let mut p = gp("r1");
    p.path = Some("b.txt".into());
    g(&fx, "diff", p).await.unwrap();
    g(&fx, "status", gp("r1")).await.unwrap();
    assert!(!fx.root.join("PWNED").exists(), "no filter ran");
    // The positive control: the same config planted locally (as only the person could) runs.
    let mut cfg = config.clone();
    cfg.extend_from_slice(b"[filter \"x\"]\n\tclean = touch PWNED && cat\n");
    std::fs::write(fx.root.join(".git/config"), cfg).unwrap();
    std::fs::write(fx.root.join("b.txt"), "bbb\n").unwrap();
    let _ = Command::new("git").arg("-C").arg(&fx.root).args(["add", "b.txt"]).output().unwrap();
    assert!(fx.root.join("PWNED").exists(), "the control is real: git runs a filter its config names");
}

/// Refused, with a message holding `why`.
fn refused_for(r: &Result<Value, files::Fail>, why: &str) -> bool {
    matches!(r, Err(f) if f.refused && f.message.contains(why))
}

/// S14 narrowing: refused as a protected path (a dotfile, a dot-folder, a short name, or a folder
/// holding one).
fn prot(r: &Result<Value, files::Fail>) -> bool {
    matches!(r, Err(f) if f.refused && f.code.as_str() == "protected_path")
}

/// Refused with `why`, or (S14 narrowing) earlier as a protected path: what a dot name gets now.
fn refused_or_prot(r: &Result<Value, files::Fail>, why: &str) -> bool {
    refused_for(r, why) || prot(r)
}

/// Every file under `dir` with its content (for "unchanged" checks).
fn snapshot(dir: &Path) -> Vec<(PathBuf, Vec<u8>)> {
    let mut v = contents(dir);
    v.sort();
    v
}

/// S14 review round 2 (finding 1): no write reaches a git directory through an in-root link
/// (`g -> .git`), or into a repository folder that has no `.git` name: the `.bare` worktree
/// layout and a `proj.git` common dir under a shared folder, with a worktree shared as its own
/// git root, and the single-root `.git: gitdir: ./.bare` layout. The raw finding's chain (move
/// the config away, upload one with a filter, `.gitattributes` asking for it) is refused at its
/// first step; git ops on the worktree run nothing; the positive control shows that the same
/// config planted locally runs on plain `git add`.
#[tokio::test]
async fn no_write_reaches_a_git_directory_through_a_link_or_a_bare_layout() {
    let mut fx = Fx::new("gitdirs");
    let marker = fx.base.join("FILTER-RAN");
    let filter = format!("[filter \"x\"]\n\tclean = touch {} && cat\n", marker.display());
    // 1. An in-root link to `.git` (and to its hooks), made by the person.
    repo(&fx.root);
    std::fs::write(fx.root.join("a.txt"), "a\n").unwrap();
    git(&fx.root, &["add", "a.txt"]);
    git(&fx.root, &["commit", "-q", "-m", "c1"]);
    std::os::unix::fs::symlink(".git", fx.root.join("g")).unwrap();
    std::os::unix::fs::symlink(".git/hooks", fx.root.join("h")).unwrap();
    let dotgit = snapshot(&fx.root.join(".git"));
    for (op, p, to) in [
        ("create", "g/x", None),
        ("mkdir", "g/info2", None),
        ("write_begin", "g/config2", None),
        ("rename", "g/config", Some("g/config.old")),
        ("move", "a.txt", Some("g/a.txt")),
        ("trash", "g/config", None),
        ("duplicate", "g/config", None),
        ("create", "h/pre-commit", None),
        ("write_begin", "h/post-checkout", None),
    ] {
        let r = match to {
            Some(t) => fx.op_to(op, p, t),
            None => fx.op(op, p),
        };
        assert!(refused_for(&r, "link"), "{op} {p}: {r:?}");
    }
    assert_eq!(snapshot(&fx.root.join(".git")), dotgit, ".git unchanged");
    assert!(fx.root.join("a.txt").is_file());
    // 2. `.bare` and `proj.git`: a shared folder around the repository, a worktree shared as a
    // git root.
    let src = fx.base.join("src");
    repo(&src);
    std::fs::write(src.join("a.txt"), "a\n").unwrap();
    git(&src, &["add", "a.txt"]);
    git(&src, &["commit", "-q", "-m", "c1"]);
    for (bare, wt) in [(".bare", "main"), ("proj.git", "w")] {
        let project = fx.base.join(format!("project-{wt}"));
        std::fs::create_dir_all(&project).unwrap();
        git(&project, &["clone", "-q", "--bare", &src.to_string_lossy(), bare]);
        if bare == ".bare" {
            std::fs::write(project.join(".git"), "gitdir: ./.bare\n").unwrap();
        }
        git(&project.join(bare), &["worktree", "add", "-q", &format!("../{wt}")]);
        let worktree = std::fs::canonicalize(project.join(wt)).unwrap();
        for (k, v) in [("user.name", "S14"), ("user.email", "s14@example.invalid"), ("commit.gpgsign", "false"), ("core.hooksPath", "/dev/null")] {
            git(&worktree, &["config", k, v]);
        }
        let (pid, gid) = (format!("p-{wt}"), format!("g-{wt}"));
        fx.policy.roots.push(Root { id: pid.clone(), label: "Project".into(), path: project.to_string_lossy().into_owned() });
        fx.policy.roots.push(Root { id: gid.clone(), label: "Worktree".into(), path: worktree.to_string_lossy().into_owned() });
        let in_project = |op: &str, path: &str, to: Option<&str>| {
            let mut p = fx.params(path);
            p.root = pid.clone();
            p.to = to.map(str::to_owned);
            fx.run(op, p)
        };
        let gitdir = snapshot(&project.join(bare));
        let b = |x: &str| format!("{bare}/{x}");
        for (op, p, to) in [
            ("rename", b("config"), Some(b("config.old"))),
            ("move", b("config"), Some("config.old".to_owned())),
            ("write_begin", b("config2"), None),
            ("mkdir", b("info/x"), None),
            ("create", b("info/attributes"), None),
            ("move", format!("{wt}/a.txt"), Some(b("config3"))),
            ("trash", b("config"), None),
            ("duplicate", b("config"), None),
            ("create", b(&format!("worktrees/{wt}/config.worktree")), None),
            ("trash", b("hooks"), None),
        ] {
            let r = in_project(op, &p, to.as_deref());
            assert!(refused_or_prot(&r, "HEAD"), "{bare}: {op} {p}: {r:?}");
        }
        assert_eq!(snapshot(&project.join(bare)), gitdir, "{bare} unchanged");
        // S14 narrowing: Files cannot write `.gitattributes` any more (protected_path); put there
        // by the person, asking for filter x, it runs nothing.
        let mut p = fx.params(".gitattributes");
        p.root = pid.clone();
        p.path = format!("{wt}/.gitattributes");
        assert!(prot(&fx.run("write_begin", p)));
        std::fs::write(worktree.join(".gitattributes"), "* filter=x\n").unwrap();
        std::fs::write(worktree.join("a.txt"), "aa\n").unwrap();
        // git on the worktree works and runs nothing.
        let s = g(&fx, "status", gp(&gid)).await.unwrap();
        assert!(s["files"].as_array().unwrap().iter().any(|f| f["path"] == "a.txt"), "{s}");
        let mut q = gp(&gid);
        q.path = Some("a.txt".into());
        g(&fx, "diff", q).await.unwrap();
        let mut q = gp(&gid);
        q.paths = Some(vec!["a.txt".into()]);
        g(&fx, "stage", q).await.unwrap();
        assert!(!marker.exists(), "{bare}: no filter ran");
        // The positive control: the same config planted locally runs on plain git add.
        let mut cfg = std::fs::read(project.join(bare).join("config")).unwrap();
        cfg.extend_from_slice(filter.as_bytes());
        std::fs::write(project.join(bare).join("config"), cfg).unwrap();
        std::fs::write(worktree.join("a.txt"), "aaa\n").unwrap();
        let _ = Command::new("git").arg("-C").arg(&worktree).args(["add", "--", "a.txt"]).output().unwrap();
        assert!(marker.exists(), "{bare}: the control is real: git runs a filter that config names");
        std::fs::remove_file(&marker).unwrap();
        if bare == ".bare" {
            // A common dir without HEAD (the person removed it; the worktree still works for
            // plain git) is no longer out of Files' reach: the worktree is not a repository for
            // the Hub any more.
            std::fs::remove_file(project.join(".bare/HEAD")).unwrap();
            assert!(git(&worktree, &["rev-parse", "--git-common-dir"]).trim().ends_with(".bare"), "the control: plain git still uses it");
            // (S14 narrowing: `.bare` is a dot-folder, so Files cannot write it in any case now;
            // git's rule stays: a common dir without HEAD is not taken.)
            assert!(prot(&in_project("write_begin", ".bare/config2", None)));
            let e = g(&fx, "status", gp(&gid)).await.unwrap_err();
            assert_eq!(e.code.as_str(), "not_found", "{e:?}");
        }
    }
    // 3. The single-root layout: `<project>/.git` names `./.bare` (core.bare = false), only the
    // project shared. Its repository is the person's: git works; Files never writes into `.bare`.
    let one = fx.base.join("one");
    std::fs::create_dir_all(&one).unwrap();
    git(&one, &["clone", "-q", "--bare", &src.to_string_lossy(), ".bare"]);
    std::fs::write(one.join(".git"), "gitdir: ./.bare\n").unwrap();
    git(&one, &["config", "core.bare", "false"]);
    git(&one, &["reset", "-q", "--hard"]);
    fx.policy.roots.push(Root { id: "one".into(), label: "One".into(), path: one.to_string_lossy().into_owned() });
    let in_one = |op: &str, path: &str, to: Option<&str>| {
        let mut p = fx.params(path);
        p.root = "one".into();
        p.to = to.map(str::to_owned);
        fx.run(op, p)
    };
    let bare_before = snapshot(&one.join(".bare"));
    assert!(refused_or_prot(&in_one("rename", ".bare/config", Some(".bare/config.old")), "HEAD"));
    assert!(refused_or_prot(&in_one("write_begin", ".bare/config2", None), "HEAD"));
    assert!(refused_or_prot(&in_one("move", "a.txt", Some(".bare/config")), "HEAD"));
    assert_eq!(snapshot(&one.join(".bare")), bare_before);
    assert_eq!(g(&fx, "status", gp("one")).await.unwrap()["branch"], "main");
    in_one("create", "b.txt", None).unwrap();
}

/// S14 review round 2 (finding 3): with Files alone a client cannot build a repository without a
/// `.git` name: `objects/`, `refs/`, a `config` with a filter, `.gitattributes` and files can be
/// written, but never a `HEAD` (any case or spelling, by any write), so git finds no repository
/// there and the desktop's own panels (their exact argv) run nothing. The positive control: with
/// a HEAD (as only the person could put there) and an index, that argv runs the filter from the
/// folder and below it, and `safe.bareRepository=explicit` refuses the repository. Once a folder
/// holds a HEAD, nothing in it is written from the Hub.
#[test]
fn no_client_can_build_a_repository_without_a_dot_git_name() {
    let fx = Fx::new("plant");
    let marker = fx.base.join("FILTER-RAN");
    let root = fx.root.display().to_string();
    for d in ["objects", "refs", "refs/heads", "sub"] {
        fx.op("mkdir", d).unwrap();
    }
    upload(&fx, "config", format!("[core]\n\trepositoryformatversion = 0\n\tbare = false\n\tworktree = {root}\n[filter \"x\"]\n\tclean = touch {} && cat\n", marker.display()).as_bytes()).unwrap();
    // S14 narrowing: `.gitattributes` is the person's to write now; put there, as before.
    assert!(prot(&upload(&fx, ".gitattributes", b"a.txt filter=x\n")));
    std::fs::write(fx.root.join(".gitattributes"), "a.txt filter=x\n").unwrap();
    upload(&fx, "a.txt", b"hello\n").unwrap();
    // Never a HEAD.
    for p in ["HEAD", "head", "Head", "sub/HEAD", "HE\u{200c}AD", "objects/../HEAD"] {
        for op in ["write_begin", "create", "mkdir"] {
            assert!(fx.op(op, p).is_err(), "{op} {p}");
        }
    }
    for (op, from, to) in [("rename", "a.txt", "HEAD"), ("rename", "a.txt", "hEaD"), ("move", "a.txt", "sub/HEAD"), ("move", "config", "sub/Head")] {
        assert!(refused_for(&fx.op_to(op, from, to), "HEAD"), "{op} {from} -> {to}");
    }
    assert!(std::fs::symlink_metadata(fx.root.join("HEAD")).is_err() && std::fs::symlink_metadata(fx.root.join("sub/HEAD")).is_err());
    // The desktop's Files and Changes panels (defaults/mods/{files,changes}/main.js) run exactly this.
    let panels = |dir: &Path, extra: &[&str]| {
        Command::new("git")
            .arg("-C")
            .arg(dir)
            .args(extra)
            .args(["--no-optional-locks", "-c", "core.fsmonitor=false", "status", "--porcelain=v1", "-z", "--no-renames", "--untracked-files=all"])
            .env("GIT_CONFIG_NOSYSTEM", "1")
            .env("GIT_CEILING_DIRECTORIES", &fx.base)
            .output()
            .unwrap()
    };
    // Same size, an older time: git re-reads the file (and would run its clean filter).
    let age = |p: &Path| std::fs::File::options().write(true).open(p).unwrap().set_modified(std::time::SystemTime::now() - std::time::Duration::from_secs(3600)).unwrap();
    for dir in [fx.root.clone(), fx.root.join("sub")] {
        let o = panels(&dir, &[]);
        assert!(!o.status.success() && !marker.exists(), "no repository at {}: {}", dir.display(), String::from_utf8_lossy(&o.stderr));
    }
    // The positive control.
    std::fs::write(fx.root.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    let o = Command::new("git").arg("-C").arg(&fx.root).args(["--git-dir=.", "--work-tree=.", "-c", "filter.x.clean=cat", "update-index", "--add", "a.txt"]).env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
    assert!(o.status.success(), "{}", String::from_utf8_lossy(&o.stderr));
    for dir in [fx.root.clone(), fx.root.join("sub")] {
        age(&fx.root.join("a.txt"));
        let _ = panels(&dir, &[]);
        assert!(marker.exists(), "the control is real: from {} the panels' argv runs the planted filter", dir.display());
        std::fs::remove_file(&marker).unwrap();
        age(&fx.root.join("a.txt"));
        let o = panels(&dir, &["-c", "safe.bareRepository=explicit"]);
        assert!(!o.status.success() && !marker.exists(), "safe.bareRepository=explicit refuses it from {}", dir.display());
    }
    // A folder that holds a HEAD (the person's): nothing in it is written from the Hub.
    for (op, p) in [("create", "new.txt"), ("mkdir", "sub/d"), ("write_begin", "objects/x"), ("trash", "config")] {
        assert!(refused_for(&fx.op(op, p), "HEAD"), "{op} {p}");
    }
    assert!(refused_for(&fx.op_to("rename", "config", "config.old"), "HEAD"));
}

/// S14 review round 2 (finding 2): a shared folder inside another (and a start folder) is never
/// renamed, moved or trashed from the Hub, nor a folder that holds one, so the folder git was
/// checked in stays at its path; and every git run of an op names the checked repository
/// (`--git-dir`, `--work-tree`), so a folder put at the root's path after the check (here
/// locally, as Files no longer can) is never taken for a repository, not even a planted bare
/// one (`safe.bareRepository=explicit` refuses that too). The positive control: plain git finds it
/// and runs its filter.
#[tokio::test]
async fn a_nested_shared_folder_never_moves_and_git_stays_on_the_checked_repository() {
    let mut fx = Fx::new("nested");
    let inner = fx.root.join("a/repo");
    repo(&inner);
    std::fs::write(inner.join("a.txt"), "a\n").unwrap();
    git(&inner, &["add", "a.txt"]);
    git(&inner, &["commit", "-q", "-m", "c1"]);
    std::fs::write(fx.root.join("a/other.txt"), "o\n").unwrap();
    std::fs::create_dir_all(fx.root.join("s/t")).unwrap();
    let inner = std::fs::canonicalize(&inner).unwrap();
    fx.policy.roots.push(Root { id: "inner".into(), label: "Inner".into(), path: inner.to_string_lossy().into_owned() });
    fx.policy.start_roots.push(fx.root.join("s/t").to_string_lossy().into_owned());
    for (op, from, to) in [("rename", "a/repo", "a/repo2"), ("move", "a", "b"), ("move", "a/repo", "repo"), ("rename", "s", "s2"), ("move", "s/t", "t")] {
        assert!(refused_for(&fx.op_to(op, from, to), "shared or start folder"), "{op} {from} -> {to}");
    }
    for p in ["a/repo", "a", "s", "s/t"] {
        assert!(refused_for(&fx.op("trash", p), "shared or start folder"), "trash {p}");
    }
    assert!(inner.join(".git").is_dir() && fx.root.join("s/t").is_dir());
    // Anything else in it still moves.
    fx.op_to("rename", "a/other.txt", "a/other2.txt").unwrap();
    // The op's git runs are pinned to the repository it checked.
    let checked = herdr_rea_connector::git::check_repo(&inner, &fx.policy).await.unwrap();
    assert_eq!(checked.git_dir, inner.join(".git"));
    let marker = fx.base.join("FILTER-RAN");
    std::fs::rename(&inner, fx.root.join("a/repo.real")).unwrap();
    std::fs::create_dir_all(inner.join("objects")).unwrap();
    std::fs::create_dir_all(inner.join("refs/heads")).unwrap();
    std::fs::write(inner.join("HEAD"), "ref: refs/heads/main\n").unwrap();
    std::fs::write(inner.join("config"), format!("[core]\n\trepositoryformatversion = 0\n\tbare = false\n\tworktree = {}\n[filter \"x\"]\n\tclean = touch {} && cat\n", inner.display(), marker.display())).unwrap();
    std::fs::write(inner.join(".gitattributes"), "a.txt filter=x\n").unwrap();
    std::fs::write(inner.join("a.txt"), "swapped\n").unwrap();
    let o = herdr_rea_connector::git::run_in(&checked, &["add", "--", "a.txt"], false).await.unwrap();
    assert!(!o.ok && !marker.exists(), "pinned: {}", o.stderr);
    let o = herdr_rea_connector::git::run(&inner, &["add", "--", "a.txt"], false).await.unwrap();
    assert!(!o.ok && !marker.exists(), "discovery refuses a bare repository too: {}", o.stderr);
    let _ = Command::new("git").arg("-C").arg(&inner).args(["add", "--", "a.txt"]).env("GIT_CEILING_DIRECTORIES", fx.root.join("a")).output().unwrap();
    assert!(marker.exists(), "the control is real: plain git takes the planted repository and runs its filter");
}

/// S14 review round 2 (finding 4): an upload's temporary name is reserved (no client renames a
/// file to it or the temporary file away), and abort and a failed finish remove, or link in, only
/// the upload's own file: one swapped in under that name (locally here) survives.
#[test]
fn an_upload_removes_or_links_in_only_its_own_temporary_file() {
    let fx = Fx::new("tempswap");
    fx.op("mkdir", "a").unwrap();
    let a = fx.root.join("a");
    std::fs::write(a.join("thesis.docx"), "THESIS").unwrap();
    let begin = |name: &str| -> (FilesParams, String) {
        let v = fx.op("write_begin", &format!("a/{name}")).unwrap();
        let t = v["transfer"].as_str().unwrap().to_owned();
        let mut p = fx.params(&format!("a/{name}"));
        p.transfer = Some(t.clone());
        (p, format!(".{name}.rea-upload-{t}"))
    };
    let (p, temp) = begin("f");
    assert!(a.join(&temp).is_file());
    for (op, from, to) in [("rename", "a/thesis.docx".to_owned(), format!("a/{temp}")), ("rename", format!("a/{temp}"), "a/junk".to_owned()), ("move", format!("a/{temp}"), "junk".to_owned())] {
        assert!(refused_or_prot(&fx.op_to(op, &from, &to), "reserved"), "{op} {from} -> {to}");
    }
    let tp = format!("a/{temp}");
    for (op, path) in [("create", "a/.x.rea-upload-tr_00"), ("write_begin", "a/.y.REA-UPLOAD-1"), ("trash", tp.as_str()), ("duplicate", tp.as_str())] {
        assert!(refused_or_prot(&fx.op(op, path), "reserved"), "{op} {path}");
    }
    // Swapped anyway: abort removes only its own file.
    std::fs::rename(a.join(&temp), a.join("junk")).unwrap();
    std::fs::rename(a.join("thesis.docx"), a.join(&temp)).unwrap();
    fx.run("write_abort", p).unwrap();
    assert_eq!(std::fs::read_to_string(a.join(&temp)).unwrap(), "THESIS", "the person's file survives an abort");
    std::fs::rename(a.join(&temp), a.join("thesis.docx")).unwrap();
    std::fs::remove_file(a.join("junk")).unwrap();
    // ...and a finish links in only its own file, and removes nothing else.
    let (mut p, temp) = begin("g");
    p.offset = Some(0);
    p.data = Some(rea_protocol::ids::b64u_encode(b"upload"));
    fx.run("write_chunk", p.clone()).unwrap();
    p.offset = None;
    p.data = None;
    std::fs::rename(a.join(&temp), a.join("junk")).unwrap();
    std::fs::rename(a.join("thesis.docx"), a.join(&temp)).unwrap();
    let e = fx.run("write_finish", p).unwrap_err();
    assert!(e.message.contains("temporary file was changed"), "{e:?}");
    assert!(!a.join("g").exists(), "nothing linked in");
    assert_eq!(std::fs::read_to_string(a.join(&temp)).unwrap(), "THESIS", "the person's file survives a finish");
    // A finish whose name was taken meanwhile removes its own temporary file, nothing else.
    std::fs::rename(a.join(&temp), a.join("thesis.docx")).unwrap();
    let (mut p, temp) = begin("h");
    std::fs::write(a.join("h"), "someone else's").unwrap();
    p.offset = None;
    assert!(fx.run("write_finish", p).unwrap_err().message.contains("already exists"));
    assert!(!a.join(&temp).exists() && std::fs::read_to_string(a.join("h")).unwrap() == "someone else's");
    assert_eq!(std::fs::read_to_string(a.join("thesis.docx")).unwrap(), "THESIS");
}

/// S14 review: the repository must be the root itself. A `.git` file naming a repository outside
/// the roots, and a root whose parent folder's name holds ':' (git splits
/// GIT_CEILING_DIRECTORIES there and walks up), never reach another repository. A linked
/// worktree of a repository under the policy still works.
#[tokio::test]
async fn a_gitdir_file_or_a_separator_in_the_parent_never_reaches_another_repository() {
    let mut fx = Fx::new("gitdir");
    // A repository outside every root, with a change.
    let secret = fx.outside.join("secret-repo");
    repo(&secret);
    std::fs::write(secret.join("s.txt"), "TOPSECRET\n").unwrap();
    git(&secret, &["add", "s.txt"]);
    git(&secret, &["commit", "-q", "-m", "secret"]);
    std::fs::write(secret.join("s.txt"), "changed\n").unwrap();
    // The root holds only a `.git` file naming it (planted locally: Files refuses to write one).
    assert!(refused(&fx.op("write_begin", ".git")));
    std::fs::write(fx.root.join(".git"), format!("gitdir: {}/.git\n", secret.display())).unwrap();
    std::fs::write(fx.root.join("s.txt"), "root\n").unwrap();
    // The positive control: plain git follows it.
    assert!(git(&fx.root, &["diff", "--no-color"]).contains("-TOPSECRET"), "the control is real");
    for op in ["status", "diff", "branch", "worktree_list"] {
        let e = g(&fx, op, gp("r1")).await.unwrap_err();
        assert_eq!((e.code.as_str(), e.message.contains("not a git repository")), ("not_found", true), "{op}: {e:?}");
    }
    let mut p = gp("r1");
    p.paths = Some(vec!["s.txt".into()]);
    assert_eq!(code(&g(&fx, "stage", p).await), "not_found");
    let mut p = gp("r1");
    p.message = Some("never".into());
    assert_eq!(code(&g(&fx, "commit", p).await), "not_found");
    assert_eq!(git(&secret, &["rev-list", "--count", "HEAD"]).trim(), "1");
    assert_eq!(git(&secret, &["diff", "--cached", "--name-only"]).trim(), "", "nothing staged there");
    // ':' in the root's parent: <base>/c:x/outer is a repository, the root is its folder inner.
    let outer = fx.base.join("c:x/outer");
    repo(&outer);
    std::fs::create_dir_all(outer.join("inner")).unwrap();
    std::fs::write(outer.join("inner/i.txt"), "i\n").unwrap();
    git(&outer, &["add", "inner/i.txt"]);
    git(&outer, &["commit", "-q", "-m", "outer"]);
    let inner = std::fs::canonicalize(outer.join("inner")).unwrap();
    // The positive control: with the ceiling at the parent, plain git still walks up to outer.
    let o = Command::new("git").arg("-C").arg(&inner).args(["rev-parse", "--show-toplevel"]).env("GIT_CEILING_DIRECTORIES", &outer).env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
    assert_eq!(String::from_utf8_lossy(&o.stdout).trim(), outer.to_string_lossy(), "the control is real: git split the ceiling at ':'");
    fx.policy.roots.push(Root { id: "colon".into(), label: "Colon".into(), path: inner.to_string_lossy().into_owned() });
    for op in ["status", "diff"] {
        let e = g(&fx, op, gp("colon")).await.unwrap_err();
        assert_eq!(e.code.as_str(), "not_found", "{op}: {e:?}");
    }
    let mut p = gp("colon");
    p.message = Some("never".into());
    assert_eq!(code(&g(&fx, "commit", p).await), "not_found");
    assert_eq!(git(&outer, &["rev-list", "--count", "HEAD"]).trim(), "1");
    // A root whose own repository sets core.worktree to the folder around it: its git dir is
    // `<root>/.git`, but git would act on the parent's files (the top level must be the root).
    let wtp = fx.base.join("wtp");
    let b = wtp.join("b");
    repo(&b);
    std::fs::write(wtp.join("parent.txt"), "parent\n").unwrap();
    git(&b, &["config", "core.worktree", &wtp.to_string_lossy()]);
    assert_eq!(git(&b, &["rev-parse", "--show-toplevel"]).trim(), wtp.to_string_lossy(), "the control is real");
    fx.policy.roots.push(Root { id: "b".into(), label: "B".into(), path: b.to_string_lossy().into_owned() });
    let e = g(&fx, "status", gp("b")).await.unwrap_err();
    assert_eq!(e.code.as_str(), "not_found", "{e:?}");
    // A linked worktree whose repository lies under the policy: allowed; without it: refused.
    let main = fx.base.join("main");
    repo(&main);
    std::fs::write(main.join("m.txt"), "m\n").unwrap();
    git(&main, &["add", "m.txt"]);
    git(&main, &["commit", "-q", "-m", "m"]);
    let wt = fx.base.join("wt");
    git(&main, &["worktree", "add", "-q", "-b", "feature", &wt.to_string_lossy()]);
    fx.policy.roots.push(Root { id: "wt".into(), label: "Worktree".into(), path: wt.to_string_lossy().into_owned() });
    assert_eq!(code(&g(&fx, "status", gp("wt")).await), "not_found", "its repository is not shared");
    fx.policy.roots.push(Root { id: "main".into(), label: "Main".into(), path: main.to_string_lossy().into_owned() });
    let s = g(&fx, "status", gp("wt")).await.unwrap();
    assert_eq!(s["branch"], "feature");
    assert_eq!(g(&fx, "status", gp("main")).await.unwrap()["branch"], "main");
}

/// S14 review: every step of an upload checks the live policy. A root no longer shared, a root
/// folder replaced at its path, or the upload's folder moved out of the root drops the upload and
/// its temporary file (`not_found`), never finishing it; a policy that turns Files off or changes
/// the roots ends every upload at once; one cleared while a chunk held it is never put back.
#[test]
fn an_upload_ends_when_its_folder_stops_being_shared_or_moves() {
    let mut fx = Fx::new("uplive");
    fx.op("mkdir", "d").unwrap();
    let begin = |fx: &Fx, path: &str| -> FilesParams {
        let v = fx.op("write_begin", path).unwrap();
        let mut p = fx.params(path);
        p.transfer = v["transfer"].as_str().map(str::to_owned);
        p.offset = Some(0);
        p.data = Some(rea_protocol::ids::b64u_encode(b"0123456789"));
        fx.run("write_chunk", p.clone()).unwrap();
        p.offset = Some(10);
        p
    };
    // The root removed from the policy: finish answers not_found, nothing appears, no temporary file.
    let p = begin(&fx, "d/a.bin");
    assert_eq!(temps(&fx.root.join("d")).len(), 1);
    let saved = fx.policy.clone();
    fx.policy.roots.clear();
    let mut f = p.clone();
    f.data = None;
    assert_eq!(code(&fx.run("write_finish", f)), "not_found");
    assert!(temps(&fx.root.join("d")).is_empty() && !fx.root.join("d/a.bin").exists());
    assert!(fx.transfers.is_empty());
    fx.policy = saved.clone();
    // The upload's folder moved out of the root: the next chunk is not_found, its temporary file
    // removed (where the folder is now), nothing written there.
    let p = begin(&fx, "d/b.bin");
    std::fs::rename(fx.root.join("d"), fx.outside.join("d")).unwrap();
    std::fs::create_dir(fx.root.join("d")).unwrap();
    assert_eq!(code(&fx.run("write_chunk", p)), "not_found");
    assert!(temps(&fx.outside.join("d")).is_empty() && std::fs::read_dir(fx.outside.join("d")).unwrap().count() == 0);
    // The root's folder replaced at the same path: finish is not_found, nothing in either.
    let p = begin(&fx, "d/c.bin");
    std::fs::rename(&fx.root, fx.base.join("root.old")).unwrap();
    std::fs::create_dir_all(fx.root.join("d")).unwrap();
    let mut f = p.clone();
    f.data = None;
    assert_eq!(code(&fx.run("write_finish", f)), "not_found");
    assert!(temps(&fx.base.join("root.old/d")).is_empty() && !fx.root.join("d/c.bin").exists() && !fx.base.join("root.old/d/c.bin").exists());
    // A policy change ends uploads under way when Files goes off, the roots change or remote
    // access goes off; another change keeps them.
    let mut off = saved.clone();
    off.capabilities.files = false;
    let mut other_roots = saved.clone();
    other_roots.roots.push(Root { id: "r9".into(), label: "Nine".into(), path: fx.outside.to_string_lossy().into_owned() });
    let mut no_remote = saved.clone();
    no_remote.remote_access = false;
    let mut git_off = saved.clone();
    git_off.capabilities.git = false;
    for (new, ends) in [(&git_off, false), (&off, true), (&other_roots, true), (&no_remote, true)] {
        let _ = begin(&fx, "d/e.bin");
        fx.transfers.policy_changed(&saved, new);
        assert_eq!((fx.transfers.len(), temps(&fx.root.join("d")).len()), if ends { (0, 0) } else { (1, 1) }, "ends={ends}");
        fx.transfers.clear();
        assert!(temps(&fx.root.join("d")).is_empty());
    }
}

/// S14 review: temporary files never outlive the connector: dropping the uploads removes them,
/// and a journal left by a run that crashed is swept at the next start (only upload temporary
/// files, nothing else it names).
#[test]
fn upload_temporary_files_never_outlive_the_connector() {
    let fx = Fx::new("journal");
    let journal = fx.base.join("uploads.json");
    let t = Transfers::open(journal.clone());
    let v = files::run_with("write_begin", &fx.params("a.bin"), &fx.policy, &t, CLIENT, Some(&fx.trash), Some(&fx.app_home)).unwrap();
    assert!(v["transfer"].is_string());
    assert_eq!(temps(&fx.root).len(), 1);
    let listed: Vec<files::JournalEntry> = serde_json::from_slice(&std::fs::read(&journal).unwrap()).unwrap();
    assert_eq!(listed.len(), 1);
    assert!(listed[0].path.ends_with(&temps(&fx.root)[0]), "{listed:?}");
    use std::os::unix::fs::MetadataExt;
    let m = std::fs::metadata(fx.root.join(&temps(&fx.root)[0])).unwrap();
    assert_eq!((listed[0].dev, listed[0].ino), (m.dev(), m.ino()), "the journal records the file itself");
    drop(t);
    assert!(temps(&fx.root).is_empty(), "dropped with the uploads");
    let listed: Vec<files::JournalEntry> = serde_json::from_slice(&std::fs::read(&journal).unwrap()).unwrap();
    assert!(listed.is_empty());
    // A crash left one behind: swept at the next start; other files it names are never touched,
    // nor a file put under a recorded name since (S14 review round 2: device and inode).
    let entry = |p: &Path, id: Option<(u64, u64)>| {
        let (dev, ino) = id.unwrap_or_else(|| std::fs::symlink_metadata(p).map(|m| (m.dev(), m.ino())).unwrap_or((0, 0)));
        files::JournalEntry { path: p.to_string_lossy().into_owned(), dev, ino }
    };
    let stale = fx.root.join(".a.bin.rea-upload-tr_0123456789abcdef0123456789abcdef");
    std::fs::write(&stale, "partial").unwrap();
    std::fs::write(fx.root.join("keep.txt"), "keep").unwrap();
    // The recorded identity is another file's (the upload's own file is gone; this one took
    // its name).
    let other = std::fs::metadata(fx.root.join("keep.txt")).map(|m| (m.dev(), m.ino())).unwrap();
    let swapped = fx.root.join(".c.rea-upload-tr_0a0a");
    std::fs::write(&swapped, "the person's file, renamed here since").unwrap();
    std::os::unix::fs::symlink(fx.outside.join("secret"), fx.root.join(".b.rea-upload-tr_00ff")).unwrap();
    let names = vec![
        entry(&stale, None),
        entry(&swapped, Some(other)),
        entry(&fx.root.join("keep.txt"), None),
        entry(&fx.outside.join("secret"), None),
        entry(&fx.root.join(".b.rea-upload-tr_00ff"), None),
    ];
    std::fs::write(&journal, serde_json::to_vec(&names).unwrap()).unwrap();
    let t = Transfers::open(journal.clone());
    assert!(!stale.exists(), "swept");
    assert!(swapped.exists(), "another file under a recorded name is never removed");
    assert!(fx.root.join("keep.txt").exists() && fx.outside.join("secret").exists(), "not an upload's temporary file");
    assert!(std::fs::symlink_metadata(fx.root.join(".b.rea-upload-tr_00ff")).is_ok(), "a link is never removed");
    assert!(t.is_empty());
    // An older journal (paths only) removes nothing.
    drop(t);
    std::fs::write(&stale, "partial").unwrap();
    std::fs::write(&journal, serde_json::to_vec(&vec![stale.to_string_lossy().into_owned()]).unwrap()).unwrap();
    let t = Transfers::open(journal.clone());
    assert!(stale.exists(), "nothing removed without its identity");
    assert!(t.is_empty());
    assert!(files::is_upload_temp(".x.rea-upload-tr_ab12") && files::is_upload_temp(".rea-upload-tr_ab12") && !files::is_upload_temp("x.rea-upload-tr_ab") && !files::is_upload_temp(".x.rea-upload-tr_zz"));
}


// ---- S14 review round 3 ------------------------------------------------------------------------------

/// Every entry under `dir` (not followed), relative, whose name is `HEAD` or `commondir`.
fn git_markers(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            let ft = e.file_type().unwrap();
            let n = e.file_name().to_string_lossy().to_ascii_lowercase();
            if n == "head" || n == "commondir" {
                out.push(e.path().strip_prefix(dir).unwrap().to_path_buf());
            }
            if ft.is_dir() {
                stack.push(e.path());
            }
        }
    }
    out
}

/// Names under `dir` (deep, not followed) that hold a copy's temporary mark.
fn dup_temps(dir: &Path) -> Vec<PathBuf> {
    contents_all(dir).into_iter().filter(|p| p.to_string_lossy().to_ascii_lowercase().contains(".rea-dup-")).collect()
}

/// Every path under `dir` (deep, not followed), folders included.
fn contents_all(dir: &Path) -> Vec<PathBuf> {
    let mut out = Vec::new();
    let mut stack = vec![dir.to_path_buf()];
    while let Some(d) = stack.pop() {
        for e in std::fs::read_dir(&d).into_iter().flatten().flatten() {
            out.push(e.path());
            if e.file_type().unwrap().is_dir() {
                stack.push(e.path());
            }
        }
    }
    out
}

/// S14 review round 3 (finding 1, the judge's PoC): a duplicate of the person's git directory
/// (`.bare` in the single-root layout, a `proj.git` repository, a folder holding one) raced by a
/// client renaming the copy's `config` aside and moving its own `config` (or a `commondir`) in.
/// Before: the copy was built in the open with HEAD copied late, so the race left a folder holding
/// the person's HEAD and the client's filter, which two renames swapped in for `.bare` and git then
/// ran. Now: the duplicate is refused (nothing copied, no half-made copy, nothing reserved left),
/// the client's renames into a copy find none, `.bare` is never renamed, moved or trashed, and
/// git still uses the person's own `.bare` and runs nothing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn no_duplicate_or_move_ever_makes_a_git_directory() {
    let fx = Fx::new("dupgit");
    let marker = fx.base.join("FILTER-RAN");
    let src = fx.base.join("src");
    repo(&src);
    for i in 0..200 {
        std::fs::write(src.join(format!("f{i}.txt")), format!("{i}\n")).unwrap();
    }
    git(&src, &["add", "."]);
    git(&src, &["commit", "-q", "-m", "c1"]);
    // The single-root `.bare` layout (the judge's fixture), a `proj.git` beside it, and a folder
    // holding a repository deeper down.
    git(&fx.root, &["clone", "-q", "--bare", "--no-local", &src.to_string_lossy(), ".bare"]);
    std::fs::write(fx.root.join(".git"), "gitdir: ./.bare\n").unwrap();
    git(&fx.root, &["config", "core.bare", "false"]);
    for (k, v) in [("user.name", "S14"), ("user.email", "s14@example.invalid"), ("commit.gpgsign", "false"), ("core.hooksPath", "/dev/null")] {
        git(&fx.root, &["config", k, v]);
    }
    git(&fx.root, &["reset", "-q", "--hard"]);
    git(&fx.root, &["clone", "-q", "--bare", "--no-local", &src.to_string_lossy(), "proj.git"]);
    std::fs::create_dir_all(fx.root.join("holder/deeper")).unwrap();
    git(&fx.root.join("holder/deeper"), &["clone", "-q", "--bare", "--no-local", &src.to_string_lossy(), "inner.git"]);
    std::fs::create_dir_all(fx.root.join("wtgit")).unwrap();
    std::fs::write(fx.root.join("wtgit/HEAD.txt"), "not a marker\n").unwrap();
    let bare_before = snapshot(&fx.root.join(".bare"));
    let proj_before = snapshot(&fx.root.join("proj.git"));
    let cfg = format!("[core]\n\trepositoryformatversion = 0\n\tbare = false\n[filter \"x\"]\n\tclean = touch {} && cat\n", marker.display());
    fx.op("mkdir", "evil").unwrap();
    upload(&fx, "evil/config", cfg.as_bytes()).unwrap();
    upload(&fx, "evil/cd", b"../evil\n").unwrap();
    let attempts: usize = std::env::var("REA_DUP_ATTEMPTS").ok().and_then(|v| v.parse().ok()).unwrap_or(20);
    for source in [".bare", "proj.git", "holder"] {
        let copy = format!("{source} copy");
        for _ in 0..attempts {
            let done = AtomicBool::new(false);
            let (dup, moved) = std::thread::scope(|s| {
                let mover = s.spawn(|| {
                    let mut moved = 0u32;
                    while !done.load(Ordering::Relaxed) {
                        let _ = fx.op_to("rename", &format!("{copy}/config"), &format!("{copy}/c.old"));
                        if fx.op_to("move", "evil/config", &format!("{copy}/config")).is_ok() {
                            moved += 1;
                        }
                        // A commondir pointing at the client's folder: the name is reserved.
                        let r = fx.op_to("move", "evil/cd", &format!("{copy}/commondir"));
                        assert!(r.is_err(), "{r:?}");
                        if r.as_ref().unwrap_err().refused {
                            assert!(prot(&r) || r.unwrap_err().message.contains("commondir"));
                        }
                    }
                    moved
                });
                let dup = fx.op("duplicate", source);
                done.store(true, Ordering::Relaxed);
                (dup, mover.join().unwrap())
            });
            assert!(refused_or_prot(&dup, "HEAD"), "{source}: {dup:?}");
            assert_eq!(moved, 0, "{source}: nothing was moved into a copy");
            assert!(!fx.root.join(&copy).exists(), "{source}: no copy");
        }
    }
    // A folder that holds a git directory moved into the source while it is copied: every
    // duplicate either copies no git directory or is refused, and none leaves a copy behind half
    // made (the copy reads every folder again, after the measure).
    let person = fx.root.join("person");
    std::fs::create_dir_all(person.join("proj")).unwrap();
    git(&person.join("proj"), &["clone", "-q", "--bare", "--no-local", &src.to_string_lossy(), ".bare"]);
    fx.op("mkdir", "big").unwrap();
    for i in 0..300 {
        std::fs::write(fx.root.join(format!("big/f{i:03}.txt")), format!("{i}\n")).unwrap();
    }
    let (mut ok, mut refusedn, mut gone) = (0, 0, 0);
    let done = AtomicBool::new(false);
    std::thread::scope(|s| {
        let mover = s.spawn(|| {
            while !done.load(Ordering::Relaxed) {
                let _ = fx.op_to("move", "person/proj", "big/zz-proj");
                std::thread::sleep(std::time::Duration::from_millis(1));
                let _ = fx.op_to("move", "big/zz-proj", "person/proj");
                std::thread::sleep(std::time::Duration::from_millis(15));
            }
        });
        for _ in 0..attempts * 3 {
            match fx.op("duplicate", "big") {
                Ok(v) => {
                    let c = fx.root.join(v["path"].as_str().unwrap());
                    assert!(git_markers(&c).is_empty(), "a copy holds no git directory: {:?}", git_markers(&c));
                    std::fs::remove_dir_all(&c).unwrap();
                    ok += 1;
                }
                // Refused (a git directory seen), or an entry moved away while it was read.
                Err(f) if f.refused => {
                    // S14 narrowing: the folder moved in holds `.bare` (a dot name) too.
                    assert!(f.message.contains("HEAD") || f.code.as_str() == "protected_path", "{f:?}");
                    refusedn += 1;
                }
                Err(f) => {
                    assert_eq!(f.code.as_str(), "not_found", "{f:?}");
                    gone += 1;
                }
            }
        }
        done.store(true, Ordering::Relaxed);
        mover.join().unwrap();
    });
    eprintln!("moved-in race: {ok} copies, {refusedn} refusals, {gone} not found");
    assert!(ok > 0 && refusedn > 0, "both outcomes: {ok} copies, {refusedn} refusals, {gone} not found");
    if fx.root.join("big/zz-proj").exists() {
        std::fs::rename(fx.root.join("big/zz-proj"), person.join("proj")).unwrap();
    }
    assert!(person.join("proj/.bare/HEAD").is_file(), "the person's repository is intact");
    // The same at the worst moment, deterministically: moved in after the measure, before the
    // copy reads the folder (the copy checks every folder it reads again).
    let (from, to) = (person.join("proj"), fx.root.join("big/zz-proj"));
    files::after_measure_on_this_thread(move || std::fs::rename(&from, &to).unwrap());
    let r = fx.op("duplicate", "big");
    assert!(refused_or_prot(&r, "HEAD"), "moved in after the measure: {r:?}");
    assert!(!fx.root.join("big copy").exists() && dup_temps(&fx.root).is_empty(), "nothing left: {:?}", dup_temps(&fx.root));
    std::fs::rename(fx.root.join("big/zz-proj"), person.join("proj")).unwrap();
    // No commondir is ever written (it would point a git directory at the client's folder).
    for (op, p, to) in [("create", "evil/commondir", None), ("mkdir", "evil/CommonDir", None), ("rename", "evil/cd", Some("evil/commondir"))] {
        let r = match to {
            Some(t) => fx.op_to(op, p, t),
            None => fx.op(op, p),
        };
        assert!(refused_for(&r, "commondir"), "{op} {p}: {r:?}");
    }
    assert!(dup_temps(&fx.root).is_empty(), "no copy left half made: {:?}", dup_temps(&fx.root));
    // The judge's swap: a git directory is never renamed, moved or trashed.
    for (op, from, to) in [("rename", ".bare", Some(".bare.orig")), ("move", ".bare", Some("evil/.bare")), ("trash", ".bare", None), ("rename", "proj.git", Some("p.git")), ("trash", "proj.git", None), ("rename", "holder/deeper/inner.git", Some("holder/deeper/x"))] {
        let r = match to {
            Some(t) => fx.op_to(op, from, t),
            None => fx.op(op, from),
        };
        assert!(refused_or_prot(&r, "HEAD"), "{op} {from}: {r:?}");
        if !from.starts_with('.') {
            assert!(refused_for(&r, "HEAD"), "names without a dot: round 3's rule: {op} {from}: {r:?}");
        }
    }
    // A folder holding one moves as a whole (the repository stays the person's), and a folder
    // whose files merely mention HEAD is copied.
    fx.op_to("rename", "holder", "holder2").unwrap();
    assert!(fx.root.join("holder2/deeper/inner.git/HEAD").is_file());
    assert_eq!(fx.op("duplicate", "wtgit").unwrap()["path"], "wtgit copy");
    assert_eq!(snapshot(&fx.root.join(".bare")), bare_before, ".bare unchanged");
    assert_eq!(snapshot(&fx.root.join("proj.git")), proj_before, "proj.git unchanged");
    // git: the person's own .bare, and nothing of the client's runs (S14 narrowing: the client
    // cannot write `.gitattributes` any more; put there as the person might).
    assert!(prot(&upload(&fx, ".gitattributes", b"* filter=x\n")));
    std::fs::write(fx.root.join(".gitattributes"), "* filter=x\n").unwrap();
    fx.op("create", "n1.txt").unwrap();
    let canon = std::fs::canonicalize(&fx.root).unwrap();
    let checked = herdr_rea_connector::git::check_repo(&canon, &fx.policy).await.unwrap();
    assert_eq!(checked.git_dir, canon.join(".bare"));
    let mut p = gp("r1");
    p.paths = Some(vec!["n1.txt".into()]);
    g(&fx, "stage", p).await.unwrap();
    let _ = Command::new("git").arg("-C").arg(&fx.root).args(["status", "--short"]).env("GIT_CONFIG_NOSYSTEM", "1").output().unwrap();
    assert!(!marker.exists(), "no filter of the client's ran");
}

/// S14 review round 3 (finding 1, items 2 and 5): a copy is built under a reserved hidden name no
/// client can write into, appears under its copy name only once complete, and a copy that fails
/// is removed (it used to stay, and the next copy name was tried).
#[test]
fn a_copy_is_built_out_of_reach_and_never_left_half_made() {
    let fx = Fx::new("dupbuild");
    fx.op("mkdir", "big").unwrap();
    for i in 0..400 {
        std::fs::write(fx.root.join(format!("big/f{i:03}.txt")), vec![b'x'; 4096]).unwrap();
    }
    fx.op("mkdir", "evil").unwrap();
    upload(&fx, "evil/config", b"[filter \"x\"]\n").unwrap();
    // While copies are built: whatever hidden name one has, no write reaches into it.
    let done = AtomicBool::new(false);
    let (tries, seen) = std::thread::scope(|s| {
        let writer = s.spawn(|| {
            let (mut tries, mut seen) = (0u32, 0u32);
            while !done.load(Ordering::Relaxed) {
                for e in std::fs::read_dir(&fx.root).unwrap().flatten() {
                    let n = e.file_name().to_string_lossy().into_owned();
                    if !n.contains(".rea-dup-") {
                        continue;
                    }
                    seen += 1;
                    for r in [fx.op("create", &format!("{n}/planted")), fx.op_to("move", "evil/config", &format!("{n}/config")), fx.op("mkdir", &format!("{n}/d")), fx.op("write_begin", &format!("{n}/up")), fx.op_to("rename", &n, "taken")] {
                        tries += 1;
                        assert!(refused_or_prot(&r, "reserved"), "{n}: {r:?}");
                    }
                }
            }
            (tries, seen)
        });
        for i in 0..6 {
            let v = fx.op("duplicate", "big").unwrap();
            let want = if i == 0 { "big copy".to_owned() } else { format!("big copy {}", i + 1) };
            assert_eq!(v["path"], want);
            let n = std::fs::read_dir(fx.root.join(&want)).unwrap().count();
            assert_eq!(n, 400, "complete when it appears");
        }
        done.store(true, Ordering::Relaxed);
        writer.join().unwrap()
    });
    eprintln!("hidden copies seen {seen}, writes tried into them {tries}");
    assert!(seen > 0, "copies are built under a reserved hidden name (seen while they were built)");
    assert!(fx.root.join("evil/config").is_file());
    assert!(contents_all(&fx.root).iter().all(|p| !p.ends_with("planted")));
    assert!(dup_temps(&fx.root).is_empty());
    // A copy that fails (a file it cannot read) is removed; no copy name is taken.
    if !rustix::process::getuid().is_root() {
        use std::os::unix::fs::PermissionsExt;
        fx.op("mkdir", "locked").unwrap();
        for i in 0..20 {
            std::fs::write(fx.root.join(format!("locked/a{i:02}")), "a").unwrap();
        }
        std::fs::write(fx.root.join("locked/zz-secret"), "s").unwrap();
        std::fs::set_permissions(fx.root.join("locked/zz-secret"), std::fs::Permissions::from_mode(0o000)).unwrap();
        let r = fx.op("duplicate", "locked");
        assert!(r.is_err(), "{r:?}");
        assert!(!fx.root.join("locked copy").exists() && dup_temps(&fx.root).is_empty(), "nothing left: {:?}", dup_temps(&fx.root));
        let r = fx.op("duplicate", "locked/zz-secret");
        assert!(r.is_err() && !fx.root.join("locked/zz-secret copy").exists() && dup_temps(&fx.root).is_empty());
        std::fs::set_permissions(fx.root.join("locked/zz-secret"), std::fs::Permissions::from_mode(0o600)).unwrap();
        assert_eq!(fx.op("duplicate", "locked").unwrap()["path"], "locked copy");
    }
    // The names are reserved for every write.
    for (op, p) in [("create", ".x.rea-dup-0011"), ("mkdir", "a/.y.REA-DUP-1"), ("write_begin", ".rea-dup-ab")] {
        assert!(refused_or_prot(&fx.op(op, p), "reserved"), "{op} {p}");
    }
}

/// S14 review round 3 (finding 2, the judge's PoC A): a shared folder holding the app home (here
/// the person's home folder shared with Files on, control and start off). Before: a client could
/// read `device.key`, replace `connector/policy.json` (which the daemon applies live) and turn on
/// control, start and agent answers, or trash `connector/`. Now nothing in the app home is read
/// or written, through a link or not, and no folder holding it moves; git's own settings are
/// never written. The rest of the home folder is still shared.
#[test]
fn the_app_home_is_never_read_or_written_and_git_settings_never_written() {
    let mut fx = Fx::new("apphome");
    let app = fx.root.join(".config/herdr-rea");
    let home = herdr_rea_connector::paths::Home::resolve(Some(&app));
    home.ensure().unwrap();
    let pol = {
        let mut p = fx.policy.clone();
        p.capabilities.git = false;
        p
    };
    herdr_rea_connector::policy::save(&home, &pol).unwrap();
    std::fs::write(home.device_key(), "dummy-not-a-key\n").unwrap();
    std::fs::write(app.join("settings.json"), "{}\n").unwrap();
    std::fs::create_dir_all(app.join("mods")).unwrap();
    std::os::unix::fs::symlink(".config/herdr-rea/connector", fx.root.join("lnk")).unwrap();
    fx.app_home = app.clone();
    let before = snapshot(&app);
    let mut evil = pol.clone();
    evil.capabilities.control = true;
    evil.capabilities.start = true;
    evil.capabilities.agent_answer = true;
    let text = serde_json::to_vec_pretty(&evil).unwrap();
    // The judge's chain, and every other op, inside the app home or through a link into it.
    let c = ".config/herdr-rea/connector";
    for (op, path) in [("preview", format!("{c}/policy.json")), ("read_chunk", format!("{c}/device.key")), ("list", c.to_owned()), ("list", ".config/herdr-rea".to_owned()), ("stat", format!("{c}/device.key")), ("preview", "lnk/policy.json".to_owned()), ("read_chunk", "lnk/device.key".to_owned()), ("list", "lnk".to_owned())] {
        let mut p = fx.params(&path);
        p.offset = Some(0);
        assert!(refused_for(&fx.run(op, p), "app's own folder"), "{op} {path}");
    }
    assert!(refused_or_prot(&upload(&fx, &format!("{c}/p2.json"), &text), "app's own folder"));
    for (op, from, to) in [
        ("rename", format!("{c}/policy.json"), Some(format!("{c}/old.json"))),
        ("move", format!("{c}/policy.json"), Some("old.json".to_owned())),
        ("move", "evil.json".to_owned(), Some(format!("{c}/policy.json"))),
        ("create", ".config/herdr-rea/settings2.json".to_owned(), None),
        ("mkdir", ".config/herdr-rea/mods/evil".to_owned(), None),
        ("trash", c.to_owned(), None),
        ("trash", ".config/herdr-rea".to_owned(), None),
        ("trash", ".config".to_owned(), None),
        ("rename", ".config".to_owned(), Some(".config.old".to_owned())),
        ("move", ".config/herdr-rea".to_owned(), Some("x".to_owned())),
        ("duplicate", ".config".to_owned(), None),
        ("duplicate", c.to_owned(), None),
        ("create", "lnk/x".to_owned(), None),
    ] {
        std::fs::write(fx.root.join("evil.json"), &text).unwrap();
        let r = match to {
            Some(t) => fx.op_to(op, &from, &t),
            None => fx.op(op, &from),
        };
        assert!(r.as_ref().is_err_and(|f| f.refused), "{op} {from}: {r:?}");
    }
    assert_eq!(snapshot(&app), before, "the app home is unchanged");
    let now = herdr_rea_connector::policy::load(&home).unwrap();
    assert!(!now.capabilities.control && !now.capabilities.start && !now.capabilities.agent_answer);
    assert!(!fx.root.join(".config copy").exists() && dup_temps(&fx.root).is_empty());
    // The rest of the home folder is shared as before.
    assert!(fx.op("list", ".config").unwrap()["entries"].as_array().unwrap().iter().any(|e| e["name"] == "herdr-rea"));
    // S14 narrowing: dot-folders are read-only from the Hub now.
    assert!(prot(&fx.op("create", ".config/other.txt")));
    // A shared folder inside the app home: every op refused.
    let mut inner = fx.policy.clone();
    inner.roots = vec![Root { id: "in".into(), label: "In".into(), path: app.join("connector").to_string_lossy().into_owned() }];
    let mut p = fx.params("");
    p.root = "in".into();
    assert!(refused_for(&files::run_with("list", &p, &inner, &fx.transfers, CLIENT, Some(&fx.trash), Some(&app)), "app's own folder"));
    // git's own settings (the fixture's root stands in for the home folder): never written.
    let mut private = files::Private::new(Some(&app));
    private.kept = vec![files::planned(&fx.root.join(".gitconfig")), files::planned(&fx.root.join(".config/git"))];
    fx.private = Some(private);
    std::fs::write(fx.root.join("cfg.txt"), "[core]\n\thooksPath = /tmp\n").unwrap();
    for r in [fx.op("create", ".gitconfig"), upload(&fx, ".gitconfig", b"[x]\n"), fx.op_to("rename", "cfg.txt", ".gitconfig"), fx.op("mkdir", ".config/git")] {
        assert!(refused_or_prot(&r, "git's own settings"), "{r:?}");
    }
    // Once the person made them: still never written, moved or trashed; reads are fine.
    std::fs::write(fx.root.join(".gitconfig"), "[user]\n\tname = P\n").unwrap();
    std::fs::create_dir_all(fx.root.join(".config/git")).unwrap();
    for r in [upload(&fx, ".config/git/config", b"[x]\n"), fx.op("trash", ".gitconfig"), fx.op_to("rename", ".config/git", ".config/git2"), fx.op("create", ".config/git/attributes")] {
        assert!(refused_or_prot(&r, "git's own settings"), "{r:?}");
    }
    assert!(fx.op("preview", ".gitconfig").is_ok());
    assert!(!fx.root.join(".config/git/config").exists() && std::fs::read_to_string(fx.root.join(".gitconfig")).unwrap() == "[user]\n\tname = P\n");
}

/// S14 review round 3 (finding 3): on a file system without `RENAME_NOREPLACE` (NFS, sshfs: forced
/// here per thread) files still rename, move, trash, upload and duplicate through the
/// link-then-unlink fallback, folders are refused (nothing changed), and ops racing on the same
/// names never lose a file: the fallback runs one at a time and unlinks only the file it linked
/// (the deterministic swap is `files::linux::tests::the_rename_fallback_unlinks_only_the_file_it_linked`).
#[test]
fn the_rename_fallback_never_loses_a_file() {
    let fx = Fx::new("fallback");
    files::force_rename_fallback_on_this_thread(true);
    std::fs::write(fx.root.join("a.txt"), "A").unwrap();
    fx.op("mkdir", "d").unwrap();
    fx.op_to("rename", "a.txt", "b.txt").unwrap();
    fx.op_to("move", "b.txt", "d/b.txt").unwrap();
    assert_eq!(std::fs::read_to_string(fx.root.join("d/b.txt")).unwrap(), "A");
    std::fs::write(fx.root.join("c.txt"), "C").unwrap();
    assert!(fx.op_to("move", "d/b.txt", "c.txt").unwrap_err().message.contains("already exists"));
    assert_eq!(fx.op("duplicate", "c.txt").unwrap()["path"], "c copy.txt");
    upload(&fx, "up.bin", b"uploaded").unwrap();
    assert_eq!(std::fs::read(fx.root.join("up.bin")).unwrap(), b"uploaded");
    fx.op("trash", "c copy.txt").unwrap();
    assert_eq!(std::fs::read_to_string(fx.trash.join("files/c copy.txt")).unwrap(), "C");
    for r in [fx.op_to("rename", "d", "e"), fx.op("duplicate", "d")] {
        assert!(r.as_ref().is_err_and(|f| f.message.contains("without the risk of overwriting")), "{r:?}");
    }
    assert!(fx.root.join("d/b.txt").is_file() && !fx.root.join("e").exists() && dup_temps(&fx.root).is_empty());
    files::force_rename_fallback_on_this_thread(false);
    // Three ops racing on the same names (the finding's interleaving: A renames f -> g, C moves f
    // away, B moves the victim under f), every one through the fallback: every file survives.
    std::fs::write(fx.root.join("f"), "F").unwrap();
    std::fs::write(fx.root.join("v"), "VICTIM").unwrap();
    let rounds: usize = std::env::var("REA_FALLBACK_ROUNDS").ok().and_then(|v| v.parse().ok()).unwrap_or(3000);
    std::thread::scope(|s| {
        let pairs: [&[(&str, &str)]; 3] = [&[("f", "g"), ("g", "f")], &[("f", "h"), ("h", "f")], &[("v", "f"), ("f", "v")]];
        for moves in pairs {
            let fx = &fx;
            s.spawn(move || {
                files::force_rename_fallback_on_this_thread(true);
                for i in 0..rounds {
                    let (from, to) = moves[i % 2];
                    let _ = fx.op_to("rename", from, to);
                }
            });
        }
    });
    let mut left: Vec<String> = ["f", "g", "h", "v"].iter().filter_map(|n| std::fs::read_to_string(fx.root.join(n)).ok()).collect();
    left.sort();
    assert_eq!(left, vec!["F".to_owned(), "VICTIM".to_owned()], "both files survive, once each");
}

// ---- through the link ------------------------------------------------------------------------------

fn rcode(r: &rea_protocol::wire_connector::Response) -> String {
    r.error.as_ref().map(|e| e.code.as_str().to_owned()).unwrap_or_else(|| "ok".into())
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn files_and_git_off_are_capability_disabled_and_a_commit_is_never_replayed() {
    let fx = Fx::new("link");
    repo(&fx.root);
    std::fs::write(fx.root.join("a.txt"), "a\n").unwrap();
    git(&fx.root, &["add", "a.txt"]);
    let mut policy = fx.policy.clone();
    policy.capabilities.files = false;
    policy.capabilities.git = false;
    let mut env = start(policy, "files-link").await;
    let (mut conn, hello, _) = env.online().await;
    assert_eq!(hello.policy.roots.len(), 1);
    let before = env.core.call_count();
    let n = now();
    conn.request(1, "files.list", json!({"root": "r1", "path": ""}), None, n).await;
    assert_eq!(rcode(&conn.res(1).await), "capability_disabled");
    conn.request(2, "files.create", json!({"root": "r1", "path": "x.txt"}), Some(&op_id()), n).await;
    assert_eq!(rcode(&conn.res(2).await), "capability_disabled");
    conn.request(3, "git.commit", json!({"root": "r1", "message": "m"}), Some(&op_id()), n).await;
    assert_eq!(rcode(&conn.res(3).await), "capability_disabled");
    assert!(!fx.root.join("x.txt").exists());
    assert_eq!(env.core.call_count(), before, "files and git never touch the core");
    // Files on, git still off.
    let mut policy = fx.policy.clone();
    policy.capabilities.git = false;
    herdr_rea_connector::policy::save(&env.home, &policy).unwrap();
    let mut ok = false;
    for i in 0..40 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        conn.request(10 + i, "files.list", json!({"root": "r1", "path": ""}), None, now()).await;
        if conn.res(10 + i).await.ok {
            ok = true;
            break;
        }
    }
    assert!(ok, "files on within 4 s");
    conn.request(60, "git.status", json!({"root": "r1"}), None, now()).await;
    assert_eq!(rcode(&conn.res(60).await), "capability_disabled");
    // Both on: a commit needs an op_id and a fresh issued_at, and runs once per op_id.
    herdr_rea_connector::policy::save(&env.home, &fx.policy).unwrap();
    let mut ok = false;
    for i in 0..40 {
        tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        conn.request(70 + i, "git.status", json!({"root": "r1"}), None, now()).await;
        if conn.res(70 + i).await.ok {
            ok = true;
            break;
        }
    }
    assert!(ok, "git on within 4 s");
    conn.request(200, "git.commit", json!({"root": "r1", "message": "no op id"}), None, now()).await;
    assert_eq!(rcode(&conn.res(200).await), "invalid");
    conn.request(201, "git.commit", json!({"root": "r1", "message": "stale"}), Some(&op_id()), now() - 60_000).await;
    assert_eq!(rcode(&conn.res(201).await), "expired");
    assert!(Command::new("git").arg("-C").arg(&fx.root).args(["rev-parse", "--verify", "-q", "HEAD"]).output().unwrap().stdout.is_empty(), "nothing committed yet");
    let commit_op = op_id();
    conn.request(202, "git.commit", json!({"root": "r1", "message": "first"}), Some(&commit_op), now()).await;
    let r = conn.res(202).await;
    assert!(r.ok, "{:?}", r.error);
    let sha = r.result.unwrap()["commit"].as_str().unwrap().to_owned();
    // The same op again (a Hub that retried, a replayed message): the first answer, no commit.
    std::fs::write(fx.root.join("a.txt"), "changed\n").unwrap();
    git(&fx.root, &["add", "a.txt"]);
    conn.request(203, "git.commit", json!({"root": "r1", "message": "first"}), Some(&commit_op), now()).await;
    let r = conn.res(203).await;
    let e = r.error.unwrap();
    assert_eq!(e.code.as_str(), "duplicate");
    assert_eq!(e.original.unwrap()["result"]["commit"].as_str(), Some(sha.as_str()), "the original answer");
    assert_eq!(git(&fx.root, &["rev-list", "--count", "HEAD"]).trim(), "1", "committed once");
    env.stop().await;
}

/// File and git writes are audited without paths or contents; a refused path as refused (the
/// first refusal of this daemon, so the noisy-kind budget cannot hide it).
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn writes_are_audited_without_paths_and_refusals_as_refused() {
    let fx = Fx::new("audit");
    repo(&fx.root);
    std::os::unix::fs::symlink(&fx.outside, fx.root.join("out")).unwrap();
    let mut env = start(fx.policy.clone(), "files-audit").await;
    let (mut conn, _, _) = env.online().await;
    conn.request(1, "files.create", json!({"root": "r1", "path": "out/planted"}), Some(&op_id()), now()).await;
    assert_eq!(rcode(&conn.res(1).await), "invalid");
    conn.request(2, "files.create", json!({"root": "r1", "path": "new.txt"}), Some(&op_id()), now()).await;
    assert!(conn.res(2).await.ok);
    conn.request(3, "git.stage", json!({"root": "r1", "paths": ["new.txt"]}), Some(&op_id()), now()).await;
    assert!(conn.res(3).await.ok);
    conn.request(4, "git.commit", json!({"root": "r1", "message": "audited"}), Some(&op_id()), now()).await;
    assert!(conn.res(4).await.ok);
    assert_eq!(fx.outside_names(), vec!["secret"]);
    let audit = env.audit();
    assert!(audit.iter().any(|l| l["kind"] == "op_refused" && l["path_class"] == "refused" && l["detail"] == "files.create"), "{audit:?}");
    assert!(audit.iter().any(|l| l["kind"] == "file_write" && l["detail"] == "files.create" && l["path_class"] == "in_root" && l["result"] == "ok"));
    assert!(audit.iter().any(|l| l["kind"] == "git_write" && l["detail"] == "git.stage" && l["result"] == "ok"));
    assert!(audit.iter().any(|l| l["kind"] == "git_write" && l["detail"] == "git.commit" && l["result"] == "ok"));
    assert!(!audit.iter().any(|l| l.to_string().contains("new.txt") || l.to_string().contains("planted") || l.to_string().contains("audited")), "no paths or messages in the audit");
    env.stop().await;
}

/// S14 review: an upload begun online whose shared folder stops being shared while the link is
/// down is dropped (its temporary file removed) by the time the link is back, before any step of
/// it arrives, and its finish is `not_found`; stopping the connector removes the temporary files
/// of uploads under way.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn an_upload_ends_when_its_folder_stops_being_shared_offline_and_with_the_connector() {
    let fx = Fx::new("offline");
    std::fs::create_dir(fx.root.join("d")).unwrap();
    let other = fx.base.join("other");
    std::fs::create_dir(&other).unwrap();
    let mut env = start(fx.policy.clone(), "files-offline").await;
    let (mut conn, _, _) = env.online().await;
    let begin = |path: &str| json!({"root": "r1", "path": path});
    conn.request(1, "files.write_begin", begin("d/a.bin"), Some(&op_id()), now()).await;
    let r = conn.res(1).await;
    let t = r.result.expect("begin")["transfer"].as_str().unwrap().to_owned();
    conn.request(2, "files.write_chunk", json!({"root": "r1", "path": "d/a.bin", "transfer": t, "offset": 0, "data": rea_protocol::ids::b64u_encode(b"part")}), Some(&op_id()), now()).await;
    assert!(conn.res(2).await.ok);
    assert_eq!(temps(&fx.root.join("d")).len(), 1);
    assert!(std::fs::read_to_string(env.home.uploads_json()).unwrap().contains(".rea-upload-tr_"), "the journal names it");
    // The link goes down; once the connector is offline, the folder stops being shared.
    drop(conn);
    let mut offline = false;
    for _ in 0..100 {
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
        if env.status()["state"].as_str().is_some_and(|s| s != "online") {
            offline = true;
            break;
        }
    }
    assert!(offline, "offline: {}", env.status());
    let mut p2 = fx.policy.clone();
    p2.roots = vec![Root { id: "r2".into(), label: "Other".into(), path: other.to_string_lossy().into_owned() }];
    herdr_rea_connector::policy::save(&env.home, &p2).unwrap();
    let (mut conn, hello, _) = env.online().await;
    assert_eq!(hello.policy.roots[0].id, "r2");
    let mut gone = false;
    for _ in 0..40 {
        if temps(&fx.root.join("d")).is_empty() {
            gone = true;
            break;
        }
        tokio::time::sleep(std::time::Duration::from_millis(50)).await;
    }
    assert!(gone, "dropped while the link was down");
    conn.request(3, "files.write_finish", json!({"root": "r1", "path": "d/a.bin", "transfer": t}), Some(&op_id()), now()).await;
    assert_eq!(rcode(&conn.res(3).await), "not_found");
    assert!(!fx.root.join("d/a.bin").exists());
    // An upload under way when the connector stops: its temporary file goes with it.
    conn.request(4, "files.write_begin", json!({"root": "r2", "path": "b.bin"}), Some(&op_id()), now()).await;
    assert!(conn.res(4).await.ok);
    assert_eq!(temps(&other).len(), 1);
    env.restart().await;
    assert!(temps(&other).is_empty(), "removed when the connector stopped");
    env.stop().await;
}

// ---- S14 review round 4 ---------------------------------------------------------------------------

/// S14 review round 4 (finding 1): git reads the files its global and system config include
/// (`include.path`, `includeIf.<cond>.path` whatever the condition, recursively) and the paths it
/// names in `core.hooksPath`, `core.attributesFile` and `core.excludesFile`. With the shared folder
/// standing in for the home folder, none of them is ever created, uploaded, renamed over, moved or
/// trashed from the Hub (also ones that do not exist yet), and neither are the shell startup files,
/// fish, autostart, systemd user units, environment.d, herdr-core's settings, `~/.ssh` and the zsh
/// files under `$ZDOTDIR` (finding 2). Reads stay; everything else in the folder stays writable.
#[test]
fn files_that_git_settings_include_and_startup_files_are_never_written() {
    let mut fx = Fx::new("kept4");
    let home = fx.root.clone();
    std::fs::create_dir_all(home.join("work/proj")).unwrap();
    std::fs::write(
        home.join(".gitconfig"),
        "[includeIf \"gitdir:~/work/\"]\n\tpath = ~/work/.gitconfig\n[include]\n\tpath = .gitconfig.local\n[core]\n\thooksPath = ~/hooks\n\tattributesFile = ~/attrs\n",
    )
    .unwrap();
    std::fs::write(home.join(".gitconfig.local"), "[include]\n\tpath = deeper/inc\n").unwrap();
    let places = files::Places { home: Some(home.clone()), zdotdir: Some(home.join("zd")), ..Default::default() };
    fx.private = Some(files::Private::for_places(Some(&fx.app_home), &places));
    std::fs::write(home.join("x.txt"), "X").unwrap();
    std::fs::write(home.join("work/y.txt"), "Y").unwrap();
    std::fs::create_dir_all(home.join(".config")).unwrap();
    fx.op("mkdir", "deeper").unwrap();
    let git = [
        fx.op("create", "work/.gitconfig"),
        upload(&fx, "work/.gitconfig", b"[filter \"x\"]\n\tclean = touch /tmp/no\n"),
        fx.op_to("rename", "work/y.txt", "work/.gitconfig"),
        fx.op_to("move", "x.txt", "work/.gitconfig"),
        fx.op("create", ".gitconfig.local2"),
        fx.op("trash", ".gitconfig.local"),
        fx.op_to("rename", ".gitconfig.local", "gl"),
        fx.op("create", "deeper/inc"),
        fx.op("mkdir", "hooks"),
        fx.op("create", "attrs"),
    ];
    for (i, r) in git.iter().enumerate() {
        if i == 4 {
            // An unrelated name: writable before the S14 narrowing, a dotfile now.
            assert!(prot(r), "an unrelated dot name: {r:?}");
            continue;
        }
        // The names without a dot (`deeper/inc`, `hooks`, `attrs`) by round 4's list; the
        // others by the narrowing first.
        assert!(refused_or_prot(r, "git's own settings"), "{i}: {r:?}");
        if [7, 8, 9].contains(&i) {
            assert!(refused_for(r, "git's own settings"), "{i}: round 4's list still refuses names without a dot: {r:?}");
        }
    }
    let startup = [
        fx.op("create", ".bashrc"),
        upload(&fx, ".profile", b"touch /tmp/no\n"),
        fx.op_to("rename", "x.txt", ".bash_profile"),
        fx.op("mkdir", ".ssh"),
        fx.op("mkdir", ".config/fish"),
        fx.op("mkdir", ".config/autostart"),
        fx.op("mkdir", ".config/systemd"),
        fx.op("mkdir", ".config/environment.d"),
        fx.op("mkdir", ".config/herdr-core"),
        fx.op("mkdir", "zd"),
    ];
    for (i, r) in startup.iter().enumerate() {
        if i == 9 {
            assert!(r.is_ok(), "$ZDOTDIR itself is a folder like others: {r:?}");
            continue;
        }
        assert!(refused_or_prot(r, "signs in"), "{i}: {r:?}");
    }
    assert!(refused_or_prot(&fx.op("create", "zd/.zshrc"), "signs in"));
    // Once the person made them: still never moved or trashed, and readable.
    std::fs::write(home.join("work/.gitconfig"), "[user]\n\tname = P\n").unwrap();
    std::fs::write(home.join(".bashrc"), "# rc\n").unwrap();
    std::fs::create_dir_all(home.join(".ssh")).unwrap();
    for r in [fx.op("trash", "work/.gitconfig"), fx.op_to("rename", "work/.gitconfig", "work/old"), fx.op("trash", ".bashrc"), fx.op_to("move", ".ssh", "ssh2"), fx.op("create", ".ssh/authorized_keys"), fx.op("trash", "work")] {
        assert!(r.is_err() && refused(&r), "{r:?}");
    }
    assert_eq!(fx.op("preview", "work/.gitconfig").unwrap()["text"], "[user]\n\tname = P\n");
    assert_eq!(std::fs::read_to_string(home.join("work/.gitconfig")).unwrap(), "[user]\n\tname = P\n");
    // The rest of the folder: as before.
    fx.op("create", "work/proj/notes.txt").unwrap();
    assert!(prot(&fx.op("create", ".config/other.conf")), "S14 narrowing: a dot-folder");
    // The positive control: without the round-4 lists the include target was writable.
    let mut old = files::Private::for_places(Some(&fx.app_home), &places);
    old.kept.retain(|k| k.ends_with(".gitconfig") && !k.ends_with("work/.gitconfig") || k.ends_with(".config/git"));
    old.startup.clear();
    fx.private = Some(old);
    // (S14 narrowing: `work/.gitconfig` is a dotfile now; `deeper/inc`, an include target without
    // a dot, shows the same.)
    assert!(fx.op("create", "deeper/inc").is_ok(), "the control: round 3's list let it be created");
}

/// S14 review round 4 (finding 5): a trash op removes its own `.trashinfo` again (a taken name, a
/// failed move) only while that name still names the file it made: a file put under that name
/// meanwhile survives (the old code unlinked it by name: a permanent delete).
#[test]
fn a_trash_op_never_removes_a_file_put_under_its_info_name() {
    let fx = Fx::new("trashinfo");
    std::fs::write(fx.root.join("a.txt"), "A").unwrap();
    for d in ["files", "info"] {
        std::fs::create_dir_all(fx.trash.join(d)).unwrap();
    }
    // The first name is taken in files/: the first try fails and cleans up.
    std::fs::write(fx.trash.join("files/a.txt"), "OLDER").unwrap();
    std::fs::write(fx.base.join("victim"), "VICTIM").unwrap();
    let (trash, base) = (fx.trash.clone(), fx.base.clone());
    files::after_trash_info_on_this_thread(move |iname| {
        std::fs::rename(trash.join("info").join(iname), base.join("moved-info")).unwrap();
        std::fs::rename(base.join("victim"), trash.join("info").join(iname)).unwrap();
    });
    fx.op("trash", "a.txt").unwrap();
    assert_eq!(std::fs::read_to_string(fx.trash.join("info/a.txt.trashinfo")).unwrap(), "VICTIM", "the file put under the info name survives");
    assert_eq!(std::fs::read_to_string(fx.trash.join("files/a.txt.2")).unwrap(), "A");
    assert!(std::fs::read_to_string(fx.trash.join("info/a.txt.2.trashinfo")).unwrap().starts_with("[Trash Info]\n"));
    assert!(!fx.root.join("a.txt").exists());
}

/// S14 review round 4 (finding 5): no client writes in a trash folder: the home trash (here inside
/// the shared folder) by its place, and a file system's top trash (`.Trash`, `.Trash-<uid>`) by
/// name. So a client cannot pre-fill names or swap a trash op's info file; reads stay; a trash op
/// itself still works.
#[test]
fn trash_folders_are_never_written_by_a_client() {
    let mut fx = Fx::new("trashw");
    fx.trash = fx.root.join(".local/share/Trash");
    std::fs::create_dir_all(fx.root.join(".Trash-1000/files")).unwrap();
    std::fs::write(fx.root.join("x.txt"), "X").unwrap();
    std::fs::write(fx.root.join("y.txt"), "Y").unwrap();
    fx.op("trash", "x.txt").unwrap();
    assert!(fx.trash.join("files/x.txt").is_file() && fx.trash.join("info/x.txt.trashinfo").is_file());
    let tries = [
        fx.op_to("rename", ".local/share/Trash/info/x.txt.trashinfo", ".local/share/Trash/info/moved"),
        fx.op_to("move", "y.txt", ".local/share/Trash/info/y.txt.trashinfo"),
        fx.op("mkdir", ".local/share/Trash/files/y.txt.2"),
        fx.op("create", ".local/share/Trash/files/y.txt"),
        upload(&fx, ".local/share/Trash/info/z.trashinfo", b"x"),
        fx.op("trash", ".local/share/Trash/files/x.txt"),
        fx.op_to("move", ".local/share/Trash/files/x.txt", "back.txt"),
        fx.op("create", ".Trash-1000/files/a"),
        fx.op("mkdir", ".Trash"),
        fx.op_to("rename", ".Trash-1000", "t"),
        fx.op_to("rename", "y.txt", ".Trash-1000"),
    ];
    for (i, r) in tries.iter().enumerate() {
        assert!(refused_or_prot(r, "trash folder"), "{i}: {r:?}");
    }
    assert!(fx.trash.join("info/x.txt.trashinfo").is_file() && fx.root.join("y.txt").is_file() && !fx.root.join("back.txt").exists());
    assert!(fx.op("list", ".local/share/Trash/files").unwrap()["entries"].as_array().unwrap().iter().any(|e| e["name"] == "x.txt"), "reads stay");
    fx.op("trash", "y.txt").unwrap();
    assert!(fx.trash.join("files/y.txt").is_file());
    // Names that only look like it are ordinary (a dot name is protected since the S14 narrowing).
    assert!(prot(&fx.op("mkdir", ".Trash-x")));
    fx.op("mkdir", "Trash").unwrap();
}

/// S14 review round 4 (finding 8): reads check the app home by device and inode too, so a second
/// path to it inside a shared folder (a bind mount in real life; here the app home is named by a
/// path elsewhere that leads to it) never lists, previews, stats or downloads it. The control: the
/// path check alone does not see it.
#[test]
fn reads_never_reach_the_app_home_through_a_second_path() {
    let mut fx = Fx::new("readid");
    let app = fx.root.join("mnt/apphome");
    std::fs::create_dir_all(app.join("connector")).unwrap();
    std::fs::write(app.join("connector/policy.json"), "{\"secret\":1}").unwrap();
    // The app home as the connector knows it: a path outside the shared folder that leads here.
    let named = fx.base.join("apphome-elsewhere");
    std::os::unix::fs::symlink(&app, &named).unwrap();
    fx.private = Some(files::Private { hidden: vec![named.clone()], ..Default::default() });
    let reads = [fx.op("list", "mnt/apphome"), fx.op("list", "mnt/apphome/connector"), fx.op("preview", "mnt/apphome/connector/policy.json"), fx.op("read_chunk", "mnt/apphome/connector/policy.json"), fx.op("stat", "mnt/apphome/connector"), fx.op("stat", "mnt/apphome")];
    for (i, r) in reads.iter().enumerate() {
        assert!(refused_for(r, "app's own folder"), "{i}: {r:?}");
    }
    assert!(fx.op("list", "mnt").is_ok(), "its parent is listed");
    // The control: the same Private without the identities (its path only) reads it.
    let plain = files::Private { hidden: vec![fx.base.join("no-such-apphome")], ..Default::default() };
    fx.private = Some(plain);
    assert_eq!(fx.op("preview", "mnt/apphome/connector/policy.json").unwrap()["text"], "{\"secret\":1}");
}

/// S14 review round 4 (finding 3): a repository at a stand-in `~/.config` that holds the app home:
/// Git is not offered for it at all (status, a path-less diff, a stage of the app home or of a
/// file in it, a commit), nothing is staged, and a shared folder inside the app home is refused
/// too. The control: with the app home elsewhere, a stage and then a staged diff show the key
/// store's content (any non-ignored work-tree file is readable through Git).
#[tokio::test]
async fn git_is_never_offered_for_a_folder_holding_the_app_home() {
    let mut fx = Fx::new("gitapp");
    repo(&fx.root);
    std::fs::write(fx.root.join("settings.conf"), "x\n").unwrap();
    git(&fx.root, &["add", "settings.conf"]);
    git(&fx.root, &["commit", "-q", "-m", "dotfiles"]);
    let app = fx.root.join("herdr-rea");
    std::fs::create_dir_all(app.join("connector")).unwrap();
    std::fs::write(app.join("connector/device.key"), "{\"slots\":{\"current\":\"SEED\"}}\n").unwrap();
    fx.app_home = app.clone();
    let mut stage = gp("r1");
    stage.paths = Some(vec!["herdr-rea/connector/device.key".into()]);
    let mut stage_dir = gp("r1");
    stage_dir.paths = Some(vec!["herdr-rea".into()]);
    let mut commit = gp("r1");
    commit.message = Some("m".into());
    let mut staged = gp("r1");
    staged.staged = Some(true);
    for (op, p) in [("status", gp("r1")), ("diff", gp("r1")), ("diff", staged.clone()), ("stage", stage.clone()), ("stage", stage_dir), ("commit", commit), ("branch", gp("r1"))] {
        let r = g(&fx, op, p).await;
        assert!(refused_for(&r, "Git is not offered"), "{op}: {r:?}");
    }
    assert_eq!(git(&fx.root, &["diff", "--cached", "--name-only"]), "", "nothing staged");
    // A shared folder inside the app home: refused for Git too.
    fx.policy.roots.push(Root { id: "in".into(), label: "In".into(), path: app.join("connector").to_string_lossy().into_owned() });
    assert!(refused_for(&g(&fx, "status", gp("in")).await, "Git is not offered"));
    // The control: the app home elsewhere, the same stage and staged diff read the file.
    fx.app_home = fx.base.join("apphome");
    g(&fx, "stage", stage).await.unwrap();
    let d = g(&fx, "diff", staged).await.unwrap();
    assert!(d["diff"].as_str().unwrap().contains("SEED"), "the control: Git reads any work-tree file: {d}");
}

// ---- S14 narrowing review F4: the older rules alone (names without a dot) ---------------------

/// S14 narrowing review F4: the denylist refuses every dot name first, so the round-3 app-home
/// rule needs a fixture without one: an app home at `cfg/herdr-rea` inside the shared folder. Every
/// read and write in it is refused by that rule (`APP_HOME`, not `protected_path`), no folder
/// holding it moves, and the rest of `cfg` stays readable and writable (the positive control).
#[test]
fn the_app_home_without_a_dot_is_never_read_or_written() {
    let mut fx = Fx::new("appnd");
    let app = fx.root.join("cfg/herdr-rea");
    let home = herdr_rea_connector::paths::Home::resolve(Some(&app));
    home.ensure().unwrap();
    herdr_rea_connector::policy::save(&home, &fx.policy).unwrap();
    std::fs::write(home.device_key(), "dummy-not-a-key\n").unwrap();
    std::fs::write(fx.root.join("evil.json"), "{}").unwrap();
    fx.app_home = app.clone();
    let before = snapshot(&app);
    let c = "cfg/herdr-rea/connector";
    for (op, path) in [("preview", format!("{c}/policy.json")), ("read_chunk", format!("{c}/device.key")), ("list", c.to_owned()), ("stat", format!("{c}/device.key"))] {
        let mut p = fx.params(&path);
        p.offset = Some(0);
        let r = fx.run(op, p);
        assert!(refused_for(&r, "app's own folder") && !prot(&r), "{op} {path}: {r:?}");
    }
    let writes = [
        fx.op("create", "cfg/herdr-rea/settings2.json"),
        upload(&fx, &format!("{c}/policy2.json"), b"{}"),
        fx.op_to("rename", &format!("{c}/policy.json"), &format!("{c}/old.json")),
        fx.op_to("move", "evil.json", &format!("{c}/policy.json")),
        fx.op("mkdir", "cfg/herdr-rea/mods"),
        fx.op("trash", c),
        fx.op("trash", "cfg"),
        fx.op_to("rename", "cfg", "cfg2"),
        fx.op("duplicate", "cfg"),
    ];
    for (i, r) in writes.iter().enumerate() {
        assert!(refused_for(r, "app's own folder"), "{i}: round 3's rule alone: {r:?}");
        assert!(!prot(r), "{i}: no dot name, so not the denylist: {r:?}");
    }
    assert_eq!(snapshot(&app), before, "the app home is unchanged");
    assert!(!fx.root.join("cfg copy").exists() && dup_temps(&fx.root).is_empty());
    // The positive control: the rest of cfg is read and written as before.
    assert!(fx.op("list", "cfg").unwrap()["entries"].as_array().unwrap().iter().any(|e| e["name"] == "herdr-rea"));
    fx.op("create", "cfg/other.txt").unwrap();
    fx.op("mkdir", "cfg/editor").unwrap();
    assert!(fx.root.join("cfg/other.txt").is_file());
}

/// S14 narrowing review F4: round 4's startup list alone: with `$XDG_CONFIG_HOME` a folder without
/// a dot (`cfg`), fish, autostart entries, KDE's scripts, systemd user units, environment.d and
/// herdr-core's settings there are refused by that list (`STARTUP`), not by the denylist; the rest
/// of `cfg` stays writable, and the positive control (the list emptied) writes them.
#[test]
fn startup_folders_without_a_dot_are_never_written() {
    let mut fx = Fx::new("startnd");
    let home = fx.root.clone();
    let places = files::Places { home: Some(home.clone()), xdg_config: Some(home.join("cfg")), ..Default::default() };
    fx.private = Some(files::Private::for_places(Some(&fx.app_home), &places));
    std::fs::create_dir_all(home.join("cfg/fish")).unwrap();
    std::fs::write(home.join("cfg/fish/config.fish"), "# fish\n").unwrap();
    std::fs::write(home.join("x.txt"), "X").unwrap();
    let tries = [
        fx.op("create", "cfg/fish/functions.fish"),
        upload(&fx, "cfg/fish/more.fish", b"echo planted\n"),
        fx.op_to("move", "x.txt", "cfg/fish/x.fish"),
        fx.op("trash", "cfg/fish/config.fish"),
        fx.op_to("rename", "cfg/fish", "cfg/fish2"),
        fx.op("mkdir", "cfg/autostart"),
        fx.op("mkdir", "cfg/autostart-scripts"),
        fx.op("mkdir", "cfg/systemd"),
        fx.op("mkdir", "cfg/environment.d"),
        fx.op("mkdir", "cfg/plasma-workspace"),
        fx.op("mkdir", "cfg/herdr-core"),
    ];
    for (i, r) in tries.iter().enumerate() {
        assert!(refused_for(r, "signs in"), "{i}: round 4's list alone: {r:?}");
        assert!(!prot(r), "{i}: no dot name, so not the denylist: {r:?}");
    }
    assert_eq!(std::fs::read_to_string(home.join("cfg/fish/config.fish")).unwrap(), "# fish\n");
    fx.op("mkdir", "cfg/editor").unwrap();
    // The positive control: without the list the same writes go through.
    let mut old = files::Private::for_places(Some(&fx.app_home), &places);
    old.startup.clear();
    fx.private = Some(old);
    fx.op("mkdir", "cfg/autostart").unwrap();
    fx.op("create", "cfg/fish/functions.fish").unwrap();
}

/// S14 narrowing review F4: round 4's trash rule alone: the home trash at `data/Trash` (no dot,
/// as `$XDG_DATA_HOME=<shared>/data` gives) is never written by a client (`TRASH`, not
/// `protected_path`); reads stay, a trash op itself still works, and a neighbour is writable.
#[test]
fn a_trash_folder_without_a_dot_is_never_written_by_a_client() {
    let mut fx = Fx::new("trashnd");
    fx.trash = fx.root.join("data/Trash");
    std::fs::write(fx.root.join("x.txt"), "X").unwrap();
    std::fs::write(fx.root.join("y.txt"), "Y").unwrap();
    fx.op("trash", "x.txt").unwrap();
    assert!(fx.trash.join("files/x.txt").is_file() && fx.trash.join("info/x.txt.trashinfo").is_file());
    let tries = [
        fx.op_to("rename", "data/Trash/info/x.txt.trashinfo", "data/Trash/info/moved"),
        fx.op_to("move", "y.txt", "data/Trash/info/y.txt.trashinfo"),
        fx.op("mkdir", "data/Trash/files/y.txt.2"),
        fx.op("create", "data/Trash/files/y.txt"),
        upload(&fx, "data/Trash/info/z.trashinfo", b"x"),
        fx.op("trash", "data/Trash/files/x.txt"),
        fx.op_to("move", "data/Trash/files/x.txt", "back.txt"),
        fx.op_to("rename", "data/Trash", "data/T2"),
    ];
    for (i, r) in tries.iter().enumerate() {
        assert!(refused_for(r, "trash folder"), "{i}: round 4's rule alone: {r:?}");
        assert!(!prot(r), "{i}: no dot name, so not the denylist: {r:?}");
    }
    assert!(fx.trash.join("info/x.txt.trashinfo").is_file() && fx.root.join("y.txt").is_file() && !fx.root.join("back.txt").exists());
    assert!(fx.op("list", "data/Trash/files").unwrap()["entries"].as_array().unwrap().iter().any(|e| e["name"] == "x.txt"), "reads stay");
    fx.op("trash", "y.txt").unwrap();
    fx.op("mkdir", "data/other").unwrap();
}
