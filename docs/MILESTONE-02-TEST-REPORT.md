# Milestone 02 — test report (0.2.0)

Machine: Windows 11 Pro 10.0.26320 x64, 96 DPI. Build: `cargo build --locked --release`, Rust 1.95.0.
Isolation: M02 UI tests used `HERDR_APP_HOME=app/.tools/test-home-m02`, `HC_SESSION=rea-m02`; parity and
regression used the M01 test home (`rea-test`). Fixture repositories: `app/.tools/fixtures/m02-repo`,
`git-fixture` (disposable). The Herdr REA source repository and the person's server repositories were
never mutated.

**Real input:** mouse clicks, right-clicks, typing and Enter/Escape were delivered as window messages
to the Herdr REA window only (`scripts/ui-input.ps1`), exercising GPUI's own input handling without
touching the person's pointer or other programs. Limits: Ctrl/Shift chords (modifier state) and OS
double-click timing can't be produced this way → listed as IMPLEMENTED_UNTESTED.

Evidence: `docs/evidence/m02/*.png`, logs in `app/.tools/logs/m02-*.log` (local).

## A. Automated suite

| Run | Result |
|---|---|
| `cargo test --locked --release --no-fail-fast` (final) | unit **493 passed, 5 failed, 1 ignored**; `commands` 1/1 (+1 ignored: needs desktop), `notices` 2/2, `shot_pixels` pass, `skill` 1/1 |
| First M02 run | 491/7/1: two **REA regressions** found and fixed — editor opened with no file read `null` (fixed: empty state); Changes test mock didn't expect the branch lookup (mock updated, behaviour intended) |
| Re-run of `render_tests`, `keys`, `settings`, `rea` after fixes | 57/57, then `render_tests` 35/35 after the detached-HEAD fix |

The 5 failures are the upstream Windows failures reproduced on pristine upstream `e7c0296` in M01
(find bar ×3, popup edge ×2); unchanged, not disabled.

## B. Files explorer (local)

| Test | Result | Evidence |
|---|---|---|
| Listing incl. Unicode (`ünïcödé-名前.txt`), spaces, hidden | PASS | 01 |
| Right-click opens menu at pointer | PASS | 02, 17 |
| Rename via menu, name pre-selected without extension, Enter | PASS (README.md → NOTES.md on disk) | 03 |
| Rename onto existing name refused, nothing overwritten | PASS ("file with spaces.txt already exists") | 19 |
| New file (toolbar) → created on disk → opens in editor | PASS | 04 |
| Delete: dialog names exact path → Recycle Bin | PASS (file gone, 1 item in Recycle Bin) | 18 |
| Path traversal `..\escape.txt` refused | PASS | script test |
| Rename to `C:\Windows\Temp\x.rs` refused | PASS | script test |
| Delete the space folder itself refused | PASS | script test |
| New folder with Unicode name (`sub folder ✓`) | PASS | script test |
| List refreshes after an operation while window in background | PASS (after fix) | 06 |
| Breadcrumb / parent / follow terminal | PASS (rendered); navigation click not separately recorded | 01 |
| Duplicate, copy path, reveal (UI click) | NOT RUN (same script path as tested ops) | — |
| Remote: listing and preview on <lan-server> | PASS (read-only) | 32 |
| Remote: mutations | DISABLED by design (M03) | menu |

## C. Editor

| Test | Result | Evidence |
|---|---|---|
| Type + Save button → exact text on disk, "Saved" note, dot clears | PASS | 05, 06 |
| External change then Save → refused, banner with Reload / Overwrite; disk unchanged | PASS | 07 |
| Overwrite → editor text written | PASS (disk = "changed by another program +edit") | — |
| CRLF file edited + saved → 3 CRLF, 0 lone LF | PASS | 09 + byte count |
| Rust syntax highlighting, LF/CRLF/UTF-8 indicator | PASS | 09 |
| Open at line from search | PASS | 16 |
| Ctrl+S / Ctrl+F / Ctrl+G / F3 | IMPLEMENTED_UNTESTED (chords) | — |
| Binary / > 1 MiB / missing | IMPLEMENTED_UNTESTED in UI; empty-props path tested by `shipped_initial_descriptions` | — |

## D. Git (fixture repository)

| Test | Result | Evidence |
|---|---|---|
| Status categories (D, M, untracked) + branch + counts | PASS | 10 |
| Stage one file (`+`) → `M  main.rs` | PASS | git status |
| Commit with message → only staged file committed, id shown (`095cad5`, 1 file) | PASS | 12, `git show --stat` |
| Commit with nothing staged → no commit | PASS (HEAD unchanged) | — |
| Discard (↺) → inline confirmation naming file → restored | PASS (README.md restored) | 13 |
| Stage new file → ● and "Commit 1"; Unstage (−) → back to untracked | PASS | 14 |
| Remote repo status/diff (<lan-server>, read-only) | PASS; detached HEAD shown correctly after fix | 33 |
| Stage all / unstage all (UI) | NOT RUN | — |
| Remote stage/commit | BLOCKED (no authorized disposable remote repo) | — |

## E. Search

| Test | Result | Evidence |
|---|---|---|
| Open from Files toolbar, type "hello" → `main.rs:2` with highlight | PASS | 15 |
| Enter opens result in editor at line 2 | PASS | 16 |
| Ctrl+Shift+H | IMPLEMENTED_UNTESTED (chord) | — |
| Cancel, large-tree performance | NOT RUN | — |

## F. Palette, Settings

| Test | Result | Evidence |
|---|---|---|
| `mod.open toggle-files` / `toggle-changes` shows/hides the panel | PASS | 01, 10 |
| Settings → Shortcuts (list, search box, Edit keys.json) | PASS (render) | 20-shortcuts |
| Settings → About (0.2.0, core 0.1.22, telemetry off) | PASS | 20-about, 40 |
| Settings → Agents versions (Claude Code 2.1.317, codex-cli 0.169.0, Copilot "version unknown") | PASS | 20-agents |

## G. Regression

| Test | Result |
|---|---|
| Local PowerShell command | PASS (`regression-ok git version 2.56.0…`) |
| M01 terminals still alive after many window restarts (t7, t8, t10, t12) | PASS |
| SSH <lan-server> connected, remote exec | PASS (`ssh-regression-ok <server-hostname>`) |
| Agent detection | PASS |
| Identity, telemetry off | PASS (About) |
| Bundled core | PASS (installed app) |
| Installer upgrade 0.1.17 → 0.2.0 | PASS: msiexec 0, one registered product (0.2.0), settings.json hash unchanged, space restored |

## H. Blocked / not verified

| Item | Prerequisite |
|---|---|
| Uninstall / reinstall | the person's approval (workspace rules refuse `msiexec /x`) or a disposable VM |
| 125 % / 150 % DPI | approval to change display scaling, or a VM |
| Windows reboot | explicit approval |
| Fresh Windows user profile | administrator to create a test account |
| Live Ctrl/Shift chord shortcuts, double-click timing | a person, or an isolated VM where OS-level input can be injected |
| Remote file writes, remote Git writes | an authorized disposable remote repository (M03) |
| Code signing | a certificate |

Note: `$x = & herdr-rea.exe --version` in PowerShell returns empty (PowerShell doesn't wait for a
windowed program it captures); `herdr-rea.exe --version | Out-String` prints `herdr-app 0.2.0 (Herdr REA)`.
