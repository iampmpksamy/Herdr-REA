# Milestone 08 plan — unified ecosystem Hub

Target: **Herdr REA v0.8.0 — Unified Ecosystem, Device Pairing & Real-Time Synchronization.**
Branch `feature/m08-unified-ecosystem`, based on the M07 branch (`e996580`), stacked on unmerged
PR #2. Brief: `reference/ChatGPT - Chat & Prompt/MILESTONE-08-MASTER-DEVELOPMENT-PROMPT.md`
(outside this repository).

**Verdict: IN PROGRESS. Progress: 0/30 PASS** (counted only from the gate table below). Phase 0
and Phase A documents and the S2 architecture documents exist. No M08 code exists yet; no M08
test has run.

Design documents (all design, not yet implemented):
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
| B Hub architecture | S2, S4, S5 | S2 documents written; code not started |
| C Account and device pairing | S4, S6, S15 | not started |
| D Desktop connector and machine access | S6, S7 | not started |
| E Central machine registry | S5, S7, S13 | not started |
| F Real-time synchronization engine | S5, S7, S8 | not started |
| G Shared workspace and session continuity | S8, S10 | not started |
| H Unified coding-agent ecosystem | S11 | not started |
| I Web UI/UX reconstruction from FigCraft | S16 | not started |
| J Files, Git and workspace access | S14 | not started |
| K Synchronization and connected-device settings | S12, S15 | not started |
| L Migration of existing installations | S13, S18 | not started |
| M Self-hosted deployment and homelab safety | S0, S18 | not started |
| N Ecosystem security | S2, S19 | threat model written; tests not started |
| O Cross-device testing | S10, S17, S19 | not started |
| P Performance and reliability | S19 | not started |
| Q Packaging, CI/CD and release | S17 | not started |
| R Documentation | S2, S19 | S2 set written |
| S Acceptance gates | this document | table below |
| T Final report | S19 | not started |

## Slices

P1 slices land in dependency order. The `rea-protocol` types are frozen early (S3). Each slice
leaves standalone mode and the M07 v1 web working; `/api/v1` stays until S16 lands.

| Slice | Owner directory | Deliverables | Depends on | Status |
|---|---|---|---|---|
| S0 Baseline, safety, sandbox harness (P1) | `scripts/`, `docs/GATEWAY-SECURITY.md` | `scripts/heavy.sh` (flock, load and memory watchdog, nice, `CARGO_BUILD_JOBS=2`, timeout, process-group kill); `scripts/m08-sandbox.sh` (per-device app home, XDG dirs, runtime dir, explicit `HC_SESSION=rea-m08-<run>-<dev>`, dbus-run-session with gnome-keyring, headless desktop, loopback Hub, Caddy internal CA); `scripts/m08/cutproxy.mjs`; refuses `HC_SESSION` unset, `default` or `herdr-rea`; fix the `GATEWAY-SECURITY.md:19` token-logging drift | — | not started |
| S1 Core-fact spike (P1) | `scripts/m08/spike.mjs`, `docs/evidence/m08/spike.json` | against core 0.1.22 only, in `rea-m08-spike-*` sessions: (a) doc event payload and remote forwarding with `machine`; (b) `observe:true` drops DATA, AUTOMATIC_INPUT and RESIZE; (c) `resize_notifications`; (d) label value `''` clears and emits a labels event; (e) attach by name returns canonical `tN`; (f) unfiltered subscribe gets terminal and doc events; (g) doc name `rea.control` accepted, null keeps the version, stale write fails with `conflict`; (h) `hc connect` with an explicit session starts only that session; (i) `doc.set` latency with a 900 KiB `herdr-app`. Fallbacks: (a) fails → poll `doc.get` every 2 s; (b) fails → endpoint-only enforcement, gate 17 at most PARTIAL; (c) fails → size events | S0 | not started |
| S2 ADRs, architecture, threat model (P1) | `docs/` | ADR-11 to ADR-20; the nine design documents above; this plan; the `CROSS-PLATFORM-PROTOCOL.md` "last writer wins" correction; `MASTER-ROADMAP.md` renumbered | S0 (parallel with S1) | written, not reviewed (gate 3) |
| S3 `rea-protocol` crate (P1) | `protocol/rea-protocol` | ids, limits, sanitize, labels, wire types, edits, `herdr_app` validation and templates, lease transitions, `auth` (feature `crypto`), `hc` client moved from `gateway/src/core.rs` (feature `hc`); fixtures | S1, S2 | not started |
| S4 Hub DB v2, identity, pairing, device auth, step-up, trusted proxy (P1) | `gateway/src/{db,hubkey,proxy,devices,pairing,api_v2,auth,config}.rs` | migration v2 with backup; `hub.key`; `GET /api/v2/hub`; ecosystem settings; reauth; pairing; devices; self-revoke; rotation storage; new env vars; `core.rs` on `rea_protocol::hc` with extended `USES` | S3 | not started |
| S5 Hub bus, core watcher, registry, `rea-sync.v1`, Hub-core leases, `rea-terminal.v2` (P1) | `gateway/src/{bus,corewatch,machines,endpoint,leases,sync_ws,attach_v2,workspace_ops,ws}.rs` | ring with epoch; `/api/v2/events`; unfiltered subscribe with re-subscribe; `machine.list` every 5 s; registry rows for Hub container and Hub-SSH; workspace GET and ops for `hub-core`/`hub-ssh`; `LeaseBook` replacing the v1 controller map; v2 attach with in-place demotion and fit | S4 | not started |
| S6 Connector core (P1) | `connector/` | CLI commands; daemon (lock, detach, signals); keystores; TLS; pairing completion; mutual auth, hello, snapshot; event projection and coalescing; policy watch and 2 s kill switch; `audit.jsonl`; `status.json`; inbox; graceful shutdown; rotation | S3, S4 | not started |
| S7 Hub connector endpoint, routing, streams, revocation (P1) | `gateway/src/{link,endpoint,api_v2,attach_v2}.rs` | `/api/v2/connector` with pre-auth limits, Origin/Cookie rejection, 404 gating; per-link actor; machine binding, identity conflict, hold, rebind; dispatch with `op_log` and `issued_at`; stream multiplexing with credits; registry and prefs pushes; revocation 4403; `/api/v2/sync/status` | S5, S6 | not started |
| S8 Workspace sync end-to-end (P1) | `connector/src/workspace.rs`, `gateway/src/{workspace_ops,api_v2}.rs` | `workspace.get`/`edit` at the connector; Park-first removal or confirmed end; run-place-label start order; `terminal.find` via `rea.op`; `workspace_cache` writer; version events | S7 | not started |
| S9 Desktop Rust (P1; heaviest build, run alone) | `src/{rea,main,hc,control_lease,terminal,window,commands,mirror}.rs` | R1 to R8 ([DESKTOP-CONNECTOR.md](DESKTOP-CONNECTOR.md#desktop-host-changes-rust)) | S3, S1 | not started |
| S10 Cross-client control and continuity (P1) | `connector/src/{leases,streams}.rs`, `gateway/src/attach_v2.rs`, web lease UI stub, `scripts/m08/measure.mjs` | connector arbitration of `rea.control`; in-place demotion; `fit=keep`; observer `resize_notifications`; the gate-15 scenario automated on Linux | S8, S9 | not started |
| S11 Agents and Needs You (P1) | `gateway/src/agents.rs`, `connector/src/{agents,answers}.rs`, `scripts/m08/fake-agent.mjs` | inbox derivation; Mark seen; `agents.detect`; `agent.answer` with an adapter registry empty in release and the fake agent under feature `test-adapters` | S10 | not started |
| S12 Shared preferences (P1) | `gateway/src/prefs.rs`, `connector/src/prefs.rs` | allow-list; per-key rev CAS; `favorites`; connector applies to `settings.json`; publishes local edits; offline pending file; conflict commands | S7 | not started |
| S13 Machine import, duplicates, migration review (P2) | `gateway/src/machines.rs`, connector sightings | sightings; import preview and commit with host-key confirmation; merge with preview; forget with tombstones; rebind; `pending_review` preview | S7 | not started |
| S14 Files and Git on owning machines (P2) | `connector/src/{files,git}.rs`, `gateway/src/{files_v2,workspace}.rs` | confined native files; fixed-argv git with `GIT_CEILING_DIRECTORIES`; same hardening on the M07 Hub-core scripts | S7 | not started |
| S15 Desktop Ecosystem settings mod (P1) | `defaults/frame/settings/{main,ecosystem}.js` | M1 and M2 ([DESKTOP-CONNECTOR.md](DESKTOP-CONNECTOR.md#desktop-ecosystem-settings-mod)) | S6, S12 | not started |
| S16 Web UI reconstruction (P1) | `web/src/app` | routes, services, shell, pages, tokens, tests ([ECOSYSTEM-ARCHITECTURE.md](ECOSYSTEM-ARCHITECTURE.md)) | S5, S8, S10, S11 | not started |
| S17 Windows CI and packaging (P2) | `.github/workflows/`, `packaging/windows`, `scripts/package-linux.py`, gateway test cfg guards | `ci-connector` on Linux and Windows; windows-latest: gateway.exe (test only), connector.exe, core 0.1.22 by pinned sha256, CredMan round trip, junction/ADS tests, a Node pairing-to-revoke harness, detached survival; blocking audits of three lockfiles; connector in MSI, ZIP, DEB, TAR.GZ with SHA-256 manifests | S6, S7 | not started |
| S18 Migration drill and deployment (P1) | `gateway/src/db.rs`, `deployment/casaos`, `deployment/self-host`, `scripts/m08-migrate-drill.sh`, `docs/MIGRATION-GUIDE.md` | drill in compose project `rea-m08-drill` on 127.0.0.1:18792 with a copied v1 fixture DB (never live volumes): backup, migrate, restore, roll back to the `-prev` 0.7.0 image, owner login throughout; compose env additions with connectors off; CasaOS upgrade runbook | S4 | not started |
| S19 Security pass, performance, reports (P1) | `gateway/tests/m08-security.mjs`, `scripts/m08/measure.mjs`, `docs/MILESTONE-08-*.md` | every threat-table test; a performance run (3 clients, 2 sandbox desktops plus the Hub core, 10 spaces, 20 terminals, fake-agent status, 50 MB output, network cuts; p50/p95, CPU, RSS, reconnect times; scaled down if the watchdog trips); TEST-REPORT, SECURITY-REPORT, RELEASE, HANDOFF; gate table as PASS/30; `build-activity.log` | S8-S18 | not started |

## Acceptance gates

Gate texts are verbatim from the brief (Phase S). Allowed statuses: PASS, PARTIAL, FAILED, BLOCKED,
NOT STARTED. "Ceiling" is the best status reachable on this Linux host plus GitHub-hosted CI,
without Windows hardware, real phones or tablets, or new approvals from the person.

| # | Gate | Target evidence | Slices | Ceiling | Status |
|---|---|---|---|---|---|
| 1 | M06 and M07 mandatory release dependencies reconciled. | v0.6.0 published with the Linux set from `release/v0.6.0/linux`; PR #2 merged; v0.7.0 tagged; the `deps-wt` lockfile committed, built and tested with Linux and Windows CI; person-gated items done or explicitly accepted as open | S0, person | BLOCKED on the person | PARTIAL — every dependency identified with its owner ([MILESTONE-06-07-CLOSURE.md](MILESTONE-06-07-CLOSURE.md) §9); none closed |
| 2 | Existing local source and deployment fixes preserved. | the 7 deployment fixes (`e996580`) and Phase A docs (`7e23a20`) in the branch and on origin; `GATEWAY-SECURITY.md:19` drift fixed; the `deps-wt` lockfile committed on its branch and pushed after approval | S0 | PASS | PARTIAL — `e996580` and `7e23a20` are committed; as of 2026-11-26 both are on `origin/feature/m08-unified-ecosystem` (and `e996580` on `origin/feature/m07-web-gateway`); the `deps-wt` `Cargo.lock` change is still uncommitted; the drift fix is not done |
| 3 | Ecosystem architecture and threat model documented. | ADR-11 to ADR-20; the S2 document set; a threat table in which every row maps to a test id or an accepted risk; docs check run; documents reconciled with the S1 spike results; the architecture HTML/PDF in `design/` updated | S2, S1 | PASS | PARTIAL — documents written from the design contract; not yet reconciled with the S1 spike (not run); architecture HTML/PDF not updated; accepted risks not signed off |
| 4 | Hub account authentication verified. | M07 owner-auth regression (`gateway/tests/e2e.mjs`, 52 checks) still passes; step-up gives 403 `reauth_required` without reauth; trusted-proxy unit and e2e (TM-28); device credentials rejected on client APIs (TM-10) | S4 | PASS | NOT STARTED |
| 5 | Windows device pairing verified. | windows-latest runner: connector pairing, Credential Manager storage, rotation and revocation against a Windows-built Hub with `hc.exe` 0.1.22; GUI pairing on a logged-in Windows PC | S17, person | PARTIAL (runner evidence only) | NOT STARTED |
| 6 | Linux device pairing verified. | real connector, Secret Service in dbus-run-session, the desktop Ecosystem mod in the sandbox, approval through Playwright; pairing negatives TM-04, TM-05 | S6, S15 | PASS | NOT STARTED |
| 7 | Secure device credential storage verified. | Linux keystore integration test under gnome-keyring; `device.json` copied without the keystore item cannot authenticate (TM-01); secrets scan TM-26; Windows Credential Manager round trip on the runner | S6, S17 | PARTIAL (Windows leg runner-only) | NOT STARTED |
| 8 | Device revocation verified. | TM-07: link cut within 1 s; `pid` and `created_ms` unchanged; marker continues; reconnect gets 4403; audit row | S7 | PASS | NOT STARTED |
| 9 | Central machine registry operational. | registry rows for the Hub container, Hub-SSH machines and connector desktops keyed through `machine_cores`; states pushed on `rea-sync.v1`; TM-08 | S5, S7 | PASS | NOT STARTED |
| 10 | Existing machine import and duplicate handling verified. | with the sshd fixtures one at a time: `certain` by `core_id`; `possible` never merged automatically; changed host key refused; forgotten machine returns `pending_review` | S13 | PASS | NOT STARTED |
| 11 | Shared workspace discovery verified. | after review, each machine's `herdr-app` spaces appear in Home and Spaces, grouped by document ids, not the `where` text | S8, S16 | PASS | NOT STARTED |
| 12 | Bidirectional workspace metadata synchronization verified. | desktop rename reaches the web under 1 s at p95 over 50 runs; web rename and new space appear on the desktop (`herdr-app ls` plus a shot); web remove with `detach` not resurrected within 10 s; 100 concurrent edits with nothing lost silently and the conflict rate recorded | S8 | PASS | NOT STARTED |
| 13 | Shared tabs and pane layout synchronization verified. | web new tab, split right and split down appear on the desktop; desktop tab and pane changes appear on the web; an unknown node makes the workspace read-only | S8 | PASS | NOT STARTED |
| 14 | Windows-to-web live terminal continuity verified. | runner: connector-level continuity (pid and output marker); the 10-step scenario on a Windows desktop and closing the Windows viewer | S17, person | PARTIAL (runner); GUI scenario BLOCKED | NOT STARTED |
| 15 | Linux-to-web live terminal continuity verified. | the 10-step scenario ([SESSION-CONTINUITY.md](SESSION-CONTINUITY.md#gate-15-scenario-linux-to-web-automated-in-s10)) with `core_id`, address, `pid`, `created_ms`, `foreground.pid` and an output marker, including closing the window | S10 | PASS | NOT STARTED |
| 16 | Web-to-desktop interaction verified. | Linux: a terminal started from the web lands in a desktop space; typing from the web as holder reaches the desktop's terminal; Windows leg (brief matrix row 3) | S8, S10, person | PARTIAL (Windows leg BLOCKED) | NOT STARTED |
| 17 | Cross-client controller/observer enforcement verified. | desktop plus two browsers: observer input dropped (counter plus marker); a demoted desktop cannot type or resize; settle time p95 over 50; desktop take demotes the web in place; 50-round take race; the same-user bypass stated (AR-2). Depends on S1 (b) | S1, S10 | PASS (PARTIAL if S1 (b) fails) | NOT STARTED |
| 18 | Real-time coding-agent status synchronization verified. | 20 fake-agent terminals across two sandbox desktops: status propagation 1 s or less at p95 | S11 | PASS | NOT STARTED |
| 19 | Needs You inbox and safe prompt interaction verified. | Open and Mark seen both ways; one answer delivered through the test-only adapter; `stale_prompt`, non-holder and stale `issued_at` refused; offline gives 503 with nothing queued; no Always (TM-24). Real providers show Open only | S11 | PASS | NOT STARTED |
| 20 | Shared settings synchronization verified. | a web theme change reaches the sandbox desktop's `settings.json` within 2 s when opted in, not when opted out; device-local keys never sync; an offline conflict is listed; a non-allow-listed key gives 422 | S12 | PASS | NOT STARTED |
| 21 | Offline recovery and conflict handling verified. | proxy pause, Hub restart (resync), core restart (lost/restarted), offline desktop edits, concurrent edits | S8, S10, S12, S19 | PASS | NOT STARTED |
| 22 | No terminal command or agent prompt replay verified. | negative tests at the browser, Hub and connector: TM-23 marker count with zero duplicates; stale `issued_at` gives `expired`; a duplicate `op_id` returns the original result; `terminal.start` never auto-retried | S10, S11, S19 | PASS | NOT STARTED |
| 23 | Files and Git operations against authorized owning machines verified. | Linux and Hub-SSH: TM-19 Linux cases, e2e on sandbox roots, `files=off` gives `capability_disabled`, commit only on explicit request; Windows junction/ADS/device-name cases on the runner | S14, S17 | PARTIAL (Windows leg runner-only) | NOT STARTED |
| 24 | Familiar native-style web workspace and Figcraft design parity reviewed. | screenshots in `docs/evidence/m08/shots` against the 7 FigCraft frames, a written comparison, the person's review of fonts and tokens | S16, person | PARTIAL until the person reviews | NOT STARTED |
| 25 | Mobile and tablet responsive web layouts verified. | Playwright at 390x844, 768x1024, 1180x820 and 1440x900 in Chromium, Firefox and WebKit; real Android, tablet and iPhone Safari | S16, person | PARTIAL (no real devices) | NOT STARTED |
| 26 | Existing standalone Windows/Linux mode preserved. | byte-identical attach JSON unit test; sandbox M06 suite with no connector; `ci-windows` regression; a manual Windows check | S9, S17, person | PARTIAL (Windows manual check) | NOT STARTED |
| 27 | Database migration, backup, restore and deployment rollback verified. | the S18 drill with database checksums before and after; the live CasaOS upgrade is a separate person-authorized step | S18 | PASS | NOT STARTED |
| 28 | Security and negative testing completed. | every TM test in [ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md) run, labelled "newly executed"; accepted risks AR-1 to AR-6 signed off | S19, person | PASS (sign-off needs the person) | NOT STARTED |
| 29 | Required cross-platform builds and CI acceptance completed. | `ci-connector` (Linux and Windows), `ci-web`, `ci-windows`, `ci-linux`, `security-check` green on the M08 branch; blocking `cargo audit` on the gateway, connector and protocol lockfiles | S17 | PASS once pushed (the 5 known headless GPUI tests are allow-listed on Linux since `8d82d32`; not yet observed on this branch in CI) | NOT STARTED |
| 30 | Versioned release artifacts and documentation prepared and verified. | MSI, ZIP, DEB, TAR.GZ, image and SHA-256 sums built from the verified commit, with the connector; MSI install and uninstall on real Windows; publication | S17, S19, person | PARTIAL (real-Windows install and publication need the person) | NOT STARTED |

**PASS: 0/30.** PARTIAL: 3 (gates 1, 2, 3). NOT STARTED: 27. No percentage is given; progress is
the PASS count only. Any unresolved gate prevents a COMPLETE verdict.

The design estimate is that 19 gates (2-4, 6, 8-13, 15, 17-22, 27, 28) can reach PASS before any
new action by the person. Gate 29's ceiling may have risen since that estimate, because the
ci-linux allow-list has landed.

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
| Publish v0.6.0 (Linux set from `release/v0.6.0/linux` plus the Windows draft assets) | 1 | publication approval |
| Review and merge PR #2; tag v0.7.0 | 1 | merge and release approval |
| Commit and push the `deps-wt` lockfile; decide on the RSA advisory path | 1, 2 | push approval; decision |
| Push the M08 branch as slices land | 2, 29 | push approval |
| Accept GitHub-runner Windows evidence, or provide a logged-in Windows PC for pairing, continuity, standalone and MSI checks | 5, 7, 14, 16, 23, 26, 30 | hardware and approval |
| Review FigCraft parity screenshots; decide fonts and tokens (Inter / Liberation Mono vs Geist / JetBrains Mono) | 24 | design sign-off |
| Test on real Android, tablet and iPhone Safari; installed PWA | 25 | hardware |
| Sign off accepted risks AR-1 to AR-6 | 3, 28 | owner decision |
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
