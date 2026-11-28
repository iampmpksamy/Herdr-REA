# Ecosystem architecture (M08)

**Status: design (M08, not yet implemented).** This is the durable copy of the M08
implementation contract of 2026-11-26. Nothing below the "Today" section exists in code yet.
Decisions: [ARCHITECTURE-DECISIONS.md](ARCHITECTURE-DECISIONS.md) ADR-11 to ADR-20. Current state
and evidence: [ECOSYSTEM-GAP-AUDIT.md](ECOSYSTEM-GAP-AUDIT.md). Plan and gates:
[MILESTONE-08-PLAN.md](MILESTONE-08-PLAN.md).

Target: Herdr REA v0.8.0. Windows, Linux and the web become clients of one authorized, self-hosted
Hub. Each core stays the authority for its terminals, layout and leases. The Hub adds identity,
pairing, a machine registry, real-time fan-out and control policy.

## Documents

| Document | Covers |
|---|---|
| [HUB-ARCHITECTURE.md](HUB-ARCHITECTURE.md) | the extended gateway: modules, `/api/v2` REST routes, database v2, configuration |
| [DEVICE-PAIRING.md](DEVICE-PAIRING.md) | Hub identity, pairing, rotation, expiry, revocation |
| [DESKTOP-CONNECTOR.md](DESKTOP-CONNECTOR.md) | `herdr-rea-connector`, local files and policy, desktop Rust and mod changes |
| [MACHINE-REGISTRY.md](MACHINE-REGISTRY.md) | machine ids, roles, routes, states, import, duplicates, rebind |
| [SYNC-PROTOCOL.md](SYNC-PROTOCOL.md) | `rea-connector.v1`, `rea-sync.v1`, `rea-terminal.v2`, shared types |
| [SYNC-CONFLICT-RESOLUTION.md](SYNC-CONFLICT-RESOLUTION.md) | authority, CAS edits, Hub-owned records, offline, never-replayed list |
| [SESSION-CONTINUITY.md](SESSION-CONTINUITY.md) | terminal identity, attachment, controller leases, takeover, reconnect |
| [ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md) | trust boundaries, threat table, accepted risks |

## Today (0.6.0 desktops, 0.7.0 gateway)

Three core islands. Each desktop and the deployed gateway talk to their own herdr-core with their
own machine list. Nothing is shared between them: no identity, registry, layout, events or
control. The browser polls the terminal list every 4 s and groups terminals by the `where` label.

```
 Linux desktop (REA app 0.6)      Windows desktop (REA app 0.6)          Browser
        │ local socket                   │ named pipe                       │ HTTPS
        ▼                                ▼                                  ▼
 herdr-core, session herdr-rea    herdr-core, session herdr-rea      Cloudflare tunnel / Caddy
   own machines.json                own machines.json                       │
   own doc:herdr-app                own doc:herdr-app                       ▼
        │ OpenSSH (optional)             │ OpenSSH (optional)     herdr-rea-gateway 0.7.0, container
        ▼                                ▼                        127.0.0.1:8792 · cookie auth
   remote cores                     remote cores                  /api/v1 · rea-terminal.v1
                                                                            │ hc connect
                                                                            ▼
                                                                  herdr-core, session herdr-rea-web
                                                                  (private to the container)
                                                                            │ OpenSSH
                                                                            ▼
                                                                       SSH servers
```

## M08 target

```
                       Browsers: desktop, tablet, phone (Angular 22 PWA)
                         │ HTTPS: cookie session · /api/v1 auth · /api/v2 REST
                         │ WSS: rea-sync.v1 (/api/v2/events) · rea-terminal.v2 (/api/v2/attach)
                         ▼
              TLS terminator: Cloudflare edge or Caddy  (inside the trust boundary, AR-1)
                         │
                         ▼
 ┌────────── Herdr REA Hub = herdr-rea-gateway 0.8, one container, 127.0.0.1:8792 ───────────┐
 │ owner auth + step-up · hub.key · pairing · devices · machine registry · workspace cache   │
 │ event bus (ring, epoch) · lease arbiter (own core, Hub-SSH) · agents/inbox · prefs · audit│
 │        │ hc connect                       ▲ WSS rea-connector.v1, outbound from desktops  │
 └────────┼──────────────────────────────────┼────────────────────────┬──────────────────────┘
          ▼                                  │                        │
 herdr-core, herdr-rea-web          herdr-rea-connector       herdr-rea-connector
 (Hub container core)               (Linux desktop)           (Windows desktop)
          │ OpenSSH, owner-added             │ hc connect             │ hc connect
          ▼ (route hub-ssh)                  ▼                        ▼
 SSH servers, NAS host              herdr-core, herdr-rea     herdr-core, herdr-rea
                                             ▲                        ▲
                                    REA desktop app 0.8       REA desktop app 0.8
                                    (unchanged sync code;     (same)
                                     honours rea.control)
```

Rules that shape the picture:

- Desktops are reached only through their own connector. No inbound port, firewall change or
  OpenSSH Server is needed. The Hub never runs `machine.add` on a desktop (ADR-12).
- The connector speaks a typed op allow-list and builds every core call itself. No raw RPC, no
  `on`, no addresses containing `/` (ADR-12, ADR-19).
- The Hub reaches its own container core and owner-added SSH servers with `hc connect`, as in
  M07 (route `hub-ssh` uses `on: <alias>`).
- New public routes are off by default: 404 unless `REA_HUB_CONNECTORS=1` and the owner turned
  connections on (ADR-14).

## Components

| Component | Location | Role | State |
|---|---|---|---|
| Herdr REA Hub | `gateway/` (binary `herdr-rea-gateway`) | control plane, `/api/v1` and `/api/v2`, three WebSocket protocols | M07 code exists; M08 parts design (M08, not yet implemented) |
| `rea-protocol` | `protocol/rea-protocol` (own workspace and lockfile) | ids, limits, wire types, `WorkspaceEdit` apply, `herdr-app` validation, lease transitions, labels, sanitizing, signed strings (`crypto`), the framed hc client (`hc`) | design (M08, not yet implemented) |
| `herdr-rea-connector` | `connector/` (own workspace and lockfile); installed beside the app | outbound link, local policy, op execution, leases on its core, files/git, prefs applier, local audit | design (M08, not yet implemented) |
| Desktop host changes | `src/{rea,main,hc,control_lease,terminal,window,commands,mirror}.rs` | find and start the connector; filter doc events by name; observe attach and input gate when paired; Take control | design (M08, not yet implemented); about 300 lines, no new crates |
| Desktop Ecosystem settings | `defaults/frame/settings/{main,ecosystem}.js` | pairing and status UI over the connector CLI and files | design (M08, not yet implemented) |
| Web client | `web/src/app` | Home, Spaces, Agents, Machines, Settings, pairing approval, lease UI, sync chips, mobile tabs | M07 code exists; M08 parts design (M08, not yet implemented) |
| herdr-core 0.1.22 | bundled per desktop; in the Hub container; on Hub-SSH servers | execution plane: PTYs, programs, OSC 7501, labels, documents `herdr-app` and `rea.control` | unchanged, not forked |
| Sandbox and harness | `scripts/{heavy.sh,m08-sandbox.sh,m08/*.mjs}`, `gateway/tests/m08-*.mjs`, `connector/tests/*.rs`, `web/e2e/m08-*.spec.ts` | isolated devices on one Linux host, explicit `HC_SESSION=rea-m08-*` | design (M08, not yet implemented) |
| CI and packaging | `.github/workflows/ci-connector.yml` (new) and existing workflows; MSI, ZIP, DEB, TAR.GZ | build and test protocol, connector, gateway v2; ship the connector | design (M08, not yet implemented) |

## Routes from the Hub to a machine

| Route | Used for | How the Hub executes an op | Lease arbiter |
|---|---|---|---|
| `hub-core` | the Hub container's own core | `LocalEndpoint{on: None}` over `hc connect` | Hub (`leases.rs`) |
| `hub-ssh` | SSH servers the owner added to the Hub core | `LocalEndpoint{on: <hub_alias>}` | Hub |
| `connector` | paired desktops and servers running the connector | `ConnectorEndpoint`: a `req` on the device's link | connector |
| `none` | sightings, revoked or unreachable machines | nothing; the UI says "No route from the Hub" | — |

Details: [MACHINE-REGISTRY.md](MACHINE-REGISTRY.md).

## Data ownership

```
 OWNING CORE (per machine)            HUB SQLite (gateway.db v2)          EACH DEVICE (local only)
 ─────────────────────────            ──────────────────────────          ────────────────────────
 doc:herdr-app  spaces, tabs, panes   hub row (+ data/hub.key file)       view.json, window.json
 doc:rea.control  leases              devices (public keys only)          focus, zoom, font_size
 terminals, PTYs, processes           machines, machine_cores, sightings  keys.json, layouts
 OSC 7501 status, turn                prefs (rev per key), favorites      connector/ files (no secrets)
 labels herdr.seen, herdr.pinned,     op_log (24 h), audit                OS keystore: device seed
   herdr.space, herdr.tab, rea.*      workspace_cache (offline display)

 HUB MEMORY ONLY (rebuilt from cores and links after a restart):
 live terminal facts, latest workspace values, lease mirrors, link state and RTT,
 the event ring, the inbox, presence
```

| Data | Authority | Written by | Others hold |
|---|---|---|---|
| Spaces, tabs, pane tree, split sizes | owning core, `herdr-app` | the desktop (`mirror_sync.rs`, unchanged); endpoints applying `WorkspaceEdit` with CAS | Hub cache and index |
| Controller leases | owning core, `rea.control` | the connector (desktop cores), the Hub (its own core, Hub-SSH), the desktop (remove only) | Hub mirror in memory |
| Terminals, processes, status, turn | owning core | the core | Hub memory, clients |
| Seen and pinned | owning core labels | any endpoint; `herdr.seen` only ever raised | — |
| Devices, registry rows, display names | Hub SQLite, `rev` | the Hub | connector `registry.json` (read-only copy) |
| Shared preferences, favorites | Hub SQLite, `rev` per key | the Hub; connectors publish local edits with `base_rev` | connector applies to `settings.json` |
| Audit | Hub `audit` table and each connector's `audit.jsonl` | each side for its own actions | — |
| View state | each device | each device | never synced |

Rules: [SYNC-CONFLICT-RESOLUTION.md](SYNC-CONFLICT-RESOLUTION.md).

## Agent status and Needs You

Status comes only from OSC 7501 reported by the program to its core. Nothing is inferred from
screen text.

```
 agent in tN ──OSC 7501──► owning core ──event status/turn──► connector ──{t:'ev'}──► Hub bus
                               │                         (sent at once,            │
                               │                          never coalesced)         │ derive inbox item
                               ▼                                                   ▼
                         desktop window                              rea-sync.v1 event, topics
                         (own subscription)                          'terminals' and 'inbox' ──► browsers

 Mark seen on the web:
 browser ──POST /api/v2/inbox/{id}/seen──► Hub ──req terminal.mark{seen: turn}──► connector
        ──terminal.label herdr.seen=<turn>──► core ──labels event──► desktop clears attention
                                                                └──► connector ──► Hub ──► browsers
```

| Inbox kind | Derived from |
|---|---|
| `permission`, `question`, `auth` | `status.state == 'blocked'` with that kind |
| `error` | `status.state == 'error'` |
| `done` | done but unseen: `herdr.seen < turn` |

Actions: "Open terminal" and "Mark seen" always; Approve and Deny only with a verified adapter
(ADR-18). An answer is sent once, on the holder's control stream, bound to `(turn, status_ms)`
and the lease epoch, and is never queued.

## Standalone mode

With no `<app home>/connector/device.json`, or with `remote_access: false`:

- no connector is spawned;
- the desktop never reads or writes `rea.control`;
- attach requests are byte-identical to 0.6.0 (no `observe` or `resumed` keys);
- the Ecosystem settings page shows "Local mode".

A unit test asserts the attach JSON, and a sandbox regression runs the M06 suite with no
connector (gate 26).

## Deferred

AEAD channel binding, native remote views, the desktop 3-way merge, mobile bearer tokens, a web
offline queue, a durable event log, observer letterboxing in GPUI, one-tap answers for real
providers, relaying into a desktop's SSH machines, push notifications, multi-user accounts.
Android and iOS clients move to M09 and later. See ADR-20.
