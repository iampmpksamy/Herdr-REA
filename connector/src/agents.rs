//! The agent registry (the app's embedded `defaults/programs.json` `programs`, each with its `run`
//! argv and optional `task` flags) and a minimal installed-check: a lookup of `run[0]` on this
//! process's PATH, cached for 60 s.
//!
//! The contract's `agents.detect` uses the user's login shell (`$SHELL -l -i -c 'command -v X'`,
//! 5 s) so programs installed through shell rc files are found too; that refinement belongs to
//! S11. This module never runs anything: it only reads directory entries.

use rea_protocol::limits;
use rea_protocol::wire_connector::is_agent_id;
use serde_json::Value;
use std::collections::BTreeMap;
use std::path::Path;
use std::sync::Mutex;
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
    let t = task.trim();
    let one_word = !t.is_empty() && t.chars().all(|c| c.is_alphanumeric() || matches!(c, '-' | '_' | '.' | ':' | '/' | '@'));
    if agent.task.is_empty() && one_word {
        return Err("a one-word task could run one of the agent's own commands; describe the task in a few words");
    }
    Ok(())
}

fn on_path(program: &str) -> bool {
    let path = std::env::var_os("PATH").unwrap_or_default();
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

static CACHE: Mutex<Option<(Instant, Detected)>> = Mutex::new(None);

/// Registry id → installed (cached 60 s).
pub fn detect() -> BTreeMap<String, Option<bool>> {
    let mut c = CACHE.lock().unwrap_or_else(|e| e.into_inner());
    if let Some((at, v)) = c.as_ref()
        && at.elapsed() < Duration::from_millis(limits::AGENTS_DETECT_CACHE_MS)
    {
        return v.clone();
    }
    let v: BTreeMap<String, Option<bool>> = registry().into_iter().take(limits::HELLO_LIST_MAX).map(|(id, a)| (id, Some(on_path(&a.run[0])))).collect();
    *c = Some((Instant::now(), v.clone()));
    v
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
