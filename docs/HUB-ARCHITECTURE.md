# Hub architecture (`gateway/`, M08)

**Status: partly implemented (M08 slice S4, 2026-11-26).** Implemented and tested: database v2
with its verified pre-migration backup, the Hub identity (`hub.key`), `GET /api/v2/hub`, step-up,
ecosystem settings, pairing (windows, requests, approve, deny, signed polls), devices (list,
rename, revoke, self-revoke, rotation storage), the trusted-proxy client address, and `core.rs` on
`rea_protocol::hc`. Implemented and tested in slice S5 (2026-11-26): the event bus and
`rea-sync.v1`, the Hub-core watcher, the registry rows of the Hub container and Hub-SSH machines,
workspace GET/ops and terminal start on Hub-owned machines, the `LeaseBook` (v1 and v2) and
`rea-terminal.v2`. Everything else here is design (later slices); rows say which. The M07
gateway in [GATEWAY-ARCHITECTURE.md](GATEWAY-ARCHITECTURE.md) and its `/api/v1` keep working.
This document describes how it grows into the Hub (ADR-11). Overview:
[ECOSYSTEM-ARCHITECTURE.md](ECOSYSTEM-ARCHITECTURE.md). Wire protocols:
[SYNC-PROTOCOL.md](SYNC-PROTOCOL.md).

The Hub is the same binary (`optermix-hub`), container, `gateway.db` and CasaOS tile. It is
the control plane. It runs no terminal runtime for desktops and never forwards raw core RPC.

```
 browsers ── /api/v1 (auth, setup, sessions; unchanged) ─────────────┐
          ── /api/v2 REST (api_v2.rs, files_v2.rs) ──────────────────┤
          ── WSS /api/v2/events   rea-sync.v1   (sync_ws.rs) ────────┤
          ── WSS /api/v2/attach   rea-terminal.v2 (attach_v2.rs) ────┤
          ── WSS /api/v1/attach   rea-terminal.v1 (ws.rs, via leases)┤
                                                                     ▼
   ┌────────────────────────────── Hub process ──────────────────────────────────┐
   │ auth.rs + devices.rs (step-up) · proxy.rs (client IP) · db.rs (v2, backup)   │
   │ hubkey.rs · pairing.rs · machines.rs · prefs.rs · agents.rs · bus.rs (ring)  │
   │ leases.rs (LeaseBook) · workspace_ops.rs                                     │
   │ endpoint.rs: trait Endpoint                                                  │
   │   ├─ LocalEndpoint{on: None}      → hc connect → Hub container core          │
   │   ├─ LocalEndpoint{on: <alias>}   → hc connect → Hub core → SSH machine      │
   │   └─ ConnectorEndpoint (link.rs)  ← WSS /api/v2/connector rea-connector.v1   │
   │ corewatch.rs: unfiltered events.subscribe on the Hub core; machine.list / 5 s│
   └──────────────────────────────────────────────────────────────────────────────┘
```

## Modules

| Module | Responsibility | State |
|---|---|---|
| `main.rs` | startup, routing, headers, shutdown; `healthcheck`, `backup` | existing (0.7.0); `/api/v2` and the S4 state added (S4). At start it restores the default SIGINT and SIGQUIT dispositions: a Hub launched with `nohup … &` from a script inherits them ignored, and the core it autostarts (and every terminal) would then ignore Ctrl+C and Ctrl+\ (found by the M07 e2e on the M08 sandbox Hub) |
| `api.rs` | `/api/v1` handlers; changes: trusted client IP (done, S4); device credentials refused on every cookie route (done, S4); refuses a task that starts with `-` (design) | existing; S4 changes implemented |
| `auth.rs` | owner, sessions, CSRF, rate limits, step-up (`reauth`); `migrate()` moved to `db.rs` | implemented (S4) |
| `config.rs` | environment configuration; new variables below | implemented (S4) |
| `core.rs` | a re-export of `rea_protocol::hc` with the Hub's `USES`, minimum core 0.1.22 and `allow_sessions: ["herdr-rea-web"]`; no attach `display` | implemented (S4) |
| `registry.rs` | agent registry from `defaults/programs.json` | existing |
| `workspace.rs` | Files/Git via `machine.exec`; adds `GIT_CEILING_DIRECTORIES`, `--no-textconv`, porcelain `u ` unmerged records | existing; hardening design |
| `ws.rs` | `rea-terminal.v1`; v1 attach goes through `leases.rs` and canonical addresses; the 30 s re-check repeats the upgrade guard (Origin, device credential, session) | implemented (S5) |
| `db.rs` | schema v2, the verified pre-migration backup, the `hub` row, `backup` | implemented (S4) |
| `hubkey.rs` | Ed25519 identity, `data/hub.key`; the in-memory `Hub` (name, owner toggle) | implemented (S4) |
| `proxy.rs` | trusted client IP | implemented (S4) |
| `devices.rs` | devices, device-signed checks (current or previous key), rename, revoke, self-revoke, rotation storage; `Notice` broadcast for the bus and links | implemented (S4); the link-side use is S7 |
| `pairing.rs` | pairing windows, requests, approve, deny, polls, rate limits | implemented (S4) |
| `machines.rs` | registry, `machine_cores`, sightings, import preview and commit, merge, rebind, migration review | rows of the Hub container and Hub-SSH machines, `Machine` view, PATCH implemented (S5); the rest S13 |
| `bus.rs` | event ring, epoch, snapshots, topic fan-out | implemented (S5) |
| `corewatch.rs` | unfiltered subscription on the Hub's own core; doc and terminal tracking; `machine.list` every 5 s | implemented (S5) |
| `endpoint.rs` | `Endpoint` trait; `LocalEndpoint{on: None \| alias}` for `hub-core` and `hub-ssh` | `LocalEndpoint` and route resolution implemented (S5); the trait comes with `ConnectorEndpoint` (S7) |
| `link.rs` | `ConnectorEndpoint`: the `/api/v2/connector` WebSocket, one actor per link, op dispatch, stream multiplexing, credits | implemented (S7; [SYNC-PROTOCOL.md](SYNC-PROTOCOL.md) "As implemented (S7)"); `relay.rs` relays browser streams (v2 and v1) over it |
| `leases.rs` | `LeaseBook` for Hub-arbitrated cores using `rea_protocol::lease`; replaces the `ws.rs` controller map for v1 too | implemented (S5) |
| `workspace_ops.rs` | `WorkspaceEdit` for Hub-owned cores | implemented (S5): workspace GET (ETag, cache fallback), ops (CAS, op_log, issued_at), `POST /machines/{id}/terminals` with placement |
| `agents.rs` | agents and inbox | design |
| `prefs.rs` | shared preferences | design |
| `api_v2.rs` | `/api/v2` REST | S4 routes implemented (hub, reauth, settings, pairing, devices, the gated `/connector` placeholder); S5 adds `/events`, `/attach/{core_id}/{address}`, `GET /machines[/{id}]`, `PATCH /machines/{id}`, `/machines/{id}/workspace[/ops]`, `POST /machines/{id}/terminals`, `GET /terminals[/{core_id}/{address}]`, `POST /terminals/{core_id}/{address}/lease` (Hub-owned machines; connector machines answer `503 machine_offline` until S7); the rest design |
| `sync_ws.rs` | `rea-sync.v1`; S4 notices → `pairing`/`devices`/`machines`/`sync` events | implemented (S5) |
| `attach_v2.rs` | `rea-terminal.v2` | implemented for Hub-owned cores (S5); the connector relay is S7 |
| `files_v2.rs` | routes Files/Git to the owning endpoint | design |

Dependencies: Rust 2024, axum 0.8.9 (ws), tokio 1.54.1, rusqlite 0.43 (bundled, backup), argon2
0.6, sha2 0.11, rand 0.10, base64, serde_json. New: `ed25519-dalek` (latest stable non-rc release,
pinned in `Cargo.lock`) and the path dependency `rea-protocol` with features `hc` and `crypto`.
No TLS crate: TLS ends at cloudflared or Caddy. `cargo audit` on `gateway/Cargo.lock` stays
blocking.

`USES` (methods required from the Hub core) gains `events.subscribe`, `doc.get`, `doc.set`,
`terminal.label`, `terminal.get`, `terminal.keep`, `machine.add`, `machine.connect` and
`machine.rm`.

## Configuration

Existing variables are listed in [GATEWAY-ARCHITECTURE.md](GATEWAY-ARCHITECTURE.md). New:

| Variable | Default | Meaning |
|---|---|---|
| `REA_HUB_CONNECTORS` | `0` | `1` allows the connector and public pairing routes to exist. The owner toggle must also be on. The compose file must opt in. Accepts `0`, `1`, `false`, `true`; anything else stops the Hub at start. |
| `REA_HUB_NAME` | hostname | the Hub's display name (stored in the `hub` row). 1-64 printable characters. When set it is the name: it renames the row at every start, and `PUT /api/v2/settings/ecosystem {hub_name}` answers `409 set_by_environment`. Unset: the stored name (first run: the kernel host name). |
| `REA_GW_TRUSTED_PROXIES` | empty (trust none) | exact comma-separated CIDR list of TCP peers allowed to set the client address header (`172.18.0.1/32`, `10.0.0.0/8`, `::1`; a bare address is one host). Host bits must be zero (`10.0.0.5/24` stops the Hub). IPv4-mapped IPv6 peers match their IPv4 network. |
| `REA_GW_CLIENT_IP_HEADER` | `x-forwarded-for` | which header a trusted proxy controls: `x-forwarded-for` (Caddy, nginx, Traefik; `CF-Connecting-IP` is then ignored, because those proxies pass a client's own `CF-Connecting-IP` through unchanged) or `cf-connecting-ip` (Cloudflare Tunnel in front: `CF-Connecting-IP`, then `X-Forwarded-For`). Anything else stops the Hub. Added by the S4 review; see Client IP. |

Any change to the live tile needs the person's authorization, including setting
`REA_GW_LOG_SETUP_TOKEN=0`.

`REA_GW_CORE_SESSION` now passes the shared session guard: empty, `default` and `herdr-rea` (in any <!-- name-check: keep (kept core session) -->
ASCII case) stop the Hub at start; of the reserved names only `herdr-rea-web` (production) is
allowed. Sandboxes use `rea-m08-<run>-hub`.

## Authentication and request guards

- Browsers keep the `__Host-rea_session` cookie (HttpOnly, Secure, SameSite=Strict, stored as
  SHA-256).
- Every cookie-authenticated POST, PUT, PATCH and DELETE under `/api/v2` passes
  `api::change_guard` (exact Origin plus `x-csrf-token`).
- `/api/v2/events` and `/api/v2/attach` need the exact Origin and the cookie. The session is
  re-validated every 30 s; when it ends the socket closes with 4401.
- Auth, setup and session routes stay at `/api/v1` unchanged: `/setup`, `/auth/login`,
  `/auth/logout`, `/auth/me`, `/auth/password`, `/sessions`.
- Errors keep the v1 shape `{error:{code, message}}`.
- Device credentials (connector scope) are valid only on `/api/v2/connector` and on the
  device-signed pairing and self-revoke routes. Every client API rejects them. Bearer auth for
  future mobile clients is reserved under `/api/v2` and not built in M08.
  Implemented (S4) in `api::session`, so every cookie route of `/api/v1` and `/api/v2`
  (WebSockets included) answers `401 {error:{code:'device_credential_refused'}}` to a request
  carrying any `x-rea-device*` header or an `Authorization` header with a `Rea-Device`,
  `Signature` or `Ed25519` scheme, even next to a valid cookie. On `/api/v2` cookie routes a
  `Bearer` scheme (or an `Authorization` value that is not text) is refused the same way. On
  `/api/v1` a `Bearer` header is left alone, as in 0.7.0: a forward-auth proxy (oauth2-proxy
  `--pass-authorization-header`) may pass one upstream next to the cookie (S4 review fix; the
  first S4 build refused it on `/api/v1` too). A `Basic` header is left alone everywhere.
- Device routes (`POST /api/v2/pairing/requests`, `.../poll`, `POST /api/v2/device/self/revoke`,
  `GET /api/v2/connector`) answer, in this order: `404 not_found` unless `REA_HUB_CONNECTORS=1`
  and the owner toggle are both on; `403 cookie_refused` with any `Cookie` header;
  `403 origin_refused` with any `Origin` header; `413 too_large` for a body over 4 KiB. The three
  POST routes read their body under a 4 KiB route limit (`DefaultBodyLimit`), so no more than
  4 KiB is buffered before these checks, announced length or not (TM-20; before the S4 review the
  global 256 KiB limit applied while reading).
- `POST /api/v1/auth/password` (M07) now counts a wrong current password as a failed sign-in for
  the client address (audit `password_change_failed` with the address) and answers
  `429 rate_limited` once the address (or everyone together) is over the login limits, so a stolen
  or unattended session cannot guess the password without limit (S4 review fix).

### Step-up

`POST /api/v2/auth/reauth {password}` sets `sessions.reauth_until = now + 10 min` (Unix ms) and
answers `{reauth_until}`. It is rate-limited like login and a wrong password counts as a failed
login for the client address (`401 bad_credentials`, then `429 rate_limited`). It passes
`change_guard`. Without it, step-up routes answer `403 {error:{code:'reauth_required'}}` (checked
after `change_guard`, so a missing CSRF token is still `403 bad_csrf`).

Routes that need step-up:

- opening a pairing window and approving a request (closing the window early and denying a
  request need no step-up: they only reduce exposure);
- device revoke and rename;
- `PUT /api/v2/settings/ecosystem`;
- machine add, forget, merge, rebind and import commit;
- export;
- ending a terminal from a client narrower than 761 px (a UI rule; the server also requires
  step-up when the request header `x-rea-client-class` is `phone`: implemented for
  `workspace/ops` edits with `terminals:'end'` in the S5 review, `403 reauth_required` before
  anything is logged or run; the v2 terminal DELETE route, when built, applies the same rule).

### Client IP

Contract: `CF-Connecting-IP`, then the rightmost `X-Forwarded-For` entry, but only when the TCP
peer is inside `REA_GW_TRUSTED_PROXIES`. Otherwise the peer address. Used for login and pairing
rate limits, `sessions.address` and `audit.ip`.

As implemented (`proxy.rs`, S4 and its review): a peer outside the list is the client whatever the
headers say. From a trusted peer, `REA_GW_CLIENT_IP_HEADER` decides:

- `x-forwarded-for` (the default): `X-Forwarded-For` only. `CF-Connecting-IP` is ignored. The
  shipped self-host HTTPS profile is Caddy, whose `reverse_proxy` passes a client's own
  `CF-Connecting-IP` through unchanged: trusting it there would let any LAN client choose its
  address, defeating the per-address limits, `sessions.address`, `audit.ip` and the request's
  `source_ip` the owner compares before approving (TM-05, TM-28). This is a deliberate deviation
  from the contract's order.
- `cf-connecting-ip` (Cloudflare Tunnel in front, which always sets it): the contract's rule. One
  `CF-Connecting-IP` value that parses as one address wins (two headers, a list or garbage are
  ignored), else `X-Forwarded-For`.

`X-Forwarded-For` (all such headers in order) is read from the right: trusted hops are skipped,
the first untrusted address is the client, a malformed entry stops the walk (the last trusted hop,
else the peer), and a chain of only trusted hops gives its leftmost. `host:port` entries are not
accepted. Login, setup, step-up and password-change limits use it, so five failures from one
address behind the tunnel no longer lock out everyone (TM-28).

Limit keys: an IPv4 address, or an IPv6 address's /64 (one subscriber holds a whole /64). The
login failure table only gains an entry when a password check fails (asking whether an address is
limited never adds one), forgets an address once its failures are older than 10 minutes, and past
10,000 addresses drops those with no recent failure (S4 review fix: it grew without bound).

Production behind cloudflared: set `REA_GW_TRUSTED_PROXIES` to the docker-proxy/bridge peer and
`REA_GW_CLIENT_IP_HEADER=cf-connecting-ip`. A proxy other than Cloudflare should also strip
`CF-Connecting-IP` and `True-Client-IP` from client requests (Caddy: `header_up -Cf-Connecting-Ip`
and `header_up -True-Client-Ip`).

## Client API (`/api/v2`)

All routes need the owner's cookie session unless marked public.

### Hub and ecosystem settings

| Method and path | Body or query | Answer | Notes |
|---|---|---|---|
| `GET /api/v2/hub` | — | `{hub_id, name, version, hub_pubkey, hub_fpr, protocols, connectors_enabled, pairing_open, server_time_ms}` | public, always available; `connectors_enabled` is the effective value (environment and toggle) |
| `POST /api/v2/auth/reauth` | `{password}` | `{reauth_until}` | step-up for 10 min |
| `GET /api/v2/settings/ecosystem` | — | `{connectors_env, connectors_enabled, connectors_active, hub_name, hub_name_from_env, hub_id, hub_fpr, version}` | `connectors_enabled` is the owner toggle; `connectors_active` both |
| `PUT /api/v2/settings/ecosystem` | `{connectors_enabled?, hub_name?}` | the same view | step-up; audited `connectors_enabled` (`on`/`off`) and `hub_renamed`; the toggle is stored even while `REA_HUB_CONNECTORS=0` (it then has no effect); turning it off also closes an open pairing window (audited `pairing_window_closed` `connectors_off`) |

### Pairing and devices

| Method and path | Notes |
|---|---|
| `POST /api/v2/pairing/windows` | step-up; answers `201 {window_id, code, expires_at, hub_fpr}`; `409 connectors_disabled` unless connectors are active |
| `DELETE /api/v2/pairing/windows/current` | closes the window early; `{closed}` |
| `GET /api/v2/pairing/requests` | `{window:{window_id, expires_at, failures, open}\|null, window_expired, requests:[{request_id, name, kind, os, arch, app_version, connector_version, key_store, core_id, core_id_short, core_name, core_version, source_ip, created, age_ms, expires_at, fingerprint, state}], hub_fpr}`: the pending requests of the open window (`open: true`), or, once its 10 minutes are over, of the newest window not closed while any of its requests is still pending (`open: false`, `window_expired: true`; each request lives 10 minutes from its own creation and can still be approved or denied); `window: null` otherwise |
| `POST /api/v2/pairing/requests/{id}/approve` | `{fingerprint_confirmed:true, name?}`; step-up; `{request_id, state:'approved', device_id, machine_id}` |
| `POST /api/v2/pairing/requests/{id}/deny` | audited |
| `POST /api/v2/pairing/requests` | public, gated; device-signed |
| `POST /api/v2/pairing/requests/{id}/poll` | public, gated; device-signed |
| `POST /api/v2/device/self/revoke` | public, gated; device-signed; `{revoked:true, already}` |
| `GET /api/v2/devices` | `[{device_id, kind, name, os, arch, app_version, connector_version, key_store, pubkey_fpr, scopes, created, approved, last_seen, last_ip, online, expires, key_rotated, revoked, revoked_reason, machine_id, rev}]` |
| `PATCH /api/v2/devices/{id}` | `{name, base_rev}`; step-up; `409 rev_mismatch` with `current` |
| `POST /api/v2/devices/{id}/revoke` | step-up; `{device_id, revoked:true, already}`; the machine becomes `revoked` |

Browser sessions stay on `/api/v1/sessions`. Pairing details: [DEVICE-PAIRING.md](DEVICE-PAIRING.md).

### Machines

| Method and path | Body or query | Notes |
|---|---|---|
| `GET /api/v2/machines` | — | `[Machine]` |
| `GET /api/v2/machines/{id}` | — | `Machine` |
| `PATCH /api/v2/machines/{id}` | `{display_name?, role?, base_rev}` | 409 with the current record on a rev mismatch |
| `POST /api/v2/machines` | `{name, target, host_key_fpr_confirmed}` | step-up; `machine.add` on the Hub core plus a `hub-ssh` row; the `ssh-keyscan` fingerprint must be confirmed first |
| `POST /api/v2/machines/{id}/connect` | — | `hub-ssh`: `machine.connect` |
| `DELETE /api/v2/machines/{id}?confirm=forget` | — | step-up; tombstones the row; for `hub-ssh` also `machine.rm`; nothing on a desktop changes |
| `POST /api/v2/machines/{id}/review` | `{accept:true}` | confirms the migration preview |
| `GET /api/v2/machines/{id}/review-preview` | — | `{spaces:[{space_id, name, tabs, terminals}], terminals_live, duplicates:[{machine_id, reason}], conflicting_space_names, prefs_differences}` |
| `GET /api/v2/machines/sightings` | — | |
| `GET /api/v2/machines/import/preview` | — | `{candidates:[{sighting_id, alias, core_id, host, target, seen_by, classification, match_machine_id?}]}` |
| `POST /api/v2/machines/import/commit` | `{items:[{sighting_id, action:'link'\|'add_to_hub'\|'ignore', name?, host_key_fpr_confirmed?}]}` | step-up |
| `GET /api/v2/machines/{id}/merge-preview?into=` | — | |
| `POST /api/v2/machines/{id}/merge` | `{into, base_rev}` | step-up |
| `POST /api/v2/machines/{id}/rebind` | `{core_id}` | step-up; confirms a core-id reset |

`Machine` and the rules: [MACHINE-REGISTRY.md](MACHINE-REGISTRY.md).

### Workspaces

| Method and path | Body | Answer |
|---|---|---|
| `GET /api/v2/machines/{id}/workspace` | — | `{machine_id, core_id, doc:'herdr-app', version, value, editable, read_only_reason?, source:'live'\|'cache', stale, fetched_ms}`; ETag `"<core_id>:<version>"`; `If-None-Match` gives 304 |
| `POST /api/v2/machines/{id}/workspace/ops` | `{op_id, issued_at, base_version\|null, edits:[WorkspaceEdit]}`; body 1.25 MiB or less on this route only | see below |

`editable` is false when the document fails validation (unknown node type or content, or ids
outside `^[A-Za-z0-9_.:-]{1,80}$`), when the machine is offline, or when `layout_edit` is off.

| Answer | Meaning |
|---|---|
| `200 {applied_version, results:[{edit_index, outcome:'applied'\|'noop'}]}` | applied |
| `409 {error:{code:'conflict'\|'name_changed'\|'target_missing'\|'id_exists_different', current_version, failing_edit}}` | intent no longer valid, or 3 conflicts |
| `422 {error:{code:'invalid'}}` | invalid edit or result |
| `403 {error:{code:'capability_disabled'}}` | the machine's policy forbids it |
| `423 {error:{code:'read_only'}}` | document not editable |
| `503 {error:{code:'machine_offline'}}` | no live route; never queued |
| `409 {error:{code:'expired'}}` | `issued_at` more than 15 s from Hub time |

A repeated `op_id` returns the stored result (`op_log`, 24 h). As implemented (S5 review): the op
log is asked before `issued_at` is checked, so a retry of a lost reply with the identical body
gets the stored answer however late it comes; only an unknown `op_id` gets `409 expired`. An op
still running answers `409 busy`; one left `running` by an earlier Hub process (or for over
2 minutes) answers `202 {status:'unknown', op_id}`; the same `op_id` with another body `422`.
The same applies to `POST .../terminals` and `POST .../lease`. On a phone
(`x-rea-client-class: phone`) an edit with `terminals:'end'` needs a step-up (`403
reauth_required`). `WorkspaceEdit`:
[SYNC-PROTOCOL.md](SYNC-PROTOCOL.md#workspaceedit). Conflict rules:
[SYNC-CONFLICT-RESOLUTION.md](SYNC-CONFLICT-RESOLUTION.md).

### Terminals and leases

| Method and path | Body or query | Answer |
|---|---|---|
| `GET /api/v2/terminals?machine=<id>` | — | `[TerminalView]` |
| `GET /api/v2/terminals/{core_id}/{address}` | — | `TerminalView` |
| `GET /api/v2/terminals/{core_id}/{address}/read?lines=40` | — | sanitized text |
| `POST /api/v2/machines/{id}/terminals` | `{op_id, issued_at, client_id, kind:'shell'\|'agent', agent_id?, task?, cwd?, name?, cols, rows, place}` | `{ref, pid, created_ms, placed, space_id, tab_id}`, or `202 {status:'unknown', op_id}` (resolved through `terminal.find`) |
| `DELETE /api/v2/terminals/{core_id}/{address}?confirm=end&op_id=&issued_at=` | — | ends the terminal |
| `POST /api/v2/terminals/{core_id}/{address}/seen` | `{turn}` | |
| `POST /api/v2/terminals/{core_id}/{address}/pin` | `{pinned}` | |
| `POST /api/v2/terminals/{core_id}/{address}/lease` | `{action:'take'\|'release', client_id, op_id, issued_at, epoch?}` | `{epoch\|null}` |
| WebSocket `GET /api/v2/attach/{core_id}/{address}` | `?cols&rows&mode&fit&resumed&client_id` | `rea-terminal.v2` |

`TerminalView` and `rea-terminal.v2`: [SYNC-PROTOCOL.md](SYNC-PROTOCOL.md). Lease rules:
[SESSION-CONTINUITY.md](SESSION-CONTINUITY.md).

### Agents, inbox, preferences

| Method and path | Body | Answer |
|---|---|---|
| `GET /api/v2/agents?machine=<id>` | — | `{installed:{id:bool\|null}, running:[TerminalView with status]}` |
| `GET /api/v2/inbox` | — | `[{id, ref, machine_id, space_id, app, kind, msg, title, since, turn, actions}]` |
| `POST /api/v2/inbox/{id}/seen` | — | sets `herdr.seen=turn` through the owning endpoint |
| `POST /api/v2/inbox/{id}/answer` | `{op_id, issued_at, client_id, action, epoch, turn, status_ms}` | `200 {sent:true}`; `409 stale_prompt\|expired`; `403 not_holder\|capability_disabled`; `503 machine_offline`; never queued |
| `GET /api/v2/prefs` | — | `{values:{key:value}, revs:{key:rev}}` |
| `PATCH /api/v2/prefs` | `{op_id, changes:[{key, value, base_rev}]}` | `{results:[{key, ok, rev, current?}]}`; a key outside the allow-list gives 422 |

Inbox item fields: `id` is `'ib' + 32 hex` (the first 16 bytes of
`sha256(core_id + '/' + address + '@' + status_ms)`); `ref`; `machine_id`; `space_id`; `app`;
`kind` is `permission`, `question`, `auth`, `error` or `done`; `msg` is sanitized, 200 characters
or fewer; `title`; `since` is `status_ms`; `turn`; `actions` is `['open','mark_seen']`, plus
`['approve','deny']` only with a verified adapter.

### Files and Git

Routed to the owning endpoint. The Hub core and `hub-ssh` machines keep the M07 scripts.

| Method and path |
|---|
| `GET /api/v2/machines/{id}/files/roots` |
| `GET .../files/list?root&path` |
| `GET .../files/preview?root&path` |
| `POST .../files/change {op_id, issued_at, op, root, path, to?}` |
| `POST .../files/upload` (chunked: begin, chunk, finish, abort) |
| `GET .../files/download?root&path` |
| `GET .../git/status?root` |
| `GET .../git/diff?root&path&staged` |
| `POST .../git/stage`, `.../git/unstage`, `.../git/commit {op_id, issued_at, root, paths\|message}` |
| `GET .../git/worktrees?root` |
| `POST .../git/worktrees {op_id, issued_at, root, name, base}` |

### Sync health, repair, export, audit

| Method and path | Notes |
|---|---|
| `GET /api/v2/sync/status` | per machine `{route, state, last_snapshot_ms, event_lag_ms, rtt_ms, doc_version, conflicts_24h, protocol, core_version, connector_version}` |
| `POST /api/v2/sync/now` | asks every connector for `sync.snapshot` and re-reads Hub-core documents |
| `POST /api/v2/sync/repair` | `{dry_run:true}` by default; re-reads every document and rebuilds caches and indexes; never deletes |
| `GET /api/v2/export` | step-up; JSON of Hub metadata with no secrets, no `hub.key`, no audit details |
| `GET /api/v2/audit?before=&limit=` | |
| `GET /api/v2/diagnostics` | |

### Realtime and connector sockets

| Path | Subprotocol | Who |
|---|---|---|
| `GET /api/v2/events` | `rea-sync.v1` | browsers (cookie, exact Origin) |
| `GET /api/v2/attach/{core_id}/{address}` | `rea-terminal.v2` | browsers (cookie, exact Origin) |
| `GET /api/v1/attach/{*address}` | `rea-terminal.v1` | M07 clients; resolved to the canonical `(core_id, address)` and the same `LeaseBook` |
| `GET /api/v2/connector` | `rea-connector.v1` | connectors only; any `Origin` or `Cookie` header gives 403. S4 shipped the gating (404 while connectors are off, 403 for a cookie or Origin); S7 serves the socket (429 over 30 upgrades a minute per address, 400 without the subprotocol) |

## Database v2

The migration lives in `gateway/src/db.rs`, which takes over `migrate()` from `auth.rs`;
`SCHEMA_VERSION` becomes 2.

- Before migrating, an online SQLite backup is written to
  `data/backups/gateway-v1-<UTC yyyymmddThhmmssZ>.db` (mode 0600). The migration aborts if the
  backup fails.
- Everything runs in one `BEGIN … COMMIT`.
- A newer schema is refused, as today.
- Rollback means restoring the backup and starting the `-prev` image (0.7.0), because 0.7.0
  refuses `user_version` 2.

As implemented (S4):

- A newer schema is refused before anything is written: no journal-mode switch, no backup, no
  `hub.key`.
- The backup is made self-contained (rollback journal, so the copy is one file), re-opened
  read-only and checked (`integrity_check`, `user_version` 1, the same owner rows) before the
  migration starts. Its SHA-256 goes beside it as `<name>.sha256` (`<hex>  <name>`, 0600), into
  the start log, and into the `db_migrated` audit row (actor `system`). `backups/` is 0700. An
  unverified copy is deleted and the migration aborts with the database unchanged.
- The same transaction creates the `hub` row (`hub_id`, the name, the public key of `hub.key`).
  A new database is created at version 2 directly (no backup: nothing to keep).
- On every start the `hub` row's public key must match `hub.key`. A missing `hub.key` beside a
  version 2 database stops the Hub (it never re-keys itself: paired devices pin the key); so does
  a different key.
- Times in the new tables are Unix ms. `sessions` and `audit` keep their 0.7.0 seconds;
  `sessions.reauth_until` is Unix ms.
- Tested: a v1 database written by the real 0.7.0 binary migrates with owner, sessions and audit
  intact; 0.7.0 refuses the migrated file; 0.7.0 runs on the restored backup (old session and
  password work); the new Hub migrates the restored copy again; a version 3 database is refused
  untouched (`gateway/tests/m08-migrate.mjs`, `db.rs` unit tests).

```sql
CREATE TABLE hub (
  id INTEGER PRIMARY KEY CHECK (id = 1),
  hub_id TEXT NOT NULL,                       -- 'hb_' + 26 crockford32
  name TEXT NOT NULL,
  pubkey BLOB NOT NULL,                       -- Ed25519 public; seed in data/hub.key (0600)
  connectors_enabled INTEGER NOT NULL DEFAULT 0,
  created INTEGER NOT NULL,
  rev INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE devices (
  id TEXT PRIMARY KEY,                        -- 'dv_' + 26
  kind TEXT NOT NULL CHECK (kind IN ('desktop','server','mobile')),
  name TEXT NOT NULL,
  os TEXT NOT NULL, arch TEXT NOT NULL, app_version TEXT NOT NULL, connector_version TEXT NOT NULL,
  pubkey BLOB NOT NULL UNIQUE, pubkey_fpr TEXT NOT NULL,
  prev_pubkey BLOB, prev_valid_until INTEGER,
  key_store TEXT NOT NULL CHECK (key_store IN ('credman','secret-service','file')),
  scopes TEXT NOT NULL DEFAULT '["connector"]',
  capabilities TEXT NOT NULL DEFAULT '{}',    -- last policy the connector reported (display only)
  created INTEGER NOT NULL, approved INTEGER NOT NULL, approved_by_session TEXT NOT NULL,
  key_rotated INTEGER, expires INTEGER NOT NULL,
  last_seen INTEGER, last_ip TEXT NOT NULL DEFAULT '',
  revoked INTEGER, revoked_reason TEXT,
  rev INTEGER NOT NULL DEFAULT 1
);
CREATE TABLE pairing_windows (
  id TEXT PRIMARY KEY,                        -- 'pw_' + 26
  code_hash TEXT NOT NULL,
  created INTEGER NOT NULL, expires INTEGER NOT NULL,
  failures INTEGER NOT NULL DEFAULT 0,
  closed INTEGER, opened_by_session TEXT NOT NULL
);
CREATE TABLE pairing_requests (
  id TEXT PRIMARY KEY,                        -- 'pr_' + 26
  window_id TEXT NOT NULL REFERENCES pairing_windows(id),
  pubkey BLOB NOT NULL, pubkey_fpr TEXT NOT NULL,
  nonce TEXT NOT NULL UNIQUE,
  name TEXT NOT NULL, kind TEXT NOT NULL, os TEXT NOT NULL, arch TEXT NOT NULL,
  app_version TEXT NOT NULL, connector_version TEXT NOT NULL, key_store TEXT NOT NULL,
  core_id TEXT NOT NULL, core_name TEXT NOT NULL, core_version TEXT NOT NULL,
  source_ip TEXT NOT NULL, created INTEGER NOT NULL, expires INTEGER NOT NULL,
  state TEXT NOT NULL CHECK (state IN ('pending','approved','denied','expired','claimed')),
  deny_reason TEXT, device_id TEXT REFERENCES devices(id), machine_id TEXT
);
CREATE TABLE machines (
  id TEXT PRIMARY KEY,                        -- 'mc_' + 26
  display_name TEXT NOT NULL,
  role TEXT NOT NULL CHECK (role IN ('hub-container','desktop','server','nas-host','ssh-server')),
  route TEXT NOT NULL CHECK (route IN ('hub-core','hub-ssh','connector','none')),
  owner_device TEXT REFERENCES devices(id),
  hub_alias TEXT,                             -- machine name on the Hub core (route hub-ssh)
  host_key_fpr TEXT,
  core_id TEXT,                               -- current; history in machine_cores
  core_name TEXT, core_version TEXT, os TEXT, arch TEXT, hostname TEXT, app_version TEXT,
  capabilities TEXT NOT NULL DEFAULT '{}', roots TEXT NOT NULL DEFAULT '[]',
  state TEXT NOT NULL DEFAULT 'offline', state_since INTEGER, why TEXT,
  identity_note TEXT,                         -- e.g. 'core_id_changed:<hex>' awaiting /rebind
  reviewed INTEGER NOT NULL DEFAULT 0,        -- migration preview confirmed by the owner
  created INTEGER NOT NULL, last_seen INTEGER,
  rev INTEGER NOT NULL DEFAULT 1, deleted INTEGER   -- tombstone, kept 30 days
);
CREATE UNIQUE INDEX machines_core ON machines(core_id) WHERE deleted IS NULL AND core_id IS NOT NULL;
CREATE TABLE machine_cores (
  core_id TEXT PRIMARY KEY, machine_id TEXT NOT NULL REFERENCES machines(id),
  first_seen INTEGER NOT NULL, last_seen INTEGER NOT NULL, retired INTEGER
);
CREATE TABLE machine_sightings (
  id TEXT PRIMARY KEY,                        -- 'sg_' + 26
  seen_by TEXT NOT NULL REFERENCES machines(id),
  alias TEXT NOT NULL, core_id TEXT, host TEXT, target TEXT, version TEXT, state TEXT,
  last_seen INTEGER NOT NULL,
  status TEXT NOT NULL DEFAULT 'new' CHECK (status IN ('new','linked','ignored','imported')),
  linked_machine TEXT REFERENCES machines(id),
  UNIQUE (seen_by, alias)
);
CREATE TABLE workspace_cache (                -- last known layout for offline display only
  machine_id TEXT PRIMARY KEY REFERENCES machines(id),
  core_id TEXT NOT NULL, version INTEGER NOT NULL,
  value TEXT NOT NULL, sha256 TEXT NOT NULL, fetched INTEGER NOT NULL
);                                            -- written at most once per 10 s per machine and on link close
CREATE TABLE op_log (                         -- idempotency, pruned after 24 h; never stores payloads
  op_id TEXT PRIMARY KEY, actor TEXT NOT NULL, machine_id TEXT, kind TEXT NOT NULL,
  created INTEGER NOT NULL, status TEXT NOT NULL, result TEXT, payload_sha256 TEXT NOT NULL
);
CREATE TABLE prefs (
  key TEXT PRIMARY KEY, value TEXT NOT NULL, rev INTEGER NOT NULL,
  updated INTEGER NOT NULL, updated_by TEXT NOT NULL   -- 'owner:<session8>' | 'device:<dv_>'
);
ALTER TABLE sessions ADD COLUMN reauth_until INTEGER NOT NULL DEFAULT 0;
ALTER TABLE audit ADD COLUMN actor TEXT NOT NULL DEFAULT 'owner';
ALTER TABLE audit ADD COLUMN machine_id TEXT;
ALTER TABLE audit ADD COLUMN ip TEXT NOT NULL DEFAULT '';
CREATE INDEX audit_ts ON audit(ts);
PRAGMA user_version = 2;
```

The `owner` table (`CHECK id = 1`) is unchanged. Multi-user stays disabled.

### Preference allow-list

| Group | Keys |
|---|---|
| From `settings.json` | `theme`, `appearance`, `colors`, `font`, `font_weight`, `font_weight_bold`, `font_ligatures`, `terminal_line_height`, `terminal_cell_width`, `ui_font`, `copy_on_select`, `pane_scrollbars`, `minimum_contrast` |
| Hub-only | `favorites` (a JSON array of `'<machine_id>:<space_id>'`) |
| Never synced | `zoom`, `core`, `font_size`, `sounds.*` (the file paths), `option_as_alt`, `terminal_scroll_speed`, `telemetry`, `clipboard_write`, `view.json`, `window.json`, `layouts`, `keys.json` |

### Audit events

New: `pairing_window_opened`, `pairing_requested`, `pairing_approved`, `pairing_denied`,
`pairing_replay`; `device_connected` (at most 1 per device per hour), `device_rotated`,
`device_revoked`; `connectors_enabled`; also written by S4: `pairing_bad_code` (window id and
failure count), `pairing_window_closed`, `device_renamed`, `hub_renamed`, `reauth`,
`reauth_failed`, `db_migrated`. Rows carry `actor` (`owner`, `device:<dv_>`, `system`) and the
client address in `ip`; `machine_added`, `machine_imported`, `machine_merged`,
`machine_rebound`, `machine_forgotten`, `machine_reviewed`; `lease_taken`, `lease_released`
(ids only); `workspace_op` (op kind and ids only); `terminal_started`, `terminal_ended`;
`answer_sent`; `prefs_changed` (keys only); `input_refused` (counts).

Never logged: passwords, codes, keys, tokens, document bodies, input bytes, file contents, task
text.

### In memory only

Rebuilt from cores and links after a restart: live terminal facts, the latest workspace values,
lease mirrors, link state and RTT, the event ring, the inbox, presence.

### Data folder additions

`hub.key` (0600; sensitive, included in backups) and `backups/` (0700; each migration backup
0600 with its `.sha256`). `optermix-hub backup <file>` writes the database copy and, beside
it, `<file>.hub.key` (a copy of `hub.key`, 0600, never over an existing file; S4 review fix). A
schema-2 database opens only next to the key it was made with: a restore must put both back
(`<file>` as `gateway.db`, `<file>.hub.key` as `hub.key`, mode 0600, owned by the Hub's user),
replacing any newer `hub.key` a fresh start created. A 0.7.0 data folder has no key yet: the
command then copies the database only. `deployment/self-host/backup.sh` and `restore.sh` (S18)
still copy `gateway.db` only and must adopt the key copy.

### Notices for later slices

`State.notices` (a `tokio::sync::broadcast` of `devices::Notice`) carries `Pairing` (a window or
request changed), `Device(id)`, `Revoked(id)`, `Machine(id)` (a machine created or re-linked by an
approval, or set `revoked` with its device; added by the S4 review) and `Hub` (name or toggle). The
sync bus (S5) turns them into `pairing`/`devices`/`machines` events; the connector link (S7)
closes a revoked device's link with 4403. Its pairing snapshot should come from
`Pairing::pending()`, so it shows requests that outlive their window too. `Devices::verify` (current key, or the previous one until `prev_valid_until`; revoked →
4403, expired → 4401 `credential_expired`), `Devices::rotate` (both signatures, idempotent on a
lost ack) and `Devices::rotate_done` are the storage side of the handshake and of rotation.

## Core watcher, bus and leases

| Part | Behaviour |
|---|---|
| Core watcher | one unfiltered `events.subscribe` on the Hub's own core, re-subscribed after loss; doc events dispatched by `data.name`; `machine.list` polled every 5 s because the core emits no machine-state events |
| Bus | in-memory ring of 4096 events or 8 MiB, random boot epoch, `seq` +1 per event, topic fan-out, snapshots; terminal events coalesced to 4 per second per terminal, status and turn never delayed |
| `LeaseBook` | `rea.control` arbitration for the Hub container core and `hub-ssh` machines (`doc.get`/`doc.set` with `on: <hub_alias>`), keyed by canonical `(core_id, tN)`; v1 and v2 clients share it, so they can never both control a terminal |
| `workspace_cache` | written at most once per 10 s per machine and on link close; offline display only |

## Limits

| Limit | Value |
|---|---|
| Request body | 256 KiB; workspace ops route 1.25 MiB (S5: every API router sets 256 KiB through `DefaultBodyLimit`, the device routes 4 KiB; after the S5 review the S5 POST routes (ops, terminal start, lease) check the session, Origin and CSRF token first and only then read the body with their own limit, answering `413 too_large`; the global layer cuts anything over 1.25 MiB + 64 KiB) |
| Connector link | see [SYNC-PROTOCOL.md](SYNC-PROTOCOL.md#limits) |
| Sync socket outbound | 1 MiB per client, then resync |
| Event ring | 4096 events or 8 MiB |
| Connector upgrades | 30 per minute per trusted IP, then 429 |
| Pairing requests | 5 per 10 min per trusted IP; 10 per hour globally |

## Deployment

Same single tile, port binding and volumes. No new services, ports or sidecars. The compose files
(`deployment/casaos/docker-compose.yml`, `deployment/self-host/compose.yaml`, `.env.example`)
gain `REA_HUB_CONNECTORS=0`, `REA_HUB_NAME` and `REA_GW_TRUSTED_PROXIES`. `data/hub.key` (0600)
lives in the existing data volume and is included in backups. The migration backs the database up
automatically, and the `-prev` image tag is kept. The upgrade drill and runbook are S18
deliverables (`docs/MIGRATION-GUIDE.md`, not yet written).

As implemented (S18; supersedes "still copy `gateway.db` only" under Data folder additions and
"not yet written" above):

- `backup.sh` writes `<backups>/<UTC time>/` (0700) with `gateway.db`, `hub.key` (from the
  gateway's `<file>.hub.key`; schema 2 without it is an error), `workspace.tar.gz` with
  `--workspace` (streamed out of the container, never staged in `/data`), `INFO` and
  `SHA256SUMS`, all 0600, and removes its temporary database and key copies from `/data`. It
  leaves an existing `REA_BACKUP_DIR` as it is. `restore.sh` checks `SHA256SUMS`, refuses a
  schema-2 backup without `hub.key`, copies `gateway.db` and `hub.key` in first (owned by the data
  folder's owner, 0600), then keeps the current `gateway.db` with its `-wal`/`-shm` as
  `gateway.db.replaced-<UTC time>` and a different current key as `hub.key.replaced-<UTC time>`
  (never deleted), and with `--no-start` leaves the gateway stopped for a rollback to another
  image. Both take `COMPOSE_FILE`/`COMPOSE_PROJECT_NAME`, so they also serve the CasaOS tile and
  the drill; folder arguments are taken from the caller's folder.
- Self-host Compose: image `${REA_IMAGE:-optermix-hub}:${REA_VERSION:-0.9.0}-uid${REA_UID}`; the project
  name `REA_PROJECT` is required (or `-p`), because on a CasaOS host the default `herdr-rea` is the <!-- name-check: keep (kept CasaOS app id and project name) -->
  app's project; `REA_HUB_CONNECTORS` (default 0), `REA_HUB_NAME`, `REA_GW_TRUSTED_PROXIES`,
  `REA_GW_CLIENT_IP_HEADER`. `install.sh` builds only when `REA_VERSION` is the tree's
  `gateway/Cargo.toml` version and never over an existing tag whose
  `org.opencontainers.image.version` label differs (the 0.7.0 rollback image has none);
  `install.sh --no-build` starts an existing image (rollback, `.env` changes); it backs up before
  replacing a running image and prints the network values for `REA_GW_TRUSTED_PROXIES`. The
  Caddyfile removes `Cf-Connecting-Ip` and `True-Client-Ip` (`header_up -…`).
- Trusted proxy on the host (cloudflared or Caddy reaching the published `127.0.0.1` port): every
  local account and host-network container connects from the same network gateway address and
  can choose its reported address; only the global sign-in limit applies to them. An accepted
  deployment risk (not TM-30), documented in [MIGRATION-GUIDE.md](MIGRATION-GUIDE.md#new-settings).
- CasaOS file (0.8.0): connectors off, `REA_GW_LOG_SETUP_TOKEN=0`, its own network `hub` pinned to
  `172.31.92.0/24` so that the peer cloudflared's requests arrive from (docker-proxy, the network's
  gateway) is known: `REA_GW_TRUSTED_PROXIES=172.31.92.1/32`,
  `REA_GW_CLIENT_IP_HEADER=cf-connecting-ip`. The host's default address pools are exhausted, so a
  network without a fixed subnet could not be created anyway.
- `scripts/m08-migrate-drill.sh` and [MIGRATION-GUIDE.md](MIGRATION-GUIDE.md) (upgrade, checks,
  rollback, the CasaOS runbook that waits for the person's approval); results in
  `docs/evidence/m08/s18/`.
