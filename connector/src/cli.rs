//! The command line. Every command accepts `--json` (one JSON object on stdout, `{ok:true,...}` or
//! `{ok:false, error:{code, message}}`) and returns within 15 s, so the desktop's Ecosystem mod
//! can run it through `exec` with `timeout: 15000`. Global options, anywhere on the line:
//! `--home <app home>`, `--session <core session>`, `--hc <hc binary>`, `--json`.

use crate::audit::{Audit, Line};
use crate::core_link::{self, HcConnector};
use crate::daemon::{self, DaemonArgs, Lock};
use crate::keystore::{self, CfAccess, Keys, Slot};
use crate::pairing::{self, PairArgs, code_of, coded};
use crate::paths::{self, Home};
use crate::state::{DeviceFile, PairingFile};
use crate::status::{State, Status};
use crate::{autostart, policy};
use anyhow::Result;
use rea_protocol::limits;
use rea_protocol::wire_connector::LocalPolicy;
use serde_json::{Value, json};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const USAGE: &str = "usage: optermix-connector [--home <dir>] [--session <name>] [--hc <path>] [--json] <command>
commands:
  probe --hub <url> [--ca-file <pem>] [--allow-insecure-loopback]
  pair --hub <url> --code <code> --name <name> [--ca-file <pem>] [--key-store file] [--allow-insecure-loopback]
  status | ensure-running | run | stop | enable | disable | version
  policy get | policy set [--allow-home-root] <key>=<value>...
  rotate | forget | sync-now | repair [--dry-run]
  audit tail [--n <count>]
  autostart enable|disable|status
  access set --client-id <id> --client-secret-stdin | access clear
  prefs status | prefs resolve --key <key> --use server|local";

// The Access secret is read from stdin only: an argv value is readable by every local user
// through /proc/<pid>/cmdline (TM-26).
const VALUE_FLAGS: [&str; 12] = ["--home", "--session", "--hc", "--hub", "--code", "--name", "--ca-file", "--key-store", "--n", "--client-id", "--key", "--use"];
const BOOL_FLAGS: [&str; 5] = ["--json", "--allow-insecure-loopback", "--dry-run", "--client-secret-stdin", "--allow-home-root"];

/// Parsed arguments.
#[derive(Debug, Default)]
pub struct Args {
    pub flags: BTreeMap<String, String>,
    pub bools: Vec<String>,
    pub words: Vec<String>,
}

impl Args {
    pub fn parse(argv: &[String]) -> Result<Args> {
        let mut a = Args::default();
        let mut i = 0;
        while i < argv.len() {
            let s = &argv[i];
            if let Some((k, v)) = s.split_once('=').filter(|(k, _)| VALUE_FLAGS.contains(k)) {
                a.flags.insert(k.into(), v.into());
            } else if VALUE_FLAGS.contains(&s.as_str()) {
                let v = argv.get(i + 1).ok_or_else(|| coded("usage", format!("{s} needs a value")))?;
                a.flags.insert(s.clone(), v.clone());
                i += 1;
            } else if BOOL_FLAGS.contains(&s.as_str()) {
                a.bools.push(s.clone());
            } else if s.starts_with("--") {
                return Err(coded("usage", format!("unknown option {s}")));
            } else {
                a.words.push(s.clone());
            }
            i += 1;
        }
        Ok(a)
    }

    pub fn flag(&self, k: &str) -> Option<&str> {
        self.flags.get(k).map(String::as_str)
    }

    pub fn has(&self, k: &str) -> bool {
        self.bools.iter().any(|b| b == k)
    }

    fn word(&self, i: usize) -> Option<&str> {
        self.words.get(i).map(String::as_str)
    }

    fn need(&self, k: &str) -> Result<&str> {
        self.flag(k).ok_or_else(|| coded("usage", format!("{k} is required")))
    }

    fn home(&self) -> Home {
        Home::resolve(self.flag("--home").map(Path::new))
    }
}

/// The process entry point. Returns the exit code.
pub fn main() -> i32 {
    // Windows: the caller's stdin, stdout and stderr are made not inheritable, so a program this
    // command starts gets them only when it is given them (detach.rs; defensive, no test covers it).
    #[cfg(windows)]
    crate::detach::stdio_not_inherited();
    let argv: Vec<String> = std::env::args().skip(1).collect();
    let mut args = match Args::parse(&argv) {
        Ok(a) => a,
        Err(e) => return print_result(argv.iter().any(|a| a == "--json"), Err(e)),
    };
    let json = args.has("--json");
    // M09 S2: the one-time move of the 0.8.0 home, before any lock, file or thread of it.
    if let Some(report) = migrate_home(&mut args, &optermix_migrate::Env::from_process()) {
        if let Some(notice) = report.notice()
            && !json
        {
            eprintln!("{}: {notice}", paths::CONNECTOR_NAME);
        }
        // The move stopped a running 0.8.0 connector: start one for the home in use, so remote
        // access never waits for the window (M08 R2). Best effort; the command runs either way.
        if restarts_connector(&args, &report) {
            let _ = ensure_running(&args.home(), &args);
        }
    }
    // M09 S3 (design M3): the default home's 0.8.0 autostart entry is replaced, on every start
    // until it is (best effort; the old entry keeps working through the compat link meanwhile).
    replace_legacy_autostart(&args, &optermix_migrate::Env::from_process(), json);
    if args.word(0) == Some("run") {
        let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build();
        let Ok(rt) = rt else { return 1 };
        let session = match core_link::resolve_session(args.flag("--session")) {
            Ok(s) => s,
            Err(e) => return print_result(json, Err(coded("bad_session", format!("{e:#}")))),
        };
        return rt.block_on(daemon::run(DaemonArgs { home: args.home(), session, hc: args.flag("--hc").map(PathBuf::from) }));
    }
    let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(rt) => rt,
        Err(_) => return 1,
    };
    let budget = Duration::from_millis(limits::CLI_TIMEOUT_MS - 1000);
    let r = rt.block_on(async { tokio::time::timeout(budget, command(&args)).await.unwrap_or_else(|_| Err(coded("timeout", "the command did not finish within 15 s"))) });
    print_result(json, r)
}

/// M09 S2 (design M1): moves the default app home from the 0.8.0 folder to the new one, as the
/// desktop does, when this command uses the default home: no `--home`, or a `--home` naming one
/// of the two default folders (a 0.8.0 autostart entry spells the old one out). `--home` is then
/// set to the home to use (the new folder, or the old one while the move is deferred). Another
/// `--home`, `HERDR_APP_HOME` and `version` move nothing. None when nothing was considered.
pub fn migrate_home(args: &mut Args, env: &optermix_migrate::Env) -> Option<optermix_migrate::Report> {
    if matches!(args.word(0), None | Some("version")) {
        return None;
    }
    let given = args.flag("--home").map(PathBuf::from);
    if let Some(g) = &given
        && (env.explicit_home.is_some() || !optermix_migrate::is_default_home(env, g))
    {
        return None;
    }
    // std cannot probe the desktop's socket on Windows: there a socket file defers the move to
    // the desktop's own start (which can), and without one the connector moves the home itself.
    let opts = optermix_migrate::Options::new(paths::CONNECTOR_NAME, crate::VERSION);
    let report = optermix_migrate::migrate(env, &opts);
    if given.is_some() {
        args.flags.insert("--home".into(), report.home.to_string_lossy().into_owned());
    }
    Some(report)
}

/// M09 S3 (design M3): replaces the default home's 0.8.0 autostart entry once the home is the
/// new default folder (after the M1 move; not while it is deferred). Another `--home` and
/// `version` look at nothing. Notices go to stderr unless `--json`.
fn replace_legacy_autostart(args: &Args, env: &optermix_migrate::Env, json: bool) {
    if matches!(args.word(0), None | Some("version")) {
        return;
    }
    let home = args.home();
    if home.app_home != paths::default_app_home() || home.app_home == env.legacy_home() {
        return;
    }
    match autostart::migrate_legacy(&home) {
        Ok(v) if !json => {
            for r in v["replaced"].as_array().into_iter().flatten() {
                eprintln!("{}: autostart entry {} replaced by {}", paths::CONNECTOR_NAME, r["from"].as_str().unwrap_or("?"), r["to"].as_str().unwrap_or("?"));
            }
            for u in v["updated"].as_array().into_iter().flatten() {
                eprintln!("{}: autostart entry {} now names the moved app home", paths::CONNECTOR_NAME, u["entry"].as_str().unwrap_or("?"));
            }
            for l in v["left"].as_array().into_iter().flatten() {
                eprintln!("{}: autostart entry {}: {}", paths::CONNECTOR_NAME, l["entry"].as_str().unwrap_or("?"), l["note"].as_str().unwrap_or("?"));
            }
        }
        Ok(_) => {}
        Err(e) if !json => eprintln!("{}: the old autostart entry was not replaced yet ({e:#}); it still works, and the next start tries again", paths::CONNECTOR_NAME),
        Err(_) => {}
    }
}

/// Whether this command, after a home move that stopped a running connector, must start one again:
/// yes, unless the command starts or stops the connector itself (`run` is the connector;
/// `ensure-running`, `pair`, `enable` and `repair` start it; `stop`, `disable` and `forget` mean
/// it to stay stopped).
pub fn restarts_connector(args: &Args, report: &optermix_migrate::Report) -> bool {
    report.stopped_connector && !matches!(args.word(0), Some("run" | "ensure-running" | "pair" | "enable" | "repair" | "stop" | "disable" | "forget"))
}

fn print_result(json: bool, r: Result<Value>) -> i32 {
    match r {
        Ok(v) => {
            if json {
                println!("{v}");
            } else {
                println!("{}", human(&v));
            }
            if v.get("ok") == Some(&Value::Bool(false)) { 1 } else { 0 }
        }
        Err(e) => {
            let code = code_of(&e);
            let message = rea_protocol::sanitize::msg(&e.downcast_ref::<pairing::Coded>().map(|c| c.message.clone()).unwrap_or_else(|| format!("{e:#}")));
            if json {
                println!("{}", json!({"ok": false, "error": {"code": code, "message": message}}));
            } else {
                eprintln!("optermix-connector: {code}: {message}");
                if code == "usage" {
                    eprintln!("{USAGE}");
                }
            }
            if code == "usage" { 2 } else { 1 }
        }
    }
}

fn human(v: &Value) -> String {
    match v {
        Value::Object(m) => m.iter().filter(|(k, _)| *k != "ok").map(|(k, v)| format!("{k}: {}", if let Value::String(s) = v { s.clone() } else { v.to_string() })).collect::<Vec<_>>().join("\n"),
        other => other.to_string(),
    }
}

fn connector(args: &Args) -> Result<HcConnector> {
    let session = core_link::resolve_session(args.flag("--session")).map_err(|e| coded("bad_session", format!("{e:#}")))?;
    let hc = core_link::find_hc(args.flag("--hc").map(Path::new)).map_err(|e| coded("no_core", format!("{e:#}")))?;
    Ok(HcConnector { hc, session })
}

fn running(home: &Home) -> Option<u32> {
    Lock::holder(home)
}

/// Starts the daemon unless it runs, it has nothing to do, or remote access is off.
fn ensure_running(home: &Home, args: &Args) -> Result<Value> {
    if let Some(pid) = running(home) {
        return Ok(json!({"ok": true, "running": true, "started": false, "pid": pid}));
    }
    let paired = home.device_json().exists();
    if !paired && !home.pairing_json().exists() {
        return Ok(json!({"ok": true, "running": false, "started": false, "reason": "not_paired"}));
    }
    if paired && !policy::effective(home).remote_access {
        return Ok(json!({"ok": true, "running": false, "started": false, "reason": "disabled"}));
    }
    let session = core_link::resolve_session(args.flag("--session")).map_err(|e| coded("bad_session", format!("{e:#}")))?;
    home.ensure()?;
    let child = daemon::spawn_detached(home, &session, args.flag("--hc").map(Path::new))?;
    for _ in 0..40 {
        if let Some(pid) = running(home) {
            return Ok(json!({"ok": true, "running": true, "started": true, "pid": pid}));
        }
        std::thread::sleep(Duration::from_millis(50));
    }
    Ok(json!({"ok": true, "running": running(home).is_some(), "started": true, "pid": child}))
}

/// Asks the daemon to stop and waits up to `secs` for its lock to be released (then SIGTERM).
async fn stop_daemon(home: &Home, secs: u64) -> Result<bool> {
    let Some(pid) = running(home) else { return Ok(false) };
    daemon::post_inbox(home, "stop", None)?;
    for i in 0..(secs * 10) {
        tokio::time::sleep(Duration::from_millis(100)).await;
        if running(home).is_none() {
            return Ok(true);
        }
        if i == secs * 10 / 2 {
            terminate(pid);
        }
    }
    Ok(running(home).is_none())
}

/// SIGTERM to the daemon whose pid its own lock file holds (SIGTERM is graceful too).
#[cfg(unix)]
#[allow(unsafe_code)]
fn terminate(pid: u32) {
    if pid > 1 {
        // SAFETY: kill(2) only sends a signal.
        unsafe {
            libc::kill(pid as libc::pid_t, libc::SIGTERM);
        }
    }
}

#[cfg(not(unix))]
fn terminate(_pid: u32) {}

fn status_value(home: &Home) -> Value {
    let pid = running(home);
    let mut st = Status::load(home).unwrap_or_else(|| Status::new(if home.pairing_json().exists() { State::PairingPending } else { State::Local }));
    let stale = pid.is_none() && matches!(st.state, State::Online | State::Connecting);
    if stale {
        st.state = State::Offline;
    }
    let mut v = json!(st);
    v["ok"] = json!(true);
    v["running"] = json!(pid.is_some());
    v["paired"] = json!(home.device_json().exists());
    v["stale"] = json!(stale);
    v["key_store"] = json!(DeviceFile::load(home).ok().flatten().map(|d| keystore::kind_name(d.key_store)));
    v["autostart"] = json!(autostart::enabled(home));
    // M09 S3: 0.8.0 autostart entries still there (another home's, or not the connector's).
    let legacy = autostart::legacy_status(home);
    if legacy.as_array().is_some_and(|a| !a.is_empty()) {
        v["autostart_legacy"] = legacy;
    }
    v
}

/// The policy an edit starts from. A missing file starts from the defaults (what approval
/// writes). A file that exists but does not load is refused: the daemon treats it as "everything
/// denied", and an unrelated edit must not rewrite it with remote access on. Only `enable` turns
/// remote access on, and `disable` always works.
fn load_policy_for_edit(home: &Home) -> Result<LocalPolicy> {
    match policy::load(home) {
        Some(p) => Ok(p),
        None if !home.policy_json().exists() => Ok(LocalPolicy::default()),
        None => Err(coded("invalid_policy", "policy.json cannot be read, so everything is denied; run disable (everything off) or enable (the defaults) to replace it")),
    }
}

/// `probe` of the paired Hub's own address without `--ca-file` uses the CA file chosen at
/// pairing (device.json) and its loopback consent, so the desktop's "Test connection" checks what
/// the link itself trusts (open item 13). Another address, or an explicit `--ca-file`, is probed
/// as given.
fn probe_tls(home: &Home, hub: &str, ca_file: Option<&str>, loopback: bool) -> (Option<String>, bool) {
    if ca_file.is_some() {
        return (ca_file.map(str::to_owned), loopback);
    }
    let Ok(Some(d)) = DeviceFile::load(home) else { return (None, loopback) };
    let canonical = |u: &str| crate::http::HubUrl::parse(u, true).ok().map(|u| u.canonical());
    match (canonical(hub), canonical(&d.hub_url)) {
        (Some(a), Some(b)) if a == b => (d.ca_file.clone(), loopback || d.insecure_loopback),
        _ => (None, loopback),
    }
}

async fn command(args: &Args) -> Result<Value> {
    let home = args.home();
    let cmd = args.word(0).ok_or_else(|| coded("usage", "no command"))?;
    match cmd {
        // `features`: what the desktop's Ecosystem pages may offer (S12: shared preferences and
        // their conflict commands).
        "version" => Ok(json!({"ok": true, "connector_version": crate::VERSION, "protocol": rea_protocol::CONNECTOR_PROTOCOL, "min_core": rea_protocol::wire_connector::MIN_CORE_VERSION, "features": FEATURES})),
        "probe" => {
            let hub = args.need("--hub")?;
            let (ca, loopback) = probe_tls(&home, hub, args.flag("--ca-file"), args.has("--allow-insecure-loopback"));
            pairing::probe(hub, ca.as_deref().map(Path::new), loopback).await
        }
        "pair" => {
            let ks = args.flag("--key-store");
            if ks.is_some_and(|k| k != "file") {
                return Err(coded("usage", "--key-store takes only 'file' (the OS store is the default)"));
            }
            // A pending request's daemon polls with the key it holds; a new request replaces
            // both, so that daemon stops first.
            if home.pairing_json().exists() && !home.device_json().exists() {
                let _ = stop_daemon(&home, 4).await;
            }
            let v = pairing::pair(PairArgs {
                home: &home,
                url: args.need("--hub")?,
                code: args.need("--code")?,
                name: args.need("--name")?,
                ca_file: args.flag("--ca-file").map(Path::new),
                file_store: ks == Some("file"),
                allow_insecure_loopback: args.has("--allow-insecure-loopback"),
                connector: connector(args)?,
            })
            .await?;
            let started = ensure_running(&home, args).map(|v| v.get("running").cloned().unwrap_or(Value::Null)).unwrap_or(Value::Bool(false));
            let mut v = v;
            v["daemon_running"] = started;
            Ok(v)
        }
        "status" => Ok(status_value(&home)),
        "ensure-running" => ensure_running(&home, args),
        "stop" => {
            let was = running(&home).is_some();
            let stopped = stop_daemon(&home, 5).await?;
            Ok(json!({"ok": !was || stopped, "was_running": was, "stopped": stopped}))
        }
        "enable" => {
            home.ensure()?;
            let mut p = load_policy_for_edit(&home).unwrap_or_default();
            p.remote_access = true;
            policy::save(&home, &p)?;
            Audit::new(&home).write(&Line::new("remote_access_on", "ok"));
            let r = ensure_running(&home, args)?;
            Ok(json!({"ok": true, "remote_access": true, "running": r["running"]}))
        }
        "disable" => {
            home.ensure()?;
            let mut p = load_policy_for_edit(&home).unwrap_or_else(|_| policy::denied());
            p.remote_access = false;
            policy::save(&home, &p)?;
            Audit::new(&home).write(&Line::new("remote_access_off", "ok"));
            // The daemon notices within 2 s and shuts down gracefully; wait for it.
            let mut stopped = running(&home).is_none();
            for _ in 0..40 {
                if stopped {
                    break;
                }
                tokio::time::sleep(Duration::from_millis(100)).await;
                stopped = running(&home).is_none();
            }
            Ok(json!({"ok": true, "remote_access": false, "running": !stopped}))
        }
        "policy" => match args.word(1) {
            Some("get") => {
                // S14 review round 4: the warnings about the shared folders, also for a policy
                // that was set before (the Ecosystem page shows them next to its roots).
                let p = policy::effective(&home);
                let warnings = policy::root_warnings(&p, &home.app_home);
                Ok(json!({"ok": true, "exists": home.policy_json().exists(), "policy": p, "warnings": warnings}))
            }
            Some("set") => {
                let sets = &args.words[2..];
                if sets.is_empty() {
                    return Err(coded("usage", "policy set <key>=<value>"));
                }
                home.ensure()?;
                let mut p = load_policy_for_edit(&home)?;
                let before = p.clone();
                for s in sets {
                    policy::set(&mut p, s).map_err(|e| coded("invalid", format!("{e:#}")))?;
                }
                // S14 review rounds 3 and 4: no shared folder inside the app's own folder; a new one
                // that is or holds the home folder only with --allow-home-root (the person's
                // opt-in); warnings about every shared folder, whatever key was set.
                let touches = |k: &str| sets.iter().any(|s| s.split_once('=').is_some_and(|(key, _)| key.trim() == k));
                let warnings = policy::check_roots(&p, &before, &home.app_home, touches("roots"), args.has("--allow-home-root")).map_err(|e| coded("invalid", format!("{e:#}")))?;
                policy::save(&home, &p)?;
                Audit::new(&home).write(&Line::new("policy_changed", "ok").detail(sets.iter().filter_map(|s| s.split_once('=').map(|(k, _)| k)).collect::<Vec<_>>().join(",")));
                Ok(json!({"ok": true, "policy": p, "warnings": warnings}))
            }
            _ => Err(coded("usage", "policy get | policy set <key>=<value>")),
        },
        "rotate" | "sync-now" => {
            if running(&home).is_none() {
                return Err(coded("not_running", "the connector is not running"));
            }
            daemon::post_inbox(&home, cmd, None)?;
            Ok(json!({"ok": true, "requested": cmd}))
        }
        "repair" => {
            let dry = args.has("--dry-run");
            let pid = running(&home);
            let plan = ["re-read herdr-app and rea.control from the local core", "send the Hub a fresh snapshot", "keep every terminal, layout and key as it is"];
            if dry {
                return Ok(json!({"ok": true, "dry_run": true, "running": pid.is_some(), "would": plan}));
            }
            if pid.is_some() {
                daemon::post_inbox(&home, "repair", Some(false))?;
                Ok(json!({"ok": true, "dry_run": false, "requested": true, "did": plan}))
            } else {
                let r = ensure_running(&home, args)?;
                Ok(json!({"ok": true, "dry_run": false, "started": r["started"], "running": r["running"]}))
            }
        }
        "forget" => forget(&home).await,
        "audit" => match args.word(1) {
            Some("tail") => {
                let n = args.flag("--n").map(|n| n.parse::<usize>()).transpose().map_err(|_| coded("usage", "--n is a count"))?.unwrap_or(50).min(1000);
                Ok(json!({"ok": true, "lines": Audit::new(&home).tail(n)}))
            }
            _ => Err(coded("usage", "audit tail [--n <count>]")),
        },
        "autostart" => {
            let session = core_link::resolve_session(args.flag("--session")).map_err(|e| coded("bad_session", format!("{e:#}")))?;
            match args.word(1) {
                Some("enable") => {
                    home.ensure()?;
                    let mut p = load_policy_for_edit(&home)?;
                    let where_ = autostart::enable(&home, &session)?;
                    p.autostart = true;
                    policy::save(&home, &p)?;
                    Ok(json!({"ok": true, "autostart": true, "entry": where_}))
                }
                Some("disable") => {
                    let r = autostart::disable(&home)?;
                    // An unreadable policy stays as it is (denied); the entry is gone either way.
                    if home.policy_json().exists()
                        && let Ok(mut p) = load_policy_for_edit(&home)
                    {
                        p.autostart = false;
                        policy::save(&home, &p)?;
                    }
                    Ok(json!({"ok": true, "autostart": false, "entry": r}))
                }
                Some("status") => Ok(json!({"ok": true, "autostart": autostart::enabled(&home), "legacy": autostart::legacy_status(&home)})),
                _ => Err(coded("usage", "autostart enable|disable|status")),
            }
        }
        "access" => access(&home, args).await,
        "prefs" => prefs(&home, args).await,
        "run" => unreachable!("handled in main"),
        other => Err(coded("usage", format!("unknown command {other:?}"))),
    }
}

/// What `version` lists for the desktop's Ecosystem pages.
pub const FEATURES: [&str; 1] = ["prefs"];

/// The preferences of this computer as `prefs status` shows them: pending edits and conflicts
/// of the topics it shares now (a topic turned off while the daemon was stopped has none), and
/// what was applied.
fn prefs_view(home: &Home) -> Value {
    let p = shared_prefs(home);
    json!({"ok": true, "pending": p.pending_count(), "conflicts": p.conflicts(), "applied": p.applied})
}

/// The preferences files as the daemon would take them under the policy in force (in memory).
fn shared_prefs(home: &Home) -> crate::prefs::Prefs {
    let mut p = crate::prefs::Prefs::open(home);
    p.drop_unshared(&crate::policy::effective(home));
    p
}

/// `prefs status` and `prefs resolve --key <key> --use server|local`. A running daemon resolves
/// it (through its inbox; this waits for it, 5 s at most, and answers with the daemon's reason
/// when it could not: `not_applied`, `no_conflict`, or `changed`: settings.json no longer holds
/// the value the conflict listed, so "server" wrote nothing and the conflict now lists the
/// file's value); otherwise it is resolved here, under the daemon's lock, and a `local` choice is
/// published when the daemon next connects.
async fn prefs(home: &Home, args: &Args) -> Result<Value> {
    match args.word(1) {
        Some("status") => Ok(prefs_view(home)),
        Some("resolve") => {
            let key = args.need("--key")?.to_owned();
            let use_ = crate::prefs::Use::parse(args.need("--use")?).ok_or_else(|| coded("usage", "--use takes server or local"))?;
            if !rea_protocol::prefs::is_settings_key(&key) {
                return Err(coded("invalid", format!("{key:?} is not a shared preference of this computer")));
            }
            let has_conflict = |h: &Home| shared_prefs(h).pending(&key).is_some_and(|p| p.conflict.is_some());
            if !has_conflict(home) {
                return Err(coded("no_conflict", format!("{key:?} has no conflict to resolve")));
            }
            let lock = if running(home).is_none() { Lock::acquire(home).ok().flatten() } else { None };
            match lock {
                Some(_lock) => {
                    // Under the daemon's lock: what is no longer shared goes with this save.
                    let mut p = shared_prefs(home);
                    let r = p.resolve(&key, use_);
                    // status.json lists what the files hold now, also when the choice was not
                    // applied (`changed` lists the file's newer value; review S12 round 3).
                    if let Some(mut st) = Status::load(home) {
                        st.pending_prefs = p.pending_count();
                        st.conflicts = p.conflicts();
                        st.save(home)?;
                    }
                    r.map_err(|e| coded(e.code, e.message))?;
                    Audit::new(home).write(&Line::new("prefs_resolved", use_.as_str()).detail(&key));
                    Ok(json!({"ok": true, "key": key, "use": use_.as_str(), "resolved": true, "by": "cli"}))
                }
                None => {
                    let id = daemon::post_prefs_resolve(home, &key, use_)?;
                    let done = json!({"ok": true, "key": key, "use": use_.as_str(), "resolved": true, "by": "daemon"});
                    for _ in 0..50 {
                        tokio::time::sleep(Duration::from_millis(100)).await;
                        // The daemon notes what it did with this request (review S12 round 2): a
                        // choice it could not apply comes back with its reason at once.
                        let outcome = Status::load(home).and_then(|s| s.prefs_resolved.into_iter().find(|o| o.id == id));
                        if let Some(o) = outcome {
                            if o.ok {
                                return Ok(done);
                            }
                            let code = match o.code.as_deref() {
                                Some("no_conflict") => "no_conflict",
                                Some("changed") => "changed",
                                _ => "not_applied",
                            };
                            return Err(coded(code, o.message.unwrap_or_default()));
                        }
                        if !has_conflict(home) {
                            return Ok(done);
                        }
                    }
                    Err(coded("not_done", "the connector has not applied the choice yet; look again in a moment"))
                }
            }
        }
        _ => Err(coded("usage", "prefs status | prefs resolve --key <key> --use server|local")),
    }
}

/// The key store of this home's Hub (paired or pairing).
fn keys_of(home: &Home) -> Option<Keys> {
    if let Ok(Some(d)) = DeviceFile::load(home) {
        return Some(Keys::new(d.key_store, &d.hub_id, home));
    }
    if let Ok(Some(p)) = PairingFile::load(home) {
        return Some(Keys::new(p.key_store, &p.hub_id, home));
    }
    None
}

async fn access(home: &Home, args: &Args) -> Result<Value> {
    let keys = keys_of(home).ok_or_else(|| coded("not_paired", "pair with a Hub first"))?;
    match args.word(1) {
        Some("set") => {
            let client_id = args.need("--client-id")?.to_owned();
            if !args.has("--client-secret-stdin") {
                return Err(coded("usage", "the Access client secret is read from stdin: --client-secret-stdin"));
            }
            let mut client_secret = String::new();
            std::io::stdin().read_line(&mut client_secret)?;
            let client_secret = client_secret.trim().to_owned();
            let token = CfAccess { client_id, client_secret };
            if token.headers().is_none() {
                return Err(coded("invalid", "the Access client id and secret must be printable ASCII, 512 characters or fewer"));
            }
            let secret = zeroize::Zeroizing::new(serde_json::to_vec(&token)?);
            keys.put(Slot::CfAccess, &secret).await.map_err(|e| coded("no_secure_store", format!("{e:#}")))?;
            Audit::new(home).write(&Line::new("access_token_set", "ok"));
            Ok(json!({"ok": true, "stored": true, "key_store": keystore::kind_name(keys.kind), "restart_needed": running(home).is_some()}))
        }
        Some("clear") => {
            keys.delete(Slot::CfAccess).await?;
            Ok(json!({"ok": true, "stored": false}))
        }
        _ => Err(coded("usage", "access set --client-id <id> --client-secret-stdin | access clear")),
    }
}

/// `forget`: stop the daemon (it clears its leases), remove device.json, pairing.json,
/// registry.json and autostart, self-revoke on the Hub (best effort), then delete the keys.
/// It manages its own budget: the files go first, so a slow or locked key store (each Secret
/// Service step may wait 5 s) can only leave keys behind, reported as `keys_deleted: false`;
/// they are useless once the Hub revoked the device, and a later `forget` removes them.
async fn forget(home: &Home) -> Result<Value> {
    let deadline = Instant::now() + Duration::from_millis(limits::CLI_TIMEOUT_MS - 2_500);
    let left = || deadline.saturating_duration_since(Instant::now());
    let device = DeviceFile::load(home).ok().flatten();
    let keys = keys_of(home);
    let stopped = stop_daemon(home, 4).await.unwrap_or(false);
    // Preference revs belong to that Hub: a new pairing starts afresh.
    for f in [home.device_json(), home.pairing_json(), home.registry_json(), home.prefs_applied_json(), home.prefs_pending_json()] {
        paths::remove(&f)?;
    }
    let _ = autostart::disable(home);
    if home.exists() {
        Status::new(State::Local).save(home)?;
    }
    let mut hub_answer = Value::Null;
    if let (Some(d), Some(keys)) = (&device, &keys) {
        let budget = left().saturating_sub(Duration::from_secs(3)).min(Duration::from_secs(5));
        hub_answer = match tokio::time::timeout(budget, pairing::self_revoke(d, keys)).await {
            Ok(Ok(status)) => json!({"revoked": status == 200, "status": status}),
            Ok(Err(e)) => json!({"revoked": false, "error": rea_protocol::sanitize::msg(&format!("{e:#}"))}),
            Err(_) => json!({"revoked": false, "error": "timed out"}),
        };
    }
    let mut keys_deleted = true;
    let mut key_error = Value::Null;
    if let Some(keys) = &keys {
        match tokio::time::timeout(left(), keys.delete_all()).await {
            Ok(Ok(())) => {}
            Ok(Err(e)) => {
                keys_deleted = false;
                key_error = json!(rea_protocol::sanitize::msg(&format!("{e:#}")));
            }
            Err(_) => {
                keys_deleted = false;
                key_error = json!("the key store did not answer in time");
            }
        }
    }
    if keys_deleted {
        paths::remove(&home.device_key())?;
    }
    if home.exists() {
        Audit::new(home).write(&Line::new("forgotten", if keys_deleted { "ok" } else { "keys_kept" }));
    }
    Ok(json!({"ok": true, "daemon_stopped": stopped, "hub": hub_answer, "keys_deleted": keys_deleted, "key_error": key_error}))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn arguments_parse_anywhere_and_refuse_unknown_options() {
        let a = Args::parse(&["--json".into(), "pair".into(), "--hub=https://h".into(), "--code".into(), "K7QP2-M9XRD".into(), "--name".into(), "PC".into()]).unwrap();
        assert_eq!((a.word(0), a.flag("--hub"), a.flag("--code"), a.has("--json")), (Some("pair"), Some("https://h"), Some("K7QP2-M9XRD"), true));
        assert!(Args::parse(&["status".into(), "--evil".into()]).is_err());
        assert!(Args::parse(&["pair".into(), "--hub".into()]).is_err());
        let p = Args::parse(&["policy".into(), "set".into(), "capabilities.control=true".into(), "sync.theme=on".into()]).unwrap();
        assert_eq!(&p.words[2..], &["capabilities.control=true".to_string(), "sync.theme=on".to_string()]);
    }

    #[test]
    fn probe_of_the_paired_hub_uses_its_ca_file() {
        // Open item 13: "Test connection" on the paired Server page passes only --hub.
        let dir = std::env::temp_dir().join(format!("rea-probe-tls-{}", std::process::id()));
        let home = Home::resolve(Some(&dir));
        home.ensure().unwrap();
        assert_eq!(probe_tls(&home, "https://hub.lan:8443", None, false), (None, false), "not paired: as given");
        let device = DeviceFile {
            v: 1,
            hub_url: "https://Hub.LAN:8443/".into(),
            hub_id: rea_protocol::ids::encode_id(rea_protocol::ids::IdKind::Hub, [3; 16]),
            hub_pubkey: rea_protocol::auth::KeyPair::generate().0.public_b64u(),
            hub_name: "Hub".into(),
            device_id: rea_protocol::ids::encode_id(rea_protocol::ids::IdKind::Device, [4; 16]),
            machine_id: rea_protocol::ids::encode_id(rea_protocol::ids::IdKind::Machine, [5; 16]),
            ca_file: Some("/etc/caddy/root.crt".into()),
            key_store: rea_protocol::wire_connector::KeyStore::File,
            paired_at: 1,
            device_name: None,
            key_created_at: None,
            insecure_loopback: false,
        };
        device.save(&home).unwrap();
        assert_eq!(probe_tls(&home, "https://hub.lan:8443", None, false), (Some("/etc/caddy/root.crt".into()), false), "the paired Hub, written another way");
        assert_eq!(probe_tls(&home, "https://hub.lan:8443", Some("/tmp/other.pem"), false), (Some("/tmp/other.pem".into()), false), "an explicit CA file wins");
        assert_eq!(probe_tls(&home, "https://other.lan:8443", None, false), (None, false), "another Hub");
        let _ = std::fs::remove_dir_all(dir);
    }

    /// M09 S2: the commands that use the default home move it first; `--home` naming the 0.8.0
    /// folder (a 0.8.0 autostart entry) is moved and pointed at the new folder; another `--home`,
    /// `HERDR_APP_HOME` and `version` move nothing. The environment is built by hand: the real
    /// HOME and XDG folders are never read.
    #[test]
    fn the_default_home_moves_before_any_command() {
        use optermix_migrate::{Env, Outcome};
        let words = |v: &[&str]| Args::parse(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
        let base = std::env::temp_dir().join(format!("rea-cli-move-{}", paths::random_hex(4)));
        let env = Env { explicit_home: None, config_dir: base.join("config") };
        let seed = || {
            let _ = std::fs::remove_dir_all(&base);
            std::fs::create_dir_all(env.legacy_home().join("connector")).unwrap();
            std::fs::write(env.legacy_home().join("connector/device.json"), "{}").unwrap();
        };
        // No --home: moved; the default home is then the new folder.
        seed();
        // The tag of the old folder while it exists (canonical: on Windows the temp folder can be an
        // 8.3 short name, and once the folder is gone its spelling can no longer be resolved).
        let legacy_tag = optermix_migrate::path_tag(&env.legacy_home());
        let mut a = words(&["status", "--json"]);
        let r = migrate_home(&mut a, &env).unwrap();
        assert!(matches!(r.outcome, Outcome::Moved { .. }), "{:?}", r.outcome);
        assert_eq!((a.flag("--home"), r.home.clone()), (None, env.new_home()));
        assert!(env.new_home().join("connector/device.json").is_file() && !env.legacy_home().exists());
        assert_eq!(optermix_migrate::read_pin(&env.new_home()), Some(legacy_tag));
        // --home spelling out the 0.8.0 folder (an autostart entry of 0.8.0): moved, and pointed at the new one.
        seed();
        let legacy = env.legacy_home().to_string_lossy().into_owned();
        let mut a = words(&["--home", &legacy, "run"]);
        assert!(matches!(migrate_home(&mut a, &env).unwrap().outcome, Outcome::Moved { .. }));
        assert_eq!(a.flag("--home").map(PathBuf::from), Some(env.new_home()));
        // Nothing moves for another home, HERDR_APP_HOME or `version`.
        seed();
        let other = base.join("sandbox").to_string_lossy().into_owned();
        for (mut a, e) in [
            (words(&["--home", &other, "status"]), env.clone()),
            (words(&["--home", &legacy, "status"]), Env { explicit_home: Some(base.join("x")), ..env.clone() }),
            (words(&["version"]), env.clone()),
            (words(&[]), env.clone()),
        ] {
            let before = a.flag("--home").map(str::to_owned);
            assert!(migrate_home(&mut a, &e).is_none());
            assert_eq!(a.flag("--home").map(str::to_owned), before);
        }
        assert!(env.legacy_home().is_dir() && !env.new_home().exists());
        // HERDR_APP_HOME without --home: considered, used as given.
        let mut a = words(&["status"]);
        let e = Env { explicit_home: Some(base.join("x")), ..env.clone() };
        assert_eq!(migrate_home(&mut a, &e).unwrap().outcome, Outcome::Explicit);
        assert!(env.legacy_home().is_dir() && !env.new_home().exists());
        let _ = std::fs::remove_dir_all(&base);
    }

    /// Review S2 finding 3: a read-only command (`status`) whose move stopped a running 0.8.0
    /// connector starts one again for the new home; commands that manage the connector do not.
    /// The "connector" is a thread holding `connector.lock` until a stop request reaches its inbox.
    #[test]
    fn a_status_that_stopped_the_old_connector_restarts_it() {
        use optermix_migrate::{Env, Outcome};
        let words = |v: &[&str]| Args::parse(&v.iter().map(|s| s.to_string()).collect::<Vec<_>>()).unwrap();
        let base = std::env::temp_dir().join(format!("rea-cli-restart-{}", paths::random_hex(4)));
        let env = Env { explicit_home: None, config_dir: base.join("config") };
        let conn = env.legacy_home().join("connector");
        std::fs::create_dir_all(conn.join("inbox")).unwrap();
        std::fs::write(conn.join("device.json"), "{}").unwrap();
        let held = std::fs::OpenOptions::new().read(true).write(true).create(true).truncate(false).open(conn.join("connector.lock")).unwrap();
        held.lock().unwrap();
        let inbox = conn.join("inbox");
        let daemon = std::thread::spawn(move || {
            for _ in 0..200 {
                if std::fs::read_dir(&inbox).unwrap().flatten().any(|e| e.file_name().to_string_lossy().ends_with(".json")) {
                    held.unlock().unwrap();
                    return true;
                }
                std::thread::sleep(Duration::from_millis(25));
            }
            false
        });
        let mut a = words(&["status", "--json"]);
        let r = migrate_home(&mut a, &env).unwrap();
        assert!(daemon.join().unwrap(), "the stop request reached the old inbox");
        assert!(matches!(r.outcome, Outcome::Moved { .. }), "{:?}", r.outcome);
        assert!(r.stopped_connector);
        assert!(restarts_connector(&a, &r), "status restarts the connector it stopped");
        for cmd in ["autostart", "access", "audit", "policy", "help"] {
            assert!(restarts_connector(&words(&[cmd]), &r), "{cmd}");
        }
        for cmd in ["run", "ensure-running", "pair", "enable", "repair", "stop", "disable", "forget"] {
            assert!(!restarts_connector(&words(&[cmd]), &r), "{cmd}");
        }
        // Nothing was stopped: nothing to restart.
        let _ = std::fs::remove_dir_all(&base);
        std::fs::create_dir_all(env.legacy_home().join("connector")).unwrap();
        let mut a = words(&["status"]);
        let r = migrate_home(&mut a, &env).unwrap();
        assert!(matches!(r.outcome, Outcome::Moved { .. }) && !r.stopped_connector && !restarts_connector(&a, &r));
        let _ = std::fs::remove_dir_all(&base);
    }
}
