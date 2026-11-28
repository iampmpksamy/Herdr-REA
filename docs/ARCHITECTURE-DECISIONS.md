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
backups via SQLite's backup API (`herdr-rea-gateway backup`).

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
