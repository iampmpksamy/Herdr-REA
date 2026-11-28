# Milestone 06 plan and current outcome

Target v0.6.0, native Ubuntu 24.04 x86-64. Baseline v0.5.0 `bd9c4c1`. Branch
`feature/m06-linux-desktop` (local; not pushed). **Overall: PARTIAL** — the Linux product is built,
packaged and verified natively; release gates that need a Windows host, remote CI, a logged-in
desktop, an OS reboot or the person's approval are open. No tag, push or publication.

## Acceptance gates (Phase O)

| # | Gate | Status | Evidence |
|---|---|---|---|
| 1 | Real Linux ELF release build | PASS | MILESTONE-06-TEST-REPORT.md "Build" |
| 2 | Native application launch | PASS | X11 and Wayland |
| 3 | Real local terminal | PASS | 19/19 + 4 shells |
| 4 | Real remote SSH connection | PASS | disposable sshd containers |
| 5 | Live clipboard operations | PASS on X11; Wayland not measured | independent X11 client |
| 6 | Native Files and Git Changes panels | PASS | real clicks; disposable repo |
| 7 | Workspace and layout persistence | PASS | reopen after crash/close shows spaces |
| 8 | Accurate agent launch and status detection | PASS | Claude Code live turn; Codex/agy blocked states |
| 9 | Terminal lifecycle and lost-program handling | PASS | 8/8 (OS reboot/logout not run) |
| 10 | Unix socket and application isolation | PASS | 0600 from creation; side-by-side with official core |
| 11 | X11 and Wayland validation | PASS (headless compositors) | a logged-in GNOME/KDE session not available |
| 12 | Native desktop visual validation | PARTIAL | layout SSIM 0.963; full 0.915 (font weight) |
| 13 | Genuine Debian package | PASS | dpkg-deb, measured Depends |
| 14 | Genuine portable archive | PASS | |
| 15 | Clean package install and uninstall | PASS | ubuntu:24.04 containers, incl. upgrade from 0.5.0 |
| 16 | Windows regression validation | **BLOCKED** | no Windows host; MSVC cross-check impossible |
| 17 | Linux CI | **BLOCKED** | workflow updated; not pushed (needs approval) |
| 18 | Security CI | **BLOCKED** (checks pass locally) | not pushed |
| 19 | Documentation and evidence | PASS | this set of docs; local evidence |
| 20 | Approved release publication | **NOT STARTED** | needs gates 16–18 and approval |

15 of 20 gates pass, 1 is partial, 3 are blocked and 1 has not started.

## Next execution sequence

1. Person: approve pushing `feature/m06-linux-desktop` (and opening a PR); watch `ci-linux`,
   `ci-windows`, `security-check`. The Linux job is expected to stay red on the 5 known headless
   layout tests unless they are fixed or deliberately allow-listed by decision.
2. On Windows: rebuild from this branch, run the M06 Windows command set
   (`MILESTONE-06-TEST-REPORT` history in `ac9739a`), compare with 514/5/1, and check the About
   screen and lost-program wording on Windows (changed code paths are cfg-gated).
3. On a logged-in Ubuntu desktop: dock/taskbar grouping, "Open containing folder", Wayland
   clipboard, GPU rendering CPU use, fractional scaling, a real reboot/logout with a running program.
4. Decide on static Geist weights for Linux UI text (visual parity).
5. Then tag v0.6.0 and publish the unsigned artifacts with their SHA256SUMS, after approval.

## Update 2026-11-24 (M07 Phase 0)

| Gate | Update |
|---|---|
| 16 Windows regression | **PASS on GitHub `ci-windows`** from `72ff8b9`: 514 passed / 5 known / 1 ignored (= baseline) |
| 17 Linux CI | Ran on GitHub: 567/5/2 as locally; packages built and uploaded; red only on the 5 known tests (by design) |
| 18 Security CI | Passed, but its dependency audit was ineffective (cargo-audit 0.21.2); fixed on `feature/m07-web-gateway` |
| 12 Visual | Linux semibold text fixed (`ce9e62a` on this branch, local): welcome layout SSIM 0.973 |
| Release | PR #1 merged as `d6b308c` after CI on `ce9e62a` (Windows 514/5/1, Linux as expected); **tag v0.6.0** pushed; GitHub release not published; logged-in desktop and reboot still open |