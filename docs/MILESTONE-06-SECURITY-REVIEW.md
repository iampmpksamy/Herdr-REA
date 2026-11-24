# Milestone 06 security review (Linux)

Date: 2026-11-24, native Ubuntu 24.04.5. Scope: the Linux code added or exercised in M06 — local
and remote Files operations, the control socket, product isolation, SSH handling, packaging, and
test hygiene. Every finding below was reproduced or verified on Linux; none is inferred.

## Threat model

Herdr REA runs as the person and drives their own terminals. Mods are trusted code. The Files
backends must keep ordinary operations **inside the space's folder**, never overwrite, never
permanently delete, and never interpret names as shell. They are **not a sandbox against a
concurrent malicious local process** that swaps directory ancestors while an operation runs; that
would need descriptor-relative (`openat2`/`RESOLVE_BENEATH`) operations end to end and is out of
scope (see Remaining risks). The control socket must be reachable only by its owner.

## Findings

| # | Severity | Finding | Status |
|---|---|---|---|
| S1 | **High** | **Remote Files symlink escape.** The remote `sh` backend checked containment lexically only. A symlinked folder inside a remote space (`work/link → /tmp`) let New file / New folder / Rename / Move / Delete act outside the space. Reproduced: the pre-fix script created a file outside the root. | **FIXED** `208d1d2`: the resolved parent (`cd -P; pwd -P`) must be inside the resolved root; `cp -R -P` keeps links. Verified in the real UI over SSH ("refused: … is in a linked folder outside /home/rea/work", nothing written) and by 2 tests. |
| S2 | Medium | **Control socket exposed before chmod.** `bind()` created `herdr-app.sock` with the launcher's umask (0775 under Ubuntu's 002; world-connectable under 000) before `chmod 0600`. The socket accepts `herdr-app do` commands that drive terminals. | **FIXED** `208d1d2`: bound inside a fresh 0700 directory, set 0600, renamed into place — never reachable more loosely. Verified: 0600 in a clean container install; Rust test. |
| S3 | Medium (availability) | **Rename/Move failed on FUSE/NTFS.** `renameat2(RENAME_NOREPLACE)` returns EINVAL for every rename on ntfs-3g. | **FIXED** `208d1d2`: fallback to refuse-if-present + `rename` for EINVAL/ENOSYS/EOPNOTSUPP. Never overwrites an existing destination; a destination created concurrently in that gap is not detected (same guarantee as the Windows backend). |
| S4 | Medium (test hygiene) | **Tests started the person's own core.** The Rust suite found the person's official `~/.local/bin/herdr-core` (via the app's usual-locations search) and started it as a server for the test session. The person's default session was untouched; the stray test server was stopped by session name. | **FIXED** `0db1ab4` + `f499a45`: `test-linux.sh` pins `HERDR_CORE_DIRS` to the vendored core **and** puts it first on PATH (code that runs `hc` by name otherwise still found `~/.local/bin`). Verified: the test session's server is the vendored core. A `herdr-app check` run without these also used the person's core and wrote `~/.local/state/herdr-core/rea-m06-modcheck`; stopped and removed. |
| S5 | Low | **Shadowed `hc` in REA terminals.** A shell rc that prepends `~/.local/bin` (common) makes `hc` inside Herdr REA terminals the person's official core binary, talking to REA's session (`HC_SESSION=herdr-rea`). Measured: official 0.1.18 client against REA's 0.1.22 server answered `ls` correctly. Upstream herdr-app behaves the same. | OPEN, documented. Workaround: `/opt/herdr-rea/core/hc`, or keep the official core current. |
| S6 | Low | **Bundled-core update.** Settings → "Update core" runs `hc update` on the bundled core: in a portable install it replaces the reviewed 0.1.22 in place; in the .deb (root-owned `/opt`) it fails with a permission error. Never automatic (`after_update` needs the app's own self-update, which is disabled). | OPEN, documented (same as Windows). |
| S7 | Info | **Capability programs invisible to the core.** Programs with file capabilities or setuid (Ubuntu's `ping` has `cap_net_raw`) are non-dumpable, so herdr-core reports no foreground for them and their loss after a core restart is not reported. | OPEN, documented limitation. |

## Verified properties (Linux)

- Local Files: argv-only JSON request (no shell); exclusive create; `RENAME_NOREPLACE`; lstat-based
  info; duplicates keep symlinks; symlink-parent escape refused; Unicode, spaces and
  `$(…) & ' ;` names literal — no `PWN` file was ever created; GIO trash (isolated
  `XDG_DATA_HOME` in tests) with restore through gvfs; no permanent-delete fallback.
- Remote Files: the same rules over SSH, including S1.
- SSH: unknown host key refused ("Host key verification failed"), machine not added; changed
  host key refused on every reconnect, `known_hosts` never edited by the app or core; wrong user →
  `needs_login`, wrong port and unreachable → `unreachable`; the person's `~/.ssh` was never read
  or written (isolated config/known_hosts through a test `ssh` wrapper).
- Isolation: home `~/.config/herdr-rea` (0755), socket 0600, core runtime dir 0700, session
  `herdr-rea`; an official core running in the default session kept its pid and its job.
- Coding agents: trust prompts were observed and refused, never accepted; no agent trust,
  credential or global setting was written (Antigravity recorded the test folder in its own
  resume cache only).
- Packages: no maintainer scripts, services or autostart; uninstall leaves settings and running
  terminals; no official Herdr paths claimed.
- Secrets/tracked-file checks of `security-check.yml` pass locally on the branch.

## Remaining risks

- Local and remote Files are not hardened against concurrent hostile ancestor swaps (TOCTOU
  between the resolved-parent check and the operation). Release impact: acceptable for the stated
  threat model; documented, not claimed as a sandbox.
- Packages are **unsigned**; SHA-256 checksums detect corruption, not tampering at the source.
  The Linux core is verified by the release origin's `manifest.json` (whose Windows entry matches
  the hash pinned since M02), which is same-origin and unsigned.
- `cargo audit` was not run in this session (advisory warnings only in CI).
