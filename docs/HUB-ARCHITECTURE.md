# Hub architecture (`gateway/`, M08)

**Status: design (M08, not yet implemented).** The M07 gateway described in
[GATEWAY-ARCHITECTURE.md](GATEWAY-ARCHITECTURE.md) exists and is unchanged today. This document
describes how it grows into the Hub (ADR-11). Overview:
[ECOSYSTEM-ARCHITECTURE.md](ECOSYSTEM-ARCHITECTURE.md). Wire protocols:
[SYNC-PROTOCOL.md](SYNC-PROTOCOL.md).

The Hub is the same binary (`herdr-rea-gateway`), container, `gateway.db` and CasaOS tile. It is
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
| `main.rs` | startup, routing, headers, shutdown; `healthcheck`, `backup` | existing (0.7.0); new routes added |
| `api.rs` | `/api/v1` handlers; changes: trusted client IP; refuses a task that starts with `-` | existing; changes design (M08, not yet implemented) |
| `auth.rs` | owner, sessions, CSRF, rate limits; `migrate()` moves to `db.rs` | existing |
| `config.rs` | environment configuration; new variables below | existing; additions design |
| `core.rs` | becomes a re-export of `rea_protocol::hc`; drops the non-schema attach `display {client}` | existing; change design |
| `registry.rs` | agent registry from `defaults/programs.json` | existing |
| `workspace.rs` | Files/Git via `machine.exec`; adds `GIT_CEILING_DIRECTORIES`, `--no-textconv`, porcelain `u ` unmerged records | existing; hardening design |
| `ws.rs` | `rea-terminal.v1`; v1 attach goes through `leases.rs` and canonical addresses | existing; change design |
| `db.rs` | migration v2, pre-migration backup | design (M08, not yet implemented) |
| `hubkey.rs` | Ed25519 identity, `data/hub.key` | design |
| `proxy.rs` | trusted client IP | design |
| `devices.rs` | devices, step-up, device-signed requests, rotation, revocation | design |
| `pairing.rs` | pairing windows and requests | design |
| `machines.rs` | registry, `machine_cores`, sightings, import preview and commit, merge, rebind, migration review | design |
| `bus.rs` | event ring, epoch, snapshots, topic fan-out | design |
| `corewatch.rs` | unfiltered subscription on the Hub's own core; doc and terminal tracking; `machine.list` every 5 s | design |
| `endpoint.rs` | `Endpoint` trait; `LocalEndpoint{on: None \| alias}` for `hub-core` and `hub-ssh` | design |
| `link.rs` | `ConnectorEndpoint`: the `/api/v2/connector` WebSocket, one actor per link, op dispatch, stream multiplexing, credits | design |
| `leases.rs` | `LeaseBook` for Hub-arbitrated cores using `rea_protocol::lease`; replaces the `ws.rs` controller map for v1 too | design |
| `workspace_ops.rs` | `WorkspaceEdit` for Hub-owned cores | design |
| `agents.rs` | agents and inbox | design |
| `prefs.rs` | shared preferences | design |
| `api_v2.rs` | `/api/v2` REST | design |
| `sync_ws.rs` | `rea-sync.v1` | design |
| `attach_v2.rs` | `rea-terminal.v2` | design |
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
| `REA_HUB_CONNECTORS` | `0` | `1` allows the connector and public pairing routes to exist. The owner toggle must also be on. The compose file must opt in. |
| `REA_HUB_NAME` | hostname | the Hub's display name (stored in the `hub` row) |
| `REA_GW_TRUSTED_PROXIES` | empty (trust none) | exact CIDR list of TCP peers allowed to set `CF-Connecting-IP` or `X-Forwarded-For` |

Any change to the live tile needs the person's authorization, including setting
`REA_GW_LOG_SETUP_TOKEN=0`.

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

### Step-up

`POST /api/v2/auth/reauth {password}` sets `sessions.reauth_until = now + 10 min`. It is
rate-limited like login. Without it, step-up routes answer
`403 {error:{code:'reauth_required'}}`.

Routes that need step-up:

- pairing windows and approve;
- device revoke and rename;
- `PUT /api/v2/settings/ecosystem`;
- machine add, forget, merge, rebind and import commit;
- export;
- ending a terminal from a client narrower than 761 px (a UI rule; the server also requires
  step-up when the request header `x-rea-client-class` is `phone`).

### Client IP

`CF-Connecting-IP`, then the rightmost `X-Forwarded-For` entry, but only when the TCP peer is
inside `REA_GW_TRUSTED_PROXIES`. Otherwise the peer address. Used for login and pairing rate
limits, `sessions.address` and `audit.ip`.

## Client API (`/api/v2`)

All routes need the owner's cookie session unless marked public.

### Hub and ecosystem settings

| Method and path | Body or query | Answer | Notes |
|---|---|---|---|
| `GET /api/v2/hub` | — | `{hub_id, name, version, hub_pubkey, hub_fpr, protocols, connectors_enabled, pairing_open, server_time_ms}` | public, always available |
| `POST /api/v2/auth/reauth` | `{password}` | — | step-up for 10 min |
| `GET /api/v2/settings/ecosystem` | — | `{connectors_env, connectors_enabled, hub_name, hub_id, hub_fpr, version}` | |
| `PUT /api/v2/settings/ecosystem` | `{connectors_enabled?, hub_name?}` | — | step-up; audited `connectors_enabled` |

### Pairing and devices

| Method and path | Notes |
|---|---|
| `POST /api/v2/pairing/windows` | step-up; answers `{window_id, code, expires_at}` |
| `DELETE /api/v2/pairing/windows/current` | closes the window early |
| `GET /api/v2/pairing/requests` | pending requests of the open window |
| `POST /api/v2/pairing/requests/{id}/approve` | `{fingerprint_confirmed:true, name?}`; step-up |
| `POST /api/v2/pairing/requests/{id}/deny` | audited |
| `POST /api/v2/pairing/requests` | public, gated; device-signed |
| `POST /api/v2/pairing/requests/{id}/poll` | public, gated; device-signed |
| `POST /api/v2/device/self/revoke` | public, gated; device-signed |
| `GET /api/v2/devices` | `[{device_id, kind, name, os, arch, app_version, connector_version, key_store, pubkey_fpr, scopes, created, approved, last_seen, last_ip, online, expires, key_rotated, revoked, revoked_reason, machine_id, rev}]` |
| `PATCH /api/v2/devices/{id}` | `{name, base_rev}`; step-up |
| `POST /api/v2/devices/{id}/revoke` | step-up |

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

A repeated `op_id` returns the stored result (`op_log`, 24 h). `WorkspaceEdit`:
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
| `GET /api/v2/connector` | `rea-connector.v1` | connectors only; any `Origin` or `Cookie` header gives 403 |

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
`device_revoked`; `connectors_enabled`; `machine_added`, `machine_imported`, `machine_merged`,
`machine_rebound`, `machine_forgotten`, `machine_reviewed`; `lease_taken`, `lease_released`
(ids only); `workspace_op` (op kind and ids only); `terminal_started`, `terminal_ended`;
`answer_sent`; `prefs_changed` (keys only); `input_refused` (counts).

Never logged: passwords, codes, keys, tokens, document bodies, input bytes, file contents, task
text.

### In memory only

Rebuilt from cores and links after a restart: live terminal facts, the latest workspace values,
lease mirrors, link state and RTT, the event ring, the inbox, presence.

### Data folder additions

`hub.key` (0600; sensitive, included in backups) and `backups/`.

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
| Request body | 256 KiB; workspace ops route 1.25 MiB |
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
