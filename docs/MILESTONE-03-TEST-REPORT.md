# Milestone 03 test report (build 0.3.0)

Machine: Windows 11 Pro 10.0.26320 x64, 100 % scaling. Build: `cargo build --locked --release`
(Rust 1.95.0, Zig 0.16.0). Date 2026-11-24. Test isolation: `HERDR_APP_HOME=app/.tools/test-home-m03`,
`HC_SESSION=rea-m03` (own core; machine added there as `nas-test`). Remote fixtures: fresh
`/tmp/herdr-rea-m03-<random>` folders on the person's test server (Linux, herdr-core 0.1.18,
Git 2.43.0). No production file on the server was read for writing, changed or deleted.
Evidence (local only, gitignored: shows the server's address and account names): `docs/evidence/m03/`.

Legend: PASS · FAIL · NOT RUN (with reason) · BLOCKED (needs the person).

## 1. Automated suite

| Suite | Result |
|---|---|
| unit tests (`--bins`) | 493 passed, 5 failed, 1 ignored — the same 5 upstream Windows failures as M01/M02 (find bar ×3, popup edge ×2), nothing new |
| `tests/commands.rs` / `notices.rs` / `skill.rs` | 1 (+1 ignored) / 2 / 1 passed |
| `herdr-app check` editor, settings, files, changes, search | all passed |
| Log | `.tools/logs/m03-test-122722.log` |

## 2. Remote editor save (`writeTextFile` with `on`)

| Case | Result |
|---|---|
| create new file (expected null) | PASS |
| read back | PASS `alpha\nbeta\n` |
| save with the loaded text as expected | PASS |
| save with stale expected | PASS (refused: "The file changed outside Herdr…") |
| create over an existing file | PASS (refused) |
| final content | PASS `alpha\nBETA\n` |
| UI: open remote file in editor (local space, `on: nas-test`) | PASS, editable, header `LF · UTF-8 · nas-test` (`01-editor-remote-open.png`) |
| UI: type + Save | PASS, remote file changed (`02-editor-remote-saved.png`) |
| UI: file changed on the server, then Save | PASS: conflict banner, remote file untouched (`03-editor-remote-conflict.png`) |
| UI: Overwrite | PASS: remote now has the editor's text |
| core `file write` keeps mode 640, leaves no temp files | PASS |

## 3. Remote Files operations (ops.js `REMOTE`) — 17 cases

new file, new folder, name with `'` `$` `;`, rename into a subfolder, duplicate file and folder,
info: PASS. Refusals (all PASS): existing name, path outside the space folder, `..` segment,
rename onto an existing target, deleting the space folder. Delete moved the folder into a trash
(redirected inside the fixture with `XDG_DATA_HOME` so the server's real trash was not touched),
with a valid `.trashinfo`. UI of the remote Files panel: NOT RUN (needs a remote space, which would
write into the server's shared layout document).

## 4. Remote Git and search (fixture repo)

status, branch (incl. no-commits and detached HEAD fallback), stage, unstage before first commit,
stage all, commit (server's own Git identity), diff, restore --staged, discard, `ls-files`,
`git grep`: all PASS. Details: [REMOTE-GIT-INTEGRATION.md](REMOTE-GIT-INTEGRATION.md).

## 5. Machines, diagnostics, updates

| Test | Result |
|---|---|
| Machine list shows state and remote core version (0.1.18 vs local 0.1.22, Update offered) | PASS |
| Diagnose → report (versions, 82/55/54 ms, Linux, uptime, hc, bash, disk, git), Copy report | PASS (`04-machines-diagnose.png`) |
| Update button | NOT clicked by design (would replace the server's core) |
| Settings → Updates → Check GitHub (public repo, no releases) | PASS "No release published yet." (`05-updates-no-release.png`) |
| Newer-release path | NOT RUN (no release exists); logic: semver compare, drafts/pre-releases skipped |

## 6. Outstanding tests carried from M02

| Test | Result |
|---|---|
| 5 upstream Windows unit failures | unchanged; tracked, CI ignores exactly these names |
| CLI `--version` / `--help` / `--skill` with a pipe closed early (`| Select -First 1`) | PASS (no panic; was a panic in 0.2.0) |
| CLI captured without a pipe (`$v = herdr-rea --version`) | empty: PowerShell doesn't wait for GUI-subsystem programs; use `herdr-rea --version | Out-String` |
| Bundled vs global `hc` | PASS: the app and tests used the bundled 0.1.22 (`core\herdr-core.exe`); the official Herdr's global core kept running untouched |
| MSI upgrade 0.2.0 → 0.3.0 | PASS: msiexec 0, one registered product, exe hash `05eae64f…`, Start-menu shortcut present, installed `--version` = 0.3.0 |
| Ctrl/Shift chords (Ctrl+S etc.) by injected input | BLOCKED: window messages can't set modifier state; the Save button path was tested instead |
| 125 % / 150 % DPI | BLOCKED (changing the person's display scaling) |
| Uninstall / reinstall | BLOCKED (`msiexec /x` needs the person's approval) |
| Reboot persistence | BLOCKED (reboot needs approval) |
| Live disconnect / reconnect | NOT RUN (would interrupt the person's server) |
| Android dynamic | BLOCKED (no SDK/emulator/device) |

## 7. Incidents

- Two editor panes were split into an existing remote space ("nod") on the server because that
  space had focus in the test window; each was closed with `pane.close` within seconds. Remote
  spaces are shared with the person's official Herdr, so they may have seen them briefly. All later
  UI tests used a local space.
- Three small fixture folders remain on the server under `/tmp/herdr-rea-m03-*` (test files only):
  deleting outside the project is refused by this workspace's rules. Remove with
  `rm -r /tmp/herdr-rea-m03-*` on the server, or leave them for `/tmp` cleanup.
- The test machine `nas-test` stays registered in the isolated `rea-m03` core session only.
