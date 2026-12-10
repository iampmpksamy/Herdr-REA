# 📊 OpTermix (Herdr REA) — Weekly Report

> **Last updated:** 2026-12-09

---

## 📅 Week: 2026-12-06 → 2026-12-12 *(current)*

### Summary
M09 finished: OpTermix 0.9.0 released, the repository renamed to `iampmpksamy/OpTermix`, and the live CasaOS Hub upgraded to OpTermix Hub 0.9.0 (same hub id and fingerprint). The close-out (PR #64) merged the six CI workflows into one `ci.yml`, added wordmark SVGs and passed gate 7. Then upstream herdr-app 0.1.18–0.1.20 was synced and released as 0.9.1 (PR #65). The wiki was rewritten for OpTermix.

| Day | Work | Result |
|---|---|---|
| 12-08 | CI fixes: Windows lock test, image tag, runner disk, CRLF | `0f70939` ✅ |
| 12-08 | Advisories (serde_json), notices, Windows-only tests | `5d41867` ✅ |
| 12-08 | Artifact quota: failure-only uploads, 7-day retention | `b07d55a` ✅ |
| 12-08 | Linux upgrade harness in CI | 93 PASS / 0 FAIL ✅ |
| 12-08 | Gate 12 option D: move the running 0.8.0 core aside | Windows upgrade 26 PASS / 0 FAIL ✅ |
| 12-08 | Full-history secret scan | no secrets ✅ |
| 12-08 | PR #63 merged, **v0.9.0** published, repo renamed, GHCR `optermix-hub:0.9.0` | `a067c02` ✅ |
| 12-08 | Live Hub upgraded to 0.9.0 (backup before and after) | healthy, same hub id ✅ |
| 12-08 | Wiki rewritten (11 pages) | ✅ |
| 12-08 | PR #64 close-out: one `ci.yml`, wordmark SVGs, gate 7 (6/0), Start menu check (27/0) | `30f6ef4` ✅ |
| 12-08 | PR #65 upstream sync 0.1.20 (39 conflicts, markers kept), **v0.9.1** published | `968a3c9` ✅ |
| 12-09 | PR #66 logs, PR #67 SEC-08 (19 → 1 advisories), Project 8 cleaned up | `1fd13da` ✅ |
| 12-09 | M10 S0: Android skeleton, libghostty-vt via JNI and TEE key checked on the Tab A8 | `80fd4d5` ✅ |
| 12-09 | M10 S1–S3: Hub knows phones (P-256 signed requests, schema 3), reviewed | PR #68 draft, e2e 27/0 |
| 12-09 | M10 S4: web app screens for phones | browser test on Chrome, Firefox, WebKit ✅ |
| 12-09 | M10 S5: the Android app pairs on the owner's Tab A8 (sandbox Hub) | 2 device tests ✅ |
| 12-09 | M10 S6–S7: machines and a live terminal on the tablet; PR #68 merged | `8b3fc0e` ✅ |
| 12-09 | M10 S8: colours, Take control, typing on the tablet | PR #69, device test ✅ |
| 12-09 | M10 S9: Needs You on the tablet, Mark seen | PR #69, device test ✅ |
| 12-09 | M10 S9b: the agent's words on the card; notifications on the tablet | PR #69, device test ✅ |
| 12-09 | M10 S10: two panes, direct typing, hardware keys, rotation | PR #69, device test ✅ |
| 12-09 | M10 S11: security pass, idle data use measured, accessible keys | PR #69, device test ✅ |
| 12-09 | PR #69 merged (S8–S11). M10 S12: release 0.10.0 prepared, Hub upgrade drill 24/24, signed APK | release/0.10.0 |
| 12-09 | Design canvas → OpTermix - UI/UX v1, checked against the code; 3 faults found and fixed | PR #70 |
| 12-10 | Canvas restored to the UI/UX v1 design; Android app redone to it; device tests 8 pass | PR #70 |
| 12-10 | PR #70 merged; v0.10.0 published; live Hub on 0.10.0; app on the owner's tablet paired with it | v0.10.0 |
| 12-10 | 0.11.0 work: QR pairing, sync page, Get the apps, desktop welcome choice; a test run removed the tablet's paired app (fixed: debug package) | PR (0.11.0 features) |
| 12-10 | PR #72 merged; v0.11.0 published; live Hub on 0.11.0; the owner's phone is Android 10, 32-bit: support decided for the next version | v0.11.0 |
| 12-10 | Android 10 and 32-bit ARM support, tested on the owner's Galaxy J8 over Wi-Fi adb: the 32-bit engine crash, a lost Take control press and a threading fault found and fixed | PR (Android 10) |
| 12-10 | The owner scanned the live Hub's QR code with the tablet: it works. Found there: the web app's pages did not scroll (Approve device below the window); fixed, with a browser test that turns the wheel itself | PR #74 |
| 12-10 | PRs #73 and #74 merged; v0.12.0 published; live Hub on 0.12.0; phone (Android 10) and tablet both paired by QR scan by the owner | v0.12.0 |

### Risks
- Actions minutes when the repo returns to private (owner switches visibility).
- Network flakes (Codeberg 504) during release builds: re-run only the failed job.
- Host disk space.

### Next week
- Owner-only M09 gates: 2 CasaOS tile screenshot, 3 Start menu/PWA seen, 14 installed PWA, 10 real reboot.
- Repo back to private; remove `herdr-rea_default` network after OK.
- M10: S12 release (signed APK, Hub 0.10.0, live Hub upgrade), with the owner's OK.

---

## 📅 Week: 2026-11-29 → 2026-12-05

### Summary
M09 rename to OpTermix: name chosen and checked, rename plan written with owner decisions, then slices S1–S10 built and an upgrade harness written. A full regression ran on `96c5fa8`. Linux sandbox upgrade 0.8.0 → 0.9.0 passed locally.

| Work | Commit | Status |
|---|---|---|
| Name check + M09 plan | `0f2a017` | ✅ |
| Brand assets | `e401a98` | ✅ |
| S1 identity + name-check | `3f49e75` | ✅ |
| S2 home move + pinned tag | `9eee7a8` | ✅ |
| S3/S4 autostart + package rename | `3376789` | ✅ |
| S5 desktop text | `3559f31` | ✅ |
| S6/S9 web, PWA, assets | `dcc6e91` | ✅ |
| Integration + regression | `96c5fa8`, `afefe93` | ✅ |
| S8 upgrade harness | `8a860f4` | ✅ |
| Dependency advisories | `f84bb71` | ✅ |

---

## 📅 Week: 2026-11-22 → 2026-11-28

### Summary
Milestones M01–M08 completed and released in quick succession: Windows app, desktop UX, SSH, coding agents, reliability, native Linux, the secure self-hosted web app and the unified ecosystem Hub. The live CasaOS Hub was upgraded to 0.8.0.

| Release | Date | Highlights |
|---|---|---|
| v0.3.0 | 11-24 | SSH & multi-machine |
| v0.4.0 | 11-24 | Coding agents |
| v0.5.0 | 11-24 | Reliability |
| v0.6.0 | 11-25 | Native Linux desktop, packages (PR #1) |
| v0.7.0 | 11-28 | Secure web app + self-hosted gateway (PR #2) |
| v0.8.0 | 11-28 | Unified ecosystem Hub (PR #62), live Hub upgraded |
