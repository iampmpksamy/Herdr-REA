# Herdr REA — master roadmap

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
| 05 Reliability | Upstream sync process (rebase REA changes on new herdr-app tags), crash recovery (Windows CI written in M03) | Planned |
| 06 Linux | Upstream supports Linux (Vulkan); package Herdr REA AppImage/tarball | Planned |
| 07 Self-hosted web | Out of upstream scope; needs its own design (no unauthenticated ports) | Planned |
| 08–09 Android / iOS | Static audit of `Herdr Mobile 0.4.3` done in M03 ([android/](android/ANDROID-XAPK-AUDIT.md)); client design in [android/FUTURE-ANDROID-ARCHITECTURE.md](android/FUTURE-ANDROID-ARCHITECTURE.md) | Designed; needs SDK/emulator |
| 10 Customization | Layouts, themes, mods (already supported by the engine) | Partly available |
| 11–12 Launch / commercial | Branding, signing, distribution, licensing review | Planned |

## Upstream sync rule

Every Herdr REA change is marked `HERDR REA` in code. To update: diff against the pinned upstream
commit, re-apply the marked changes on the new upstream commit, rebuild, re-run TEST-REPORT §1–9.
