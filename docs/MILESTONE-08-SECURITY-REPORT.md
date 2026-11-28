# Milestone 08 security report

Written 2026-11-28 (S19, started 17:46 +05:30; corrected after a review of the four reports,
18:13–18:37, see [reports/review.json](evidence/m08/s19/reports/review.json)). Not committed.
Code under test: HEAD `f6b4de8` on `feature/m08-unified-ecosystem` plus uncommitted S19 changes.
Threat model and accepted risks: [ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md).
Related reports: [test report](MILESTONE-08-TEST-REPORT.md) · [release](MILESTONE-08-RELEASE.md) ·
[handoff](MILESTONE-08-HANDOFF.md) · [plan and gates](MILESTONE-08-PLAN.md).
Gate 28 ("Security and negative testing completed"): **PARTIAL**
([gates.json](evidence/m08/s19/gates.json), written 17:45:40).

## 1. In short

- **Every threat-table row was tested on this Linux host on 2026-11-28.** The S19 security part ran 407
  test-to-row mappings and cited 12 more that need Windows or ran elsewhere. Source:
  [tm-results.json](evidence/m08/s19/security/tm-results.json), written 14:21:45. One more is a run of the
  S19 release part: the desktop's own decode test for TM-17 (16:49:47–16:52:53), added when TM-17 was
  re-evaluated after review (408 newly executed, 12 cited; `reevaluations` in tm-results.json).
- **Row results (31 rows):**
  - 15 PASS (TM-17 among them since the re-evaluation; it was PARTIAL in the file of 14:21:45);
  - 1 PASS with a flaky history (TM-08): its 6 passes came after its check was relaxed (section 3);
  - 13 PARTIAL: what ran here passed, but part of the target needs Windows, you, or a test that is not
    written yet;
  - 2 accepted risks that you have not signed (TM-03 = AR-1, TM-30 = AR-2).
  - No row FAILED.
- **The new security suite** (`gateway/tests/m08-security.mjs`) gave 35 PASS, 1 OBSERVED, 1 INFO and 0 FAIL,
  both in the official run and in the review run.
  Sources: [official](evidence/m08/s19/security/raw/official/out/m08-security.json) (13:24:15–13:26:42) and
  [review](evidence/m08/s19/security/raw/review/out/m08-security.json) (14:10:03–14:12:30).
- **One product bug was found and fixed** (S19-SEC-1, low, latent). The Hub said "Enforced" for a desktop
  that does not take part in the control lease. The fix is not committed yet.
- **One host-safety incident.** Test shells wrote test commands into your own `~/.bash_history`
  (S19-SEC-4, section 4). Nothing in that file was cleaned up: you decide.
- **All 10 S14 security issues (#3–#9, #59–#61) are closed with fix comments,** but Files and Git risks
  remain open: the residual 27(h) and the unwritten Windows Files cases 27(a) (section 7). #57, the desktop
  dependency update, is still open.
- **What needs you** (section 10):
  - sign or reject AR-1 to AR-6, and decide on the proposed AR-7. Section 5 now states the real default
    after pairing: remote access, `view` and `layout_edit` are on;
  - optionally, the `--allow-home-root` default (open item 27(i));
  - two settings on the live Hub;
  - checks on a real Windows PC.
- **No known high or critical risk is left out of this report.** Section 7 lists the known open security
  risks. The pairing default policy (TM-05) was added to it after a review found that section 5 had said
  "Desktops allow nothing by default", which is not true after pairing.

## 2. How to read this report

**Labels.** None of the test results below was run while this report was written. Each one is cited from an
evidence file, and that file carries its own times. The labels are:

| Label | Meaning |
|---|---|
| **S19 run (cited)** | Executed on 2026-11-28 by an S19 part (security, performance or release) on this host. The evidence file labels it "newly executed". I cite that file. |
| **Earlier (cited)** | From an earlier slice (S8–S18) or from a GitHub CI run, with its own date. |
| **Read for this report (newly executed)** | A read-only `gh` or `git` command I ran while writing this report. They are listed with times in section 11. |

All times are +05:30 unless they end in Z.

**Which code was tested.**
- The official security run started at 13:11:24. At that point the working tree was HEAD `f6b4de8` plus the
  security part's uncommitted changes (diff hash `6515f582…`).
- The review run used the tree after the review fixes (diff hash `53d71651…`).
- Source for both: [runs.json](evidence/m08/s19/security/runs.json), fields `tree` and `review_tree`.

**What changed after those runs.** Other S19 parts changed the code later:
- `gateway/src/main.rs` and `machines.rs` (S19-PERF-1, about 15:00);
- the web's `web/src/app/core/workspace-store.ts` (S19-PERF-2, about 15:20);
- the version bump to 0.8.0 (16:32).

**What was re-run after S19-PERF-1 and S19-PERF-2, before the bump** (performance part,
[performance/runs.json](evidence/m08/s19/performance/runs.json)): web unit 129/129; Playwright `m08-sync`,
`m08-lease`, `m08-inbox`, `m08-mobile` and `workspace` with the fixed web build, 13/13 in Chrome and 13/13 in
Firefox (15:27:47–15:30:02); the performance runs; gateway 208/0 (16:21:47–16:22:48).

**What was re-run on the tree with all three changes** (release part,
[tests.json](evidence/m08/s19/release/tests.json), 16:34:56–16:48:39, and
[linux-artifacts.json](evidence/m08/s19/release/linux-artifacts.json), 16:49:47–16:52:53):
- gateway: 208/0;
- connector: 210/0, and 216/0 with test-adapters;
- protocol: 145/0, and 161/0 with all features;
- web unit tests: 129/129;
- the desktop headless suite: 617 passed, the 5 known GPUI failures, 3 ignored.

**What was not re-run.** Every Hub end-to-end suite (including `m08-security.mjs` and `m08-connector.mjs`),
every GUI suite, and Playwright `m08-answer`, `m08-machines`, `m08-pair`, `m08-prefs`, `m08-files` and
`m08-security` did not run again after any of those changes. No GitHub CI has seen any S19 change.
Everything here must be re-checked after the lead commits and pushes.

**Sources used throughout.** Paths are relative to `docs/`.

| File | Its own time | What it holds |
|---|---|---|
| [evidence/m08/s19/security/tm-results.json](evidence/m08/s19/security/tm-results.json) | written 14:21:45; TM-17 re-evaluated 18:23:51 | every row's tests, results and status (computed, not set by hand, except TM-17: its re-evaluation after review is recorded in `reevaluations`) |
| [evidence/m08/s19/security/runs.json](evidence/m08/s19/security/runs.json) | written 14:21:45 | every step, with start, end, return code and counts |
| [evidence/m08/s19/security/findings.json](evidence/m08/s19/security/findings.json) | written 14:20:50 | S19 security findings and incidents |
| [evidence/m08/s19/security/review.json](evidence/m08/s19/security/review.json) | written 14:20:50 | the review of the S19 security pass (10 findings) |
| [evidence/m08/s19/security/raw/](evidence/m08/s19/security/raw/) | official run 13:11:24–13:50:31; review run 14:10:02–14:19:39 | raw outputs, with paths and secrets redacted (a scratchpad path and a lower-case host name that the first redaction missed were redacted at 18:23:51) |
| [evidence/m08/s14/review.json](evidence/m08/s14/review.json) | written 2026-11-28 08:33:52 | the S14 review rounds |
| [evidence/m08/contract-amendments.md](evidence/m08/contract-amendments.md) | 2026-11-28 07:55:35 | the S14 narrowing and the owner decisions |
| [evidence/m08/open-items.md](evidence/m08/open-items.md) | 2026-11-28 12:09:00 | open items (lead tracking) |

## 3. Threat table results, row by row

### Summary

| Result | Rows |
|---|---|
| PASS (15) | TM-02, 04, 06, 07, 09, 10, 12, 13, 14, 15, 16, 17, 20, 27, 28 |
| PASS with a flaky history (1) | TM-08 |
| PARTIAL (13) | TM-01, 05, 11, 18, 19, 21, 22, 23, 24, 25, 26, 29, 31 |
| Accepted risk, not signed (2) | TM-03 (AR-1), TM-30 (AR-2) |
| FAILED | none |

Source: [tm-results.json](evidence/m08/s19/security/tm-results.json), `summary`. TM-17 was PARTIAL in the file
of 14:21:45 and was re-evaluated after review (its row below; `reevaluations` in the same file).

**What the statuses mean:**
- **PASS:** every test in the row's target ran on this host and passed.
- **PARTIAL:** at least one gap is left. A gap is a Windows part, a part only cited, a step for you, an open
  item, or a test that is not written.
- Limits marked "outside target" do not block PASS. Each says why.

### The rows

Column guide:
- **Run / cited:** the number of tests the S19 run executed for the row, and the number cited from elsewhere
  ([tm-results.json](evidence/m08/s19/security/tm-results.json)).
- **What the S19 run showed:** cited, S19 run.

Short file names in the table:
- **sec-off:** the official [m08-security.json](evidence/m08/s19/security/raw/official/out/m08-security.json).
- **sec-rev:** the review-run [m08-security.json](evidence/m08/s19/security/raw/review/out/m08-security.json).

| Row | Threat | Result | Run / cited | What the S19 run showed | Still open |
|---|---|---|---|---|---|
| TM-01 | Device impersonation | PARTIAL | 14 / 1 | Raw proofs signed with a real device key were tested three ways: for another `hub_id`, with a time 125 s ahead, and for an unknown device. Each was closed with 4401 and got no welcome (sec-off). A copied `device.json` without its keystore item cannot sign in (keystore 2/0, [runs.json](evidence/m08/s19/security/runs.json)). | Windows Credential Manager ran only on GitHub's runner (cited: ci-connector 46117738375). Not tested: the 60 s `hub_nonce` lifetime and the file-store badge. |
| TM-02 | Rogue Hub impostor | PASS | 14 / 1 | The `impostor_hub.rs` and `tls_hub` tests passed (connector 210/0, [runs.json](evidence/m08/s19/security/runs.json)). Static check: no skipped certificate check in 35 connector source files. The check's own pattern caught 8 of 8 bypass forms and passed 2 of 2 safe lines (sec-rev). | Outside target: the platform verifier against a public CA cannot be tested offline. |
| TM-03 | Active relay at the TLS terminator | **Accepted risk AR-1, not signed** | 2 / 0 | There is no control to test. The blast-radius tests passed: forbidden ops never reach the core, and the kill switch disconnects within 2 s (`malicious_hub.rs`). | Your sign-off. Your choice of a LAN or private URL, or Cloudflare Access (open item 8). |
| TM-04 | Pairing brute force, replay, spam | PASS | 19 / 0 | A reused code gave 404. After five wrong codes the sixth request gave 404, even with the right code. The sixth request in 10 minutes from one address gave 429. A replayed request gave 409 `nonce_seen`. Source: [m08-pairing.json](evidence/m08/s19/security/raw/official/out/m08-pairing.json), suite 72/0. | — |
| TM-05 | Pairing phishing | PARTIAL | 11 / 1 | Approve without the fingerprint tick gave 422 `fingerprint_not_confirmed`. Approve without step-up gave 403 `reauth_required`. A second approval in the same window was refused ([m08-pairing.json](evidence/m08/s19/security/raw/official/out/m08-pairing.json)). The Playwright pairing test passed in Chrome ([playwright-chrome.json](evidence/m08/s19/security/raw/official/out/playwright-chrome.json)). | The desktop's fingerprint display is cited from S15 ([gui-run.json](evidence/m08/s15/gui-run.json), 2026-11-26T12:30:44Z–12:38:51Z). AR-4 sign-off. Note: the pairing default policy turns on remote access, view and `layout_edit`, so "new devices start default-deny" holds only in part (a residual risk in section 7). |
| TM-06 | Credential never rotates or expires | PASS | 11 / 1 | After rotation, the old key no longer signs in. An expired credential that was never revoked got 4401 `credential_expired`, and the real connector stopped in `auth_required` instead of retrying (sec-off). | — |
| TM-07 | Revocation fails or kills work | PASS | 12 / 1 | Revocation closed the relayed stream with 4403 in 16 ms. The terminal kept the same pid. Its marker kept counting (192 → 200). The connector deleted its credential, and `device_revoked` was audited ([m08-connector.json](evidence/m08/s19/security/raw/official/out/m08-connector.json)). | Outside target: cancelling an op that is in flight at the revoke has no dedicated check. |
| TM-08 | Unauthorized registration, `core_id` hijack | **PASS with a flaky history** | 14 / 0 | The "4409 hijack" check failed once in the official run (53/1), and its detail did not say which condition failed (it did show the product answered `identity_conflict`). The check was then relaxed: it asserts that `ensure-running` answered `started` instead of `running`. With the relaxed check it passed in the follow-up (54/0) and in all 5 review runs (54/0 each). Review run 4 showed the suspected test race: `ensure-running` answered `running:false` while every other condition held ([m08-connector-4.json](evidence/m08/s19/security/raw/review/out/m08-connector-4.json)), so the original check would have failed there too: it failed in 2 of the 8 runs where its value is known (the follow-up did not print it). | That this race caused the official failure is an inference, not a proven fact ([findings.json](evidence/m08/s19/security/findings.json), S19-SEC-3). The row's PASS, and gate 9's, rest on that inference. The check now prints every condition. |
| TM-09 | Hub as a remote-execution relay | PASS | 15 / 1 | Forbidden ops, addresses, argv and paths never reach the core. Requests before `hello.ack` run nothing. The protocol's op allow-list tests passed. On Windows, `malicious_hub` had 18 passed (cited, ci-connector). | — |
| TM-10 | Cross-device authorization | PASS | 15 / 0 | A device signature on `/api/v2/machines` gave 401, with and without the owner's cookie. A Bearer header gave 401 too. With `layout_edit` off, a workspace op gave 403 `capability_disabled` and the document version did not change (sec-off). The new test `a_welcome_for_another_machine_is_refused` passed. | — |
| TM-11 | Compromised Hub | PARTIAL | 17 / 1 | Writing `remote_access=false` on the desktop made the real Hub see it offline in 341 ms (official) and 109 ms (review). The terminal kept running. Wiping the Hub's database left the desktop's `audit.jsonl` untouched: 24 lines, same SHA-256 (sec-off, sec-rev). Files never reads or writes the app home (`files.rs`, `narrowing.rs`, `person_home.rs`). | AR-3 sign-off. Open item 27(h) (section 7). On Windows only `windows.rs` runs (cited). |
| TM-12 | Browser session theft | PASS | 18 / 0 | The cookie is `__Host-rea_session` with HttpOnly, Secure, SameSite=Strict and Path=/. The database holds only the token's SHA-256. All 10 step-up routes gave 403 `reauth_required` without a step-up. A wrong step-up password gave 401. A revoked session's cookie was refused at once with 401 (sec-off). | — |
| TM-13 | Cross-site WebSocket hijacking, Origin bypass | PASS | 10 / 0 | Four refused Origin forms (evil.example, `null`, another port, none) were sent to `/api/v2/events`, v2 attach and v1 attach. All 12 gave 403. The Hub's own Origin was accepted (101) as the control. The device route with an Origin gave 403 (sec-rev). | — |
| TM-14 | CSRF on v2 changes | PASS | 6 / 0 | Every v2 owner change without `x-csrf-token` gave 403 `bad_csrf`, and from another Origin 403 `bad_origin`. The router test passed. | Outside target: on the Windows runner (a step that does not gate) this router test crashed on the CRLF checkout of its own source. It is fixed (S19-SEC-2) and verified on Linux only. |
| TM-15 | XSS and hostile metadata | PASS | 17 / 0 | A hostile 700-character title with markup and U+202E was kept as text, the override was stripped, and it was capped at 256 characters, with the same text on the sync bus. From a 10 KB title the core kept nothing (INFO) (sec-off). Static check: no raw-HTML sink in 51 web files. In Playwright, hostile space and tab names rendered as plain text ([playwright-chrome.json](evidence/m08/s19/security/raw/official/out/playwright-chrome.json)). | Outside target: the browser check runs in Chromium only. ci-web skips the hostile-core part. |
| TM-16 | Terminal escape sequences | PASS | 2 / 0 | Tested in Chrome ([playwright-chrome.json](evidence/m08/s19/security/raw/official/out/playwright-chrome.json); assertions listed in the header of `web/e2e/m08-security.spec.ts`): OSC 52 leaves the clipboard unchanged. An OSC 8 link opens only after a confirm that shows the whole address, and Cancel does nothing. A `javascript:` link is not a link. Titles never become the page title. The web app has no xterm clipboard addon (sec-off). | Outside target: Chromium only, because Playwright grants clipboard access only there. |
| TM-17 | Malformed herdr-app document | PASS (re-evaluated; PARTIAL in the file of 14:21:45) | 13 / 1 | A 2 MiB document was refused before parsing. A 10,000-deep document and unknown node types were refused. In the s8 GUI suite, an unknown node type made the workspace read-only, and putting the document back made it editable again. The desktop crate's own decode test, `mirror::tests::every_protocol_fixture_decodes_and_keeps_unknown_fields`, passed on this host in the S19 release part's desktop run (16:49:47–16:52:53; log line copied into [linux-artifacts.json](evidence/m08/s19/release/linux-artifacts.json), `run1` desktop-test `tm17_decode_test`). | Its Windows leg is cited from ci-windows 46117738352 (and ci-linux 46117738364) on `f6b4de8`, which is what the row's target asks ("in both desktop CIs"). It had been the row's only gap, cited from CI because the security part did not see the release part's run. |
| TM-18 | SSH host-key spoofing | PARTIAL | 14 / 1 | m08-machines (40/0) ran with the sshd fixture. An add without a confirmed fingerprint was refused, and a wrong fingerprint gave 409 `fingerprint_mismatch`. After the host key changed, the machine went unreachable and nothing reconnected silently. Adding with the new key gave 409 `host_key_changed`. | `ssh-e2e.mjs` was not re-run: it needs two fixture containers at once. Open item 26(c): the image has no explicit `StrictHostKeyChecking yes`. Open item 26(f): the M07 v1 machine add and delete routes skip step-up and host-key confirmation (lead decision). |
| TM-19 | Escaping file confinement | PARTIAL | 30 / 1 | `files.rs` passed: traversal, links, swap races, the app home, git's settings, startup files and trash. So did `narrowing.rs`, `person_home.rs`, the Hub guard tests and m08-files (50/0, including the Hub-SSH dotfile checks). Playwright m08-files passed. | The Windows Files cases are not written (open item 27(a)). Residual 27(h) (section 7). Other residuals: another program racing the Hub-core guard, and the NFS/sshfs rename instant. |
| TM-20 | Oversized requests or messages | PASS | 15 / 0 | After `hello.ack`, a binary frame of exactly 64 KiB passed and one byte more closed the link with 4413. Another binary kind and a 3-byte frame closed it with 4400 (sec-off). A 1.1 MiB text frame closed it with 4413 ([m08-connector.json](evidence/m08/s19/security/raw/official/out/m08-connector.json)). | — |
| TM-21 | Event flooding | PARTIAL | 18 / 0 | Storm: 50 terminals were relabelled about 1,000 times a second for 60 s (59,999 writes, 0 errors). Hub memory went from 44 to a peak of 49 MiB (official) and from 44 to 51 MiB (review); the limit is +50 MiB. A stale client got a resync, and the link stayed up. The core kept answering a second client, with p95 34 ms and 20 ms (sec-off, sec-rev). A burst over 300 messages a second closed the link with 4429. | Not tested: whether the desktop window stays responsive during the storm. |
| TM-22 | Stale controller leases | PARTIAL | 15 / 0 | The connector was killed with SIGKILL while a web client held a lease. The entry stayed, then was cleared 30,319 ms (official) and 30,571 ms (review) after the connector came back online (sec-off, sec-rev). When the browser holder's socket closed, its lease expired after 30,408 ms (s10 N7, [s10-e2e.json](evidence/m08/s19/security/raw/official/out/s10-e2e.json)). | The browser kill is emulated by closing a Node client's socket. The Windows desktop was not run. |
| TM-23 | Reconnect races, input replay | PARTIAL | 18 / 0 | Input typed while the link was paused never reached the terminal, and the lease resumed with the same epoch (s10 N8). In 50 take races there was exactly one holder in 50 of 50 rounds, with strictly increasing epochs (s10 N5, [s10-e2e.json](evidence/m08/s19/security/raw/official/out/s10-e2e.json)). A repeated `op_id` got the stored answer. | Not tested: the catalogue's counted form (marker count equals keystrokes before the cut), and the race with two real browsers (Node clients were used). |
| TM-24 | Agent-approval misuse | PARTIAL | 17 / 0 | `answers.rs` passed with test-adapters: release builds answer nothing, the holder answers once, nothing is written after the deadline, and a change after the claim stops the key. s11 A5–A9 passed. The web has no "Always" button. | Not run on Windows. ci-connector does not build test-adapters. Outside target: no real provider adapter ships. |
| TM-25 | Unauthorized provider launch, flag injection | PARTIAL | 11 / 0 | One shared rule set for the task is used by the connector, Hub v2 and the M07 start route. s11 A12 passed. | Open item 23: on Hub-owned machines, an agent that is not installed is not refused before it starts. Windows `agents.detect` was not run. |
| TM-26 | Credential leakage | PARTIAL | 13 / 1 | The scan covered every file the run made: 88 files and 1,044 KiB, for 21 secret forms (87 files in the review run). No secret appeared outside its own key file (sec-off, sec-rev). The setup-token file is gone once the owner exists. `hub.key` is a 32-byte file with mode 0600. | You: turn setup-token logging off on the live Hub (open item 6). Not tested: QR codes (none found), and that mods never handle the seed. |
| TM-27 | Audit-log leakage or tampering | PASS | 17 / 0 | Three markers typed during the run were in neither audit store (28 Hub rows, 24 connector lines) nor in any log. Every destructive op had its audit entry: space removal in both stores, the session revoke, the forgotten machine and the revoked device (sec-off). | Note: `audit.jsonl` relies on Files never writing the app home. Its 5 MiB rotation can drop old lines. |
| TM-28 | Lockout or wrong attribution behind the tunnel | PASS | 13 / 0 | Behind the trusted proxy, 5 failures from address A locked out A (the sixth try gave 429), while address B still got 200. A client-supplied `CF-Connecting-IP` through a non-Cloudflare proxy was ignored ([m08-pairing.json](evidence/m08/s19/security/raw/official/out/m08-pairing.json)). | Outside target: the live Hub's setting is your step (open item 6). See also the proposed AR-7. |
| TM-29 | Automatic exposure of new endpoints | PARTIAL | 9 / 1 | In a default deployment every device route gave 404. Turning the owner toggle off made the routes 404 at once and closed live links. | [tm-results.json](evidence/m08/s19/security/tm-results.json) cites the S18 drills, whose images were built from `1c6ab7b`. The S19 release part's drill re-run also checked this on the `0.8.0-s19` image: connector and pairing routes gave 404 in both shapes ([casaos](evidence/m08/s19/release/rerun/drill-casaos.json), [self-host](evidence/m08/s19/release/rerun/drill-selfhost.json), 17:21:21–17:21:59). You: Cloudflare Access or a service token before turning connectors on (open item 8). |
| TM-30 | Same-user local programs type past the lease | **Accepted risk AR-2, not signed** | 2 / 0 | OBSERVED, as designed: while a web client held control, `hc send` on the owning machine still typed. The lease epoch and the holder did not change (sec-rev). The UI says "Local programs on <machine> can still type" (web unit suite). | Your sign-off. Not tested: that mods never handle the device secret. |
| TM-31 | Older desktops ignore the control lease | PARTIAL | 6 / 0 | A bug was found and fixed (S19-SEC-1). After the fix, a hello with `desktop_lease_support=false` shows `lease_enforced=false` in the API and on the bus. Controls: an app 0.7.9 hello gives false, and a supporting 0.8.0 hello gives true (sec-off). | Not written: a Playwright check of the "Shared input" header. |

## 4. Findings during S19

**Security part.** Source: [findings.json](evidence/m08/s19/security/findings.json).

| Id | Row | Kind, severity | What | State |
|---|---|---|---|---|
| S19-SEC-1 | TM-31 | product bug, low (latent: the shipped connector always reports lease support) | The Machines API, the sync bus and the Machines page said `lease_enforced=true` for a desktop whose hello said `desktop_lease_support=false`. The page then claimed "Enforced" where it must say "Shared input". Found when the new suite failed in dev run 1 (13:01:18–13:02:07). | Fixed in `gateway/src/machines.rs` and `link.rs`, uncommitted. New unit test, plus the e2e check. Limit: after a Hub restart, until the desktop's first hello, only the version rule applies (the desktop is offline then). |
| S19-SEC-2 | TM-14 | test fix | A router test crashed on the Windows runner's CRLF checkout. The runner's Hub unit step reported 188 passed, 5 failed (cited from ci-connector 46117738375). | Fixed. Verified on Linux only. The other 4 Windows failures are open (section 7). |
| S19-SEC-3 | TM-08 | test race | The "4409 hijack" check could miss a daemon that lives about 50 ms. | The check now asserts `started` (relaxed from `running`) and prints every condition. Passed 6 times with the relaxed check; under the original check review run 4 would have failed (section 3). |
| S19-SEC-4 | host safety | incident, medium | The sandbox Hub's test shells used your HOME, so Playwright runs appended test lines to your `~/.bash_history`. The file has exactly 500 lines, so older lines of your own history may have been cut. This was counted read-only: no content was printed. | Partly fixed: the test shell now saves no history, and the host snapshot records the file's size and time. Not done: `hub-start` still uses your HOME (the lead decides). Nothing in your file was cleaned or edited. |
| S19-SEC-5 | TM-02 | test gap | The static check missed path-qualified certificate-verifier code. | Fixed and self-tested: 8 of 8 forms caught, 2 of 2 safe lines passed. |
| S19-SEC-6 | TM-13 | test gap | Some refused Origin forms were sent to one route only. | All 4 forms now go to all 3 routes (12 probes, each exactly 403). |
| S19-SEC-7 | TM-30 | test gap | The OBSERVED record ignored its own condition. | Now OBSERVED only when the lease epoch and the holder are unchanged. |

**Review of the security pass.** It made 10 findings. All 10 were confirmed. Two parts stay open: the
throwaway HOME for every suite's Hub (finding 7) and the TM-31 Playwright banner check (finding 8)
([review.json](evidence/m08/s19/security/review.json)).

**Findings in other S19 parts that touch security claims:**

- **S19-PERF-1 (Hub).** After a Hub restart, the Hub reported desktops online before their links were back.
  - A desktop that never came back would have stayed "online".
  - Fixed: connector machines are set offline at Hub start. Uncommitted.
  - Source: [fixes.json](evidence/m08/s19/performance/fixes.json), written 16:27:09.
- **Release review finding 1 (high, packaging integrity).** The Linux packages held the desktop app built
  during the tests, not the release build.
  - The packaged hash was `26854395…`; the release build is `ce6d7dd1…`.
  - `ci-linux.yml` had the same step order, so CI packages could have the same problem. The ci-linux 0.6.0
    packages on `f6b4de8` (run 46117738364) were built in that order.
  - Fixed in the release script and in `ci-linux.yml`. Uncommitted. The `ci-linux.yml` change has not run on
    GitHub yet.
  - Source: [release review.json](evidence/m08/s19/release/review.json), written 17:27:05.
  - **The v0.6.0 Linux set you are asked to publish may have the same problem.** A read-only check after
    review (newly executed, 18:17:26–18:17:34) ran `strings | grep -E 'TestAppContext|VisualTestContext|test_support'`
    on the app in three archives. The v0.6.0 app (`db05e48b…`, from `release/v0.6.0/linux`, built from
    `b787985`) and the run-1 test build (`26854395…`) each have 1 hit,
    `gpui::app::test_context::VisualTestContext::simulate_close`. The release build (`ce6d7dd1…`) has 0.
    At `b787985` the gpui `test-support` features are enabled only under `[dev-dependencies]`, so a plain
    release build should not hold that symbol. That the v0.6.0 app is a test build is an inference, not proof.
    Before v0.6.0 is published, the lead should compare it with a clean release build of `b787985` (the S19
    app-is-release-build check) and repackage if they differ (section 10).

## 5. Accepted risks that need your sign-off

Gate 28 needs your sign-off on AR-1 to AR-6. In [ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md) every one
still reads "☐ not signed". AR-7 is proposed in that file's text but is not in its table yet (open item 15).

Please mark each one "accept" or "do not accept". "Do not accept" means it must be fixed before 0.8.0.

| Id | The risk, in plain words | What limits it | Evidence (cited) | Your decision | Sign-off |
|---|---|---|---|---|---|
| AR-1 | Someone who controls the TLS terminator (the Cloudflare edge, or a man in the middle that relays to the real Hub) could inject messages into a desktop's connection after a genuine sign-in. | The terminator already sees your password when you sign in. **After pairing, a desktop allows by default:** remote access, `view` (spaces, terminal output, agent status) and `layout_edit` (spaces, tabs and panes). `control`, start and end, Files, Git, `git_write` and agent answers stay off until you turn them on (TM-05, section 7). So by default such a relay can read every terminal's output and agent status and edit the layout, but not type or start anything. Each desktop has a local kill switch and its own audit log. There is no raw command passthrough. | Kill switch: desktop offline in 341 ms and 109 ms; forbidden ops never reach the core (TM-03, TM-09, TM-11 in [tm-results.json](evidence/m08/s19/security/tm-results.json)). | Accept for 0.8.0? Also choose how desktops reach the Hub: a LAN or private URL, or Cloudflare Access with MFA plus a service token (open item 8). | ☐ |
| AR-2 | Programs running as your user on a desktop (the `hc` tool, mods, agents) can type into a terminal even while a web client holds control. They can also read the connector's policy. | This is stated in the UI: "Local programs on <machine> can still type". Mods never handle the device secret: a design claim, **not tested** (TM-26, TM-30). | TM-30 OBSERVED: `hc send` typed and the lease did not change ([review run](evidence/m08/s19/security/raw/review/out/m08-security.json)). | Accept that your own OS user is trusted on your own machine? | ☐ |
| AR-3 | A compromised Hub can do anything on a desktop that the desktop's own settings allow. | After pairing, a desktop allows by default remote access, `view` and `layout_edit` (as in AR-1); everything else is off until you turn it on. Each desktop has local shared folders, a kill switch and a local audit log. Since the S14 narrowing, Files never writes dotfiles, and Git writes are off by default. **Residual:** open item 27(h), section 7: with Files and Git both on, a client can still get a program run. | TM-11 tests ([tm-results.json](evidence/m08/s19/security/tm-results.json)). | Accept? Keep each desktop's capabilities narrow. | ☐ |
| AR-4 | You approve an attacker's pairing request without comparing the fingerprint. | Requests only arrive while you have a window open. They need your code, the "fingerprint matches" tick and a fresh step-up, and one device per window. | TM-05: no tick gives 422, no step-up gives 403 ([m08-pairing.json](evidence/m08/s19/security/raw/official/out/m08-pairing.json)). | Accept (it is a human step)? | ☐ |
| AR-5 | Right after a web client takes control, a keystroke on the desktop can still land for a short moment. | The bound is measured and must be 1 s or less. | S19 run: web take to desktop watching, p50 181 ms, p95 203 ms, max 440 ms over 50 takeovers (s10 N4, [s10-e2e.json](evidence/m08/s19/security/raw/official/out/s10-e2e.json), 13:41:54–13:43:57). | Accept this window? | ☐ |
| AR-6 | Connecting to a desktop's session starts that session's core when the desktop app is not running. | It is the same user and the same session. herdr-core 0.1.22 cannot connect only to an existing core. | No test: a documented behaviour ([ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md)). | Accept until upstream offers a connect-existing option? | ☐ |
| AR-7 (proposed) | When the trusted proxy runs on the Hub's own host (cloudflared on the CasaOS tile, or the self-host Caddy), any local account on that host can choose the client address the Hub records. That defeats the per-address sign-in limit; the global limit of 30 failures per 10 minutes still applies. | This is safe on a single-person host. On a shared host, leave `REA_GW_TRUSTED_PROXIES` empty. | No test, by its nature ([ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md), "Deployment security"). | Add it to the table and accept, or change the deployment. | ☐ |

## 6. S14 security history (Files and Git on owning machines)

### What happened

S14 added Files (browse, upload, rename and so on) and Git on each machine (#48). The question each review
asked was: can a browser client with Files access make the desktop run a program, even with control and
start turned off? Each review round found a new way.

After five rounds, you approved a change of approach on 2026-11-28, the "narrowing" (#10). Instead of closing
holes one by one, Files and Git were narrowed so that the whole class of attack cannot happen.

| Step | Date | Verified findings | The serious ones | Issue |
|---|---|---|---|---|
| Review round 1 | 2026-11-27 | 11 (1 high, 4 medium, 6 low) | Files could write inside `.git`, so a planted git setting ran a command on the next stage or diff. | #3 SEC-01 |
| Review round 2 | 2026-11-27 | 9 (1 high, 3 medium, 5 low) | Git folders without a `.git` name (`.bare`, `proj.git`, an in-root link) were still writable. A complete bare repository could be planted (medium). | #4 SEC-02 |
| Review round 3 | 2026-11-28 | 3 (2 high, 1 low) | A duplicate, raced by a client, could build a repository with the client's settings. Files could read and write the connector's own folder (`policy.json`, `device.key`). | #5 SEC-03, #6 SEC-04 |
| S11–S14 integration review | 2026-11-28 | 8 (2 medium, 6 low) | None high. For example, the task rules now also apply on the M07 start route. | — |
| Review round 4 | 2026-11-28 | 10 (2 high, 5 medium, 3 low) | Files that git's settings include were writable. Opening the Agents page could run a planted shell startup file. | #7 SEC-05, #8 SEC-06 |
| Review round 5 | 2026-11-28 | stopped for the narrowing | Dotfiles linked with GNU stow were not protected. This was found by code reading and not reproduced. | #9 SEC-07 |
| **Narrowing** | 2026-11-28 | design change, approved by you | (see below) | #10 |
| Narrowing review (one bypass review, one regression review) | 2026-11-28 | 20 (2 high, 1 high for test safety, 5 medium including 1 by the reviewer, 1 low-medium, 10 low, 1 regression) | Windows AppData, the Startup folder and PowerShell profiles were writable. The dotfile-link check stopped after 4,096 entries and then protected nothing more. Files that `.bashrc` sources were writable. | #59 SEC-09, #60 SEC-10, #61 SEC-11 |
| First real Windows CI run | 2026-11-28 | Windows path spellings for SEC-09 | — | #59 |

Sources:
- the counts per round: [s14/review.json](evidence/m08/s14/review.json) and
  [integration-s11-s14/review.json](evidence/m08/integration-s11-s14/review.json) (written 03:02:27);
- the narrowing and its review: [contract-amendments.md](evidence/m08/contract-amendments.md), sections
  "S14 narrowing" and "S14 narrowing review";
- the issue texts: read with `gh` for this report (section 11).

### What the narrowing changed

These rules apply on every machine: desktops, the Hub's own core and Hub-SSH machines.

- **Files never writes a dot path.** No Files write (create, upload, rename, move, duplicate, trash) may name a
  path with a component that starts with `.`. That covers `.git`, `.gitattributes`, `.config`, `.ssh`,
  `.bashrc` and so on, and their Windows short-name spellings. The answer is `422 protected_path`. Reading is
  unchanged.
- **Git is read-only by default.** Status, diff and the branch lists still work. Stage, unstage, commit and
  worktree add need a separate switch, `git_write`, which is off by default.
- **Submodules never run anything.** Git is always run with flags that keep submodule diffs short.
- **Older protections stay** as a second layer: the app home, git's settings and includes, the startup files
  and the trash.

### Your decisions (binding, 2026-11-28)

From [contract-amendments.md](evidence/m08/contract-amendments.md), "S14 narrowing review".

1. **Strict dotfiles stay for 0.8.0.** There is no allowlist. Project dotfiles such as `.env`, `.gitignore`,
   `.github/` and `.vscode/` cannot be changed from Files; you change them on the machine itself.
2. **Live Hub git writes stay off.** `REA_GW_GIT_WRITE` is empty in the CasaOS and self-host files. To turn
   commits on for the Hub's own machine, set it to `@hub` and restart the Hub. A commit runs the repository's
   own hooks.

### How the issues were closed

Read with `gh` for this report, 17:47:45–17:50:29 (newly executed). Closing times are in UTC (Z).

| Issue | Title | Closed | Fix comment says |
|---|---|---|---|
| #3 SEC-01 | Files could plant git settings that run a command | 2026-11-28T00:10:49Z | fixed in 6f8dd4c/92ecf24 |
| #4 SEC-02 | Git folders without a .git name could still be edited | 00:10:53Z | the same |
| #5 SEC-03 | Duplicate could build a new git repository | 00:10:55Z | the same |
| #6 SEC-04 | Files could rewrite the connector's own policy and key | 00:10:56Z | the same |
| #7 SEC-05 | Git settings pulled in from other files were not protected | 05:40:45Z | the same |
| #8 SEC-06 | Opening the Agents page could run a planted shell startup file | 05:40:48Z | the same |
| #9 SEC-07 | Linked dotfiles (GNU stow) are not protected | 05:40:51Z | the same |
| #10 | Files and Git safe by design for 0.8.0 (the narrowing) | 05:40:53Z | the same |
| #48 | S14 Files and Git on owning machines | 05:40:56Z | the same |
| #59 SEC-09 | Windows startup files and AppData are not protected | 05:41:03Z | fixed in 92ecf24 and, for Windows path spellings, e916e95; verified on the windows-2022 runner, ci-connector 46112286738. (That run's conclusion is failure: the SEC-09 tests passed in it, but its Windows job failed in the connector harness step, fixed in `f6b4de8`. The whole Windows job passed in 46117738375 on `f6b4de8`. Read with `gh run view` after review, 18:17:44–18:17:48, newly executed.) |
| #60 SEC-10 | Dotfile link check stops after 4,096 entries (fails open) | 05:40:58Z | fixed in 6f8dd4c/92ecf24 |
| #61 SEC-11 | Files that .bashrc sources are not protected | 05:41:01Z | the same |

What the comments add:
- The "fixed in 6f8dd4c/92ecf24" comments cite the lead's check of 2026-11-28 08:36–08:50 (protocol 161,
  connector 195/201, gateway 206, clippy clean) and PR #62's CI.
- #3 to #6 were filed after they were already fixed. The project board's workflow closed each one 2 to 3
  seconds after it was created (created 00:10:47Z–00:10:53Z), as their comments say.

**Still open with the security label: #57, SEC-08, desktop dependency security update.**
- Branch `fix/desktop-security-deps` takes the desktop lockfile from 19 advisories to 1. The one left is the
  RSA advisory RUSTSEC-2023-0071, which comes through `llrt_crypto`.
- The lockfile change is not committed, and the branch has never been pushed
  ([gates.json](evidence/m08/s19/gates.json), gates 1 and 2).

**S19 re-check of the S14 fixes (cited, S19 run).** The TM-19 and TM-11 rows above:
- `files.rs`, `narrowing.rs` and `person_home.rs` passed;
- the Hub guard tests passed;
- m08-files passed 50/0, including the Hub-SSH dotfile checks;
- the Windows tests are cited from ci-connector 46117738375: `windows.rs` 13 passed, 1 ignored.

## 7. Residual risks (known, open, not hidden)

| Risk | Why it matters | Where it stands | Who decides |
|---|---|---|---|
| **Open item 27(h): programs a repository names at paths without a dot.** A repository's own config can name a program at a work-tree path without a dot, for example `filter.x.clean = sh tools/clean.sh`, `lefthook.yml`, or an `include.path` into the work tree. | With Files and Git both on for a folder, a client can replace that program through Files. Git then runs it on the next status or diff (read ops), or on a commit when `git_write` is on. The desktop's own Changes and Files panels run such a filter too, whenever they are open on that repository. | Narrowed by the S14 narrowing (dot paths are protected) but **not closed**. The S14 narrowing review rated the desktop-panel route **Medium** (open-items row 27); the Hub git-read route has no recorded severity. It is not filed as a GitHub issue: the security-label list read for this report shows none. Source: [open-items.md](evidence/m08/open-items.md), row 27. | The lead decides the technical response (open-items row 27, owners of (h) and (k)). You see it when you sign AR-3 (section 5). Until then, do not turn on Files and Git together for a repository you do not trust. |
| Other gaps in the dotfile protection | Some dotfiles are not covered: links deeper than three levels below the home folder, links under `~/.cache`, and dotfiles that an install script copies rather than links. On Windows the short-name rule is only lexical. | Listed in row 27(h). | Lead |
| A shared folder that is or holds your home folder | Since S14 review round 4, `policy set` refuses such a folder unless you pass `--allow-home-root`. With Files on, such a folder still lets a client read every file in it. | This is a default chosen "until the owner decides otherwise" ([contract-amendments.md](evidence/m08/contract-amendments.md), binding). | You may change it; no action keeps it. The lead tracks it and may propose keeping it or going back to warn-only (open-items row 27 (i)). |
| **The pairing default policy (TM-05)** | At approval the connector writes a default policy with remote access, `view` and `layout_edit` on (`protocol/rea-protocol/src/wire_connector.rs`, `Capabilities::default` and `LocalPolicy::default`; `connector/src/policy.rs`, `write_default_if_absent`). So after pairing, a compromised Hub or a relay at the TLS terminator can by default read every terminal's output and agent status and edit spaces, tabs and panes, with no further step by you. Typing, starting, Files, Git and answers stay off. | Documented here and in section 5 (AR-1, AR-3). [ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md) still says "default-deny capabilities" (its trust-boundary table, rows TM-03, TM-05 and TM-11, AR-1 and AR-3), which overstates it; that wording is left for the lead to correct (gate 3). | You, when signing AR-1 and AR-3 (you can turn `view` or `layout_edit` off per desktop); the lead, whether the default should change |
| Windows is tested only on GitHub's runner | The Windows Files cases (a junction swapped in during a write, ADS, `CON`, `\\?\`, the Recycle Bin) are not written (27(a)). The Windows desktop has not been run. Credential Manager was checked only on the runner. | PARTIAL on TM-01, 11, 19, 22, 24 and 25. | Needs a Windows PC and you |
| TM-25 on Hub-owned machines | An agent that is not installed is not refused before it starts. The login shell says "command not found" and nothing is launched (open item 23). | Not fixed. | Lead |
| TM-18 and the M07 v1 machine routes | `POST /api/v1/machines` and `DELETE /api/v1/machines/{name}` need no step-up and no confirmed host key (26(f)). The image also sets no explicit `StrictHostKeyChecking yes` (26(c)); OpenSSH's default still refuses unknown keys. | Not changed. | Lead (contract decision) |
| TM-31 banner, TM-23 counted form, TM-21 desktop responsiveness | These tests are not written or not measured (section 3). | Open | Lead |
| Hub unit tests on Windows | Besides S19-SEC-2, 4 tests fail on the Windows runner: 3 in `files_v2` and 1 in `workspace`. The step does not gate, because the Hub ships for Linux only. | Not investigated ([findings.json](evidence/m08/s19/security/findings.json), `open_issues`). | Lead |
| Desktop dependencies | The desktop lockfile has 19 advisories, reported as a warning (SEC-08, #57). | Fix branch not committed (section 6). | Lead, then your approval to push |
| Test tooling uses your HOME | Suites that start a sandbox Hub without the neutral test shell give that Hub's core your shell and HOME (S19-SEC-4, not done). | Open | Lead |
| Version mix during development | An older M08 Hub cannot read a newer connector's `protected_path`, `read_only` or `git_write`, so the two must ship together (open item 27(g)). 0.7.0 Hubs have no connector link. | Documented | — |

## 8. Dependency audits and CI (cited)

- **Blocking `cargo audit`** (security-check run 46117738428 on `f6b4de8`): 0 vulnerabilities in the gateway
  (155 crates), the connector (196) and `protocol/rea-protocol` (55). The connector has 3 allowed
  "unmaintained" warnings (`zbus_names`, `zvariant`, `zvariant_derive`;
  [ci-pr62.json](evidence/m08/s19/test-report/ci-pr62.json), dependencies job).
- **npm audit:** 0 vulnerabilities.
- **Desktop lockfile:** 19 advisories, reported as a warning, not blocking.
- Source for these three: [gates.json](evidence/m08/s19/gates.json), gates 1 and 29, logs read by the
  assessors at 17:31:36.
- **PR #62 checks on `f6b4de8`:** 8 of 8 pass (read for this report, 17:49:12–17:49:13, newly executed):
  - ci-connector Linux and Windows (46117738375);
  - security-check (46117738428);
  - ci-web (46117738327);
  - ci-linux (46117738364);
  - ci-windows (46117738352).

None of these runs contains an S19 change.

## 9. What this report does not show

- **Results after the commit.** The results apply to `f6b4de8` plus the uncommitted S19 tree (section 2).
  The end-to-end and GUI suites, and six of the eleven Playwright specs, were not re-run after the later
  S19-PERF-1, S19-PERF-2 and version changes.
- **Windows hardware.** No Windows PC was used. Every Windows result comes from GitHub's runner.
- **Real devices and other browsers.** No real phone or tablet was used. The new TM-15 and TM-16 browser
  checks run in Chromium only.
- **The live Hub.** It was not touched: the live tile, its settings and Cloudflare are unchanged.
- **The design documents.** They are not reconciled yet (open items 7 and 15; gate 3 is PARTIAL).
  [ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md) still says "Status: design (M08, not yet implemented)" and
  "Test catalogue (planned)", although its "Where" column now points at tests that exist. It also says
  "default-deny capabilities" for desktops (trust boundaries, TM-03, TM-05, TM-11, AR-1, AR-3), which the pairing default policy does
  not match (section 7). This report did not edit that file.

## 10. What we need from you

1. **Sign or reject AR-1 to AR-6, and decide on AR-7** (section 5). Section 5 states the real default after
   pairing (remote access, `view` and `layout_edit` on) and the 27(h) residual under AR-3.
2. **For information: open item 27(h)** (section 7). The lead decides the technical response
   (open-items row 27). Keep in mind that Files and Git together on a repository you do not trust can still
   run a program the client wrote.
3. **Optional: the `--allow-home-root` default** (open item 27(i)). It stays unless you decide otherwise.
4. **Live Hub, when you choose** (these are steps only you can authorize):
   - set `REA_GW_LOG_SETUP_TOKEN=0` now that the owner exists (open item 6);
   - before you turn on desktop connections, put Cloudflare Access or a service token in front of them
     (open item 8).
5. **Your `~/.bash_history`.** Test lines were appended to it on 2026-11-28 (S19-SEC-4). It has exactly 500
   lines, so older lines may have been cut. Nothing was cleaned up; whether to clean it is your choice.
6. **Windows checks on a real PC** when you can: pairing, control and Files (section 7).
7. **Before you OK publishing v0.6.0:** its Linux app may be a test build (section 4). Let the lead compare
   it with a clean release build first (handoff, section 5).

## 11. How this report was made

**No test, build, sandbox or GUI was run for this report.** Every test result is cited from the files named
above. I ran only these read-only commands (newly executed, 2026-11-28):

| Time (+05:30) | Command | Observed |
|---|---|---|
| 17:46:54 | `git log --oneline -3`, `git status --short` | HEAD `f6b4de8`; 29 tracked files modified, 7 untracked paths |
| 17:47:45–17:47:51 | `gh issue view` for #3–#10, #48, #59–#61 (title, state, dates, labels) | all 12 closed |
| 17:47:55–17:48:07 | `gh issue view` for the same 12 (body, last comment) | each has a fix comment (section 6) |
| 17:48:10–17:48:12 | `gh issue list --state all --label security`, and a search for "SEC-08" | 12 issues: 11 closed, 1 open (#57) |
| 17:48:14–17:48:15 | `gh issue view 57` | open, backlog |
| 17:49:12–17:49:13 | `git rev-parse HEAD origin/feature/m08-unified-ecosystem`, `gh pr checks 62` | both `f6b4de8`; 8 of 8 checks pass |
| 17:50:25–17:50:29 | `gh issue view` for #7–#9 and #59–#61 (where each was found) | the rounds in section 6 |
| 17:46–17:53 | Python reads of the evidence files; `sha256sum` of `gateway/src/{machines,link,main,api_v2}.rs` | the hashes match those listed in [tests.json](evidence/m08/s19/release/tests.json) |

**Corrections after review (18:13–18:37).** A review of the four reports made 33 findings. The corrections in
this report (TM-08, TM-17, sections 1, 2, 4, 5, 7, 8, 10) and the commands run for them are in
[reports/review.json](evidence/m08/s19/reports/review.json). Newly executed for them, all read-only: the
`strings` check of section 4 (18:17:26–18:17:34), `gh run view 46112286738` and `46117738375` and
`gh pr checks 62` (18:17:44–18:17:51; 8 of 8 checks still pass, head `f6b4de8`), and reads of the code
behind the pairing default policy. One docs check ran in a sandbox device through `heavy.sh` (18:30:32):
this report passes it.
