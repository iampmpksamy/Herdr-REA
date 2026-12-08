# 🧠 OpTermix (formerly Herdr REA) — Master Log Sheet

> **Product:** OpTermix — One Terminal. Infinite Agents. Anywhere. (renamed from Herdr REA in M09)
> **Repository:** `iampmpksamy/Herdr-REA` (to be renamed `iampmpksamy/OpTermix`)
> **Working copy:** `/home/pmpksamy/herdr-rea-linux/app` (Linux host), this share holds an older checkout
> **Last updated:** 2026-12-08

---

## ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
## 📅 2026-12-08 | M09 — PR #63 CI rounds
## ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

## 🎯 Current Phase

M09 Rename to OpTermix (0.9.0) — **released 2026-12-08**: PR #63 merged (`c99cd16`), tag v0.9.0, repo renamed to `iampmpksamy/OpTermix`, live Hub on 0.9.0.

## ✅ Completed Tasks (2026-12-08)

| Task | Description | Commit | Status |
|---|---|---|---|
| CI round 1 fixes | Windows whole-file lock test, Hub image tag, runner disk, CRLF version bump | `0f70939` | ✅ |
| Advisories | serde_json 1.0.157 (RUSTSEC-2026-0649/0650), THIRD-PARTY-NOTICES regenerated, two Windows-only test fixes | `5d41867` | ✅ |
| Linux upgrade harness in CI | node by full path, passed into the `env -i` sandbox (`S8_NODE`) | `26d155c`, `d0ed814` | ✅ |
| Windows MSI path | msiexec gets full package paths (error 1619 fixed) | `d0ed814` | ✅ |
| Artifact storage | uploads only on failure, 5–7 day retention, no package upload on PRs; repo default retention 90 → 7 days | `b07d55a` | ✅ |
| Linux bwrap node | node copied to `/usr/local/bin` (bwrap hides `/opt/hostedtoolcache`) → **Linux upgrade 93 PASS / 0 FAIL** | `9ce12ce` | ✅ |
| Windows ARP lookup | reads Installer `UserData\<SID>\Products\*\InstallProperties` too | `9ce12ce` | ✅ |
| Windows test Hub | no workspace roots (Hub roots are POSIX-only) → Hub up, pairing with Credential Manager PASS | `8447625` | ✅ |
| Windows MSI diagnostics | msiexec 10-min timeout, stop early, MSI log + longest pause printed in the job log | `d566dc8`, `adcda88` | ✅ |
| Gate 12 (option D) | MSI moves the running 0.8.0 core (with subfolders, `conpty\x64\OpenConsole.exe`) to `%LOCALAPPDATA%\OpTermix\legacy-core` before InstallValidate; rollback moves it back | `f753c05`, `08e1657`, `0c77568` | ✅ |
| Windows device-list check | compare id, name, key only (as Linux) → **Windows upgrade 26 PASS / 0 FAIL** | `22f8500` | ✅ |
| Release | versions 0.9.0 + CHANGELOG (`a067c02`), notices (`5817d90`); CI green; merge `c99cd16`; v0.9.0 published (MSI, ZIP, deb, tar.gz); GHCR `optermix-hub:0.9.0` | `c99cd16` | ✅ |
| Repo rename | `iampmpksamy/OpTermix`; web, git and API redirect (301) | — | ✅ |
| Live Hub | backup → apply 0.9.0 → same hub_id/fingerprint, "OpTermix Hub", healthy; drill 34/0 first; backups `~/herdr-rea-backups/20261208T122111Z` | — | ✅ |
| M09 close-out | PR #64: one `ci.yml` with a changes filter, wordmark SVGs, gate 7 (6/0, guard 26/0), Start menu check (Windows 27/0) | `30f6ef4` | ✅ |
| 0.9.1 | PR #65: upstream herdr-app 0.1.18–0.1.20 synced (39 conflicts, all OpTermix markers kept); CI green, upgrade Windows 27/0, Linux 93/0; v0.9.1 published (Codeberg 504 needed two release re-runs) | `968a3c9` | ✅ |
| Secret scan | full history (615 commits): no tokens/keys/passwords; private email only in `craft/agent-session.jsonl` on branch `craft-anything` (owner: no issue) | — | ✅ |

## 🧪 CI state (latest)

| Workflow | Result |
|---|---|
| ci-linux, ci-windows, ci-web, ci-connector | ✅ pass |
| security-check | ✅ on earlier commits; latest run hit a crates.io network timeout → re-run |
| ci-upgrade — Linux | ✅ 93 passed, 0 failed |
| ci-upgrade — Windows | ✅ 26 passed, 0 failed |

## 🐞 Issues / Blockers

1. ~~Windows 0.9.0 MSI waits during upgrade (gate 12)~~ — **fixed** with option D (the running 0.8.0 core and its console host are moved aside; no prompt, terminals survive). CI 26/0.
2. **Actions minutes ran out** on the private repo (Windows counts 2x). Owner made the repo **public** on 2026-12-08 to finish CI; will switch back to private after CI.
3. Disk on `/` about 11 GB free; `target/` caches (~8 GB) to clean before the release build.

## ⏭️ Next Steps

1. Read the Windows run's "longest pause" MSI log lines; confirm the files-in-use cause; get the owner's A/B/C choice; fix `packaging/windows/OpTermix.wxs` or the test.
2. All CI green → owner OK for: merge PR #63 + tag v0.9.0, repo rename to `iampmpksamy/OpTermix`, live Hub upgrade to 0.9.0 named "OpTermix Hub".
3. Repo back to private after CI (owner).
4. After M09: one `ci.yml` with a changes filter (separate PR, approved).

---

## ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
## 📅 2026-11-29 → 2026-12-05 | M09 — Rename slices S1–S10
## ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

| Slice | Description | Commit | Status |
|---|---|---|---|
| Plan | Name check (`M09-NAME-CHECK.md`) and rename plan with owner decisions | `0f2a017` | ✅ |
| Brand | Clean SVG masters, icon set, ICO, owner's logo | `e401a98` | ✅ |
| S1 | Identity module and old-name check (`name-check`) | `3f49e75` | ✅ |
| S2 | `optermix-migrate`: home move `~/.config/herdr-rea` → `~/.config/optermix` (M1), pinned key tag (M2) | `9eee7a8` | ✅ |
| S3/S4 | Autostart replacement; binary and package rename (M4, M5) | `3376789` | ✅ |
| S5 | Desktop user-visible text | `3559f31` | ✅ |
| S6/S9 | Web text, PWA, brand assets | `dcc6e91` | ✅ |
| Integration | Review fixes and full regression (newly executed) | `96c5fa8`, `afefe93` | ✅ |
| S8 | Upgrade harness `scripts/m09/upgrade.sh` (Linux sandbox) and `upgrade.ps1` (Windows) | `8a860f4` | ✅ |
| Deps | curve25519-dalek 5.1.0 (RUSTSEC-2026-0620), yanked pin-project-lite and sha2 replaced | `f84bb71` | ✅ |
| S10 | Docs: MIGRATION-GUIDE 0.8 → 0.9, README, NOTICE, roadmap | in branch | ✅ |

**Kept for compatibility (owner decision):** keyring item names, MSI UpgradeCode, CasaOS app id `herdr-rea` and its data, core sessions `herdr-rea` / `herdr-rea-web`, `REA_*` / `HERDR_*` env vars, protocol/cookie/storage names, `rea-protocol`.

---

## ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
## 📅 2026-11-28 | M07 + M08 released
## ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

| Task | Result | Status |
|---|---|---|
| M07 secure web app + self-hosted gateway | PR #2 merged (`8740e0f`), v0.7.0 | ✅ |
| M08 unified ecosystem Hub (pairing, connector, sync, Needs You) | PR #62 merged (`18f1f67`), v0.8.0: Windows MSI/ZIP, Linux deb/tar.gz, GHCR private image | ✅ |
| Live Hub upgrade 0.7.0 → 0.8.0 (CasaOS, chatagent.6dainas.cloud) | backup + cold copy, container healthy; backup in `~/herdr-rea-backups/20261128T181308Z` | ✅ |
| CasaOS drill | 44 PASS / 0 FAIL, live app untouched | ✅ |

---

## ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━
## 📅 2026-11-24 → 2026-11-25 | M01–M06
## ━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━━

| Milestone | Result | Status |
|---|---|---|
| M01 Windows app (MSI) | native app, terminals, splits, SSH, agents, Files/Changes | ✅ built and tested |
| M02 Full desktop UX (0.2.0) | file ops, editor, Git stage/commit, search, palette | ✅ |
| M03 SSH & multi-machine (0.3.0) | remote files/Git, diagnostics, Windows CI, Android static audit | ✅ |
| M04 Coding agents (0.4.0) | agent status, first message, Delegate dialog | ✅ |
| M05 Reliability (0.5.0) | lost-program report, upstream sync | ✅ |
| M06 Linux desktop (0.6.0) | native Ubuntu 24.04 build, packages, security fixes; PR #1 merged | ⚠️ partial (logged-in desktop and reboot checks open) |

Detailed history: `docs/DEVELOPMENT-LOG.md`, `CHANGELOG.md`, `docs/MILESTONE-*` files.
