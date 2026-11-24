# Milestone 03 plan and outcome

Target: Herdr REA 0.3.0 — advanced SSH, multi-machine management, Android reference engineering,
GitHub release infrastructure. Status legend: DONE, PARTIAL, BLOCKED (needs the person), NOT RUN.

| # | Step | Status | Where |
|---|---|---|---|
| 01 | Baseline | DONE | [MILESTONE-03-BASELINE.md](MILESTONE-03-BASELINE.md) |
| 02 | Security audit before publishing; redact server identifiers | DONE | [MILESTONE-03-SECURITY-REPORT.md](MILESTONE-03-SECURITY-REPORT.md) |
| 03 | Publish `main` to GitHub, branch `feature/m03-ssh-multi-machine` | PARTIAL: branch made locally; **push BLOCKED** (publish approval) | [GITHUB-WORKFLOW.md](GITHUB-WORKFLOW.md) |
| 04 | GitHub Project #8, Wiki, Releases | BLOCKED (needs push and `gh` sign-in) | [GITHUB-WORKFLOW.md](GITHUB-WORKFLOW.md) |
| 05 | Android XAPK static analysis | DONE | [android/](android/ANDROID-XAPK-AUDIT.md) |
| 06 | Android dynamic analysis | BLOCKED (no SDK/emulator/device) | [android/ANDROID-UI-UX-MAP.md](android/ANDROID-UI-UX-MAP.md) |
| 07 | SSH audit | DONE | [SSH-ARCHITECTURE.md](SSH-ARCHITECTURE.md), [SSH-SECURITY-MODEL.md](SSH-SECURITY-MODEL.md) |
| 08 | Machine manager, host-key states, core compatibility | DONE (Diagnose added; host-key/auth handled by core + OpenSSH) | [MACHINE-MANAGER.md](MACHINE-MANAGER.md), [REMOTE-CORE-MANAGEMENT.md](REMOTE-CORE-MANAGEMENT.md) |
| 09 | Multi-machine sidebar, persistent remote terminals | DONE (upstream behaviour, re-verified) | [REMOTE-SESSION-LIFECYCLE.md](REMOTE-SESSION-LIFECYCLE.md) |
| 10 | Bounded reconnect | DOCUMENTED; disruption test NOT RUN (would interrupt the person's server) | [RECONNECT-ARCHITECTURE.md](RECONNECT-ARCHITECTURE.md) |
| 11 | Remote editor save | DONE, tested in `/tmp` fixture | [REMOTE-FILES-ARCHITECTURE.md](REMOTE-FILES-ARCHITECTURE.md) |
| 12 | Remote file operations | DONE, tested in `/tmp` fixture | same |
| 13 | Remote Git | DONE, tested in `/tmp` fixture repo | [REMOTE-GIT-INTEGRATION.md](REMOTE-GIT-INTEGRATION.md) |
| 14 | Remote search | DONE, tested in fixture | [REMOTE-WORKSPACE-SEARCH.md](REMOTE-WORKSPACE-SEARCH.md) |
| 15 | Machine diagnostics | DONE | [MACHINE-DIAGNOSTICS.md](MACHINE-DIAGNOSTICS.md) |
| 16 | Update system (GitHub releases, manual) | DONE | [UPDATE-ARCHITECTURE.md](UPDATE-ARCHITECTURE.md) |
| 17 | Cross-platform protocol and client docs | DONE | [CROSS-PLATFORM-PROTOCOL.md](CROSS-PLATFORM-PROTOCOL.md), [CLIENT-ARCHITECTURE.md](CLIENT-ARCHITECTURE.md), [MOBILE-INTEGRATION-PLAN.md](MOBILE-INTEGRATION-PLAN.md) |
| 18 | CI/CD | DONE (workflows written; not yet run on GitHub: not pushed) | [CI-CD-PIPELINE.md](CI-CD-PIPELINE.md) |
| 19 | Outstanding tests | PARTIAL (see report) | [MILESTONE-03-TEST-REPORT.md](MILESTONE-03-TEST-REPORT.md) |
| 20 | v0.3.0 build, MSI, checksums | DONE | [MILESTONE-03-RELEASE.md](MILESTONE-03-RELEASE.md) |
| 21 | Docs | DONE | this folder |
| 22 | Commit on the feature branch | DONE (local) | [GITHUB-WORKFLOW.md](GITHUB-WORKFLOW.md) |
