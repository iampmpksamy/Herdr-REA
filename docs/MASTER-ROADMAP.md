# Herdr REA — master roadmap

## Current reconciliation — 2026-11-24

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
| **06 Linux** | Native Linux desktop, packages, security fixes (0.6.0) | **Built; Windows (514/5/1) and Linux CI verified on GitHub; PR #1 open; not tagged or published** |
| **07 Self-hosted web** | Authenticated gateway to herdr-core (`hc connect`), Angular PWA, SSH machines, Files/Git, agents, Docker Compose, backup/restore (0.7.0) | **PARTIAL: 16/25 gates; built and tested locally; branch not pushed — see MILESTONE-07-PLAN.md** |
| 08–09 Android / iOS | Static audit of `Herdr Mobile 0.4.3` done in M03 ([android/](android/ANDROID-XAPK-AUDIT.md)); client design in [android/FUTURE-ANDROID-ARCHITECTURE.md](android/FUTURE-ANDROID-ARCHITECTURE.md) | Designed; needs SDK/emulator |
| 10 Customization | Layouts, themes, mods (already supported by the engine) | Partly available |
| 11–12 Launch / commercial | Branding, signing, distribution, licensing review | Planned |

## Upstream sync rule

Every Herdr REA change is marked `HERDR REA` in code. To update: diff against the pinned upstream
commit, re-apply the marked changes on the new upstream commit, rebuild, re-run TEST-REPORT §1–9.
