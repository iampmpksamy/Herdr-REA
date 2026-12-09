# Agent integration (M04)

OpTermix runs coding agents that are installed separately (Claude Code, Codex, OpenCode,
Antigravity and the other `run` entries in `defaults/programs.json`). It does not include an AI
backend of its own.

## Where a status comes from

An agent's status is **only** what the agent reports itself through OSC 7501, which herdr-core
records (`hc get <t>` → `status: {app, state, kind?, msg?}`, and `hc events`). OpTermix never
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

### The agent's own words (`msg`)

A report may carry a short line of the agent's own (`msg`): what it wants. In the OSC it is
**base64** (`msg=UnVuIHRlc3RzPw==` is "Run tests?"); herdr-core decodes it and gives the text in
`status.msg`. Checked against herdr-core 0.1.22 on 2026-12-09:

| Sent as | What the core keeps |
|---|---|
| base64, padded or not, UTF-8 inside (Tamil too), up to 900 characters tried | the text |
| plain text (`msg=Run tests?`) | no `msg`; the rest of the report is kept |
| base64 of text with a control character (a newline, ESC, BEL) | nothing: the whole report is dropped |

What the installed agents sent at their first screen, in a new folder (no model call):

| Agent | Report |
|---|---|
| Claude Code | `{app:"claude-code", state:"blocked", kind:"permission", msg:"trust this folder"}` |
| Antigravity (`agy`) | `{app:"antigravity", state:"blocked", kind:"auth", msg:"Sign in required"}` |
| Codex | none at its trust screen (`reported:false`): there is no status to show |

The Hub passes `msg` on (display-sanitized, at most 200 characters) as the Needs You item's
`msg`; the web app's banner and cards, the Android app's card and its notifications show it.
Until M10 the test agents sent `msg` as plain text, so the tests saw none and a note here and in
the tests said the core kept none. That note was wrong; the tests now send it as the agents do.

A status also clears when the terminal's own shell is in the foreground again (the core's rule):
a script that prints a report and returns leaves nothing.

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
