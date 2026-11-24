# Milestone 06 handoff

2026-11-24. **Verdict: PARTIAL.** Herdr REA 0.6.0 builds, runs, installs and uninstalls natively on
Ubuntu 24.04 x86-64 with the Windows product's architecture and features. It is not released:
Windows regression, remote CI and publication need a Windows host and the person's approval.

## Where things are

| Item | Location |
|---|---|
| Native Linux checkout (ext4) | `~/herdr-rea-linux/app`, branch `feature/m06-linux-desktop` |
| Remotes there | `windows-copy` = the NTFS working copy (origin of the clone), `origin` = GitHub, `upstream` = herdr-app (push disabled) |
| Windows working copy | unchanged; to bring the commits over: `git fetch <path-to-linux-checkout> feature/m06-linux-desktop` |
| Release candidates (unsigned, local) | `dist/linux/HerdrREA-0.6.0-linux-x86_64.{deb,tar.gz,manifest.json}`, `SHA256SUMS.txt` |
| Pre-candidate used for the upgrade test | `dist/linux-precheck/` (0.5.0 identity) |
| Evidence (local, gitignored) | `docs/evidence/m06/` (screenshots, terminal/lifetime JSON, agent events, package logs) |
| Toolchain extras | `.tools/zig-x86_64-linux-0.16.0`, `.tools/bin` (clang/zig links), `.tools/env.sh`; Rust 1.95.0 via rustup |
| Linux core | `.tools/vendor-core-linux/0.1.22` (verified, see LINUX-BUILD-REQUIREMENTS.md) |

## Commits on the branch (after `ac9739a`)

`6a63125` exec bits restored · `208d1d2` security: FUSE/NTFS rename, remote symlink confinement,
private socket · `d8b7d4e` Wayland window fit, no Windows wording on Linux · `0db1ab4` Linux QA
harness, tests pinned to the vendored core · `86f703e` measured package deps and names ·
`3996f4b` window-size change limited to Linux · `659d254` 0.6.0 · `2de4dcf` Linux CI packages ·
`50373dd` package lifecycle test, SSIM · `a1f58d8` docs · plus the final report commit.

## Needs the person

1. **Push** `feature/m06-linux-desktop` to `origin` and open a PR to `main` (not done; never
   force). Then read the CI runs; do not treat them as passed before they finish.
2. **Windows**: rebuild and run the regression set on Windows (no Windows host was reachable).
3. **Desktop**: one session on a logged-in Ubuntu desktop (see MILESTONE-06-PLAN.md step 3),
   including an authorized reboot/logout with a running program.
4. **Release**: after 1–3, tag `v0.6.0`, upload the four Linux files (and a Windows 0.6.0 build),
   and verify the uploaded checksums. Artifacts are unsigned; say so in the release notes.
5. **GitHub Project 8 / Wiki**: not updated (no authorization to write to GitHub).

## Cleanup done / left

Stopped: every `rea-m06-*` app window and core session started for tests, the stray test cores
that used the person's `~/.local/bin` binary, and the state folder one of them created
(`~/.local/state/herdr-core/rea-m06-modcheck`). The person's own default core (running since
Nov 21) and production containers were never touched. Disposable SSH containers and their key
volumes are removed at the end (`bash scripts/m06-ssh-fixture.sh down rea-m06-a` etc.).

## Backlog found in M06

- Static Geist weights for the Linux UI (GPUI Linux cannot instance the variable font's weight).
- Allow-list decision or fixes for the 5 headless layout tests (both platforms).
- `hc` shadowed by an official core on PATH inside terminals (S5); bundled-core update in the
  portable install (S6); capability programs invisible to the core (S7).
- Wayland clipboard and fractional-scale measurements; AppImage; ARM64; package signing.
- Advanced orchestration items remain in ADVANCED-ORCHESTRATION-BACKLOG.md (not started).

## Recommended next milestone

Per MASTER-ROADMAP.md the next planned milestone is **07 Self-hosted web**. Recommendation:
finish the M06 release gates above (they are small and mostly need access, not development)
before starting M07, and do not start M07 automatically.
