# Architecture decisions (M07 — web gateway and browser app)

Each record states the decision, what it rests on, and what was rejected. Date: 2026-11-24.

## ADR-1 Core integration: `hc connect`, the desktop's own transport

**Decision.** The gateway talks to herdr-core only through a child process `hc connect`
(stdin/stdout, framed JSON-RPC on channel 0, raw terminal streams with credit flow control on
other channels) — byte-for-byte the protocol `src/hc.rs` uses for the desktop.
**Why.** It is the documented API (`hc schema`, OpenRPC, 32 methods), it never exposes a socket or
port, and it gives terminals, history replay on attach, observers (`observe`), resumption
(`resumed`), SSH machines (`machine.*`) and confined execution (`machine.exec`) with no second
terminal runtime. **Rejected:** a gateway-owned PTY runtime (duplicates the core, loses persistence
and remote machines); exposing the core's Unix socket over the network (rule 4).

## ADR-2 Gateway framework: Rust + axum 0.8 + tokio

**Why.** Same language and toolchain as the desktop (Rust 1.95.0), mature WebSocket support,
tower middleware for headers/limits, no runtime besides the binary. Versions verified on crates.io
at build: axum 0.8.9, tokio 1.54.1, tower-http 0.7.1, argon2 0.6.0, rusqlite 0.43.0 (bundled
SQLite), rand 0.10. `cargo audit` 0.23.0: 0 advisories in the gateway's 142 crates.

## ADR-3 Frontend: Angular 22 (standalone, signals) + xterm.js 6

**Why.** The person's roadmap names Angular + TypeScript for the web/PWA; Angular 22 is current;
standalone components and signals keep it small. xterm.js 6 (+ fit, search, unicode11) is the
maintained browser terminal renderer; it decodes UTF-8 from byte streams itself (split code points
across messages are handled). **Rejected:** a canvas renderer of our own; web-links add-on (no
clickable links from program output).

## ADR-4 Authentication: single owner, server-side sessions

First-run setup needs a one-time token the gateway writes to its private data folder (no
first-visitor takeover, no default credentials). Argon2id (default parameters) password hashes.
Sessions are random 256-bit tokens in an `HttpOnly; SameSite=Strict` cookie (`__Host-` + `Secure`
behind HTTPS); the database stores only their SHA-256. A per-session CSRF token (memory only in the
page) and an exact `Origin` check guard every change and every WebSocket. Absolute (12 h) and idle
(2 h) expiry, revocation, rate limiting (5 failures / 10 min per address, 30 overall).
**Not done:** multiple users. HC_SESSION is routing, not authorization; with one OS account behind
the core, secondary users would share everything. RBAC needs OS-level isolation first.

## ADR-5 Session ownership and multi-client input

The first browser connection to a terminal **controls** it (types, resizes); later ones attach as
core-level **observers** (`observe: true`: the core itself refuses their input and resize). "Take
control" moves control explicitly and tells the previous controller. Desktop windows on a shared
core session are ordinary core viewers (they can type too); the gateway coordinates browsers only.

## ADR-6 Persistence: SQLite for gateway metadata only

`gateway.db` (0600, folder 0700, WAL): owner, sessions, audit. Terminals, layouts and machines stay
in herdr-core. Migrations by `user_version`; a newer schema is refused, never changed. Online
backups via SQLite's backup API (`optermix-hub backup`).

## ADR-7 Files and Git: run where the files are, with the desktop's script

Every Files/Git operation is a fixed argv through `machine.exec` on the machine that owns the
files, inside configured roots. File changes use `defaults/mods/files/ops.js` REMOTE (taken at build
time: no drift; includes the M06 physical-parent symlink fix). Git runs with
`core.fsmonitor=false`, `core.pager=cat`, no external diff, paths after `--`. Commits only on
explicit action; never push/reset/delete branches.

## ADR-8 Agents: registry ids only, launched in the machine's own shell

The gateway embeds `defaults/programs.json` and the desktop's `src/remote_shell.rs` wrappers
(drift-tested). A client sends an agent id and an optional first message; the gateway builds the
argv. **Why the shell wrapper:** the core runs an argv with its own PATH, which a service lacks
(`~/.local/bin`) — found by test.

## ADR-9 Deployment: one container, container-owned terminals

Gateway, web app and a private herdr-core in one non-root image; published on 127.0.0.1; HTTPS by a
reverse proxy (Caddy profile, Tailscale Serve or Cloudflare Tunnel — all configured by the person).
**Explicitly not:** host terminal access from the container (no Docker socket, no host home mount,
no host core socket). Host integration = run the gateway binary on the host (see
SELF-HOST-DEPLOYMENT.md).

## ADR-10 Future mobile clients

Android/iOS reuse `/api/v1` and `rea-terminal.v1` unchanged (cookie auth works in native HTTP
clients; a token mode can be added under `/api/v2` without breaking browsers). The protocol is
versioned by path and WebSocket subprotocol.

## M08 records — unified ecosystem Hub

Date: 2026-11-26. **Status of ADR-11 to ADR-20: design (M08, not yet implemented).** They are
the decisions of the M08 implementation contract. The details live in
[ECOSYSTEM-ARCHITECTURE.md](ECOSYSTEM-ARCHITECTURE.md) and the documents it links. Facts about
herdr-core 0.1.22 come from its OpenRPC schema (36 methods) and source; facts about this
repository come from [ECOSYSTEM-GAP-AUDIT.md](ECOSYSTEM-GAP-AUDIT.md). Behaviours that the S1
core-fact spike must still confirm are marked "spike" in
[MILESTONE-08-PLAN.md](MILESTONE-08-PLAN.md).

## ADR-11 The M07 gateway becomes the OpTermix Hub

**Decision.** The M07 gateway grows in place into the Hub: the same binary
(`optermix-hub`), container, `gateway.db` and CasaOS tile (127.0.0.1:8792, read-only rootfs,
dropped capabilities, 2 CPU / 2 GB). `/api/v1` keeps working. New routes go under `/api/v2`. The
Hub is the control plane: owner auth plus step-up, the Hub identity key, pairing, devices, the
machine registry, a workspace cache and index, the event bus, lease arbitration for its own core
and Hub-SSH machines, agents and inbox, shared preferences, audit and export. It runs no terminal
runtime for desktops and never forwards raw core RPC.
**Replaces** the principle "no OpTermix server, no relay; state only in the cores"
(`docs/MOBILE-INTEGRATION-PLAN.md`, `docs/android/FUTURE-ANDROID-ARCHITECTURE.md`, the
architecture document in `design/`). State the cores own stays in the cores (ADR-15, ADR-16).
The Hub adds identity, routing, fan-out and policy, which the core does not have.
**Why.** The brief forbids a competing backend. The gateway already has owner auth, CSRF and Origin
guards, the `hc connect` transport and Files/Git confinement. No new services, ports or sidecars.
The Hub gains one crypto dependency (`ed25519-dalek`, stable release).
**Rejected:** a second service next to the gateway; a thin index with browsers talking to desktops
directly; a Hub-owned canonical model projected into the cores.

## ADR-12 Desktops connect out through `optermix-connector`

**Decision.** Every paired desktop runs `optermix-connector`, a separate Rust binary installed next
to the app executable (Windows `<install>\optermix-connector.exe`, Linux
`/opt/optermix/optermix-connector`, the root of the portable tar.gz). It runs at user level,
opens no listening socket, dials `wss://<hub>/api/v2/connector` (`rea-connector.v1`), serves only
its local core, and executes only a typed op allow-list. It builds every core call itself. SSH
stays only for servers the owner adds to the Hub's own core (the M06/M07 path). Neither side ever
runs `machine.add` on the other.
Start: a hook of 20 lines or fewer in `src/main.rs` runs `optermix-connector ensure-running`
detached with null stdio when `<app home>/connector/device.json` exists and `policy.json` has
`remote_access: true`. Autostart at sign-in is opt-in (systemd user unit, XDG autostart or HKCU
Run). `src/rea.rs` puts the executable's folder on `PATH`, after the bundled core folder, only
when the connector exists there, so mods can `exec` it by name.
Code layout: one shared crate `protocol/rea-protocol` with its own `[workspace]` and lockfile
(features `crypto` and `hc`); `connector/` with its own workspace and lockfile; `gateway/` uses
the protocol crate by path. The root desktop workspace is not touched.
**Why.** No inbound ports, firewall changes or OpenSSH changes. Authorization is checked at the
endpoint that executes. The Hub holds no shell credential for desktops. The connector survives
closing the window and can run headless.
**Rejected:** the Hub core running `machine.add` over SSH (needs inbound sshd and, on Windows,
OpenSSH Server; fails with `hc_missing` for REA's bundled core; gives the dialer a full shell;
puts keys in the container); a private network plus SSH; `machine.add --via` over a byte tunnel
(raw RPC forwarding); code inside the GPUI process (dies with the window); a JS mod (plaintext
storage, no core streams; mods run only for shown slots, `src/window.rs:1631-1652`).

## ADR-13 Ed25519 device keys, a pinned Hub key, and a trusted TLS terminator

**Decision.** Each device has an Ed25519 key. The 32-byte seed lives only in the OS store: on
Linux the Secret Service through `oo7` 0.6 (the crate GPUI already ships), on Windows Credential
Manager through `windows-sys` 0.61 `CredWriteW` (`CRED_TYPE_GENERIC`,
`CRED_PERSIST_LOCAL_MACHINE`). Without a store, pairing is refused (`no_secure_store`) unless the
user passes `--key-store file`, which stores `device.key` at 0600 and shows a "weaker storage"
badge. The Hub has its own Ed25519 identity key (`data/hub.key`, 0600), pinned by the connector
at pairing. The Hub signs the challenge and the welcome; the welcome is bound to the connector's
nonce; the device signs the proof. Keys rotate in two phases every 30 days and expire after 90.
The Hub database stores public keys only. Device credentials are valid only on
`/api/v2/connector` and on the device-signed pairing and self-revoke routes.
**Trust boundary.** The TLS terminator (Cloudflare edge or Caddy) is inside the trust boundary in
M08. An active relay there could inject frames after a genuine handshake. This is an accepted
risk that the owner signs off (ECOSYSTEM-SECURITY.md, AR-1). AEAD channel binding is deferred
(ADR-20).
**Why.** No reusable secret crosses the wire or sits in the Hub database. The pinned key stops a
non-relaying impostor Hub (DNS hijack, mis-issued certificate). An active relay at the
terminator already sees the owner's password at browser login, so AEAD adds little in M08.
**Rejected:** a bearer refresh token (crosses Cloudflare's TLS termination on every connect); mTLS
(cannot pass the tunnel); the `keyring` crate with libdbus (new crate family); a plaintext file
by default.
**Amends ADR-10.** Native clients do not reuse cookie auth. Bearer auth for future mobile clients
is reserved under `/api/v2` and not built in M08.

## ADR-14 Pairing needs an owner-opened window, a typed code and a fingerprint match

**Decision.** The owner opens a 10-minute pairing window on the Hub (step-up required). The Hub
shows a single-use 10-character Crockford base32 code (50 bits) and stores only its SHA-256. The
user types the code on the desktop. The connector sends a request signed with its new key. The
owner compares the fingerprint shown on both screens, ticks "matches" and approves within a
step-up of 10 minutes or less. One approved device per window. The `pair` CLI returns at once;
the daemon polls with signed requests and writes `status.json`, which the Settings mod watches.
The connector, never the Hub, writes the first `policy.json`, which is default-deny (view and
layout edit only). Browsers never pair.
Exposure: `/api/v2/connector` and the public pairing routes answer 404 unless
`REA_HUB_CONNECTORS=1` (default 0), the owner toggle `connectors_enabled` is on (step-up,
audited) and, for pairing requests, a window is open.
**Why.** An unauthenticated route exists only while the owner has a window open, and using it
needs a 50-bit secret. Brief N: never expose a new public endpoint automatically.
`herdr.exec` returns only when the process exits, so pairing cannot block inside it.
**Rejected:** a device code typed on the Hub (the request route would be open whenever pairing is
allowed); a QR or URL token carrying a credential; routes that are always on, or on by env only.

## ADR-15 Each core's `herdr-app` document stays the authority; edits are semantic

**Decision.** Spaces, tabs and pane layout belong to the owning core's `herdr-app` document. The
Hub keeps a cache (offline display) and an index only. Clients send `WorkspaceEdit` intents. The
endpoint that owns the core (the connector for a desktop; the Hub for its own core and Hub-SSH
machines) runs `doc.get`, applies the edit to the raw JSON (unknown space and tab fields kept
byte-for-byte), validates the result against the shape the desktop decodes, and writes with
`doc.set{version}`. On `conflict` it re-applies the intent, at most 3 attempts, then answers 409
or 422. The Hub never ships a whole document.
Removal with `terminals: 'detach'` first runs the desktop's Park step on every affected terminal
(`terminal.label` `herdr.space=''`, `herdr.tab=''`, then `terminal.keep false`), then the CAS
edit; `'end'` needs explicit confirmation and runs `terminal.kill`. New terminals: `terminal.run`
without space labels, then the CAS placement edit, then `terminal.label`. A document the
endpoint cannot fully validate makes that machine's workspace read-only on the web.
Hub-owned records (devices, registry rows, per-key preferences, favorites) live in Hub SQLite with
`rev` compare-and-set. The connector applies allow-listed preferences to `settings.json` with
compare-before-write. View state (`view.json`, `window.json`, focus, zoom) stays per device.
**Why.** No competing writer. Every write is compare-and-set against a fresh read. The endpoint can
check intent and its `layout_edit` capability. Park-first removal stops desktop adoption
(`src/window.rs:2447-2500`) from re-creating a removed space; place-then-label avoids the
adoption race and its "Layout changed elsewhere" toast.
**Rejected:** a Hub canonical model projected into the cores; whole-document `doc.set` from the Hub
or the browser; layout-only removal; run-with-labels-then-place.
**Corrects** `CROSS-PLATFORM-PROTOCOL.md`: the layout document is compare-and-set, not "last writer
wins".

## ADR-16 Controller leases live in a CAS document `rea.control` on the owning core

**Decision.** Each core that owns terminals keeps one document, `rea.control`. No entry for a
terminal means implicit local control (on a desktop core the native windows type and size the
terminal as in 0.6.0; on the Hub container core and Hub-SSH machines the terminal is free). An
entry means exactly that remote client controls it; every other REA viewer attaches with
`observe: true`. The document is written only on grant, release, expiry, a desktop take and
graceful shutdown, never for renewal. Grant epoch = `max(doc.epoch + 1, now_ms)`. Writers: the
connector for its local core; the Hub for its own core and Hub-SSH machines; the native desktop
only to remove an entry ("Take control"). Remote entries expire 30 s after the holder has no
control stream. Leases are keyed by the canonical `(core_id, tN)` from the attach or run result;
this closes the M07 alias bypass and replaces the `ws.rs` controller map for v1 too.
The desktop takes part only when `device.json` exists and `remote_access` is true. Otherwise it
never reads or writes `rea.control` and attaches byte-for-byte as 0.6.0 does.
`rea-terminal.v2` demotes and promotes in place (the endpoint re-attaches the same stream with
`observe`, `resumed: true`, `history: 0`); v1 keeps close code 4001.
**Supersedes ADR-5** (first browser controls; desktop windows uncoordinated).
**Limits, stated in the UI.** Same-user local processes (the `hc` CLI, mods with `exec`, agents
running `hc send`), desktops older than 0.8 and official Herdr on the same session can type past
the lease. On such machines `lease.enforced` is false and the UI says "Shared input".
**Why.** Takeover is atomic with no fallback timer. A desktop can take back control while the Hub
is offline. Leases survive Hub restarts. Writes are rare, so whole-file `docs.json` rewrites cost
little. The desktop filters doc events by name, so lease writes do not re-read `herdr-app`.
**Rejected:** Hub memory only (M07: the desktop bypasses it; lost on restart); a label mirror with
the arbiter in Hub memory (two writers of one label, lost on Hub restart); a document renewed
every 30 s (constant `docs.json` rewrites; changes standalone behaviour); closing the socket on
demotion in v2.

## ADR-17 Real-time sync is `rea-sync.v1` over WebSocket with an in-memory ring cursor

**Decision.** Clients open `GET /api/v2/events` (subprotocol `rea-sync.v1`): a snapshot first, then
ordered events with an `(epoch, seq)` cursor. Reads use REST `GET` with ETag. The Hub keeps an
in-memory ring of 4096 events or 8 MiB per process with a random boot epoch; a gap means resync
and a fresh snapshot. Durable Hub records carry `rev` and tombstones. Live facts (status, title,
size, leases) are never written to SQLite. Each endpoint opens one unfiltered `events.subscribe`
per core and dispatches doc events by `data.name`. Core `seq` values are never exposed.
**Why.** 4 s polling cannot meet a 1 s p95. The socket uses the same cookie, Origin and 30 s
re-validation path as the terminal socket, passes the tunnel, and is not intercepted by the
Angular service worker. The core has no replay, so a gap needs a re-snapshot anyway. No SQLite
write amplification on the homelab host. A `docs` filter would narrow the stream to documents
only, and 0.1.18 ignores it.
**Rejected:** keeping 4 s polling; SSE; a durable SQLite change log; filtered subscriptions.

## ADR-18 Needs You answers only through verified adapters

**Decision.** Every Needs You item offers "Open terminal" and "Mark seen". Approve and Deny appear
only for an adapter in the endpoint's verified registry, matched on provider app, version range
and OSC 7501 kind. Release builds ship the registry empty; the fake agent's adapter exists only
under cargo feature `test-adapters`. An answer is bound to `(turn, status_ms)` and the caller's
lease epoch, sent once on the holder's own control stream, and never queued. "Always" is never
offered.
**Why.** Brief H. Status comes only from OSC 7501, never from screen text. The keystrokes that
answer a prompt are provider-specific and must be verified per version.
**Rejected:** Approve/Deny keystrokes inferred from screen text; Open-only forever.
**Needs acknowledgement:** FigCraft's Approve and Always buttons are not built as drawn for real
providers.

## ADR-19 Machine identity, and the scope of a desktop's own SSH machines

**Decision.** A machine is `machine_id = 'mc_' + 26 Crockford base32`, bound to its current
`core_id` with the history in `machine_cores`. If a known device reports a new local `core_id`,
the machine is held as `identity_conflict` until the owner confirms the rebind (step-up, audited);
old terminal refs are then reported gone. A `core_id` already bound to another device's machine
gets close code 4409. Hostname or IP matches are only "possible duplicate" hints, never merge
keys. The connector serves only its local core: it drops every event that carries `machine`,
refuses addresses containing `/`, and never passes `on`. A desktop's own SSH machines reach the
Hub only as `machine.list` metadata sightings, for import review.
**Why.** Brief E. `core_id` resets on a state wipe or an OS machine-id change. Relaying into a
desktop's SSH machines would widen the blast radius and use the core's unvalidated one-hop
forwarding (`D/x/t3`).
**Rejected:** hostname or IP as keys; `core_id` alone; relaying into the desktop's SSH machines.

## ADR-20 Deferred out of M08

Not built in M08, by decision:

| Item | Instead in M08 |
|---|---|
| AEAD channel binding (X25519 plus AEAD framing bound to the handshake) | trusted TLS terminator, accepted risk AR-1 |
| Native remote views of other machines' terminals in GPUI | desktop Ecosystem page lists Hub machines and devices read-only, with "Open in browser" deep links `/t/<core_id>/<address>` |
| Desktop 3-way layout merge | the desktop keeps the core's copy on conflict and shows "Layout changed elsewhere"; conflict rate measured in S8 |
| Browser device rows and bearer tokens for mobile clients | API shape reserved under `/api/v2`, not built |
| IndexedDB pending queue in the web | the web keeps nothing across reloads |
| Durable event log | in-memory ring plus snapshot resync |
| Letterboxing observers in GPUI | the desktop as observer keeps its own view size |
| One-tap answers for real providers | Open and Mark seen until an adapter is verified |
| Relaying into a desktop's SSH machines | sightings and import review only |
| Push notifications, multi-user accounts | none |
| Android, Wear OS and iOS clients | M10 and later, after the M09 OpTermix rebrand ([MASTER-ROADMAP.md](MASTER-ROADMAP.md)) |

**Why.** The judges' must-fix lists and the homelab's one-heavy-job constraint. The 30 gates are
met by desktop-and-web scenarios.

## ADR-21 Phones and tablets sign every request with a P-256 Keystore key (M10)

**Decision.** A phone, tablet or watch is a *mobile device*: its own table (`mobile_devices`,
schema 3), its own key type and its own credential. It never shares a code path with desktop
connector devices.

- **Key.** ECDSA P-256, generated in Android Keystore, non-exportable (owner decision 7 in
  [MILESTONE-10-PLAN.md](MILESTONE-10-PLAN.md): the owner's tablet has Keymaster 4.0, which
  cannot sign with Ed25519). On the wire the public key is the 65-byte uncompressed point and a
  signature is the 64-byte `r || s`, both b64u. The Hub stores public keys only. Desktops stay
  Ed25519; the two key types live in different tables, so the verifier never has to choose.
- **Pairing** reuses the owner-opened window, the typed code and the fingerprint match of ADR-14
  (one device per window), on its own device routes: `POST /api/v2/mobile/pairing/requests` and
  `.../{id}/poll`. Approval (step-up) creates the mobile device and no machine. The poll answer
  is signed by the Hub's Ed25519 key, which the app pins.
- **Requests.** Every request carries
  `Authorization: Rea-Mobile v=1,device=<dv_>,ts=<ms>,nonce=<b64u 32>,sig=<b64u 64>`. The
  signature is over `rea-mobile-req.v1`, hub_id, device_id, METHOD, path and query as sent,
  hex(SHA-256(body)), ts, nonce (joined with `\n`). `ts` must be within 120 s; a nonce is
  accepted once (stored in `mobile_nonces` until it can no longer pass the time check, so a Hub
  restart does not reopen the window). The two WebSocket upgrades are signed the same way. No
  cookie, no bearer and no token exist for a mobile device, so nothing reusable crosses the TLS
  terminator (the reason ADR-13 rejected bearer refresh tokens).
- **Deny by default.** One middleware on `/api/v2` verifies the credential and admits it only to
  an explicit list of (method, route) pairs: reads of machines, workspaces, terminals, agents,
  the inbox and preferences, the events and terminal sockets, and the mobile routes (`hello`,
  `reauth`, `self/revoke`). Everything else answers `403 mobile_not_allowed`: a phone can never
  approve a pairing, change settings, manage devices or machines, or change the password. A
  request with a `Cookie` or `Origin` header is refused, so a browser can never use the scheme.
  Outside a verified request the scheme is refused like every device credential (TM-10 holds).
- **Step-up.** `POST /api/v2/mobile/reauth {password}` (signed) gives the device 10 minutes, with
  the login rate limits. Step-up routes opened to phones later check it.
- **Lifetime.** A credential expires after 90 days without use; each use within its last 60 days
  extends it. There is no rotation: the key cannot leave the device, and a lost phone is revoked
  in the web app. "Forget this Hub" on the phone is a signed self-revoke.
- **Revocation is immediate.** The device's next request answers `403 revoked`. Its open sockets
  are woken and close (4401) at once, and nothing a socket receives after the revocation is
  acted on (input, a take): the check is in memory, on every message, and does not wait for the
  30 s re-check.
- **Nobody is locked out by someone else's requests.** A device's request budget (20/s, burst 60)
  is spent only by a new request that its own key signed: a bad signature for a known device id,
  or a replayed request, costs it nothing. Refused requests are audited at most 30 times per
  address and 300 times overall in ten minutes, then refused without a row.
- **What a paired phone can do.** The route list limits the Hub's *management* API. The terminal
  socket is on it, so a paired phone can watch any terminal and, after taking control, type
  into it, like the web app's terminal view. Pairing a phone is therefore as serious as signing
  a browser in. The app asks for the device unlock before it opens (S5).
- **Switches.** `REA_HUB_MOBILE=1` and an owner toggle (step-up, default off), like desktop
  connections. Off means the mobile routes answer 404 and the credential 403 `mobile_disabled`.
- **Hub identity.** `POST /api/v2/mobile/hello {nonce}` returns the Hub's Ed25519 signature over
  `rea-mobile-hello.v1`, hub_id, device_id, nonce, ts. The app checks it against the key it
  pinned at pairing and refuses a Hub whose key changed.

**Why.** It keeps ADR-13's rule (no reusable secret on the wire or in the database) for a client
that cannot hold a cookie safely, and a signature per request means a recorded request is useless
after 120 s and useless twice. A route list in one place is easier to review than a check in
every handler.
**Trust boundary.** Unchanged from ADR-13 (AR-1): the TLS terminator can read responses and could
inject frames into an open socket. Signed requests do not change that. It could also alter what
no signature covers: the name, form, model and key store a pairing request shows the owner, and
the display fields of the poll and `hello` answers. The key (and so the fingerprint the owner
compares), the device id and the Hub's identity are covered.
**Reviewed.** An independent read of S3 (2026-12-09) found no way past the signature or the route
list. Its findings (a device id could exhaust a phone's budget; the event stream carried the
device list and pairing state; a revoked phone's socket waited for a timer; self-revoke told
which ids exist) are fixed and tested (TM-33, TM-36, TM-38).
**Rejected:** the browser cookie in the app (ADR-13); a session token minted from one signed
handshake (a bearer in all but name); mobile rows in `devices` (its `key_store` CHECK would need
a table rebuild, and every connector query would need a kind filter); Ed25519 in software on the
phone (the key would be extractable); key rotation (no benefit for a non-exportable key).
**Amends ADR-13 and ADR-20:** the reserved "Bearer for mobile" is not used; `Bearer` stays refused
on `/api/v2`.

**Amendment (2026-12-09, M10 S9b): notifications without a push service.** The owner asked for
notifications. The Hub has no outside service to push through, and none is added: the app keeps
the connection itself.

- **Opt-in.** Off until the person turns on "Notify me when an agent needs me" in the app and
  Android grants the notification permission.
- **One listening stream.** A foreground service (Android type `specialUse`; Android shows that
  it runs) keeps one signed `rea-sync.v1` stream open, subscribed to the `inbox` topic only. It
  sends its subscription and nothing else: no input, no answer, no mark. This is the one
  exception to "streams only while the app is on screen".
- **What a notification says.** The agent, what it wants, and the agent's own words where its
  report has any. On a locked screen only "An agent needs you" / "An agent finished". It has no
  buttons: tapping it opens that terminal, watching, and the person answers there after taking
  control.
- **One per terminal, once.** A new item of the same terminal replaces its notification; an item
  that is gone takes it away; nothing is announced twice (kept across a restart of the service);
  nothing is posted while the list is on screen.
- **Ends.** Turned off, or the Hub forgotten: the service stops and its notifications go. A
  revoked device (`403 revoked` on its next upgrade) is told once and the choice turns off. Any
  other refusal or loss is retried: 2 s doubling to 15 minutes (60 s at least after a refusal),
  at once when the network returns.
- **Starts again** after the device restarts or the app is updated, if it was on.
- **Not built.** A push service (FCM or UnifiedPush) would deliver while the device sleeps deeply
  without the open connection; it needs an account or a service outside the Hub, which is the
  owner's decision. Until then Android may delay a notification on a sleeping device unless the
  person lets the app run unrestricted on battery (the app says so and opens that setting).

**Amendment (2026-12-10, 0.11.0): the pairing QR code names the Hub's key.** The owner asked for
QR pairing and chose it over a sign-in with a password in the apps ("Code / QR only"). The first
text of this decision let a QR code carry the Hub's address and the window code only. It now also
carries the fingerprint of the Hub's public key, which is public (`GET /api/v2/hub`) and no
credential: the app sends its request only to a Hub whose key has that fingerprint, so a code that
names a false address reaches nobody, which a typed code cannot promise. What does not change: the
code is one device, ten minutes, and nothing without the owner's fingerprint approval; no session,
password or long-lived credential is ever in a QR code or a URL; a scan only fills the form.
Format and rules: [DEVICE-PAIRING.md](DEVICE-PAIRING.md) section 11; threats 41 and 42 in
[ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md). Also decided by the owner: "Stand-alone" (this
computer only) is a choice of the desktop apps' welcome, not of the phone app, which needs a Hub;
the apps are downloaded from the project's GitHub release page.

**Amendment (2026-12-10, after 0.11.0): Android 10 and 32-bit ARM.** The owner's phone is a
Galaxy J8: Android 10 on a 32-bit system. The app of 0.10.0 and 0.11.0 (Android 13, 64-bit ARM
only) does not install on it, and the owner chose to support such phones in the next version. The
minimum becomes **Android 10 (API 29)**, the oldest version the app is tested on, and the app
carries the terminal engine for `arm64-v8a` and `armeabi-v7a`. Nothing changes in the protocol or
on the Hub: ECDSA P-256 in the Android Keystore is the same on Android 10. What differs on the
device, and how the rules of this decision are kept there:

- **The key must be hardware-backed, as before.** Android 12 and later say which kind
  (`securityLevel`: StrongBox or the trusted environment). Android 10 and 11 say only whether the
  key is inside secure hardware (`isInsideSecureHardware`): if it is, the device reports
  `android-tee`; if it is not, pairing is refused, as on every version. `android-strongbox` is
  never claimed there.
- **No picture of a terminal in the list of recent apps.** Android 13 has a call for exactly
  that. Before it, the only means is to mark the window secure, which also blocks screenshots
  and screen recording of the app; a released build does that on Android 10 to 12 (a debug build
  does not, so that the device tests can take their pictures).
- **Notifications.** Android 10 to 12 have no notification permission; the app asks for none
  there and follows the system's switch for its notifications.
- **A phone held sideways** is wider than 840 dp on some models but low: the second pane now
  also needs 480 dp of height.

Found while doing it: on 32-bit ARM, Zig 0.16 (which builds libghostty-vt) and C compilers pass a
structure by value differently, and the one such call in the JNI wrapper made the library read
its options four bytes off; the app crashed on the J8 when a terminal opened. The call is now
made from Zig (`android/native/vt_abi.zig`); see [ANDROID-APP.md](ANDROID-APP.md), Building it.
The 64-bit build, the only one released so far, was not affected.
