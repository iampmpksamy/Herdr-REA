# Milestone 05 test report (build 0.5.0)

Date 2026-11-24, Windows 11, branch `feature/m05-reliability`. Isolation: `HERDR_APP_HOME=app/.tools/test-home-m05`,
`HC_SESSION=rea-m05` (own core), `CLAUDE*` variables removed. Evidence: `docs/evidence/m05/` (gitignored).
Legend: PASS · FAIL · FIXED (failed, fixed, passed again) · NOT RUN · BLOCKED (needs the person).

## Automated

| Suite | Result |
|---|---|
| `cargo test --locked --release --bin herdr-app` (whole suite, after the upstream sync) | 514 passed, 5 failed, 1 ignored: exactly the 5 known upstream Windows headless-layout failures (3 find-bar, 2 popup; [TEST-REPORT.md](TEST-REPORT.md)). Nothing new failed after the sync. |
| `rea_lost` (new) | 9/9 PASS: replaced program reported once; normal exit, reused address and plain shells not reported; an agent that already exited isn't blamed; survives save/load, forgets after 30 days; only the app's terminals; notice text; the live `lost` → `restarted` sequence keeps the program and the core's reason; mixed reasons; notice log capped at 20 |
| `node --test scripts/delegate-plan.test.mjs` | 9/9 PASS (unchanged) |
| `herdr-app check` on the shipped mods | all 31 (26 mods + 5 frame screens) PASS |

## Window lifetime and core restart (`scripts/m05-lifetime.ps1`)

Two `ping -t` programs started by the app in their own spaces (no agent, no quota).

| Step | Result | Detail |
|---|---|---|
| Window killed (`Stop-Process -Force`, a crash) | PASS | both programs still running, same process ids |
| Window reopened after the crash | PASS | both terminals back in their spaces |
| Window closed normally (`window.close`) | PASS | same process ids |
| Core restarted with the window closed (`hc server stop`, then the app starts it: what a reboot does to the programs) | PASS | both replaced by the core's recovery shell, not re-run |
| …the app reports what ended | PASS | "2 programs ended: PING in m05-ping-1, PING in m05-ping-2: herdr-core restarted (a reboot, signing out, or the core being stopped). A shell is open in the same folder; nothing was run again." |
| Next start | PASS | nothing reported again (notice log unchanged) |
| Core stopped and started with the window open (a core crash) | FIXED | first build: nothing reported — the core's `lost` event (no foreground, `reason`) was read as "a shell in front" and the program's name was forgotten before `restarted`. Now: "PING ended: PING in m05-ping-3: herdr-core was stopped. A shell is open in the same folder; nothing was run again." (`core-restart-live-notice.png`) |

Also found and fixed while testing: `herdr-app do window.close` crashed with "failed printing to stdout: The pipe is
being closed" when its reader had gone (control output now uses the same pipe-safe print as `--version`).

## What the core records (baseline finding)

After a restart a recovered terminal keeps its address and `created_ms`, gets a fresh shell as `argv`, and has
`reason: null`, `status: null`: no trace of what ran. While the app is open the core first sends `lost` with the
reason (`server_stop`, `host_shutdown`, `holder_lost`, `signaled`, `stopped_by_restart`), then `restarted`. Herdr
REA therefore keeps its own record (`data/rea-programs.json`), and can name the reason only when it was open to hear
it; after a reboot with the app closed it names the possible causes.

## Upstream sync

`scripts/upstream-sync.ps1 -Apply` equivalent run by hand, then scripted: base `e7c0296` → `2d1464e` (8 commits, 21
files). Three-way apply: no conflicts. `HERDR REA` markers before/after in the three overlapping files:
`defaults/AGENTS.md` 4/4, `src/window.rs` 5/5, `src/mods/render_tests.rs` 1/1. Build PASS; suite above.
Procedure: [UPSTREAM-SYNC.md](UPSTREAM-SYNC.md).

## Carried over from 0.4.0

- OpenCode version check (installed 0.4.0 showed "failed: opencode v2.3.2"): FIXED — the check takes all output,
  then the program's own exit code.

## Not covered (needs the person)

| Item | Why |
|---|---|
| A real Windows reboot / sign-out | would interrupt this PC; the core-restart test loses programs the same way, and `host_shutdown` has its own wording, unit-tested |
| Uninstall, DPI scaling | open since M01 |
| Live SSH disconnect / reconnect | needs a disposable remote host |
| Remote terminals in the lost-program report | same code path (addresses are machine-qualified), not run against a remote core |
