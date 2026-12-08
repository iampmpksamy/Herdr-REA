# 📊 OpTermix (Herdr REA) — Weekly Report

> **Last updated:** 2026-12-08

---

## 📅 Week: 2026-12-06 → 2026-12-12 *(current)*

### Summary
Draft PR #63 (M09, 0.9.0) went through repeated CI rounds. Every code test is green; the new Linux upgrade test passes completely (93/0). The Windows upgrade test now installs 0.8.0, runs a Hub and pairs, but the 0.9.0 MSI waits during the upgrade. Actions minutes ran out on the private repo, so the owner made the repository public to finish CI.

| Day | Work | Result |
|---|---|---|
| 12-08 | CI fixes: Windows lock test, image tag, runner disk, CRLF | `0f70939` ✅ |
| 12-08 | Advisories (serde_json), notices, Windows-only tests | `5d41867` ✅ |
| 12-08 | Artifact quota: failure-only uploads, 7-day retention | `b07d55a` ✅ |
| 12-08 | Linux upgrade harness in CI | 93 PASS / 0 FAIL ✅ |
| 12-08 | Windows upgrade harness: ARP, Hub, diagnostics, timeouts | 0.9.0 MSI wait found |
| 12-08 | Gate 12 option D: move the running 0.8.0 core aside | Windows upgrade 26 PASS / 0 FAIL ✅ |
| 12-08 | All 6 CI workflows green on `22f8500` | ✅ |
| 12-08 | Full-history secret scan | no secrets ✅ |

### Risks
- Windows "files in use" prompt during upgrade while the 0.8.0 core runs (gate 12).
- Actions minutes when the repo returns to private.
- Host disk (~11 GB free).

### Next week
- Fix gate 12 after the owner's choice, all CI green, merge + v0.9.0, repo rename, live Hub upgrade.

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
