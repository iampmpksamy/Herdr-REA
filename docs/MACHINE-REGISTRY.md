# Machine registry (M08)

**Status: the rows of the Hub container core and of the Hub core's SSH machines, their states,
`GET /api/v2/machines[/{id}]` and `PATCH /api/v2/machines/{id}` are implemented (M08 slice S5,
2026-11-26: `gateway/src/machines.rs`, `corewatch.rs`; see "As implemented" below). Connector
machines are created by pairing (S4) and kept current by the link (S7); sightings, import, merge,
forget, rebind and review are S13.** Decision: ADR-19 in
[ARCHITECTURE-DECISIONS.md](ARCHITECTURE-DECISIONS.md). Routes: [HUB-ARCHITECTURE.md](HUB-ARCHITECTURE.md#machines).
Tables: [HUB-ARCHITECTURE.md](HUB-ARCHITECTURE.md#database-v2).

Today every core keeps its own machine list (`state/machines.json`) keyed by local aliases, and
nothing reconciles them. The Hub keeps one registry of every machine the owner uses. A machine is
identified by a Hub id bound to the herdr-core `core_id`, never by hostname or IP.

## Identity

| Name | Format | Notes |
|---|---|---|
| `machine_id` | `mc_` + 26 Crockford base32 | assigned by the Hub; stable across core-id resets after a rebind |
| `core_id` | `^[0-9a-f]{32}$` (herdr-core `CoreInfo.id`) | resets on a core state wipe or an OS machine-id change |
| Terminal ref | `<core_id>/<address>` | globally unique; `address` matches `^t[1-9][0-9bcdfghjkmnpqrstvwxyz]{0,6}$` and is never reused within one core |
| Hub-SSH terminal | `<hub_alias>/<address>` on the Hub core, mapped to the remote `core_id` through `machine.list` id | deeper paths are refused |
| Space ref | `<machine_id>:<space_id>` | used by `favorites` |

- Each machine has one current `core_id` (`machines.core_id`, unique among live rows) and a
  history in `machine_cores` (`first_seen`, `last_seen`, `retired`).
- A desktop's own machine is the one whose `core_id` equals `hello.core.id` of its local core.
- Machines are never matched or merged on hostname or IP. Those are "possible duplicate" hints
  only.

## Record

`Machine` as returned by `GET /api/v2/machines`:

| Field | Values |
|---|---|
| `machine_id` | `mc_…` |
| `display_name` | owner-editable, `base_rev` CAS |
| `role` | `hub-container`, `desktop`, `server`, `nas-host`, `ssh-server` |
| `route` | `hub-core`, `hub-ssh`, `connector`, `none` |
| `core_id`, `core_name`, `core_version` | from the core |
| `os`, `arch`, `hostname` | reported metadata |
| `owner_device` | `dv_…` for connector machines |
| `state` | see below |
| `state_since`, `why`, `last_seen` | |
| `capabilities` | the connector's last reported policy (display only) |
| `roots` | `[{id, label}]` |
| `reviewed` | migration preview confirmed |
| `lease_enforced` | false when the desktop does not enforce `rea.control` (older than 0.8) |
| `app_version` | desktop app version |
| `rev` | record revision |

## Roles and routes

| Role | Typical route | Created by |
|---|---|---|
| `hub-container` | `hub-core` | the Hub, for its own container core |
| `desktop` | `connector` | approving a pairing request |
| `server` | `connector` or `hub-ssh` | pairing a headless connector, or owner add/import |
| `nas-host` | `hub-ssh` or `connector` | owner add/import; role set by the owner |
| `ssh-server` | `hub-ssh` | `POST /api/v2/machines` or import commit, with host-key confirmation |

| Route | Execution |
|---|---|
| `hub-core` | the Hub's own core through `hc connect` |
| `hub-ssh` | the Hub core with `on: <hub_alias>` (one hop, the M06/M07 path) |
| `connector` | ops on the device's `rea-connector.v1` link |
| `none` | no execution; metadata only ("No route from the Hub") |

Machines are created only from an approved device's own core, from an owner-added Hub-SSH
machine, or from an owner-confirmed import.

## States

| State | Meaning |
|---|---|
| `online` | live route: connector link authenticated, or the Hub core / `hub-ssh` line connected |
| `offline` | no live link; `last_seen` kept; workspace served from cache, read-only |
| `connecting` | link or SSH line being established |
| `needs_login` | `hub-ssh` line needs a login (core `MachineView.state`) |
| `unreachable` | `hub-ssh` line unreachable, for example a changed host key |
| `identity_conflict` | the device reported a new `core_id`; held until the owner rebinds |
| `revoked` | the owning device was revoked |
| `no_route` | known machine with no way to execute ops |
| `pending_review` | new or re-appearing machine; spaces hidden until the owner accepts the preview |

The core emits no machine-state events. The Hub polls `machine.list` on its own core every 5 s
and pushes changes as `machines` events on `rea-sync.v1`.

## Core-id changes and hijack attempts

```
 connector hello.core.id = X
        │
        ├─ X == machine.core_id ─────────────────────────────► hello.ack, normal operation
        │
        ├─ X bound to another device's machine ──────────────► close 4409 {reason:'identity_conflict'}
        │                                                       audit row; registry unchanged
        │
        └─ X unknown, same device ──► {t:'hold', reason:'core_identity_changed'}
                                       machine state identity_conflict, identity_note 'core_id_changed:X'
                                       link up for status only; no ops sent
                                                │
                       owner: POST /api/v2/machines/{id}/rebind {core_id:X}  (step-up, audited machine_rebound)
                                                │
                                       old core_id retired in machine_cores; old terminal refs reported gone
                                       {t:'resume'}; snapshot; normal operation
```

During pairing approval, a `core_id` already bound to another live device's machine makes the
request `denied` with reason `identity_conflict`. Two app homes on one OS user and one core
session become two devices on one `core_id`; the second is refused by design, and the UI must
explain why.

The Hub container's `/etc/machine-id` comes from the image and is not verified. An image upgrade
could reset the Hub core's id; the S18 migration drill checks this.

## As implemented (S5)

- At every (re)subscription to its core the Hub creates or updates the `hub-container` row
  (`route hub-core`, `reviewed=1`, state `online`; `offline` while the core is lost). If the
  container's core id changes (an image upgrade can reset it), the same row follows the new id
  and the old one is retired in `machine_cores`. A Hub core id already held by another route's
  machine gets no row (logged).
- Every 5 s the Hub reads its core's `machine.list`. Each line with an alias and a core id
  (`MachineView.id`; a machine that never connected has none yet and is skipped) becomes or
  updates a `hub-ssh` row (`role ssh-server`, `display_name` = alias, `reviewed=1`: only the owner
  can add machines to the Hub core) keyed by that core id through `machine_cores`:
  - the line state maps to `online` (connected), `connecting`, `needs_login`, `unreachable`;
  - an alias renamed on the Hub core keeps its row (same core id);
  - an alias answering with another core id is never re-bound: the row becomes
    `identity_conflict` with `identity_note = 'core_id_changed:<id>'` (audited
    `machine_identity_conflict`) until a rebind (S13);
  - a core id of a forgotten row comes back as a new row in `pending_review`;
  - a core id held by a machine of another route (a paired desktop, the Hub core) is left alone;
  - a row whose alias the Hub core no longer lists becomes `no_route` ("not on the Hub core").
  Changes are published as `machines` events; held states (`identity_conflict`,
  `pending_review`, `revoked`) are not overwritten by line states.
- Held rows are never bound or routed (S5 review, TM-08): the watcher binds a line's core to its
  row only when the row has that core id and is not held, so a new core answering on a known
  alias (or a returning forgotten core) never reaches the sync state, the workspace cache or
  `rea.control`; the core the alias led to before goes offline and its terminals leave the sync
  state. The Hub-owned routes (`hub-core`, `hub-ssh`) answer `409 identity_conflict` for a row in
  `identity_conflict` and `409 pending_review` for one in `pending_review`, `revoked` or not
  reviewed.
- An alias that leaves `machine.list` takes its terminals and inbox items out of the sync state
  (they come back, read again with `terminal.list`, when the line is online again).
- `PATCH /api/v2/machines/{id} {display_name?, role?, base_rev}` (owner, CSRF, no step-up): CAS on
  `rev` (`409 rev_mismatch` with `current`); a name is 1-64 printable characters; only the Hub's own
  core is the `hub-container`, and it stays one (`422`). Audited `machine_updated`.
- `lease_enforced`: `hub-core` true, `hub-ssh` false, `connector` from desktop 0.8.0.

## Sightings and import

A sighting is a machine that some core lists in `machine.list` but that is not (yet) a registry
row. Sources:

- connector snapshots: `{t:'sightings', snap, machines:[{alias, core_id, host, target, version, state, since_ms, why}]}`
  (metadata only) and the `registry.sightings` op;
- the Hub core's own `machine.list` poll.

Rows: `machine_sightings (seen_by, alias)` unique, with `status` `new`, `linked`, `ignored` or
`imported`.

`GET /api/v2/machines/import/preview` returns
`{candidates:[{sighting_id, alias, core_id, host, target, seen_by, classification, match_machine_id?}]}`:

| Classification | Rule |
|---|---|
| `certain` | the sighting's `core_id` equals a registry machine's `core_id` |
| `possible` | same hostname or host as a registry machine, different or unknown `core_id`; never merged automatically |
| `new` | no match |

`POST /api/v2/machines/import/commit {items:[{sighting_id, action, name?, host_key_fpr_confirmed?}]}`
(step-up):

| Action | Effect |
|---|---|
| `link` | mark the sighting as the same machine as `match_machine_id` |
| `add_to_hub` | `machine.add` on the Hub core and a `hub-ssh` row; needs the `ssh-keyscan` fingerprint confirmed |
| `ignore` | hide the sighting |

The Hub never relays into a desktop's own SSH machines (ADR-19). To use such a server from the
web, the owner adds it to the Hub's own core.

## Duplicates, merge, forget

- Merge: `GET /api/v2/machines/{id}/merge-preview?into=` first, then
  `POST /api/v2/machines/{id}/merge {into, base_rev}` (step-up, audited `machine_merged`).
- Forget: `DELETE /api/v2/machines/{id}?confirm=forget` (step-up). The row gets a tombstone
  (`deleted`, kept 30 days). For `hub-ssh` the Hub also runs `machine.rm`. Nothing on a desktop
  changes. A late write to a forgotten machine returns 410 gone. A device that reconnects cannot
  silently resurrect it: the machine returns as `pending_review`.
- Rename and role change: `PATCH /api/v2/machines/{id} {display_name?, role?, base_rev}`; a rev
  mismatch returns 409 with the current record.

## Migration review

Brief Phase L. A newly paired or newly imported machine stays `pending_review` until the owner
confirms the preview. Until then its spaces do not appear in Home or Spaces. Nothing in the core
is changed by the review.

`GET /api/v2/machines/{id}/review-preview`:

| Field | Content |
|---|---|
| `spaces` | `[{space_id, name, tabs, terminals}]` |
| `terminals_live` | count |
| `duplicates` | `[{machine_id, reason:'same_core_id'\|'same_hostname'}]` |
| `conflicting_space_names` | names that already exist on other machines |
| `prefs_differences` | allow-listed preferences that differ from the Hub |

`POST /api/v2/machines/{id}/review {accept:true}` sets `reviewed = 1` (audited `machine_reviewed`).

### As implemented (S7): connector machines on their link

- A connector machine goes `online` while its device's link is up (`offline` when it ends; a
  revoked device's machine stays `revoked`). `GET /api/v2/devices` shows `online` for the device.
- Until the owner accepts it (`POST /api/v2/machines/{id}/review {accept:true}`, audited
  `machine_reviewed`; a pending-review row becomes `offline`), a newly paired machine is not routed
  (`409 pending_review` on every route) and nothing of its core enters the sync state: no
  workspace, terminal or lease of it is shown. The review binds a live link at once and asks the
  connector for a fresh snapshot. The preview (`GET /review-preview`) is still S13's.
- `hello` with the machine's bound core id: `hello.ack`. With a core id another machine holds
  (another device's, the Hub container's, a Hub-SSH line's, current or retired in
  `machine_cores`): close 4409 `identity_conflict`, audited `identity_conflict`, nothing changes.
  With a core id new to the Hub (a wiped or reinstalled core): `{t:'hold', reason:'core_identity_changed'}`,
  the row becomes `identity_conflict` with `identity_note = 'core_id_changed:<id>'` (audited
  `machine_identity_conflict`), and the link stays up for status only. The same happens when the
  core behind a live link answers with a new id mid-session (`snapshot.begin` names it): the link
  closes 1012 and the reconnect is held. The machine's own core coming back ends the hold.
- `POST /api/v2/machines/{id}/rebind {core_id}` (step-up) accepts only the core id the row waits
  for (`409 not_held` otherwise, `409 identity_conflict` if another machine holds it): the old core
  id is retired in `machine_cores`, the new one bound, the row leaves `identity_conflict` (audited
  `machine_rebound`), the retired core leaves the sync state, and the held link resumes
  (`{t:'resume'}`, then a snapshot).
- Tested end to end in `gateway/tests/m08-connector.mjs` (a device B claiming device A's core id
  gets 4409 and A keeps its route; device B's core wiped, held, rebound) and in
  `machines.rs` `a_held_connector_machine_is_rebound_only_to_the_core_it_waits_for`.
- S7 review fixes (2026-11-26): a `revoked` row is never held (a hello with a new core id after
  the revoke changes nothing), and a `pending_review` row that hears a new core id keeps its state
  and only records the note; `POST /rebind` answers `409 revoked` when the row is revoked or its
  owning device is; such a machine is never bound into the sync state or routed, whatever its
  row's state (`machines::is_revoked`). Tests: `machines.rs`
  `revoked_machines_are_never_held_or_rebound`, `link.rs`
  `revoked_machines_are_not_bound_and_a_held_replacement_unbinds_the_old_core`, and
  `m08-connector.mjs` (a socket authenticated before the revoke says hello with a new core id
  after it: 4403, the machine stays `revoked`, the rebind is refused).

## Registry copy on desktops

The Hub sends `{t:'registry', machines:[{machine_id, display_name, role, state, os, last_seen}], devices:[{device_id, name, os, online, last_seen}]}`
to each connector, which writes it to `connector/registry.json`. The desktop's Ecosystem pages
show it read-only, with "Open in browser" deep links (`/t/<core_id>/<address>`). The desktop
shows no remote terminals natively in M08 (ADR-20).

## Tests (planned)

| Test | Slice |
|---|---|
| Same server seen through a desktop and through the Hub is `certain` by `core_id` | S13 |
| Same hostname with a different core is `possible` and never merged automatically | S13 |
| A changed host key is refused; the machine goes `unreachable`, nothing reconnects silently | S13 |
| A forgotten machine returns as `pending_review` | S13 |
| A device B reporting A's `core_id` gets 4409; A keeps its route (done in S7 with the real connector of B run against A's core, no test-only build) | S7 |
| A wiped sandbox core gives `identity_conflict` until `POST /rebind` (done in S7) | S7 |
