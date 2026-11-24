# Milestone 06 baseline and recovery audit (Phase A)

Date: 2026-11-24. Re-audited at the start of the native Linux session.

## Repository state found

| Item | Finding |
|---|---|
| Released baseline | v0.5.0 = `bd9c4c1599c70abea93d9beb5a2cb06754eef4cf` (present) |
| Branch | `feature/m06-linux-desktop` |
| M06 commits | `9ccb994` (platform abstractions, build/package tooling), `ac9739a` (identity, GPUI clipboard) — both present, HEAD was `ac9739a`, local only (not on origin) |
| Windows working copy | Every tracked file showed as modified: the copy on the NTFS disk has CRLF line endings, Git stores LF. `git diff --ignore-cr-at-eol` is empty, insertions = deletions (593,966 each): **no real uncommitted edits** |
| Untracked | `website/` and `docs/WEBSITE-CHECK-22.md` (the GitHub-website comparison output). Left untouched and excluded from commits and packages (classified NOT_APPLICABLE below) |
| Ghostty | Gitlink `291fd050…` pinned; the copied tree had no Git metadata. A fresh recursive checkout at the pin is file-for-file identical to the copy (ignoring CR/LF) except a Windows `zig-pkg/` build cache |
| Executable bits | The original import (`eefc943`) was committed from Windows with `core.filemode=false`; 16 files upstream stores as `100755` were `100644`. Restored in `6a63125` |

The NTFS disk (ntfs-3g/FUSE, no POSIX modes or symlinks) cannot host a Linux build, so a native
ext4 clone was made from the local repository (`~/herdr-rea-linux/app`), keeping both unpushed
M06 commits. The Windows working copy was not modified.

## Historical baseline (not re-run here)

Windows: 514 Rust tests passed, 5 known failures, 1 ignored; 31/31 shipped mod checks; 9/9
delegation tests; Linux-oriented Python tests 7 pass + 2 Linux-only skips. These are historical
results from the restricted Windows builder and are not substitutes for new execution.

## Feature classification at the end of this session

`VERIFIED` = executed natively on Linux in this session with evidence. See
[MILESTONE-06-TEST-REPORT.md](MILESTONE-06-TEST-REPORT.md) for every command and result.

| Area | Status | Basis |
|---|---|---|
| Native Linux ELF build (locked, Rust 1.95.0, Zig 0.16.0, clang 18) | VERIFIED | clean build 11m28s, x86-64 PIE ELF |
| Rust test suite on Linux | PARTIAL | 566 pass / 5 fail (same 5 headless layout tests as Windows) / 2 ignored |
| Shipped mod checks / delegation / Python platform tests | VERIFIED | 31/31, 9/9, 13 pass + 1 Windows-only skip |
| App launch on X11 (Xvfb) and Wayland (Weston) | VERIFIED | headless compositors on a real Ubuntu host |
| Local terminal engine (Phase F) | VERIFIED | 19/19 live checks |
| Tamil rendering | PARTIAL | legible; long clusters compressed to the cell grid (terminal limitation) |
| Colour emoji in the terminal | PARTIAL | renders as monochrome outline |
| Live X11 clipboard (copy out / paste in) | VERIFIED | independent X11 client both ways |
| Wayland clipboard | IMPLEMENTED_UNTESTED | no independent Wayland clipboard tool on this host |
| Files panel local operations | VERIFIED | real clicks; trash + restore |
| Open containing folder | IMPLEMENTED_UNTESTED | needs a desktop file manager |
| Changes / commit / worktree | VERIFIED | disposable repository |
| Workspaces, splits, drag-resize, palette, settings, search | VERIFIED | real mouse/keyboard on X11 |
| SSH machines, remote shell/Files/Git, reconnect, host keys | VERIFIED | disposable sshd containers |
| Coding agents (Claude Code, Codex, Antigravity) | VERIFIED for launch, arguments, blocked/trust state, cancel; live turn for Claude Code | Pi, OpenCode, Gemini, Copilot not installed |
| Delegate dialog live | IMPLEMENTED_UNTESTED | plan tests 9/9 only |
| Lifetime / lost-program notices | VERIFIED | 8/8 with real pids |
| Actual reboot / logout | BLOCKED | not authorized on this machine |
| Product identity, isolation, side-by-side | VERIFIED | WM_CLASS / app_id, socket 0600, separate sessions |
| .deb / portable archive lifecycle | see test report | disposable ubuntu:24.04 containers |
| Windows regression | BLOCKED | no Windows host from this session; cross-target `cargo check` only |
| Linux / security CI | BLOCKED | workflows prepared; nothing pushed without authorization |
| GitHub website visual check | NOT_APPLICABLE | compares GitHub web pages, not this native app |
| AppImage, ARM64 | DEFERRED | primary x86-64 .deb/tar.gz first |
