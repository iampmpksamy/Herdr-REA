//! The desktop app's program registry (defaults/programs.json), built into the gateway so the
//! browser starts exactly what the desktop starts. A client names a registered agent id; the
//! gateway builds the argv. No client-supplied executable or argument list ever runs.

use serde::Serialize;
use serde_json::Value;
use std::sync::LazyLock;

#[derive(Clone, Debug, Serialize)]
pub struct Agent {
    pub id: String,
    pub name: String,
    pub run: Vec<String>,
    /// Flag before the first message (OpenCode `--prompt`, Antigravity `-i`); none: positional.
    pub task_flag: Vec<String>,
}

/// Same order as the desktop's new-menu (src/programs.rs AGENTS_FIRST).
const AGENTS_FIRST: &[&str] = &["claude", "codex", "pi", "opencode", "cursor", "copilot", "amp", "gemini", "grok"];

pub static AGENTS: LazyLock<Vec<Agent>> = LazyLock::new(|| {
    let table: Value = serde_json::from_str(include_str!("../../defaults/programs.json")).expect("programs.json");
    let mut agents: Vec<Agent> = table["programs"]
        .as_object()
        .into_iter()
        .flatten()
        .filter_map(|(id, e)| {
            let run: Vec<String> = e.get("run")?.as_array()?.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect();
            if run.is_empty() {
                return None;
            }
            Some(Agent {
                id: id.clone(),
                name: e.get("name").and_then(Value::as_str).unwrap_or(id).to_owned(),
                task_flag: e.get("task").and_then(Value::as_array).map(|a| a.iter().filter_map(|v| v.as_str().map(str::to_owned)).collect()).unwrap_or_default(),
                run,
            })
        })
        .collect();
    agents.sort_by_key(|a| (AGENTS_FIRST.iter().position(|f| *f == a.id).unwrap_or(AGENTS_FIRST.len()), a.id.clone()));
    agents
});

pub fn agent(id: &str) -> Option<&'static Agent> {
    AGENTS.iter().find(|a| a.id == id)
}

/// The argv for an agent and its optional first message (the desktop's with_task rule).
pub fn argv(agent: &Agent, task: Option<&str>) -> Vec<String> {
    let mut v = agent.run.clone();
    if let Some(t) = task.filter(|t| !t.trim().is_empty()) {
        v.extend(agent.task_flag.iter().cloned());
        v.push(t.to_owned());
    }
    v
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn registry_matches_the_desktop_first_message_rules() {
        let oc = agent("opencode").unwrap();
        assert_eq!(argv(oc, Some("hi")), ["opencode", "--prompt", "hi"]);
        let agy = agent("antigravity").unwrap();
        assert_eq!(argv(agy, Some("hi")), ["agy", "-i", "hi"]);
        assert_eq!(argv(agent("claude").unwrap(), Some("hi")), ["claude", "hi"]);
        assert_eq!(argv(agent("codex").unwrap(), None), ["codex", "--no-daemon"]);
        assert_eq!(AGENTS[0].id, "claude");
        assert!(agent("vim").is_none(), "only entries with a run command are startable");
    }
}
