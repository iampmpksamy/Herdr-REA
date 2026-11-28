//! The agent registry (the app's embedded `defaults/programs.json` `programs`, each with its `run`
//! argv and optional `task` flags), the installed check and the launch of a registry agent
//! (contract connector_protocol `agents.detect` and `terminal.start`; M08 slice S11).
//!
//! One shell answers "installed" and runs the agent, as on the desktop and the Hub (review S11):
//!
//! - [`detect_login`] is the `agents.detect` op (only while the policy allows `start`; otherwise
//!   that op answers [`detect`], which runs nothing: S14 review round 4, a client with Files must
//!   not be able to run the person's startup files on demand) and, through [`installed`], the
//!   `terminal.start` gate (TM-25). It asks the user's login and interactive shell with the desktop's own check
//!   script (src/remote_shell.rs `check`, the same one the Hub runs for its own machines; a test
//!   keeps the three equal): `sh -c` picks the shell by its name (fish, or one of
//!   sh/bash/zsh/dash/ksh, else plain `sh -c`), the registry's command names are positional
//!   arguments (never script text), stdin is closed, and only exact `herdr-has:<name>` lines of a
//!   script that finished count. When the shell answered, an agent is installed exactly when that
//!   shell found it. A shell that cannot be asked (a timeout after 5 s, a failure, Windows) falls
//!   back to this process's PATH: `true` when found there, `null` (unknown) otherwise, never
//!   `false`. The shell runs in its own session (no controlling terminal: a connector started
//!   from a terminal would otherwise see the interactive shell stop on SIGTTIN, review S11
//!   round 2); on a timeout its whole process group is ended.
//! - Answers are cached 60 s, a fallback [`FALLBACK_CACHE_MS`] (so a shell that was slow once is
//!   asked again soon, but not by every op). Concurrent callers share one shell run (one at a
//!   time; the others wait for its answer).
//! - [`launch`] wraps a start's argv in that same shell (src/remote_shell.rs `launch`, the Hub's
//!   `registry::launch`): the core runs `sh -c <script> sh <argv...>`, which runs the agent in
//!   `$SHELL -lic` and stays as that shell when the agent exits. So an agent found only through
//!   shell rc files (nvm, `~/.local/bin` added in `.bashrc`) passes the gate and starts, and one
//!   the shell does not find is refused, whenever it is asked.
//! - [`detect`] is the hello's list (informational: the Hub gates nothing on it). It never runs
//!   anything: the cached answer while fresh, else the PATH lookup (`null` for what is not on PATH).
//! - Windows: no login shell; the check is the PATH/PATHEXT lookup and a start runs the registry
//!   argv as it is.

use rea_protocol::limits;
use rea_protocol::wire_connector::is_agent_id;
use serde_json::Value;
use std::collections::{BTreeMap, BTreeSet};
use std::ffi::{OsStr, OsString};
use std::path::Path;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};

const PROGRAMS: &str = include_str!("../../defaults/programs.json");

/// One registry agent.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Agent {
    pub id: String,
    pub run: Vec<String>,
    /// Flags placed before the task (opencode: `--prompt`); the task is one argv element after.
    pub task: Vec<String>,
}

/// The registry (ids that are not registry ids and entries without a usable `run` are left out).
pub fn registry() -> BTreeMap<String, Agent> {
    let v: Value = serde_json::from_str(PROGRAMS).unwrap_or(Value::Null);
    let strings = |x: Option<&Value>| -> Option<Vec<String>> { x?.as_array()?.iter().map(|s| s.as_str().map(str::to_owned)).collect() };
    let mut out = BTreeMap::new();
    for (id, p) in v.get("programs").and_then(Value::as_object).into_iter().flatten() {
        let Some(run) = strings(p.get("run")).filter(|r| !r.is_empty() && r.iter().all(|a| !a.is_empty() && !a.contains('\0'))) else { continue };
        if !is_agent_id(id) || run[0].contains(['/', '\\']) {
            continue;
        }
        let task = strings(p.get("task")).unwrap_or_default();
        out.insert(id.clone(), Agent { id: id.clone(), run, task });
    }
    out
}

/// The argv a start of `agent` with an optional task runs (the task is one element, last).
pub fn argv(agent: &Agent, task: Option<&str>) -> Vec<String> {
    let mut a = agent.run.clone();
    if let Some(t) = task {
        a.extend(agent.task.iter().cloned());
        a.push(t.to_owned());
    }
    a
}

/// TM-25: a task becomes one argv element after the registry `run` argv. For an agent whose CLI
/// takes it through a flag (`task` in programs.json: opencode `--prompt`, agy `-i`) that is
/// always a prompt. Otherwise it is a bare positional, and a single word could name one of the
/// CLI's own commands instead (`claude update`, `claude mcp`, `codex login`, `gemini mcp`,
/// `goose session`), bypassing the agent's permission prompts: such a task is refused.
pub fn check_task(agent: &Agent, task: &str) -> Result<(), &'static str> {
    if agent.task.is_empty() && rea_protocol::wire_connector::task_is_one_word(task) {
        return Err("a one-word task could run one of the agent's own commands; describe the task in a few words");
    }
    Ok(())
}

/// `program` is an executable in a folder of `path` (None: this process's PATH).
fn on_path(program: &str, path: Option<&OsStr>) -> bool {
    let path = path.map(OsStr::to_os_string).or_else(|| std::env::var_os("PATH")).unwrap_or_default();
    std::env::split_paths(&path).any(|d| is_executable(&d.join(program)) || (cfg!(windows) && ["exe", "cmd", "bat"].iter().any(|e| d.join(format!("{program}.{e}")).is_file())))
}

#[cfg(unix)]
fn is_executable(p: &Path) -> bool {
    use std::os::unix::fs::PermissionsExt;
    std::fs::metadata(p).is_ok_and(|m| m.is_file() && m.permissions().mode() & 0o111 != 0)
}

#[cfg(not(unix))]
fn is_executable(p: &Path) -> bool {
    p.is_file()
}

/// Registry id → installed (None: unknown).
pub type Detected = BTreeMap<String, Option<bool>>;

/// How long the PATH fallback of a check the shell did not answer is kept (an answer: 60 s).
pub const FALLBACK_CACHE_MS: u64 = 15_000;

struct Cached {
    at: Instant,
    ttl: Duration,
    v: Detected,
}

/// The last check, with how long it holds.
static CACHE: Mutex<Option<Cached>> = Mutex::new(None);
/// One shell run at a time: held across the run, so concurrent callers wait for it and then
/// read its answer from [`CACHE`] (review S11: each one ran the person's shell files otherwise).
static FLIGHT: LazyLock<tokio::sync::Mutex<()>> = LazyLock::new(|| tokio::sync::Mutex::new(()));
/// The environment the check runs with when a test set one ([`set_test_env`]).
static TEST_ENV: Mutex<Option<Vec<(String, OsString)>>> = Mutex::new(None);

fn cached() -> Option<Detected> {
    let c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    c.as_ref().filter(|c| c.at.elapsed() < c.ttl).map(|c| c.v.clone())
}

/// Tests only: the check runs with these variables (a throwaway HOME, SHELL and PATH) over this
/// process's environment, so a test never runs the person's shell files. Forgets the cache.
#[doc(hidden)]
pub fn set_test_env(env: Vec<(String, OsString)>) {
    *TEST_ENV.lock().unwrap_or_else(|e| e.into_inner()) = Some(env);
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = None;
}

fn check_env() -> Vec<(String, OsString)> {
    TEST_ENV.lock().unwrap_or_else(|e| e.into_inner()).clone().unwrap_or_default()
}

fn env_path(env: &[(String, OsString)]) -> Option<OsString> {
    env.iter().find(|(k, _)| k == "PATH").map(|(_, v)| v.clone())
}

/// The hello's list (informational; see the module doc): the cached check while it holds, else
/// the PATH lookup, `null` for a program not on PATH (the shell was not asked). Runs nothing.
pub fn detect() -> Detected {
    if let Some(v) = cached() {
        return v;
    }
    let path = env_path(&check_env());
    registry().into_iter().take(limits::HELLO_LIST_MAX).map(|(id, a)| (id, on_path(&a.run[0], path.as_deref()).then_some(true))).collect()
}

/// `agents.detect` and the `terminal.start` gate: registry id → installed, asked of the user's
/// login shell (see the module doc).
pub async fn detect_login() -> Detected {
    let _one = FLIGHT.lock().await;
    if let Some(v) = cached() {
        return v;
    }
    let (v, asked) = detect_with(&check_env()).await;
    let ttl = if asked { limits::AGENTS_DETECT_CACHE_MS } else { FALLBACK_CACHE_MS };
    *CACHE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Cached { at: Instant::now(), ttl: Duration::from_millis(ttl), v: v.clone() });
    v
}

/// The `terminal.start` gate (TM-25): the registry agent `id` is installed by the same check
/// `agents.detect` answers with, in the shell [`launch`] starts it in.
pub async fn installed(id: &str) -> bool {
    detect_login().await.get(id).copied().flatten() == Some(true)
}

// ---- The desktop's shell wrappers (src/remote_shell.rs), verbatim. ----------------------------

#[cfg_attr(not(unix), allow(dead_code))]
const CHECK_POSIX: &str = "for c; do unalias -- \"$c\" 2>/dev/null; command -v \"$c\" >/dev/null 2>&1 && printf 'herdr-has:%s\\n' \"$c\"; done; printf '\\nherdr-check-complete\\n'";
#[cfg_attr(not(unix), allow(dead_code))]
const CHECK_FISH: &str = "for c in $argv[2..]; command -v $c >/dev/null 2>&1; and printf 'herdr-has:%s\\n' $c; end; printf '\\nherdr-check-complete\\n'";
#[cfg_attr(not(unix), allow(dead_code))]
const LAUNCH_POSIX: &str = "\"$@\"; exec \"$0\" -li";
#[cfg_attr(not(unix), allow(dead_code))]
const LAUNCH_FISH: &str = "command $argv[2..]; exec $argv[1] -li";
#[cfg_attr(not(unix), allow(dead_code))]
const LAUNCH_FALLBACK: &str = "\"$@\"; exec \"${SHELL:-sh}\" -i";

/// `sh -c <script> sh <args...>`: the script runs `posix`/`fish` in `$SHELL -lic` (`fallback` in
/// plain `sh -c` for another shell); the arguments are never script text (the desktop's
/// `in_shell`).
#[cfg_attr(not(unix), allow(dead_code))]
fn in_shell(posix: &str, fish: &str, fallback: &str, args: Vec<String>) -> Vec<String> {
    let quote = |s: &str| s.replace('\'', "'\\''");
    let script = format!(
        r#"shell=${{SHELL:-/bin/sh}}
case "${{shell##*/}}" in
  fish) exec "$shell" -lic '{}' "$shell" "$@" ;;
  sh|bash|zsh|dash|ksh) exec "$shell" -lic '{}' "$shell" "$@" ;;
  *) exec sh -c '{}' sh "$@" ;;
esac"#,
        quote(fish),
        quote(posix),
        quote(fallback),
    );
    let mut argv = vec!["sh".to_owned(), "-c".to_owned(), script, "sh".to_owned()];
    argv.extend(args);
    argv
}

/// The check of `commands` in that shell.
#[cfg_attr(not(unix), allow(dead_code))]
fn check_argv(commands: &[String]) -> Vec<String> {
    in_shell(CHECK_POSIX, CHECK_FISH, CHECK_POSIX, commands.to_vec())
}

/// The argv a start of a registry agent runs: on Unix inside the user's login and interactive
/// shell, which stays when the agent exits (the desktop's and the Hub's `launch`; see the module
/// doc); on Windows the registry argv as it is.
#[cfg(unix)]
pub fn launch(command: Vec<String>) -> Vec<String> {
    in_shell(LAUNCH_POSIX, LAUNCH_FISH, LAUNCH_FALLBACK, command)
}

#[cfg(not(unix))]
pub fn launch(command: Vec<String>) -> Vec<String> {
    command
}

/// What the check printed: the command names it found, if the script finished.
#[cfg_attr(not(unix), allow(dead_code))]
fn parse_found(stdout: &str, asked: &[String]) -> Option<BTreeSet<String>> {
    let complete = stdout.lines().any(|l| l.trim() == "herdr-check-complete");
    complete.then(|| stdout.lines().filter_map(|l| l.trim().strip_prefix("herdr-has:")).filter(|c| asked.iter().any(|a| a == c)).map(str::to_owned).collect())
}

/// Runs `cmd` in a new session (no controlling terminal; its process group id is its pid).
///
/// Review S11 round 2: an interactive shell (`-i`) whose stderr is not a terminal opens
/// `/dev/tty`. In a mere new process group of a connector that has a controlling terminal (a
/// foreground `herdr-rea-connector run` from a terminal) that group is not the terminal's
/// foreground group and is not orphaned, so the shell sends itself SIGTTIN and stops until the
/// check times out. In its own session there is no terminal to open. As daemon.rs
/// `spawn_detached` and the desktop's src/remote_shell.rs test helper do.
#[cfg(unix)]
#[allow(unsafe_code)]
fn own_session(cmd: &mut tokio::process::Command) {
    // SAFETY: setsid is async-signal-safe and touches no memory of the parent.
    unsafe {
        cmd.pre_exec(|| if libc::setsid() == -1 { Err(std::io::Error::last_os_error()) } else { Ok(()) });
    }
}

/// Runs the check (unix): the names found, or None (timeout, failure). `env` overrides this
/// process's environment for the shell (tests).
#[cfg(unix)]
async fn ask_shell(commands: &[String], env: &[(String, OsString)]) -> Option<BTreeSet<String>> {
    let argv = check_argv(commands);
    let mut cmd = tokio::process::Command::new(&argv[0]);
    cmd.args(&argv[1..]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).kill_on_drop(true);
    own_session(&mut cmd);
    for (k, v) in env {
        cmd.env(k, v);
    }
    let child = cmd.spawn().ok()?;
    let pgid = child.id();
    match tokio::time::timeout(Duration::from_millis(limits::AGENTS_DETECT_TIMEOUT_MS), child.wait_with_output()).await {
        Ok(Ok(out)) => parse_found(&String::from_utf8_lossy(&out.stdout), commands),
        Ok(Err(_)) => None,
        Err(_) => {
            // The shell (and anything its rc files started) is its own session and process group
            // (pgid = its pid): end it all.
            if let Some(g) = pgid {
                let _ = std::process::Command::new("kill").args(["-KILL", "--", &format!("-{g}")]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::null()).stderr(std::process::Stdio::null()).status();
            }
            None
        }
    }
}

#[cfg(not(unix))]
async fn ask_shell(_commands: &[String], _env: &[(String, OsString)]) -> Option<BTreeSet<String>> {
    None
}

/// One check, uncached; true when the shell answered. An answer is the shell's alone (the one
/// [`launch`] runs the agent in: a program only this process's PATH holds would not start
/// there); without one, the PATH of `env` (else this process's) says `true` or unknown.
async fn detect_with(env: &[(String, OsString)]) -> (Detected, bool) {
    let reg: Vec<Agent> = registry().into_values().take(limits::HELLO_LIST_MAX).collect();
    let mut asked: Vec<String> = reg.iter().map(|a| a.run[0].clone()).collect();
    asked.sort();
    asked.dedup();
    let found = ask_shell(&asked, env).await;
    let path = env_path(env);
    let v = reg
        .iter()
        .map(|a| {
            let installed = match &found {
                Some(f) => Some(f.contains(&a.run[0])),
                None => on_path(&a.run[0], path.as_deref()).then_some(true),
            };
            (a.id.clone(), installed)
        })
        .collect();
    (v, found.is_some())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_registry_comes_from_programs_json() {
        let r = registry();
        assert_eq!(r["claude"].run, vec!["claude"]);
        assert_eq!(argv(&r["opencode"], Some("fix it")), vec!["opencode", "--prompt", "fix it"]);
        assert_eq!(argv(&r["codex"], Some("x y")), vec!["codex", "--no-daemon", "x y"]);
        assert_eq!(argv(&r["claude"], None), vec!["claude"]);
        assert!(r.keys().all(|k| is_agent_id(k)));
        assert!(detect().len() <= limits::HELLO_LIST_MAX);
    }

    /// S11: the check and the launch are the desktop's own scripts (src/remote_shell.rs) and the
    /// Hub's (gateway/src/registry.rs); only `herdr-has:` lines of a finished script count, for
    /// names that were asked.
    #[test]
    fn the_login_shell_check_is_the_desktops_and_is_read_strictly() {
        let desktop = include_str!("../../src/remote_shell.rs");
        let hub = include_str!("../../gateway/src/registry.rs");
        for piece in [CHECK_POSIX, CHECK_FISH, LAUNCH_POSIX, LAUNCH_FISH, LAUNCH_FALLBACK, "exec \"$shell\" -lic '{}' \"$shell\" \"$@\" ;;", "*) exec sh -c '{}' sh \"$@\" ;;"] {
            let escaped = piece.replace('\\', "\\\\").replace('"', "\\\"");
            assert!(desktop.contains(piece) || desktop.contains(&escaped), "drifted from src/remote_shell.rs: {piece}");
            assert!(hub.contains(piece) || hub.contains(&escaped), "drifted from the Hub's check: {piece}");
        }
        let asked = vec!["claude".to_owned(), "codex".to_owned()];
        assert_eq!(parse_found("Welcome!\nherdr-has:claude\nherdr-has:claude-extra\nherdr-has:rm\n\nherdr-check-complete\n", &asked), Some(BTreeSet::from(["claude".to_owned()])));
        assert_eq!(parse_found("herdr-has:claude\n", &asked), None, "cut short: unknown");
        let argv = check_argv(&asked);
        assert_eq!(&argv[..2], ["sh", "-c"]);
        assert_eq!(&argv[3..], ["sh", "claude", "codex"], "names are arguments");
        assert!(!argv[2].contains("claude"));
        if cfg!(unix) {
            let argv = launch(vec!["claude".into(), "fix it; rm -rf ~".into()]);
            assert_eq!((&argv[..2], &argv[3..]), (&["sh".to_owned(), "-c".to_owned()][..], &["sh".to_owned(), "claude".to_owned(), "fix it; rm -rf ~".to_owned()][..]), "the agent and its task are arguments");
            assert!(argv[2].contains(LAUNCH_POSIX) && !argv[2].contains("claude"));
        }
    }

    /// A throwaway HOME whose `.bashrc` (sourced by `.profile`, as on Ubuntu) sets PATH to its
    /// `bin/` alone (the host's /etc/profile.d may add folders that hold real agents, such as
    /// /snap/bin), with a fake `claude` there that prints its arguments; and the environment to
    /// run its shell with (never the person's shell files).
    #[cfg(unix)]
    fn throwaway_home(tag: &str) -> (std::path::PathBuf, Vec<(String, OsString)>) {
        let home = std::env::temp_dir().join(format!("rea-conn-{tag}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("bin")).unwrap();
        // Each shell that reads it leaves one line in $HOME/runs (the single-flight check counts them).
        std::fs::write(home.join(".bashrc"), format!("export PATH=\"{}\"\necho run >> \"$HOME/runs\"\n", home.join("bin").display())).unwrap();
        std::fs::write(home.join(".profile"), ". \"$HOME/.bashrc\"\n").unwrap();
        let fake = home.join("bin/claude");
        std::fs::write(&fake, "#!/bin/sh\nprintf 'ARGS[%s]\\n' \"$@\"\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&fake, std::fs::Permissions::from_mode(0o755)).unwrap();
        let env = vec![("HOME".into(), home.clone().into_os_string()), ("SHELL".into(), "/bin/bash".into()), ("PATH".into(), "/usr/bin:/bin".into()), ("ENV".into(), OsString::new())];
        (home, env)
    }

    /// Runs `argv` (a launch: the agent, then the login shell that stays, which reads EOF from
    /// /dev/null and exits) in its own session, as the core would in its own terminal; its stdout.
    /// Never touches the test runner's terminal, and gives up after 20 s.
    #[cfg(unix)]
    async fn run_alone(argv: &[String], env: &[(String, OsString)]) -> String {
        let mut cmd = tokio::process::Command::new(&argv[0]);
        cmd.args(&argv[1..]).stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::null()).kill_on_drop(true);
        own_session(&mut cmd);
        for (k, v) in env {
            cmd.env(k, v);
        }
        let child = cmd.spawn().unwrap();
        let pid = child.id().unwrap();
        match tokio::time::timeout(Duration::from_secs(20), child.wait_with_output()).await {
            Ok(out) => String::from_utf8_lossy(&out.unwrap().stdout).into_owned(),
            Err(_) => {
                let _ = std::process::Command::new("kill").args(["-KILL", "--", &format!("-{pid}")]).status();
                panic!("the launch did not end within 20 s");
            }
        }
    }

    /// Review S11 round 2: a connector that has a controlling terminal (`herdr-rea-connector run`
    /// started in a terminal) still gets the login shell's answer at once. Before the fix the
    /// check's interactive shell, in a background process group of the connector's session,
    /// opened /dev/tty, stopped on SIGTTIN, and every check ran into the 5 s timeout and the PATH
    /// fallback: the gate refused agents found only through rc files.
    ///
    /// The test runs itself again in a child that is a session leader with a new pseudo-terminal
    /// as its controlling terminal; that child asks the shell, opens the gate and runs a launch.
    #[cfg(target_os = "linux")]
    #[test]
    #[allow(unsafe_code)]
    fn the_login_shell_check_answers_under_a_controlling_terminal() {
        const CHILD: &str = "REA_CONN_TTY_CHILD";
        const NAME: &str = "agents::tests::the_login_shell_check_answers_under_a_controlling_terminal";
        if std::env::var_os(CHILD).is_some() {
            // The child: a controlling terminal, as a connector started from one has.
            assert!(std::fs::OpenOptions::new().read(true).write(true).open("/dev/tty").is_ok(), "the child has no controlling terminal");
            let rt = tokio::runtime::Builder::new_multi_thread().worker_threads(2).enable_all().build().unwrap();
            rt.block_on(async {
                let (home, env) = throwaway_home("tty");
                let asked = vec!["claude".to_owned(), "codex-not-here-xyz".to_owned()];
                let t0 = Instant::now();
                assert_eq!(ask_shell(&asked, &env).await, Some(BTreeSet::from(["claude".to_owned()])), "the shell answered");
                assert!(t0.elapsed() < Duration::from_millis(limits::AGENTS_DETECT_TIMEOUT_MS - 1_000), "answered at once, not at the timeout: {:?}", t0.elapsed());
                set_test_env(env.clone());
                assert_eq!((installed("claude").await, installed("codex").await), (true, false), "the gate opens for an rc-file-only agent");
                let out = run_alone(&launch(argv(&registry()["claude"], Some("fix it"))), &env).await;
                assert!(out.contains("ARGS[fix it]"), "{out}");
                let _ = std::fs::remove_dir_all(home);
            });
            return;
        }
        // The parent: a new pseudo-terminal; the child becomes a session leader with it.
        // SAFETY: plain libc calls on a fd this test owns; the pre_exec closure only calls
        // async-signal-safe functions (setsid, open, ioctl) on a path prepared before the fork.
        let master = unsafe { libc::posix_openpt(libc::O_RDWR | libc::O_NOCTTY | libc::O_CLOEXEC) };
        assert!(master >= 0, "posix_openpt: {}", std::io::Error::last_os_error());
        let mut name = [0 as libc::c_char; 128];
        unsafe {
            assert_eq!(libc::grantpt(master), 0);
            assert_eq!(libc::unlockpt(master), 0);
            assert_eq!(libc::ptsname_r(master, name.as_mut_ptr(), name.len()), 0);
        }
        let slave = unsafe { std::ffi::CStr::from_ptr(name.as_ptr()) }.to_owned();
        let mut cmd = std::process::Command::new(std::env::current_exe().unwrap());
        cmd.args(["--exact", NAME, "--nocapture", "--test-threads=1"]).env(CHILD, "1").stdin(std::process::Stdio::null()).stdout(std::process::Stdio::piped()).stderr(std::process::Stdio::piped());
        use std::os::unix::process::CommandExt;
        unsafe {
            cmd.pre_exec(move || {
                if libc::setsid() == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                let fd = libc::open(slave.as_ptr(), libc::O_RDWR);
                if fd < 0 || libc::ioctl(fd, libc::TIOCSCTTY as _, 0) == -1 {
                    return Err(std::io::Error::last_os_error());
                }
                Ok(())
            });
        }
        let child = cmd.spawn().unwrap();
        let pid = child.id();
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            let _ = tx.send(child.wait_with_output());
        });
        let out = rx.recv_timeout(Duration::from_secs(90));
        if out.is_err() {
            let _ = std::process::Command::new("kill").args(["-KILL", "--", &format!("-{pid}")]).status();
        }
        unsafe {
            libc::close(master);
        }
        let out = out.expect("the child did not finish within 90 s").unwrap();
        let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
        assert!(out.status.success(), "the check under a controlling terminal failed:\n{text}");
        assert!(text.contains("1 passed"), "the child ran the test:\n{text}");
    }

    /// The login shell is asked for real, with a throwaway HOME (never the person's rc files):
    /// a command its `.bashrc` puts on PATH is found, one it does not is not, and every registry
    /// id gets an answer.
    #[cfg(unix)]
    #[tokio::test]
    async fn detect_login_asks_the_login_shell() {
        let (home, env) = throwaway_home("detect");
        let asked = vec!["claude".to_owned(), "codex-not-here-xyz".to_owned()];
        let found = ask_shell(&asked, &env).await;
        assert_eq!(found, Some(BTreeSet::from(["claude".to_owned()])));
        let (v, asked_ok) = detect_with(&env).await;
        assert!(asked_ok);
        assert_eq!(v.len(), registry().len().min(limits::HELLO_LIST_MAX));
        assert_eq!(v["claude"], Some(true));
        assert_eq!(v["codex"], Some(false), "the shell answered: not found there is false");
        assert!(v.keys().all(|k| is_agent_id(k)));
        let _ = std::fs::remove_dir_all(home);
    }

    /// Review S11 (TM-25): the start gate and the launch use the same shell. An agent found only
    /// through the shell's rc files passes the gate, and the launch argv runs it there (with its
    /// task as one literal argument); one the shell does not find is refused. The gate answers the
    /// same before and after an `agents.detect`, and concurrent checks share one shell run.
    #[cfg(unix)]
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn the_gate_and_the_launch_use_the_same_login_shell() {
        let (home, env) = throwaway_home("gate");
        set_test_env(env.clone());
        // Not on this process's (test) PATH: the hello's list, which runs nothing, says unknown.
        assert_eq!(detect()["claude"], None);
        let before = (installed("claude").await, installed("codex").await);
        assert_eq!(before, (true, false));
        let shown = detect_login().await;
        assert_eq!((shown["claude"], shown["codex"]), (Some(true), Some(false)), "agents.detect shows what the gate decides");
        assert_eq!((installed("claude").await, installed("codex").await), before, "the same after agents.detect");
        assert_eq!(detect()["claude"], Some(true), "the hello reads the cached check");
        // Concurrent callers after the cache is gone: one shell run (its .bashrc read once), one
        // answer for all (review S11 round 2: without the single flight each one ran the shell).
        set_test_env(env.clone());
        let _ = std::fs::remove_file(home.join("runs"));
        let runs: Vec<Detected> = futures_util::future::join_all((0..8).map(|_| detect_login())).await;
        assert!(runs.windows(2).all(|w| w[0] == w[1]));
        assert_eq!(runs[0]["claude"], Some(true));
        assert_eq!(std::fs::read_to_string(home.join("runs")).unwrap_or_default().lines().count(), 1, "8 concurrent checks, one shell run");
        // The launch runs the agent in that shell: found through .bashrc, task literal.
        let out = run_alone(&launch(argv(&registry()["claude"], Some("a; rm -rf x $(id)"))), &env).await;
        assert!(out.contains("ARGS[a; rm -rf x $(id)]"), "{out}");
        // A shell that does not answer (SHELL names one that is not there, and no `sh` on PATH):
        // the PATH fallback, unknown and never false, kept FALLBACK_CACHE_MS so the next ops do
        // not each spawn a shell (they read it even once a working shell would answer).
        set_test_env(vec![("HOME".into(), home.clone().into_os_string()), ("SHELL".into(), "/nonexistent/bash".into()), ("PATH".into(), "/nonexistent-rea".into())]);
        let v = detect_login().await;
        assert!(v.values().all(Option::is_none), "unknown, never false: {v:?}");
        assert!(!installed("claude").await, "unknown is not installed: refused");
        *TEST_ENV.lock().unwrap() = Some(env);
        assert!(detect_login().await.values().all(Option::is_none), "the fallback is cached");
        assert_eq!(CACHE.lock().unwrap().as_ref().map(|c| c.ttl), Some(Duration::from_millis(FALLBACK_CACHE_MS)));
        *CACHE.lock().unwrap() = None;
        assert_eq!(detect_login().await["claude"], Some(true), "asked again once it is gone");
        let _ = std::fs::remove_dir_all(home);
    }

    #[test]
    fn a_one_word_task_cannot_name_a_subcommand() {
        let r = registry();
        for (agent, word) in [("claude", "update"), ("claude", "mcp"), ("claude", " doctor\n"), ("codex", "login"), ("gemini", "mcp"), ("goose", "session"), ("amp", "logout"), ("claude", "install@latest")] {
            assert!(check_task(&r[agent], word).is_err(), "{agent} {word:?}");
        }
        assert!(check_task(&r["claude"], "update the README").is_ok());
        assert!(check_task(&r["claude"], "fix the failing test in src/lib.rs").is_ok());
        // Behind a prompt flag a single word is a prompt.
        assert!(check_task(&r["opencode"], "update").is_ok());
    }
}
