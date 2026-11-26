# Session continuity and controller leases (M08)

**Status: design (M08, not yet implemented).** Decision: ADR-16 in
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
 Browser (client_id cl_B)                 Hub                          Connector (desktop D)          core (herdr-rea)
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
