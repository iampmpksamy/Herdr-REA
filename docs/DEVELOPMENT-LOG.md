# Herdr REA — development log

## 2026-11-24 — Milestone 01 session

### Done (verified)

1. **Reference inventory**: hashed all reference files; viewed 5 screenshots; sampled the 120 s
   video (20 frames) with a checksum-verified portable ffmpeg 9.1. XAPK hashed only (out of M01 scope).
2. **Upstream clones** (into `reference/Git-Repo-Clone`, allowed by the person): herdr-app
   `e7c0296f`, herdr-core `300a455b`, herdr `e8d7d970`; ghostty submodule `291fd050`.
   Target repo `github.com/iampmpksamy/Herdr-REA` is empty (`git ls-remote` → no refs).
3. **Toolchain** (nothing system-wide): Rust 1.95.0 (rustup), Zig 0.16.0 (zip, SHA-256 checked),
   libclang 18.1.1 (PyPI wheel), WiX 5.0.2 (local dotnet tool). `scripts/rea-env.ps1` sets the env.
4. **Baseline**: unmodified herdr-app built on Windows: `cargo build --locked --release`, 7 m 36 s, exit 0.
5. **Herdr REA changes** (all marked `HERDR REA`):
   - `src/rea.rs` (new): product name, home folder `herdr-rea`, app id, core session `herdr-rea`,
     bundled-core lookup and PATH.
   - `src/main.rs`: select core session first; help/version/title/app id.
   - `src/mods.rs`: home `~/.config/herdr-rea`.
   - `src/setup.rs`, `src/window.rs`: titles.
   - `src/settings.rs`: telemetry off by default (`is_false`), tests updated.
   - `src/telemetry.rs`, `src/feedback.rs`: never use Herdr's endpoints.
   - `src/update.rs`: no app self-update.
   - `src/core_bin.rs`: prefer `core\` beside the exe.
   - `build.rs`: own icon + Windows version resource.
   - `defaults/…`: brand text/logo, welcome, palette, settings (Herdr REA heading, telemetry toggle
     semantics, **new Agents section** + `bot.svg`), feedback text, `AGENTS.md` docs.
   - `assets/icons/herdr-rea.{ico,png}`, `defaults/frame/welcome/rea.png` from `scripts/make-rea-icon.ps1`.
   - Packaging: `packaging/windows/HerdrREA.wxs`, `build-msi.ps1`, `dotnet-tools.json`.
   - Docs: this folder, `README.md`, `SECURITY.md`, `NOTICE-REA.md`; upstream README/security kept as
     `docs/UPSTREAM-README.md`, `docs/upstream-security.md`.
6. **Functional tests** (see TEST-REPORT.md): terminals, splits, persistence across window close,
   core restart and core stop, SSH to <lan-server> + 4 refusal cases, agent discovery/launch, Files,
   Changes, window controls, 4 window sizes, pixel parity 99.6 %/98 %.
7. **Automated suite**: 493 passed, 5 failed (pre-existing upstream Windows failures, reproduced on
   pristine upstream), 1 ignored; integration tests pass.
8. **MSI**: built, installed per-user without elevation, upgraded twice, launched from Start menu;
   bundled core used.

### Commands executed (key ones)

```powershell
git clone --depth 50 https://github.com/herdrdev/{herdr-app,herdr-core,herdr}.git
git submodule update --init --depth 1                     # vendor/ghostty
rustup toolchain install 1.95.0 --profile minimal
. .\scripts\rea-env.ps1; cargo build --locked --release   # exit 0
cargo test --locked --release --no-fail-fast               # 493/5/1
pwsh -File packaging\windows\build-msi.ps1                 # dist\HerdrREA-0.1.17-x64.msi
msiexec /i dist\HerdrREA-0.1.17-x64.msi /qn /l*v …        # exit 0 (install, upgrade ×2)
```

### Artifacts (final build)

| File | SHA-256 |
|---|---|
| `dist/HerdrREA-0.1.17-x64.msi` (23,601,152 bytes) | `e4413c16ca9315b615d308764baa159f738278d024a9ba74a43ad95845532d2a` |
| `dist/stage/herdr-rea.exe` | `50c7e3c569e105f856f15fe23fe1f8c8fa754fb9a177e4eca56e629187230c54` |
| `dist/stage/core/herdr-core.exe` (= `hc.exe`, official 0.1.22) | `9ad0b288251befa6ec6000fbc27e46073af5f9f19717be3bf762e9b876070f7b` |

### Known failures / limits

- 5 upstream unit tests fail on Windows (find bar, popup edge) — also on pristine upstream.
- Uninstall not run: `msiexec /x` refused by the workspace safety rules (system change).
- 125 %/150 % scaling, Windows reboot, fresh user profile, live keypress/mouse tests not run.
- `NO_COLOR=1` in the build agent's environment made PowerShell print plain text in test terminals.
- Craft Anything's automatic website comparison targets the GitHub page of herdr-app, which is not
  what was requested (a Windows app); that comparison does not apply.

### Next actions

1. Person: review, then allow/run uninstall + reinstall test; check 125 %/150 % scaling.
2. Git: `git init` in `app/`, convert `vendor/ghostty` to a submodule pinned at `291fd050`,
   branch `feature/m01-windows-native`, first commit `feat: herdr rea windows milestone 01`,
   push only after approval.
3. Code-signing certificate decision.
4. M02: staging/commit flow tests, copy/paste/selection by a person, keyboard audit.

## 2026-11-24 — Milestone 02 session (0.2.0)

### Done (verified unless stated)
- Baseline recorded (MILESTONE-02-BASELINE.md); planning context reconciled (CHATGPT-CONTEXT-ANALYSIS.md).
- Files panel: right-click menu, new/rename/duplicate/delete (Recycle Bin)/reveal/copy path, toolbar,
  breadcrumb/up/follow terminal, confined operations (`files/ops.js`), forced refresh after operations.
- Editor pane mod: open/edit/save, conflict detection with Reload/Overwrite, BOM + CRLF preserved, find, go to line.
- Changes: per-file stage/unstage, stage all/unstage all, commit **staged only** (upstream staged
  everything), discard with confirmation, branch / detached HEAD, counts.
- Search mod (Ctrl+Shift+H), toggle-files/toggle-changes, palette entries, shipped-keys migration (v0.1.17).
- Settings: Shortcuts, About, agent versions. Version 0.2.0; CHANGELOG entry.
- Tests: final suite 493/5 (upstream)/1; two REA regressions found and fixed; UI tests with window-targeted input.
- MSI 0.2.0 built; installed copy upgraded 0.1.17 → 0.2.0 with settings kept.
- Git: local repository in `app/`, branch `feature/m02-desktop-workspace`, 2 commits (upstream import, Herdr REA). Not pushed.

### Failures found and fixed
- Changes header said "no commits yet" for a detached checkout with only untracked changes → checks HEAD.
- File list didn't refresh after operations while the window was in the background → forced refresh.
- Preview showed stale content after an edit → reloads on refresh.
- Editor conflict banner hid the Overwrite button → shorter, truncating text.
- `herdr-app check` wrote `.d.ts`/`jsconfig.json` into shipped mod folders → removed + ignored.

### Next actions
1. Approve and run: uninstall/reinstall test, DPI 125/150 %, reboot test (or provide a VM).
2. Authorize a disposable remote repository for remote file/Git write tests (M03).
3. Review the two local commits, then approve pushing `feature/m02-desktop-workspace`.
4. M03: SSH profiles, remote file writes, editor Save As + unsaved-close prompt, open-file reuse.

## 2026-11-24 — Milestone 03 (0.3.0)

- Audited herdr-core's SSH and file API (`hc file read|write|edit --on`, OpenRPC `file.write`): remote saving uses the core instead of a new transport.
- `writeTextFile(path, text, expected, {on})` (`src/mods.rs` `write_remote`): compare, then `hc file write` with the text on stdin.
- Editor saves remote files; Files ops gained a fixed `sh` script for other machines (trash, confinement); menu/dialogs pass the machine.
- Settings: Machines → Diagnose; Updates → Check GitHub (manual, fork releases only); removed the upstream "looks every hour" line.
- CLI: `quiet_print` for `--help`/`--version`/`--skill` (no panic on a closed pipe).
- Packaging: portable zip, CI-safe screenshot copy; release workflow expects only what the script makes.
- Tests in an isolated session against `/tmp` fixtures on the test server; incidents and leftovers listed in MILESTONE-03-TEST-REPORT §7.
- Android XAPK static audit (7 docs under `docs/android/`); dynamic analysis blocked.
- Blocked: push/publish (approval), Project/Wiki (`gh`), uninstall, DPI, reboot, live reconnect, remote fixture cleanup (delete outside the project).

## 2026-11-24 — M06 native Linux preparation

- Verified clean main bd9c4c1, local history/refs, repository connectivity and existing v0.5.0
  MSI/ZIP hashes; created feature/m06-linux-desktop. Reference tree left unchanged.
- Reconciled cumulative log with M04/M05 reports. Recorded open M05 reboot/sign-out, uninstall,
  DPI, SSH reconnect, signing and remote-verification gates; retained five Windows test failures.
- WSL list/status both returned E_ACCESSDENIED; no Docker/QEMU command or authorized Ubuntu host
  available. GitHub CLI proxy and connector HTTP 404 prevent live release/CI/Project verification.
- Implemented Linux local Files backend, platform naming and Unix control-socket owner permissions;
  preserved GPUI/Ghostty, Windows backend, core/SSH protocol and persistent session ownership.
- Added locked Linux environment/build/test scripts, prepared Ubuntu CI and independent
  ELF/checksum/version/license-validated .deb/portable packaging. No Linux package built.
- Added original-M04 advanced orchestration backlog (18 IDs), architecture/environment/build
  requirements, M05 closure and M06 evidence reports. GitHub Project sync remains blocked.
- Tests: identity 1 PASS; corrected Windows suite 514 PASS/5 known FAIL/1 IGNORE; selected
  integration 4 PASS/1 IGNORE; Delegate 9 PASS; filesystem 3 PASS/2 native-Linux SKIP; package
  guards 4 PASS. Initial fixture-path/Node worker/temporary-folder failures are preserved.
- rebuild_check again compares GitHub website pages (16%); NOT_APPLICABLE to the native app.
  No Linux visual measurement, reboot, sign-out, uninstall or production network test performed.
- Final build/mod-check and source revision are recorded in MILESTONE-06-DEVELOPER-REPORT.md.
- Next: accessible isolated Ubuntu 24.04, reviewed Linux core, clean build, real desktop/runtime/
  SSH/package/DPI acceptance. No v0.6.0 completion claim, push, tag or publication.

## 2026-11-24 — M06 continued (Claude Code), Linux setup postponed

- WSL now reachable: distro `Ubuntu` = 24.04.4 LTS, WSL2, 16 cores, 15 GiB, WSLg (X11 + Wayland),
  Mesa Vulkan; no compilers/dev libraries and sudo needs a password. The person chose to postpone
  provisioning it; Linux build/runtime gates stay BLOCKED.
- Review of 9ccb994 Linux code: control socket tests correctly `cfg(unix)`; desktop file name
  matches the Wayland app_id; packager finds the bundled core through the `/usr/bin` symlink.
- Files "Copy path/relative path/name" now uses GPUI `cx.write_to_clipboard` on every OS (as
  machine-add, spaces and toast already do): removes PowerShell `Set-Clipboard`, the Linux
  wl-copy/xclip path, the `"C:\\"` root hack, and wl-clipboard/xclip from the .deb Recommends.
  `herdr-app check` on the Files mod PASS; Linux Python tests 7 PASS/2 SKIP; live click untested.
- Phase E written up: docs/LINUX-PRODUCT-IDENTITY.md. Single XDG config home retained; no migration.

## 2026-11-24 — M06 native Linux session (Claude Code, Ubuntu 24.04.5 host)

- Environment: a native Ubuntu 24.04.5 host (not WSL), headless; approved apt packages for
  clang-18/libclang, xkbcommon-x11/Vulkan dev, Weston, xdotool, ImageMagick, zsh, fish, vim.
  Native ext4 clone of the local repository; NTFS working copy left untouched (CRLF-only diff).
- Built natively (locked, 11m28s). First Linux test run found a Windows-import regression: 16
  executable bits dropped (fixed). Final Rust 567 pass / 5 known headless layout fails / 2 ignored.
- Fixed and verified: remote Files symlink-folder escape (High), control socket loose before
  chmod, rename/move on NTFS-FUSE (EINVAL), Wayland window overflowing small screens, "Windows"
  wording on Linux; tests no longer start the person's own core. Windows behavior unchanged.
- Verified live: terminal 19/19 + 4 shells, X11 clipboard both ways, Files/Changes/commit/worktree
  by real clicks, SSH with host-key/user/port/unreachable/reconnect/changed-key cases on
  disposable containers, agents (Claude Code live turn; Codex/Antigravity blocked states, trust
  never granted), lifetime 8/8, X11/Wayland size and scale matrix, Windows/Linux SSIM 0.963
  layout / 0.915 full (GPUI Linux ignores the variable font's weight).
- Packages: HerdrREA-0.6.0-linux-x86_64 .deb/.tar.gz with measured Depends; install, launch,
  reinstall, upgrade from 0.5.0, uninstall and portable run in clean ubuntu:24.04 containers.
- Blocked: Windows regression (no Windows host), remote CI and publication (not pushed). Details:
  MILESTONE-06-TEST-REPORT.md, MILESTONE-06-HANDOFF.md.

## 2026-11-24 — M07 web gateway (Claude Code, native Ubuntu host)

- Phase 0: GitHub CI on PR #1 (M06 source): Windows 514/5/1 = baseline; Linux 567/5/2 with packages;
  security-check passed but its cargo-audit 0.21.2 scanned nothing (fixed on the M07 branch).
  Windows repo fetched `72ff8b9` (refs only). Linux font weights fixed (SSIM 0.963 → 0.973).
- Gateway (Rust/axum) over `hc connect`: auth (setup token, Argon2id, hashed sessions, CSRF, Origin,
  revocation, rate limits), terminals and agents by registry id, WebSocket with credit backpressure
  and controller/observer policy, Files/Git on the owning machine with the desktop's script,
  machines over herdr-core SSH, backup subcommand. 20 unit tests.
- Web app (Angular 22, xterm.js 6, PWA): setup, sign-in, workspace, panels, launcher, palette,
  settings with machines and sessions; responsive desktop/tablet/phone. 4 unit + 7 browser tests
  (Chrome, Firefox), 0 CSP violations.
- End-to-end: 52/52 gateway, 20/20 SSH, 9/9 real agents, 10/10 restarts; container deployment
  52/52; backup/restore drill.
- Fixes found by tests: agents not found on a service PATH (desktop shell wrappers), gateway.db
  0644 → 0600, inline-script CSP violation, backup via tmpfs.
- Not pushed; M06 not merged; v0.6.0/v0.7.0 not released. Gates: MILESTONE-07-PLAN.md.