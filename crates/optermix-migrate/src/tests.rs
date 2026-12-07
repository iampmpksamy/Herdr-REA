//! The cases of the M09 plan (S2, gate 8): fresh, legacy only, both exist, cross-device copy, a
//! held connector lock, an open old window, failure rollback, a Windows sharing violation, a
//! read-only parent; plus the pinned tag (M2), the records and the rollback steps.
//!
//! Every test works in its own folder under the system temporary folder and builds its `Env` by
//! hand: nothing reads HOME, XDG_CONFIG_HOME or HERDR_APP_HOME, and `Sandbox::new` refuses a
//! folder that is the person's own configuration folder.

use super::*;
use std::sync::atomic::{AtomicUsize, Ordering};

struct Sandbox {
    root: PathBuf,
    env: Env,
}

impl Sandbox {
    fn new(name: &str) -> Sandbox {
        static N: AtomicUsize = AtomicUsize::new(0);
        let tmp = fs::canonicalize(std::env::temp_dir()).unwrap();
        let root = tmp.join(format!("optermix-mig-{}-{}-{name}", std::process::id(), N.fetch_add(1, Ordering::Relaxed)));
        let _ = fs::remove_dir_all(&root);
        let config = root.join("config");
        fs::create_dir_all(&config).unwrap();
        // Never the person's own folders.
        let real = std::env::home_dir().map(|h| h.join(".config"));
        assert!(config.starts_with(&tmp), "tests stay under the temporary folder");
        assert_ne!(Some(config.clone()), real, "tests never use the person's ~/.config");
        assert!(!config.ends_with(".config"));
        Sandbox { env: Env { explicit_home: None, config_dir: config }, root }
    }

    fn new_home(&self) -> PathBuf {
        self.env.new_home()
    }

    fn legacy(&self) -> PathBuf {
        self.env.legacy_home()
    }

    /// A paired 0.8.0 home: settings, keys, a layout, a mod, the lost-programs data and the
    /// connector state (device.json, audit, an empty inbox, a stale lock file).
    fn paired_legacy(&self) -> PathBuf {
        let l = self.legacy();
        for d in ["layouts", "mods/note", "data", "connector/inbox"] {
            fs::create_dir_all(l.join(d)).unwrap();
        }
        fs::write(l.join("settings.json"), "{\"theme\": \"dark\", \"x\": [1, 2.50]}\n").unwrap();
        fs::write(l.join("keys.json"), "{\"ctrl+t\": \"tab.new\"}\n").unwrap();
        fs::write(l.join("layouts/main.json"), "{\"panes\": 2}").unwrap();
        fs::write(l.join("mods/note/main.js"), "export default 1;\n").unwrap();
        fs::write(l.join("data/rea-programs.json"), "[]").unwrap();
        fs::write(l.join("connector/device.json"), "{\"hub_id\": \"h1\", \"device_id\": \"d1\"}").unwrap();
        fs::write(l.join("connector/audit.jsonl"), "{\"kind\":\"paired\"}\n").unwrap();
        fs::write(l.join("connector/connector.lock"), "").unwrap();
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            fs::set_permissions(l.join("connector"), fs::Permissions::from_mode(0o700)).unwrap();
            fs::set_permissions(l.join("connector/device.json"), fs::Permissions::from_mode(0o600)).unwrap();
            std::os::unix::fs::symlink("main.js", l.join("mods/note/link.js")).unwrap();
        }
        l
    }

    fn opts(&self) -> Options {
        Options { stop_wait: Duration::from_millis(400), lock_wait: Duration::from_millis(300), ..Options::new("test", "0.9.0-test") }
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = fs::set_permissions(&self.env.config_dir, fs::Permissions::from_mode(0o700));
        }
        let _ = fs::remove_dir_all(&self.root);
    }
}

/// Without the files the move itself writes, so a moved home compares with the old one.
fn content(root: &Path) -> Vec<Entry> {
    let ours = ["migrated-from.json", "connector/home_tag.pinned", "connector/audit.jsonl", "connector/inbox"];
    manifest(root).unwrap().into_iter().filter(|e| !ours.iter().any(|o| e.path == *o || e.path.starts_with(&format!("{o}/")))).collect()
}

fn record(home: &Path) -> String {
    fs::read_to_string(home.join(RECORD_FILE)).unwrap()
}

/// Fails the renames and copies a test names.
#[derive(Default)]
struct Faults {
    /// rename(old, new) fails with this error.
    rename_legacy: Option<fn() -> io::Error>,
    /// rename(old, herdr-rea.migrated-*) fails with this error.
    rename_kept: Option<fn() -> io::Error>,
    /// rename(partial, new) fails.
    rename_partial: bool,
    /// The n-th copied file (1-based) fails.
    copy_fails_at: Option<usize>,
    copies: AtomicUsize,
}

impl Ops for Faults {
    fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
        let to_name = to.file_name().and_then(|n| n.to_str()).unwrap_or("");
        let from_name = from.file_name().and_then(|n| n.to_str()).unwrap_or("");
        if from_name == LEGACY_HOME_FOLDER && to_name == HOME_FOLDER && let Some(e) = self.rename_legacy {
            return Err(e());
        }
        if from_name == LEGACY_HOME_FOLDER && to_name.starts_with(KEPT_PREFIX) && let Some(e) = self.rename_kept {
            return Err(e());
        }
        if from_name == PARTIAL_NAME && self.rename_partial {
            return Err(io::Error::other("injected: partial rename"));
        }
        fs::rename(from, to)
    }
    fn copy_file(&self, from: &Path, to: &Path) -> io::Result<u64> {
        let n = self.copies.fetch_add(1, Ordering::Relaxed) + 1;
        if self.copy_fails_at == Some(n) {
            return Err(io::Error::other("injected: copy"));
        }
        fs::copy(from, to)
    }
}

/// rename(2) across file systems.
fn cross_device() -> io::Error {
    #[cfg(windows)]
    {
        io::Error::from_raw_os_error(17) // ERROR_NOT_SAME_DEVICE
    }
    #[cfg(not(windows))]
    {
        io::Error::from_raw_os_error(18) // EXDEV
    }
}

/// MoveFileEx on a folder a process holds a handle in.
fn sharing_violation() -> io::Error {
    #[cfg(windows)]
    {
        io::Error::from_raw_os_error(32) // ERROR_SHARING_VIOLATION
    }
    #[cfg(not(windows))]
    {
        io::Error::new(io::ErrorKind::PermissionDenied, "simulated Windows sharing violation (os error 32)")
    }
}

// ---- the plan's cases ---------------------------------------------------------------------------

#[test]
fn fresh_install_uses_the_new_folder_and_creates_nothing() {
    let s = Sandbox::new("fresh");
    let r = migrate(&s.env, &s.opts());
    assert_eq!(r.outcome, Outcome::Fresh);
    assert_eq!(r.home, s.new_home());
    assert!(!s.new_home().exists() && !s.legacy().exists());
    assert_eq!(fs::read_dir(&s.env.config_dir).unwrap().count(), 0, "no lock file or folder left");
    assert_eq!(locate(&s.env), s.new_home());
    assert_eq!(r.notice(), None);
}

#[test]
fn current_install_uses_the_new_folder() {
    let s = Sandbox::new("current");
    fs::create_dir_all(s.new_home().join("connector")).unwrap();
    let r = migrate(&s.env, &s.opts());
    assert_eq!(r.outcome, Outcome::Current);
    assert_eq!(r.home, s.new_home());
}

#[test]
fn explicit_home_migrates_nothing_and_gets_no_pin() {
    let s = Sandbox::new("explicit");
    let legacy = s.paired_legacy();
    let before = manifest(&legacy).unwrap();
    let own = s.root.join("sandbox-home");
    let env = Env { explicit_home: Some(own.clone()), ..s.env.clone() };
    let r = migrate(&env, &s.opts());
    assert_eq!((r.outcome.clone(), r.home.clone()), (Outcome::Explicit, own.clone()));
    assert_eq!(manifest(&legacy).unwrap(), before);
    assert!(!s.new_home().exists());
    assert_eq!(locate(&env), own);
    assert_eq!(read_pin(&own), None);
}

#[test]
fn legacy_only_is_renamed_with_the_tag_pinned() {
    let s = Sandbox::new("rename");
    let legacy = s.paired_legacy();
    let before = content(&legacy);
    let old_tag = path_tag(&legacy);
    assert_eq!(locate(&s.env), legacy, "before the move the old folder is the home (the fallback read)");
    let r = migrate(&s.env, &s.opts());
    let Outcome::Moved { method, pinned_home_tag, legacy_kept_as } = &r.outcome else { panic!("{:?}", r.outcome) };
    assert_eq!((*method, pinned_home_tag.as_deref(), legacy_kept_as), (Method::Rename, Some(old_tag.as_str()), &None));
    assert_eq!(r.home, s.new_home());
    assert!(!legacy.exists(), "renamed, not copied");
    assert_eq!(content(&s.new_home()), before, "every file, link and folder as it was");
    // M2: the key-store items stay reachable; the location alone would give another tag.
    assert_eq!(read_pin(&s.new_home()).as_deref(), Some(old_tag.as_str()));
    assert_eq!(home_tag(&s.new_home()), old_tag);
    assert_ne!(path_tag(&s.new_home()), old_tag);
    // The records.
    let rec = record(&s.new_home());
    for want in ["\"method\":\"rename\"", "\"by\":\"test\"", "\"version\":\"0.9.0-test\"", &format!("\"pinned_home_tag\":\"{old_tag}\""), "\"legacy_kept_as\":null", "\"at\":\"20"] {
        assert!(rec.contains(want), "{want} in {rec}");
    }
    let audit = fs::read_to_string(s.new_home().join("connector/audit.jsonl")).unwrap();
    let last = audit.lines().last().unwrap();
    assert!(last.contains("\"kind\":\"home_migrated\"") && last.contains("\"result\":\"ok\"") && audit.starts_with("{\"kind\":\"paired\"}\n"), "{audit}");
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        assert_eq!(fs::metadata(s.new_home().join("connector/home_tag.pinned")).unwrap().permissions().mode() & 0o777, 0o600);
        assert_eq!(fs::metadata(s.new_home().join(RECORD_FILE)).unwrap().permissions().mode() & 0o777, 0o600);
    }
    // Review S2 finding 1: the lock file is never removed (an empty file beside the folders).
    assert_eq!(fs::metadata(s.env.config_dir.join(LOCK_FILE)).map(|m| m.len()).ok(), Some(0), "the move lock file stays, empty");
    assert!(!r.stopped_connector, "a stale connector.lock nobody holds stops nothing");
    assert_eq!(locate(&s.env), s.new_home());
    assert!(r.notice().unwrap().contains("Moved the settings folder"));
    // A second start finds it done.
    assert_eq!(migrate(&s.env, &s.opts()).outcome, Outcome::Current);
}

#[test]
fn a_home_never_paired_moves_without_a_pin() {
    let s = Sandbox::new("unpaired");
    fs::create_dir_all(s.legacy().join("layouts")).unwrap();
    fs::write(s.legacy().join("settings.json"), "{}").unwrap();
    let r = migrate(&s.env, &s.opts());
    assert!(matches!(r.outcome, Outcome::Moved { method: Method::Rename, pinned_home_tag: None, .. }), "{:?}", r.outcome);
    assert!(!s.new_home().join("connector").exists(), "no connector folder is made");
    assert!(record(&s.new_home()).contains("\"pinned_home_tag\":null"));
}

#[test]
fn both_exist_uses_the_new_folder_and_leaves_the_old_one_alone() {
    let s = Sandbox::new("both");
    let legacy = s.paired_legacy();
    let before = manifest(&legacy).unwrap();
    fs::create_dir_all(s.new_home()).unwrap();
    fs::write(s.new_home().join("settings.json"), "{\"new\": true}").unwrap();
    let r = migrate(&s.env, &s.opts());
    assert_eq!((r.outcome.clone(), r.home.clone()), (Outcome::BothExist, s.new_home()));
    assert_eq!(manifest(&legacy).unwrap(), before, "nothing in the old folder changed (no pin either)");
    assert_eq!(fs::read_to_string(s.new_home().join("settings.json")).unwrap(), "{\"new\": true}");
    assert!(!s.new_home().join(RECORD_FILE).exists());
    assert_eq!(locate(&s.env), s.new_home());
    assert!(r.notice().unwrap().contains("Both settings folders exist"));
}

#[test]
fn an_empty_new_folder_beside_the_old_one_is_replaced() {
    let s = Sandbox::new("emptynew");
    let legacy = s.paired_legacy();
    let before = content(&legacy);
    fs::create_dir_all(s.new_home()).unwrap();
    assert_eq!(locate(&s.env), legacy, "an empty new folder does not hide the old home");
    let r = migrate(&s.env, &s.opts());
    assert!(matches!(r.outcome, Outcome::Moved { method: Method::Rename, .. }), "{:?}", r.outcome);
    assert_eq!(content(&s.new_home()), before);
}

#[test]
fn cross_device_moves_by_copy_and_keeps_the_old_folder() {
    let s = Sandbox::new("xdev");
    let legacy = s.paired_legacy();
    let before = content(&legacy);
    let full_before = manifest(&legacy).unwrap();
    let old_tag = path_tag(&legacy);
    let ops = Faults { rename_legacy: Some(cross_device), ..Default::default() };
    let r = migrate_with(&s.env, &s.opts(), &ops);
    let Outcome::Moved { method: Method::Copy, pinned_home_tag: Some(tag), legacy_kept_as: Some(kept) } = &r.outcome else { panic!("{:?}", r.outcome) };
    assert_eq!(tag, &old_tag);
    assert!(kept.file_name().unwrap().to_str().unwrap().starts_with(KEPT_PREFIX), "{}", kept.display());
    assert!(!legacy.exists() && kept.is_dir());
    assert_eq!(content(&s.new_home()), before, "the copy matches");
    // The kept folder is the old one with only the pin added.
    let kept_now: Vec<Entry> = manifest(kept).unwrap().into_iter().filter(|e| e.path != "connector/home_tag.pinned").collect();
    assert_eq!(kept_now, full_before);
    assert_eq!(home_tag(&s.new_home()), old_tag);
    assert!(!s.env.config_dir.join(PARTIAL_NAME).exists());
    assert!(record(&s.new_home()).contains("\"method\":\"copy\""));
    #[cfg(unix)]
    {
        use std::os::unix::fs::PermissionsExt;
        let mode = |p: &str| fs::metadata(s.new_home().join(p)).unwrap().permissions().mode() & 0o777;
        assert_eq!((mode("connector"), mode("connector/device.json")), (0o700, 0o600), "permissions kept");
        assert_eq!(fs::read_link(s.new_home().join("mods/note/link.js")).unwrap(), PathBuf::from("main.js"), "links copied as links");
        let t = |p: &Path| fs::metadata(p).unwrap().modified().unwrap();
        assert_eq!(t(&s.new_home().join("settings.json")), t(&kept.join("settings.json")), "modified times kept");
    }
    assert!(r.notice().unwrap().contains("by copying"));
}

#[test]
fn a_windows_sharing_violation_moves_by_copy_and_leaves_the_old_folder_when_it_stays_locked() {
    let s = Sandbox::new("sharing");
    let legacy = s.paired_legacy();
    let before = content(&legacy);
    let ops = Faults { rename_legacy: Some(sharing_violation), rename_kept: Some(sharing_violation), ..Default::default() };
    let r = migrate_with(&s.env, &s.opts(), &ops);
    assert!(matches!(r.outcome, Outcome::Moved { method: Method::Copy, pinned_home_tag: Some(_), legacy_kept_as: None }), "{:?}", r.outcome);
    assert_eq!(content(&s.new_home()), before);
    assert!(legacy.is_dir(), "the old folder could not be renamed: left as it was");
    assert_eq!(locate(&s.env), s.new_home(), "the new folder wins from now on");
    assert_eq!(migrate(&s.env, &s.opts()).outcome, Outcome::BothExist);
    assert!(r.notice().unwrap().contains("left as it was"));
}

/// The real thing on Windows: a handle open inside the old folder (an indexer, an editor) makes
/// its rename fail; the copy path moves the home and the old folder stays.
#[cfg(windows)]
#[test]
fn windows_an_open_handle_in_the_old_folder_takes_the_copy_path() {
    let s = Sandbox::new("winhandle");
    let legacy = s.paired_legacy();
    let before = content(&legacy);
    let old_tag = path_tag(&legacy);
    let held = File::open(legacy.join("settings.json")).unwrap();
    let r = migrate(&s.env, &s.opts());
    drop(held);
    assert_eq!(home_tag(&r.home), old_tag, "the key-store items stay reachable");
    match &r.outcome {
        Outcome::Moved { method: Method::Copy, .. } => assert_eq!(content(&s.new_home()), before),
        // Some Windows file systems allow the rename: then it is a plain move.
        Outcome::Moved { method: Method::Rename, .. } => assert_eq!(content(&s.new_home()), before),
        other => panic!("{other:?}"),
    }
}

#[test]
fn a_failed_copy_rolls_back_and_the_old_folder_stays_the_home() {
    let s = Sandbox::new("copyfail");
    let legacy = s.paired_legacy();
    let before = content(&legacy);
    let ops = Faults { rename_legacy: Some(cross_device), copy_fails_at: Some(3), ..Default::default() };
    let r = migrate_with(&s.env, &s.opts(), &ops);
    let Outcome::Deferred(Deferred::Failed(why)) = &r.outcome else { panic!("{:?}", r.outcome) };
    assert!(why.contains("injected: copy"), "{why}");
    assert_eq!(r.home, legacy);
    assert_eq!(content(&legacy), before, "nothing deleted");
    assert!(!s.new_home().exists() && !s.env.config_dir.join(PARTIAL_NAME).exists(), "the partial copy is removed");
    // The pin left behind is the old folder's own tag: harmless for 0.8.0 and 0.9.0 alike.
    assert_eq!(home_tag(&legacy), path_tag(&legacy));
    assert_eq!(locate(&s.env), legacy);
    assert!(r.notice().unwrap().contains("nothing was deleted"));
    // The next start, with a working file system, moves it.
    assert!(matches!(migrate(&s.env, &s.opts()).outcome, Outcome::Moved { .. }));
    assert_eq!(content(&s.new_home()), before);
}

#[test]
fn a_failed_rename_of_the_copy_rolls_back() {
    let s = Sandbox::new("partialfail");
    let legacy = s.paired_legacy();
    let before = content(&legacy);
    let ops = Faults { rename_legacy: Some(cross_device), rename_partial: true, ..Default::default() };
    let r = migrate_with(&s.env, &s.opts(), &ops);
    assert!(matches!(&r.outcome, Outcome::Deferred(Deferred::Failed(w)) if w.contains("partial rename")), "{:?}", r.outcome);
    assert_eq!(content(&legacy), before);
    assert!(!s.new_home().exists() && !s.env.config_dir.join(PARTIAL_NAME).exists());
}

#[test]
fn a_partial_copy_left_by_an_interrupted_start_is_replaced() {
    let s = Sandbox::new("leftover");
    let legacy = s.paired_legacy();
    let before = content(&legacy);
    let partial = s.env.config_dir.join(PARTIAL_NAME);
    fs::create_dir_all(partial.join("half")).unwrap();
    fs::write(partial.join("half/x"), "stale").unwrap();
    let ops = Faults { rename_legacy: Some(cross_device), ..Default::default() };
    let r = migrate_with(&s.env, &s.opts(), &ops);
    assert!(matches!(r.outcome, Outcome::Moved { method: Method::Copy, .. }), "{:?}", r.outcome);
    assert_eq!(content(&s.new_home()), before);
    assert!(!partial.exists());
}

#[test]
fn a_running_connector_is_asked_to_stop_and_the_move_waits_for_it() {
    let s = Sandbox::new("conn");
    let legacy = s.paired_legacy();
    let before = content(&legacy);
    let (lock, inbox) = (legacy.join("connector/connector.lock"), legacy.join("connector/inbox"));
    let held = OpenOptions::new().read(true).write(true).open(&lock).unwrap();
    held.lock().unwrap();
    assert!(lock_held(&lock));
    // The "daemon": releases its lock once a stop request is in its inbox, as 0.8.0 does.
    let daemon = std::thread::spawn(move || {
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            let stop = fs::read_dir(&inbox).unwrap().flatten().find(|e| e.file_name().to_string_lossy().ends_with(".json"));
            if let Some(e) = stop {
                let text = fs::read_to_string(e.path()).unwrap();
                let name = e.file_name().to_string_lossy().into_owned();
                held.unlock().unwrap();
                drop(held);
                return Some((text, name));
            }
            std::thread::sleep(Duration::from_millis(20));
        }
        None
    });
    let opts = Options { stop_wait: Duration::from_secs(5), ..s.opts() };
    let r = migrate(&s.env, &opts);
    let (text, name) = daemon.join().unwrap().expect("a stop request reached the inbox");
    assert_eq!(text, r#"{"cmd":"stop"}"#);
    assert!(name.len() == 21 && name[..16].bytes().all(|b| b.is_ascii_hexdigit()), "{name}: the 0.8.0 inbox naming");
    assert!(matches!(r.outcome, Outcome::Moved { method: Method::Rename, .. }), "{:?}", r.outcome);
    assert_eq!(content(&s.new_home()), before);
    assert!(r.stopped_connector, "the caller is told to start a connector for the new home");
}

#[test]
fn a_connector_that_does_not_stop_defers_the_move() {
    let s = Sandbox::new("connbusy");
    let legacy = s.paired_legacy();
    let before = content(&legacy);
    let lock = legacy.join("connector/connector.lock");
    let held = OpenOptions::new().read(true).write(true).open(&lock).unwrap();
    held.lock().unwrap();
    let r = migrate(&s.env, &s.opts());
    // std's lock() covers the whole file, and on Windows that also blocks reading it (error 33),
    // so the lock is released before the old folder is hashed. (The real connector locks one byte
    // at 1 GiB, past the file's contents.)
    drop(held);
    assert_eq!((r.outcome.clone(), r.home.clone()), (Outcome::Deferred(Deferred::ConnectorBusy), legacy.clone()));
    assert_eq!(content(&legacy), before);
    assert_eq!(fs::read_dir(legacy.join("connector/inbox")).unwrap().count(), 1, "the stop request was posted");
    assert!(!s.new_home().exists());
    assert_eq!(read_pin(&legacy), None, "deferred before the pin");
    assert!(!r.stopped_connector, "it still runs");
}

fn alive(_: &Path) -> Option<bool> {
    Some(true)
}
fn unknown(_: &Path) -> Option<bool> {
    None
}

#[test]
fn an_open_old_window_defers_the_move() {
    let s = Sandbox::new("window");
    let legacy = s.paired_legacy();
    let before = content(&legacy);
    fs::write(legacy.join(SOCKET), "").unwrap();
    let r = migrate(&s.env, &Options { window_alive: alive, ..s.opts() });
    assert_eq!((r.outcome.clone(), r.home.clone()), (Outcome::Deferred(Deferred::OldWindowOpen), legacy.clone()));
    let mut want = before.clone();
    want.push(Entry { path: SOCKET.into(), kind: "file", size: 0, sha256: sha256_hex(b"") });
    want.sort();
    assert_eq!(content(&legacy), want);
    assert!(!s.new_home().exists());
    assert!(r.notice().unwrap().contains("Close the old Herdr REA window")); // name-check: keep (the 0.8.0 name in the notice under test)
    assert_eq!(locate(&s.env), legacy);
}

#[cfg(unix)]
#[test]
fn unix_a_live_socket_defers_and_a_stale_one_does_not() {
    let s = Sandbox::new("sock");
    let legacy = s.paired_legacy();
    let listener = std::os::unix::net::UnixListener::bind(legacy.join(SOCKET)).unwrap();
    let r = migrate(&s.env, &s.opts());
    assert_eq!(r.outcome, Outcome::Deferred(Deferred::OldWindowOpen));
    drop(listener); // the socket file stays, as after a crash
    assert!(legacy.join(SOCKET).exists());
    let r = migrate(&s.env, &s.opts());
    assert!(matches!(r.outcome, Outcome::Moved { .. }), "{:?}", r.outcome);
}

#[test]
fn a_window_that_cannot_be_checked_defers_only_when_its_socket_exists() {
    let s = Sandbox::new("unknown");
    let legacy = s.paired_legacy();
    let opts = Options { window_alive: unknown, ..s.opts() };
    fs::write(legacy.join(SOCKET), "").unwrap();
    assert_eq!(migrate(&s.env, &opts).outcome, Outcome::Deferred(Deferred::WindowUnknown));
    fs::remove_file(legacy.join(SOCKET)).unwrap();
    assert!(matches!(migrate(&s.env, &opts).outcome, Outcome::Moved { .. }));
}

#[test]
fn a_window_using_the_old_folder_in_place_keeps_it_from_moving() {
    let s = Sandbox::new("inuse");
    let legacy = s.paired_legacy();
    fs::write(legacy.join(SOCKET), "").unwrap();
    let mut first = migrate(&s.env, &Options { window_alive: alive, ..s.opts() });
    assert!(first.is_deferred());
    first.hold_in_use();
    fs::remove_file(legacy.join(SOCKET)).unwrap(); // the old window closed
    let second = migrate(&s.env, &s.opts());
    assert_eq!((second.outcome, second.home), (Outcome::Deferred(Deferred::InUse), legacy.clone()));
    drop(first);
    assert!(matches!(migrate(&s.env, &s.opts()).outcome, Outcome::Moved { .. }));
}

#[test]
fn another_start_holding_the_move_lock_defers() {
    let s = Sandbox::new("lock");
    let legacy = s.paired_legacy();
    let f = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(s.env.config_dir.join(LOCK_FILE)).unwrap();
    f.lock().unwrap();
    let r = migrate(&s.env, &s.opts());
    assert_eq!((r.outcome, r.home), (Outcome::Deferred(Deferred::LockBusy), legacy));
}

/// Should the lock file be removed anyway (by hand): a start that waited on the removed file must
/// not count that lock while another start holds a new file at the same path.
#[cfg(unix)]
#[test]
fn unix_a_lock_on_a_removed_lock_file_does_not_count() {
    use std::os::unix::fs::MetadataExt;
    let s = Sandbox::new("lockino");
    let path = s.env.config_dir.join(LOCK_FILE);
    let first = OpenOptions::new().read(true).write(true).create(true).truncate(false).open(&path).unwrap();
    first.lock().unwrap();
    let waiter = {
        let path = path.clone();
        std::thread::spawn(move || take_lock(&path, Duration::from_secs(5)).unwrap().map(|f| f.metadata().unwrap().ino()))
    };
    std::thread::sleep(Duration::from_millis(150));
    // The first holder is done and removes its file; a third start makes and locks a new one.
    fs::remove_file(&path).unwrap();
    let third = OpenOptions::new().read(true).write(true).create_new(true).open(&path).unwrap();
    third.lock().unwrap();
    first.unlock().unwrap();
    drop(first);
    std::thread::sleep(Duration::from_millis(300));
    assert!(!waiter.is_finished(), "the waiter must not run beside the third start");
    third.unlock().unwrap();
    drop(third);
    let ino = waiter.join().unwrap().expect("the lock is taken once free");
    assert_eq!(ino, fs::metadata(&path).unwrap().ino(), "the lock taken is on the file at the path");
}

/// Review S2 finding 1: starts that defer one after another (an old window open; at sign-in the
/// connector, the desktop and its ensure-running start together) hold the move lock one at a time,
/// and the lock file is never removed, so no waiter and newcomer can both hold it. Runs on every
/// OS (Windows included: std opens files with FILE_SHARE_DELETE, so a removal would succeed there).
#[test]
fn deferred_starts_in_a_row_hold_the_move_lock_one_at_a_time() {
    static INSIDE: AtomicUsize = AtomicUsize::new(0);
    static MOST: AtomicUsize = AtomicUsize::new(0);
    fn slow_alive(_: &Path) -> Option<bool> {
        let n = INSIDE.fetch_add(1, Ordering::SeqCst) + 1;
        MOST.fetch_max(n, Ordering::SeqCst);
        std::thread::sleep(Duration::from_millis(120));
        INSIDE.fetch_sub(1, Ordering::SeqCst);
        Some(true)
    }
    let s = Sandbox::new("lockrow");
    let legacy = s.paired_legacy();
    fs::write(legacy.join(SOCKET), "").unwrap();
    let opts = Options { window_alive: slow_alive, lock_wait: Duration::from_secs(20), ..s.opts() };
    let outcomes: Vec<Outcome> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..5).map(|_| sc.spawn(|| migrate(&s.env, &opts))).collect();
        hs.into_iter().map(|h| h.join().unwrap().outcome).collect()
    });
    assert!(outcomes.iter().all(|o| *o == Outcome::Deferred(Deferred::OldWindowOpen)), "{outcomes:?}");
    assert_eq!(MOST.load(Ordering::SeqCst), 1, "never two starts inside the lock");
    assert!(s.env.config_dir.join(LOCK_FILE).is_file(), "the lock file stays");
    // A holder's file is the one at the path: a newcomer's open of the path meets the lock.
    let held = take_lock(&s.env.config_dir.join(LOCK_FILE), Duration::from_millis(100)).unwrap().unwrap();
    let other = OpenOptions::new().read(true).write(true).open(s.env.config_dir.join(LOCK_FILE)).unwrap();
    assert!(matches!(other.try_lock(), Err(fs::TryLockError::WouldBlock)));
    drop(held);
}

/// Review S2 finding 2: when the rename and the copy fail because another start moved the old
/// folder meanwhile, this start uses the new folder, not an old one that no longer exists.
#[test]
fn a_move_that_fails_because_the_folder_was_moved_meanwhile_uses_the_new_one() {
    struct MovedMeanwhile;
    impl Ops for MovedMeanwhile {
        fn rename(&self, from: &Path, to: &Path) -> io::Result<()> {
            if from.file_name().and_then(|n| n.to_str()) == Some(LEGACY_HOME_FOLDER) && to.file_name().and_then(|n| n.to_str()) == Some(HOME_FOLDER) {
                fs::rename(from, to)?; // "another start" did it
                return Err(sharing_violation());
            }
            fs::rename(from, to)
        }
    }
    let s = Sandbox::new("movedby");
    let legacy = s.paired_legacy();
    let before = content(&legacy);
    let r = migrate_with(&s.env, &s.opts(), &MovedMeanwhile);
    assert_eq!((r.outcome.clone(), r.home.clone()), (Outcome::Current, s.new_home()));
    assert!(!legacy.exists() && !s.env.config_dir.join(PARTIAL_NAME).exists());
    assert_eq!(content(&s.new_home()), before);
}

#[test]
fn a_window_moved_from_after_its_deferred_start_does_not_leave_its_marker() {
    let s = Sandbox::new("marker");
    let legacy = s.paired_legacy();
    fs::write(legacy.join(SOCKET), "").unwrap();
    let mut first = migrate(&s.env, &Options { window_alive: alive, ..s.opts() });
    first.hold_in_use();
    assert!(legacy.join(IN_USE_FILE).is_file());
    drop(first);
    fs::remove_file(legacy.join(SOCKET)).unwrap();
    assert!(matches!(migrate(&s.env, &s.opts()).outcome, Outcome::Moved { .. }));
    assert!(!s.new_home().join(IN_USE_FILE).exists(), "our marker is not carried into the new home");
}

#[test]
fn two_starts_at_once_move_the_folder_once() {
    let s = Sandbox::new("race");
    let legacy = s.paired_legacy();
    let before = content(&legacy);
    let opts = Options { lock_wait: Duration::from_secs(10), ..s.opts() };
    let outcomes: Vec<Outcome> = std::thread::scope(|sc| {
        let hs: Vec<_> = (0..4).map(|_| sc.spawn(|| migrate(&s.env, &opts))).collect();
        hs.into_iter().map(|h| h.join().unwrap().outcome).collect()
    });
    assert_eq!(outcomes.iter().filter(|o| matches!(o, Outcome::Moved { .. })).count(), 1, "{outcomes:?}");
    assert!(outcomes.iter().all(|o| matches!(o, Outcome::Moved { .. } | Outcome::Current)), "{outcomes:?}");
    assert_eq!(content(&s.new_home()), before);
}

#[cfg(unix)]
#[test]
fn unix_a_read_only_parent_defers_with_nothing_changed() {
    use std::os::unix::fs::PermissionsExt;
    let s = Sandbox::new("ro");
    let legacy = s.paired_legacy();
    let before = content(&legacy);
    fs::set_permissions(&s.env.config_dir, fs::Permissions::from_mode(0o500)).unwrap();
    if fs::write(s.env.config_dir.join("probe"), "").is_ok() {
        eprintln!("skipped: this user can write a read-only folder (root)");
        return;
    }
    let r = migrate(&s.env, &s.opts());
    assert!(matches!(&r.outcome, Outcome::Deferred(Deferred::Failed(_))), "{:?}", r.outcome);
    assert_eq!(r.home, legacy);
    fs::set_permissions(&s.env.config_dir, fs::Permissions::from_mode(0o700)).unwrap();
    assert_eq!(content(&legacy), before);
    assert!(!s.new_home().exists());
}

// ---- the tag, rollback, isolation ---------------------------------------------------------------

#[test]
fn rollback_by_the_documented_steps_finds_the_same_tag() {
    let s = Sandbox::new("rollback");
    let legacy = s.paired_legacy();
    let old_tag = path_tag(&legacy);
    assert!(matches!(migrate(&s.env, &s.opts()).outcome, Outcome::Moved { .. }));
    // mv ~/.config/optermix ~/.config/herdr-rea; rm herdr-rea/connector/home_tag.pinned
    fs::rename(s.new_home(), &legacy).unwrap();
    fs::remove_file(legacy.join("connector").join(PIN_FILE)).unwrap();
    assert_eq!(path_tag(&legacy), old_tag, "0.8.0 computes the tag it wrote its items under");
    assert_eq!(home_tag(&legacy), old_tag);
}

#[test]
fn explicit_sandbox_homes_never_share_a_tag() {
    let s = Sandbox::new("iso");
    let (a, b) = (s.root.join("dev-a/home"), s.root.join("dev-b/home"));
    for h in [&a, &b] {
        fs::create_dir_all(h.join("connector")).unwrap();
        let env = Env { explicit_home: Some(h.clone()), ..s.env.clone() };
        assert_eq!(migrate(&env, &s.opts()).outcome, Outcome::Explicit);
        assert_eq!(read_pin(h), None);
    }
    assert_ne!(home_tag(&a), home_tag(&b));
}

#[test]
fn only_a_well_formed_pin_counts() {
    let s = Sandbox::new("pin");
    let h = s.root.join("h");
    fs::create_dir_all(h.join("connector")).unwrap();
    let p = h.join("connector").join(PIN_FILE);
    for bad in ["", "abc", "0123456789ABCDEF", "0123456789abcdeg", "0123456789abcdef0", "0123456789abcdef\nmore"] {
        fs::write(&p, bad).unwrap();
        assert_eq!(read_pin(&h), None, "{bad:?}");
        assert_eq!(home_tag(&h), path_tag(&h));
    }
    fs::write(&p, " 0123456789abcdef\n").unwrap();
    assert_eq!(home_tag(&h), "0123456789abcdef");
    fs::write(&p, "x".repeat(10_000)).unwrap();
    assert_eq!(read_pin(&h), None);
}

#[test]
fn path_tag_is_the_0_8_0_rule() {
    let s = Sandbox::new("tag");
    let h = s.root.join("home");
    fs::create_dir_all(&h).unwrap();
    let canonical = fs::canonicalize(&h).unwrap();
    assert_eq!(path_tag(&h), sha256_hex(canonical.to_string_lossy().as_bytes())[..16]);
    // A path that does not exist is hashed as given.
    let missing = s.root.join("missing");
    assert_eq!(path_tag(&missing), sha256_hex(missing.to_string_lossy().as_bytes())[..16]);
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(&h, s.root.join("alias")).unwrap();
        assert_eq!(path_tag(&s.root.join("alias")), path_tag(&h), "canonical: a link to the home has its tag");
    }
}

#[test]
fn locate_and_default_home_rules() {
    let s = Sandbox::new("locate");
    assert_eq!(locate(&s.env), s.new_home());
    fs::create_dir_all(s.legacy()).unwrap();
    assert_eq!(locate(&s.env), s.legacy());
    fs::create_dir_all(s.new_home()).unwrap();
    assert_eq!(locate(&s.env), s.legacy(), "empty new folder");
    fs::write(s.new_home().join("x"), "").unwrap();
    assert_eq!(locate(&s.env), s.new_home());
    for p in [s.new_home(), s.legacy(), s.env.config_dir.join("herdr-rea/")] { // name-check: keep (0.8.0 folder names under test)
        assert!(is_default_home(&s.env, &p), "{}", p.display());
    }
    for p in [s.root.join("other"), s.env.config_dir.clone(), s.env.config_dir.join("herdr-rea-dev")] { // name-check: keep (0.8.0 folder names under test)
        assert!(!is_default_home(&s.env, &p), "{}", p.display());
    }
    #[cfg(unix)]
    {
        std::os::unix::fs::symlink(s.legacy(), s.root.join("alias")).unwrap();
        assert!(is_default_home(&s.env, &s.root.join("alias")));
    }
}

#[test]
fn related_homes_cover_both_names_and_kept_copies() {
    let s = Sandbox::new("related");
    let c = &s.env.config_dir;
    fs::create_dir_all(c.join("herdr-rea.migrated-20261129T071211Z")).unwrap(); // name-check: keep (0.8.0 folder names under test)
    fs::create_dir_all(c.join("herdr-rea-other")).unwrap(); // name-check: keep (0.8.0 folder names under test)
    let r = related_homes(&s.new_home());
    assert_eq!(r, vec![s.new_home(), s.legacy(), c.join(PARTIAL_NAME), c.join("herdr-rea.migrated-20261129T071211Z")]); // name-check: keep (0.8.0 folder names under test)
    assert_eq!(related_homes(&s.legacy())[..2], [s.legacy(), s.new_home()]);
    let own = s.root.join("dev/home");
    assert_eq!(related_homes(&own), vec![own]);
}

#[test]
fn env_from_the_process_follows_the_desktop_rule() {
    // Read only: the process environment is not changed by this test.
    let env = Env::from_process();
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    assert_eq!(env.explicit_home, var("HERDR_APP_HOME"));
    if let Some(x) = var("XDG_CONFIG_HOME") {
        assert_eq!(env.config_dir, x);
    } else {
        assert!(env.config_dir.ends_with(".config"));
    }
    assert_eq!(env.new_home().file_name().unwrap(), HOME_FOLDER);
    assert_eq!(env.legacy_home().file_name().unwrap(), LEGACY_HOME_FOLDER);
}

// ---- small parts --------------------------------------------------------------------------------

#[test]
fn sha256_known_answers() {
    assert_eq!(sha256_hex(b""), "e3b0c44298fc1c149afbf4c8996fb92427ae41e4649b934ca495991b7852b855");
    assert_eq!(sha256_hex(b"abc"), "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad");
    assert_eq!(sha256_hex(b"abcdbcdecdefdefgefghfghighijhijkijkljklmklmnlmnomnopnopq"), "248d6a61d20638b8e5c026930c3e6039a33ce45964ff2167f6ecedd419db06c1");
    assert_eq!(
        sha256_hex(b"abcdefghbcdefghicdefghijdefghijkefghijklfghijklmghijklmnhijklmnoijklmnopjklmnopqklmnopqrlmnopqrsmnopqrstnopqrstu"),
        "cf5b16a778af8380036ce59e7b0492370b249b11e8f07a51afac45037afee9d1"
    );
    let million = vec![b'a'; 1_000_000];
    assert_eq!(sha256_hex(&million), "cdc76e5c9914fb9281a1c7e284d73e67f1809a48a497200e046d39ccc7112cd0");
    // Streaming in odd pieces gives the same digest.
    let mut h = Sha256::new();
    for chunk in million.chunks(997) {
        h.update(chunk);
    }
    assert_eq!(hex(&h.finish()), sha256_hex(&million));
}

#[test]
fn time_formats() {
    let t = |s: u64| UNIX_EPOCH + Duration::from_secs(s);
    assert_eq!(rfc3339(t(0)), "1970-01-01T00:00:00Z");
    assert_eq!(rfc3339(t(951_782_400)), "2000-02-29T00:00:00Z");
    assert_eq!(rfc3339(t(1_798_761_599)), "2026-12-31T23:59:59Z");
    assert_eq!(stamp(t(951_782_400 + 3_723)), "20000229T010203Z");
}

#[test]
fn json_strings_are_escaped() {
    assert_eq!(json_str("a\"b\\c\n\u{1}é"), "\"a\\\"b\\\\c\\n\\u0001é\"");
}

#[test]
fn the_identity_names_are_the_desktops() {
    let rea = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../src/rea.rs");
    let Ok(src) = fs::read_to_string(&rea) else {
        eprintln!("skipped: {} not found", rea.display());
        return;
    };
    for line in [format!("pub const HOME_FOLDER: &str = \"{HOME_FOLDER}\";"), format!("pub const LEGACY_HOME_FOLDER: &str = \"{LEGACY_HOME_FOLDER}\";"), format!("pub const LEGACY_PRODUCT: &str = \"{LEGACY_PRODUCT}\";")] {
        assert!(src.contains(&line), "src/rea.rs has {line}");
    }
}
