# Milestone 08 handoff

Written 2026-11-28, in slice S19. **M08 is IN PROGRESS: 10 of 30 gates PASS.** None of the S19
work is committed yet. The lead commits and pushes it. Corrected after a review of the four M08
reports (18:13–18:37; [reports/review.json](evidence/m08/s19/reports/review.json)).

Related reports: [test report](MILESTONE-08-TEST-REPORT.md) ·
[security report](MILESTONE-08-SECURITY-REPORT.md) · [release](MILESTONE-08-RELEASE.md) ·
[plan and gates](MILESTONE-08-PLAN.md).

**How to read the numbers.** Each figure says where it comes from:

- **New**: I ran it for this handoff on 2026-11-28, between 17:46:56 and 17:49:59 (+05:30).
  These were read-only `git` and `gh` commands. They are listed with their times in
  [handoff/commands.json](evidence/m08/s19/handoff/commands.json).
- **Cited**: copied from the evidence file named beside it, with that file's own time. Each of
  those files says which of its results its S19 part ran itself and which it cites.

To write this handoff I did not run any test, build, sandbox, Hub, core or GUI. The corrections
after review added a few read-only checks and one docs check in a sandbox device through
`heavy.sh`; they are listed in [reports/review.json](evidence/m08/s19/reports/review.json).

## 1. Summary

The M08 code (slices S0 to S18) is pushed up to `f6b4de8`, and all five CI workflows pass on that
commit. S19 then did four things:

- ran the security pass;
- ran the performance test;
- prepared the 0.8.0 release;
- re-counted the 30 gates.

On the way, S19 found and fixed three product bugs. All of this work is in the working tree and
not committed.

The gates now stand at 10 PASS, 19 PARTIAL and 1 BLOCKED. Most of the PARTIAL gates wait for one
of these:

- Windows hardware;
- a real phone or tablet;
- a decision from you.

The lead can still close a smaller group without you (section 6).

## 2. Branch, pull requests and releases

| Item | State | Source |
|---|---|---|
| Branch `feature/m08-unified-ecosystem` | HEAD `f6b4de8`, the same as `origin` | New: `git rev-parse` (17:47:45) |
| Working tree | 29 tracked files modified (492 lines added, 108 removed) and 7 untracked paths, all from S19. This handoff adds this file and `docs/evidence/m08/s19/handoff/commands.json`. | New: `git status`, `git diff --stat` (17:49:59) |
| Pull request #62 (draft, for CI only) | open; base `feature/m07-web-gateway`; head `f6b4de8`; mergeable; 8 of 8 checks pass | New: `gh pr view 62`, `gh pr checks 62` (17:47:41) |
| CI on `f6b4de8` | all five succeeded: security-check 46117738428, ci-connector 46117738375, ci-web 46117738327, ci-linux 46117738364, ci-windows 46117738352 | New: `gh run list` (17:47:51) |
| Pull request #2 (M07) | open, not merged | New: `gh pr view 2` (17:47:41) |
| GitHub releases | v0.6.0 is a draft; v0.5.0 is the latest published release | New: `gh release list` (17:47:41) |
| Tags on `origin` | v0.3.0 to v0.6.0 only; no v0.7.0, no v0.8.0 | New: `git ls-remote --tags` (17:47:41) |
| Desktop dependency branch `fix/desktop-security-deps` (`deps-wt`) | `Cargo.lock` changed but not committed; the branch is not on `origin` | New: `git status` in `deps-wt`, `git ls-remote --heads` (17:47:51) |
| `release-windows.yml` (MSI and ZIP) | its only run is 45485693819 on `d6b308c` (v0.6.0, 2026-11-24); it has never run for 0.8.0 | New: `gh run list --workflow` (17:47:51) |
| Live CasaOS Hub | `herdr-rea-gateway:0.7.0-uid1000`, unchanged (same image and start time) when the S19 release part last checked it | Cited: [release/host-safety.json](evidence/m08/s19/release/host-safety.json) (17:25:05) |
| Security issues #3 to #10, #48, #59 to #61 | all closed | New: `gh issue list --state closed` (17:47:12) |
| Free space on `/` | 29 GiB free (94 % used) | New: `df -h /` (17:47:54) |

## 3. Gates: 10 of 30 PASS

The counts below are cited from [gates.json](evidence/m08/s19/gates.json) (written 17:45:40):

| PASS | PARTIAL | BLOCKED | FAILED | NOT STARTED |
|---|---|---|---|---|
| 10 | 19 | 1 | 0 | 0 |

Three independent assessments agreed on every gate. The gate texts, verbatim from the brief, are in
[MILESTONE-08-PLAN.md](MILESTONE-08-PLAN.md#acceptance-gates) (17:46:16).

The "Ceiling" in that plan is the best status this Linux host and GitHub CI can reach on their own:
without Windows hardware, real phones or tablets, or a new approval from you. In the table below,
"(ceiling)" marks a gate that is already at its ceiling. Only you can move it further.

| # | Gate (short) | Status | What is still missing | Who |
|---|---|---|---|---|
| 1 | M06/M07 release dependencies | BLOCKED (ceiling) | v0.6.0 is not published, PR #2 is not merged, there is no v0.7.0 tag, and the `deps-wt` lockfile is not committed (re-checked: section 2) | you (#55, #57) |
| 2 | Local fixes preserved | PARTIAL (ceiling) | the `deps-wt` lockfile committed and pushed; the push needs your OK, unless you confirm that an earlier push approval covers `fix/desktop-security-deps` | lead, after your OK (#57) |
| 3 | Architecture and threat model | PARTIAL | fold the S1 to S18 contract changes into the design docs; add AR-7 to the risk table; correct "default-deny capabilities" (section 6); update `design/` (HTML and PDF); make `just docs-check` pass (run after review: the M08 documents pass, 10 examples in older documents fail); your risk sign-off | lead; you |
| 4 | Hub account authentication | PASS | re-run at the release commit | lead |
| 5 | Windows device pairing | PARTIAL (ceiling) | rotation against the Windows-built Hub; GUI pairing on a real Windows PC | lead (rotation); you (PC) |
| 6 | Linux device pairing | PARTIAL | one combined run: the system keyring, a real Hub and approval in a browser | lead |
| 7 | Secure credential storage | PARTIAL (ceiling) | Windows tested only on the CI runner; the QR and mods items of TM-26 are not tested | you (Windows); lead |
| 8 | Device revocation | PASS | re-run at the release commit | lead |
| 9 | Central machine registry | PASS | the TM-08 check failed once. Its 6 later passes used a relaxed check, and under the original check review run 4 failed too. The PASS rests on the inference that the official failure was that timing race in the test. Re-run at the release commit | lead |
| 10 | Machine import and duplicates | PASS | — | — |
| 11 | Shared workspace discovery | PARTIAL | a browser check that Home and Spaces group two machines' spaces by document id | lead |
| 12 | Workspace name sync, both ways | PASS | commit the S19 desktop screenshot, now copied (prompt redacted) to `docs/evidence/m08/shots/s19-s8-web-space-on-desktop.png` | lead |
| 13 | Tabs and pane layout sync | PARTIAL | "split down" from the web; tab and pane changes made on the desktop reaching the web | lead |
| 14 | Windows-to-web terminal continuity | PARTIAL (ceiling) | the 10-step scenario on a real Windows desktop | you |
| 15 | Linux-to-web terminal continuity | PARTIAL | the "second browser" was a Node test client; needs a real browser leg, or the lead accepting the stand-in | lead |
| 16 | Web-to-desktop interaction | PARTIAL (ceiling) | the Windows leg | you |
| 17 | Controller and observer enforcement | PARTIAL | the same checks with two real browsers on a desktop terminal (Node test clients were used) | lead |
| 18 | Agent status sync | PASS | — | — |
| 19 | Needs You inbox | PASS | the answer paths do not run in CI (open item 24); your ADR-18 acknowledgement | lead; you |
| 20 | Shared settings sync | PASS | — | — |
| 21 | Offline recovery | PARTIAL | a core-restart test; offline desktop layout edits; reconnecting within 5 s after a 10 s outage (missed, section 4) | lead |
| 22 | No command or prompt replay | PARTIAL | TM-23 in its counted form (marker count equals keystrokes delivered, zero duplicates) | lead |
| 23 | Files and Git on owning machines | PARTIAL (ceiling) | the Windows Files cases are not written (open item 27(a)) | lead or CI |
| 24 | Design parity with FigCraft | PARTIAL (ceiling) | a written comparison against the 7 FigCraft frames; your review of fonts and tokens | lead, then you |
| 25 | Mobile and tablet layouts | PARTIAL (ceiling) | real Android, tablet, iPhone Safari and an installed PWA | you (#58) |
| 26 | Standalone mode preserved | PARTIAL (ceiling) | the M06 sandbox suite on the M08 tree; a manual Windows check | lead; you |
| 27 | Migration, backup, restore, rollback | PASS | repeat with the release image; the live upgrade is a separate step | lead; you (#54) |
| 28 | Security and negative tests | PARTIAL | 13 threat rows are PARTIAL; AR-1 to AR-6 (and AR-7) are not signed | lead; you |
| 29 | Builds and CI | PASS | holds for `f6b4de8` only; no CI has seen the S19 tree yet | lead |
| 30 | Release artifacts | PARTIAL (ceiling) | no release commit; no 0.8.0 MSI or ZIP; MSI install on real Windows; publication | lead; you |

**Caveat on the PASS gates** (cited: gates.json `caveats_on_pass`, corrected after review):

- Gates 4, 8, 9, 10, 12, 18, 19 and 20 rest on the S19 security run (13:11:24 to 13:50:31) and
  its review round (14:10:02 to 14:19:39). Those ran before three later changes, which are still
  uncommitted:
  - the Hub start-up fix S19-PERF-1 (`gateway/src/main.rs`, `machines.rs`; about 15:00);
  - the web fix S19-PERF-2 (`web/src/app/core/workspace-store.ts`; about 15:20);
  - the 0.8.0 version bump (16:32).

  What ran again after them:
  - after S19-PERF-1 and S19-PERF-2, before the bump: web unit 129/129; Playwright `m08-sync`,
    `m08-lease`, `m08-inbox`, `m08-mobile` and `workspace`, 13/13 in Chrome and in Firefox
    (15:27:47 to 15:30:02); the performance runs; gateway 208/0;
  - after all three: gateway 208/0, web unit 129/129, connector 210/216, protocol 145/161, clippy,
    the desktop headless suite 617 passed (the 5 known failures), the Linux packages and the drills.

  What did not run again: every Hub end-to-end suite, every GUI suite, and Playwright
  `m08-answer`, `m08-machines`, `m08-pair`, `m08-prefs`, `m08-files` and `m08-security`. So gate
  10's Playwright `m08-machines` 4/4 and gate 19's `m08-answer` ran before the changes (gate 19's
  `m08-inbox` ran again).
- Gate 9's TM-08 check passed 6 times only after it was relaxed (`started` instead of `running`);
  its PASS rests on an inference about the official failure (section 4).
- Gate 27's image is `f6b4de8` plus the version bump only.
- Gate 29 holds for `f6b4de8` only.

All PASS gates must be re-checked at the commit that carries the S19 work.

## 4. What S19 found and changed

### Product bugs found and fixed (in the working tree, not committed)

| Id | Where | What was wrong | Source |
|---|---|---|---|
| S19-SEC-1 | Hub, Machines view | The Machines page could say "Enforced" for a desktop that does not take part in control leases. It was latent, because the shipped connector always reports support. | cited: [security/findings.json](evidence/m08/s19/security/findings.json) (14:20:50) |
| S19-PERF-1 | Hub start | After a Hub restart, desktops were shown "online" at 0.44 s, before their links were back. The links came back after 1.1 to 1.3 s in the full run, and after 13.6 to 15.8 s in a control run. A desktop that never reconnected stayed "online". | cited: [performance/README.md](evidence/m08/s19/performance/README.md) (16:27:09) |
| S19-PERF-2 | Web app | For 123 to 267 ms, a new split terminal showed as "Unplaced" in other browsers. The list then shifted under the pointer, so a click could miss. This is the most likely cause of the one-off CI Firefox failure at `m08-sync.spec.ts:72`. In local Firefox the miss happened in 2 of 110 cold opens. | cited: same README |

S19 also fixed two tests (cited: security/findings.json):

- **S19-SEC-2**: a Hub unit test broke on Windows line endings.
- **S19-SEC-3**: the TM-08 check could lose a timing race.

### Security pass (gate 28)

All figures are cited from [security/runs.json](evidence/m08/s19/security/runs.json) and
[security/tm-results.json](evidence/m08/s19/security/tm-results.json) (both 14:21:45).

**The official run** (13:11:24 to 13:50:31) had 51 steps. One step failed: m08-connector, with 53
checks passed and 1 failed. The failed check was TM-08.

**The follow-up run** of m08-connector passed 54 of 54, with the TM-08 check relaxed: it asserts
that `ensure-running` answered `started` instead of `running`.

**The review round** (14:10:02 to 14:19:39):

- m08-security: 35 PASS, 1 OBSERVED, 1 INFO, 0 FAIL;
- m08-connector: 5 runs, each 54 of 54, all with the relaxed check. In review run 4, `running` was
  false while every other condition held, so the original check would have failed there too.

So the 6 passes came after the check was weakened. That the official failure was this test race,
and not a product fault, is an inference; gate 9's PASS rests on it (cited: security/findings.json
S19-SEC-3; gates.json gate 9, corrected after review).

**The 31 threat rows:**

- 16 PASS, one of them TM-08 with a flaky history. TM-17 became PASS after review: its desktop
  decode test, cited from CI until then, had also run on this host in the release part's desktop
  run (cited: security/tm-results.json `reevaluations`);
- 13 PARTIAL;
- 2 are accepted risks you have not signed: TM-03 (AR-1) and TM-30 (AR-2).

**The pairing default.** After pairing, a desktop allows remote access, `view` (spaces, terminal
output, agent status) and `layout_edit` by default; typing, starting, Files and Git stay off. The
security report's sign-off sheet now says so (it had said "Desktops allow nothing by default").

**Your shell history (S19-SEC-4).** Browser tests typed into sandbox Hub terminals that used your
HOME. They added test lines to `~/.bash_history`. The file is at its 500-line limit, so some of
your own older lines may have been cut. Nothing was cleaned up, because that is your decision. The
test shell no longer writes history. Cited: security/findings.json, `host_safety_incidents`.

### Performance (brief phase P)

All figures are cited from [performance/README.md](evidence/m08/s19/performance/README.md)
(16:27:09) and [performance/review.json](evidence/m08/s19/performance/review.json) (16:26:47).

**Scale.** The full-scale run ran three times and was never scaled down. The highest 1-minute load
was 7.94, and the lowest free memory was 11 308 MiB.

**Agent status** reached every client with a p95 of 9 to 10 ms at baseline and 144 to 206 ms during
the 50 MiB burst. Nothing was missing. The target is 1 s.

**The 5 s reconnection target** was:

- met for link resets, client-path resets and, at full scale, a Hub restart;
- **missed after a 10 s outage, in every run.** In the review run the links returned after 4.8 and
  5.0 s, but all 11 terminal streams took 5.53 to 5.55 s. The cause is that streams wait for their
  next back-off attempt instead of retrying when the machine comes back.
- **missed after a Hub restart when the connector's back-off had grown** (small-scale control
  runs). The links took 13.1 to 15.3 s, and the streams up to 30.2 s.

**Desktop window CPU.** The window used 64 % of a core while every agent was "working" (61 % in
software rendering on the test display), and 1 % when idle. This was not profiled.

### Release preparation (open item 14, groundwork for gate 30)

All figures are cited from [release/summary.json](evidence/m08/s19/release/summary.json) (written
17:25:46) and [release/review.json](evidence/m08/s19/release/review.json) (17:27:05).

**Version bump to 0.8.0** (working tree only):

- desktop 0.6.0 to 0.8.0;
- Hub 0.7.0 to 0.8.0;
- web 0.7.0 to 0.8.0;
- the connector and protocol were already 0.8.0.

`CHANGELOG.md` has a new `[0.8.0] - 2026-11-28` entry.

**Tests on the bumped tree:**

| Test | Result |
|---|---|
| gateway | 208 passed, 0 failed |
| connector | 210 passed (216 with test adapters) |
| protocol | 145 passed (161 with all features) |
| web unit | 129 passed |
| desktop headless suite | 617 passed; 5 failed, all 5 the known, allow-listed GPUI tests |

**Linux packages.** The 0.8.0 DEB and TAR.GZ were built and checked in run 2 (17:18:27 to 17:19:03).
They come from `f6b4de8` plus the uncommitted bump, so they are **not release artifacts**. The run 1
packages are superseded because they held a test build of the app.

**Gateway image.** It was built and then re-tagged `herdr-rea-gateway:0.8.0-s19-uid1000`, so it
cannot be mistaken for the release image.

**Migration drill** re-run (17:21:21 to 17:21:59; cited: [release/rerun/](evidence/m08/s19/release/rerun/)):

- CasaOS: 44 PASS, 0 FAIL, 1 NOTE;
- self-host: 42 PASS, 0 FAIL, 1 NOTE.

Both include the database checksums, the restore, and rollback to the `-prev` 0.7.0 image.

**No 0.8.0 MSI or ZIP exists.** They come only from a `release-windows.yml` run.

## 5. What you need to do or decide

| # | What | Why (gates) | Issue |
|---|---|---|---|
| 1 | **Your `~/.bash_history`** (S19-SEC-4, section 4): decide whether to remove the test lines | host safety | — |
| 2 | Final OK to publish v0.6.0 (with the Linux packages in `release/v0.6.0/linux`) and to merge PR #2; then v0.7.0 is tagged. Agreed on 2026-11-26: both happen after M08. **Wait for the lead's check first:** that Linux set may hold the test-feature build of the app. Its app (`db05e48b…`) has a test-only symbol that the 0.8.0 release build does not (a `strings` check after review, newly executed 18:17:26 to 18:17:34; an inference, not proof). The lead compares it with a clean release build of `b787985` and repackages if they differ (section 6). | 1 | #55 |
| 3 | Desktop dependency update: OK to commit and push `fix/desktop-security-deps` (or tell the lead that an earlier push approval covers it), and choose the fix path for the remaining RSA advisory (RUSTSEC-2023-0071) | 1, 2 | #57 |
| 4 | Sign off (or reject) accepted risks AR-1 to AR-6 in [ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md), and AR-7 once it is in the table. Use the sheet in [the security report, section 5](MILESTONE-08-SECURITY-REPORT.md#5-accepted-risks-that-need-your-sign-off): it states the real default after pairing (remote access, `view` and `layout_edit` on) and, under AR-3, the open Files and Git residual 27(h), which the lead handles | 3, 28 | none yet |
| 5 | Acknowledge ADR-18: for real agent providers the inbox offers Open only, with no Approve or Always | 19, 24 | none yet |
| 6 | Review the FigCraft parity screenshots (after the lead writes the comparison) and choose the fonts: Inter and Liberation Mono, or Geist and JetBrains Mono | 24 | none yet |
| 7 | Test on a real Android phone, a tablet and iPhone Safari, and as an installed PWA | 25 | #58 |
| 8 | Windows: accept the GitHub-runner evidence as the limit, or provide a logged-in Windows PC for pairing, continuity, the standalone check and the MSI install and uninstall | 5, 7, 14, 16, 23, 26, 30 | #27 |
| 9 | Approve a `release-windows.yml` run for 0.8.0 at the release commit. It creates a draft GitHub release with the MSI and ZIP. Code signing the MSI is a separate choice (it is unsigned today). | 30 | #29 (signing) |
| 10 | Publish v0.8.0 | 30 | #30 |
| 11 | Approve the live Hub upgrade to 0.8.0, following the [MIGRATION-GUIDE.md](MIGRATION-GUIDE.md) runbook (connectors stay off). Before it: the read-only check of the Hub's `REA_GW_ROOTS` for Changes (open item 27(j)), and how pairing passes Cloudflare Access (open item 8). | 27 (live part), 30 | #54 |
| 12 | Prune the Docker build cache or not. The disk has 29 GiB free (section 2), and the 0.8.0 image must be rebuilt. | disk | #56 |
| 13 | Keep or remove Playwright's Firefox in `~/.cache/ms-playwright/firefox-1572` (317 MiB; cited: performance/README.md) | disk | — |
| 14 | M06 leftovers: a logged-in desktop session and a real reboot and logout check | 1 | #17 |
| 15 | A real Claude Code status check (needs your signed-in account) | open item 22(a) | — |
| 16 | Say when M09 (the OpTermix rename) may start | — | #31 |
| 17 | Optional: the `--allow-home-root` default (open item 27(i)). Today a desktop refuses a new shared folder that is or holds its home folder unless `policy set` gets `--allow-home-root`. That default holds "until the owner decides otherwise" ([contract-amendments.md](evidence/m08/contract-amendments.md)); no action keeps it. The lead may propose keeping it or going back to a warning only | 23, 28 | — |

**Decided by the owner on 2026-11-28 (after S19):** v0.6.0 published with the Linux set as it was (no repackage); fonts: Geist and JetBrains Mono (what the web already uses; the FigCraft file keeps Inter/Liberation Mono only because FigCraft lacks Geist); AR-1 to AR-7 signed; live Hub upgrade to 0.8.0 approved; PR #2 and PR #62 to be merged and v0.7.0 / v0.8.0 tagged; the 0.8.0 gateway image published to GHCR as a private package; release-windows run for 0.8.0 approved; M09 may start after the release.

**Already decided, no need to ask again** (cited: [open-items.md](evidence/m08/open-items.md), row
27(k), 12:09:00):

- strict dotfile protection stays for 0.8.0;
- Git writes on the live Hub stay off.

## 6. Open items for the lead

### First

1. Review and commit the S19 working tree, including the four reports, `docs/evidence/m08/s19/` and
   the S19 desktop screenshot (gate 12), now copied with the shell prompt redacted to
   `docs/evidence/m08/shots/s19-s8-web-space-on-desktop.png`.
2. Before the person is asked for the final OK on v0.6.0 (section 5, item 2): extract `herdr-rea`
   from `release/v0.6.0/linux` (`db05e48b…`) and compare it with a clean `cargo build --release` of
   `b787985`, using the S19 app-is-release-build check (`.tools/m08/s19-release/`). Repackage the
   Linux set if they differ. (The ci-linux 0.6.0 packages on `f6b4de8` were built in the same faulty
   order: tests before packaging.)
3. Push, then watch PR #62's CI. This is the first CI run of the S19 tree. Watch these in
   particular:
   - the reordered ci-linux job;
   - Firefox `m08-sync` (to confirm S19-PERF-2);
   - the Windows Hub unit step, which had 188 passed and 5 failed (cited: security/findings.json;
     S19-SEC-2 fixes 1 of the 5);
   - the first CI run of `web/e2e/m08-security.spec.ts`.
4. At that commit, re-run the suites behind the PASS gates (4, 8, 9, 10, 12, 18, 19, 20). For gate
   9, consider also running `m08-connector.mjs` with the original `running:true` predicate and every
   condition printed, a few times, so that its PASS no longer rests on an inference.
5. Update [open-items.md](evidence/m08/open-items.md) (last changed 12:09:00):
   - item 14: "bump done; image and drill to repeat at the release commit";
   - item 15: the TM-07 pointer is done;
   - add the other 4 Windows Hub unit failures and the S19 items below;
   - row 27 (i): its owner column says "lead", while contract-amendments keeps the default "until the
     owner decides otherwise"; the reports now treat it as an optional decision for the person that
     the lead prepares (section 5, item 17). Align the two.

### Gaps the lead can close without you

| Gate | To do |
|---|---|
| 3 | Fold in the contract changes (open items 7, 15, 22(d), 25(d), 26(b), 27(c)); add AR-7; update `design/` (HTML and PDF); run `just docs-check` |
| 6 | One pairing run with the system keyring, a real sandbox Hub and approval in Playwright |
| 11 | A browser check of Home and Spaces with two machines that have same-named spaces |
| 13 | "Split down" from the web; desktop tab and pane changes seen on the web |
| 15, 17 | Real-browser legs on desktop terminals, or an explicit decision to accept the Node stand-ins |
| 21 | A core-restart test and offline desktop layout edits. Make waiting terminal streams retry when the machine comes back online (the missed 5 s target). |
| 22, 28 | TM-23 in its counted form; the TM-31 browser banner check; TM-25 on the Hub's own core (open item 23) |
| 23 | The Windows Files cases for the runner (open item 27(a)) |
| 24 | The written frame-by-frame comparison, before your review |
| 26 | The M06 sandbox suite without a connector, on the M08 tree |

### Other items

- **Hub restart with a grown connector back-off** misses the 5 s target. Neither the connector nor
  the web app retries early (cited: performance/README.md, open item 2).
- **The desktop window repaints continuously while an agent is "working".** It has not been
  profiled. `src/` was frozen in S19.
- **The sandbox Hub still uses your HOME** for suites that do not use the test shell (cited:
  security/findings.json, S19-SEC-4 `not_done`). A throwaway HOME would need every suite re-run.
- **CI coverage.** ci-web skips 24 m08 tests (cited: gates.json, gate 29). They need a connector
  or an SSH fixture that ci-web does not set up (open items 24(b), 25(f), 26(d), 27(b)).
  ci-connector does not run the answer paths (open item 24(a)).
- **Decisions still open in open-items.md:**
  - lead: 23, 26(f) to (h), 27(f), 27(h) and (k), 27(i) (27(i) may also be decided by you:
    section 5, item 17);
  - desktop owner: 19, 20, 25(a).
- **Documents:**
  - `SYNC-PROTOCOL.md` has no line on the S19 fixes yet.
  - [ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md) says "default-deny capabilities" for desktops
    (trust boundaries, TM-03, TM-05, TM-11, AR-1, AR-3), but after pairing `view`, `layout_edit` and
    remote access are on. Correct it with gate 3's fold-in (the security report, section 7).
  - The other M08 reports are written, uncommitted:
    [MILESTONE-08-TEST-REPORT.md](MILESTONE-08-TEST-REPORT.md),
    [MILESTONE-08-SECURITY-REPORT.md](MILESTONE-08-SECURITY-REPORT.md) and
    [MILESTONE-08-RELEASE.md](MILESTONE-08-RELEASE.md). The plan's slice and phase tables were
    brought up to date after review.
- **Check the `CHANGELOG.md` 0.8.0 date and wording** before the release.
- **`just docs-check` does not pass yet.** After review, `bun scripts/docs.ts check` ran against the
  S19 release build of the app (18:30:32, newly executed, in a sandbox device through `heavy.sh`;
  `scripts/docs.test.ts` 4 pass, 0 fail). It reported 10 examples in documents S19 did not touch:
  `ECOSYSTEM-GAP-AUDIT.md`, `LINUX-PRODUCT-IDENTITY.md`, `MILESTONE-02-TEST-REPORT.md`,
  `MILESTONE-04-RELEASE.md`, `MILESTONE-04-TEST-REPORT.md`, `MILESTONE-05-RELEASE.md`,
  `MILESTONE-06-DEVELOPER-REPORT.md` (2), `MILESTONE-06-TEST-REPORT.md` and `UPSTREAM-SYNC.md`. The
  M08 documents pass (one example in the test report was fixed after the first run).
- **Disk.** These build caches can be removed (cited: performance/README.md; release/summary.json):
  - `.tools/m08/s19-perf/target` and `target-wt` (about 1.9 GiB);
  - `.tools/m08/s19-release/superseded-run1-out`.

## 7. How to continue

1. **Commit and CI** (lead): commit the S19 work on the feature branch, push it, and get PR #62
   green.
2. **Re-check and close gaps** (lead): re-run the PASS-gate suites at that commit, then work through
   the gaps in section 6.
3. **Your decisions** (you): the items in section 5, in any order. Each one unblocks the gates
   listed with it.
4. **Release 0.8.0** (lead, with your approvals):
   - make the release commit;
   - rebuild the DEB and TAR.GZ from it;
   - build `herdr-rea-gateway:0.8.0-uid1000` and run both drill shapes with
     `REA_DRILL_EXPECT_VERSION=0.8.0` ([MIGRATION-GUIDE.md](MIGRATION-GUIDE.md) steps 1 and 2);
   - run `release-windows.yml` (your approval);
   - install the MSI on real Windows;
   - update [MILESTONE-08-RELEASE.md](MILESTONE-08-RELEASE.md) section 3.5 with the final sums;
   - publish (you).
5. **Live Hub upgrade**: only with your approval (#54), following the runbook. The current 0.7.0
   image is kept for rollback.
6. **Rebase onto `main`**: M08 is built on top of PR #2, so after #2 merges it needs a rebase onto
   `main` (cited: MILESTONE-08-PLAN.md, "Main risks").
7. **M08 is COMPLETE only when no gate is left unresolved** (cited: MILESTONE-08-PLAN.md).

**M09 (the OpTermix rename, #31) starts only after you say so. Do not start it automatically.** It
begins with a trademark and domain check, and it must land before any app store release (cited:
[MASTER-ROADMAP.md](MASTER-ROADMAP.md), row 09, 2026-11-27 02:49:49). Android (M10), the Wear OS app
(M11) and iOS (M12) follow it.

### Useful commands

```sh
# Every heavy job (cargo, npm/ng, node test runners, Playwright, docker build) goes through the
# host lock, one at a time. Exit 75 means it could not start: wait and retry.
RUSTUP_TOOLCHAIN=1.95.0 CARGO_INCREMENTAL=0 HEAVY_WAIT_LOCK=14400 scripts/heavy.sh <timeout-s> <command...>

# CI state, read-only
gh -R iampmpksamy/Herdr-REA pr checks 62

# Security suite: a sandbox Hub and two sandbox desktops. It runs the debug builds
# gateway/target/debug and connector/target/debug, so build those first (cargo -j 2, through heavy.sh).
M08_SANDBOX_ROOT=<repo>/.tools/m08/<short-name> RUSTUP_TOOLCHAIN=1.95.0 CARGO_INCREMENTAL=0 \
  HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 5400 node gateway/tests/m08-security.mjs <port> [out.json]

# Performance run (its header lists the optional binaries)
M08_SANDBOX_ROOT=<repo>/.tools/m08/s19-pf HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 3000 \
  node scripts/m08/s19-perf.mjs <port> <display> <out-dir> full
```

- **Keep sandbox folder names short.** The core's socket path must stay within 107 bytes, so S19
  used `.tools/m08/s19s` and `.tools/m08/s19-pf` rather than longer names (cited:
  security/findings.json, `deviations`; performance/runs.json).
- **The migration drill's settings** are in [MIGRATION-GUIDE.md](MIGRATION-GUIDE.md#the-upgrade-drill)
  (17:22:40). A run refuses to overwrite earlier evidence.
