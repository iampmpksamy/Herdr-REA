# Herdr REA — master roadmap

## Current reconciliation — 2026-11-26

Renumbered for M08. Milestone 08 is now the **unified ecosystem Hub** (Windows, Linux and the
web as clients of one self-hosted Hub). Android moves to M09 and iOS to M10; customization and
launch move up by one. The brief for M08 forbids building an independent Android app while
Windows, Linux and the web remain disconnected. M06 and M07 are both still **PARTIAL**
([MILESTONE-06-07-CLOSURE.md](MILESTONE-06-07-CLOSURE.md)). M08 runs on
`feature/m08-unified-ecosystem`, stacked on PR #2; plan and gates in
[MILESTONE-08-PLAN.md](MILESTONE-08-PLAN.md) (0/30 PASS).

## Reconciliation — 2026-11-24

M04's narrower coding-agent release and M05's reliability work are present at baseline
`bd9c4c1`. Their published release/CI claims are recorded in the cumulative log; remote
verification is currently blocked. M05 has open closure gates in
[MILESTONE-05-CLOSURE-REPORT.md](MILESTONE-05-CLOSURE-REPORT.md).
M06 is **PARTIAL** on `feature/m06-linux-desktop`: native Linux build and runtime verified, release gates open;
[MILESTONE-06-PLAN.md](MILESTONE-06-PLAN.md) records actual progress.
The broader original M04 orchestration requirements remain open in
[ADVANCED-ORCHESTRATION-BACKLOG.md](ADVANCED-ORCHESTRATION-BACKLOG.md); the Delegate dialog
does not complete them. Historical milestone rows below are retained for traceability.

Source: the person's roadmap (`reference/ChatGPT - Chat & Prompt/App Roadmap Planning.md`), adjusted
to what Milestone 01 established: Herdr REA tracks the herdr-app source and herdr-core runtime, so
most later milestones are about verification, packaging and Herdr REA-specific additions (as mods
where possible), not rewriting the app.

| Milestone | Goal | Status |
|---|---|---|
| 00 Reference analysis | Inventory, evidence matrix | Done (in M01) |
| **01 Windows app** | Native app, terminals, splits, SSH, agents, Files/Changes, persistence, MSI | **Built and tested; uninstall/DPI/reboot checks pending** |
| **02 Full desktop UX** | Files operations, editor, Git stage/commit/discard, workspace search, palette/keys, Settings Shortcuts/About (0.2.0) | **Built and tested locally; remote file writes, DPI, uninstall and live chord tests pending** |
| **03 SSH & multi-machine** | Remote editor save, remote file ops (trash), remote Git/search, machine diagnostics, GitHub release check, Windows CI, Android static audit, protocol docs (0.3.0) | **Built and tested locally (remote writes in `/tmp` fixtures); push, live reconnect, Android dynamic, DPI, uninstall pending** |
| **04 Coding agents** | "No status" for agents that don't report, detection that tells broken commands apart, first message per agent (OpenCode `--prompt`, Antigravity `-i`), Delegate dialog with agent-enforced limits; real-agent tests for Claude Code, Codex, OpenCode, Antigravity (0.4.0) | **Built and tested locally; remote delegation, Copilot CLI and MSI install check pending** |
| **05 Reliability** | Lost-program report after core restarts (reboot, sign-out, core stop/crash) with the core's reason; window crash/close keeps programs (tested); scripted upstream sync (`e7c0296` → `2d1464e`); pipe-safe control commands (0.5.0) | **Built and tested locally; real reboot, uninstall, DPI and live SSH reconnect pending** |
| **06 Linux** | Native Linux desktop, packages, security fixes (0.6.0) | **PARTIAL: PR #1 merged (`d6b308c`) and tagged v0.6.0; the GitHub release is a draft with Windows assets only; logged-in desktop and reboot checks open — see MILESTONE-06-07-CLOSURE.md** |
| **07 Self-hosted web** | Authenticated gateway to herdr-core (`hc connect`), Angular PWA, SSH machines, Files/Git, agents, Docker Compose, backup/restore (0.7.0) | **PARTIAL: 17/25 gates; PR #2 open, not merged; v0.7.0 not tagged — see MILESTONE-07-PLAN.md and MILESTONE-06-07-CLOSURE.md** |
| **08 Unified ecosystem Hub** | The M07 gateway extended into the Hub: device pairing (Ed25519), outbound desktop connector, machine registry, workspace sync with each core's `herdr-app` document as authority, controller leases (`rea.control`), real-time events, agents and Needs You across machines, shared preferences, FigCraft web UI (0.8.0) | **In progress: design documented (ADR-11 to ADR-20); 0/30 gates PASS — see MILESTONE-08-PLAN.md** |
| 09 Android | Static audit of `Herdr Mobile 0.4.3` done in M03 ([android/](android/ANDROID-XAPK-AUDIT.md)); client design in [android/FUTURE-ANDROID-ARCHITECTURE.md](android/FUTURE-ANDROID-ARCHITECTURE.md), to be revised as a client of the M08 Hub (`/api/v2` reserves mobile device pairing and bearer auth) | Designed; needs SDK/emulator; after M08 |
| 10 iOS | Native iOS client of the Hub | Planned; after Android |
| 11 Customization | Layouts, themes, mods (already supported by the engine) | Partly available |
| 12–13 Launch / commercial | Branding, signing, distribution, licensing review | Planned |

Numbering history: until 2026-11-26 Android and iOS were milestones 08–09, customization 10 and
launch 11–12.

## Upstream sync rule

Every Herdr REA change is marked `HERDR REA` in code. To update: diff against the pinned upstream
commit, re-apply the marked changes on the new upstream commit, rebuild, re-run TEST-REPORT §1–9.
