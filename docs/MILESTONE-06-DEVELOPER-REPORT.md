# M06 developer report — native Linux work in progress

2026-11-24. **M06 is not complete and v0.6.0 is not released.** The shared native app was
extended and built/tested on Windows. Linux execution is blocked by WSL access denial and no
accessible authorized Ubuntu host. No Linux executable, installer, signature or measured visual
parity is claimed. The current Cargo version intentionally remains 0.5.0.

## Sources and architecture

Baseline: `bd9c4c1599c70abea93d9beb5a2cb06754eef4cf`, local v0.5.0 tag resolves to that commit.
Branch: `feature/m06-linux-desktop`, created from clean main. No push or publication.
The final local implementation commit and source-file hashes are recorded after committing in
`docs/evidence/m06/final-source.json` (local, ignored); `git log -1` also identifies that commit.

| Input | Pin |
|---|---|
| Integrated herdr-app | `2d1464e02ddad5484eaaf9a5b59b594e3930aeba` |
| Reference herdr-app clone | `e7c0296f8fab80d29901a3b065969fef8fa46d3e` |
| Ghostty gitlink | `291fd050b9e9c293c8adb6a140742649b7e42d3a` |
| Reference herdr-core / runtime | `300a455b8cfa91f8f068b49bb9d78b94d3bd4f0e` / 0.1.22 |
| Supplementary TUI | `e8d7d9705a7a2c89cef4dd42079379f05685af87` |
| GPUI / Rust / Zig | 0.3.8 / 1.95.0 / 0.16.0 |

Cargo.toml and Cargo.lock were not changed. The Windows build used existing libclang 18.1.1.
The architecture remains Rust + GPUI + Ghostty + JavaScript mods + herdr-core; its documented
protocol, SSH transport and long-running process ownership are unchanged. The reference tree was
not modified. No code or assets from a proprietary reference binary were extracted for this work.

## Implemented source changes

- Linux local Files create/rename/move/duplicate/info/trash/reveal/clipboard backend; explicit
  Python/GIO/desktop-helper dependencies, literal JSON arguments, confinement and no-clobber rules.
- Platform-correct filename validation and folder/trash labels; existing Windows PowerShell
  backend and layout retained. Linux native dispatch and desktop helper success remain untested.
- Owner-only Unix viewer control socket and a Unix regression assertion, not yet executed on Unix.
- Locked Linux environment/build/test scripts with project-local outputs; Ubuntu CI definition.
- Independent .deb/portable packaging source, core checksum/version and ELF validation, notices,
  manifest and SHA-256 output. No host install, service, remote provisioning or release action.
- M05 closure report, original-M04 orchestration backlog (18 IDs), Linux environment/requirements,
  platform architecture, plan and test reports; existing roadmap/reference/security docs updated.

## Deferred versus blocked

Advanced workflows, Brain/Builder roles, scheduling, routing, benchmark selection, MCP, prompt
management, budgets and workflow recovery remain in ADVANCED-ORCHESTRATION-BACKLOG.md. Existing
Delegate functionality is preserved, not presented as completion of those requirements.
Explicit XDG data/state migration, ARM64 and AppImage are deferred; compatibility is retained.

Linux native build/launch, real PTY interaction, X11/Wayland, DPI/input, agent launching, SSH
reconnect, viewer reattachment and clean-profile package lifecycle tests are BLOCKED. M05 actual
Windows reboot/sign-out, uninstall, DPI and disposable-host reconnect gates also remain open.
GitHub release/CI/Project verification is blocked by network proxy and connector access failures.

## Executed build and test evidence

All commands ran from app with the pinned Windows build environment and isolated project-local
test paths. No dev server or watcher was started.

| Command / suite | Actual result |
|---|---|
| `cargo build --locked --offline --release` | PASS; final incremental build 38.24s (`windows-build-final.log`) |
| `cargo test --locked --offline --release --bin herdr-app rea::tests` | PASS 1 |
| Full selected Windows regression (M06 test report command) | 514 PASS, 5 known FAIL, 1 IGNORE; exit 101, not hidden |
| commands/notices/skill integrations | 4 PASS, 1 IGNORE (native desktop prerequisite) |
| Node Delegate plan assertions, same process | 9 PASS |
| Python file + packaging checks | 7 PASS, 2 Linux-only SKIP; final log `final-python-tests.log` |
| Shipped mods and frame screens, staged copies | 31/31 PASS using rebuilt executable; `mod-checks.json` |
| Changed JS `node --check` | PASS for linux.js, ops.js, menu.js, dialog.js |
| Bash syntax attempt on Windows | BLOCKED: Git Bash cannot create signal pipe, Win32 error 5 |
| `git diff --check` | PASS (line-ending notices only) |

Initial unsuccessful Node workers, private temp directories and the incorrectly configured first
Rust fixture run are retained in the test report. The corrected counts above are not inferred
from earlier milestones. Linux-only tests are explicitly skipped/blocked, not counted as passed.

## Visual, security and licensing findings

The requested rebuild_check was invoked once. It again compared GitHub's repository/login/
marketing pages and reported 16% website likeness. This comparison is NOT_APPLICABLE to a native
terminal application; no attempt was made to clone GitHub to satisfy it. Historical Windows
parity measurements remain historical. No M06 Linux screenshot exists and no new parity number
is reported. Native X11/Wayland reference pairs and DPI checks still need to be captured.

Apache-2.0 notices and existing third-party licenses are retained. Proposed Linux packages copy
application and core LICENSE/THIRD-PARTY-NOTICES, NOTICE-REA and the licenses directory. They have
independent Herdr REA identity and are unsigned. There is no public publisher verification or
release-signing credential. Existing Windows MSI/ZIP are unsigned and were not replaced.

Targeted checks exercised confinement, literal filenames, no overwrite and independent copies;
they are not a certification of the entire application. Local file operations do not claim a
sandbox against concurrent hostile directory swaps. Existing remote file-operation symlink/race
handling requires further audit. No security bypass, telemetry endpoint or HTTP listener was added.
No private keys, passwords, unrelated profile files or credential values were inspected.

## Executables, packages and hashes

| Artifact | Actual status / SHA-256 |
|---|---|
| `target/release/herdr-app.exe` | Fresh Windows development build, `herdr-app 0.5.0 (Herdr REA)`; `0286d869201434dd332a333d0b7c49ecdf5880513cd6c31688317c7c674b3255` |
| Existing `dist/HerdrREA-0.5.0-x64.msi` | Preserved; `00c3953db31122dab2ac5ddc620e69d5b8cc1f7a6302881208783d133d69f26c` |
| Existing `dist/HerdrREA-0.5.0-x64.zip` | Preserved; `93b87ed3266b6dd6f729c499614bcede1d935dee392a7b8413bdc0bd19cf598c` |
| M06 Linux executable / .deb / tar.gz | NOT PRODUCED; no hashes available |

The development executable above is not a new v0.6.0 Windows release or installer. No generated
executables, installers, private reference binaries, local user data or evidence were committed.

## Next prioritized tasks

1. Accessible isolated Ubuntu 24.04 x86-64, with verified kernel/resources and native rendering.
2. Verify recursive source/toolchain, build locked twice (fresh target), obtain reviewed Linux core.
3. Run full Linux backend/Rust/GPU/native terminal/agent/persistence/security checks.
4. Use an authorized disposable SSH host for reconnect, changed-key and command-duplication tests.
5. Build genuine packages, inspect library closure, test clean install/uninstall/reinstall and DPI.
6. Resolve release gates, review XDG migration, version the candidate, then request publication review.

No milestone-completion claim is justified until these native artifacts and acceptance results exist.
