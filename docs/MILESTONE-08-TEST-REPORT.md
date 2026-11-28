# Milestone 08 test report

Written 2026-11-28 for the person and the lead. It covers branch `feature/m08-unified-ecosystem`
(draft PR #62, head `f6b4de8`) and the uncommitted S19 working tree. Nothing in this report is
committed yet; the lead commits. Corrected after a review of the four reports (18:13–18:37; see
`s19/reports/review.json`).

Related reports: [security report](MILESTONE-08-SECURITY-REPORT.md) ·
[release](MILESTONE-08-RELEASE.md) · [handoff](MILESTONE-08-HANDOFF.md) ·
[plan and gates](MILESTONE-08-PLAN.md).

All tests ran on this Linux homelab host (8 cores) or on GitHub-hosted runners. Times are India time
(+05:30) unless they end in `Z` (UTC). Every date below is 2026-11-28 unless another date is given.

## How to read this report

Each result carries one of these labels:

| Label | Meaning |
|---|---|
| **S19 run** | Newly executed today on this host by one of the S19 parts (security, performance or release). The count is copied from that part's evidence file, which is named next to it. |
| **Read now** | Newly executed by the writer of this report: read-only `gh` queries of PR #62's CI at 17:48:22–17:48:48 and one coverage-tool `grep` (17:53:28, repeated at 18:18:30 after review), saved in `s19/test-report/ci-pr62.json` (commands g1–g4). The CI jobs themselves ran on GitHub between 06:41:01Z and 07:11:04Z. |
| **Cited** | From an earlier slice and not re-run in S19. The date is the one recorded in that file. |

The writer of this report did not run any build, test suite, sandbox, Hub, core or GUI. (The
corrections after review ran a few read-only checks and one docs check in a sandbox device through
`heavy.sh`: `scripts/docs.test.ts` 4 pass, 0 fail; `bun scripts/docs.ts check` passes every M08
document and fails on 10 examples in older documents; see `s19/reports/review.json`.) Paths in
backticks are under `docs/evidence/m08/` unless they start with `docs/` or `scripts/`. Copies of the
raw S19 outputs, with paths redacted, are under `s19/security/raw/`. (After review, a scratchpad path,
a lower-case host name and `ls -l` owner columns that the first redaction missed were redacted at
18:23:51, and the S19 desktop screenshot was copied, prompt redacted, to
`shots/s19-s8-web-space-on-desktop.png`.) In the tables, `.../out/` is
short for `s19/security/raw/official/out/` and `.../logs/` for `s19/security/raw/official/logs/`.

## Summary

- **Gates:** 10 PASS, 19 PARTIAL, 1 BLOCKED, 0 FAILED, 0 NOT STARTED, of 30. The source is
  `s19/gates.json` (written 17:45:40); the table is in [MILESTONE-08-PLAN.md](MILESTONE-08-PLAN.md).
- **CI:** all 8 jobs of the 5 workflows pass on `f6b4de8` (Read now). No CI run has seen the S19
  changes yet.
- **Bugs found by testing and fixed in the working tree:**
  - S19-SEC-1: the Hub's machines view reported the wrong lease state.
  - S19-PERF-1: the Hub showed desktops online after a restart before their links were back.
  - S19-PERF-2: a web layout shift made a click miss.

  Each fix has tests.
- **One brief target is missed:** reconnection within 5 s. It was missed in two cases: after a 10 s
  outage (every full run; streams 5.5 s or more, and in full-run-fixed one link took 5.9 s), and
  after a Hub restart once the connector's backoff had grown (smoke scale, links 13–15 s).
- **One flaky check:** the TM-08 "4409 hijack" check failed once. It was then relaxed (it asserts
  `started` instead of `running`), and all 6 later passes used the relaxed check. Under the original
  check, review run 4 would have failed too. A race in the test was reproduced in that run; that
  this race caused the official failure is an inference, and gate 9's PASS rests on it.
- **Windows Hub unit tests:** 5 failures in the non-gating step. One is fixed but checked on Linux
  only; 4 are still open.
- **A host-safety incident:** S19-SEC-4. Test lines were written to the person's `~/.bash_history`.
- **Not run:** anything that needs Windows hardware, a real phone or tablet, a real agent provider or
  the person; the MSI and ZIP; and the items in [section 11](#11-what-was-not-run-and-why).

### Results at a glance

| Area | Result | Label | Evidence |
|---|---|---|---|
| Rust tests (protocol, connector, Hub) | all pass; the Hub is at 208 passed, 0 failed after the last fix | S19 run | `s19/security/runs.json`, `s19/release/tests.json` |
| Web unit tests | 129 of 129 | S19 run | `s19/release/tests.json` |
| Hub end-to-end suites (10) | all pass, except one check once: m08-connector 53/1, then 54/0 six times with the relaxed TM-08 check | S19 run | `s19/security/runs.json` |
| Desktop GUI suites (4) | 78 passed, 0 failed | S19 run | `s19/security/runs.json` |
| Playwright on this host | Chrome 19 passed (4 skipped, then run with the fixture: 4/4), plus 6/6; Firefox and Chrome 13/13 each on the fixed web | S19 run | `s19/security/runs.json`, `s19/performance/runs.json` |
| Security pass (31 threat rows) | 16 PASS (one with a flaky history; TM-17 re-evaluated after review), 13 PARTIAL, 2 accepted risks not signed | S19 run | `s19/security/tm-results.json` |
| Performance (brief Phase P) | 19 of 19 checks pass; the 5 s reconnection target is missed in two cases (after an outage; after a Hub restart with a grown backoff) | S19 run | `s19/performance/README.md` |
| Desktop headless suite at 0.8.0 | 617 passed, 5 failed (the known GPUI tests), 3 ignored | S19 run | `s19/release/linux-artifacts.json` |
| Linux packages, image, migration drill | pass | S19 run | `s19/release/` |
| CI on PR #62 | 8 of 8 jobs pass on `f6b4de8` | Read now | `s19/test-report/ci-pr62.json` |

## 1. Which code was tested

| Runs | Code | Evidence |
|---|---|---|
| Security: official run 13:11:24–13:50:31, review round 14:10:02–14:19:39 | `f6b4de8` plus the S19 security changes. The working-tree diff hash at the start was `6515f582…`. | `s19/security/runs.json` (`tree`, `review_tree`) |
| Performance: 14:26:39–16:24:42 | Release builds of `f6b4de8` (made with `git archive`), and a fixed Hub built at 15:01 from the working tree. The fixed Hub includes S19-PERF-1 and the TM-31 fix. | `s19/performance/runs.json` (`binaries`) |
| Release: 16:34:56–17:27 | `f6b4de8` plus every S19 change plus the 0.8.0 bump. The image is `f6b4de8` plus the bump only. | `s19/release/tests.json`, `s19/release/image.json` |

**Caveat: most end-to-end suites ran on older code.** The Hub end-to-end suites, the GUI suites and
most of the Playwright runs ran from 13:11 to 14:19. That was before three later changes:

- the S19-PERF-1 Hub change, about 15:00;
- the S19-PERF-2 web change, about 15:20;
- the 0.8.0 version bump, 16:32.

After S19-PERF-1 and S19-PERF-2, but before the bump, these ran (`s19/performance/runs.json`):

- the web unit tests (129/129, 15:20:39–15:20:52);
- five Playwright specs, `m08-sync`, `m08-lease`, `m08-inbox`, `m08-mobile` and `workspace`, with
  the fixed web build, 13/13 in Chrome and 13/13 in Firefox (15:27:47–15:30:02);
- the performance runs (full-run-fixed and full-run-review);
- the Hub unit tests (208/0) and the web unit tests again (16:21:47–16:22:48).

After all three changes, these ran (`s19/release/tests.json`, `s19/release/linux-artifacts.json`):

- protocol 145/161, Hub 208/0, web unit 129/129 and the production build, connector 210/216 and
  clippy (16:34:56–16:48:39);
- the desktop headless suite, 617 passed and the 5 known failures (16:49:47–16:52:53);
- the Linux packages, the image (with the bump only) and the drills.

Not re-run after any of the three: every Hub end-to-end suite, every GUI suite, and Playwright
`m08-answer`, `m08-machines`, `m08-pair`, `m08-prefs`, `m08-files` and `m08-security`. The suites
should be run again at the release commit (`s19/gates.json`, `caveats_on_pass`, corrected after
review).

## 2. Rust, web and script unit tests

All of these are **S19 runs**. The "Last before S19" column is **cited**.

| Suite | S19 result | When | Evidence | Last before S19 |
|---|---|---|---|---|
| rea-protocol, all features | 161 passed, 0 failed, 1 ignored (twice) | 13:11:24–13:11:26; 16:34:58–16:35:00 | `s19/security/runs.json`; `s19/release/tests.json` | |
| rea-protocol, default features | 145 passed, 0 failed | 16:34:56–16:34:58 | `s19/release/tests.json` | |
| Connector, default features | 210 passed, 0 failed, 4 ignored (twice) | 13:11:28–13:17:13; 16:36:21–16:42:21 | same two files | |
| Connector, `--features test-adapters` | 216 passed, 0 failed, 4 ignored (twice) | 13:17:13–13:23:34; 16:42:21–16:48:39 | same two files | |
| Connector sandbox tests: `sandbox_core`, `tls_hub`, `keystore` (Secret Service in a private session) | 1/0, 1/0, 2/0 | 13:33:51–13:33:55 | `s19/security/runs.json` | keystore 2/2, `s14/narrowing-review-fixes.json` (08:20:48–08:20:53) |
| Hub (gateway) | 207/0 before S19-PERF-1; 208/0 after it, three times | 13:23:34–13:23:58; 14:59:25–15:03:41; 16:21:47–16:22:48; 16:35:00–16:35:43 | `s19/security/runs.json`; `s19/performance/runs.json`; `s19/release/tests.json` | 206/206, `s14/narrowing-review-fixes.json` (08:13:05–08:13:56) |
| clippy `-D warnings`: protocol, connector (both feature sets), Hub | clean every time | with the runs above | same files | |
| Web unit tests (vitest, 18 files) | 126/126 before S19-PERF-2; 129/129 after it, three times | 13:33:55–13:34:02; 15:20:39–15:20:52; 16:21:47–16:22:48; 16:36:07–16:36:14 | `s19/security/raw/official/logs/web-unit.log`; `s19/performance/runs.json`; `s19/release/tests.json` | |
| Web production build | ok | 13:34:02–13:34:08; 16:36:14–16:36:20 | `s19/security/runs.json`; `s19/release/tests.json` | |
| `scripts/ecosystem.test.ts` (bun) | 31/0 | 13:34:08–13:34:10 | `s19/security/raw/official/logs/eco-unit.log` | |
| `scripts/changes.test.ts` and `files.test.ts` (bun) | 19/0 | 13:34:10–13:34:11 | `s19/security/raw/official/logs/bun-mods.log` | |
| cutproxy self-test | 8/0 | 13:33:49–13:33:51 | `s19/security/raw/official/logs/cutproxy-test.log` | |
| `scripts/test_linux_packaging.py` | 6 ran, OK, 1 skipped (Windows-only) | 16:36:20 | `s19/release/tests.json` | |
| Migration drill `scripts-test` (fake docker, no Docker calls) | 28/0, then 32/0 with 4 new guard checks | 17:02:28–17:02:29; 17:21:07–17:21:08 | `s19/release/scripts-test.json`; `s19/release/rerun/scripts-test.json` | 28/28, `s18/scripts-test.json` (2026-11-27 01:39:44) |
| Desktop headless suite: herdr-app 0.8.0, release build, in a sandbox device | 617 passed, 5 failed, 3 ignored. The 5 failures are the known, allow-listed GPUI tests (find bar and popup placement). The passes include the TM-17 decode test `mirror::tests::every_protocol_fixture_decodes_and_keeps_unknown_fields` (log line 154, copied into the evidence file after review). | 16:49:47–16:52:53 | `s19/release/linux-artifacts.json` (run 1, `tm17_decode_test`) | 617 passed, 5 failed (the same 5), 3 ignored, `lead/verify-s4-s5-s6-s9.json` (2026-11-26 15:19:27–15:22:23) |

### Cited, not re-run in S19

- **The other 11 mod test files in `scripts/*.test.ts`.** Their last full run is
  `s15/review-mod-tests.json` (2026-11-26 18:53:06–18:54:16):
  - agents 25, docs 4, machine-add 17, mod-storage 28, notes-media 6, palette 11, picker 7,
    settings 5, tabs 12 and worktree 31, all passed;
  - spaces 26 passed and 1 failed. That file says the failure happens only with the temporary folder
    inside the checkout, and that a rerun with the default folder gave 27/0.

  No CI workflow runs these bun tests. ci-linux runs only `scripts/delegate-plan.test.mjs` (9 pass,
  Read now).
- **Windows cross-compile checks (`xwin`)** of protocol, connector and Hub: last run in
  `s14/narrowing-review-fixes.json`. Protocol and Hub (with the Hub's clippy) last ran at
  08:14:23–08:15:32, after one fix; the connector (with its clippy) last ran at 08:10:19–08:11:01.
  CI built and tested natively on Windows on `f6b4de8` (section 9).

## 3. Hub end-to-end suites

These use a sandbox Hub, the real connector and the real core 0.1.22. They are **S19 runs** from the
official run (`s19/security/runs.json`, `suite_counts`). The "Last before S19" column is **cited**.

| Suite | S19 result | When | Last before S19 |
|---|---|---|---|
| `gateway/tests/m08-security.mjs` (new in S19) | 35 PASS, 1 OBSERVED, 1 INFO, 0 FAIL; the same again in the review round | 13:24:15–13:26:42; 14:10:03–14:12:30 | none (new) |
| `gateway/tests/m08-connector.mjs` | 53 passed, 1 failed (the TM-08 "4409 hijack" check). Follow-up 54/0. Review round 54/0 five times. The follow-up and the review round used the relaxed TM-08 check (see below). | 13:26:42–13:28:03; 13:49:11–13:50:31; 14:12:30–14:19:09 | 54/54, `s14/narrowing-review-fixes.json` (08:15:39–08:17:00) |
| `connector/tests/gateway_pairing.mjs` | 18/0 | 13:28:03–13:28:10 | 18/18, same file (08:17:00–08:17:06) |
| `gateway/tests/m08-pairing.mjs` | 72/0 | 13:28:10–13:28:39 | 72/72, same file (08:17:06–08:17:38) |
| `gateway/tests/m08-sync.mjs` | 47/0 | 13:28:39–13:29:40 | 47/47, same file (08:17:38–08:18:40) |
| m08-files with the Hub-SSH leg (one sshd fixture) | 50/0 | 13:29:40–13:30:21 | 50/50, same file (08:18:40–08:19:20) |
| m08-machines (sshd fixture) | 40/0 | 13:30:21–13:32:12 | 40/40, `s13/e2e.json` (2026-11-27 18:56:20–18:58:13) |
| m08-migrate | 14/0 | 13:32:12–13:32:20 | 14/14, `s14/narrowing-review-fixes.json` (08:19:20–08:19:29) |
| M07 gateway e2e | 53/0 | 13:32:20–13:33:27 | 53/53, same file (08:19:29–08:20:36) |
| `scripts/ci/connector-harness.mjs`, flow and survival phases, file key store | 31 PASS, 1 INFO | 13:33:27–13:33:49 | 34 PASS, 1 PENDING, 1 INFO, 1 SKIP, `s17/harness-linux-sandbox.json` (2026-11-26 21:17Z) |

### About the one failure

The m08-connector failure is test fault S19-SEC-3, in TM-08:

- The check required `ensure-running` to answer `running:true`.
- The hijacking daemon lives about 50 ms, and `ensure-running` polls every 50 ms.
- The check now asserts `started` and prints every condition.
- In review run 4, `running` was false while every other condition held, so the race is real.
- That this race caused the official failure is an inference. The official record did not say which
  condition failed.
- The follow-up and all five review runs used the relaxed check, so the six passes do not show that
  the original check would pass. Under the original check, the result is known for 8 runs: it failed
  in the official run and in review run 4, and held in the two dev runs and review runs 1, 2, 3
  and 5. The follow-up did not print `running`.
- Gate 9's PASS therefore rests on the inference that the official failure was the race
  (`s19/gates.json`, gate 9 and `caveats_on_pass`, corrected after review).

The source for all of this is `s19/security/findings.json` (S19-SEC-3).

### Figures from the official run

| Measure | Result | Evidence |
|---|---|---|
| 50-round take race | settle p50 51 ms, p95 52 ms | `s19/security/raw/official/out/m08-sync.json` |
| Workspace event after a create | 123 ms | same file |
| Workspace event after a rename | 145 ms | same file |
| 600 KB upload | 503 ms | `.../out/m08-files.json` |
| 600 KB download | 231 ms | `.../out/m08-files.json` |
| Revocation cutting the relayed stream | 4 ms | `.../out/harness.json` |

### Dev runs

Four dev runs took place between 13:00:41 and 13:48:35: three before the official run, and one
(the S19-SEC-3 diagnosis) between it and its follow-up. They are S19 runs, but they are not counted
as results. The first run of the new suite found S19-SEC-1 (28 PASS,
1 OBSERVED, 2 FAIL). The list is in `s19/security/findings.json`, `deviations`.

## 4. Desktop GUI suites

These use the release desktop on Xvfb, one GUI at a time. They are **S19 runs** from the official run
(`s19/security/runs.json`). The figures come from `s19/security/raw/official/out/<suite>.json`.

| Suite | S19 result | When | Figures | Last before S19 (cited) |
|---|---|---|---|---|
| S8 workspace sync | 18/0 | 13:36:31–13:41:54 | See below. | 18/18, `s14/narrowing-review-fixes.json` (08:24:31–08:30:57) |
| S10 control and continuity | 20/0 | 13:41:54–13:43:57 | See below. | 20/20, same file (08:30:57–08:33:01) |
| S11 agents and Needs You | 15/0 | 13:43:57–13:44:48 | Status propagation p50 3 ms, p95 27 ms, max 69 ms (n=160); 0 missing. | 15/15, `s11/e2e-gui.json` (2026-11-27 04:39:16Z–04:40:08Z) |
| S12 shared preferences | 25/0 | 13:44:48–13:45:45 | A theme from the web reaches `settings.json` at p50 12 ms, p95 14 ms, max 19 ms (20 samples). | 25/25, `s12/e2e-gui.json` (2026-11-27 09:31:47Z–09:32:35Z) |

S8 figures:
- A desktop rename reaches the web at p50 124 ms and p95 128 ms (event; 50 of 50), and is visible
  at p95 134 ms.
- In the other direction, a web rename reaches the desktop in 514 ms, a new space in 431 ms, a new
  tab in 519 ms and a split in 422 ms.
- 100 concurrent rounds: 61 had both edits applied, 39 showed a conflict, and none lost an edit
  silently.

S10 figures:
- A web take reaches the desktop ("watching") at p50 181 ms, p95 203 ms and max 440 ms (n=50).
- A desktop take demotes the web client at p95 5 ms.
- In the 50-round race there was exactly one holder in 50 of 50 rounds, with strictly increasing
  epochs.

**Cited, not re-run:** the S15 Ecosystem settings GUI (`scripts/ecosystem-gui.mjs`), last run in
`s15/review-gui-run.json` (2026-11-26 13:16:19Z–13:22:19Z, exit 0).

## 5. Browser tests (Playwright)

### On this host (S19 runs)

| Run | Browser | What | Result | When | Evidence |
|---|---|---|---|---|---|
| Security job B | Chrome | the default list, including the new `m08-security.spec.ts` | 19 passed, 4 skipped (the m08-machines SSH tests, which need the fixture) | 13:34:11–13:36:09 | `s19/security/raw/official/logs/web-playwright.log` |
| Security job B | Chrome | m08-machines with the sshd fixture | 4/4 | 13:36:09–13:36:28 | `.../logs/web-machines.log` |
| Security review | Chrome | m08-security, m08-sync, m08-inbox | 6/6 | 14:19:09–14:19:38 | `s19/security/runs.json` (`review_round`) |
| Performance, fixed web build | Chrome, then Firefox | m08-sync, m08-lease, m08-inbox, m08-mobile, workspace | 13/13 in each browser | 15:27:47–15:30:02 | `s19/performance/runs.json` |
| Performance | Firefox | the new timing spec against the old and the fixed web | old: fails (10 of 10 cold rounds flashed); fixed: passes | 15:25:50–15:27:29 | same file |
| Performance review | Firefox | a check of the moved runner, 5 rounds | 1 passed; 0 flashes, 0 missed clicks | 16:24:22–16:24:42 | same file |

**The second browser's panes are fast.** Over the rounds where the click opened the space
(`s19/performance/README.md`, `pane-timing/summary.json`):

| Browser | Cold (new context), p50 / p95 | Warm (same tab), p50 / p95 |
|---|---|---|
| Chrome, 20 rounds | 118 / 137 ms | 33 / 41 ms |
| Firefox, before the fix | 141–145 / 180–216 ms | 45–54 / 68–98 ms |

**The "Unplaced" flash (S19-PERF-2):**
- Before the fix, it showed in 100 of 100 instrumented Firefox cold rounds.
- After the fix, it showed in none: 0 of 60 plus 0 of 20 Firefox cold rounds, and 0 of 20 Chrome
  cold rounds.

### On CI (Read now)

In ci-web on `f6b4de8`, each engine (Chrome, Firefox and WebKit) had 13 passed and 8 skipped. That
makes 39 passed and 24 skipped (`s19/test-report/ci-pr62.json`).

The skipped specs are m08-answer, m08-files, m08-machines (4 tests), m08-pair and m08-prefs. They
need a sandbox desktop, a connector or an sshd fixture, and ci-web does not start those.

### The earlier CI Firefox failure (cited)

- **What failed:** run 46102454243, attempt 1, on `92ecf24`. In `m08-sync.spec.ts:72` the second
  browser showed 0 panes for 15 s.
- **How often:** Firefox failed 1 of the 6 recorded executions of that test. Chrome and WebKit passed
  6 of 6.
- **Most likely cause:** S19-PERF-2. This is an inference: the CI artifact kept only the first
  browser's page.

The source is `s19/performance/ci-firefox-m08-sync.json`.

### Not run on this host

- WebKit.
- Firefox for m08-answer, m08-files, m08-pair, m08-prefs, m08-machines and m08-security.
- `m08-security.spec.ts` in any browser but Chromium. It is Chromium-only by design.

## 6. Security pass (gate 28)

These are S19 runs, from `s19/security/tm-results.json` (`summary`). Every threat-table row was
tested on this host. Tests that need Windows were cited from CI.

| Row status | Rows | Which |
|---|---|---|
| PASS | 15 | TM-02, 04, 06, 07, 09, 10, 12, 13, 14, 15, 16, 17, 20, 27, 28 |
| PASS with a flaky history | 1 | TM-08 |
| PARTIAL | 13 | TM-01, 05, 11, 18, 19, 21, 22, 23, 24, 25, 26, 29, 31 |
| Accepted risk, owner sign-off not given | 2 | TM-03 (AR-1), TM-30 (AR-2, recorded as OBSERVED) |

TM-17 was PARTIAL in the file of 14:21:45. Its only gap was the desktop decode test, cited from CI;
that test ran on this host in the release part's desktop run (section 2), so it was re-evaluated to
PASS after review (`reevaluations` in `tm-results.json`).

Across the rows there are 408 newly executed test references (407 from the security part, 1 from
the release part) and 12 cited ones. Rows share some tests, so these are references, not distinct
tests.

### Measurements from `m08-security.mjs`

These come from `s19/security/m08-security.json` (13:24:15–13:26:42):

| Row | Result |
|---|---|
| TM-21: event storm | 50 terminals took 59,999 label writes in 60 s (1000 a second), with 0 errors. Hub memory went from 44 MB to a peak of 49 MB. The core's probe answered at p95 34 ms (n=60). A stale client got a "resync gap" instead of a growing queue. |
| TM-22: connector killed | After a SIGKILL of the connector, the lease entry stayed. It was cleared 30,319 ms after the machine came back online. |
| TM-11: kill switch | The machine went offline in 341 ms. |
| TM-26: secret scan | 88 files (1,044 KiB) and a full database dump were scanned for 21 secret forms. There were 0 hits. |

### Findings

| Id | Kind | What was wrong | Outcome |
|---|---|---|---|
| S19-SEC-1 | Product bug (TM-31), low, latent | The Machines view said "Enforced" for a desktop whose app cannot enforce the lease. | Fixed; a unit test and an e2e check. |
| S19-SEC-2 | Test fault (TM-14) | A Hub unit test panicked on a CRLF checkout, which is what the Windows runner has. | Fixed; checked on Linux only. |
| S19-SEC-3 | Test race (TM-08) | The 4409 check required `running:true`. | Now requires `started` and prints every condition; the race was reproduced in the review. |
| S19-SEC-4 | Host-safety incident, medium | The sandbox Hub's shells used the person's HOME and appended test lines to `~/.bash_history`, which has exactly 500 lines. | `HISTFILE=` in the neutral shell, and the snapshot now records the file's size and mtime. The person still has to be told. |
| S19-SEC-5 | Test fault (TM-02) | The static pattern missed path-qualified certificate-verifier code. | Fixed. A self-test of 8 bypass forms and 2 safe lines runs first. |
| S19-SEC-6 | Test gap (TM-13) | Not every Origin form was sent to every route. | Fixed: 12 probes, each exactly 403; both controls 101. |
| S19-SEC-7 | Test fault (TM-30) | The OBSERVED record ignored its own predicate. | Fixed. |

The source is `s19/security/findings.json`; the review's outcomes are in `s19/security/review.json`.

## 7. Performance and reliability (brief Phase P)

`scripts/m08/s19-perf.mjs` ran at full scale. It is an S19 run, from `s19/performance/README.md` and
`s19/performance/runs.json`.

**The setup:**
- 3 clients: Node stand-ins for browser tabs.
- Desktop A: the release window on Xvfb.
- Desktop B: no window.
- The Hub core.
- 10 spaces and 20 terminals, 14 of them fake agents.
- A 50 MiB output burst, then about 45 MiB of paced output.
- Network cuts and a Hub restart.

No run was scaled down, and heavy.sh's watchdog never stopped a job.

| Run | When | Hub | Result | Peak 1-min load | Lowest free memory |
|---|---|---|---|---|---|
| full-run | 14:49:30–14:59:03 | built from `f6b4de8` | 18 checks passed, 0 failed | 7.94 | 11 308 MiB |
| full-run-fixed | 15:30:28–15:40:01 | fixed Hub | 19/19 | 4.74 | 12 069 MiB |
| full-run-review | 16:09:46–16:21:18 | fixed Hub, updated harness | 19 of 19 checks pass; 3 of 4 reconnection targets met; exit 1 | 4.60 | 12 204 MiB |

### Brief targets

| Brief target | Result | Evidence |
|---|---|---|
| Connected metadata updates within 1 s at p95 | **Met.** A desktop rename reaches the web at p95 128 ms (S8). Workspace events arrive 123 ms after a create and 145 ms after a rename. | `.../out/s8-e2e.json`, `.../out/m08-sync.json` |
| Agent status within 1 s | **Met.** p95 is 10 ms at baseline (n=1254), 174 ms during the burst and 11 ms during sustained output, with none missing (full-run-fixed). The review run gave 9 / 144 / 11 ms. The S11 GUI gave p95 27 ms. | `s19/performance/README.md`; `.../out/s11-e2e.json` |
| Reconnection within 5 s | **Missed in two cases:** after a 10 s outage (every full run; streams 5.5 s or more, and in full-run-fixed one link took 5.9 s), and after a Hub restart once the connector's backoff had grown (smoke scale, links 13–15 s). See the per-case table below. | `s19/performance/README.md` (Phase P table) |
| No duplicated metadata records | **Met where tested.** A resume gives exactly the missed events with no duplicate, and a repeated `op_id` returns the stored result and writes nothing (m08-sync 47/0). S8: 100 concurrent rounds, 0 silent losses. | `.../out/m08-sync.json`, `.../out/s8-e2e.json` |
| No terminal-input replay | **Met where tested.** m08-sync "reload keeps the program, nothing replayed" passed in Chrome and Firefox; S10 passed 20/0; TM-27 showed an observer's input never reaches the PTY. The counted form of TM-23 is not written. | sections 3–6 |
| Bounded event buffering | **Met in the storm.** A stale client gets a resync instead of an unbounded queue (TM-21). | `s19/security/m08-security.json` |
| No unbounded memory growth | **Met.** Hub memory went from 44 MB to 49 MB in the 60 s storm. In full-run-fixed, the Hub's peak RSS was 42.8 MiB (full-run 41.6, full-run-review 42.2; baseline p50 36.5 MiB). | same; `s19/performance/README.md` |

How the 5 s reconnection target fared, case by case:

| Case | Result |
|---|---|
| Link resets | Met: links back within 1.2 s, streams within 1.6 s. |
| Client-path resets | Met: back within 0.7 s. |
| Hub restart at full scale | Met in all three full runs: links back within 0.8 s and streams within 1.2 s of the moment the restarted Hub answered (review run: links 0.5 and 0.6 s). |
| 10 s outage | **Missed in every run.** The streams came back 5.53–5.55 s after the network did (review run; the links took 4.8 and 5.0 s). In full-run-fixed, desktop B's link took 5.9 s and its 3 streams were not back when measured 8.9 s after `up`. |
| Hub restart after the connector's backoff had grown | **Missed** in smoke-scale runs: links took 13.1–15.3 s and streams up to 30.2 s. |

**Other figures** (from `s19/performance/README.md`):
- The 50 MiB burst ran at 17.7–30.2 MiB/s per watcher, and every byte was delivered
  (full-run-fixed).
- Hub CPU was 1 % at baseline (full-run-fixed) and 30 % over the exact burst window (full-run-review).
- The cores used 65–67 % over the same burst window (full-run-review).
- The desktop window used 1 % when idle, but 64 % while agents were "working" (full-run-review
  controls). Of that, 61 % was software rendering (llvmpipe), because Xvfb has no GPU.

**Bugs found and fixed** (`s19/performance/fixes.json`):
- **S19-PERF-1 (Hub):** after a restart, the Hub said desktops were online about 0.44 s in, before
  their links were back.
  - Before the fix the harness check failed (`restart-fix/control-run.json`); after it, it passed
    (`restart-fix/fixed-run.json`, full-run-fixed and full-run-review).
  - The gateway suite then passed 208/0.
- **S19-PERF-2 (web):** a split's new terminal flashed as "Unplaced" for 123–267 ms in other
  browsers. That moved the list under the pointer.
  - The fix waits 1.5 s before listing a terminal as Unplaced.
  - It has 3 new unit tests (129/129).

## 8. Release and packaging checks

These are S19 runs, from `s19/release/`.

- **Versions:** the Hub reports `herdr-rea-gateway 0.8.0` (`tests.json`, 16:36:07). The app reports
  "herdr-app 0.8.0 (Herdr REA)" and the connector 0.8.0 (`linux-artifacts.json`).
- **Linux packages, run 2** (17:18:27–17:19:03, `linux-artifacts.json`):
  - All 15 steps exited 0.
  - The manifest lists 31 files, with 0 mismatches in the TAR.GZ or the DEB.
  - The check that the packaged app is the release build passed.
  - The run-1 packages are superseded: they shipped a test build of the app. A negative check on
    them at 17:18:12 confirmed it.
  - SHA-256 of the new files: TAR.GZ `49f79bbb…`, DEB `469bd378…`, manifest `0843c12f…`.
- **Image:** `herdr-rea-gateway:0.8.0-s19-uid1000` was built at 16:56:12–17:00:56. It is
  `f6b4de8` plus the version bump only, and it reports 0.8.0 (`image.json`).
- **Migration drill:**

  | Shape | First run | Re-run |
  |---|---|---|
  | casaos | 44 PASS, 0 FAIL, 1 NOTE (17:01:19–17:01:40) | the same (17:21:21–17:21:39) |
  | selfhost | 42 PASS, 0 FAIL, 1 NOTE (17:01:56–17:02:16) | the same (17:21:39–17:21:59) |

  The first runs are in `drill-casaos.json` and `drill-selfhost.json`, the re-runs in
  `rerun/drill-*.json`. The cited S18 drill had 43/0/2 notes and 41/0/2 notes (`s18/drill-casaos.json`
  and `s18/drill-selfhost.json`, 2026-11-26 18:45:02–18:46:17). Both have 45 steps: the S18 NOTE
  "the version the new image reports" (0.7.0 then) became a passing check (0.8.0).
- **Not produced:** the 0.8.0 MSI and ZIP. They come only from a `release-windows.yml` dispatch
  (`ci.json`).

## 9. CI on PR #62 (Read now)

Queried at 17:48:22–17:48:48. The head is `f6b4de8`; the PR is open and a draft. No newer runs
exist. The details are in `s19/test-report/ci-pr62.json`.

| Workflow (run) | Job | Result | What it ran |
|---|---|---|---|
| security-check (46117738428) | secrets-and-files | pass | No keys or tokens in git history; no forbidden tracked files. |
| | dependencies | pass | `cargo audit` 0.23.0: the Hub (155 crates), the connector (196) and the protocol (55) have 0 vulnerabilities; the connector has 3 allowed "unmaintained" warnings. The desktop lockfile has 19, reported as a warning (known). `npm audit`: 0. |
| ci-connector (46117738375) | Linux | pass | Protocol 306 passed, 1 ignored. Connector 209 passed, 4 ignored. Harness 35 PASS, 1 INFO, 1 SKIP. |
| | Windows | pass | Protocol 306 passed, 1 ignored. Connector 170 passed, 3 ignored (`windows.rs` 13 passed and 1 ignored, `impostor_hub` 12, `malicious_hub` 18, `pairing` 8, `rotation` 3). Harness with the Windows-built Hub: 39 PASS, 2 INFO. The non-gating Hub unit step: 188 passed, 5 failed. |
| ci-web (46117738327) | web-gateway | pass | Hub 206/0. M07 e2e 53 pass, 0 fail. Web unit 126 tests in 18 files. Playwright 39 passed, 24 skipped. |
| | self-host-image | pass | Docker build and compose: healthy, user `rea`, published on 127.0.0.1 only. |
| ci-linux (46117738364) | ubuntu | pass | Desktop 617 passed, 5 failed (5 of 5 allow-listed), 3 ignored. Node 9/9. Python 9 OK, and 6 OK with 1 skipped. Connector release build. 0.6.0 DEB, TAR.GZ and manifest: `sha256sum -c` OK, connector inside. **Caveat:** these packages were built after `cargo test --release`, the faulty step order of S19 release review finding 1, so their app is probably the test-feature build (not checked; the artifact was not downloaded). |
| ci-windows (46117738352) | windows | pass | Desktop 538 passed, 5 failed (the same 5 known names), 2 ignored. "Only the known upstream Windows failures (if any) failed." |

**Earlier runs on the branch:**
- On `e916e95`, ci-connector failed (run 46112286738); on `f6b4de8` it passes. Both are from the same
  query.
- On `92ecf24`, ci-web's first attempt failed on the Firefox wait and attempt 2 passed (cited,
  `s19/performance/ci-firefox-m08-sync.json`; see section 5).

**The 5 failures in the Windows Hub unit step:**
- `api_v2` `every_declared_mutation_refuses_a_cookie_without_csrf`: S19-SEC-2 fixes it, but that is
  not yet seen by CI.
- Three `files_v2` tests and one `workspace` test: open.

The step is non-gating because the Hub ships for Linux only.

**Not in CI yet:** the S19 changes, `m08-security.mjs` and its spec, the 0.8.0 bump and the ci-linux
reorder. All of the figures above are for `f6b4de8`. A re-read after review (`gh pr checks 62`,
18:17:50–18:17:51, newly executed) still showed 8 of 8 checks passing, head `f6b4de8`.

**The v0.6.0 Linux set may hold the test-feature app.** The person is asked to publish v0.6.0 with
the Linux set in `release/v0.6.0/linux` (gate 1). A read-only check after review (newly executed,
18:17:26–18:17:34) ran `strings | grep -E 'TestAppContext|VisualTestContext|test_support'` on the
app in three archives: the v0.6.0 app (`db05e48b…`, the manifest's `herdr-rea`, built from
`b787985`) and the S19 run-1 test build (`26854395…`) have 1 hit each
(`gpui::app::test_context::VisualTestContext::simulate_close`); the S19 release build
(`ce6d7dd1…`) has 0. At `b787985` the gpui `test-support` features are enabled only under
`[dev-dependencies]`, and its ci-linux ran the tests before packaging. That the v0.6.0 app is a test
build is an inference. Before the person is asked to publish v0.6.0, the lead should compare it
with a clean release build of `b787985` (the S19 app-is-release-build check) and repackage if they
differ.

## 10. Coverage

**There is no code coverage measurement.** No line or branch coverage tool is set up.
`grep -rIsl -E "llvm-cov|tarpaulin|istanbul|coverage-v8|--coverage|\bc8\b"` over `.github`,
`scripts`, the web config and the Cargo manifests found nothing (Read now, 17:53:28, exit 1;
repeated after review at 18:18:30 over `.github`, `scripts`, `web/package.json`, `web/angular.json`,
the three `web/tsconfig*.json`, `web/e2e/playwright.config.ts` and the four Cargo manifests: 0 files,
exit 1; `ci-pr62.json` command g4). Coverage is therefore stated by requirement.

**By requirement:**
- **Acceptance gates:** 10 of 30 PASS, 19 PARTIAL, 1 BLOCKED (`s19/gates.json`).
- **Threat rows:** 31 of 31 tested or cited; the statuses are in [section 6](#6-security-pass-gate-28).
- **Brief Phase P:** 7 targets, met except reconnection within 5 s, which was missed in two cases
  ([section 7](#7-performance-and-reliability-brief-phase-p)).

**By platform:**

| Platform | Covered | How |
|---|---|---|
| Linux desktop (release build) | yes | sandbox devices, Xvfb, one GUI at a time (S19 runs) |
| Linux connector and Hub | yes | sandbox Hubs and devices, core 0.1.22 (S19 runs) |
| Windows connector | runner only | GitHub windows-2022: unit tests and the pairing-to-revoke harness (Read now) |
| Windows desktop | runner only | ci-windows unit tests (Read now). No GUI on a real Windows PC. |
| Chrome | yes | locally and in CI |
| Firefox | partly | locally: 5 specs plus the timing spec; in CI: on `f6b4de8` |
| WebKit | CI only | on `f6b4de8`, before the S19 web change |
| Real phone, tablet, iPhone Safari, installed PWA | no | needs the person |
| Real coding agents | no | fake agents only |
| Docker image and deployment | yes | the drill in both shapes (S19 run); the compose smoke test in CI |

## 11. What was not run, and why

| Not run | Why | Latest evidence |
|---|---|---|
| Windows desktop GUI scenarios (gates 5, 14, 16; the manual check in gate 26) | Need Windows hardware and the person. | CI runner evidence only (section 9) |
| 0.8.0 MSI and ZIP: build, install, uninstall | The `release-windows.yml` dispatch creates a draft release, so it needs approval. Installing needs real Windows. | `s19/release/ci.json`: only the v0.6.0 run exists |
| Real Android, tablet, iPhone Safari and an installed PWA | Need the person and the devices. | CI emulation in 3 engines (section 5) |
| Real agent providers | Fake agents only. A real Claude Code status check needs a signed-in account and the network, which the sandbox does not have. | `open-items.md`, item 22(a) |
| End-to-end and GUI suites, and Playwright `m08-answer`, `m08-machines`, `m08-pair`, `m08-prefs`, `m08-files` and `m08-security`, after S19-PERF-1, S19-PERF-2 and the bump | They ran earlier the same day; see the caveat in section 1. | `s19/gates.json` (`caveats_on_pass`) |
| Any CI run of the S19 tree | Nothing is pushed yet; the lead pushes. | section 9 |
| Migration drill on the release image `0.8.0-uid1000` | There is no release commit yet. | `s19/release/summary.json` |
| Install test of the 0.8.0 DEB and TAR.GZ in a clean ubuntu:24.04 container | Not done in S19; last done for 0.6.0 in M06. | `s19/release/summary.json` |
| `gateway/tests/ssh-e2e.mjs` (M07) | It needs two sshd containers at once; one is allowed. | 20/20, recorded in the committed [MILESTONE-07-TEST-REPORT.md](MILESTONE-07-TEST-REPORT.md) (line 26); the raw file `docs/evidence/m07/gateway-ssh-e2e.json` (2026-11-25 01:02) is local only and gitignored |
| M07 `lifetime-e2e` and `agents-e2e` | Not in any S19 part's plan; no M08 run was found. | 10/10 and 9/9, recorded in [MILESTONE-07-TEST-REPORT.md](MILESTONE-07-TEST-REPORT.md) (lines 27–28); the raw files `docs/evidence/m07/lifetime-e2e.json` and `agents-e2e.json` (2026-11-25) are local only and gitignored |
| The M06 sandbox suite without a connector (gate 26) | Not run on the M08 tree. | `s19/gates.json` (gate 26) |
| The other 11 bun mod test files | Only 3 bun files ran in S19, and CI runs none. | `s15/review-mod-tests.json` (2026-11-26) |
| S15 Ecosystem settings GUI | Not re-run. | `s15/review-gui-run.json` (2026-11-26) |
| The connector harness's autostart phase | It writes autostart entries on the host. | `s19/security/findings.json` (`deviations`) |
| Windows cross-compile checks | Not re-run in S19; CI tested natively on Windows. | `s14/narrowing-review-fixes.json` |
| `just docs-check` (with its debug build) | A heavy job; not run in that form. After review, its two steps ran against the S19 release build of the app instead (18:30:32): `docs.test.ts` 4/0; the check passes the M08 documents and fails on 10 examples in older documents. | `s19/reports/review.json`; `s19/gates.json` (gate 3) |
| Playwright WebKit locally; Firefox for 6 specs | Not run in S19. | section 5 |
| Tests not written: the TM-31 shared-input banner (Playwright); the counted TM-23 marker and a two-browser race; the 60 s `hub_nonce` lifetime; cancelling an in-flight op on revoke; the file-store badge; QR codes; "mods never handle the seed"; desktop responsiveness during the storm | Outside what the S19 security part wrote. | `s19/security/tm-results.json`, `findings.json` |
| Gate-level scenarios not written: a core restart with lost/restarted state (gate 21); offline desktop layout edits, then reconnect (21); split down from the web, and desktop tab and pane changes seen on the web (13); same-named spaces grouped in Home and Spaces in a browser (11); Secret Service pairing with approval in Playwright, in one run (6); rotation against the Windows-built Hub (5) | Not built in S19. | `s19/gates.json` |

## 12. Open issues found by testing

1. **Streams wait out their backoff after an outage.** This web app issue misses the 5 s target.
   A suggested fix: retry waiting streams when the sync socket reports the machine online
   (`s19/performance/README.md`, open item 1).
2. **Reconnection after a Hub restart depends on the connector's backoff.** In the smoke runs it took
   up to 30.2 s (same file, open item 2).
3. **The desktop window repaints continuously while an agent is "working".** On Xvfb that costs
   about 0.6 of a core. It has not been profiled (same file, open item 3).
4. **4 Windows Hub unit tests fail** in the non-gating step (section 9).
5. **TM-08 has a flaky history.** The check now prints every condition. Its 6 passes used the
   relaxed check; gate 9's PASS rests on the inference about the official failure (section 3).
6. **S19-SEC-4:**
   - The person should be told about `~/.bash_history`.
   - `hub-start` still uses the person's HOME (`s19/security/findings.json`).
7. **Firefox CI should be watched after the push,** to confirm the S19-PERF-2 explanation
   (section 5).
8. **The PASS gates should be re-checked at the release commit:** gates 4, 8, 9, 10, 12, 18, 19, 20,
   27 and 29 (`s19/gates.json`).
9. **The v0.6.0 Linux set may hold the test-feature app** (section 9). The lead should check it
   before the person is asked to publish v0.6.0. The ci-linux 0.6.0 packages on `f6b4de8` were built
   in the same faulty order.

## 13. Host safety during S19 testing

- **Snapshots:** the before and after snapshots were equal for every S19 job. Later jobs also
  recorded `~/.bash_history` (`s19/security/findings.json`, `s19/performance/README.md`,
  `s19/release/host-safety.json`).
- **Untouched:** the person's core sockets and state were unchanged. The live `herdr-rea-gateway`
  container stayed on 0.7.0 with the same start time (`s19/release/image.json`).
- **`login.keyring`:** its mtime moved on the 55-minute cycle of another program. No S19 step used
  the keyring (the same three files).
- **The exception:** S19-SEC-4 (section 6).

## Evidence files

- `s19/test-report/ci-pr62.json`: CI on PR #62, read for this report, and the coverage grep (g4).
- `s19/reports/review.json`: the review of the four reports and what was corrected.
- `shots/s19-s8-web-space-on-desktop.png`: the S19 s8 screenshot (prompt redacted).
- Security:
  - `s19/security/runs.json`
  - `s19/security/tm-results.json`
  - `s19/security/m08-security.json`
  - `s19/security/followup-m08-connector.json`
  - `s19/security/findings.json`
  - `s19/security/review.json`
  - the raw copies in `s19/security/raw/`
- Performance:
  - `s19/performance/README.md`
  - `s19/performance/runs.json`
  - `s19/performance/fixes.json`
  - `s19/performance/review.json`
  - `s19/performance/ci-firefox-m08-sync.json`
  - the run folders
- Release:
  - `s19/release/summary.json`
  - `s19/release/tests.json`
  - `s19/release/linux-artifacts.json`
  - `s19/release/image.json`
  - `s19/release/drill-*.json`
  - `s19/release/rerun/`
  - `s19/release/ci.json`
  - `s19/release/host-safety.json`
  - `s19/release/review.json`
- Gates: `s19/gates.json`.
- Cited from earlier slices:
  - `s14/narrowing-review-fixes.json`
  - `s13/e2e.json`
  - `s11/e2e-gui.json`
  - `s12/e2e-gui.json`
  - `s15/review-mod-tests.json`
  - `s15/review-gui-run.json`
  - `s17/harness-linux-sandbox.json`
  - `s18/drill-*.json`
  - `s18/scripts-test.json`
  - `lead/verify-s4-s5-s6-s9.json`
  - `docs/evidence/m07/*.json` (local only, gitignored; not in the repository. The counts cited from
    them are also in the committed `docs/MILESTONE-07-TEST-REPORT.md`, lines 26–28.)
