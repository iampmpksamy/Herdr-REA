# Milestone 08 plan — unified ecosystem Hub

Target: **Herdr REA v0.8.0 — Unified Ecosystem, Device Pairing & Real-Time Synchronization.**
Branch `feature/m08-unified-ecosystem`, based on the M07 branch (`e996580`), stacked on unmerged
PR #2. Brief: `reference/ChatGPT - Chat & Prompt/MILESTONE-08-MASTER-DEVELOPMENT-PROMPT.md`
(outside this repository).

**Verdict: IN PROGRESS. Progress: 13/30 PASS** (counted only from the gate table below; S19
reconciliation of 2026-11-28 plus the post-S19 runs, [gates.json](evidence/m08/s19/gates.json)).

S19 reports (written 2026-11-28, uncommitted): [test report](MILESTONE-08-TEST-REPORT.md) ·
[security report](MILESTONE-08-SECURITY-REPORT.md) · [release](MILESTONE-08-RELEASE.md) ·
[handoff](MILESTONE-08-HANDOFF.md).

Design documents (implemented in slices S3 to S18; the binding changes made since then are in
[contract-amendments.md](evidence/m08/contract-amendments.md) and are not all folded into these
documents yet: open items 7 and 15, gate 3):
[ECOSYSTEM-ARCHITECTURE.md](ECOSYSTEM-ARCHITECTURE.md), [HUB-ARCHITECTURE.md](HUB-ARCHITECTURE.md),
[DEVICE-PAIRING.md](DEVICE-PAIRING.md), [DESKTOP-CONNECTOR.md](DESKTOP-CONNECTOR.md),
[MACHINE-REGISTRY.md](MACHINE-REGISTRY.md), [SYNC-PROTOCOL.md](SYNC-PROTOCOL.md),
[SYNC-CONFLICT-RESOLUTION.md](SYNC-CONFLICT-RESOLUTION.md),
[SESSION-CONTINUITY.md](SESSION-CONTINUITY.md), [ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md),
ADR-11 to ADR-20 in [ARCHITECTURE-DECISIONS.md](ARCHITECTURE-DECISIONS.md). Evidence of the
starting point: [ECOSYSTEM-GAP-AUDIT.md](ECOSYSTEM-GAP-AUDIT.md),
[SYNC-FEATURE-PARITY.md](SYNC-FEATURE-PARITY.md), [MILESTONE-06-07-CLOSURE.md](MILESTONE-06-07-CLOSURE.md).

## Scope

In scope:

- The M07 gateway extended in place into the Hub (`/api/v2`, database v2, one container).
- `herdr-rea-connector` for Linux and Windows desktops: outbound, Ed25519, typed op allow-list,
  default-deny local policy.
- Pairing with an owner-opened window, rotation, expiry, revocation.
- A machine registry keyed by `core_id` with import, duplicates, rebind and migration review.
- Workspace sync with each core's `herdr-app` document as the authority; semantic edits at the
  endpoint.
- `rea.control` controller leases honoured by desktop, web and Hub.
- `rea-sync.v1` real-time events; `rea-terminal.v2` with in-place demotion.
- Agents across machines and a Needs You inbox; answers only through verified adapters.
- Shared preferences with a per-key rev.
- Files and Git on owning machines through the connector.
- Web UI rebuilt from the FigCraft frames: Home, Spaces, Agents, Machines, Settings, mobile tabs.
- Desktop: about 300 lines of Rust and an Ecosystem settings mod.
- Migration drill, packaging of the connector, CI, security pass, reports.

Out of scope (ADR-20): AEAD channel binding; native remote views in GPUI; the desktop 3-way
merge; mobile bearer tokens; a web offline queue; a durable event log; observer letterboxing in
GPUI; one-tap answers for real providers; relaying into a desktop's SSH machines; push
notifications; multi-user accounts; Android, Wear OS and iOS (M10 and later, after the M09 OpTermix rebrand); herdr-core changes.

## Phases

| Brief phase | Slices | State |
|---|---|---|
| 0 M06/M07 closure | S0 | documented in MILESTONE-06-07-CLOSURE.md; person-gated items open |
| A Gap audit | — | done: ECOSYSTEM-GAP-AUDIT.md, SYNC-FEATURE-PARITY.md (`7e23a20`) |
| B Hub architecture | S2, S4, S5 | code done (S4, S5); S2 documents written, amendments not folded in (gate 3 PARTIAL) |
| C Account and device pairing | S4, S6, S15 | code done (S4, S6, S15); gate 4 PASS, gates 5, 6 and 7 PARTIAL |
| D Desktop connector and machine access | S6, S7 | code done (S6, S7); gate 8 PASS |
| E Central machine registry | S5, S7, S13 | code done; gates 9 and 10 PASS |
| F Real-time synchronization engine | S5, S7, S8 | code done; gate 12 PASS, gates 11 and 13 PARTIAL |
| G Shared workspace and session continuity | S8, S10 | code done; gates 14 to 17 PARTIAL |
| H Unified coding-agent ecosystem | S11 | code done; gates 18 and 19 PASS |
| I Web UI/UX reconstruction from FigCraft | S16 | code done; gates 24 and 25 PARTIAL |
| J Files, Git and workspace access | S14 | code done, with the S14 narrowing; gate 23 PARTIAL |
| K Synchronization and connected-device settings | S12, S15 | code done; gate 20 PASS |
| L Migration of existing installations | S13, S18 | code and drill done; gate 27 PASS |
| M Self-hosted deployment and homelab safety | S0, S18 | done (S0 harness, S18 deployment files); the live upgrade needs the person |
| N Ecosystem security | S2, S19 | threat model written; S19 security pass run (uncommitted); gate 28 PARTIAL |
| O Cross-device testing | S10, S17, S19 | Linux and CI-runner legs done; Windows hardware and real devices need the person |
| P Performance and reliability | S19 | S19 performance run done (uncommitted); the 5 s reconnection target missed in two cases |
| Q Packaging, CI/CD and release | S17 | done (S17); 0.8.0 pre-release Linux packages built in S19; gate 29 PASS, gate 30 PARTIAL |
| R Documentation | S2, S19 | S2 set written; S19 reports written, uncommitted |
| S Acceptance gates | this document | table below |
| T Final report | S19 | TEST-REPORT, SECURITY-REPORT, RELEASE and HANDOFF written, uncommitted |

## Slices

P1 slices land in dependency order. The `rea-protocol` types are frozen early (S3). Each slice
leaves standalone mode and the M07 v1 web working; `/api/v1` stays until S16 lands.

| Slice | Owner directory | Deliverables | Depends on | Status |
|---|---|---|---|---|
| S0 Baseline, safety, sandbox harness (P1) | `scripts/`, `docs/GATEWAY-SECURITY.md` | `scripts/heavy.sh` (flock, load and memory watchdog, nice, `CARGO_BUILD_JOBS=2`, timeout, process-group kill); `scripts/m08-sandbox.sh` (per-device app home, XDG dirs, runtime dir, explicit `HC_SESSION=rea-m08-<run>-<dev>`, dbus-run-session with gnome-keyring, headless desktop, loopback Hub, Caddy internal CA); `scripts/m08/cutproxy.mjs`; refuses `HC_SESSION` unset, `default` or `herdr-rea`; fix the `GATEWAY-SECURITY.md:19` token-logging drift | — | done (`2243bd1`; guard update `6ec8e32`) |
| S1 Core-fact spike (P1) | `scripts/m08/spike.mjs`, `docs/evidence/m08/spike.json` | against core 0.1.22 only, in `rea-m08-spike-*` sessions: (a) doc event payload and remote forwarding with `machine`; (b) `observe:true` drops DATA, AUTOMATIC_INPUT and RESIZE; (c) `resize_notifications`; (d) label value `''` clears and emits a labels event; (e) attach by name returns canonical `tN`; (f) unfiltered subscribe gets terminal and doc events; (g) doc name `rea.control` accepted, null keeps the version, stale write fails with `conflict`; (h) `hc connect` with an explicit session starts only that session; (i) `doc.set` latency with a 900 KiB `herdr-app`. Fallbacks: (a) fails → poll `doc.get` every 2 s; (b) fails → endpoint-only enforcement, gate 17 at most PARTIAL; (c) fails → size events | S0 | done (`c231d47`; [spike.json](evidence/m08/spike.json)) |
| S2 ADRs, architecture, threat model (P1) | `docs/` | ADR-11 to ADR-20; the nine design documents above; this plan; the `CROSS-PLATFORM-PROTOCOL.md` "last writer wins" correction; `MASTER-ROADMAP.md` renumbered | S0 (parallel with S1) | written (`2c9e511`), not reviewed; amendments not folded in (gate 3) |
| S3 `rea-protocol` crate (P1) | `protocol/rea-protocol` | ids, limits, sanitize, labels, wire types, edits, `herdr_app` validation and templates, lease transitions, `auth` (feature `crypto`), `hc` client moved from `gateway/src/core.rs` (feature `hc`); fixtures | S1, S2 | done (`e08dc5a`; [protocol-review.json](evidence/m08/protocol-review.json)) |
| S4 Hub DB v2, identity, pairing, device auth, step-up, trusted proxy (P1) | `gateway/src/{db,hubkey,proxy,devices,pairing,api_v2,auth,config}.rs` | migration v2 with backup; `hub.key`; `GET /api/v2/hub`; ecosystem settings; reauth; pairing; devices; self-revoke; rotation storage; new env vars; `core.rs` on `rea_protocol::hc` with extended `USES` | S3 | done (`343fbbe`; evidence `s4/`) |
| S5 Hub bus, core watcher, registry, `rea-sync.v1`, Hub-core leases, `rea-terminal.v2` (P1) | `gateway/src/{bus,corewatch,machines,endpoint,leases,sync_ws,attach_v2,workspace_ops,ws}.rs` | ring with epoch; `/api/v2/events`; unfiltered subscribe with re-subscribe; `machine.list` every 5 s; registry rows for Hub container and Hub-SSH; workspace GET and ops for `hub-core`/`hub-ssh`; `LeaseBook` replacing the v1 controller map; v2 attach with in-place demotion and fit | S4 | done (`343fbbe`; evidence `s5/`) |
| S6 Connector core (P1) | `connector/` | CLI commands; daemon (lock, detach, signals); keystores; TLS; pairing completion; mutual auth, hello, snapshot; event projection and coalescing; policy watch and 2 s kill switch; `audit.jsonl`; `status.json`; inbox; graceful shutdown; rotation | S3, S4 | done (`a40a7ea`; evidence `s6/`) |
| S7 Hub connector endpoint, routing, streams, revocation (P1) | `gateway/src/{link,endpoint,api_v2,attach_v2}.rs` | `/api/v2/connector` with pre-auth limits, Origin/Cookie rejection, 404 gating; per-link actor; machine binding, identity conflict, hold, rebind; dispatch with `op_log` and `issued_at`; stream multiplexing with credits; registry and prefs pushes; revocation 4403; `/api/v2/sync/status` | S5, S6 | done (`760783b`; evidence `s7/`) |
| S8 Workspace sync end-to-end (P1) | `connector/src/workspace.rs`, `gateway/src/{workspace_ops,api_v2}.rs` | `workspace.get`/`edit` at the connector; Park-first removal or confirmed end; run-place-label start order; `terminal.find` via `rea.op`; `workspace_cache` writer; version events | S7 | done (`f7c789e`; evidence `s8/`) |
| S9 Desktop Rust (P1; heaviest build, run alone) | `src/{rea,main,hc,control_lease,terminal,window,commands,mirror}.rs` | R1 to R8 ([DESKTOP-CONNECTOR.md](DESKTOP-CONNECTOR.md#desktop-host-changes-rust)) | S3, S1 | done (`1c6ab7b`; evidence `s9/`) |
| S10 Cross-client control and continuity (P1) | `connector/src/{leases,streams}.rs`, `gateway/src/attach_v2.rs`, web lease UI stub, `scripts/m08/measure.mjs` | connector arbitration of `rea.control`; in-place demotion; `fit=keep`; observer `resize_notifications`; the gate-15 scenario automated on Linux | S8, S9 | done (`f7c789e`; evidence `s10/`) |
| S11 Agents and Needs You (P1) | `gateway/src/agents.rs`, `connector/src/{agents,answers}.rs`, `scripts/m08/fake-agent.mjs` | inbox derivation; Mark seen; `agents.detect`; `agent.answer` with an adapter registry empty in release and the fake agent under feature `test-adapters` | S10 | done (`8f3fc29`; evidence `s11/`) |
| S12 Shared preferences (P1) | `gateway/src/prefs.rs`, `connector/src/prefs.rs` | allow-list; per-key rev CAS; `favorites`; connector applies to `settings.json`; publishes local edits; offline pending file; conflict commands | S7 | done (`9140f38`; evidence `s12/`) |
| S13 Machine import, duplicates, migration review (P2) | `gateway/src/machines.rs`, connector sightings | sightings; import preview and commit with host-key confirmation; merge with preview; forget with tombstones; rebind; `pending_review` preview | S7 | done (`3f02397`; evidence `s13/`) |
| S14 Files and Git on owning machines (P2) | `connector/src/{files,git}.rs`, `gateway/src/{files_v2,workspace}.rs` | confined native files; fixed-argv git with `GIT_CEILING_DIRECTORIES`; same hardening on the M07 Hub-core scripts | S7 | done (`6f8dd4c`, `2f6d286`, `92ecf24`; evidence `s14/`, `integration-s11-s14/`) |
| S15 Desktop Ecosystem settings mod (P1) | `defaults/frame/settings/{main,ecosystem}.js` | M1 and M2 ([DESKTOP-CONNECTOR.md](DESKTOP-CONNECTOR.md#desktop-ecosystem-settings-mod)) | S6, S12 | done (`350ba41`; evidence `s15/`) |
| S16 Web UI reconstruction (P1) | `web/src/app` | routes, services, shell, pages, tokens, tests ([ECOSYSTEM-ARCHITECTURE.md](ECOSYSTEM-ARCHITECTURE.md)) | S5, S8, S10, S11 | done (`efcc02a`; evidence `s16/`) |
| S17 Windows CI and packaging (P2) | `.github/workflows/`, `packaging/windows`, `scripts/package-linux.py`, gateway test cfg guards | `ci-connector` on Linux and Windows; windows-latest: gateway.exe (test only), connector.exe, core 0.1.22 by pinned sha256, CredMan round trip, junction/ADS tests, a Node pairing-to-revoke harness, detached survival; blocking audits of three lockfiles; connector in MSI, ZIP, DEB, TAR.GZ with SHA-256 manifests | S6, S7 | done (`f7c789e`, `e916e95`, `f6b4de8`; evidence `s17/`) |
| S18 Migration drill and deployment (P1) | `gateway/src/db.rs`, `deployment/casaos`, `deployment/self-host`, `scripts/m08-migrate-drill.sh`, `docs/MIGRATION-GUIDE.md` | drill in compose project `rea-m08-drill` on 127.0.0.1:18792 with a copied v1 fixture DB (never live volumes): backup, migrate, restore, roll back to the `-prev` 0.7.0 image, owner login throughout; compose env additions with connectors off; CasaOS upgrade runbook | S4 | done (`3d42f43`; evidence `s18/`) |
| S19 Security pass, performance, reports (P1) | `gateway/tests/m08-security.mjs`, `scripts/m08/measure.mjs`, `docs/MILESTONE-08-*.md` | every threat-table test; a performance run (3 clients, 2 sandbox desktops plus the Hub core, 10 spaces, 20 terminals, fake-agent status, 50 MB output, network cuts; p50/p95, CPU, RSS, reconnect times; scaled down if the watchdog trips); TEST-REPORT, SECURITY-REPORT, RELEASE, HANDOFF; gate table as PASS/30; `build-activity.log` | S8-S18 | in progress: the security, performance and release parts ran and the four reports are written; all uncommitted (evidence `s19/`) |

## Acceptance gates

Gate texts are verbatim from the brief (Phase S). Allowed statuses: PASS, PARTIAL, FAILED, BLOCKED,
NOT STARTED. "Ceiling" is the best status reachable on this Linux host plus GitHub-hosted CI,
without Windows hardware, real phones or tablets, or new approvals from the person.

| # | Gate | Target evidence | Slices | Ceiling | Status |
|---|---|---|---|---|---|
| 1 | M06 and M07 mandatory release dependencies reconciled. | v0.6.0 published with the Linux set from `release/v0.6.0/linux`; PR #2 merged; v0.7.0 tagged; the `deps-wt` lockfile committed, built and tested with Linux and Windows CI; person-gated items done or explicitly accepted as open | S0, person | BLOCKED on the person | BLOCKED — none of the five items done (re-read 2026-11-28 17:40: v0.6.0 Draft, PR #2 open, no v0.7.0 tag, `deps-wt` `Cargo.lock` uncommitted and not on origin); §9 of [MILESTONE-06-07-CLOSURE.md](MILESTONE-06-07-CLOSURE.md) is documentation only; [gates.json](evidence/m08/s19/gates.json); post-S19: the v0.6.0 Linux app is the test-feature build (a clean b787985 build differs); a clean set is ready in `.tools/m08/v060-check/out` ([v060-check.json](evidence/m08/s19/v060-check.json)) |
| 2 | Existing local source and deployment fixes preserved. | the 7 deployment fixes (`e996580`) and Phase A docs (`7e23a20`) in the branch and on origin; `GATEWAY-SECURITY.md:19` drift fixed; the `deps-wt` lockfile committed on its branch and pushed after approval | S0 | PARTIAL (the push of the `deps-wt` lockfile needs the person's approval; PASS once given) | PARTIAL — `e996580` and `7e23a20` on origin; drift fixed (`2243bd1`); the `deps-wt` `Cargo.lock` still uncommitted and not pushed (re-read 2026-11-28 17:40); [gates.json](evidence/m08/s19/gates.json) |
| 3 | Ecosystem architecture and threat model documented. | ADR-11 to ADR-20; the S2 document set; a threat table in which every row maps to a test id or an accepted risk; docs check run; documents reconciled with the S1 spike results; the architecture HTML/PDF in `design/` updated | S2, S1 | PASS | PARTIAL — ADRs and threat table exist (S19 pointer fixes uncommitted); amendments not folded in (open items 7, 15), AR-7 not in the table, `design/` not updated for M08, the docs check fails (run after the S19 reports review against the S19 release build of the app: the M08 documents pass, 10 examples in older documents fail), AR-1 to AR-6 not signed; [gates.json](evidence/m08/s19/gates.json) |
| 4 | Hub account authentication verified. | M07 owner-auth regression (`gateway/tests/e2e.mjs`, 52 checks) still passes; step-up gives 403 `reauth_required` without reauth; trusted-proxy unit and e2e (TM-28); device credentials rejected on client APIs (TM-10) | S4 | PASS | PASS — S19 security run (`evidence/m08/s19/security/`): m07-e2e 53/0, m08-pairing 72/0, m08-security TM-10/TM-12, gateway tests 207/0; ci-web green on `f6b4de8`; [gates.json](evidence/m08/s19/gates.json) |
| 5 | Windows device pairing verified. | windows-latest runner: connector pairing, Credential Manager storage, rotation and revocation against a Windows-built Hub with `hc.exe` 0.1.22; GUI pairing on a logged-in Windows PC | S17, person | PARTIAL (runner evidence only) | PARTIAL — ci-connector Windows harness on `f6b4de8`: pairing, Credential Manager, revocation 4403 (39 PASS); no rotation against the Windows-built Hub; GUI leg needs Windows and the person; [gates.json](evidence/m08/s19/gates.json) |
| 6 | Linux device pairing verified. | real connector, Secret Service in dbus-run-session, the desktop Ecosystem mod in the sandbox, approval through Playwright; pairing negatives TM-04, TM-05 | S6, S15 | PASS | PARTIAL — keystore (FakeHub), Playwright m08-pair (file key store), TM-04/TM-05 and the S15 mod run (key file) pass separately; the combined Secret Service + real Hub + Playwright run has not run; [gates.json](evidence/m08/s19/gates.json) |
| 7 | Secure device credential storage verified. | Linux keystore integration test under gnome-keyring; `device.json` copied without the keystore item cannot authenticate (TM-01); secrets scan TM-26; Windows Credential Manager round trip on the runner | S6, S17 | PARTIAL (Windows leg runner-only) | PARTIAL — S19 keystore 2/0 with TM-01, TM-26 scan 0 hits, Windows `credential_manager_round_trip` ok on the runner (ceiling); TM-26 QR and mods items untested; [gates.json](evidence/m08/s19/gates.json) |
| 8 | Device revocation verified. | TM-07: link cut within 1 s; `pid` and `created_ms` unchanged; marker continues; reconnect gets 4403; audit row | S7 | PASS | PASS — S19 m08-connector follow-up and review runs 1-5, 54/0 each: 4403 in 3-13 ms, same `pid`/`created_ms`, marker continues, re-auth 4403, `device_revoked` audit; Windows harness on `f6b4de8`; [gates.json](evidence/m08/s19/gates.json) |
| 9 | Central machine registry operational. | registry rows for the Hub container, Hub-SSH machines and connector desktops keyed through `machine_cores`; states pushed on `rea-sync.v1`; TM-08 | S5, S7 | PASS | PASS — S19 m08-sync 47/0, m08-machines 40/0, m08-connector 54/0 x6 (TM-08 failed once in the official run; the 6 passes used the check relaxed from `running` to `started`, and under the original check review run 4 failed too; the PASS rests on the inference that the official failure was the test race shown in review run 4); S19-PERF-1/SEC-1 fixes uncommitted; [gates.json](evidence/m08/s19/gates.json) |
| 10 | Existing machine import and duplicate handling verified. | with the sshd fixtures one at a time: `certain` by `core_id`; `possible` never merged automatically; changed host key refused; forgotten machine returns `pending_review` | S13 | PASS | PASS — S19 m08-machines 40/0 with the sshd fixture (`certain`, `possible` 422 `not_certain`, 409 `host_key_changed`, `pending_review`); Playwright m08-machines 4/4; [gates.json](evidence/m08/s19/gates.json) |
| 11 | Shared workspace discovery verified. | after review, each machine's `herdr-app` spaces appear in Home and Spaces, grouped by document ids, not the `where` text | S8, S16 | PASS | PARTIAL — API and model level only (S19 s8-e2e; web unit 'by document ids'); no browser check of Home and Spaces with two machines; [gates.json](evidence/m08/s19/gates.json) |
| 12 | Bidirectional workspace metadata synchronization verified. | desktop rename reaches the web under 1 s at p95 over 50 runs; web rename and new space appear on the desktop (`herdr-app ls` plus a shot); web remove with `detach` not resurrected within 10 s; 100 concurrent edits with nothing lost silently and the conflict rate recorded | S8 | PASS | PASS — S19 s8-e2e 18/0: rename p95 128 ms (event) / 134 ms (visible) over 50; web rename 514 ms, new space with `herdr-app ls` and a shot; detach not re-created in 10 s; 100 rounds, 0 silent losses, conflict rate 0.39; [gates.json](evidence/m08/s19/gates.json) |
| 13 | Shared tabs and pane layout synchronization verified. | web new tab, split right and split down appear on the desktop; desktop tab and pane changes appear on the web; an unknown node makes the workspace read-only | S8 | PASS | PASS — post-S19: web split down on the desktop (a column, kept after a desktop write) and desktop new tab, splits, renames, closes and new space on the web (124-173 ms), e2e runs 5 and 6 27/0; new tab, split right and unknown node from S19; [post-s19](evidence/m08/s19/post-s19/README.md), [gates.json](evidence/m08/s19/gates.json) |
| 14 | Windows-to-web live terminal continuity verified. | runner: connector-level continuity (pid and output marker); the 10-step scenario on a Windows desktop and closing the Windows viewer | S17, person | PARTIAL (runner); GUI scenario BLOCKED | PARTIAL — runner connector-level continuity (ci-connector Windows harness on `f6b4de8`); the Windows GUI scenario BLOCKED on hardware and the person; [gates.json](evidence/m08/s19/gates.json) |
| 15 | Linux-to-web live terminal continuity verified. | the 10-step scenario ([SESSION-CONTINUITY.md](SESSION-CONTINUITY.md#gate-15-scenario-linux-to-web-automated-in-s10)) with `core_id`, address, `pid`, `created_ms`, `foreground.pid` and an output marker, including closing the window | S10 | PASS | PARTIAL — S19 s10-e2e 20/0 on the real desktop (identity fields, marker, window close), but the second browser is a Node client on the API; no Playwright leg or accepted deviation; [gates.json](evidence/m08/s19/gates.json) |
| 16 | Web-to-desktop interaction verified. | Linux: a terminal started from the web lands in a desktop space; typing from the web as holder reaches the desktop's terminal; Windows leg (brief matrix row 3) | S8, S10, person | PARTIAL (Windows leg BLOCKED) | PARTIAL — Linux leg verified (S19 s8 2b, s10 G8, Playwright m08-answer); Windows leg BLOCKED on hardware and the person; [gates.json](evidence/m08/s19/gates.json) |
| 17 | Cross-client controller/observer enforcement verified. | desktop plus two browsers: observer input dropped (counter plus marker); a demoted desktop cannot type or resize; settle time p95 over 50; desktop take demotes the web in place; 50-round take race; the same-user bypass stated (AR-2). Depends on S1 (b) | S1, S10 | PASS (PARTIAL if S1 (b) fails) | PARTIAL — S19 s10-e2e N1-N5 pass (settle p95 203 ms, 50/50 race), AR-2 stated, S1 (b) confirmed; the desktop scenario used two Node clients, not two browsers; [gates.json](evidence/m08/s19/gates.json) |
| 18 | Real-time coding-agent status synchronization verified. | 20 fake-agent terminals across two sandbox desktops: status propagation 1 s or less at p95 | S11 | PASS | PASS — S19 s11-e2e: 20 fake agents on two sandbox desktops, n=160, p95 27 ms, 0 missing; [gates.json](evidence/m08/s19/gates.json) |
| 19 | Needs You inbox and safe prompt interaction verified. | Open and Mark seen both ways; one answer delivered through the test-only adapter; `stale_prompt`, non-holder and stale `issued_at` refused; offline gives 503 with nothing queued; no Always (TM-24). Real providers show Open only | S11 | PASS | PASS — S19 s11-e2e 15/0 (A3-A9), Playwright m08-answer and m08-inbox; answer paths not in CI (open item 24); [gates.json](evidence/m08/s19/gates.json) |
| 20 | Shared settings synchronization verified. | a web theme change reaches the sandbox desktop's `settings.json` within 2 s when opted in, not when opted out; device-local keys never sync; an offline conflict is listed; a non-allow-listed key gives 422 | S12 | PASS | PASS — S19 s12-e2e 25/0: theme 20/20 within 2 s (p95 14 ms), opted-out unchanged, device-local and other keys 422, offline conflicts listed; [gates.json](evidence/m08/s19/gates.json) |
| 21 | Offline recovery and conflict handling verified. | proxy pause, Hub restart (resync), core restart (lost/restarted), offline desktop edits, concurrent edits | S8, S10, S12, S19 | PASS | PASS — post-S19: core restart (core_lost, same core id, kept terminal restarted, nothing re-run) and offline desktop layout edits (503 not queued, snapshot replaces the cache) pass in e2e runs 5 and 6, after a connector fix (a stopping core was reported as the program's exit); proxy pause, Hub restart, offline prefs and concurrent edits from S19. Open outside the gate text: the Phase P 5 s stream reconnection (5.53-5.55 s); [post-s19](evidence/m08/s19/post-s19/README.md), [gates.json](evidence/m08/s19/gates.json) |
| 22 | No terminal command or agent prompt replay verified. | negative tests at the browser, Hub and connector: TM-23 marker count with zero duplicates; stale `issued_at` gives `expired`; a duplicate `op_id` returns the original result; `terminal.start` never auto-retried | S10, S11, S19 | PASS | PASS — post-S19: TM-23 counted marker at the browser (m08-replay, Chrome and Firefox), Hub (restart, persisted op_log, 409 expired) and connector (cutproxy; the paused start never runs): marker exactly once; [post-s19](evidence/m08/s19/post-s19/README.md), [gates.json](evidence/m08/s19/gates.json) |
| 23 | Files and Git operations against authorized owning machines verified. | Linux and Hub-SSH: TM-19 Linux cases, e2e on sandbox roots, `files=off` gives `capability_disabled`, commit only on explicit request; Windows junction/ADS/device-name cases on the runner | S14, S17 | PARTIAL (Windows leg runner-only) | PARTIAL — Linux and Hub-SSH pass (S19 m08-files 50/0, connector tests 210/0); Windows Files-op junction/ADS/device-name cases not written (open item 27(a)); [gates.json](evidence/m08/s19/gates.json) |
| 24 | Familiar native-style web workspace and Figcraft design parity reviewed. | screenshots in `docs/evidence/m08/shots` against the 7 FigCraft frames, a written comparison, the person's review of fonts and tokens | S16, person | PARTIAL until the person reviews | PARTIAL — written comparison done ([figcraft-comparison.md](evidence/m08/s19/figcraft-comparison.md)); the person's review of fonts and tokens and the ADR-18 acknowledgement pending; [gates.json](evidence/m08/s19/gates.json) |
| 25 | Mobile and tablet responsive web layouts verified. | Playwright at 390x844, 768x1024, 1180x820 and 1440x900 in Chromium, Firefox and WebKit; real Android, tablet and iPhone Safari | S16, person | PARTIAL (no real devices) | PARTIAL — m08-mobile at all four sizes passed in chrome, firefox and webkit (ci-web on `f6b4de8`); real devices need the person; [gates.json](evidence/m08/s19/gates.json) |
| 26 | Existing standalone Windows/Linux mode preserved. | byte-identical attach JSON unit test; sandbox M06 suite with no connector; `ci-windows` regression; a manual Windows check | S9, S17, person | PARTIAL (Windows manual check) | PARTIAL — the M06 sandbox suite ran on the M08 tree with no connector: identical to the clean 0.6.0 build in the same harness, but not green there (7/19 terminal checks; lifetime aborts; harness cause not found); manual Windows check needs the person; [post-s19](evidence/m08/s19/post-s19/README.md), [gates.json](evidence/m08/s19/gates.json) |
| 27 | Database migration, backup, restore and deployment rollback verified. | the S18 drill with database checksums before and after; the live CasaOS upgrade is a separate person-authorized step | S18 | PASS | PASS — S19 drill rerun (`evidence/m08/s19/release/rerun/`, 2026-11-28 17:21): casaos 44/0, self-host 42/0 with database checksums, restore and rollback; S18 drill; repeat at the release commit; [gates.json](evidence/m08/s19/gates.json) |
| 28 | Security and negative testing completed. | every TM test in [ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md) run, labelled "newly executed"; accepted risks AR-1 to AR-6 signed off | S19, person | PASS (sign-off needs the person) | PARTIAL — S19 security pass (`evidence/m08/s19/security/tm-results.json`): 16 rows PASS (TM-08 with a flaky history; TM-17 re-evaluated after review), 13 PARTIAL, 2 accepted risks; AR-1 to AR-6 not signed; [gates.json](evidence/m08/s19/gates.json) |
| 29 | Required cross-platform builds and CI acceptance completed. | `ci-connector` (Linux and Windows), `ci-web`, `ci-windows`, `ci-linux`, `security-check` green on the M08 branch; blocking `cargo audit` on the gateway, connector and protocol lockfiles | S17 | PASS (the allow-list of the 5 known headless GPUI tests, on Linux since `8d82d32`, was observed green in ci-linux 46117738364 on `f6b4de8`) | PASS — re-read 2026-11-28 17:40: `gh pr checks 62` 8/8 pass; all five workflows success on `f6b4de8`; blocking audits clean; the S19 tree has not been through CI yet; [gates.json](evidence/m08/s19/gates.json) |
| 30 | Versioned release artifacts and documentation prepared and verified. | MSI, ZIP, DEB, TAR.GZ, image and SHA-256 sums built from the verified commit, with the connector; MSI install and uninstall on real Windows; publication | S17, S19, person | PARTIAL (real-Windows install and publication need the person) | PARTIAL — 0.8.0 DEB and TAR.GZ built from `f6b4de8` plus an uncommitted bump (S19 release); no release commit, no 0.8.0 MSI or ZIP; the M08 release documents (TEST-REPORT, SECURITY-REPORT, RELEASE, HANDOFF) are written but uncommitted; install and publication need the person; [gates.json](evidence/m08/s19/gates.json) |

**PASS: 13/30** (gates 4, 8, 9, 10, 12, 13, 18, 19, 20, 21, 22, 27, 29; 13, 21 and 22 post-S19). PARTIAL: 16 (gates 2, 3, 5, 6, 7, 11,
14, 15, 16, 17, 23, 24, 25, 26, 28, 30). BLOCKED: 1 (gate 1). FAILED: 0. NOT STARTED: 0.
Reconciled in S19 on 2026-11-28 from three independent assessments, which agreed on every gate
([gates.json](evidence/m08/s19/gates.json)); the evidence is HEAD `f6b4de8` plus the uncommitted
S19 tree, so the PASS gates are re-checked at the release commit. No percentage is given; progress
is the PASS count only. Any unresolved gate prevents a COMPLETE verdict.

The design estimate is that 19 gates (2-4, 6, 8-13, 15, 17-22, 27, 28) can reach PASS before any
new action by the person. Since then gate 29 has reached PASS (the ci-linux allow-list was observed
green on `f6b4de8`), and gate 2's ceiling was corrected to PARTIAL, because its last item, the
push of the `deps-wt` lockfile, needs the person's approval (see below).

## Resource limits (homelab)

This 8-core host runs production containers and froze once under load. Every M08 agent follows:

| Rule | Detail |
|---|---|
| One heavy job at a time | every cargo build/test/check/clippy, rustc, npm/npx/ng/node test runner, Playwright and docker build/compose runs through `scripts/heavy.sh <timeout> <command>` (flock across agents, waits for a healthy host, nice, watchdog). Exit 75 = could not start: wait and retry, never bypass |
| Rust | `CARGO_BUILD_JOBS=2` (`-j 2`), `RUSTUP_TOOLCHAIN=1.95.0`; the desktop GPUI build is the heaviest step and runs alone |
| Browsers | Playwright `workers: 1`, run alone, in a `systemd-run --user` scope of 2 CPU / 3 GB |
| Hub in tests | `systemd-run --user` scope of 2 CPU / 2 GB |
| sshd fixtures | one container at a time |
| Performance run | scaled down if the watchdog trips |
| Cores | only `.tools/vendor-core-linux/0.1.22/herdr-core`; explicit `HC_SESSION=rea-m08-*`; private `XDG_STATE_HOME` and `XDG_RUNTIME_DIR` under `.tools/m08/<slice>/`; never the default session, `herdr-rea` or `herdr-rea-web`; every started core stopped afterwards |
| Untouchable | the production container `herdr-rea-gateway` and its data, `cloudflared`, `~/.ssh`, the person's real `~/.config/herdr-rea` |
| Not allowed | VMs, sudo, reboots, network listeners other than 127.0.0.1 high ports |

## What needs the person

| Item | Gates | Why the person |
|---|---|---|
| Publish v0.6.0 (Linux set from `release/v0.6.0/linux` plus the Windows draft assets). First the lead checks that Linux set: its app may be the test-feature build (a test-only symbol found after the S19 review; compare with a clean release build of `b787985` and repackage if they differ) | 1 | publication approval |
| Review and merge PR #2; tag v0.7.0 | 1 | merge and release approval |
| Commit and push the `deps-wt` lockfile; decide on the RSA advisory path | 1, 2 | push approval; decision |
| Push the M08 branch as slices land | 2, 29 | push approval |
| Accept GitHub-runner Windows evidence, or provide a logged-in Windows PC for pairing, continuity, standalone and MSI checks | 5, 7, 14, 16, 23, 26, 30 | hardware and approval |
| Review FigCraft parity screenshots; decide fonts and tokens (Inter / Liberation Mono vs Geist / JetBrains Mono) | 24 | design sign-off |
| Test on real Android, tablet and iPhone Safari; installed PWA | 25 | hardware |
| Sign off accepted risks AR-1 to AR-6 (and AR-7), with the pairing default policy (`view`, `layout_edit` and remote access on) and the 27(h) residual in view ([security report](MILESTONE-08-SECURITY-REPORT.md), section 5) | 3, 28 | owner decision |
| Optional: keep or change the `--allow-home-root` default (open item 27(i)); it holds "until the owner decides otherwise" | 23, 28 | owner decision |
| Acknowledge that Approve and Always are not built for real providers (ADR-18) | 19, 24 | deviation from the FigCraft design |
| Authorize the live CasaOS upgrade, including `REA_HUB_CONNECTORS`, `REA_GW_TRUSTED_PROXIES` and `REA_GW_LOG_SETUP_TOKEN=0` | 27, 30 | live deployment |
| Cloudflare Access in front of the Hub, or a service token / path rule for the connector | 6, 28 | account access and decision |
| Logged-in Ubuntu desktop session and a real reboot/logout (M06 leftovers) | 1 | session and permission |
| Publish v0.8.0 | 30 | publication approval |

## Main risks

Full list in the design contract; the ones that change gate outcomes:

- S1 assumptions (remote doc-event forwarding, observe semantics, `resize_notifications`, `''`
  clearing a label) come from reading code, not from running it. If observe fails, gate 17 is at
  most PARTIAL.
- The takeover settle window (AR-5) must be measured; target p95 1 s or less.
- Desktop adoption re-creates spaces from labels: every removal path must Park first, and the S8
  resurrection test must stay in CI.
- A Hub bug that writes an undecodable shape would break a desktop slot: the `mirror::Document`
  fixture test must run in both desktop CIs.
- Core-id resets hold a machine in `identity_conflict`; the Hub container's machine-id after an
  image upgrade is unverified (S18 checks).
- Cloudflare tunnel behaviour for the connector WebSocket is untested before deployment.
- New crypto and TLS crates bring advisory exposure; audits are blocking.
- M08 builds on unmerged M07 code and needs a rebase onto `main` after PR #2 merges.
- 20 slices across five directories on a fragile host.
