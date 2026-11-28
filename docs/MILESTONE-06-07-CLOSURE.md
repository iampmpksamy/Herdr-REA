# Milestones 06 and 07 — release-dependency reconciliation for M08

2026-11-26. Branch `feature/m08-unified-ecosystem` at `e996580`. This is M08 Phase 0 (brief
lines 201-290) and the evidence for M08 gates 1 and 2 (brief lines 1215-1217).

**Verdict: M06 and M07 are both still PARTIAL.** M08 continues on an isolated branch and does not
hide these dependencies (section 10).

Nothing was built, tested, pushed, merged or published for this document. No herdr-core was
contacted. Sources: read-only `git`, `gh`, `docker inspect` and `docker logs` on 2026-11-26, plus one
read-only status request to the deployed gateway (`GET /api/v1/setup`, section 3); the read-only M08
audit of the same day (seven areas, each claim re-checked by a separate verifier, whose
corrections are applied here); the M06/M07 documents; the code at `e996580`. Test counts are
historical unless a row says otherwise.

- Brief: `/DATA/Storage/Developer-FastSSD/Herdr-REA/reference/ChatGPT - Chat & Prompt/MILESTONE-08-MASTER-DEVELOPMENT-PROMPT.md`
- Build log: `/DATA/Storage/Developer-FastSSD/Herdr-REA/build-activity.log`

## Starting point

| Item | Value |
|---|---|
| M08 branch | `feature/m08-unified-ecosystem` at `e996580`; local only |
| `e996580` | `f28944c` (PR #2 head) plus the 7 deployment fixes that were uncommitted on 2026-11-24. Committed 2026-11-26 on `feature/m07-web-gateway`; **not pushed** |
| Ahead of `origin/main` | 12 commits (`76f4834` … `f28944c`, `e996580`); merge base `72ff8b9` |
| `origin/main` | `d6b308c` = PR #1 merge = tag v0.6.0. No `gateway/`, `web/` or `deployment/` |

## 1. Repository reconciliation

| Checkout | Path | Branch | HEAD | Uncommitted / untracked | Remote state | Notes |
|---|---|---|---|---|---|---|
| Linux app (main checkout) | `~/herdr-rea-linux/app` | `feature/m08-unified-ecosystem` | `e996580` | no changes to tracked files; untracked: only the new M08 documents in `docs/` (this file, `ECOSYSTEM-GAP-AUDIT.md`, `SYNC-FEATURE-PARITY.md`) | M08 branch not on `origin`. `feature/m07-web-gateway` = `e996580`, 1 ahead of `origin` `f28944c`. `feature/m06-linux-desktop` = `origin` `ce9e62a`. Remotes: `origin` (GitHub, private), `upstream` (push disabled), `windows-copy` (the `/DATA` checkout) | The only complete copy of M07 plus the deployment fixes. Holds the stale `dist/linux` (row 5) |
| Dependency worktree | `~/herdr-rea-linux/deps-wt` | `fix/desktop-security-deps` | `d6b308c` | ` M Cargo.lock` (+34/−43); no commit on the branch | branch never pushed (GitHub API 404); tracks `origin/main` | Worktree of the app repository. Lockfile never built, tested or run through CI (section 7) |
| Windows-side checkout | `/DATA/Storage/Developer-FastSSD/Herdr-REA/app` | `feature/m06-linux-desktop` (no upstream set) | `ac9739a` | `?? website/` (9 files, 1.5 MB), `?? docs/WEBSITE-CHECK-22.md` | `ac9739a` is an ancestor of `origin/main`: 14 commits behind `d6b308c`, 13 behind `origin/feature/m06-linux-desktop`, 23 behind `origin/feature/m07-web-gateway`. Local `main` `bd9c4c1` (v0.5.0), 16 behind. Every branch is on `origin` except `backup/m02-unsanitized-local` `cc6b712` | Stale and pre-M07: no `gateway/`, `web/`, `deployment/` or M07 docs. `website/` and `WEBSITE-CHECK-22.md` are a mis-targeted Craft Anything copy of GitHub's website (`WEBSITE-CHECK-22.md:1-5`; NOT_APPLICABLE, build log:4095). Not M08 input. `cc6b712` stays local (`docs/GITHUB-WORKFLOW.md:11`). Leave untouched |
| v0.6.0 Linux release set | `~/herdr-rea-linux/release/v0.6.0/linux` | not a git checkout | — | — | from `ci-linux` run 45477605479 (PR #1 head `ce9e62a`); `../linux-artifact.zip` is that artifact (70,549,791 B) | Manifest `source_commit` `b787985` (PR merge ref). Trees of `b787985`, `d6b308c` and `v0.6.0` are all `148998a`. **The set to publish.** `.deb` 28,522,444 B `56ac76f5…`; `.tar.gz` 42,219,378 B `a41a939d…`; `runtime_acceptance: NOT_RUN` |
| Stale Linux packages | `~/herdr-rea-linux/app/dist/linux` | gitignored (`.gitignore:2`) | — | — | — | Manifest `source_commit` `a1f58d8` (tree `948700b`), before `ce9e62a`: the binary lacks static Geist Medium, SemiBold and Bold. `.deb` `27381041…`, `.tar.gz` `9f07b7dd…`. **Do not publish.** These are the packages hashed and lifecycle-tested in `docs/MILESTONE-06-TEST-REPORT.md:157-177` |

## 2. Tags, pull requests, releases and CI

### Tags (`git ls-remote origin`)

| Tag | Object | Commit | Release |
|---|---|---|---|
| v0.5.0 | annotated `98d2f02` | `bd9c4c1` | Latest |
| v0.6.0 | annotated `57d5f94` | `d6b308c` | Draft |
| v0.7.0 | — | — | does not exist |

### Pull requests

| PR | State | Head | Notes |
|---|---|---|---|
| #1 M06 | MERGED 2026-11-24T20:41:27Z | `ce9e62a` → merge `d6b308c` | — |
| #2 M07 | OPEN, not draft, MERGEABLE, `mergeStateStatus` UNSTABLE, no review decision | `f28944c` | Local `e996580` not pushed. Two unfixed P2 review findings (section 5.1). `main` is not protected, so red `ci-linux` makes the PR UNSTABLE, not BLOCKED |

### Releases

| Release | State | Assets |
|---|---|---|
| Herdr REA 0.6.0 (v0.6.0) | DRAFT, target `d6b308c`, not published. GitHub shows `createdAt` 2026-11-24T20:41:39Z, which is the tag date (tagger time of `57d5f94`); the draft itself was made at 2026-11-24T21:27:54Z by the job below | Windows only: `HerdrREA-0.6.0-x64.msi` 23,670,784 B; `HerdrREA-0.6.0-x64.zip` 33,036,133 B; `SHA256SUMS.txt` 3,341 B (Windows entries); `build-manifest.json` 1,090 B (x86_64-pc-windows-msvc, `signed: false`, built 2026-11-24T21:27:36Z). Created by `release-windows` run 45485693819 (job 138790171951, `--draft`). Body: "Unsigned Windows x64 build". No Linux `.deb` or `.tar.gz` |
| Herdr REA 0.5.0 (v0.5.0) | Latest | — |
| 0.4.0, 0.3.0 | published | — |

### CI runs

All runs are from 2026-11-24. Results are historical (CI logs, read on 2026-11-26).

| Run | Workflow | Ref | Conclusion | Detail |
|---|---|---|---|---|
| 45483807117 | ci-linux | PR #2 `f28944c` | failure | job 138763703055: 567 passed, 5 failed (the known five), 2 ignored; packages built, `SHA256SUMS: OK`, artifact 70,547,933 B |
| 45483807127 | ci-web | PR #2 `f28944c` | success | web-gateway job 138763703058: gateway 20 unit, e2e 52/52, Playwright 10 passed + 2 skipped (Chrome, Firefox, WebKit); self-host-image job 138763703616 |
| 45483807133 | ci-windows | PR #2 `f28944c` | success | job 138763703189: 514 passed, 5 failed, 1 ignored; green only through the allow-list in `.github/workflows/ci-windows.yml:72-80` |
| 45483807208 | security-check | PR #2 `f28944c` | success | secrets-and-files job 138763703443; dependencies job 138763704139: cargo-audit 0.23.0, gateway 142 crates clean (blocking), desktop "19 vulnerabilities found" turned into a warning (`.github/workflows/security-check.yml:57-61`) |
| 45483420524 | ci-linux | push `main` `d6b308c` | failure | job 138762329724: the same 5 tests, 567/5/2. **`main` is red on Linux.** Artifact 70,571,515 B, expires 2027-02-22 |
| 45483420488 | ci-windows | push `main` `d6b308c` | success | job 138762329640: 514/5/1 |
| 45483420757 | security-check | push `main` `d6b308c` | success | job 138762331546: cargo-audit 0.21.2 failed to load the database ("unsupported CVSS version: 4.0") and scanned nothing; the step only warns (`origin/main:.github/workflows/security-check.yml:53-54`) |
| 45477605479 | ci-linux | PR #1 `ce9e62a` | failure (the known five) | artifact 70,549,791 B = the `release/v0.6.0/linux` set; expires 2027-02-22 |
| 45477606221, 45477605835 | ci-windows, security-check | PR #1 `ce9e62a` | success | basis for merging PR #1 |
| 45477994771, 45477994696, 45477994832, 45477994880 | ci-linux, ci-web, ci-windows, security-check | PR #2 `c53e28b` | failure, success, success, success | the runs the M07 documents cite (`docs/MILESTONE-07-TEST-REPORT.md:54`) |
| 45485693819 | release-windows | v0.6.0 `d6b308c`, workflow_dispatch | success | built the 0.6.0 MSI and ZIP and created the draft |
| — | — | `e996580` | none | not pushed |

The five known failures are headless GPUI layout assertions: `terminal::tests::each_terminal_keeps_its_find_bar_inside_its_own_pane`,
`find_bar_chevrons_step_older_up_and_newer_down`,
`shipped_find_binding_opens_search_but_ctrl_f_reaches_the_program`,
`window::tests::fitted_popups_use_their_rendered_size_at_the_window_edge` and
`popup_at_right_edge_snaps_inside`. Linux runs them with no allow-list
(`.github/workflows/ci-linux.yml:47`).

## 3. Deployment

| Item | Value | Evidence |
|---|---|---|
| Container | `herdr-rea-gateway` (CasaOS app and compose project `herdr-rea`) | `docker inspect` |
| Image | `herdr-rea-gateway:0.7.0-uid1000`, `sha256:4eb541d363ca48d5abbd8bafe7c4ae3899b3f6170e8664184335bce05dd7226d`, created 2026-11-25 03:55:19 IST. Local build; not pushed to any registry (the digest `docker images --digests` lists is the local image id) | `docker images`; build log:4174 |
| Source of the image | The `feature/m07-web-gateway` working tree with the 7 then-uncommitted changes. Those changes are exactly `e996580` | `e996580` commit message; build log:4162-4163, 4172-4174 |
| Previous image (rollback) | `sha256:13536add8283…`, tags `herdr-rea-gateway:0.7.0` and `:0.7.0-uid1000-prev`, created 2026-11-25 01:14 IST. Kept | `docker images`; build log:4174 |
| Compose source | `/var/lib/6dainas-os/apps/herdr-rea/docker-compose.yml` (root, 0600, 15,494 B; `.bak` 15,151 B). Repo copy: `deployment/casaos/docker-compose.yml` (in `e996580`) | Not compared byte for byte: the installed file is root-only and CasaOS adds its own fields |
| Runtime | running, healthy, 0 restarts, started 2026-11-24T22:25:47Z; user `rea`; read-only root; `cap_drop: ALL`; `127.0.0.1:8792 → 8787` | `docker inspect` |
| Core | Its own core session `herdr-rea-web` inside the container (`deployment/casaos/docker-compose.yml:22`). The desktop and the web share no core today | `docker inspect` env |
| Public access | `https://chatagent.6dainas.cloud` through the Cloudflare Tunnel; `REA_GW_ORIGINS` is that origin. Protected only by the owner password; Cloudflare Access not added. Not re-checked today | build log:4164, 4167 |
| Owner account | **Exists.** A read-only `GET http://127.0.0.1:8792/api/v1/setup` returned `{"needs_setup":false}` at 2026-11-25T23:14Z (2026-11-26 IST). That value is false only when the `owner` table has a row (`gateway/src/api.rs:129-131`, `gateway/src/auth.rs:124-127`). `/DATA/AppData/herdr-rea/data` has no `setup-token` file, and the code removes it only once an owner exists (`gateway/src/auth.rs:134,159`). The token line in the container log (`REA_GW_LOG_SETUP_TOKEN=1`, `deployment/casaos/docker-compose.yml:23`; `gateway/src/main.rs:107-115`) was written once at start-up, 2026-11-24T22:25:47Z, and stays in the log. It does not show the current state, and the logged token no longer works (`gateway/src/auth.rs:145-147`). An earlier reading of "no owner yet" (lead, 2026-11-26) rested on that log line. Who created the owner, and when, was not checked. The data folder was last changed at 2026-11-24T22:26:50Z, which fits the token file being removed then (inference) | `curl` of the setup status; `ls`/`stat` of the data folder; `docker logs` (4 lines) |
| Environment not in the repo | The running container has an `OPENAI_API_KEY` variable that `deployment/casaos/docker-compose.yml` does not set (probably added through CasaOS; not checked) | `docker inspect` (names only) |
| Version string | Logs "herdr-rea-gateway 0.7.0", the same as PR #2, although the code is `e996580` | `docker logs` (audit) |

Brief rule (line 228): do not overwrite the working deployment with an older GitHub revision.
GitHub has only `f28944c`. A rebuild from it would drop the CasaOS file, the uid image tag,
`default_sni` and setup-token logging.

## 4. Milestone 06 gates

Sources: `docs/MILESTONE-06-PLAN.md:10-31` (original) and `:48-56` (update 2026-11-24). The plan's
count (`:33`: 15 PASS, 1 PARTIAL, 3 BLOCKED, 1 NOT STARTED) was never restated after the update.
Test results are historical (M06 report, 2026-11-24). "Current" is this review's reading.

| # | Gate | Plan → update | Current | What remains | Who |
|---|---|---|---|---|---|
| 1 | Real Linux ELF release build | PASS | PASS | none (the tag tree was also built by CI, runs 45477605479 and 45483420524) | — |
| 2 | Native application launch | PASS (headless Xvfb and Weston, `TEST-REPORT:45-50`) | PASS | launch in a logged-in desktop session | person provides the session; agent runs |
| 3 | Real local terminal | PASS (19/19 + 4 shells) | PASS | none | — |
| 4 | Real remote SSH connection | PASS (disposable sshd) | PASS | SSH agent forwarding NOT RUN (`TEST-REPORT:114`); optional | agent |
| 5 | Live clipboard | PASS on X11; Wayland not measured | PASS (X11 only) | Wayland clipboard with an independent client (`TEST-REPORT:74`) | person (session); agent runs |
| 6 | Native Files and Git panels | PASS | PASS | "Open containing folder" not exercised (`TEST-REPORT:82-83`) | person (desktop session) |
| 7 | Workspace and layout persistence | PASS | PASS | none | — |
| 8 | Agent launch and status | PASS | PASS | Delegate dialog live NOT RUN (`TEST-REPORT:126`) | agent |
| 9 | Terminal lifecycle and lost programs | PASS (8/8) | PASS | real OS reboot/logout with a running program (`TEST-REPORT:135`), on this host, one heavy job at a time (build log:4152) | person approves the reboot |
| 10 | Unix socket isolation | PASS | PASS | none | — |
| 11 | X11 and Wayland | PASS (headless compositors) | PASS (headless only) | logged-in GNOME/KDE: dock grouping, GPU CPU use, fractional scaling (`PLAN:43-44`) | person |
| 12 | Native visual validation | PARTIAL (0.963 / 0.915) → 0.973 / 0.919 with `ce9e62a` (`PLAN:55` gives 0.973; 0.919 is in `MILESTONE-07-TEST-REPORT.md:16`) | PARTIAL | `ce9e62a` is in v0.6.0. Decide whether 0.973 closes the gate; check on a real GPU desktop | person decides |
| 13 | Genuine Debian package | PASS | PASS | none | — |
| 14 | Genuine portable archive | PASS | PASS | none | — |
| 15 | Clean install and uninstall | PASS (29/29; upgrade 28/28, `TEST-REPORT:171-177`) | PASS, on `a1f58d8` packages only | re-run `scripts/m06-package-test.sh` on the `release/v0.6.0/linux` set (`runtime_acceptance: NOT_RUN`) | agent (capped, one heavy job) |
| 16 | Windows regression | BLOCKED → PASS on `ci-windows` (`PLAN:52`) | PASS (CI only) | manual checks never done: About screen and lost-program wording (`PLAN:40-42`); install/uninstall of the draft 0.6.0 MSI | person provides a reachable, logged-in Windows host and approval; agent runs |
| 17 | Linux CI | BLOCKED → ran; red on the 5 known tests (`PLAN:53`); no label given | PARTIAL | red on `main` and PR #2. Decide: fix or allow-list the 5 tests (`MILESTONE-06-HANDOFF.md:50`) | person decides; agent implements |
| 18 | Security CI | BLOCKED → "Passed, but its dependency audit was ineffective (cargo-audit 0.21.2); fixed on `feature/m07-web-gateway`" (`PLAN:54`) | PARTIAL | fix `e6d0057` is only on the unmerged M07 branch; `main` still runs 0.21.2, which scans nothing. Closes with the PR #2 merge | person (merge) |
| 19 | Documentation and evidence | PASS | PASS, with drift | `MILESTONE-06-HANDOFF.md` and `MASTER-ROADMAP.md` are stale (section 6) | agent |
| 20 | Approved release publication | NOT STARTED → merged and tagged, not published (`PLAN:56`) | PARTIAL | attach the `release/v0.6.0/linux` set; merge or rename the two `SHA256SUMS.txt`; replace the Windows-only body with an unsigned notice for both platforms; publish | agent prepares; person approves |

This reading: **16 PASS, 4 PARTIAL (12, 17, 18, 20)**, none BLOCKED or NOT STARTED. M06 stays
PARTIAL.

Brief Phase 0.3 (lines 254-267) maps onto this table: logged-in desktop tests → gates 2, 5, 6,
11; reboot and logout → 9; DPI scaling → 11; Linux CI failures → 17; installer lifecycle → 15
and 16; unsigned disclosure → 20.

## 5. Milestone 07 gates

Gate, status and evidence are copied from `docs/MILESTONE-07-PLAN.md:13-37`. The last two columns
are the 2026-11-26 check. All M07 test results are historical (M07 report, 2026-11-24).

| # | Gate | Status | Evidence (plan) | Check and remaining work | Who |
|---|---|---|---|---|---|
| 1 | M06 mandatory release dependencies | **PARTIAL** | PR #1 merged (`d6b308c`) after CI on its final head (Windows 514/5/1 = baseline; Linux 567/5 known/2; security pass); **v0.6.0 tagged**; GitHub release/artifacts not published; logged-in desktop and OS reboot not done | Still PARTIAL. A Windows-only draft now exists (run 45485693819); the plan does not mention it. Remaining: M06 gates 2, 5, 6, 9, 11, 12, 15 (lifecycle re-run on the tag packages), 16, 17, 18, 20 (section 4) | person and agent |
| 2 | Real web frontend built | PASS | Angular 22 production build | ci-web 45483807127 | — |
| 3 | Gateway built and running | PASS | 20 unit tests; runs against herdr-core 0.1.22 | Production runs `e996580`, not the PR head | — |
| 4 | Secure first-run setup | PASS | one-time local token; e2e | `e996580` adds opt-in token logging (`gateway/src/main.rs:107-115`): off in self-host (`deployment/self-host/compose.yaml:24`, `.env.example:12`), on in CasaOS (`deployment/casaos/docker-compose.yml:23`). No test covers it | agent: add a test |
| 5 | Authentication and session revocation | PASS | e2e (incl. open terminal closed on revoke) | — | — |
| 6 | Real local terminal in the browser | PASS | Chrome + Firefox, keyboard input | WebKit also passed (`docs/MILESTONE-07-TEST-REPORT.md:35`) | — |
| 7 | Real SSH remote terminal | PASS | disposable sshd; 20/20 | Local evidence only; ci-web does not run `ssh-e2e` | — |
| 8 | Persistence after browser closure | PASS | same pid after close/reload | — | — |
| 9 | Reconnect without command replay | PASS | effect-checked (runs.txt = 1) | — | — |
| 10 | Spaces, tabs and workspace management | PARTIAL | tabs/split/palette VERIFIED; spaces shown from desktop labels, not editable | Build space create, rename, reorder and delete from the browser. The gateway has no spaces route (`gateway/src/api.rs:52-77`). Overlaps M08 shared-workspace work | agent |
| 11 | Files operations | PARTIAL | list/preview/create/rename/duplicate/trash/copy path VERIFIED; upload/download not built | Build authorized upload and download inside the existing root confinement, with size limits and tests | agent |
| 12 | Git Changes and explicit commits | PASS | status/diff/stage/commit in browsers; worktree list (create not in web) | Worktree creation from the browser (brief line 277). Unfixed P2: conflicted files vanish from Changes (section 5.1) | agent |
| 13 | Accurate coding-agent integration | PASS | Claude Code working → done + reply; blocked states; registry ids only | Local evidence only (agents-e2e 9/9) | — |
| 14 | Cross-device session policy | PARTIAL | controller/observer/take VERIFIED across browser clients; desktop+browser on one core documented, not tested | Test desktop and browser on one shared core. Today they cannot meet: production uses its own container core (`herdr-rea-web`). The control lease lives only in gateway memory (`gateway/src/ws.rs:36`); the desktop attaches without `observe` (`src/hc.rs:494-497`). This is M08 gate 17 work | agent |
| 15 | Desktop browser responsive layout | PASS | 1366×768 … 2560×1440, no overflow | — | — |
| 16 | Mobile and tablet browser layout | PARTIAL | emulation only (360×800 … 1024×768); no real devices | Real iPhone/Safari, Android phone, tablet | person (devices) |
| 17 | PWA installation and safe caching | PARTIAL | manifest + service worker; no API/terminal/file data cached (verified after logout); install prompt not exercised | The service worker registered over real TLS on the public domain (build log:4165). Remaining: install prompt and an installed-PWA run on a real device | person (device) |
| 18 | Docker Compose deployment | PASS | hardened container; 52/52 e2e against it | Unfixed P2: `REA_PORT` versus `REA_GW_ORIGINS` (section 5.1) | agent |
| 19 | Backup and restore | PASS | loss → restore → owner signs in, workspace back | Local drill; no JSON evidence file | — |
| 20 | Security and negative testing | PASS | security report; 0 open critical/high in the gateway | W2 (desktop advisories) open (section 7). `MILESTONE-07-SECURITY-REPORT.md:35` is wrong about quinn | — |
| 21 | Windows regression | PASS | `ci-windows` on this branch (`c53e28b`): 514 passed / 5 known / 1 ignored = baseline | Same on `f28944c` (run 45483807133). Green only through the allow-list | — |
| 22 | Linux regression | PASS | 567/5 known/2 on this branch; mods, Python, delegate green | The same result keeps `ci-linux` red (gate 23) | — |
| 23 | Required CI workflows passing | PARTIAL | PR #2 at `c53e28b`: ci-web PASS (gateway 20, e2e 52/52, browsers 10 in Chrome/Firefox/WebKit, image + compose smoke), ci-windows PASS, security-check PASS; ci-linux red only on the 5 known headless tests (not allow-listed, by decision) | Still red on `f28944c` (45483807117) and on `main` (45483420524). `e996580` has no CI. Remaining: the fix-or-allow-list decision, its change, then push `e996580` and re-run | person decides and approves the push; agent implements |
| 24 | Architecture and user documentation | PASS | this set of documents | Stale statements in section 6 | agent |
| 25 | Verified v0.7.0 release artifacts | NOT STARTED | waits for gates 1, 21, 23 and approval | Desktop `Cargo.toml:13` is still 0.6.0 (`gateway/Cargo.toml:3` and `web/package.json:3` are 0.7.0). No Linux release workflow (`.github/workflows/` has ci-linux, ci-web, ci-windows, release-windows, security-check). No image in a registry. Needs the PR #2 merge first | person approves; agent builds |

Count unchanged: **17 PASS, 7 PARTIAL, 1 NOT STARTED** (`docs/MILESTONE-07-PLAN.md:39`; recount
matches). M07 stays PARTIAL. The working deployment does not close any gate (brief line 288).

### 5.1 Unfixed review findings on PR #2

Automated review (`chatgpt-codex-connector`, 2026-11-24), both P2, both still present at `e996580`:

| Comment | Location | Problem | Fix |
|---|---|---|---|
| 4685948541 | `gateway/src/workspace.rs:178-193` | `git_status` parses only porcelain-v2 `1 `, `2 ` and `? ` records. Unmerged `u ` records (merge or rebase conflicts) are dropped. If the conflicts are the only changes, Changes reports a clean tree | Parse `u ` records and show them as conflicted |
| 4685948526 | `deployment/self-host/compose.yaml:18,20` | The published port follows `REA_PORT`, but the default `REA_GW_ORIGINS` stays at `:8787`. Changing only the port makes setup and sign-in fail with `bad_origin` | Derive the default origins from `REA_PORT`, or require both |

## 6. Stale and contradicting statements

| # | Statement | Where | Fact (2026-11-26) |
|---|---|---|---|
| 1 | M06 "PR #1 open; not tagged or published" | `MASTER-ROADMAP.md:28` | merged as `d6b308c`, tagged v0.6.0, Windows-only draft release |
| 2 | M07 "16/25 gates … branch not pushed" | `MASTER-ROADMAP.md:29` | 17/25; pushed; PR #2 open |
| 3 | The next milestone is Android | `MASTER-ROADMAP.md:30`; `MILESTONE-07-HANDOFF.md:43-44` | M08 is the unified ecosystem (brief). The roadmap needs re-planning |
| 4 | Release candidates are in `dist/linux` | `MILESTONE-06-HANDOFF.md:14` | built from `a1f58d8`; publish `release/v0.6.0/linux` |
| 5 | "Push … and open a PR (not done)" | `MILESTONE-06-HANDOFF.md:30` | done |
| 6 | "(local; not pushed)"; "No tag, push or publication" | `MILESTONE-06-PLAN.md:4,6` | superseded by the update table at `:48-56` |
| 7 | Package hashes `27381041…`, `9f07b7dd…` | `MILESTONE-06-TEST-REPORT.md:161-162` | these are the `a1f58d8` packages; the tag set is `56ac76f5…`, `a41a939d…` |
| 8 | Linux files "from CI or `dist/linux`" | `MILESTONE-07-HANDOFF.md:28` | only the CI set matches the tag; the handoff also omits the existing draft |
| 9 | WebKit in the backlog | `MILESTONE-07-HANDOFF.md:37` | WebKit 10/10 passed (`MILESTONE-07-TEST-REPORT.md:35`) |
| 10 | "Needs the person" goes from item 2 to item 4 | `MILESTONE-07-HANDOFF.md:30-31` | numbering error |
| 11 | "MSI/ZIP 0.6.0 build" not done | `MILESTONE-07-TEST-REPORT.md:18` | built by run 45485693819 (2026-11-24T21:27:36Z) |
| 12 | Open: publish a release with the Linux packages "(and a Windows MSI/ZIP built by `release-windows`)" | `MILESTONE-07-PLAN.md:44-45` | the MSI/ZIP are built (run 45485693819) and already in the draft; the plan does not mention the draft |
| 13 | v0.7.0 needs "PR #1 merged, v0.6.0 tagged" | `MILESTONE-07-RELEASE.md:3` | both done; the open dependency is publishing v0.6.0 |
| 14 | Security CI "fixed" | `MILESTONE-06-PLAN.md:54`; `MILESTONE-07-SECURITY-REPORT.md:34` | fixed only on the M07 branch; `main` still pins cargo-audit 0.21.2 (`origin/main:.github/workflows/security-check.yml:53-54`) |
| 15 | quinn-proto/quinn-udp "not compiled on Linux" | `MILESTONE-07-SECURITY-REPORT.md:35` | not compiled on any target (`http3` never enabled); 6 of the 19 advisories are lockfile-only |
| 16 | CI results at `c53e28b` | `MILESTONE-07-PLAN.md:33,35`; `MILESTONE-07-TEST-REPORT.md:54` | PR head is `f28944c` (same results); local head `e996580` has no CI |
| 17 | Web columns tested in "Chrome 158 and Playwright Firefox" | `WEB-FEATURE-PARITY.md:5` | row `:33` and CI include WebKit |
| 18 | Gate 16 PASS | `MILESTONE-06-PLAN.md:52` | CI only; the manual checks at `:40-42` were never done |

## 7. Desktop dependency advisories

cargo-audit 0.23.0 (the only copy on the host; it reads CVSS 4.0 advisories). Advisory database
commit `1d328b6` (2026-11-24, 1,566 advisories), not refreshed, so later advisories are not
covered. Run by the M08 audit on 2026-11-26 with `--no-fetch --stale --no-yanked`; no build.

| Lockfile | Crates | Vulnerabilities | Warnings |
|---|---|---|---|
| Desktop `Cargo.lock` at `e996580` (identical to `d6b308c` and v0.6.0, sha256 `12201fde…`) | 991 | 19 | 32 (11 unmaintained, 21 unsound) |
| Desktop `Cargo.lock` in `deps-wt` (uncommitted) | 990 | **1** | 20 (11 unmaintained, 9 heapless 0.9.3 unsound) |
| `gateway/Cargo.lock` | 142 | 0 | 0 |
| v0.5.0 `Cargo.lock` (the Latest release) | 991 | 19 | 32 |

The 19 vulnerabilities and what `deps-wt` does:

| Crate (current) | Advisories | Compiled into the app? | In `deps-wt` |
|---|---|---|---|
| rsa 0.10.0-rc.18 | RUSTSEC-2023-0071 (Marvin) | yes, Windows and Linux | **open** (below) |
| crypto-bigint 0.7.5 | RUSTSEC-2026-0387 | yes | fixed, 0.7.11 |
| ctutils 0.4.2 | RUSTSEC-2026-0385 | yes | fixed, 0.4.8 |
| rustls 0.23.43 | RUSTSEC-2026-0285, -0346, -0348, -0349 | yes (mod fetch and WebSocket in gpui-shell). -0348 does not apply: the `brotli` feature is off | fixed, 0.23.46 |
| rustls-webpki 0.103.15 | RUSTSEC-2026-0382 | yes | fixed, 0.103.17 |
| url 2.5.8 | RUSTSEC-2026-0592 | yes | fixed, 2.5.9 |
| zstd 0.13.3, zstd-safe 7.2.4, zstd-sys 2.0.16 | RUSTSEC-2026-0391, -0398, -0403, -0410 | yes (the mod zlib module). -0410 is titled as a WebAssembly allocator issue; not applicable to native builds (inference from the title) | fixed, 0.13.6 / 7.4.2 / 2.2.0+zstd.1.6.0 (bundled C libzstd 1.5.7 → 1.6.0) |
| quinn-proto 0.11.17 | RUSTSEC-2026-0338, -0340, -0343, -0523, -0524 | no: lockfile only | bumped, 0.11.19 |
| quinn-udp 0.5.15 | RUSTSEC-2026-0538 | no: lockfile only | bumped, 0.5.16 |

The `deps-wt` diff also removes windows-sys 0.60.2, moves several Windows-only links to
windows-sys 0.59.0 and 0.48.0, and moves tempfile's getrandom from 0.4.3 to 0.3.4. It applies
cleanly to M07 (same base lockfile). heapless 0.9.4, which clears the 9 unsound warnings, is
compatible but not included.

Validation state: **never validated.** The Linux build stopped mid-compile when the host froze
(`~/herdr-rea-linux/deps-build.log`, 493 lines, no `Finished`; build log:4144, 4150, 4153). No
tests ran. The branch was never pushed, so Windows CI never ran, although several changes affect
only Windows.

### RUSTSEC-2023-0071 (rsa through llrt_crypto)

- Path: herdr-app → gpui-shell (default feature `quickjs`) → quickjs-jit-stdlib (longbridge/quickjs-jit rev `605da48`) → llrt_crypto (awslabs/llrt rev `7b95c82`, feature `crypto-rust`) → rsa 0.10.0-rc.18. Identical for Linux and Windows. The Linux 0.6.0 binary in the `release/v0.6.0/linux` tarball (not yet shipped: the release is a Windows-only draft) and the local Windows 0.5.0 stage executable (not a downloaded release asset) both contain it.
- Reach: only a mod can reach it, through the global `crypto.subtle` (`decrypt`, `sign`, `unwrapKey`). No herdr-app source file and no shipped default mod uses `crypto`. llrt's RSA-OAEP decrypt is unblinded. There is no network-facing decryption endpoint, and mods are already trusted code (`docs/mods.md:27`).
- Verdict: **built in but dormant.** Low practical risk. This is a judgement; it was not tested.
- Why a lockfile update cannot fix it: llrt_crypto at `7b95c82` asks for rsa feature `sha2`, which no longer exists from rc.20. Cargo stops at rc.19, which is unpatched (patched: ≥ 0.10.0).
- Fix path: `[patch]` llrt_crypto to upstream llrt commit `98d7c001` (2026-11-09, RustCrypto rc → stable, rsa "0.10"). **Not yet applied.** A newer quickjs-jit-stdlib does not help: longbridge/quickjs-jit main still asks for rsa 0.10.0-rc.19 with `rsa/sha2`. Precedent: `Cargo.toml:99-100` patches quickjs-jit-runtime with a vendored copy.
- Caveats: nobody has checked that the patch compiles. Cargo does not accept a patch that points to the same source it replaces, so in practice the patch points at a vendored copy or a fork. It moves the RustCrypto stack used by mod webcrypto (p256, p384, p521, ecdsa) from rc to stable, so it needs a webcrypto regression test in the mod checks on both platforms.

The CI desktop audit only warns (`.github/workflows/security-check.yml:57-61`). Making it
blocking after the RSA fix is a separate decision.

## 8. Items that require the person

| Item | Why the person | Agent part |
|---|---|---|
| Push `e996580` to `feature/m07-web-gateway` | push approval; makes PR #2 match production (build log:4168, 4176) | read the CI runs afterwards |
| Review and merge PR #2 | merge approval | fix the two P2 findings and implement the CI decision first |
| Publish v0.6.0 (Linux set from `release/v0.6.0/linux` plus the Windows draft assets, unsigned) | publication approval (brief line 267) | upload, merged checksums, notes, verify the uploaded files |
| Ship v0.6.0 with the 19 advisories, or wait for the `deps-wt` lockfile and rebuild | decision | rebuild and CI if chosen |
| Version and release v0.7.0 | approval | version bump, artifacts, Linux release workflow |
| Push `fix/desktop-security-deps` | push approval | commit locally; capped build and tests; read Windows CI after the push |
| Fix or allow-list the 5 headless GPUI tests on Linux | decision (`MILESTONE-06-HANDOFF.md:50`) | implement |
| Accept CI-only Windows regression for M06 gate 16, or require the manual checks | decision | — |
| RSA: patch or vendor llrt_crypto, or wait for upstream | decision | implement and test |
| Cloudflare Access in front of the public gateway | account access and decision (build log:4167) | document |
| Re-plan the roadmap (Android is no longer M08) | decision | update `MASTER-ROADMAP.md` |
| Confirm that the owner account on the deployed gateway is the person's own (the gateway reports that an owner exists; section 3) | only the person knows whether they created it | — |
| Logged-in Ubuntu desktop session: launch, Wayland clipboard, "Open containing folder", dock grouping, GPU CPU use, fractional scaling, visual check | needs the person's session (M06 gates 2, 5, 6, 11, 12) | run the checks in that session |
| Real reboot/logout with a running program | permission; on this host, one heavy job at a time (brief line 952; build log:4152) | run and record |
| Logged-in Windows machine: About screen, lost-program wording, draft 0.6.0 MSI install/uninstall | a reachable Windows host and approval (M06 gate 16) | run and record |
| Real devices: iPhone/Safari, Android phone, tablet; installed PWA | hardware (M07 gates 16, 17) | test plan and recording |
| GitHub Project 8 and Wiki | write access ("no authorization to write to GitHub", `MILESTONE-06-HANDOFF.md:37`; still "not updated", `MILESTONE-07-HANDOFF.md:32`) | draft the text |

Agent-only work (normal review applies): M07 gates 4 (test), 10, 11, 12 (worktree creation and
the `u ` records), 14, 18 (origins default) and 24; M06 gates 4 (optional SSH agent forwarding), 8
and 15; the documentation fixes in section 6; a local commit plus a capped build and test of
`deps-wt`.

## 9. M08 gates 1 and 2

| Gate | Status | Why | To reach PASS |
|---|---|---|---|
| 1 M06 and M07 mandatory release dependencies reconciled | PARTIAL | Every dependency is identified here with its owner. Not closed: v0.6.0 unpublished, PR #2 unmerged, `ci-linux` red, `deps-wt` unvalidated, person-gated acceptance open | `deps-wt` lockfile committed, built and tested, with Linux and Windows CI; section 6 drift fixed; each person-gated item done or explicitly accepted as open by the person |
| 2 Existing local source and deployment fixes preserved | PARTIAL | `e996580` holds all 7 deployment fixes and is in both `feature/m07-web-gateway` and the M08 branch. The running image was built from exactly those changes, and the previous image is kept. But `e996580` is local only, and the `deps-wt` lockfile is still an uncommitted working-tree change | commit the `deps-wt` lockfile on its branch; push `e996580` and the dependency branch after approval |

The brief's Phase 0.1 list (lines 219-226) is in `e996580`: uid-specific image tag
(`deployment/self-host/compose.yaml:15`), CasaOS single-tile app
(`deployment/casaos/docker-compose.yml`), Caddy LAN HTTPS fix
(`deployment/self-host/Caddyfile:5`, `default_sni`), first-owner setup (the CasaOS tip that points to
the logged token, `deployment/casaos/docker-compose.yml:90-92`), setup-token logging option
(`gateway/src/main.rs:107-115`) and gateway documentation (`docs/GATEWAY-ARCHITECTURE.md`).

## 10. Decision

M08 proceeds on the isolated branch `feature/m08-unified-ecosystem`, based on the M07 branch at
`e996580`, without hiding the dependencies above (brief line 290). Reasons: `main` has no
gateway, web or deployment code; production runs `e996580`; most open M06/M07 items wait for the
person, not for development.

Consequences:

- M08 is stacked on unmerged PR #2. Merge PR #2 first, then bring M08 onto `main`. Until then an M08 pull request either targets `feature/m07-web-gateway` or also shows M07's commits.
- Every M08 pull request shows `ci-linux` red until the 5-test decision is implemented. `main` is unprotected, so red CI does not block a merge. Read `ci-linux` by failure names, not by colour.
- Do not redeploy production from GitHub until `e996580` is pushed. Keep `sha256:13536add8283` for rollback.
- M08 does not mark M06 or M07 complete. Both stay PARTIAL until the gates in sections 4 and 5 change.
- A native Hub connection from the desktop should start from the `deps-wt` TLS versions (rustls ≥ 0.23.46, rustls-webpki ≥ 0.103.17). Device pairing must not use the mod runtime's `crypto.subtle` RSA.
- Homelab limits apply to all closure work (brief lines 941-952): one heavy job at a time, Cargo with at most two jobs, no VM, no reboot without permission.
