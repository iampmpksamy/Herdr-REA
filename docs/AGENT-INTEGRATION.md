# Agent integration (M04)

Herdr REA runs coding agents that are installed separately (Claude Code, Codex, OpenCode,
Antigravity and the other `run` entries in `defaults/programs.json`). It does not include an AI
backend of its own.

## Where a status comes from

An agent's status is **only** what the agent reports itself through OSC 7501, which herdr-core
records (`hc get <t>` → `status: {app, state, kind?, msg?}`, and `hc events`). Herdr REA never
reads a status from screen text.

| Core word | Agents panel | Notes |
|---|---|---|
| `working` | spinner | |
| `blocked` / `error` | "Needs you" | Always alerts (sound and toast), e.g. Claude Code's "trust this folder" |
| `done` | dot, until seen | Becomes `idle` once the person looks at it on any client (`herdr.seen`) |
| `idle` | ring | |
| no report, known agent | **"No status"** (M04) | Listed as `unreported` in `agents()`, in a "Not reporting" group last |
| no report, other program | not listed | A shell or editor is not an agent |

A "known agent" is a program whose `programs.json` entry has `run` (it can be started from a
menu), or anything that reported an `app` name (`program.known_agent`). The app recognises it
from the process the terminal runs now (`pwsh -NoExit -Command "& 'codex' …"` is Codex).
Only while the agent itself runs: when it exits (or crashes), its launcher shell (`pwsh -NoExit
-Command "& 'agy' …"`) is the foreground process again, still carrying the agent's command line;
such a terminal is a shell, not a silent agent (`foreground.name` is in the shells table).
`unreported` never counts toward a space's or tab's status and never alerts: there is nothing
reported to alert about. A known agent shows `unreported` briefly while it starts, before its
first report, and whenever it clears its report; that is what the core knows at that moment.

Code: `src/programs.rs` (`known_agent`), `src/window.rs` (publish: `status` or `unreported`),
`defaults/mods/agents/main.js` (badge, group, sub-agents), `defaults/mods/peek/main.js` ("?").

## Detection

Settings → Agents asks the shell agents start in which `run` commands exist (`knownAgents()`),
then runs `<command> --version` (15 s limit) for each one found:

- answered: "Installed · <version>";
- exists but fails: "Found, but `<command> --version` failed: <its own message>" (for example VS
  Code's Copilot shim when the Copilot CLI is not installed). Start stays available, because some
  agents may not support `--version`;
- not found: "Not installed".

"Check again" repeats both checks.

## First message

`tab.new {argv, task}` and the Delegate dialog give a launched agent its first message the way that
agent reads it (`programs.json` `task`, `src/programs.rs` `with_task`):

| Agent | First message |
|---|---|
| Claude Code, Codex, others | last argument: `claude "…"` |
| OpenCode | `opencode --prompt "…"` (a last argument is read as its project folder: it crashed with `ENOENT … chdir`) |
| Antigravity | `agy -i "…"` (it refuses a last argument: "Prompts are read only from -p/--print, -i…") |

Both failures were found by the real-agent test and are fixed in 0.4.0. The upstream app appended
the task for every agent.

## Delegation (Delegate dialog)

Open it from an agent row (the branch icon on hover) or the palette ("Delegate a task to another
agent"). The person picks an installed agent, the folder, a one-line task and the limits, sees the
exact command, and nothing runs until **Delegate** is pressed.

- **With a parent agent** (the row clicked, or the focused agent): `hc run --bg --json --name
  <agent>-<id> --cwd <folder> --parent <parent> [--on <machine>] -- <agent argv> <task>`. The helper
  is the parent's sub-agent: it shows under it in Agents, never alerts the person itself, and ends
  with its parent (core default). The result's `first_message.sent` is checked; if the task was not
  delivered, the toast says so.
- **Without a parent**: a new tab in the current space (`tab.new {folder, argv, task}`).

Limits:

| Agent | Read only | May edit this folder | Enforced by |
|---|---|---|---|
| Claude Code | `--permission-mode plan` | its normal approval prompts | the agent |
| Codex | `--sandbox read-only` | `--sandbox workspace-write` | the agent |
| Antigravity (`agy`) | `--mode plan` | its normal approval prompts | the agent |
| any other | — | — | **only asked in the task**; the dialog says the agent could ignore it |

Plan modes (Claude Code, Antigravity) are strict: the helper asks before running **anything**,
including its `hc send` report, so it shows `blocked` and its parent is told. **Approving its plan
ends read-only**: in the M04 run, approving Claude's plan with option 1 switched the helper to auto
mode. The dialog says so.

"No sub-agents" and "report back with `hc send <parent>`" are always asked in the task text. The
dialog never adds switches that skip approvals or sandboxes, and writes nothing to
`~/.config/herdr-core/templates` (official Herdr reads that folder too). Code:
`defaults/mods/delegate/` (`plan.js` builds the command; tested by
`node --test scripts/delegate-plan.test.mjs`).

## Testing

`scripts/m04-agent-status.ps1` launches each agent in an isolated window and core
(`HERDR_APP_HOME=.tools/test-home-m04`, `HC_SESSION=rea-m04`), with `CLAUDE*` variables removed,
sends one trivial prompt, samples the app every 500 ms and records `hc events`. Results:
[MILESTONE-04-TEST-REPORT.md](MILESTONE-04-TEST-REPORT.md).
