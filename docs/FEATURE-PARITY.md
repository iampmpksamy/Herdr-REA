# Herdr REA — feature parity (Milestone 01)

States: `NOT_STARTED`, `IN_PROGRESS`, `IMPLEMENTED_UNTESTED`, `VERIFIED`, `BLOCKED`, `DEFERRED`.
VERIFIED means a functional test passed (see TEST-REPORT.md), not only that the UI shows.

| Area | Feature | State | Notes |
|---|---|---|---|
| Shell | Native Windows window, custom title bar | VERIFIED | |
| Shell | Minimize / maximize / restore / close | VERIFIED | Win32 state checked |
| Shell | Taskbar icon + version info | VERIFIED | own icon, ProductName "Herdr REA" |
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
| Agents | Settings → Agents section | VERIFIED | Herdr REA addition |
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
## M06 current feature supplement — 2026-11-24

| Feature | State | Evidence |
|---|---|---|
| Linux local Files create/duplicate/confinement algorithm | VERIFIED only on portable test scope | 3 real-filesystem Python tests; native Linux dispatch untested |
| Linux rename/move, symlink handling, trash, reveal | IMPLEMENTED_UNTESTED | Linux backend source; 2 native-only tests skipped on Windows; desktop helpers not exercised |
| Files copy path/name (all OSes) | IMPLEMENTED_UNTESTED in a live window | GPUI `cx.write_to_clipboard`, as machine-add/spaces/toast already use; `herdr-app check` PASS |
| Unix viewer control socket mode 0600 | IMPLEMENTED_UNTESTED | Unix-only helper/test; native execution blocked |
| Linux build/test scripts and Ubuntu workflow | IMPLEMENTED_UNTESTED | No accessible Linux runner; no workflow dispatched |
| Linux .deb and portable packaging | IMPLEMENTED_UNTESTED | 4 packaging guard tests pass on Windows; no actual package built |
| Native Linux launch/terminal/SSH/agents/persistence/installation/DPI | BLOCKED | WSL access denied; no authorized accessible Ubuntu desktop |
| Advanced orchestration beyond Delegate | NOT_STARTED / IN_PROGRESS prerequisites | ADVANCED-ORCHESTRATION-BACKLOG.md, not completed by M04's smaller scope |
