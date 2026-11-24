# Herdr REA — test report (Milestone 01)

Machine: Windows 11 Pro 10.0.26320 x64, 4 displays (primary 3440×1440), 96 DPI (100 %).
Build: `cargo build --locked --release`, Rust 1.95.0, Zig 0.16.0. Date: 2026-11-24.
Isolation: functional tests ran with `HERDR_APP_HOME=app/.tools/test-home` and `HC_SESSION=rea-test`;
installed-app tests used Herdr REA's real home and `HC_SESSION=herdr-rea`. The person's official
Herdr home and default core session were never written.
Driving: the app's own command interface (`herdr-rea do/ls/status/shot`) and herdr-core (`hc
send/keys/read`); no synthetic mouse/keyboard input was injected into the desktop.
Evidence: screenshots in `docs/evidence/shots/`, logs in `app/.tools/logs/` (local).

Result legend: **PASS**, **FAIL**, **SKIP**, **BLOCKED** (could not run here; reason given).

## 1. Automated suite (`cargo test --locked --release --no-fail-fast`)

| Suite | Passed | Failed | Ignored |
|---|---|---|---|
| unit tests (`src/main.rs`) | 493 | 5 | 1 |
| `tests/commands.rs` | 1 | 0 | 1 (needs a native desktop) |
| `tests/notices.rs` | 2 | 0 | 0 |
| `tests/shot_pixels.rs` | pass (2564×997, scale 1) | — | — |
| `tests/skill.rs` | 1 | 0 | 0 |

The 5 failures are **pre-existing upstream failures on Windows**, reproduced identically on an
untouched copy of herdr-app `e7c0296` (upstream CI runs tests on Linux only):
`terminal::tests::find_bar_chevrons_step_older_up_and_newer_down`,
`terminal::tests::each_terminal_keeps_its_find_bar_inside_its_own_pane`,
`terminal::tests::shipped_find_binding_opens_search_but_ctrl_f_reaches_the_program`,
`window::tests::fitted_popups_use_their_rendered_size_at_the_window_edge`,
`window::tests::popup_at_right_edge_snaps_inside` (headless layout of the find bar / popup body
isn't produced in the Windows test platform). One REA-caused failure (settings telemetry default)
was found and fixed; the Herdr REA identity test passes.

## 2. Core functional

| Test | Result | Evidence |
|---|---|---|
| App launches (native window, title "Herdr REA") | PASS | `01-welcome.png`; Win32 title |
| Local shell opens (PowerShell 7 default) | PASS | `hc ls`: `pwsh.exe` in t7 |
| Typed command executes (`Get-Location; git --version; cargo --version; python --version`) | PASS | git 2.56.0, cargo 1.99.1, Python 3.14.4 read back |
| Unicode renders (`héllo ✓ 日本語 🚀`) | PASS | `04-reopened-files.png` |
| ANSI colours (raw SGR, 256/truecolor, git, python) | PASS | `15-ansi.png`. Note: `NO_COLOR=1` in the test environment made PowerShell's own `$PSStyle` output plain; not an app issue |
| Long output scrolls (50 000 coloured lines in 4.0 s) | PASS | window answered 20/20 status calls during output; `14-scrollback.png` (scrolled 20 pages back) |
| Terminal resize (splits reflow text to new widths) | PASS | `11-renamed-resized.png`; `hc get` cols change |
| Ctrl+C interrupts (`ping -n 1000` → "Control-C") | PASS | `hc read t8` |
| Terminal closes correctly (pane close → terminal finished, `killed`) | PASS | `hc get t9`: finished, reason killed |
| Large-output responsiveness | PASS | as above |
| Copy/paste, selection | IMPLEMENTED_UNTESTED live | upstream unit tests pass (selection, paste); not driven by real mouse here |
| Git Bash / Windows PowerShell shells | SKIP | PowerShell 7 verified; others selectable via `shell` in herdr-core config, not exercised |

## 3. Workspace

| Test | Result | Evidence |
|---|---|---|
| Create space (`space.new`) | PASS | `02`, `05` |
| Rename space (`REA test` → `REA renamed`) | PASS | `11-renamed-resized.png` |
| Create tab / rename tab (`main work`) | PASS | `11` |
| Split right / split down | PASS | 3 panes, `04` |
| Resize panes (`pane.resize` +120 px) | PASS | `11` |
| Close pane | PASS | t9 ended |
| Reopen saved layout after window close | PASS | identical `ls` before/after; `04` |
| Correct focused terminal | PASS | `status.focused_pane` |
| Close tab with confirmation | PASS (command path, `confirmed:true`) | `tab.close` |

## 4. Persistence

| Test | Result | Evidence |
|---|---|---|
| Viewer closes, core-owned process continues | PASS | `ping` kept replying while no app process existed |
| UI reconnects to the same terminals | PASS | same t7/t8/t9, same panes |
| Existing process remains usable | PASS | Ctrl+C afterwards |
| Core restart (`hc server restart`) | PASS | all terminals live with the **same PIDs** (core holder hand-off) |
| Core fully stopped, then app started | PASS | same space/terminal address restored with a fresh shell in its last folder (`41-installed-after-core-stop.png`) |
| Windows reboot | NOT RUN | not performed on the person's PC; documented behaviour = fresh shells in last folders (as above), programs not re-run |
| Explicit terminal shutdown cleans up | PASS | pane close → finished/killed |

## 5. SSH (authorized host <lan-server>, the person's own server; read-only commands)

| Test | Result | Evidence |
|---|---|---|
| Successful connection (`hc machine add <lan-server>`, test session) | PASS | state connected, core 0.1.18 there |
| Real remote terminal I/O | PASS | `remote-io: <user>@<server-hostname> in /home/<user>`; terminal then ended (`killed`) |
| Remote command | PASS | `hc exec --on <lan-server>` → hostname, `Linux x86_64` |
| Remote space renders in the window | PASS | `13-remote-space.png`, `20-parity-remote-1919.png` |
| Host-key verification (empty known_hosts, strict) | PASS (refused) | "Host key verification failed", machine not added |
| Invalid identity / auth failure | PASS (refused) | kind `needs_login`, nothing stored |
| Wrong port (`:1`) | PASS (refused) | "Connection refused", kind `unreachable` |
| Unreachable host (192.0.2.1) | PASS (refused) | "Connection timed out", kind `unreachable` |
| Unreachable state shown for a saved machine | PASS (observed) | official session lists <vps-ip> unreachable |
| Disconnect and reconnect | NOT RUN | would require interrupting the person's server connection |
| No private key contents in logs | PASS | only paths/targets appear in errors; no key material in `hc machine ls` |

## 6. Agents

| Test | Result | Evidence |
|---|---|---|
| Detect installed CLIs (local) | PASS | Claude Code, Codex, Copilot, Antigravity installed; Pi, OpenCode not (`06-new-menu.png`, `16-settings-agents.png`) |
| Detect on remote machine | PASS | <lan-server> list matches the reference screenshot exactly (`22-parity-newmenu-1919.png`) |
| Launch a real installed agent (Claude Code) | PASS | its trust prompt rendered in t12 (`07-claude-launch.png`); cancelled with Esc, shell kept |
| Signed-out / failed launch | PARTIAL | failed-launch toast is upstream behaviour (exit ≠ 0 within 2 s); not provoked here |
| No false working/done status | PASS | status null, "No agent status yet" while Claude ran |

## 7. Files and Changes

| Test | Result | Evidence |
|---|---|---|
| Files shows real folder | PASS | `04`, `30-size-*` |
| Changes: modified / added / deleted / untracked | PASS | fixture repo: `M a.txt`, `A added.txt`, `D gone.txt`, untracked shown (`05-changes.png`) |
| File diff | PASS | hunk `@@ -1,2 +1,3 @@` |
| No repository message | PASS | "Not a git repository" (`41`) |

## 8. Window / Windows integration

| Test | Result | Evidence |
|---|---|---|
| Maximize / restore / minimize | PASS | Win32 `IsZoomed`/`IsIconic` after each command |
| Second launch raises the existing window | PASS | 1 process, un-minimized |
| Sizes 1919×1009, 1920×1080, 1440×900, 1366×768 | PASS | `20-*`, `30-size-*` |
| 125 % / 150 % Windows scaling | BLOCKED | changing display scaling on the person's PC wasn't done; app zoom 120 % used on first start (`01`) |
| Install (per-user MSI, no elevation) | PASS | msiexec 0, log "no elevation required" |
| Start menu shortcut launches installed app | PASS | `.lnk` → `%LOCALAPPDATA%\Programs\Herdr REA\herdr-rea.exe` |
| Upgrade over an installed copy | PASS | 1 registered product, new exe hash |
| Installed app uses bundled core | PASS | `Herdr REA\core\herdr-core.exe` process |
| Uninstall | BLOCKED | `msiexec /x` was refused by the workspace's safety rules (system change needs the person). Steps in RELEASE.md |
| Fresh Windows user profile | BLOCKED | creating a Windows user needs an administrator |
| No admin required | PASS | |
| SSH config not modified | PASS | read only |
| Keyboard shortcuts (live keypresses) | IMPLEMENTED_UNTESTED | bindings verified in `keys.json` and keys unit tests; no key injection on the real desktop |

## 9. Visual parity (metric: Craft Anything `web_pixels_compare`, common area, tolerance 16)

| Reference | Herdr REA capture | Layout similarity | Perceptual (SSIM) | Exact-pixel difference |
|---|---|---|---|---|
| `222235.png` remote bash space | `20-parity-remote-1919.png` | **99.6 %** | **98.0 %** | 2.07 % |
| `222319.png` command palette | `21-parity-palette-1919.png` | **99.6 %** | **98.2 %** | 1.68 % |
| `044437.png` + menu | `22-parity-newmenu-1919.png` | 96.5 % | 82.9 % | 6.72 % |

Remaining differences: Herdr REA name and icon (intentional); different local space names
(test data); the + menu was opened by command, so it is centred with a dimmed backdrop instead of
anchored under the + button (clicking + anchors it as in the reference). Sidebar width 242 px and
panel 357 px are the person's saved sizes in the reference app; Herdr REA's default is 268/368.
The ≥ 95 % target is met for the two states compared in the same open state.

## M06 development check — 2026-11-24

A fresh Windows regression run is in MILESTONE-06-TEST-REPORT.md: 514 passed, the same five known
Windows layout failures, one ignored; all four selected integration assertions pass. New file
and packaging guards and existing Delegate tests are recorded separately. The initial test-env
failure and correction are retained. Linux acceptance is BLOCKED, not inferred from Windows.
