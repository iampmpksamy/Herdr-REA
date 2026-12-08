# OpTermix — master roadmap

## Current reconciliation — 2026-12-05

The product is being renamed from Herdr REA to **OpTermix** (M09, version 0.9.0). M08 is on <!-- name-check: keep (the former product name) -->
`main` and tagged v0.8.0 ([MILESTONE-08-RELEASE.md](MILESTONE-08-RELEASE.md)). M09 runs on
`feature/m09-optermix` with the owner's decisions of 2026-11-29
([MILESTONE-09-PLAN.md](MILESTONE-09-PLAN.md), [M09-NAME-CHECK.md](M09-NAME-CHECK.md)). M09 status:
**in progress, not released**. Committed locally: S1 identity module and old-name check, S2 the
settings-folder move and pinned key tag, S3 autostart replacement and S4 binary and package
names (one commit), S5 desktop text, S6 web text, PWA and brand assets (with S9). Written but not
committed: S7 Hub image and CasaOS (its gates were held back by the host's disk guard), S10
docs and S12 ids for M10+ ([android/RESERVED-IDS.md](android/RESERVED-IDS.md)). Open: S8 upgrade
test harness (gates 5–14), S11 CI workflows, S13 release,
repository rename (to `iampmpksamy/OpTermix`, by the person) and the live Hub upgrade. No M09 gate
is recorded as PASS yet.

## Reconciliation — 2026-11-26

Renumbered for M08. Milestone 08 is now the **unified ecosystem Hub** (Windows, Linux and the
web as clients of one self-hosted Hub). Android moves to M09 and iOS to M10; customization and
launch move up by one. The brief for M08 forbids building an independent Android app while
Windows, Linux and the web remain disconnected. M06 and M07 are both still **PARTIAL**
([MILESTONE-06-07-CLOSURE.md](MILESTONE-06-07-CLOSURE.md)). M08 runs on
`feature/m08-unified-ecosystem`, stacked on PR #2; plan and gates in
[MILESTONE-08-PLAN.md](MILESTONE-08-PLAN.md) (0/30 PASS).

## Reconciliation — 2026-11-24

M04's narrower coding-agent release and M05's reliability work are present at baseline
`bd9c4c1`. Their published release/CI claims are recorded in the cumulative log; remote
verification is currently blocked. M05 has open closure gates in
[MILESTONE-05-CLOSURE-REPORT.md](MILESTONE-05-CLOSURE-REPORT.md).
M06 is **PARTIAL** on `feature/m06-linux-desktop`: native Linux build and runtime verified, release gates open;
[MILESTONE-06-PLAN.md](MILESTONE-06-PLAN.md) records actual progress.
The broader original M04 orchestration requirements remain open in
[ADVANCED-ORCHESTRATION-BACKLOG.md](ADVANCED-ORCHESTRATION-BACKLOG.md); the Delegate dialog
does not complete them. Historical milestone rows below are retained for traceability.

Source: the person's roadmap (`reference/ChatGPT - Chat & Prompt/App Roadmap Planning.md`), adjusted
to what Milestone 01 established: OpTermix tracks the herdr-app source and herdr-core runtime, so
most later milestones are about verification, packaging and OpTermix-specific additions (as mods
where possible), not rewriting the app.

| Milestone | Goal | Status |
|---|---|---|
| 00 Reference analysis | Inventory, evidence matrix | Done (in M01) |
| **01 Windows app** | Native app, terminals, splits, SSH, agents, Files/Changes, persistence, MSI | **Built and tested; uninstall/DPI/reboot checks pending** |
| **02 Full desktop UX** | Files operations, editor, Git stage/commit/discard, workspace search, palette/keys, Settings Shortcuts/About (0.2.0) | **Built and tested locally; remote file writes, DPI, uninstall and live chord tests pending** |
| **03 SSH & multi-machine** | Remote editor save, remote file ops (trash), remote Git/search, machine diagnostics, GitHub release check, Windows CI, Android static audit, protocol docs (0.3.0) | **Built and tested locally (remote writes in `/tmp` fixtures); push, live reconnect, Android dynamic, DPI, uninstall pending** |
| **04 Coding agents** | "No status" for agents that don't report, detection that tells broken commands apart, first message per agent (OpenCode `--prompt`, Antigravity `-i`), Delegate dialog with agent-enforced limits; real-agent tests for Claude Code, Codex, OpenCode, Antigravity (0.4.0) | **Built and tested locally; remote delegation, Copilot CLI and MSI install check pending** |
| **05 Reliability** | Lost-program report after core restarts (reboot, sign-out, core stop/crash) with the core's reason; window crash/close keeps programs (tested); scripted upstream sync (`e7c0296` → `2d1464e`); pipe-safe control commands (0.5.0) | **Built and tested locally; real reboot, uninstall, DPI and live SSH reconnect pending** |
| **06 Linux** | Native Linux desktop, packages, security fixes (0.6.0) | **PARTIAL: PR #1 merged (`d6b308c`) and tagged v0.6.0; the GitHub release is a draft with Windows assets only; logged-in desktop and reboot checks open — see MILESTONE-06-07-CLOSURE.md** |
| **07 Self-hosted web** | Authenticated gateway to herdr-core (`hc connect`), Angular PWA, SSH machines, Files/Git, agents, Docker Compose, backup/restore (0.7.0) | **PARTIAL: 17/25 gates; PR #2 open, not merged; v0.7.0 not tagged — see MILESTONE-07-PLAN.md and MILESTONE-06-07-CLOSURE.md** |
| **08 Unified ecosystem Hub** | The M07 gateway extended into the Hub: device pairing (Ed25519), outbound desktop connector, machine registry, workspace sync with each core's `herdr-app` document as authority, controller leases (`rea.control`), real-time events, agents and Needs You across machines, shared preferences, FigCraft web UI (0.8.0) | **Tagged v0.8.0 (on `main`); gate record in MILESTONE-08-RELEASE.md and MILESTONE-08-PLAN.md** |
| **09 Rename to OpTermix** | Herdr REA becomes **OpTermix — One Terminal. Infinite Agents. Anywhere.** (0.9.0; name chosen 2026-11-29 after [M09-NAME-CHECK.md](M09-NAME-CHECK.md); the manual EUIPO, WIPO and India trademark searches are still open). App and window titles, the web app and PWA, installers (MSI UpgradeCode kept so 0.x upgrades in place; deb `optermix` replaces the old package), binary names (`optermix`, `optermix-connector`, `optermix-hub`), Linux app id `optermix`, the settings folder moved once to `~/.config/optermix` with a pinned key tag, autostart entries rewritten, Hub image `optermix-hub` under the same CasaOS app id, brand assets (#44E5AE / #0B111A), docs ([MIGRATION-GUIDE.md](MIGRATION-GUIDE.md)); the repository becomes `iampmpksamy/OpTermix` after the release commit. Kept: core sessions, key-store item names, the CasaOS app id and data, `REA_*`/`HERDR_*` variables, protocol names and the internal `HERDR REA` upstream-sync markers. Must land before any store release, because Android/Wear package ids are permanent once published | **In progress on `feature/m09-optermix`: S1–S6 and S9 committed locally; S7, S10 and S12 written, not committed; S8, S11 and S13 open; 0/18 gates PASS — see MILESTONE-09-PLAN.md** <!-- name-check: keep (the former product name, in the M09 row) --> |
| 10 Android | Static audit of `Herdr Mobile 0.4.3` done in M03 ([android/](android/ANDROID-XAPK-AUDIT.md)); client design in [android/FUTURE-ANDROID-ARCHITECTURE.md](android/FUTURE-ANDROID-ARCHITECTURE.md), to be revised as a client of the M08 Hub (`/api/v2` reserves mobile device pairing and bearer auth). Adds the Hub credential for non-browser apps (phone, watch), which M08 does not have (its device keys are for desktop connectors; browsers use cookies). Ids reserved in M09: `applicationId` `com.optermix.app`, App Links on `optermix.app`, scheme `optermix://` ([android/RESERVED-IDS.md](android/RESERVED-IDS.md)); domains and trademark searches first | Designed; needs SDK/emulator; after M09 |
| 11 OpTermix Wear (Wear OS) | Galaxy Watch6 Classic LTE as the test device (`reference/ChatGPT - Chat & Prompt/Android Wearable App - OpTermix .md`): a standalone Wear OS app (Kotlin, Compose for Wear OS) that talks to the Hub directly; Needs You on the wrist with Approve/Deny only when the agent lists them (never "Always"); agent status and quota arcs as edge complications (ranged value) usable on any compatible watch face, plus Tiles and an optional OpTermix watch face (Watch Face Format); voice prompt into a terminal only with control taken and a confirm step, never queued offline; content-free push. Needs a new Hub usage feed: a status-line script on each desktop forwards Claude Code `rate_limits.five_hour/seven_day` (Pro/Max only, refreshed on events or `refreshInterval`) through the connector; Codex/Antigravity/OpenCode sources still to be verified. Play Store: 12 testers × 14 days closed test for a new personal account. Same `applicationId` as the phone app (`com.optermix.app`, same signing key; [android/RESERVED-IDS.md](android/RESERVED-IDS.md)) | Planned; after M10 |
| 12 iOS | Native iOS client of the Hub | Planned; after Wear |
| 13 Customization | Layouts, themes, mods (already supported by the engine) | Partly available |
| 14–15 Launch / commercial | Signing, store listings, distribution, pricing, licensing review (each customer uses their own AI subscription; no account sharing) | Planned |

Numbering history: until 2026-11-26 Android and iOS were milestones 08–09, customization 10 and
launch 11–12. On 2026-11-27 the OpTermix rebrand became 09 (before any store release), Android 10,
OpTermix Wear 11 (new), iOS 12, customization 13 and launch 14–15.

## Upstream sync rule

Every OpTermix change to the herdr-app source is marked `HERDR REA` in code (the marker keeps its original spelling). To update: diff against the pinned upstream
commit, re-apply the marked changes on the new upstream commit, rebuild, re-run TEST-REPORT §1–9.
