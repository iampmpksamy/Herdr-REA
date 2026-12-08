# 🚀 OpTermix Phase Tracker

> Last updated: 2026-12-08 | M09 released, 0.9.1 (upstream 0.1.20) released
> Source of truth for gates: `docs/MILESTONE-09-PLAN.md`, `docs/MASTER-ROADMAP.md`

---

## M01 — Windows app ✅ BUILT AND TESTED
* [x] Native Windows app, terminals, splits, SSH, agents, Files/Changes, persistence, MSI
* [ ] Uninstall, DPI and reboot checks

## M02 — Full desktop UX (0.2.0) ✅
* [x] File operations, editor, Git stage/commit/discard, workspace search, palette/keys, Settings
* [ ] Remote file writes, DPI, uninstall, live chord tests

## M03 — SSH & multi-machine (0.3.0) ✅
* [x] Remote editor save, remote file ops, remote Git/search, machine diagnostics
* [x] GitHub release check, Windows CI, Android static audit, protocol docs

## M04 — Coding agents (0.4.0) ✅
* [x] Agent status, broken-command detection, first message per agent, Delegate dialog
* [ ] Broader orchestration backlog (`ADVANCED-ORCHESTRATION-BACKLOG.md`)

## M05 — Reliability (0.5.0) ✅
* [x] Lost-program report after core restarts, window crash keeps programs, scripted upstream sync
* [ ] Open closure gates (`MILESTONE-05-CLOSURE-REPORT.md`)

## M06 — Linux desktop (0.6.0) ⚠️ PARTIAL
* [x] Native Ubuntu 24.04 build and runtime, deb/tar.gz, security fixes, PR #1 merged
* [ ] Logged-in desktop and reboot checks

## M07 — Self-hosted web (0.7.0) ✅ RELEASED
* [x] Authenticated gateway, Angular PWA, SSH machines, Files/Git, agents, Docker Compose, backup/restore
* [x] PR #2 merged, v0.7.0

## M08 — Unified ecosystem Hub (0.8.0) ✅ RELEASED
* [x] Device pairing (Ed25519), outbound desktop connector, machine registry, workspace sync
* [x] Controller leases, real-time events, Needs You, Files and Git on owning machines
* [x] Security pass (S19), PR #62 merged, v0.8.0 (MSI, ZIP, deb, tar.gz, GHCR image)
* [x] Live CasaOS Hub upgraded to 0.8.0

## M09 — Rename to OpTermix (0.9.0) ✅ RELEASED (2026-12-08)

### Slices
* [x] Plan + name check, owner decisions (2026-11-29)
* [x] Brand assets
* [x] S1 identity module + `name-check`
* [x] S2 settings-folder move + pinned key tag
* [x] S3 autostart, S4 binary/package rename
* [x] S5 desktop text, S6 web text/PWA, S9 brand assets
* [x] S7 Hub image + CasaOS
* [x] S8 upgrade harness (Linux + Windows)
* [x] S10 docs, S12 reserved ids for M10+
* [x] S11 CI workflows (`ci-upgrade` added)
* [x] S13 release: v0.9.0 published, repo renamed, live Hub 0.9.0
* [x] 0.9.1: upstream herdr-app 0.1.20 synced (PR #65), v0.9.1 published; Hub stays 0.9.0

### Gates (18)
* [x] 1 Decisions confirmed
* [ ] 2 No old name in user-visible text — partial (name-check green; screenshots open)
* [ ] 3 Brand assets applied — wordmark SVGs done; Start menu shortcut + icon checked by the Windows harness; owner to see tile / Start menu / PWA
* [x] 4 Packages named and built — MSI, ZIP, deb, tar.gz, image from `c99cd16`
* [x] 5 Linux 0.8.0 → 0.9.0 upgrade keeps everything — sandbox + **CI 93/0**
* [x] 6 Windows 0.8.0 → 0.9.0 upgrade — **CI 26/0** (`22f8500`)
* [x] 7 Sandboxes stay isolated — two `--home` sandboxes 6/0, M08 guard self-test 26/0 (2026-12-08)
* [x] 8 Migration failure paths safe (Linux)
* [x] 9 Rollback works (Linux deb); Windows leg open
* [x] 10 Reboot gap covered (simulated); real systemd reboot by owner open
* [x] 11 Mixed versions interoperate (Linux)
* [x] 12 MSI closes running processes — option D: running 0.8.0 core moved to `%LOCALAPPDATA%\OpTermix\legacy-core`, no prompt, terminals survive (CI)
* [x] 13 Hub upgrade drill (Linux)
* [ ] 14 Browser state survives — tab PASS; installed PWA open
* [x] 15 Repository rename redirects — web, git, API 301 checked (0.8.0 app button not clicked)
* [x] 16 CI green — all 6 workflows green on `22f8500`
* [x] 17 Docs complete
* [x] 18 Released and live — v0.9.0 Latest; chatagent.6dainas.cloud runs OpTermix Hub 0.9.0

**M09 Score: 15/18 gates PASS; open (owner only): 2 CasaOS tile screenshot, 3 tile/Start menu/PWA seen, 14 installed PWA; gate 10 real reboot**

## M10 — Android 📋 PLANNED
* [x] Static audit of Herdr Mobile 0.4.3 (M03)
* [ ] Client of the M08 Hub

## M11 — OpTermix Wear (Wear OS) 📋 PLANNED
## M12 — iOS 📋 PLANNED
## M13 — Customization ⚠️ PARTLY AVAILABLE (layouts, themes, mods in the engine)
## M14–M15 — Launch / commercial 📋 PLANNED

---

## 📌 Post-M09 backlog
* [x] One `ci.yml` with a changes filter (branch `feature/m09-closeout`)
* [x] Upstream sync to herdr-app 0.1.20 → v0.9.1 (PR #65)
* [ ] Remove `herdr-rea_default` Docker network after 0.9.0 is accepted (with OK)
* [x] Wordmark SVG (`design/brand/optermix-wordmark*.svg`, `optermix-logo.svg`)
* [ ] Domains and manual trademark searches (owner)
