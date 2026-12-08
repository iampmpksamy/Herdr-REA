# OpTermix — feature parity (Milestone 01)

States: `NOT_STARTED`, `IN_PROGRESS`, `IMPLEMENTED_UNTESTED`, `VERIFIED`, `BLOCKED`, `DEFERRED`.
VERIFIED means a functional test passed (see TEST-REPORT.md), not only that the UI shows.

| Area | Feature | State | Notes |
|---|---|---|---|
| Shell | Native Windows window, custom title bar | VERIFIED | |
| Shell | Minimize / maximize / restore / close | VERIFIED | Win32 state checked |
| Shell | Taskbar icon + version info | VERIFIED | own icon, ProductName "OpTermix" |
| Shell | Single instance, raise on relaunch | VERIFIED | |
| Shell | High-DPI 125 % / 150 % | BLOCKED | display scaling not changed on the person's PC |
| Shell | Dragging / Aero snap | IMPLEMENTED_UNTESTED | upstream `window_drag`; not driven by mouse |
| Sidebar | Brand, search, collapse, Spaces, machines, Agents, Settings, Add machine | VERIFIED | |
| Sidebar | Online / detached / unreachable states | VERIFIED | connected + detached seen; unreachable in official session list |
| Main | Tab strip, active/inactive, close | VERIFIED | |
| Main | Multiple panes, focus indicator, resize | VERIFIED | |
| Main | Files / Changes toggles and panels | VERIFIED | |
| Main | Status bar (machine, agents, palette hint) | VERIFIED | |
| Terminal | Real PowerShell 7 PTY (ConPTY via herdr-core) | VERIFIED | |
| Terminal | Input, Ctrl+C, Unicode, ANSI, scrollback, resize | VERIFIED | |
| Terminal | Copy / paste / selection | IMPLEMENTED_UNTESTED | upstream unit tests pass |
| Terminal | Windows PowerShell 5.1, Git Bash | IMPLEMENTED_UNTESTED | via herdr-core `shell` setting |
| Terminal | cwd tracking, exit codes | VERIFIED | pane cwd; `exit_code` in `hc get` |
| Workspace | Create/rename/select space; create/rename/close/move tabs | VERIFIED | |
| Workspace | Split right/down, close pane, persisted layout | VERIFIED | |
| Workspace | Stable ids (machine/space/tab/pane/terminal) | VERIFIED | |
| Palette | Ctrl+Shift+P palette, filtering, Esc, command registry | VERIFIED (opening/listing) | live typing not injected |
| Shortcuts | Default bindings (keys.json) | IMPLEMENTED_UNTESTED | bindings verified; keypress not injected |
| SSH | Add machine (ssh config / typed target), real terminal I/O | VERIFIED | <lan-server> |
| SSH | Host-key verification, auth failure, wrong port, unreachable | VERIFIED | all refused correctly |
| SSH | Disconnect / reconnect | IMPLEMENTED_UNTESTED | |
| SSH | Remote herdr-core install | IMPLEMENTED_UNTESTED | never silent; person runs `hc machine add` in a terminal |
| Agents | Discovery (local + remote), installed / not installed | VERIFIED | |
| Agents | Launch in a real terminal | VERIFIED | Claude Code |
| Agents | Status only from OSC 7501 | VERIFIED | none fabricated |
| Agents | Settings → Agents section | VERIFIED | OpTermix addition |
| Files | Real folder tree, empty/error states | VERIFIED | |
| Changes | Real git status + diff, no-repo state | VERIFIED | |
| Changes | Stage / commit workflow | DEFERRED (M02) | upstream commit box present; not tested |
| Persistence | Window close keeps terminals; reconnect | VERIFIED | |
| Persistence | Core restart / stop recovery | VERIFIED | |
| Persistence | Windows reboot | NOT_STARTED (test) | behaviour documented |
| Settings | Look, Machines, Agents, Alerts, Updates, Privacy | VERIFIED (opens) | "General" ≙ Look/Alerts/Updates; "Appearance" ≙ Look |
| Privacy | Telemetry off by default, no endpoints | VERIFIED | |
| Packaging | MSI per-user install, Start menu, upgrade | VERIFIED | |
| Packaging | Uninstall | BLOCKED | needs the person's approval to run here |
| Packaging | Code signing | BLOCKED | no certificate |
| Visual | Reference parity ≥ 95 % (2 states) | VERIFIED | 99.6 % layout / 98 % perceptual |

## Milestone 02 (0.2.0)

| Area | Feature | State | Evidence |
|---|---|---|---|
| Files | Right-click menu (open, terminal here, copy path/relative/name, new file/folder, rename, duplicate, delete, reveal, refresh) | VERIFIED (local) | m02 shots 02, 17; MILESTONE-02-TEST-REPORT §B |
| Files | Rename (incl. selection without extension), existing-name refusal | VERIFIED | shots 03, 19 |
| Files | New file → opens in editor; new folder (Unicode name) | VERIFIED | shot 04; script test |
| Files | Delete to Recycle Bin after a named confirmation | VERIFIED | shot 18; Recycle Bin count |
| Files | Confinement: `..\`, outside paths, the space folder itself refused | VERIFIED | script test |
| Files | Breadcrumb, parent folder, follow terminal; toolbar | VERIFIED (UI) | shot 01 |
| Files | Refresh after operations even with the window in the background | VERIFIED | shot 06 |
| Files | Remote create/rename/delete | VERIFIED (M03, module level) | fixed `sh` script; delete → trash; UI on a remote space not driven (shared layout) |
| Files | Duplicate, copy path, reveal | IMPLEMENTED_UNTESTED (UI click) | ops script paths shared with tested ops |
| Editor | Open, edit, save, unsaved dot, Saved note | VERIFIED | shots 04–06 |
| Editor | External-change conflict: refuse, Reload, Overwrite | VERIFIED | shot 07 + disk content |
| Editor | CRLF / LF / BOM preservation | VERIFIED (CRLF) | byte count test |
| Editor | Binary / missing / > 1 MiB refusal | IMPLEMENTED_UNTESTED (UI); binary detection shared with upstream preview | — |
| Editor | Ctrl+S / Ctrl+F / Ctrl+G keys | IMPLEMENTED_UNTESTED (chords not injected); Save button VERIFIED | — |
| Editor | Go to line from search result | VERIFIED | shot 16 |
| Git | Branch / detached HEAD / staged & unstaged counts | VERIFIED (branch) | shot 10 |
| Git | Stage file, unstage file | VERIFIED | git status before/after |
| Git | Commit only staged; empty/nothing-staged refusal; commit id shown | VERIFIED | `git log`, shot 12 |
| Git | Discard tracked file after confirmation | VERIFIED | shot 13, status |
| Git | Stage all / unstage all | IMPLEMENTED_UNTESTED (UI) | — |
| Git | Remote repository operations | VERIFIED (M03) | disposable `/tmp` repo on the test server |
| Search | Workspace file-name + text search, highlight, Enter opens at line | VERIFIED (local) | shots 15–16 |
| Search | Cancel, excluded folders, .gitignore | IMPLEMENTED_UNTESTED (cancel); exclusions by construction | — |
| Palette | Toggle Files/Changes, Files and Git commands, Find in workspace | VERIFIED (toggle via `mod.open`) | shot 01 |
| Keys | Ctrl+Shift+H + shipped-keys migration | IMPLEMENTED_UNTESTED (chord) | keys tests pass |
| Settings | Shortcuts (search, overrides), About, agent versions | VERIFIED | shots 20-* |
| Tests | Upstream suite on Windows | 493 pass / 5 upstream Windows failures (see test report) | logs |

## Milestone 03 (0.3.0)

| Area | Feature | State | Notes |
|---|---|---|---|
| Editor | Save files on another machine, conflict Reload / Overwrite | VERIFIED | `hc file write --on`, stale-text check |
| Files | Remote new / rename / move / duplicate / delete (trash) / info | VERIFIED | 17 fixture cases incl. refusals |
| Git | Remote stage / unstage / commit / discard / diff / branch | VERIFIED | fixture repo |
| Search | Remote `ls-files` / `git grep` | VERIFIED | fixture repo |
| Machines | Diagnose with copyable report | VERIFIED | |
| Machines | Live reconnect after network loss | NOT RUN | would disrupt the person's server |
| Updates | Manual GitHub release check | VERIFIED (no-release case) | newer-release path untested (no release) |
| CI | Windows build/test, security, draft release | IMPLEMENTED_UNTESTED | not pushed yet |
| Android | Static audit | VERIFIED | dynamic BLOCKED |
| CLI | `--version`/`--help` on a closed pipe | VERIFIED | |
## M06 — Windows / Linux parity (0.6.0, 2026-11-24)

Windows column: results recorded in M01–M05 (not re-run in M06; no Windows host was available).
Linux column: executed natively on Ubuntu 24.04.5 in this session — Xvfb (X11) and Weston (Wayland)
on a real host, disposable SSH containers, disposable git repositories. Evidence and commands:
[MILESTONE-06-TEST-REPORT.md](MILESTONE-06-TEST-REPORT.md). States as in the top of this file,
plus PARTIAL (works with a stated limitation) and NOT_APPLICABLE.

| Feature | Windows | Linux impl. | Linux test | Linux evidence / limitation |
|---|---|---|---|---|
| Native build, locked deps | VERIFIED | done | VERIFIED | x86-64 PIE ELF, Rust 1.95.0, Zig 0.16.0, clang 18 |
| Window, title, app identity | VERIFIED | done | VERIFIED | X11 `WM_CLASS=optermix`; Wayland `app_id=optermix`, title "OpTermix" (0.9.0; M09 S5) |
| Window fits small screens | not measured | done (M06 fix) | VERIFIED | 1366×768 Wayland: 1280×691, status bar visible |
| Sizes 1366×768…2560×1440, scale 100–200 % | DPI BLOCKED | done | VERIFIED (X11 1–2×, Wayland 1×/2×) | fractional Wayland scaling not measurable on Weston |
| Terminal: shell, cwd, stdout/stderr, env, exit codes | VERIFIED | done | VERIFIED | 19/19 live checks (bash) |
| Ctrl+C / Ctrl+D / SIGWINCH | VERIFIED | done | VERIFIED | 130 on SIGINT; EOF; 120→57 cols on split |
| ANSI 16/256/truecolor, bold/underline | VERIFIED | done | VERIFIED | screenshot; `COLORTERM=truecolor` |
| Unicode, CJK, Hangul | VERIFIED | done | VERIFIED | |
| Tamil | not recorded | done | PARTIAL | legible; long clusters compressed to the grid |
| Emoji | not recorded | done | PARTIAL | monochrome |
| Bracketed paste, alt screen (vim/less/top) | partly | done | VERIFIED | |
| 60,000 lines output | not recorded | done | VERIFIED | 0.4 s, responsive; ~4.7k lines of history kept |
| bash / sh / zsh / fish | PowerShell 7 VERIFIED | herdr-core | VERIFIED | commands, arithmetic, exit codes in each (zsh -f, fish with isolated XDG) |
| Clipboard copy/paste | VERIFIED | GPUI native | VERIFIED X11; Wayland IMPLEMENTED_UNTESTED | independent X11 client read/served CLIPBOARD (Tamil) |
| Spaces, tabs, splits, rename/close | VERIFIED | done | VERIFIED | real clicks/keys |
| Drag-resize split | IMPLEMENTED_UNTESTED | done | VERIFIED | divider 427→553 px |
| Command palette (Ctrl+Shift+P), Settings, search | VERIFIED | done | VERIFIED | real keystroke; Linux key labels |
| Files: new/rename/move/duplicate/copy paths | VERIFIED | Python backend | VERIFIED | real menu clicks; metacharacters literal |
| Files: collision refused | VERIFIED | done | VERIFIED | "aux.txt:colon already exists" |
| Files: delete to trash, restore | VERIFIED (Recycle Bin) | GIO Trash | VERIFIED | restore via gvfs in a D-Bus session |
| Files: NTFS/FUSE drives | n/a | done (M06 fix) | VERIFIED | `renameat2` EINVAL fallback |
| Files: open containing folder | VERIFIED (Explorer) | xdg-open | IMPLEMENTED_UNTESTED | needs a desktop file manager |
| Changes: diff, stage, commit | VERIFIED | shared | VERIFIED | disposable repo, commit `QA commit from Linux UI` |
| Git worktree | not recorded | shared | VERIFIED | new worktree space |
| SSH: add, unknown/changed key, wrong user/port, unreachable | VERIFIED (except changed-key reconnect) | herdr-core | VERIFIED | all refused correctly; `known_hosts` untouched |
| SSH: remote terminal, resize, Files, Git | VERIFIED | herdr-core | VERIFIED | containers `rea-m06-a/b` |
| SSH: remote symlink confinement | not tested | done (M06 fix) | VERIFIED | escape refused in the UI |
| SSH: interruption + reconnect, process kept | IMPLEMENTED_UNTESTED | herdr-core | VERIFIED | reconnect 4 s after network back; same remote pids |
| Multiple machines | VERIFIED | herdr-core | VERIFIED | two machines, independent state |
| Agents: detection, installed/not installed, local vs remote | VERIFIED | shared | VERIFIED | Claude Code, Codex, Antigravity found; Pi/OpenCode not installed; remote: none |
| Agents: first-message args (OpenCode `--prompt`, Antigravity `-i`) | VERIFIED | shared | VERIFIED (agy -i); OpenCode not installed | |
| Agents: blocked (trust) state, cancel, exit | VERIFIED | shared | VERIFIED | trust prompts refused, nothing trusted |
| Agents: working → done | VERIFIED | shared | VERIFIED (Claude Code) | 3.2 s working, 4.3 s done |
| Delegate dialog | VERIFIED | shared | IMPLEMENTED_UNTESTED live | plan tests 9/9 |
| Window crash/close keeps programs | VERIFIED | shared | VERIFIED | same pids |
| Core restart: lost-program notice, nothing re-run | VERIFIED | shared | VERIFIED | 8/8 lifetime checks |
| Real reboot / logout | BLOCKED | — | BLOCKED | not authorized on this host |
| Control socket owner-only | VERIFIED | done (M06 hardening) | VERIFIED | 0600 from creation |
| Side-by-side with official Herdr | VERIFIED | done | VERIFIED | official core pid/job unchanged |
| Installer | MSI/ZIP VERIFIED (uninstall pending) | .deb + tar.gz | VERIFIED in container | install, reinstall, upgrade, uninstall, portable |
| AppImage / ARM64 | n/a | — | DEFERRED | |
| Advanced orchestration beyond Delegate | NOT_STARTED | — | NOT_STARTED | ADVANCED-ORCHESTRATION-BACKLOG.md |

## M07 — all clients

The matrix with Windows, Linux, web desktop, PWA, mobile and tablet browser and future native
Android/iOS columns is in [WEB-FEATURE-PARITY.md](WEB-FEATURE-PARITY.md). M07 Phase 0 updates for the
desktop: Windows regression re-run on GitHub CI from the M06 source (514/5/1, unchanged);
Linux UI semibold text fixed with static Geist weights.