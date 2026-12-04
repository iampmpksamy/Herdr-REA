# Desktop connector and desktop changes (M08)

**Status: design (M08, not yet implemented).** Decisions: ADR-12, ADR-13, ADR-16 and ADR-19 in
[ARCHITECTURE-DECISIONS.md](ARCHITECTURE-DECISIONS.md). Wire protocol:
[SYNC-PROTOCOL.md](SYNC-PROTOCOL.md#rea-connectorv1). Pairing: [DEVICE-PAIRING.md](DEVICE-PAIRING.md).

`optermix-connector` is a separate Rust binary that links one desktop's local herdr-core to the
Hub. It dials out, so the desktop opens no port. It executes only allow-listed ops under a local,
default-deny policy, and builds every core call itself.

```
 ┌──────────────────────── one OS user, one app home ─────────────────────────┐
 │                                                                            │
 │  REA desktop app (GPUI)                     optermix-connector daemon      │
 │   ├─ Settings > Ecosystem mod ── exec ──►   (detached; survives closing    │
 │   │   watchFolder(connector/) ◄── status.json   the window)                │
 │   ├─ src/main.rs hook: ensure-running ──►    │                             │
 │   ├─ control_lease.rs: reads rea.control     │ hc connect (explicit        │
 │   │   when paired; Take control (CAS)        │ HC_SESSION, default         │
 │   │                                          │ session herdr-rea)          │
 │   └─ hc connect ─────────────► herdr-core ◄──┘                             │
 │                                session herdr-rea                           │
 │  <app home>/connector/  device.json policy.json status.json audit.jsonl …  │
 │  OS keystore: device seed (slots current, next, pending, cf-access)        │
 └──────────────────────────────────────────┬─────────────────────────────────┘
                                            │ outbound WSS, rea-connector.v1
                                            ▼
                                     OpTermix Hub
```

## Install and state

| Item | Value |
|---|---|
| Windows | `<install>\optermix-connector.exe`, beside `optermix.exe`; also in the portable ZIP |
| Linux | `/opt/optermix/optermix-connector` (deb), and the root of the portable tar.gz (mode 0755) |
| Instances | one per app home (single-instance lock `connector.lock`) |
| State folder | `<app home>/connector/`, mode 0700 (Windows: the user-profile ACL) |
| App home | the same rule as `src/mods.rs` `app_dir()`: `HERDR_APP_HOME`, else `$XDG_CONFIG_HOME/optermix`, else `~/.config/optermix` |
| Privileges | user level only; no listening socket; no services installed by packages |
| Targets | `x86_64-unknown-linux-gnu`, `x86_64-pc-windows-msvc` |

Source: `connector/` with its own `[workspace]` and `Cargo.lock`:
`src/{main,cli,paths,daemon,status,policy,audit,tls,http,link,core_link,snapshot,events,ops,workspace,leases,streams,agents,answers,files,git,prefs,autostart}.rs`
and `src/keystore/{mod,secret_service,credman,file}.rs`.

Dependencies: Rust 2024; tokio; tokio-tungstenite with a preconfigured rustls `ClientConfig`
(rustls ≥ 0.23.46, ring provider; rustls-webpki ≥ 0.103.17); rustls-platform-verifier for OS
roots, or rustls-pemfile for a user-chosen CA file; ureq 3 (rustls, same verifier) for the few
REST calls; ed25519-dalek; rand; sha2; base64; serde_json; fs4 (lock); trash 5 (safe delete);
`rea-protocol` with features `hc` and `crypto`. Linux: oo7 0.6 (`tokio`, `native_crypto`).
Windows: windows-sys 0.61 (`Win32_Security_Credentials`, `Win32_System_Threading`,
`Win32_System_Registry`, `Win32_Foundation`). `cargo audit` on `connector/Cargo.lock` is blocking.

## Commands

Every command accepts `--json` and returns within 15 s, so a mod can call it through `exec` with
`timeout: 15000`.

| Command | Does |
|---|---|
| `probe --hub <url> [--ca-file <pem>] [--allow-insecure-loopback]` | reads `GET /api/v2/hub`; prints Hub identity, TLS details, compatibility |
| `pair --hub <url> --code <code> --name <name> [--ca-file] [--key-store file]` | sends the signed pairing request, writes `pairing.json`, starts the daemon, returns at once |
| `status` | prints `status.json` |
| `ensure-running` | starts the daemon detached if it is not running |
| `run [--home <app home>] [--session <session>]` | runs the daemon in the foreground (used by autostart units) |
| `stop` | graceful shutdown |
| `enable`, `disable` | set `remote_access` |
| `policy get`, `policy set [--allow-home-root] <key>=<value>` | read or change `policy.json`; both answer `warnings` about the shared folders (home, configuration and data folders, the app home: Git not offered there; S14 review round 4; since the S14 narrowing review also every shared folder that is read-only from the Hub and why: in a dot-folder of the home folder, in AppData on Windows, or under the home folder while more than 4096 dotfile links could not all be looked at); `set` refuses a shared folder inside the app home, and a newly added one that is or holds the home folder unless `--allow-home-root` |
| `rotate` | two-phase key rotation now |
| `forget` | self-revoke (best effort), delete keys and `device.json` |
| `sync-now` | request a fresh snapshot |
| `repair [--dry-run]` | re-read documents and rebuild local state; non-destructive |
| `prefs resolve` | resolve a listed preference conflict ("Use server" or "Use this computer") |
| `audit tail --n <count>` | read `audit.jsonl` |
| `autostart enable`, `autostart disable` | per-user autostart entry |
| `access set` | store a Cloudflare Access service token in keystore slot `cf-access` |
| `version` | versions |

The mod and the daemon share no socket. CLI commands that need the daemon write
`connector/inbox/<uuid>.json {cmd:'sync-now'|'stop'|'rotate'|'repair', dry_run?}`; the daemon
writes `status.json` atomically.

## Daemon

- Pairing completion (signed polls).
- Mutual authentication and two-phase rotation ([DEVICE-PAIRING.md](DEVICE-PAIRING.md)).
- The outbound WSS link with heartbeats and backoff.
- Snapshot and event projection of the local core only: `herdr-app`, `rea.control`, terminals,
  agent status, `machine.list` sightings.
- Execution of allow-listed ops under `policy.json`.
- Lease arbitration for local terminals ([SESSION-CONTINUITY.md](SESSION-CONTINUITY.md)).
- Semantic workspace edits with label-first removal.
- Attach multiplexing with credits and in-place demotion.
- Native Files and Git inside local roots.
- Verified answer adapters (empty in release builds).
- Applying and publishing shared preferences to `settings.json`.
- A local `audit.jsonl` the Hub cannot erase.
- A single-instance lock.
- Graceful shutdown that only detaches, never kills.
- Opt-in user autostart.

## Local isolation

- Spawns `<exe dir>/core/hc connect`, or a `PATH` `hc` that reports `hc 0.1.22` or later.
- `HC_SESSION` comes from `--session`, else the environment, else `herdr-rea` (kept from 0.8.0). <!-- name-check: keep (kept core session) --> It refuses to start
  when the resolved session is empty or `default`.
- Removes `HC_TERMINAL_ID` and `HC_SOCKET` from the child environment; discards stderr.
- Refuses a core with generation other than 1, a version below 0.1.22, or missing any of:
  `hello`, `events.subscribe`, `terminal.list`, `terminal.get`, `terminal.run`, `terminal.kill`,
  `terminal.label`, `terminal.keep`, `terminal.attach`, `terminal.read`, `doc.get`, `doc.set`,
  `machine.list`.
- `hc connect` autostarts that session's core if none is running (same user, same session). This
  is documented and accepted; 0.1.22 has no connect-existing option.
- One unfiltered `events.subscribe` on the local core. Events carrying `machine`, or with `/` in
  the terminal address, are dropped and never forwarded.

## Local files

| File | Content | Secret |
|---|---|---|
| `device.json` | `{v:1, hub_url, hub_id, hub_pubkey, hub_name, device_id, machine_id, ca_file?, key_store, paired_at}` | no |
| `pairing.json` | during pairing only: `{v:1, hub_url, hub_id, hub_pubkey, hub_name, request_id, fingerprint, expires_at, ca_file?, key_store}` | no |
| `policy.json` | local consent; written once by the connector, never by the Hub | no |
| `status.json` | see below | no |
| `registry.json` | the Hub's `registry` message, for the desktop's read-only Ecosystem pages | no |
| `prefs-applied.json` | `{revs, values}` | no |
| `prefs-pending.json` | `[{key, value, base_rev}]`, the only offline queue in M08 | no |
| `inbox/<uuid>.json` | CLI-to-daemon commands | no |
| `audit.jsonl` | local audit, 0600, rotated at 5 MiB, 3 files | no |
| `connector.lock` | single-instance lock | no |
| `connector.log` | redacted, rotated at 5 MiB | no |
| `device.key` | only with `--key-store file`, 0600 | **yes** (weaker storage, badge shown) |

Secrets live only in the OS store, in slots `current`, `next`, `pending` and `cf-access`.

`status.json`:

| Field | Values |
|---|---|
| `v` | 1 |
| `state` | `local`, `pairing_pending`, `connecting`, `online`, `offline`, `disabled`, `revoked`, `auth_required`, `server_disabled`, `identity_conflict`, `update_needed`, `denied`, `expired`, `error` |
| `sync` | `up_to_date`, `synchronizing` |
| `since_ms`, `last_sync_ms`, `rtt_ms` | numbers |
| `hub` | `{url, id, name, version, fpr}` |
| `device` | `{id, name}` |
| `machine_id`, `protocol`, `connector_version` | |
| `pending_prefs` | count |
| `conflicts` | `[{key, local, server, server_rev}]` |
| `error` | `{code, message}` or null |

## Local policy

`policy.json` default after pairing ([DEVICE-PAIRING.md](DEVICE-PAIRING.md#6-local-consent)):
`remote_access` true; capabilities `view` and `layout_edit` on, all others off; no roots; no sync
topics; no autostart.

| Capability | Allows | Default |
|---|---|---|
| `view` | snapshot, workspace read, terminal read and mark, observe streams, lease release, agent detection, sightings | on |
| `layout_edit` | `workspace.edit` | on |
| `control` | control streams and `lease.take` | off |
| `start` | `terminal.start` (cwd under `start_roots`) | off |
| `end` | `terminal.end`, and `workspace.edit` with `terminals:'end'` | off |
| `files` | `files.*` inside `roots` (never the app home, git's own settings and the files they include, startup files, `~/.ssh` or a trash folder: S14 review rounds 3 and 4; S14 narrowing: no write names a dotfile, dot-folder or short name, `protected_path`; its review: nor the files a startup file sources, the targets of the home folder's dotfile links, AppData, the Startup folder or the PowerShell profile folders on Windows; a shared folder in a home dot-folder or AppData, or under the home folder while the dotfile links are past 4096, is read-only, and the hello's `policy.read_only` names it for the Hub) | off |
| `git` | the git reads `git.status`, `git.diff`, `git.branch`, `git.worktree_list` inside `roots` (not for a root in or holding the app home: S14 review round 4); the writes need `git_write` too | off |
| `agent_answer` | `agent.answer` (also needs `control`) | off |
| `git_write` | `git.stage`, `git.unstage`, `git.commit`, `git.worktree_add` (also needs `git`; S14 narrowing 2026-11-28: a policy without the key is off, and the hello leaves it out while off; the Hub sends no git write to a desktop that reports it off; a submodule, or a folder holding one, is never staged, nor unstaged before the first commit) | off |

| Other key | Meaning |
|---|---|
| `remote_access` | the local kill switch; `false` is noticed within 2 s and shuts the link down |
| `roots` | `[{id, label, path}]` for Files and Git |
| `start_roots` | `[path]` under which remote starts may set `cwd` |
| `sync` | `{prefs, theme, fonts, terminal}` opt-ins |
| `autostart` | per-user autostart |

The Hub shows the last reported policy (`devices.capabilities`) for display only. Every op is
checked against the local file.

## Ops

The full allow-list with parameters, capabilities and the exact core calls is in
[SYNC-PROTOCOL.md](SYNC-PROTOCOL.md#op-allow-list). Never called on behalf of the Hub:

- `machine.add`, `machine.connect`, `machine.rename`, `machine.rm`, `machine.exec`;
- `file.*`;
- `terminal.send`, `terminal.keys`, `terminal.interrupt`, `terminal.put*`, `terminal.rm`;
- `server.stop`, `server.restart`;
- `templates.*`;
- any `on` parameter.

Addresses must match `^t[1-9][0-9bcdfghjkmnpqrstvwxyz]{0,6}$`, so anything containing `/` or a
terminal name is refused. The op's machine must be the connector's own; the link is bound to it.

## Graceful shutdown

Triggers: SIGTERM, Windows `CTRL_CLOSE` or `CTRL_LOGOFF`, `remote_access=false` noticed within 2 s,
`stop`, `disable`.

1. Send `bye`.
2. Send a CLOSE frame for every core stream (detach only).
3. Remove every remote `rea.control` entry this connector arbitrates, in one CAS write.
4. Close the WebSocket with 1000, release `connector.lock`, exit within 3 s.

No terminal is ever killed.

## Local audit

`audit.jsonl` (0600, rotated at 5 MiB, 3 files). Each line:
`{ts, kind, op_id, client_label, client_id, result, address?, path_class?:'in_root'|'refused'}`.
Every remote stream open and close, lease change, start, end, answer, file write and git write is
recorded. Never recorded: input bytes, document bodies, file contents, codes or keys.

## Desktop host changes (Rust)

About 300 lines plus tests, no new crates. herdr-core, `mirror_sync.rs`, the `herdr-app`
format, `view.json` and `control.rs` are unchanged. The desktop `Cargo.lock` is unchanged by
M08.

| Id | File | Change | Why |
|---|---|---|---|
| R1 | `src/rea.rs` `select_core_session()` | after the bundled core folder, put the executable's folder on `PATH`, only if `optermix-connector[.exe]` exists there (about 6 lines) | mods cannot discover the install path; `exec('optermix-connector')` then works for MSI, ZIP, DEB, TAR and the `m06-gui.sh` layout |
| R2 | `src/main.rs` | after core selection: if `<app_dir()>/connector/device.json` exists, `policy.json` has `remote_access: true` and the connector sits beside the executable, spawn `optermix-connector ensure-running` with null stdio, in the background, without waiting (about 20 lines) | connector start must not depend on a visible mod. Detached: `setsid` on Linux; on Windows `DETACHED_PROCESS \| CREATE_NEW_PROCESS_GROUP \| CREATE_BREAKAWAY_FROM_JOB \| CREATE_NO_WINDOW` |
| R3 | `src/hc.rs` | `Core::attach(..., opts: AttachOpts{observe, resumed, history})`; `observe` and `resumed` are added to the request only when true, so standalone requests stay byte-identical; `history` stays 2000 by default and is 0 for in-place re-attach. `EventLines::push` reads `params.data.name`: `herdr-app` sets `pushed.docs`; `rea.control` sets `pushed.control` and records `params.machine` (or `''` for the local core) in `pushed.control_slots`; other names are ignored; `missed` sets both for all slots | today any doc event marks every machine's layout dirty (`src/window.rs:2080`); lease writes must not re-read `herdr-app` |
| R4 | new `src/control_lease.rs` (about 180 lines) | `LeaseState` per machine slot; parses `rea.control`; active only in connected mode (re-read at start and every 5 s); `mode_for(addr) -> Mine \| Theirs{label} \| Free`; `take(addr)` removes the entry with CAS, at most 5 attempts; fixture-driven tests on `protocol/rea-protocol/fixtures/rea-control/*.json` | native input must be gated synchronously; the hc 0.1.22 CLI has no doc verb and mods have no core RPC |
| R5 | `src/terminal.rs` `TerminalView` | field `control: Control { Mine, Theirs { label } }` and `set_control()`, which detaches and re-attaches with `observe` (Theirs), `resumed: true`, `history: 0`; one private gate over every user-input `core.input` site (send, paste, drop); RESIZE and FOCUS frames skipped while Theirs; banner "Watching · controlled by <label> · Take control" | attach mode and keystrokes are reachable only from Rust |
| R6 | `src/window.rs` | on the drain tick, `pushed.control` re-reads `rea.control` for the affected slots and sets modes on open views; initial attaches wait for the first read in connected mode only; `world()` adds `"control": "mine" \| "theirs" \| "free"` per terminal for `herdr-app ls` (about 50 lines) | |
| R7 | `src/commands.rs` | register `terminal.take_control {terminal?}` (palette, keys, `do`, mods' `run()`); input-sending commands such as `terminal.paste` refuse with a notice while Theirs | |
| R8 | `src/mirror.rs` | one `#[test]` decodes every `protocol/rea-protocol/fixtures/herdr-app/*.json` as `mirror::Document` and checks that unknown space and tab fields survive a re-encode; runs in ci-linux and ci-windows | a Hub-written document can never make a slot Undecodable |

Not changed: CAS and the conflict toast policy in `mirror_sync.rs`; the `herdr-app` model and
format; `view.json`; `window.json`; `control.rs`; one window per home; `herdr.seen` and
`herdr.pinned` semantics; adoption of labelled terminals. No TLS, Hub client, credential code or
Ed25519 in the desktop binary.

## Desktop Ecosystem settings (mod)

QuickJS mod using only the existing host API (`exec`, `readTextFile`, `writeTextFile`,
`watchFolder`, `notify`, `run`, `appHome`, `pickFolder`). `defaults/herdr.d.ts` is unchanged. No
mod ever reads key material.

| Id | File | Change |
|---|---|---|
| M1 | `defaults/frame/settings/main.js` | `SECTIONS` gains `{id:'ecosystem', title:'Ecosystem', icon:'server'}` after `machines`; the existing Machines section (`hc machine ls`) stays for standalone use |
| M2 | new `defaults/frame/settings/ecosystem.js` | the subpages below |

| Subpage | Content |
|---|---|
| Account | Hub owner; "Open the Hub" |
| Server connection | URL; Test (`probe`): name, version, protocol compatibility, TLS verification, issuer, expiry, SPKI, Hub fingerprint; Pair this computer (code, name, `pair`, fingerprint and countdown, then watch `status.json`); status chip; Disconnect (`disable`); Forget server (`forget`, with confirm) |
| My devices | read-only from `registry.json`; "Manage on the Hub" opens `/settings/devices` |
| Machines | read-only Hub registry from `registry.json`; "This computer" marked by `machine_id`; "Open in browser" deep links |
| Synchronization | toggles for prefs, theme, fonts, terminal look (`policy set sync.*`); last sync, pending, conflicts with "Use server" / "Use this computer" (`prefs resolve`); versions; Sync now (`sync-now`); Repair (`repair --dry-run`, then without) |
| Shared preferences | the allow-listed keys and their synced values |
| Security | remote access on/off (`enable`, `disable`); capability checkboxes with control, start, end, files, git and answers off by default and explained; roots and start roots via `pickFolder`, with the connector's warnings about the shared folders under the roots (from `policy get` and every `policy set`; S14 review round 4) and its refusal of a home folder as a root shown as the message; "Keep remote access after sign-in" (`autostart`); the text "Local programs on this computer can still type" |
| Audit history | `audit tail --n 200 --json` |
| Connection diagnostics | `status.json`, RTT, protocol and core versions, last error, `connector.log` tail |
| Privacy | what never syncs |

Status chips map `status.json` to: Local mode, Connected, Online, Synchronizing, Up to date,
Offline, Conflict, Revoked device, Authentication required, Server disabled.

### As implemented (S15)

- Chips: `online` with `held` set (the Hub sent `hold`) is **Connected · Held for review**; `online`
  otherwise is **Online** plus **Up to date**, **Synchronizing** or **Conflict(s)**. The other states
  have their own chip (Waiting for approval, Connecting…, Offline, Remote access off, Revoked device,
  Authentication required, Server disabled, Identity conflict, Update needed, Request denied,
  Request expired, Error). `error.code` refines the sentence under the chips (`revoked_unconfirmed`,
  `server_identity_changed`, `credential_expired`, `no_key`, `claimed`, `core_unavailable`,
  `no_secure_store`); an `Http(<status>)` link error is said in words.
- Paired means the CLI's `paired` (device.json exists). Denied, expired, claimed and a proven
  revocation (device.json deleted) end in a card with **Pair again**.
- The mod runs `optermix-connector --home <appHome()> <command> --json` with `timeout: 15000`; it
  reads only `status.json`, `registry.json`, `prefs-applied.json` and `connector.log` in
  `<app home>/connector/`, and only `hostname`, the platform's URL opener and (for a log over
  1 MiB) `tail` besides the connector.
- **Use server / Use this computer** run `prefs resolve --key <key> --use server|local`, and are
  shown disabled with the reason until `version` lists `features: ["prefs"]` (S12 adds both).
- Cloudflare Access (open item 8): the desktop does not pair through Access. A probe or pair that
  gets 3xx/401/403 from `GET /api/v2/hub` says so and suggests pairing over the network or an
  address without Access. The service token is stored only from a terminal
  (`access set --client-id <id> --client-secret-stdin`), after pairing; the window never handles it.
- A release build embeds `defaults/frame/` at build time (`build.rs`), so the section appears in the
  first desktop build after this change.
- After review (S15): Esc reaches the page as the host's `overlay.close` action (the `escape`
  binding in the Overlay context runs before any key listener), so the Settings root takes that
  action while a question is open (Forget, Pair again, the repair plan) and closes the question,
  not Settings. `offline` with no daemon (`running: false`, or `stale`) says the connector is
  stopped or not running, never "keeps trying"; `auth_failed` says the Hub refused the credential.
  Between `status` calls, status.json is merged with the CLI's verdict: online/connecting from a
  daemon the last `status` saw as not running stays offline, and a pid that call didn't see counts
  as a running daemon. `policy.json` with `remote_access: false` shows **Remote access off** and
  **Connect again** even when no daemon rewrote status.json. `auth_required` and an unproven
  revocation offer **Pair again…** (asks first, runs `forget`, then shows the form with the Hub's
  address). A failed TLS handshake (`unreachable` with "TLS with … failed") is explained as a
  certificate problem. A wrong code (the Hub's 403 `bad_code`) says that 5 wrong codes close
  pairing; the form checks the code as the connector does (Crockford base32). Diagnostics reads a
  connector.log over 1 MiB (the host's `readTextFile` limit; rotation is at 5 MiB) with
  `tail -n 60` (no shell; not on Windows, where it says where the file is).

## Packaging

- `packaging/windows/OpTermix.wxs` and `build-msi.ps1`: add `optermix-connector.exe` beside
  `optermix.exe`, and to the portable ZIP.
- `scripts/package-linux.py`: stage `optermix-connector` (0755) beside the app, so the deb gets
  `/opt/optermix/optermix-connector` and the tar.gz root has it; add it to the build manifest.
- Packages still have no maintainer scripts, daemons or autostart. Autostart is only per user and
  opt-in, created by the connector.

## Standalone guarantee

With no `device.json`, or with `remote_access: false`: no connector is spawned, `rea.control` is
never read or written, attach requests are byte-identical to 0.6.0, and the Ecosystem section
shows "Local mode". Tests: a unit test on the attach JSON; a sandbox run of the M06 suite with no
connector (gate 26).
