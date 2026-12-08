//! Windows only (S17; run by the connector-windows job of `.github/workflows/ci.yml` on the GitHub-hosted
//! windows-latest runner, never on a person's PC):
//! - the Credential Manager key store, end to end through `Keys` and read back with `CredReadW`
//!   (target name, persistence, user name);
//! - start-root confinement on NTFS (`policy::set`, `policy::under_start_roots`, `within`):
//!   junctions (`mklink /J`) out of and inside a root, a directory symlink when the runner may
//!   create one, alternate data streams (`file.txt:ads`), device names (`CON`, `NUL`, `COM1`,
//!   `con.txt`), `\\?\`, `\\.\` and UNC prefixes, trailing dots and spaces, case, `..`;
//! - the HKCU Run autostart value of a non-default home (`autostart enable/disable`), and (M09 S3,
//!   design M3) the replacement of a 0.8.0 `HerdrREAConnector` value by `OpTermixConnector`;
//! - the daemon `ensure-running` starts holds none of its caller's handles (its output pipes, a
//!   handle the caller leaked to it), so a caller reading the output to its end is not held up.
//!
//! The Credential Manager and HKCU Run tests write to the signed-in user's store and Run key, so
//! they run only on a GitHub-hosted runner (`GITHUB_ACTIONS=true`, `RUNNER_ENVIRONMENT=
//! github-hosted`) and print "skipped" elsewhere; each removes what it wrote with a drop guard,
//! also when an assertion fails half-way. The daemon test starts a background process, so it is
//! gated the same way (its guard stops the daemon). The start-root tests only use folders under
//! %TEMP%.
//!
//! On other systems this file compiles to nothing.
#![cfg(windows)]
#![allow(unsafe_code)]

use optermix_connector::keystore::{Keys, Slot};
use optermix_connector::paths::{self, Home};
use optermix_connector::{autostart, policy};
use rea_protocol::auth::KeyPair;
use rea_protocol::paths::check_path;
use rea_protocol::wire_connector::{KeyStore, LocalPolicy};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

const RUN_KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";

/// A disposable GitHub-hosted runner: the only place these tests touch the user's Credential
/// Manager or HKCU Run key. Elsewhere (a person's PC, a self-hosted runner) they skip.
fn hosted_runner(test: &str) -> bool {
    let hosted = std::env::var("GITHUB_ACTIONS").as_deref() == Ok("true") && std::env::var("RUNNER_ENVIRONMENT").as_deref() == Ok("github-hosted");
    if !hosted {
        eprintln!("{test}: skipped: writes the user's Credential Manager / HKCU Run key, only on a GitHub-hosted runner");
    }
    hosted
}

/// `reg delete <Run key> /v <name> /f` (best effort; a missing value is fine).
fn reg_delete(name: &str) {
    let _ = Command::new("reg").args(["delete", RUN_KEY, "/v", name, "/f"]).output();
}

/// A fresh folder of this test run under %TEMP%.
fn scratch(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("rea-s17-{tag}-{}", paths::random_hex(4)));
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn s(p: &Path) -> String {
    p.to_string_lossy().into_owned()
}

/// `\\?\C:\x` → `C:\x` (what a person or the desktop would type).
fn plain(p: &Path) -> String {
    let t = s(p);
    t.strip_prefix(r"\\?\").map(str::to_owned).unwrap_or(t)
}

// ---- Credential Manager -----------------------------------------------------------------------

/// Deletes every generic credential of this test's Hub and homes when dropped, so a failed
/// assertion never leaves an item behind (CredDeleteW directly: Drop cannot await `Keys`).
struct CredGuard {
    targets: Vec<String>,
}

impl Drop for CredGuard {
    fn drop(&mut self) {
        use windows_sys::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CredDeleteW};
        for target in &self.targets {
            let name: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
            // SAFETY: `name` is NUL-terminated and outlives the call; a missing item just fails.
            unsafe { CredDeleteW(name.as_ptr(), CRED_TYPE_GENERIC, 0) };
        }
    }
}

/// Reads one generic credential with the Win32 API: (blob, persist, user name).
fn cred_read(target: &str) -> Option<(Vec<u8>, u32, String)> {
    use windows_sys::Win32::Security::Credentials::{CRED_TYPE_GENERIC, CREDENTIALW, CredFree, CredReadW};
    let name: Vec<u16> = target.encode_utf16().chain(std::iter::once(0)).collect();
    let mut p: *mut CREDENTIALW = std::ptr::null_mut();
    // SAFETY: `name` is NUL-terminated; on success `p` is freed with CredFree below.
    let ok = unsafe { CredReadW(name.as_ptr(), CRED_TYPE_GENERIC, 0, &mut p) };
    if ok == 0 {
        return None;
    }
    // SAFETY: CredReadW succeeded, so `p` and the buffers it points to are valid until CredFree.
    unsafe {
        let c = &*p;
        let blob = if c.CredentialBlob.is_null() { Vec::new() } else { std::slice::from_raw_parts(c.CredentialBlob, c.CredentialBlobSize as usize).to_vec() };
        let mut user = String::new();
        if !c.UserName.is_null() {
            let mut n = 0;
            while *c.UserName.add(n) != 0 {
                n += 1;
            }
            user = String::from_utf16_lossy(std::slice::from_raw_parts(c.UserName, n));
        }
        let persist = c.Persist;
        CredFree(p as *const core::ffi::c_void);
        Some((blob, persist, user))
    }
}

#[tokio::test]
async fn credential_manager_round_trip() {
    use windows_sys::Win32::Security::Credentials::CRED_PERSIST_LOCAL_MACHINE;
    if !hosted_runner("credential_manager_round_trip") {
        return;
    }
    let home = Home::resolve(Some(&scratch("credman")));
    home.ensure().unwrap();
    let other = Home::resolve(Some(&scratch("credman2")));
    other.ensure().unwrap();
    // A Hub id no real Hub has (hb_ + 26 characters): every item here is this test's own.
    let hub = format!("hb_s17credmantest{}", &paths::random_hex(5)[..9]);
    let mut targets = Vec::new();
    for h in [&home, &other] {
        for slot in Slot::ALL {
            targets.push(format!("herdr-rea-connector/{hub}/{}/{}", h.home_tag(), slot.name()));
        }
    }
    let _cleanup = CredGuard { targets };
    let keys = Keys::new(KeyStore::Credman, &hub, &home);
    keys.check_available().await.expect("Credential Manager is available");
    for slot in Slot::ALL {
        assert!(keys.get(slot).await.unwrap().is_none(), "{} empty at first", slot.name());
    }

    // Pairing: the key waits in 'pending', the approval promotes it to 'current'.
    let (_, seed) = KeyPair::generate();
    keys.put(Slot::Pending, &seed).await.unwrap();
    assert_eq!(keys.get(Slot::Pending).await.unwrap().unwrap().as_slice(), &seed);
    keys.promote(Slot::Pending, Slot::Current).await.unwrap();
    assert!(keys.get(Slot::Pending).await.unwrap().is_none(), "promote deletes the source");
    let current = keys.key(Slot::Current).await.unwrap().expect("current key");
    assert_eq!(current.public_b64u(), KeyPair::from_seed(&seed).public_b64u());

    // The documented item: generic credential 'herdr-rea-connector/<hub_id>/<home_tag>/<slot>',
    // persisted for the local machine, user name 'herdr-rea-connector'.
    let target = format!("herdr-rea-connector/{hub}/{}/current", home.home_tag());
    let (blob, persist, user) = cred_read(&target).expect("the item under its documented target name");
    assert_eq!(blob, seed);
    assert_eq!(persist, CRED_PERSIST_LOCAL_MACHINE);
    assert_eq!(user, "herdr-rea-connector");

    // Rotation: 'next' then promoted over 'current'.
    let (_, next) = KeyPair::generate();
    keys.put(Slot::Next, &next).await.unwrap();
    keys.promote(Slot::Next, Slot::Current).await.unwrap();
    assert_eq!(keys.get(Slot::Current).await.unwrap().unwrap().as_slice(), &next);
    assert!(keys.get(Slot::Next).await.unwrap().is_none());

    // Another app home never sees this home's items.
    assert_ne!(other.home_tag(), home.home_tag());
    assert!(Keys::new(KeyStore::Credman, &hub, &other).get(Slot::Current).await.unwrap().is_none());

    // The Access token slot holds JSON; an oversized secret is refused (Credential Manager limit).
    keys.put(Slot::CfAccess, br#"{"client_id":"id.access","client_secret":"s"}"#).await.unwrap();
    assert!(keys.put(Slot::Next, &vec![1u8; 2561]).await.is_err());

    // forget / revocation: every slot gone, deleting again is fine.
    keys.delete_all().await.unwrap();
    for slot in Slot::ALL {
        assert!(keys.get(slot).await.unwrap().is_none(), "{} deleted", slot.name());
    }
    assert!(cred_read(&target).is_none());
    keys.delete(Slot::Current).await.unwrap();
}

// ---- start roots on NTFS -------------------------------------------------------------------------

/// `mklink /J <link> <target>` (no administrator rights needed for a junction).
fn junction(link: &Path, target: &Path) {
    let out = Command::new("cmd").args(["/d", "/c", "mklink", "/J"]).arg(link).arg(target).output().unwrap();
    assert!(out.status.success(), "mklink /J failed: {}", String::from_utf8_lossy(&out.stderr));
}

struct Roots {
    root: PathBuf,
    outside: PathBuf,
    policy: LocalPolicy,
}

fn roots(tag: &str) -> Roots {
    let base = scratch(tag);
    let root = base.join("root");
    let outside = base.join("outside");
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::create_dir_all(outside.join("secret")).unwrap();
    let mut policy = LocalPolicy::default();
    policy::set(&mut policy, &format!("start_roots={}", serde_json::json!([s(&root)]))).unwrap();
    Roots { root, outside, policy }
}

fn refused(r: &Roots, folder: &str) {
    assert!(policy::under_start_roots(&r.policy, folder).is_err(), "{folder} must be refused");
}

#[test]
fn start_roots_are_canonical_and_case_insensitive() {
    let r = roots("case");
    // Stored canonical (Windows canonical paths carry the \\?\ prefix).
    assert_eq!(r.policy.start_roots.len(), 1);
    let stored = PathBuf::from(&r.policy.start_roots[0]);
    assert_eq!(stored, std::fs::canonicalize(&r.root).unwrap());
    let sub = s(&r.root.join("sub"));
    assert_eq!(policy::under_start_roots(&r.policy, &sub).unwrap(), std::fs::canonicalize(r.root.join("sub")).unwrap());
    assert!(policy::under_start_roots(&r.policy, &s(&r.root)).is_ok(), "the root itself");
    // NTFS is case-insensitive, and so is the prefix check.
    assert!(policy::under_start_roots(&r.policy, &sub.to_uppercase()).is_ok());
    assert!(policy::within(Path::new(r"\\?\C:\Work\Repo\x"), Path::new(r"\\?\c:\work\repo")));
    assert!(!policy::within(Path::new(r"\\?\C:\Work\RepoX"), Path::new(r"\\?\C:\Work\Repo")), "component-wise, not a string prefix");
    // Missing, a file, outside: one answer.
    std::fs::write(r.root.join("file.txt"), "x").unwrap();
    for probe in [s(&r.root.join("missing")), s(&r.root.join("file.txt")), s(&r.outside), s(&r.outside.join("secret"))] {
        assert_eq!(policy::under_start_roots(&r.policy, &probe), Err(policy::NOT_UNDER_START_ROOTS.to_string()), "{probe}");
    }
}

#[test]
fn junctions_cannot_leave_a_root() {
    let r = roots("junction");
    junction(&r.root.join("jx"), &r.outside);
    assert!(r.root.join("jx").join("secret").is_dir(), "the junction resolves on disk");
    refused(&r, &s(&r.root.join("jx")));
    refused(&r, &s(&r.root.join("jx").join("secret")));
    // A junction that stays inside the root is followed to its target, which is allowed.
    junction(&r.root.join("jin"), &r.root.join("sub"));
    assert_eq!(policy::under_start_roots(&r.policy, &s(&r.root.join("jin"))).unwrap(), std::fs::canonicalize(r.root.join("sub")).unwrap());
    // A start root that is itself a junction is stored as its target.
    let mut p = LocalPolicy::default();
    policy::set(&mut p, &format!("start_roots={}", serde_json::json!([s(&r.root.join("jx"))]))).unwrap();
    assert_eq!(PathBuf::from(&p.start_roots[0]), std::fs::canonicalize(&r.outside).unwrap());
}

#[test]
fn directory_symlinks_cannot_leave_a_root() {
    let r = roots("symlink");
    // Creating a symlink needs the privilege (or developer mode); the hosted runner has it, a
    // limited account may not: then there is nothing to test.
    match std::os::windows::fs::symlink_dir(&r.outside, r.root.join("sl")) {
        Ok(()) => {
            refused(&r, &s(&r.root.join("sl")));
            refused(&r, &s(&r.root.join("sl").join("secret")));
        }
        Err(e) => eprintln!("symlink_dir not permitted here ({e}); junctions cover reparse points"),
    }
}

#[test]
fn alternate_data_streams_are_refused() {
    let r = roots("ads");
    let file = r.root.join("file.txt");
    std::fs::write(&file, "visible").unwrap();
    // NTFS really has the stream: the refusal is lexical, before the file system is asked.
    let ads = format!("{}:secret", s(&file));
    std::fs::write(&ads, "hidden").unwrap();
    assert_eq!(std::fs::read_to_string(&ads).unwrap(), "hidden");
    for p in [ads.clone(), format!("{}::$DATA", s(&file)), format!("{}:stream", s(&r.root.join("sub"))), format!("{}::$INDEX_ALLOCATION", s(&r.root.join("sub")))] {
        refused(&r, &p);
        assert!(check_path(&p, true).is_err(), "{p}");
    }
    let mut p = LocalPolicy::default();
    assert!(policy::set(&mut p, &format!("start_roots={}", serde_json::json!([format!("{}:x", s(&r.root.join("sub")))]))).is_err());
}

#[test]
fn device_names_are_refused() {
    let r = roots("devices");
    for name in ["CON", "nul", "NUL.txt", "con.txt", "COM1", "lpt1.log", "AUX", "PRN", "CONIN$", "CONOUT$", "com1 .log", "LPT\u{b9}"] {
        refused(&r, &s(&r.root.join(name)));
        refused(&r, &s(&r.root.join("sub").join(name).join("x")));
        assert!(check_path(&s(&r.root.join(name)), true).is_err(), "{name}");
    }
    let mut p = LocalPolicy::default();
    assert!(policy::set(&mut p, &format!("start_roots={}", serde_json::json!([s(&r.root.join("NUL"))]))).is_err());
}

#[test]
fn device_unc_and_verbatim_prefixes_are_refused() {
    let r = roots("prefix");
    let sub = r.root.join("sub");
    let plain_sub = plain(&std::fs::canonicalize(&sub).unwrap());
    // The same folder, spelled with each prefix: all refused before canonicalization, although
    // `\\?\` is the form std::fs::canonicalize itself returns.
    let drive = &plain_sub[..1];
    let rest = &plain_sub[2..];
    for p in [
        format!(r"\\?\{plain_sub}"),
        format!(r"\\.\{plain_sub}"),
        format!(r"\\?\UNC\localhost\{drive}$\{}", rest.trim_start_matches('\\')),
        format!(r"\\localhost\{drive}$\{}", rest.trim_start_matches('\\')),
        format!(r"\\127.0.0.1\{drive}$\{}", rest.trim_start_matches('\\')),
        format!("//localhost/{drive}$/{}", rest.trim_start_matches('\\').replace('\\', "/")),
        format!(r"\??\{plain_sub}"),
    ] {
        refused(&r, &p);
    }
    // Trailing dots and spaces (Win32 would silently drop them), drive-relative and rooted
    // paths without a drive, forward slashes after the drive, and '..'.
    for p in [
        format!("{plain_sub}."),
        format!("{plain_sub} "),
        format!("{plain_sub}\\x. "),
        format!("{drive}:{}", rest.trim_start_matches('\\')),
        rest.to_owned(),
        plain_sub.replace('\\', "/"),
        format!("{plain_sub}\\..\\..\\outside"),
    ] {
        refused(&r, &p);
    }
    // The plain spelling of the same folder is accepted.
    assert!(policy::under_start_roots(&r.policy, &plain_sub).is_ok(), "{plain_sub}");
}

// ---- autostart (HKCU Run) ---------------------------------------------------------------------------

fn run_value(name: &str) -> Option<String> {
    let out = Command::new("reg").args(["query", RUN_KEY, "/v", name]).output().unwrap();
    out.status.success().then(|| String::from_utf8_lossy(&out.stdout).into_owned())
}

/// The `--home "<...>"` argument of a Run value's command line, if it has one.
fn home_arg(data: &str) -> Option<String> {
    let after = data.split("--home \"").nth(1)?;
    after.split('"').next().map(str::to_owned)
}

/// Removes a test's Run value (through the connector, then with `reg delete`) when dropped, so a
/// failed assertion never leaves an entry that starts a test executable at sign-in.
struct RunGuard<'a> {
    home: &'a Home,
    name: String,
}

impl Drop for RunGuard<'_> {
    fn drop(&mut self) {
        let _ = autostart::disable(self.home);
        reg_delete(&self.name);
    }
}

#[test]
fn autostart_writes_and_removes_its_own_hkcu_run_value() {
    if !hosted_runner("autostart_writes_and_removes_its_own_hkcu_run_value") {
        return;
    }
    let home = Home::resolve(Some(&scratch("autostart")));
    home.ensure().unwrap();
    // Not the default home: the value carries the home tag, so no other entry is touched.
    let name = format!("OpTermixConnector-{}", home.home_tag());
    let _cleanup = RunGuard { home: &home, name: name.clone() };
    assert!(!autostart::enabled(&home));
    let r = autostart::enable(&home, "rea-m08-s17-auto").unwrap();
    assert_eq!(r["kind"], "hkcu-run");
    assert_eq!(r["value"].as_str(), Some(name.as_str()));
    assert!(autostart::enabled(&home));
    let text = run_value(&name).expect("the Run value exists");
    assert!(text.contains("REG_SZ"), "{text}");
    assert!(text.contains("\" run --home \"") && text.contains("--session \"rea-m08-s17-auto\""), "{text}");
    // The program in the value is this executable (in either spelling, with or without \\?\),
    // and the daemon that autostart starts finds its own entry again from the --home it is given.
    let exe = std::fs::canonicalize(std::env::current_exe().unwrap()).unwrap();
    assert!(text.to_lowercase().contains(&plain(&exe).to_lowercase()), "{text}");
    let arg = home_arg(&text).unwrap_or_else(|| panic!("--home in the Run value: {text}"));
    let started_as = Home::resolve(Some(Path::new(&arg)));
    assert!(autostart::enabled(&started_as), "the started daemon sees its entry ({arg})");
    // Enabling twice keeps one value; disabling removes it; disabling again is fine.
    autostart::enable(&home, "rea-m08-s17-auto").unwrap();
    autostart::disable(&home).unwrap();
    assert!(!autostart::enabled(&home));
    assert!(run_value(&name).is_none());
    autostart::disable(&home).unwrap();
}

/// The default app home's value is the plain `OpTermixConnector`. The daemon that autostart
/// starts gets `--home <canonical app home>`, and a canonical Windows path carries `\\?\`, which
/// is not the default home's spelling: that daemon then looks for (and on revocation removes)
/// `OpTermixConnector-<tag>` instead. Ignored until autostart.rs writes the plain spelling (S17
/// report); ci-connector runs it as a reported check. It writes the real default value name, so
/// it runs only on a GitHub-hosted runner and never touches an existing value.
#[test]
#[ignore = "known issue (S17 report): a \\\\?\\ --home in the Run value; the default home's daemon misses its entry"]
fn the_default_homes_autostarted_daemon_finds_its_run_value() {
    if !hosted_runner("the_default_homes_autostarted_daemon_finds_its_run_value") {
        return;
    }
    // A fresh hosted VM has no such value: one here leaked from an earlier step, which is a bug.
    assert!(run_value("OpTermixConnector").is_none(), "an OpTermixConnector Run value already exists on a fresh runner (leaked by an earlier step)");
    let app = scratch("defhome");
    // SAFETY: only this test changes the environment, and CI runs it alone (--ignored --exact).
    unsafe { std::env::set_var("HERDR_APP_HOME", &app) };
    let home = Home::resolve(None);
    home.ensure().unwrap();
    // Removes the default value however this test ends (before the asserts below).
    let _cleanup = RunGuard { home: &home, name: "OpTermixConnector".into() };
    let r = autostart::enable(&home, "rea-m08-s17-def");
    let text = run_value("OpTermixConnector").unwrap_or_default();
    let found = home_arg(&text).is_some_and(|arg| autostart::enabled(&Home::resolve(Some(Path::new(&arg)))));
    let r = r.unwrap();
    assert_eq!(r["value"].as_str(), Some("OpTermixConnector"));
    assert!(found, "the autostarted daemon does not see its own value: {text}");
}

/// Writes a REG_SZ Run value directly (as 0.8.0's connector did), so the data reaches the key
/// exactly as written, quotes included.
fn reg_set(name: &str, data: &str) {
    use windows_sys::Win32::System::Registry::{HKEY, HKEY_CURRENT_USER, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegOpenKeyExW, RegSetValueExW};
    let wide = |s: &str| s.encode_utf16().chain(std::iter::once(0)).collect::<Vec<u16>>();
    let mut h: HKEY = std::ptr::null_mut();
    // SAFETY: NUL-terminated strings; `h` is written by the call and closed below.
    let rc = unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, wide(r"Software\Microsoft\Windows\CurrentVersion\Run").as_ptr(), 0, KEY_SET_VALUE, &mut h) };
    assert_eq!(rc, 0, "open the Run key");
    let d = wide(data);
    // SAFETY: `d` is a NUL-terminated UTF-16 buffer of the given byte length.
    let rc = unsafe { RegSetValueExW(h, wide(name).as_ptr(), 0, REG_SZ, d.as_ptr() as *const u8, (d.len() * 2) as u32) };
    // SAFETY: opened above, closed once.
    unsafe { RegCloseKey(h) };
    assert_eq!(rc, 0, "write {name}");
}

/// Removes the named Run values however the test ends.
struct RunValues(Vec<String>);

impl Drop for RunValues {
    fn drop(&mut self) {
        for n in &self.0 {
            reg_delete(n);
        }
    }
}

/// M09 S3 (design M3): the first start of the 0.9.0 connector for the default home replaces the
/// 0.8.0 value `HerdrREAConnector` (old program path, same session) with `OpTermixConnector`
/// (this program, the same session, the home); a non-default home's 0.8.0 value
/// (`HerdrREAConnector-<tag>`) is left, reported by its `autostart status`, and removed by its
/// `autostart disable`. The connector runs as a child with HERDR_APP_HOME set (so the default
/// home is a scratch folder), so this process's environment is not changed. It writes the real
/// default value names, so it runs only on a GitHub-hosted runner, and only when neither exists.
#[test]
fn autostart_replaces_the_080_run_value() {
    if !hosted_runner("autostart_replaces_the_080_run_value") {
        return;
    }
    for n in ["HerdrREAConnector", "OpTermixConnector"] {
        assert!(run_value(n).is_none(), "a {n} Run value already exists on a fresh runner (leaked by an earlier step)");
    }
    let app = scratch("m3-def");
    let other = scratch("m3-other");
    let other_home = Home::resolve(Some(&other));
    let tagged = format!("HerdrREAConnector-{}", other_home.home_tag());
    let _cleanup = RunValues(vec!["HerdrREAConnector".into(), "OpTermixConnector".into(), tagged.clone(), format!("OpTermixConnector-{}", other_home.home_tag())]);
    let session = "rea-m09-s3-win";
    let old_exe = r"C:\Users\runneradmin\AppData\Local\Programs\Herdr REA\herdr-rea-connector.exe";
    reg_set("HerdrREAConnector", &format!("\"{old_exe}\" run --home \"{}\" --session \"{session}\"", plain(&app)));
    let other_data = format!("\"{old_exe}\" run --home \"{}\" --session \"{session}\"", plain(&other));
    reg_set(&tagged, &other_data);
    let child = |args: &[&str]| {
        let out = Command::new(BIN)
            .args(args)
            .args(["--session", session, "--json"])
            .env("HERDR_APP_HOME", &app)
            .env_remove("HC_SESSION")
            .env_remove("HC_SOCKET")
            .env_remove("HC_TERMINAL_ID")
            .stdin(Stdio::null())
            .output()
            .unwrap();
        let text = String::from_utf8_lossy(&out.stdout).into_owned();
        serde_json::from_str::<serde_json::Value>(text.trim()).unwrap_or_else(|e| panic!("{args:?}: no JSON ({e}): {text:?}"))
    };
    let v = child(&["autostart", "status"]);
    assert_eq!(v["autostart"], true, "{v}");
    assert_eq!(v["legacy"].as_array().map(Vec::len), Some(0), "{v}");
    assert!(run_value("HerdrREAConnector").is_none(), "the 0.8.0 value is gone");
    let text = run_value("OpTermixConnector").expect("the new value");
    let exe = std::fs::canonicalize(BIN).unwrap();
    assert!(text.to_lowercase().contains(&format!("\"{}\" run --home", plain(&exe)).to_lowercase()), "this program: {text}");
    assert_eq!(home_arg(&text).as_deref(), Some(plain(&app).as_str()), "{text}");
    assert!(text.contains(&format!("--session \"{session}\"")), "{text}");
    // A later start changes nothing.
    child(&["status"]);
    assert_eq!(run_value("OpTermixConnector").as_deref(), Some(text.as_str()));
    // The non-default home's 0.8.0 value: untouched, reported, removed by its own disable.
    assert!(run_value(&tagged).is_some_and(|t| t.contains(&other_data)), "left as it was");
    let o = s(&other);
    let v = child(&["--home", &o, "autostart", "status"]);
    assert_eq!(v["autostart"], true, "{v}");
    assert!(v["legacy"][0]["note"].as_str().unwrap_or("").contains("other than the default"), "{v}");
    let v = child(&["--home", &o, "autostart", "disable"]);
    assert_eq!(v["ok"], true, "{v}");
    assert!(run_value(&tagged).is_none(), "removed by its own disable");
    // The default home's disable removes the new value.
    child(&["autostart", "disable"]);
    assert!(run_value("OpTermixConnector").is_none());
    let _ = std::fs::remove_dir_all(&app);
    let _ = std::fs::remove_dir_all(&other);
}

// ---- S14 narrowing review B1: AppData, the Startup folder, PowerShell profiles, hooks -----------

/// This runner's known folders are found: RoamingAppData and LocalAppData (with the AppData
/// folder holding them), the Startup folder and the PowerShell profile folders in Documents.
#[test]
fn the_known_folders_are_found() {
    let p = optermix_connector::files::Places::current();
    assert!(p.app_data.iter().any(|a| a.ends_with("Roaming")) && p.app_data.iter().any(|a| a.ends_with("Local")), "{:?}", p.app_data);
    assert!(p.win_startup.iter().any(|s| s.ends_with("Startup")), "{:?}", p.win_startup);
    assert!(p.win_startup.iter().any(|s| s.ends_with("PowerShell")) && p.win_startup.iter().any(|s| s.ends_with("WindowsPowerShell")), "{:?}", p.win_startup);
}

/// A stand-in user folder under %TEMP% (its own AppData, Startup and Documents): nothing in
/// AppData, the Startup folder or the PowerShell profile folders is ever written (a shared user
/// folder included), a shared folder in AppData is read-only (refused before any file is touched),
/// `policy set` warns about it, the Hub's view of the policy says so; Documents stays writable;
/// and a hooks folder without a dot that git's global settings name (`core.hooksPath`; git on
/// Windows runs any `#!` file there) is never written.
#[test]
fn startup_profiles_and_app_data_are_never_written() {
    use optermix_connector::files::{self, Places, Private, Transfers};
    use rea_protocol::wire_connector::{FilesParams, Root};
    let base = std::fs::canonicalize(scratch("b1")).unwrap();
    let home = base.join("home");
    let (roaming, local, docs) = (home.join("AppData").join("Roaming"), home.join("AppData").join("Local"), home.join("Documents"));
    let startup = roaming.join(r"Microsoft\Windows\Start Menu\Programs\Startup");
    for d in [&startup, &local.join("app"), &docs.join("PowerShell"), &docs.join("WindowsPowerShell"), &roaming.join("tool")] {
        std::fs::create_dir_all(d).unwrap();
    }
    let hooks = base.join("myhooks");
    // git config values take '\\' as an escape: the path with forward slashes, without \\?\.
    std::fs::write(home.join(".gitconfig"), format!("[core]\n\thooksPath = {}\n", plain(&hooks).replace('\\', "/"))).unwrap();
    let (app_data, win_startup) = Places::windows_places(Some(&roaming), Some(&local), Some(&docs), Some(&startup));
    let places = Places { home: Some(home.clone()), app_data, win_startup, ..Default::default() };
    let app_home = base.join("apphome");
    // git reads the settings of the canonical (\\?\) home: S17's first Windows run (46102454309)
    // found it did not (git for Windows does not open a \\?\ path), so the hooks folder below was
    // not kept. Asked of git directly, so a failure says which half broke.
    let named = files::git_named(&[home.join(".gitconfig")], std::slice::from_ref(&home));
    assert!(named.iter().any(|n| policy::within(n, &hooks)), "git's settings were not read: {named:?}");
    let private = Private::for_places(Some(&app_home), &places);
    let planned = |p: &Path| files::planned(p);
    for p in [
        startup.join("evil.bat"),
        docs.join(r"PowerShell\Microsoft.PowerShell_profile.ps1"),
        docs.join(r"WindowsPowerShell\profile.ps1"),
        docs.join(r"WindowsPowerShell\Modules\m\m.psm1"),
        local.join(r"app\settings.json"),
        roaming.join(r"tool\config.ini"),
        hooks.join("pre-commit"),
    ] {
        assert!(private.keeps(&planned(&p)).is_some(), "{p:?} is never written");
    }
    assert!(private.keeps(&planned(&docs.join("notes.txt"))).is_none(), "the control: Documents stays writable");
    // A shared folder in AppData: read-only, refused before anything is touched; reads stay.
    let mut policy = LocalPolicy::default();
    policy.capabilities.files = true;
    policy.roots = vec![Root { id: "roam".into(), label: "Roaming tool".into(), path: s(&std::fs::canonicalize(roaming.join("tool")).unwrap()) }, Root { id: "docs".into(), label: "Documents".into(), path: s(&std::fs::canonicalize(&docs).unwrap()) }];
    let transfers = Transfers::new();
    let fp = |root: &str, path: &str| FilesParams { root: root.into(), path: path.into(), to: None, transfer: None, offset: None, data: None };
    let trash = base.join("trash");
    let r = files::run_guarded("create", &fp("roam", "x.txt"), &policy, &transfers, "cl_01hzx4mmq2k7d9f3b8c6v5n4r2", Some(&trash), &private);
    assert!(matches!(&r, Err(f) if f.code.as_str() == "protected_path" && f.message.contains("AppData")), "{r:?}");
    assert!(!roaming.join(r"tool\x.txt").exists());
    assert!(private.read_only_root(&std::fs::canonicalize(&docs).unwrap()).is_none(), "Documents is not read-only");
    // `policy set` warns, and the Hub's view names the read-only folder.
    let w = policy::root_warnings_for(&policy, &app_home, &places);
    assert!(w.iter().any(|w| w.contains("read-only from the Hub") && w.contains("AppData")), "{w:?}");
    let _ = std::fs::remove_dir_all(&base);
}

/// S17 review: git for Windows and Git Bash read their own home folder (`%HOME%`, else
/// `%HOMEDRIVE%%HOMEPATH%` when it is a folder), which need not be `%USERPROFILE%` (MSYS2, Cygwin
/// or Emacs users, a corporate home share): the hooks folder its `.gitconfig` names, that file
/// itself, its `.config\git` and Git Bash's startup files there are never written. The control:
/// the same folders while git's home is the user's own are not kept.
#[test]
fn git_and_git_bash_read_their_own_home() {
    use optermix_connector::files::{self, Places, Private};
    let base = std::fs::canonicalize(scratch("ghome")).unwrap();
    let (home, ghome) = (base.join("home"), base.join("ghome"));
    for d in [&home, &ghome] {
        std::fs::create_dir_all(d).unwrap();
    }
    let ghooks = base.join("ghooks");
    std::fs::write(ghome.join(".gitconfig"), format!("[core]\n\thooksPath = {}\n", plain(&ghooks).replace('\\', "/"))).unwrap();
    let ghome_plain = plain(&ghome);
    let (drive, path) = ghome_plain.split_at(2);
    // HOME (as MSYS2 or Emacs set it), then HOMEDRIVE and HOMEPATH (a home share) without HOME.
    for env in [vec![("HOME", ghome_plain.clone())], vec![("HOMEDRIVE", drive.to_owned()), ("HOMEPATH", path.to_owned()), ("USERPROFILE", plain(&home))]] {
        let get = |k: &str| env.iter().find(|(n, _)| *n == k).map(|(_, v)| std::ffi::OsString::from(v));
        let mut places = Places::from_env(Some(home.clone()), &get);
        assert!(places.git_home.as_deref().is_some_and(|g| policy::within(g, &ghome) && policy::within(&ghome, g)), "{env:?}: {:?}", places.git_home);
        // This runner's own AppData holds %TEMP%: left out, so only git's home keeps these.
        places.app_data.clear();
        places.win_startup.clear();
        let private = Private::for_places(Some(&base.join("apphome")), &places);
        for p in [ghooks.join("pre-commit"), ghome.join(".gitconfig"), ghome.join(r".config\git\config"), ghome.join(".bashrc"), ghome.join(".bash_profile")] {
            assert!(private.keeps(&files::planned(&p)).is_some(), "{env:?}: {p:?} is never written");
        }
        assert!(private.keeps(&files::planned(&base.join(r"other\x.txt"))).is_none(), "the control: a folder git's settings do not name");
    }
    // HOME is the user's own folder: no second home, and git's settings there name nothing.
    let same = |k: &str| (k == "HOME").then(|| std::ffi::OsString::from(plain(&home)));
    let mut places = Places::from_env(Some(home.clone()), &same);
    assert_eq!(places.git_home, None);
    places.app_data.clear();
    places.win_startup.clear();
    let private = Private::for_places(Some(&base.join("apphome")), &places);
    assert!(private.keeps(&files::planned(&ghooks.join("pre-commit"))).is_none(), "the control: ghome's settings are not git's here");
    let _ = std::fs::remove_dir_all(&base);
}

/// S17 review (test gap): a hooks folder git's settings name by an 8.3 short name that does not
/// exist yet (`MYHOOK~1`) keeps the folder above it, so the Hub cannot create the long name
/// (`myhooks`) that spelling would reach; and an include under the canonical (`\\?\`) home spelled
/// with `/` and `..` (`sub/../inc.gitconfig`) is read (the hooks folder it names is kept) and is
/// kept itself (its `\\?\` spelling is normalised by its plain one before canonicalize).
#[test]
fn short_named_hooks_and_dotted_includes_are_kept() {
    use optermix_connector::files::{self, Places, Private};
    let base = std::fs::canonicalize(scratch("b1s")).unwrap();
    let (home, deep, inchooks) = (base.join("home"), base.join("deep"), base.join("inchooks"));
    for d in [&home.join("sub"), &deep] {
        std::fs::create_dir_all(d).unwrap();
    }
    let fwd = |p: &Path| plain(p).replace('\\', "/");
    std::fs::write(home.join(".gitconfig"), format!("[core]\n\thooksPath = {}/MYHOOK~1\n[include]\n\tpath = sub/../inc.gitconfig\n", fwd(&deep))).unwrap();
    std::fs::write(home.join("inc.gitconfig"), format!("[core]\n\thooksPath = {}\n", fwd(&inchooks))).unwrap();
    let places = Places { home: Some(home.clone()), ..Default::default() };
    let private = Private::for_places(Some(&base.join("apphome")), &places);
    for p in [deep.join("myhooks"), deep.join(r"myhooks\pre-commit"), deep.join(r"MYHOOK~1\pre-commit"), home.join("inc.gitconfig"), inchooks.join("pre-commit")] {
        assert!(private.keeps(&files::planned(&p)).is_some(), "{p:?} is never written");
    }
    assert!(private.keeps(&files::planned(&base.join(r"other\x.txt"))).is_none(), "the control: a folder git's settings do not name");
    let _ = std::fs::remove_dir_all(&base);
}

// ---- the daemon holds nothing of its caller's ------------------------------------------------------

const BIN: &str = env!("CARGO_BIN_EXE_optermix-connector");
const PIPE_SESSION: &str = "rea-m08-s17-pipes";

/// The connector for `dir`'s home, with a core that does not exist (`--hc`): its daemon waits for
/// that core and never dials the Hub.
fn connector(dir: &Path, args: &[&str]) -> Command {
    let mut c = Command::new(BIN);
    c.arg("--home").arg(dir).arg("--session").arg(PIPE_SESSION).arg("--hc").arg(dir.join("no-such-hc.exe")).args(args);
    c.env_remove("HC_SESSION").env_remove("HC_SOCKET").env_remove("HC_TERMINAL_ID").env_remove("HERDR_APP_HOME");
    c
}

/// Whether process `pid` still runs.
fn alive(pid: u32) -> bool {
    use windows_sys::Win32::Foundation::{CloseHandle, STILL_ACTIVE};
    use windows_sys::Win32::System::Threading::{GetExitCodeProcess, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    // SAFETY: OpenProcess takes no pointer; the handle is closed below.
    let h = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
    if h.is_null() {
        return false;
    }
    let mut code = 0u32;
    // SAFETY: `h` is the process handle opened above; `code` outlives the call.
    let ok = unsafe { GetExitCodeProcess(h, &mut code) } != 0;
    // SAFETY: opened above, closed once.
    unsafe { CloseHandle(h) };
    ok && code == STILL_ACTIVE as u32
}

/// Stops the test's daemon when dropped (`stop`, then TerminateProcess while it still holds its
/// home's lock), also when an assertion fails half-way, then removes the home.
struct DaemonGuard {
    dir: PathBuf,
}

impl Drop for DaemonGuard {
    fn drop(&mut self) {
        let _ = connector(&self.dir, &["stop", "--json"]).stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).status();
        if let Some(pid) = optermix_connector::daemon::Lock::holder(&Home::resolve(Some(&self.dir))).filter(|p| *p != 0) {
            use windows_sys::Win32::Foundation::CloseHandle;
            use windows_sys::Win32::System::Threading::{OpenProcess, PROCESS_TERMINATE, TerminateProcess};
            // SAFETY: the handle is opened, used and closed here.
            unsafe {
                let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
                if !h.is_null() {
                    TerminateProcess(h, 1);
                    CloseHandle(h);
                }
            }
        }
        let _ = std::fs::remove_dir_all(&self.dir);
    }
}

/// S17 (first full Windows harness run, ci-connector run 46112286738: "pair returns within 15 s and
/// closes its output ... output closed late: true"): std's `Command` passes every inheritable
/// handle on, so the daemon `pair` and `ensure-running` started held their callers' output pipes,
/// and a caller reading them to the end (the desktop's Ecosystem `exec`) waited for its timeout.
/// Here `ensure-running` runs with piped stdout and stderr (std makes the connector's ends
/// inheritable, as node does) and with one more inheritable pipe end that is none of its std
/// handles (a handle a caller leaked to it, as a shell or a .NET parent leaks its own output
/// pipe): all three reach their end within 5 s of the connector's exit while the daemon it
/// started still runs, and the daemon is stopped afterwards.
#[test]
fn the_daemon_holds_no_handle_of_its_caller() {
    use optermix_connector::state::DeviceFile;
    use rea_protocol::ids::{self, IdKind};
    use std::io::Read;
    use std::time::{Duration, Instant};
    if !hosted_runner("the_daemon_holds_no_handle_of_its_caller") {
        return;
    }
    let dir = scratch("pipes");
    let home = Home::resolve(Some(&dir));
    home.ensure().unwrap();
    let _cleanup = DaemonGuard { dir: dir.clone() };
    // A paired home (file key store: no Credential Manager item): `ensure-running` starts a daemon,
    // which waits for its missing core (up to an hour) and never dials the Hub.
    let (hub_key, _) = KeyPair::generate();
    let device = DeviceFile {
        v: 1,
        hub_url: "https://127.0.0.1:9".into(),
        hub_id: ids::new_id(IdKind::Hub),
        hub_pubkey: hub_key.public_b64u(),
        hub_name: "S17 pipe test".into(),
        device_id: ids::new_id(IdKind::Device),
        machine_id: ids::new_id(IdKind::Machine),
        ca_file: None,
        key_store: KeyStore::File,
        paired_at: paths::now_ms(),
        device_name: Some("Runner".into()),
        key_created_at: None,
        insecure_loopback: false,
    };
    device.save(&home).unwrap();
    policy::save(&home, &LocalPolicy::default()).unwrap();

    // The leaked handle: a pipe's write end, made inheritable just for this spawn (another test's
    // program started meanwhile may get it too: those end within seconds).
    let (leaked_r, leaked_w) = std::io::pipe().unwrap();
    {
        use std::os::windows::io::AsRawHandle;
        use windows_sys::Win32::Foundation::{HANDLE_FLAG_INHERIT, SetHandleInformation};
        // SAFETY: the handle is `leaked_w`'s, open for the call; no pointer is passed.
        assert_ne!(unsafe { SetHandleInformation(leaked_w.as_raw_handle() as _, HANDLE_FLAG_INHERIT, HANDLE_FLAG_INHERIT) }, 0);
    }
    let t0 = Instant::now();
    let mut child = connector(&dir, &["ensure-running", "--json"]).stdin(Stdio::null()).stdout(Stdio::piped()).stderr(Stdio::piped()).spawn().unwrap();
    drop(leaked_w);
    let (tx, rx) = std::sync::mpsc::channel::<(&'static str, Vec<u8>)>();
    let ends: [(&'static str, Box<dyn Read + Send>); 3] =
        [("stdout", Box::new(child.stdout.take().unwrap())), ("stderr", Box::new(child.stderr.take().unwrap())), ("the leaked pipe", Box::new(leaked_r))];
    for (name, mut end) in ends {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let mut bytes = Vec::new();
            let _ = end.read_to_end(&mut bytes);
            let _ = tx.send((name, bytes));
        });
    }
    drop(tx);
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        assert!(t0.elapsed() < Duration::from_secs(15), "ensure-running answers within 15 s");
        std::thread::sleep(Duration::from_millis(20));
    };
    let exited = Instant::now();
    let mut closed = std::collections::BTreeMap::new();
    while closed.len() < 3 {
        match rx.recv_timeout((exited + Duration::from_secs(5)).saturating_duration_since(Instant::now())) {
            Ok((name, bytes)) => {
                closed.insert(name, (bytes, exited.elapsed()));
            }
            Err(_) => break,
        }
    }
    let open: Vec<&str> = ["stdout", "stderr", "the leaked pipe"].into_iter().filter(|n| !closed.contains_key(n)).collect();
    let stdout = closed.get("stdout").map(|(b, _)| String::from_utf8_lossy(b).into_owned()).unwrap_or_default();
    assert!(open.is_empty(), "still open 5 s after ensure-running exited ({status}): {open:?}; a process it started holds the caller's handle. stdout: {stdout:?}");
    eprintln!("ensure-running exited after {:?}; ends closed {:?} after its exit", exited - t0, closed.iter().map(|(n, (_, d))| (*n, *d)).collect::<Vec<_>>());

    let v: serde_json::Value = serde_json::from_str(stdout.trim()).unwrap_or_else(|e| panic!("ensure-running printed no JSON ({e}): {stdout:?}"));
    assert_eq!((status.code(), v["started"].as_bool(), v["running"].as_bool()), (Some(0), Some(true), Some(true)), "{v}");
    let pid = v["pid"].as_u64().unwrap() as u32;
    // The ends closed because the daemon holds none of them, not because it ended.
    assert!(alive(pid), "the daemon (pid {pid}) still runs");
    assert_eq!(optermix_connector::daemon::Lock::holder(&home), Some(pid), "and holds its home's lock");
    assert!(closed["the leaked pipe"].0.is_empty(), "nothing wrote to the leaked pipe");

    let out = connector(&dir, &["stop", "--json"]).stdin(Stdio::null()).stderr(Stdio::null()).output().unwrap();
    let v: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!((v["was_running"].as_bool(), v["stopped"].as_bool()), (Some(true), Some(true)), "{v}");
    let deadline = Instant::now() + Duration::from_secs(5);
    while alive(pid) && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(50));
    }
    assert!(!alive(pid), "the daemon ended after stop");
}
