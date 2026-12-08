# Session continuity and controller leases (M08)

**Status: the Hub's arbitration of Hub-owned cores is implemented (M08 slice S5, 2026-11-26:
`gateway/src/leases.rs`, `attach_v2.rs`, `ws.rs`; see "As implemented on the Hub" below). The
connector's arbitration of desktop cores is implemented too (S10, 2026-11-27; see "As implemented
on the connector" below); the desktop's part is S9.** Decision: ADR-16 in
[ARCHITECTURE-DECISIONS.md](ARCHITECTURE-DECISIONS.md). Messages:
[SYNC-PROTOCOL.md](SYNC-PROTOCOL.md). Core behaviours marked "spike" must be confirmed by the S1
core-fact spike before they are relied on ([MILESTONE-08-PLAN.md](MILESTONE-08-PLAN.md)).

Continuity means: a terminal started on one device keeps running in its owning core, and any
authorized device can see it and, holding the lease, type into it. No process is moved, restarted
or replayed.

## Terminal identity

A claim that "the same terminal" is shown on two devices is proven with:

| Fact | Source |
|---|---|
| `core_id` | `hello` of the owning core |
| canonical address `tN` | the attach or run result, never the requested name |
| `pid`, `created_ms` | `terminal.get` |
| `foreground.pid` | `terminal.get` |
| no `lost` / `restarted` event in between | event stream |
| an output marker that keeps counting | e.g. `while :; do date +%s%N; sleep 1; done` |

`proc_started_at` is not used: it is not in the 0.1.22 public schema. Anything read from `/proc`
must be labelled as read by the connector.

## Attaching from a browser

```
 Browser (client_id cl_B)                 Hub                          Connector (desktop D)          core (session herdr-rea)
   WSS /api/v2/attach/{core_id}/t7?cols&rows&mode=auto&fit=keep&resumed=0&client_id=cl_B
   ───────────────────────────────────────►│ cookie, exact Origin;       │                              │
                                           │ route by core_id            │                              │
                                           │ req stream.open {stream_id, address:'t7', cols, rows,       │
                                           │   want, fit, history, resumed}                              │
                                           │────────────────────────────►│ read rea.control; auto rule  │
                                           │                             │ terminal.attach {terminal:'t7',
                                           │                             │   cols, rows, observe, resumed,
                                           │                             │   history, resize_notifications:true}
                                           │                             │─────────────────────────────►│
                                           │◄── res {mode, epoch, holder, enforced, terminal{…}} ───────│
   ◄── {type:'hello', terminal, mode, lease, fit}                        │◄══ output ═══════════════════│
   ◄══ binary output ══════════════════════│◄══ DATA [stream_id][0][bytes], within Hub credit ══════════│
   ══ binary input (control mode only) ═══►│══ DATA (current epoch only) ════════►│══ input ═════════════►│
```

For the Hub's own core and `hub-ssh` machines the Hub plays the connector's part
(`LocalEndpoint`). Credit flows end to end: the Hub credits the connector only after the browser
socket accepted the bytes; the connector credits the core after its WebSocket write completes.

## Starting a terminal from the web

```
 POST /api/v2/machines/{id}/terminals {op_id, issued_at, client_id, kind, agent_id?, task?, cwd?, name?, cols, rows, place}
   1. terminal.run without herdr.space or herdr.tab;
      labels {rea.client:'hub', rea.op:op_id, rea.by:client_id, herdr.seen:'0'}
   2. CAS placement edit in doc:herdr-app (new_space | new_tab | split | none), up to 3 tries
   3. terminal.label {herdr.space, herdr.tab}
      If step 2 fails, the labels are still set and desktop adoption places the terminal.
   Reply lost?  →  202 {status:'unknown', op_id}; the Hub asks terminal.find {op_id}
                   (terminal.list with labels rea.op = op_id). Never auto-retried.
```

Running before labelling avoids the race in which the desktop adopts the labelled terminal while
the endpoint is still placing it (a CAS conflict and a "Layout changed elsewhere" toast).

## Controller leases

### Authority

Each core that owns terminals keeps one CAS document, `rea.control`
([SYNC-PROTOCOL.md](SYNC-PROTOCOL.md#documents-on-each-core)).

- No document, a null value, or no entry for `tN` means implicit local control:
  - on a desktop core, the native desktop windows type and size the terminal as in 0.6.0;
  - on the Hub container core and Hub-SSH machines (no desktop), the terminal is free.
- An entry means exactly that remote client (`client_id` plus Hub session) controls the
  terminal. Every other REA viewer must attach with `observe: true`.
- One lease rule applies to every client: desktop, web and future mobile.

### Who writes

All writes are CAS: `doc.get`, modify, `doc.set{version}`; on `conflict`, re-read and decide
again, at most 5 times.

| Writer | Scope |
|---|---|
| connector | its local core |
| Hub (`gateway/src/leases.rs`) | its own container core, and Hub-SSH machines (`on: <hub_alias>`) |
| native desktop | only "Take control": removes the entry |

- Grant epoch = `max(doc.epoch + 1, now_ms)`; `doc.epoch` is then set to it. Epochs only increase,
  across restarts and deletions.
- No periodic renewal writes, ever. Writes happen only on grant, release, expiry, a desktop take,
  and graceful shutdown.

### Lease operations

| Operation | Rule |
|---|---|
| Attach, `mode=auto` | grant without an explicit take only if there is no entry AND (the core is the Hub container or a Hub-SSH machine, OR the terminal is in no pane of that core's `herdr-app`, OR its `rea.by` label equals the client's `client_id`). Otherwise attach as observer with the banner "Controlled on <machine> desktop · Take control" (or the holder's label). |
| Take | an explicit tap, or attach with `mode=take`. Needs capability `control` on that machine and an open or opening stream from that client. The arbiter writes `{holder, epoch:new}` and grants. A previous remote holder is demoted in place. A local desktop is demoted when it sees the doc event. Audited `lease_taken` (old and new labels). |
| Release | the holder only (`{type:'release'}` or the lease route). The entry is removed. |
| Desktop take | the banner's "Take control", or the command `terminal.take_control {terminal?}` (also from mods through `run()`). `control_lease::take` removes the entry with CAS, then the desktop re-attaches without `observe`. The connector sees the doc event and demotes the remote stream in place. Works with the Hub offline. |
| Expiry | the arbiter removes a remote entry 30 s after the holder has no open control stream on that terminal (browser closed, network lost, Hub link dropped). The same `client_id` re-attaching with `resumed=1` and the current epoch inside those 30 s keeps the lease with no write (page reload, network blip, Hub restart). On arbiter start (connector or Hub), every remote entry starts this 30 s grace period. |
| Shutdown | a graceful connector stop (remote access off, SIGTERM, logoff, revoke, disable) removes all its remote entries in one CAS write. |
| Gating | a desktop that is not paired with remote access on never reads or writes `rea.control` and attaches exactly like 0.6.0. Remote input needs a live, enabled connector, so ignoring entries there is safe. |

### Takeover

```
 Desktop window (implicit local control)    connector                      Browser B (cl_B)
        │                                        │◄── lease.take {t7} (via the Hub; op_id, issued_at)
        │                                        │ doc.get rea.control (v9)
        │                                        │ add t7 {holder cl_B, epoch E}; doc.set {version:9}
        │◄─── doc event: rea.control ────────────│
        │ next drain tick (≤ 500 ms): re-read;   │ stream.mode {mode:'control', reason:'granted'}
        │ re-attach observe:true; input gate on; │──► Hub ──► {type:'control', mode:'control'} ──► B
        │ banner "Watching · controlled by <label> · Take control"
        │
        │ user clicks "Take control":
        │ doc.get → remove t7 → doc.set {version} │
        │ re-attach without observe               │
        │───── doc event: rea.control ───────────►│ re-attach B's stream with observe:true,
        │                                         │ resumed:true, history:0 (same stream_id)
        │                                         │ stream.mode {mode:'observe', reason:'local_take'}
        │                                         │──► Hub ──► {type:'control', mode:'observe'} ──► B
```

### Enforcement (layered)

1. **Core.** Every non-holder REA viewer attaches with `observe: true`. herdr-core drops that
   viewer's DATA and AUTOMATIC_INPUT and never applies its size or focus (schema: "Watch only:
   never type or resize"; spike).
2. **Endpoint.** The connector, or the Hub for its own cores, forwards DATA, resize and
   `agent.answer` only on control streams whose `(client_id, epoch)` equals the current entry, or
   on a free-and-granted stream for Hub-core terminals. Anything else is dropped, counted and
   audited as `input_refused`. `terminal.send`, `terminal.keys` and `terminal.interrupt` are never
   reachable from a remote client. Leases are keyed by the canonical `(core_id, tN)`, which closes
   the M07 bypass where `/attach/t3` and `/attach/<name>` counted as different terminals.
3. **Hub.** A defence-in-depth pre-check before forwarding, plus the UI (holder label, Take
   control, Release, "Control is free").
4. **Desktop**, when paired with remote access on (`src/control_lease.rs`, `src/terminal.rs`): a
   view whose terminal has an entry attaches `observe: true`; keystrokes, IME commits, paste, drop
   and command-driven input are blocked; RESIZE and FOCUS frames are not sent; the pane shows
   "Watching · controlled by <label> · Take control"; `herdr-app ls` reports
   `"control": "mine" | "theirs" | "free"` per pane for tests.

### In-place demotion and promotion (v2)

- The endpoint detaches the stream's core channel and attaches again on the same `stream_id`
  with `observe: true` (or false), `resumed: true`, `history: 0`, `resize_notifications: true`.
- It sends `{t:'stream.mode'}`; the Hub sends `{type:'control', mode, lease, reason}` to the
  browser.
- The socket is never closed. Input typed during the switch is dropped, never buffered.
- `rea-terminal.v1` clients are still demoted by close code 4001.

### PTY size

- Only the holder, or the implicit local desktop, is non-observe, so only it sizes the PTY.
- Phones and tablets take control with `fit=keep` by default: they attach with the PTY's current
  cols and rows, so nothing reflows.
- "Fit to this screen" switches to `fit=reflow` and warns "This resizes the terminal for every
  viewer".
- Observers request `resize_notifications` and render at the real PTY size, scaled to fit (web).
  The desktop as observer keeps its own view size, and the core never applies it.

### Settle window

- Remote take to local desktop demotion: up to one desktop event-drain tick (500 ms) plus
  `doc.get` plus re-attach. During this window a not-yet-demoted desktop keystroke can still land.
- Desktop take to remote demotion: the connector's own event latency, a few ms.
- S10 measures p95 over 50 takeovers. Target: 1 s or less. The measured value is recorded as the
  verified shared-input bound. If p95 exceeds 1 s, the follow-up is an immediate wake on control
  doc events.

### What observers may do

| Allowed | Not allowed |
|---|---|
| watch output, scroll, select and copy locally, search | type, paste |
| see the holder and the watchers | resize |
| tap Take control | answer prompts |
| open read-only Files and Git views | send signals |

Ending a terminal is a separate, explicitly confirmed action gated by capability `end`, not by the
lease. On phones it needs step-up.

### Stale leases

Leases are always takeable, epochs only increase, remote entries expire after 30 s, and a desktop
take always works (CAS). No lease can deadlock. An entry left by a crashed connector is cleared
30 s after the connector restarts; an unpaired or disabled desktop ignores it; a desktop can take
it back with one click.

### Trust boundary

These can bypass the lease and are stated in the UI ("Local programs on <machine> can still
type") and in the M08 security report:

- processes running as the same OS user on the owning machine: the `hc` CLI, mods using
  `herdr.exec` or `herdr.hc`, agents running `hc send`;
- desktops older than 0.8 (connector `hello.desktop_lease_support=false`);
- official Herdr on the same core session;
- desktops that reach a Hub-SSH machine through their own `machine.add` (cooperative only).

On such machines `lease.enforced=false` and the terminal header shows "Shared input: this
machine's desktop does not enforce control".

### Lease banner texts (web)

- "Watching · <label> is in control · Take control"
- "Control is free · Take control"
- "You're in control · Release"
- "Shared input: this machine's desktop does not enforce control"
- the mobile resize warning
- "Local programs on <machine> can still type"

### As implemented on the Hub (S5)

The `LeaseBook` (`gateway/src/leases.rs`) arbitrates `rea.control` of the Hub container core and
of the Hub-SSH machines (`doc.get`/`doc.set` with `on: <alias>`), for `rea-terminal.v1` and `v2`
alike.

- Keyed by the canonical `(core_id, tN)` from `terminal.get`: `/api/v1/attach/<name>` and
  `/api/v1/attach/tN` are one terminal (the M07 bypass is closed; `gateway/tests/m08-sync.mjs`).
- Reads use `ControlDoc::parse_repairing`; a repaired document is written back with the next CAS
  write (or by a refresh); every write prunes entries of terminals that are not live (once the
  core's terminals were read). CAS: up to 5 attempts, the transition re-decided on the fresh
  value each time; this book's own writes are serialized per core.
- The book keeps the current document (what input and resize are gated on, at once) and a
  published copy that streams watch for demotion. A grant or take is marked pending for its
  address before it is written and is published, for that address and epoch only, after the new
  holder's core channel is attached; other addresses of the core are published as usual, and the
  1 s ticker publishes a grant no stream announced within 2 s. So a take by a client with a stream
  never leaves the PTY without a controller (spike obs-1). A REST take by a client with no stream
  is published after 2 s and the PTY may then reflow to the headless size (S5 review). A stale
  controller keeps its core channel until the take is published, but its input and resizes are
  refused meanwhile.
- A `rea.control` doc event re-reads the document at most once at a time per core (one more read
  when events arrived meanwhile): a flood of doc events never queues reads or delays grants
  (TM-21). Pruning keeps an entry granted in the last 10 s even when the watcher has not listed
  its terminal yet.
- An observing stream never needs the document: if it cannot be read, the stream observes with the
  holder unknown. On a Hub-SSH machine whose core cannot serve `doc.*`, leases fall back to a copy
  kept by the Hub only (they are `enforced:false` there anyway).
- Expiry: a 1 s ticker removes entries whose holder (client and Hub session) has had no control
  stream for 30 s; entries found at Hub start get the same 30 s. A `rea-terminal.v1` connection
  has no client id to come back with: its entry is released when its socket closes; a graceful
  stop waits up to 3 s for that, and an entry a crashed Hub left (its client id ends in `v1v1v1`)
  is removed on the next process's first read (TM-22).
- Transitions follow the crate after the S5 review fixes: `take` always writes a new epoch (also
  for the same client: its older stream is demoted); `auto` keeps an entry with no write only on
  `resumed=1` with the current `epoch` (and the same Hub session), else observes; release needs
  the client, the Hub session and the epoch (`release_by`); the starter clause of the auto rule
  holds for 60 s after the terminal was created, so a later reload of the starter does not undo a
  desktop take (`STARTER_AUTO_MS`); epochs stay at or below 2^53-1.
- Hub container terminals report `lease.enforced=true`; Hub-SSH terminals `false` (desktops may
  reach those machines through their own `machine.add`; cooperative only).
- Audit: `lease_taken`, `lease_released`, `lease_expired` (ids and epochs only), `input_refused`
  (a count, at most once a minute); taken, released and refused carry the client's address.
- Tested: unit tests (grant, observe, take, 50 concurrent take races in the book, CAS conflicts
  with another writer, release by another session refused, expiry and start grace, v1 release on
  close and v1 orphans of an earlier process, repair of a malformed document, per-address
  announcement ordering, coalesced re-reads, observers without the document, Hub-SSH fallback,
  pruning grace) and the e2e above: 50 rounds in which both clients observe and then take at once
  (both takes write; exactly one holder each round, epochs strictly increasing, the core's
  `rea.control` naming that holder); a stale controller whose input and resize are dropped by the
  Hub before its demotion is announced; v1 control across a graceful restart and a SIGKILL;
  in-place demotion and promotion. (Before the S5 review the race had the holder's take return
  early, so only one take per round wrote.)

### As implemented on the connector (S10)

The connector arbitrates `rea.control` of its desktop's core (`connector/src/leases.rs`, the
`Arbiter`, one per daemon; `connector/src/streams.rs` for the streams; tests
`connector/tests/control.rs`, e2e `scripts/m08/s10-control-e2e.mjs`).

- **Writes** go through the crate's transitions with CAS (5 tries), serialized in the arbiter:
  a grant (`stream.open want:'control'` and the auto rule with `CoreKind::Desktop`: only a
  terminal in no tree pane of `herdr-app`, or started by this client less than 60 s ago), a take
  (`lease.take`, always a new epoch), a release (`lease.release`, client + Hub session + epoch), an
  expiry, `control` turned off (all entries removed, `lease_cleared control_off`) and a graceful
  stop (`clear_leases`). A grant whose attach fails is removed at once. Audit: `lease_taken`
  (`auto`, or `from <previous holder or "this desktop">`), `lease_released`, `lease_expired`,
  `lease_kept`, `lease_cleared`.
- **Opening with an epoch**: a `stream.open` whose `epoch` is the current entry of the same client
  and Hub session is control with no write (the Hub's `mode=take`: `lease.take`, then the open;
  and resumes with `resumed=1`).
- **The view**: the arbiter publishes what it knows of the document (a watch channel); a
  `rea.control` doc event re-reads it at once (one read at a time, one more if events came
  meanwhile), never going back to an older document version except after a core reconnect. Every
  session's streams reconcile with it at once and gate input and resize on it: DATA and
  `stream.resize` reach the core only on a control stream whose (client, session, epoch) is the
  current entry and that is not switching; anything else is dropped and counted (`input_refused`).
- **In place**: a stream that lost its entry turns observe at once (`stream.mode` with reason
  `taken`, `released`, `expired` or `local_take`, the desktop's removal); the newest observe stream
  of a client that now holds the entry is attached without observe first and then told
  `control granted`. The socket is never closed.
- **Spike obs-1**: a channel that lost control is re-attached with observe only once someone else
  sizes the PTY: at once when the new holder's control channel is attached here, after 2 s for a
  remote holder with no stream yet, after 1.5 s when control went back to the desktop (its drain
  tick is 500 ms). When the holder's socket closes while it still holds the lease (a reload, a
  network blip, the Hub link dropping), its core channel is kept by the arbiter (output read and
  credited, nothing written) until the holder's new channel attaches, the lease moves on, or it
  expires: a page reload never reflows the program to the headless size and back.
- **Expiry** runs in the arbiter's own 250 ms ticker (checked every second) for the daemon's life,
  so a lease expires 30 s after its last control stream closed even while the Hub link is down;
  entries found at start get the same 30 s. The arbiter makes no core call before the first
  session reached the Hub.
- **fit**: `keep` attaches (and promotes) at the PTY's current size; `reflow` at the browser's,
  and a `stream.resize` from the Hub switches the stream to reflow.
- **Over the Hub's outbound budget** (200 messages/s, burst 1000, shared by input, resize and
  credit): what does not fit is dropped (never queued or replayed), counted as `input_dropped` in
  `GET /api/v2/sync/status`, and the browser gets `{type:'error', code:'input_dropped'}` at most
  once a second per stream (the web shows the message).
- Measured on Linux with the real release desktop (`docs/evidence/m08/s10/e2e-gui.json`, 20/20):
  remote take -> desktop watching over 50 takeovers p50 178 ms, p95 204 ms, max 420 ms (the
  verified shared-input bound; target 1 s); desktop take -> remote demoted p95 8 ms; a 50-round
  take race gave exactly one holder each round with strictly increasing epochs; a lease whose
  holder left expired after 30.3 s with the PTY at its size throughout; no headless reflow was
  seen by an observer. Windows: not run (no hardware).

## Reconnect

| Event | What happens to the session |
|---|---|
| Browser reload or network blip | the socket re-attaches with `resumed=1` and the same `client_id`; within 30 s the lease is kept with no write. Nothing typed while disconnected is sent. |
| Connector link drop | every stream is gone; relayed browsers get `{type:'lost', reason:'machine_offline'}`; after re-authentication and a snapshot they re-attach |
| Hub restart | new epoch; clients resync; browsers re-attach with `resumed=1`; leases survive in the cores |
| Core restart | kept terminals report `lost`, then `restarted` with a new pid; the UI says "Program lost (<reason>): a fresh shell is in its place; nothing was run again" |
| Desktop window closed | the core and the connector keep running (the connector is detached); the browser keeps controlling |
| Revocation | `{type:'lost', reason:'machine_revoked'}`; terminals keep running |

## Gate 15 scenario (Linux to web, automated in S10)

1. On the sandbox desktop, create a space and start `while :; do date +%s%N; sleep 1; done`.
2. Discover it from a second browser (Home or Spaces).
3. Attach.
4. Check `core_id`, address, `pid`, `created_ms` and `foreground.pid` against the core.
5. Check that the output marker continues.
6. Rename the space from the browser; see it on the desktop.
7. Take control from the browser.
8. Close the desktop window; the core and connector keep running.
9. Keep controlling from the browser; the marker continues.
10. Confirm `pid` and `created_ms` are unchanged.

Negative checks in the same slice: observer input dropped (endpoint counter plus marker
unchanged); a demoted desktop cannot type (the `terminal.paste` command adds no bytes) or resize;
settle time measured as p95 over 50; desktop take demotes the web in place; no replay after a
proxy pause; a 50-round take race between two browsers gives exactly one holder each time and
strictly increasing epochs.
