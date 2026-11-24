# Milestone 05 plan and outcome

Target: Herdr REA 0.5.0 — reliability. Baseline: [MILESTONE-05-BASELINE.md](MILESTONE-05-BASELINE.md).
Status legend: DONE, PARTIAL, BLOCKED (needs the person), NOT RUN, TODO.

| # | Step | Status |
|---|---|---|
| 00 | Carry-over from 0.4.0: agent version check reads the program's own exit code (OpenCode showed "failed") | DONE (`a334f09`) |
| 01 | Baseline | DONE |
| 02 | **Lost-program report**: the app remembers what each of its terminals ran (`data/rea-programs.json`). When a terminal comes back with the core's recovery shell in place of that program, it says so once: "Claude Code in <space> ended: herdr-core restarted (reboot, sign-out or core stop). A shell is open in its folder; nothing was re-run." Never claims a program is still running. | TODO |
| 03 | **UI-lifetime test**: start programs in an isolated window, kill the window process (crash) and close it normally; reopen; the same terminals run with the same process ids | TODO |
| 04 | **Restart test**: `hc server stop`/start on the isolated session as the stand-in for a reboot; the lost-program report appears for each lost program, and nothing for shells | TODO |
| 05 | **Upstream sync**: `scripts/upstream-sync.ps1` (fetch herdr-app, list upstream commits since the base and REA-marked files they touch) and `docs/UPSTREAM-SYNC.md`; apply the 8 upstream commits since `e7c0296` if they don't conflict with REA changes | TODO |
| 06 | Unit tests | TODO |
| 07 | Build 0.5.0, MSI, checksums | TODO |
| 08 | Docs, test report, roadmap | TODO |
| 09 | Commit; push and release on request | TODO |

A real reboot, uninstall and DPI checks stay with the person (they would interrupt this PC's work); the restart test
uses the core's own stop/start, which loses programs the same way.
