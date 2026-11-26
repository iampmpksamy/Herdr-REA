# Sync conflict resolution and offline behaviour (M08)

**Status: design (M08, not yet implemented)**, except the desktop's own compare-and-set behaviour,
which exists today (`src/mirror_sync.rs`). Decisions: ADR-15, ADR-16 and ADR-17 in
[ARCHITECTURE-DECISIONS.md](ARCHITECTURE-DECISIONS.md). Messages:
[SYNC-PROTOCOL.md](SYNC-PROTOCOL.md).

Principle: nothing is last-writer-wins without the user seeing it. Every write to a core document
is compare-and-set against a fresh read. Every write to a Hub record carries a `base_rev`. The
single exception is the `herdr.seen` label, which is only ever raised.

## Who is authoritative

| Data | Authority | Conflict rule |
|---|---|---|
| Workspace structure (spaces, tabs, panes) | the owning core's `herdr-app` document | CAS; intent re-applied at the endpoint |
| Controller leases | the owning core's `rea.control` | CAS; epochs only increase |
| Terminals, processes, OSC 7501 status | the owning core | facts, not edited |
| Seen and pinned | the owning core's labels | `herdr.seen` only raised |
| Devices, registry rows and display names | Hub SQLite, `rev` per record | `base_rev`; 409 with the current record |
| Shared preferences, favorites | Hub SQLite, `rev` per key | `base_rev` per key; the user chooses |
| `op_log`, audit | Hub SQLite | append-only |
| View state (`view.json`, `window.json`, focus, zoom, font size) | each device | never synced |

## Remote workspace edits

A web client sends an intent, never a document. The endpoint that owns the core applies it.

```
 client ── WorkspaceEdit batch {op_id, issued_at, base_version, edits} ──► Hub ──► owning endpoint
                                                                                    │
     ┌──────────────────────────────── attempt 1..3 ───────────────────────────────┤
     │ doc.get [herdr-app] → {version: v, value}                                    │
     │ removals: Park (label herdr.space='', herdr.tab='', keep false) or kill      │
     │ apply each edit to the raw JSON (unknown fields kept)                        │
     │ validate (shape, ≤ 1 MiB, depth ≤ 64, ≤ 20,000 nodes, known node types, ids) │
     │ doc.set {version: v}                                                         │
     │   ok ───────────────────────────────────────────► 200 {applied_version, results}
     │   conflict ──► intent still well defined? yes ──► next attempt               │
     │                                           no  ──► 409 name_changed / target_missing /
     └──────────────────────────────────────────────────  id_exists_different       │
                after 3 conflicts ─────────────────────► 409 conflict_exhausted, nothing written
```

| Situation after a conflict | Result |
|---|---|
| rename, move, set_folder: target exists and `expect_name` (if given) still matches | re-applied |
| rename, move or set_folder when the target is gone or `expect_name` no longer matches | 409 `name_changed` (the error list also has `target_missing`; S3 fixes which code each case returns) |
| remove or close of a target that is already absent | `noop` success |
| create (through `terminal.start` place) with an id that exists with identical content | `noop` |
| create with an id that exists with different content | 409 `id_exists_different` |
| 3 conflicts in a row | 409 `conflict_exhausted`; nothing written |
| invalid edit or invalid result | 422 `invalid` |

- A batch is all-or-nothing inside one CAS.
- The web shows "Changed on <machine>: view updated", keeps the user's typed text, and lets them
  retry deliberately.
- Removals that keep terminals first run the desktop's Park step (labels cleared, `keep=false`),
  so desktop adoption never brings the space back. `'end'` kills only after explicit
  confirmation.
- A repeated `op_id` returns the stored result (24 h).

## Desktop edits

Unchanged (`src/mirror_sync.rs`). The desktop writes its own core within 400 ms. When a Hub write
lands on top of an unsent desktop edit, the desktop re-reads, keeps the core's copy and shows
"Layout changed elsewhere". This is visible, never silent, and rare: the Hub writes only on
explicit user actions. S8 measures the conflict rate over 100 concurrent edits. The desktop
3-way merge is deferred (ADR-20).

## Malformed or newer documents

If the Hub or the connector cannot fully validate a document (unknown node type or content,
oversize, ids outside the pattern), that machine's workspace is read-only on the web: "Layout from
a newer app; edit it on the desktop". No endpoint ever rewrites it. The web renders an unknown
node as an "Unsupported pane" placeholder.

## Hub-owned records

- Writes use `base_rev` compare-and-set.
- Preferences have a `rev` per key. On a mismatch the server keeps its value and returns
  `{ok:false, current}`; the UI offers "Use mine" or "Keep server".
- Machine and device renames use `base_rev`. A mismatch returns 409 with the current record.

## Offline cases

| Case | Behaviour |
|---|---|
| Desktop offline from the Hub (connector down, network cut) | The desktop keeps working standalone against its own core. The Hub marks the machine offline (`last_seen` kept) and serves `workspace_cache` with `stale:true`, `editable:false` ("Offline · last synced 14:02"). Ops for that machine return 503 `machine_offline` and are never queued. On reconnect the connector sends a fresh snapshot, the Hub replaces its cache, and clients get workspace and terminal events. State is replaced; nothing is replayed. |
| Hub unreachable from a desktop | Local edits to allow-listed preferences go to `prefs-pending.json` as `{key, value, base_rev}`, one per key, the latest local value wins. They are pushed on reconnect. A rev mismatch becomes a listed conflict in `status.json`; Ecosystem > Synchronization asks "Changed elsewhere: use the server's or this computer's?". It never chooses silently. This is the only offline queue in M08. |
| Hub unreachable from a browser | The sync socket reconnects with `since`, backing off from 0.5 s up to 30 s. Terminal sockets show "reconnecting". Typing is not sent while disconnected (existing rule), and sockets re-attach with `resumed=1`. The web keeps nothing across reloads (no IndexedDB queue in M08). |

### Offline recovery

```
 time ──►
 connector  ══ link up ══X network cut ··························· dial ── auth ── hello ── snapshot ══►
 Hub        machine online │ machine offline, last_seen kept      │ snapshot replaces cache;
                           │ workspace from cache: stale, read-only│ events to clients
                           │ ops → 503 machine_offline (not queued)│ prefs.local {key, value, base_rev}
                           │ streams relayed to browsers: lost     │   rev mismatch → listed conflict
 desktop    works standalone; pref edits → prefs-pending.json      │
 browsers   see 'Offline · last synced hh:mm'; terminal shows lost │ re-attach resumed=1 + client_id;
                                                                   │ lease kept if within 30 s
```

## Never queued or replayed

Enforced at three layers:

1. Clients have no queue for them.
2. The Hub and the endpoint reject `issued_at` more than 15 s from Hub time.
3. `op_id` is deduplicated for 24 h in the Hub `op_log` and in the connector LRU.

| Never queued or replayed | Note |
|---|---|
| Terminal input and resize | input arriving before the stream is open, or on a stale epoch, is dropped |
| `terminal.start` | never auto-retried; an unknown outcome is resolved through the `rea.op` label |
| `terminal.end` | |
| Agent prompts and answers | bound to `turn`, `status_ms` and lease epoch; sent once |
| Approvals | |
| Git stage, unstage and commit | |
| File writes, uploads and trash | an upload cut off by a link drop is aborted and its partial file removed |
| Space, tab and pane removal | |
| Lease take | |

## Reconnect and gaps

| Event | Recovery |
|---|---|
| Hub restart | new epoch, so clients receive `resync` and a snapshot. Browsers re-attach with `resumed=1` and keep their lease within 30 s. Connectors re-authenticate and re-snapshot. Leases survive because they live in the cores. Devices, registry and prefs persist in SQLite. |
| Core restart or loss of the hc link | the connector reports `core.state down`, reconnects (backoff 0.5 to 30 s), then re-snapshots. Kept terminals report `lost`, then `restarted` with a new pid. The UI shows "Program lost (<reason>): a fresh shell is in its place; nothing was run again" (the `rea_lost.rs` wording) with the old and new pid. |
| Core-id reset (state wipe, machine-id change) | the machine is held as `identity_conflict` until the owner confirms the rebind; the old core's terminal refs are marked gone |
| Core `missed`, or a remote line re-established | the connector re-reads both documents and sends a new snapshot sequence |
| Client ring gap or overflow | `resync` |

## Deletions

- Workspace deletions are visible as new document versions; clients replace the whole document.
- Terminals get `delete` events.
- Machines get `delete` events plus a 30-day tombstone, so a reconnecting device cannot silently
  resurrect a forgotten machine. It returns as "Pending review".

## Device-local state

Never synced unless a topic is opted in: zoom, core path, `font_size`, sound file paths,
`option_as_alt`, scroll speed, telemetry, `clipboard_write`, `view.json` (active space, focus,
settled tabs, recent), `window.json`, layouts and `keys.json`. Theme, fonts and terminal look are
per-device opt-ins (`policy.sync.theme`, `.fonts`, `.terminal`).

## Repair and reset

- "Repair synchronization" is non-destructive and a dry run by default: it re-fetches snapshots
  and documents and rebuilds caches (`POST /api/v2/sync/repair`; on the desktop
  `herdr-rea-connector repair`).
- No endpoint ever resets a core document.
- A destructive reset (dropping the Hub cache for one machine) first requires `GET /api/v2/export`
  and an explicit confirmation.

## Migration of existing inventories

A newly paired or imported machine stays `pending_review` until the owner confirms the preview;
until then its spaces do not appear in Home or Spaces, and nothing in the core changes. See
[MACHINE-REGISTRY.md](MACHINE-REGISTRY.md#migration-review).

## Planned measurements

| Measurement | Slice |
|---|---|
| Desktop rename reaches the web in under 1 s at p95 over 50 runs | S8 |
| Web remove with `detach` while the terminal is live: not re-created by the desktop within 10 s; the terminal still runs as Unplaced | S8 |
| Desktop and web edit the same space 100 times concurrently: nothing lost silently; conflict rate recorded | S8 |
| A document with an unknown node is read-only on the web | S8 |
| Offline desktop pref edit against a server change becomes a listed conflict | S12 |
| Proxy pause during typing: marker count equals keystrokes delivered before the cut, zero duplicates | S10 |

## As implemented (S8)

Additive notes; S19 folds them into the sections above.

- **Removals.** Before the write only labels change (herdr.space/herdr.tab cleared, the desktop's
  Park labels); `keep=false` and `terminal.kill` run only after a successful `doc.set`; labels are
  put back whenever the batch ends without writing (`rea_protocol::edits::edit_with_retries`).
- **Side effects close with Detach.** A tab closed because its last pane closed, and a space closed
  because its last tab went (by `pane.close`, `tab.remove` or `tab.move`), close with `detach`
  whatever the edit asked for: `'end'` reaches only the confirmed pane's or tab's terminals (and,
  for an explicit `tab.remove`/`space.remove`, terminals labelled for that tab or space).
- **`tab.move` is interactive** (op_id and a fresh `issued_at`): moving a space's last tab closes
  that space.
- **Placed means "in a tree pane"**, as the desktop counts it (`Node::terminals`): a terminal shown
  only in a floating block, or only inside fields this build does not know, is unplaced. Such
  terminals still leave the document with their tab or space, so removals park or end them.
- **Tab roots.** A tab's root must be a `row` carrying the tab's id (otherwise the workspace is
  read-only on the web); no node may reuse a tab's id. A tab without a root, or with the desktop's
  empty root `{"id":"","type":"row","children":[]}`, is an editable empty tab.
- **Read-only reasons** on `GET /api/v2/machines/{id}/workspace`: the validation code
  (`unknown_node_type`, `bad_shape`, ...), `capability_disabled` when the desktop's policy turns
  `layout_edit` (or remote access) off, `machine_offline` for the Hub's cached copy. The sync
  bus's workspace summary carries the same `editable`.
- **Measured (S8, real release desktop + real connector + sandbox Hub, `scripts/m08/s8-workspace-e2e.mjs`,
  `docs/evidence/m08/s8/e2e-gui.json`).** A desktop rename reaches the web (sync event, then
  `GET workspace`) in 130 ms at p50 and 139 ms at p95 over 50 runs. Web rename, new space, new tab
  and split appear in the desktop's `herdr-app ls` within 0.4-0.6 s. A web `detach` removal of a
  space with three live terminals: gone from the desktop in 0.44 s, never re-created within 10 s,
  the terminals still run with the same pid, unplaced, `keep` off. 100 rounds of a desktop tab
  rename and a web space rename of the same space sent within ±200 ms of each other: 55 both
  applied, 45 desktop conflicts shown ("Layout changed elsewhere", the desktop's rename dropped),
  0 web conflicts, 0 silent losses: a 45 % conflict rate when edits are deliberately concurrent.
  The conflicts happen when the web write lands first, inside the desktop's 400-500 ms read and
  write cycle.
- **Review fixes (S8 review, 2026-11-27).** Terminals found only in tab or space fields this build
  does not know leave with their tab or space but are always parked, never ended, even with
  `'end'` (no client showed them). An empty root's floating blocks are validated like any node's.
  A connector op that runs past its deadline answers `outcome_unknown` (new connector error code),
  which the Hub treats like no reply: `202 {status:'unknown', op_id}` for a start (after one
  `terminal.find`), an edit or a lease op, never a stored `500`. A started terminal is labelled
  only where the fresh document holds it (Hub-owned and connector paths; the connector does it
  under its layout lock). The workspace ETag is `"<core_id>:<version>"` for a live, editable
  document and `"<core_id>:<version>:<source>:<read_only_reason>"` otherwise, so turning layout
  edits off (same version) or a fall-back to the cache never answers 304 to a client holding the
  editable copy; the web also re-reads when the summary's `editable`/`stale` change. The Hub serves
  its cached copy only when the desktop or its core cannot be reached (never for a refusal such as
  `capability_disabled`), and deletes it when the desktop turns `view` (or remote access) off.
