# Milestone 05 baseline

State before M05 work (2026-11-24), branch `feature/m05-reliability` from `main` = `249120d` (v0.4.0 + CI fixes).
Installed on this PC: Herdr REA 0.4.0.

## Reference exit gate (roadmap §4, M05)

"Closing or crashing the UI must not kill sessions managed by a healthy core. A system reboot must be reported
accurately as process termination, not false continuation."

## What exists

| Area | Behaviour today | Where |
|---|---|---|
| UI and process lifetimes | Terminals belong to herdr-core, not the window; the app is a client. Panes are `keep: true`. | upstream design, `docs/ARCHITECTURE.md` |
| Lost programs | When a kept terminal's program is lost (core stop, reboot, sign-out, holder crash) the core puts **a shell in its place, same address, last folder**; the original command is never re-run. | herdr-core 0.1.22 (`terminal.keep`) |
| What the record says afterwards | Nothing: verified on `rea-m04` after `hc server stop` — `t3` had been Claude Code; afterwards `argv` is the core's recovery shell, `reason: null`, `status: null`. | `hc get t3` |
| What the app tells the person | Nothing. The `restarted` event replaces the record silently (`src/hc.rs` `apply`); the pane just shows a prompt. An agent that was mid-task looks like an idle shell. | `src/hc.rs`, `src/window.rs` |
| Reconnect | Bounded reconnect documented in M03; live disconnect test not run. | `docs/RECONNECT-ARCHITECTURE.md` |
| Upstream | Base: herdr-app `e7c0296` (2026-11-23). Upstream `master` is **8 commits / 21 files ahead** (to 2026-11-24, "inputs, text areas and editors can blur()"); newest tag still `v0.1.17`. herdr-core newest tag `v0.1.22` = bundled. No sync procedure beyond the rule in MASTER-ROADMAP.md. | GitHub compare |

## Gaps

1. **Lost programs are not reported** (the exit gate's "false continuation"): a reboot or core restart turns every
   agent and program into a quiet shell with nothing saying what ended or why.
2. No automated check that closing or killing the window leaves terminals running.
3. No scripted, repeatable upstream sync.
4. Open since M01: uninstall, DPI, reboot checks.
