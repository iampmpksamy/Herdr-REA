# Milestone 05 plan and outcome

Target: Herdr REA 0.5.0 — reliability. Baseline: [MILESTONE-05-BASELINE.md](MILESTONE-05-BASELINE.md).
Tests: [MILESTONE-05-TEST-REPORT.md](MILESTONE-05-TEST-REPORT.md). Status legend: DONE, PARTIAL, BLOCKED (needs the
person), NOT RUN.

| # | Step | Status |
|---|---|---|
| 00 | Carry-over from 0.4.0: agent version check reads the program's own exit code (OpenCode showed "failed") | DONE (`a334f09`) |
| 01 | Baseline | DONE |
| 02 | **Lost-program report**: the app remembers what each of its terminals ran (`data/rea-programs.json`, `src/rea_lost.rs`); a program a core restart replaced with its recovery shell is reported once, with the core's reason when the app heard it, and never shown as continuing | DONE |
| 03 | **UI-lifetime test**: window killed and closed normally; same terminals, same process ids | DONE (PASS) |
| 04 | **Restart test**: core stopped with the window closed (reboot stand-in) and open (core crash) | DONE (PASS after a fix: the `lost` state) |
| 05 | **Upstream sync**: `scripts/upstream-sync.ps1`, [UPSTREAM-SYNC.md](UPSTREAM-SYNC.md); upstream `e7c0296` → `2d1464e` (8 commits) applied cleanly | DONE |
| 06 | Unit tests; whole suite; mod checks | DONE (514 pass + the 5 known Windows failures; 31/31 checks) |
| 07 | Build 0.5.0, MSI, checksums | DONE ([release](MILESTONE-05-RELEASE.md)) |
| 08 | Docs, test report, roadmap | DONE |
| 09 | Commit; push and release on request | DONE (commit); push/release on request |
| — | A real reboot / sign-out, uninstall, DPI | BLOCKED (would interrupt this PC) |
| — | Live SSH disconnect/reconnect; remote terminals in the report | BLOCKED (needs a disposable remote host) |

Found and fixed during M05: control commands crashing on a closed output pipe.
