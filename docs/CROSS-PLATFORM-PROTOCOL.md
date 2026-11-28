# Cross-platform protocol

Every Herdr REA client (Windows today; macOS, Linux, Android later) is a client of herdr-core.
The protocol belongs to herdr-core (`hc schema` prints it as JSON Schema / OpenRPC); Herdr REA adds
nothing on the core wire. From M08 the Hub and its connectors also speak Herdr REA's own protocols
(`rea-connector.v1`, `rea-sync.v1`, `rea-terminal.v2`); they sit beside the core protocol and never
replace it — see [SYNC-PROTOCOL.md](SYNC-PROTOCOL.md) (design, M08, not yet implemented).

## Transport

| Where | How |
|---|---|
| Same computer | the core's local endpoint for a session (`HC_SESSION`; a named pipe on Windows, a Unix socket elsewhere); `hc` and the app both use it |
| Another machine | `ssh <host> hc connect`: the same JSON API over stdin/stdout, carried by SSH |
| A client without `hc` locally (mobile) | open SSH itself, run `hc connect` on the machine, speak JSON-RPC over that channel |

## Methods Herdr REA uses (herdr-core 0.1.22)

| Area | Methods / CLI |
|---|---|
| Terminals | run, ls, get, read, send, keys, kill, attach (screen + input streams), labels |
| Commands | `exec` (argv, cwd, env, timeout; stdout/stderr base64) |
| Files | `file.read {path, on, cwd, offset, limit}` → text; `file.write {path, data(base64 ≤ 8 MB), on, cwd}` (atomic swap, mode kept, symlinks followed); `file.edit` |
| Machines | `machine.add / connect / exec / list / rename / rm`; `hc machine login` and `hc machine update` are CLI only (login maps to `machine.connect`) |
| Layout | the `herdr-app` document per machine (spaces, tabs, splits). Versioned compare-and-set, not last writer wins: `doc.set` carries the version that was read and fails with `conflict` when another client wrote first. The desktop then discards its unsent edit, re-reads the core's copy and shows "Layout changed elsewhere" (`src/mirror_sync.rs`) |
| Events | `hc events` (`events.subscribe`): terminal and agent-status changes, and `doc` events for documents. No machine-state events: clients poll `machine.list` |

Errors are objects `{ error: { kind, message } }` with kinds such as `not_found`, `not_text`, `io`,
`machine_unknown`, `unavailable`, `needs_update`, `needs_login`, `unreachable`.

## Compatibility rule

A client must work against the oldest core it supports and show "Update" rather than fail when a
method is missing (`needs_update`). Observed: local 0.1.22 ↔ remote 0.1.18 works for everything
Herdr REA 0.3.0 uses.

## Security invariants for any client

Host keys verified by the SSH layer, never bypassed; no secret in arguments or logs; file contents
over stdin/base64; remote installs only when the person asks; no telemetry.
