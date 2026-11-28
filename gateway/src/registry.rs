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

// ---- The desktop's agent shell wrappers (src/remote_shell.rs), verbatim. The core runs an argv
// with its own PATH, which a service lacks (~/.local/bin, nvm, ...); like the desktop, agents
// start inside that machine's own login+interactive shell, which stays when the agent exits.

const CHECK_POSIX: &str = "for c; do unalias -- \"$c\" 2>/dev/null; command -v \"$c\" >/dev/null 2>&1 && printf 'herdr-has:%s\\n' \"$c\"; done; printf '\\nherdr-check-complete\\n'";
const CHECK_FISH: &str = "for c in $argv[2..]; command -v $c >/dev/null 2>&1; and printf 'herdr-has:%s\\n' $c; end; printf '\\nherdr-check-complete\\n'";

/// Which of `commands` that machine's shell finds (lines `herdr-has:<cmd>`).
pub fn check(commands: Vec<String>) -> Vec<String> {
    in_shell(CHECK_POSIX, CHECK_FISH, CHECK_POSIX, commands)
}

/// An agent argv run in that machine's shell, which stays afterwards.
pub fn launch(command: Vec<String>) -> Vec<String> {
    in_shell("\"$@\"; exec \"$0\" -li", "command $argv[2..]; exec $argv[1] -li", "\"$@\"; exec \"${SHELL:-sh}\" -i", command)
}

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
    let mut argv = vec!["sh".into(), "-c".into(), script, "sh".into()];
    argv.extend(args);
    argv
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn shell_wrappers_are_the_desktops() {
        // Drift check against the desktop source the gateway must behave like.
        let desktop = include_str!("../../src/remote_shell.rs");
        for piece in [CHECK_POSIX, CHECK_FISH, "\"$@\"; exec \"$0\" -li", "command $argv[2..]; exec $argv[1] -li", "exec \"$shell\" -lic '{}' \"$shell\" \"$@\" ;;"] {
            let escaped = piece.replace('\\', "\\\\").replace('"', "\\\"");
            assert!(desktop.contains(piece) || desktop.contains(&escaped), "drifted from src/remote_shell.rs: {piece}");
        }
    }

    #[cfg(unix)]
    #[test]
    fn launch_finds_an_agent_on_the_shell_path_and_keeps_literal_arguments() {
        let home = std::env::temp_dir().join(format!("rea-gw-shell-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(home.join("bin")).unwrap();
        std::fs::write(home.join(".bashrc"), format!("export PATH=\"{}:$PATH\"\n", home.join("bin").display())).unwrap();
        // As on Ubuntu: a login bash reads ~/.profile, which sources ~/.bashrc.
        std::fs::write(home.join(".profile"), ". \"$HOME/.bashrc\"\n").unwrap();
        let agent = home.join("bin/fake-agent");
        std::fs::write(&agent, "#!/bin/sh\nprintf 'ARGS[%s]\\n' \"$@\"\n").unwrap();
        use std::os::unix::fs::PermissionsExt;
        std::fs::set_permissions(&agent, std::fs::Permissions::from_mode(0o755)).unwrap();
        let run = |argv: Vec<String>| std::process::Command::new(&argv[0]).args(&argv[1..]).env("HOME", &home).env("SHELL", "/bin/bash")
            .env("PATH", "/usr/bin:/bin").stdin(std::process::Stdio::null()).output().unwrap();
        let found = String::from_utf8_lossy(&run(check(vec!["fake-agent".into(), "nope-xyz".into()])).stdout).into_owned();
        assert!(found.contains("herdr-has:fake-agent") && !found.contains("nope-xyz"), "{found}");
        // The shell that stays afterwards gets EOF from /dev/null and exits; the agent ran first.
        let out = String::from_utf8_lossy(&run(launch(vec!["fake-agent".into(), "a; rm -rf x".into(), "$(id)".into()])).stdout).into_owned();
        assert!(out.contains("ARGS[a; rm -rf x]") && out.contains("ARGS[$(id)]"), "{out}");
        let _ = std::fs::remove_dir_all(home);
    }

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
