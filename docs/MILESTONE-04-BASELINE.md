# Milestone 04 baseline

State before M04 work started (2026-11-24), on branch `feature/m04-coding-agents` from `main` =
`5492c47` (v0.3.0, released).

## What the inherited app and herdr-core 0.1.22 already do

| Area | Where | Behaviour |
|---|---|---|
| Status source | herdr-core, `src/window.rs` `terminals_listed` | Status is the agent's own OSC 7501 report (`working`, `idle`, `done`, `blocked`, `error`, plus `app`). Nothing is guessed from screen text. |
| Attention and unread | `src/model.rs` `set_word`, `status`, `alert_for`; `src/mirror.rs` | Blocked or error alerts always; a finished turn is `done` (unread) until seen; seen turns are shared between clients (`herdr.seen`). |
| Sub-agents | `defaults/mods/agents/main.js` (tree), `model.rs` `alert_for` | Children started with `hc run` show under their parent; a sub-agent never alerts the person. |
| Delegation | herdr-core `hc run [--bg] <agent or template> "task"`, `hc wait --children`, `hc send` | Done by agents themselves, from their terminal. The app has no delegation UI. `hc templates` is empty on this PC. |
| Detection | `src/programs.rs` `installed`, `knownAgents()`, Settings → Agents (REA, M01) | Asks the shell which agent commands exist. No versions. |
| Launch | `defaults/programs.json` `run` entries, New menu | 19 startable agents (claude, codex, opencode, copilot, antigravity `agy`, gemini, …). |

## Gaps against the M04 plan (reference roadmap §4 M04)

1. **No "unreported" state.** A terminal running a known agent program with no 7501 report gets
   `status: None` and is left out of `agents()` entirely (`window.rs`, `let Some(status) = … else continue`).
   The exit gate requires unsupported agents to show an unreported state.
2. **No versions** in detection.
3. **Detection can be wrong:** `copilot` resolves on PATH to VS Code's shim
   (`…\Microsoft VS Code\bin\copilot-shim\copilot.exe`), which only prints "GitHub Copilot CLI was
   not found". It is listed as installed today.
4. **No delegation UI**, and nothing in the app limits what a delegated agent may do.
5. **No test comparing statuses with runtime events** (`hc events`) for real CLIs.

## Agent CLIs on this PC

| Command | Version (`--version`) |
|---|---|
| `claude` | 2.1.330 (Claude Code) |
| `codex` | codex-cli 0.169.0 |
| `opencode` | opencode v2.3.2 |
| `agy` (Antigravity) | 1.5.16 |
| `copilot` | shim only: Copilot CLI not installed |
