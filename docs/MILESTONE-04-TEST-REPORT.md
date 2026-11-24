# Milestone 04 test report (build 0.4.0)

Date 2026-11-24, Windows 11, branch `feature/m04-coding-agents`. Isolation: `HERDR_APP_HOME=app/.tools/test-home-m04`,
`HC_SESSION=rea-m04` (own core), `CLAUDE*` environment variables removed. Evidence: `docs/evidence/m04/`
(gitignored: screens contain local paths). Legend: PASS · FAIL · FIXED (failed, fixed, passed again) · NOT RUN.

## Automated

| Suite | Result |
|---|---|
| `cargo test --release --bin herdr-app -- programs:: model:: mods:: window::` | 226 passed, 2 failed: `window::tests::fitted_popups_use_their_rendered_size_at_the_window_edge` and `popup_at_right_edge_snaps_inside`, the known upstream Windows headless-layout failures ([TEST-REPORT.md](TEST-REPORT.md)) |
| New Rust tests | `startable_agents_are_known_agents_even_before_they_report`, `first_messages_go_where_each_agent_reads_them`, `launcher_shells_are_shells`: PASS |
| `node --test scripts/delegate-plan.test.mjs` | 9/9 PASS (enforcement switches, no bypass switches, parent/remote addresses, first-message switch, refusals, names, preview) |
| `herdr-app check` delegate, agents, peek, settings | PASS |

## Real agents (`scripts/m04-agent-status.ps1`)

Each agent was started by the app (`space.new {argv, task}`) with the prompt "Reply with only the word OK. Do not use
any tools."; the app was sampled every 500 ms and compared with `hc events`.

| Agent (version) | Core events | App showed | Answered | Result |
|---|---|---|---|---|
| Claude Code 2.1.330 | `idle > working > done` | `idle > working > done` | OK | PASS |
| Codex 0.169.0 | `idle > working > done > idle` | same | OK | PASS, slow: it first stops at Windows Terminal's "Hooks need review" dialog (WT's own `wt-agent-hooks` plugin, not Herdr), reporting nothing until it moves on; the first run's 120 s window closed before that |
| OpenCode 2.3.2 | `idle > working > idle` (turn 1) | `idle > working > done` | OK | FIXED: first run crashed, `ENOENT … chdir '…app' -> 'Reply with only…'` (the task was appended as its project argument); now `--prompt`. App's `done` = finished while not looked at (correct) |
| Antigravity 1.5.16 | `blocked` "Sign in required" > `blocked` "Trust this folder?" > `working` > `done` | same, then `idle` (the pane was shown) | OK | FIXED: first run refused the appended task ("Prompts are read only from -p/--print, -i…"); now `-i` |
| Copilot | — | — | — | NOT RUN: only VS Code's shim exists (`copilot --version`: "GitHub Copilot CLI was not found"); Settings → Agents now says so |

Mismatches: none outside the documented rules (done/idle by the seen rule, error shown as blocked, one 500 ms sample of lag).

## Exit gate items

| Item | Result |
|---|---|
| Real CLI processes launch correctly | PASS for 4 agents (after the first-message fix) |
| Statuses match runtime events | PASS (table above) |
| An agent that doesn't report shows an unreported state | PASS: Codex waiting at a dialog (`foreground: node.exe`, `status: null`) listed under **Not reporting** with "?" (`agents-panel-no-status.png`) |
| …but an exited agent is not "unreported" | FIXED: first build listed crashed OpenCode/Antigravity shells as Not reporting (`agents-panel-unreported.png`); now only while a non-shell process is in front (`agents-panel-unreported-fixed.png`) |
| Child agents tracked | PASS: delegated helper `t12` recorded with `parent: t3`, listed under its parent |
| Unread / attention | PASS: OpenCode's finished-unseen turn shown as Done; blocked sign-in/trust shown as Needs you |
| Permission-aware delegation | PASS, see below |

## Delegation (real)

The Delegate dialog's own builder (`plan.js`) produced, for a read-only Claude Code helper of agent `t3`:
`hc run --bg --name claude-m04d --cwd "…\app" --parent t3 -- claude --permission-mode plan "<task> — Read-only: … Do not start other agents. When done or stuck, report with: hc send t3 …"`.

- Started as `t12`, `parent: t3` — PASS.
- Read-only enforced: in plan mode it read README.md, then asked before running even `hc send`; status `blocked`; the
  core told the parent — PASS.
- The person approved the plan through the parent ("approve it"); option 1 switched the helper to **auto mode**, it sent
  `hc send t3 "# Herdr REA"` and the parent received it — round trip PASS. Finding: approving a plan ends read-only;
  the dialog now says so.
- Found and fixed: the command preview doubled backslashes in Windows paths.
- The dialog itself was checked with `herdr-app check`; pressing through it with real input: NOT RUN (no Ctrl chords in
  `scripts/ui-input.ps1`; the command it runs was run exactly as built).

## After release: installed 0.4.0 (2026-11-24, 15:31)

- `msiexec /i HerdrREA-0.4.0-x64.msi /qn` over 0.3.0: exit 0, one product registered (Herdr REA 0.4.0),
  installed `herdr-rea.exe` SHA-256 matches the release; "Updated to 0.4.0" shown; Settings → Agents shows the
  new wording — PASS.
- FOUND: Settings → Agents said "Found, but `opencode --version` failed: opencode v2.3.2". Piping the output into
  `Select-Object -First 1` stopped OpenCode early and PowerShell reported exit 1. Fixed after 0.4.0 (all output
  first, then the program's own exit code); ships with the next release.
- FOUND (test side effect): Codex disappeared from this PC. At 14:58:42, when the silent test Codex (`t11`, sitting
  on Codex's own "Update now (runs npm install -g @openai/codex)" prompt) was ended, an npm update of Codex started
  and never finished: launchers removed, old copy left as `.codex-*`. Settings rightly said "Not installed".
  Repaired with the person's approval: `npm install -g @openai/codex` → codex-cli 0.172.0. Lesson for agent tests:
  never end an agent that sits on an update prompt; answer it with Skip (`hc keys <t> esc`) first.

## Not covered

Remote (`--on`) delegation and remote agent detection (code path shared with M03's `knownAgents({on})`, not run against
the server); Kimi, Kiro, Gemini and other agents not installed here; MSI install of 0.4.0 (see release doc).
