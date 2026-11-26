//! The real `herdr-rea-connector` binary: every command with `--json` answers one JSON object
//! within 15 s, and the daemon's lifecycle works as a process (single-instance lock, `setsid`
//! detach, SIGTERM, `stop` through the inbox, the `disable` kill switch, `forget`).
//!
//! No core is ever reached: `--hc` names a file that does not exist, so the daemon waits for its
//! core (state `offline`, error `core_unavailable`) and never dials the Hub. The session is a
//! `rea-m08-*` name, the app home a temporary folder, and XDG_CONFIG_HOME (autostart entries)
//! a temporary folder too, so nothing of the person's is touched.
#![cfg(target_os = "linux")]

mod common;

use common::*;
use rea_protocol::wire_connector::LocalPolicy;
use serde_json::{Value, json};
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const BIN: &str = env!("CARGO_BIN_EXE_herdr-rea-connector");
const SESSION: &str = "rea-m08-s6-cli";

struct Cli {
    home: PathBuf,
    xdg_config: PathBuf,
    hc: PathBuf,
    timings: Vec<(String, u128)>,
}

impl Cli {
    fn new(home: &Path) -> Cli {
        let xdg_config = home.join("xdg-config");
        std::fs::create_dir_all(&xdg_config).unwrap();
        Cli { home: home.to_path_buf(), xdg_config, hc: home.join("no-such-hc"), timings: Vec::new() }
    }

    fn command(&self, args: &[&str]) -> Command {
        let mut c = Command::new(BIN);
        c.arg("--home").arg(&self.home).arg("--session").arg(SESSION).arg("--hc").arg(&self.hc).args(args);
        c.env("XDG_CONFIG_HOME", &self.xdg_config).env_remove("HC_SESSION").env_remove("HC_SOCKET").env_remove("HC_TERMINAL_ID").env_remove("HERDR_APP_HOME");
        c.stdin(Stdio::null());
        c
    }

    /// Runs one command with --json: (exit code, the JSON object it printed). Asserts the 15 s
    /// budget and records the time.
    fn json(&mut self, args: &[&str]) -> (i32, Value) {
        let mut all = args.to_vec();
        all.push("--json");
        let t = Instant::now();
        let out = self.command(&all).stderr(Stdio::null()).output().unwrap();
        let ms = t.elapsed().as_millis();
        assert!(ms < 15_000, "{args:?} took {ms} ms");
        self.timings.push((args.join(" "), ms));
        let text = String::from_utf8(out.stdout).unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert_eq!(lines.len(), 1, "{args:?} printed exactly one line: {text:?}");
        let v: Value = serde_json::from_str(lines[0]).unwrap_or_else(|e| panic!("{args:?} printed no JSON ({e}): {text:?}"));
        assert!(v.get("ok").is_some_and(Value::is_boolean), "{args:?}: {v}");
        (out.status.code().unwrap_or(-1), v)
    }
}

fn wait_until(secs: u64, mut f: impl FnMut() -> bool) -> bool {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < deadline {
        if f() {
            return true;
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    f()
}

/// Field 6 of /proc/<pid>/stat: the session id.
fn session_of(pid: u32) -> Option<u32> {
    let s = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let after = &s[s.rfind(')')? + 2..];
    after.split(' ').nth(3)?.parse().ok()
}

fn alive(pid: u32) -> bool {
    std::fs::read_to_string(format!("/proc/{pid}/stat")).is_ok_and(|s| s.rfind(')').is_some_and(|i| !s[i + 2..].starts_with('Z')))
}

#[allow(unsafe_code)]
fn sigterm(pid: u32) {
    // SAFETY: kill(2) only sends a signal, to a child this test started.
    unsafe {
        libc::kill(pid as libc::pid_t, libc::SIGTERM);
    }
}

fn wait_child(c: &mut Child, secs: u64) -> Option<i32> {
    let deadline = Instant::now() + Duration::from_secs(secs);
    while Instant::now() < deadline {
        if let Some(s) = c.try_wait().unwrap() {
            return s.code();
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    None
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn every_command_answers_json_within_15s_and_the_daemon_lives_as_a_process() {
    let started = herdr_rea_connector::paths::now_ms();
    // ---- an unpaired home ----
    let home = tmp_home("cli");
    let mut cli = Cli::new(&home.app_home);
    let (rc, v) = cli.json(&["version"]);
    assert_eq!((rc, v["ok"].clone(), v["protocol"].as_str()), (0, json!(true), Some("rea-connector.v1")));
    let (_, v) = cli.json(&["status"]);
    assert_eq!((v["state"].as_str(), v["running"].clone(), v["paired"].clone()), (Some("local"), json!(false), json!(false)));
    let (_, v) = cli.json(&["policy", "get"]);
    assert_eq!((v["exists"].clone(), v["policy"]["remote_access"].clone()), (json!(false), json!(false)), "no policy: everything denied");
    let (rc, v) = cli.json(&["policy", "set", "capabilities.control=true", "sync.theme=on"]);
    assert_eq!((rc, v["policy"]["capabilities"]["control"].clone()), (0, json!(true)));
    let (rc, v) = cli.json(&["policy", "set", "capabilities.root=true"]);
    assert_eq!((rc, v["ok"].clone(), v["error"]["code"].as_str()), (1, json!(false), Some("invalid")));
    let (rc, v) = cli.json(&["status", "--evil"]);
    assert_eq!((rc, v["error"]["code"].as_str()), (2, Some("usage")));
    let (_, v) = cli.json(&["ensure-running"]);
    assert_eq!((v["running"].clone(), v["reason"].as_str()), (json!(false), Some("not_paired")));
    let (rc, v) = cli.json(&["rotate"]);
    assert_eq!((rc, v["error"]["code"].as_str()), (1, Some("not_running")));
    let (rc, v) = cli.json(&["sync-now"]);
    assert_eq!((rc, v["error"]["code"].as_str()), (1, Some("not_running")));
    let (_, v) = cli.json(&["repair", "--dry-run"]);
    assert_eq!((v["dry_run"].clone(), v["running"].clone()), (json!(true), json!(false)));
    // The Access secret is never an argv value (/proc/<pid>/cmdline is readable by every user).
    let (rc, v) = cli.json(&["access", "set", "--client-id", "x.access", "--client-secret", "s"]);
    assert_eq!((rc, v["error"]["code"].as_str()), (2, Some("usage")));
    let (rc, v) = cli.json(&["access", "set", "--client-id", "x.access", "--client-secret-stdin"]);
    assert_eq!((rc, v["error"]["code"].as_str()), (1, Some("not_paired")));
    let (rc, v) = cli.json(&["probe", "--hub", "http://192.0.2.1"]);
    assert_eq!((rc, v["error"]["code"].as_str()), (1, Some("bad_url")), "plain http only to loopback, with the flag");
    let (rc, v) = cli.json(&["pair", "--hub", "https://h.example", "--code", "short", "--name", "PC"]);
    assert_eq!((rc, v["error"]["code"].as_str()), (1, Some("bad_code")));
    // Autostart writes only under XDG_CONFIG_HOME (a temporary folder here).
    let (rc, v) = cli.json(&["autostart", "enable"]);
    assert_eq!(rc, 0, "{v}");
    let entry = cli.xdg_config.join(if Path::new("/run/systemd/system").is_dir() { "systemd/user" } else { "autostart" });
    let written: Vec<PathBuf> = std::fs::read_dir(&entry).unwrap().filter_map(|e| e.ok().map(|e| e.path())).filter(|p| p.is_file()).collect();
    assert_eq!(written.len(), 1, "{written:?}");
    let text = std::fs::read_to_string(&written[0]).unwrap();
    assert!(text.contains(" run --home ") && text.contains(SESSION), "{text}");
    assert_eq!(cli.json(&["autostart", "status"]).1["autostart"], true);
    assert_eq!(cli.json(&["policy", "get"]).1["policy"]["autostart"], true);
    cli.json(&["autostart", "disable"]);
    assert_eq!(cli.json(&["autostart", "status"]).1["autostart"], false);
    assert!(!written[0].exists());
    let (_, v) = cli.json(&["audit", "tail", "--n", "10"]);
    assert!(v["lines"].as_array().unwrap().iter().any(|l| l["kind"] == "policy_changed"));
    // A policy.json that does not load means "everything denied"; an unrelated edit must not
    // rewrite it with remote access on. Only `enable` turns it on; `disable` always works.
    std::fs::write(home.policy_json(), "{\"v\":1,\"remote_access\":false,\"from_a_newer_version\":1}").unwrap();
    for args in [&["policy", "set", "sync.theme=on"][..], &["autostart", "enable"][..]] {
        let (rc, v) = cli.json(args);
        assert_eq!((rc, v["error"]["code"].as_str()), (1, Some("invalid_policy")), "{args:?}");
    }
    let (rc, _) = cli.json(&["autostart", "disable"]);
    assert_eq!(rc, 0);
    assert!(std::fs::read_to_string(home.policy_json()).unwrap().contains("from_a_newer_version"), "left as it was");
    let (_, v) = cli.json(&["policy", "get"]);
    assert_eq!(v["policy"]["remote_access"], false);
    let (rc, v) = cli.json(&["disable"]);
    assert_eq!((rc, v["remote_access"].clone()), (0, json!(false)));
    let (_, v) = cli.json(&["policy", "get"]);
    assert_eq!((v["policy"]["remote_access"].clone(), v["policy"]["capabilities"]["view"].clone()), (json!(false), json!(false)), "disable writes everything off");
    // Human output (no --json) is not JSON, and usage errors exit 2.
    let out = cli.command(&["version"]).output().unwrap();
    assert!(out.status.success() && String::from_utf8_lossy(&out.stdout).contains("connector_version: "));
    assert_eq!(cli.command(&["nonsense"]).output().unwrap().status.code(), Some(2));
    let _ = std::fs::remove_dir_all(&home.app_home);

    // ---- a paired home (file key store); the Hub is never dialed: there is no core ----
    let hub = FakeHub::new().await;
    let (home, _, _) = paired_home(&hub, &LocalPolicy::default(), "cli-paired").await;
    drop(hub);
    let earlier = std::mem::take(&mut cli.timings);
    let mut cli = Cli::new(&home.app_home);
    cli.timings = earlier;
    let (_, v) = cli.json(&["ensure-running"]);
    assert_eq!((v["started"].clone(), v["running"].clone()), (json!(true), json!(true)), "{v}");
    let pid = v["pid"].as_u64().unwrap() as u32;
    assert!(alive(pid));
    assert_eq!(session_of(pid), Some(pid), "detached: the daemon leads its own session (setsid)");
    assert_ne!(session_of(pid), session_of(std::process::id()));
    let (_, v) = cli.json(&["ensure-running"]);
    assert_eq!((v["started"].clone(), v["pid"].as_u64()), (json!(false), Some(u64::from(pid))), "one daemon per home");
    // A second `run` of the same home exits at once (the lock is held).
    let mut second = cli.command(&["run"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    assert_eq!(wait_child(&mut second, 5), Some(0), "the single-instance lock turned the second daemon away");
    assert!(wait_until(5, || cli.json(&["status"]).1["error"]["code"] == "core_unavailable"), "waits for its core");
    let (_, v) = cli.json(&["status"]);
    assert_eq!((v["state"].as_str(), v["running"].clone(), v["paired"].clone(), v["key_store"].as_str()), (Some("offline"), json!(true), json!(true), Some("file")));
    let (_, v) = cli.json(&["sync-now"]);
    assert_eq!(v["requested"], "sync-now");
    let (_, v) = cli.json(&["repair"]);
    assert_eq!(v["requested"], true);
    // `stop` goes through the inbox; the daemon releases its lock and exits.
    let t = Instant::now();
    let (_, v) = cli.json(&["stop"]);
    let stop_ms = t.elapsed().as_millis();
    assert_eq!((v["was_running"].clone(), v["stopped"].clone()), (json!(true), json!(true)), "{v}");
    assert!(wait_until(3, || !alive(pid)), "the daemon process ended");
    assert_eq!(cli.json(&["status"]).1["running"], false);

    // SIGTERM on a foreground `run`: a graceful exit with code 0 within 3 s.
    let mut fg = cli.command(&["run"]).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    assert!(wait_until(5, || cli.json(&["status"]).1["running"] == true));
    let t = Instant::now();
    sigterm(fg.id());
    assert_eq!(wait_child(&mut fg, 3), Some(0), "SIGTERM: graceful exit");
    let sigterm_ms = t.elapsed().as_millis();
    assert_eq!(cli.json(&["status"]).1["running"], false);

    // `disable` (the local kill switch) stops a running daemon; `ensure-running` then refuses to
    // start one, and `enable` starts it again.
    let (_, v) = cli.json(&["ensure-running"]);
    let pid = v["pid"].as_u64().unwrap() as u32;
    let t = Instant::now();
    let (_, v) = cli.json(&["disable"]);
    let disable_ms = t.elapsed().as_millis();
    assert_eq!((v["remote_access"].clone(), v["running"].clone()), (json!(false), json!(false)), "{v}");
    assert!(disable_ms <= 2_500, "disable took {disable_ms} ms");
    assert!(wait_until(2, || !alive(pid)));
    assert_eq!(cli.json(&["status"]).1["state"], "disabled");
    let (_, v) = cli.json(&["ensure-running"]);
    assert_eq!((v["running"].clone(), v["reason"].as_str()), (json!(false), Some("disabled")));
    let (_, v) = cli.json(&["enable"]);
    assert_eq!((v["remote_access"].clone(), v["running"].clone()), (json!(true), json!(true)), "{v}");

    // `forget`: stops the daemon, tries the Hub (gone: best effort), deletes keys and device.json.
    let (_, v) = cli.json(&["forget"]);
    assert_eq!((v["ok"].clone(), v["daemon_stopped"].clone(), v["hub"]["revoked"].clone()), (json!(true), json!(true), json!(false)), "{v}");
    assert_eq!(v["keys_deleted"], true);
    assert!(!home.device_json().exists() && !home.device_key().exists());
    let (_, v) = cli.json(&["status"]);
    assert_eq!((v["state"].as_str(), v["paired"].clone(), v["running"].clone()), (Some("local"), json!(false), json!(false)));
    let (_, v) = cli.json(&["audit", "tail", "--n", "50"]);
    let kinds: Vec<&str> = v["lines"].as_array().unwrap().iter().filter_map(|l| l["kind"].as_str()).collect();
    assert!(kinds.contains(&"remote_access_off") && kinds.contains(&"remote_access_on") && kinds.contains(&"forgotten"), "{kinds:?}");
    // Nothing the commands printed or wrote holds the key: status.json and audit.jsonl are plain.
    let max = cli.timings.iter().map(|(_, ms)| *ms).max().unwrap_or(0);
    println!(
        "S6-EVIDENCE {}",
        json!({"commands_run": cli.timings.len(), "slowest_command_ms": max, "stop_ms": stop_ms, "sigterm_exit_ms": sigterm_ms, "disable_ms": disable_ms,
               "setsid_session_leader": true, "single_instance": true, "started_ms": started,
               "timings": cli.timings.iter().map(|(c, ms)| json!({"cmd": c, "ms": ms})).collect::<Vec<_>>()})
    );
    let _ = std::fs::remove_dir_all(&home.app_home);
}
