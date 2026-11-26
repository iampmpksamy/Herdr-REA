# M08 contract amendments from S1 (core spike) and S3 (rea-protocol)

Status: binding for S4 onward. The design docs (SYNC-PROTOCOL, SESSION-CONTINUITY, HUB-ARCHITECTURE)
are reconciled with this list in S19.

## From the S1 spike (spike.json, 12/12 confirmed against herdr-core 0.1.22)
- obs-1: when the last non-observe viewer detaches, the PTY returns to the headless size (seen 90x30 -> 200x120)
  even with observers attached. In-place demotion of the only controller reflows the program; S10 must handle it.
- obs-2: an observer's attach result reports the terminal's size, not the observer's.
- When a machine line connects, every doc subscriber on that core gets `missed` plus a fresh snapshot:
  the connector and Hub re-read docs then.
- `terminal.send` / `terminal.keys` ignore attach roles: enforcement is Hub + connector gate plus desktop cooperation.
- Each `doc.set` rewrites the whole docs.json: a 900 KiB herdr-app write costs ~120-170 ms. Coalesce herdr-app
  writes; lease writes stay ~1-15 ms.

## From S3 and its review fixes (protocol/rea-protocol)
- Status `ev` data is `{status, reported, status_ms, turn}`, stamped from `terminal.get` (core status events carry
  no `status_ms`). If the get fails, the event is dropped.
- `workspace.edit` order: before the write only labels change; `keep=false` and kill run after a successful
  `doc.set`; labels are compensated on failure (`EditPlan {before, after}`, `TerminalOps`).
- Error body gains optional `failing_edit` and `current_version`; `ErrorCode::ReadOnly` maps to REST 423.
- Typed results: `StreamOpened`, `StreamTerminal`, `TerminalStarted`, `TerminalFound {terminal?}`,
  `WorkspaceEdited`, `WorkspaceDoc`, `LeaseTaken`, `SnapshotStarted`, `TerminalText {text}`, `AnswerSent {sent}`,
  `AgentsDetected {installed}`, `SightingsResult {machines}`, `{}` for terminal.end / terminal.mark / lease.release.
  `files.*` and `git.*` results stay raw JSON. Hub side parses with `OpResult::parse`.
- `space.set_folder` / `place.new_space.folder`: empty or an absolute local path; non-empty needs capability
  `start` and a folder under `start_roots` (`Op::start_paths`). Web "set folder" gets `capability_disabled`
  unless the owner enables `start`.
- One path rule set on every OS: DOS device names (CON, NUL, COM0-9, LPT0-9, CONIN$...), components ending in
  `.` or space, leading double separators and leading separators in relative paths are refused.
- Worktree `name` follows git ref-name rules with no `/`; `base` follows ref-name rules and may contain `/`
  (`HEAD~1` refused, hex SHAs accepted); `transfer` matches `^[A-Za-z0-9_-]{1,64}$`.
- Inbound normalisation: Hub calls `ConnectorMsg::normalize_inbound()`, the connector calls
  `HubMsg::normalize_inbound()`. New limits: SHORT_TEXT_MAX_CHARS 64, HELLO_LIST_MAX 64, REGISTRY_MAX_ENTRIES 1000.
- `rea.control` is read with `ControlDoc::parse_repairing`; write back when `needs_write()`; max 512 entries.
- `hub_epoch` and sync `epoch` are strings (JS precision). `space.move` / `tab.move` indexes are 0-based, clamped.
- `tab.move` across spaces returns `relabel` entries; a space that loses its last tab closes (Detach).
- herdr-app depth limit 64 applies to JSON container nesting (~29 split levels).
- The hc guard reserves `herdr-rea-web`; `ConnectOptions::CONNECTOR_PRODUCTION` allows `herdr-rea`.
  Production gateway passes `allow_sessions: &["herdr-rea-web"]`.
- Gateway API changes when it moves to the crate: `Core::connect(hc, session, &ConnectOptions)`,
  `CoreHandle::new(...) -> Result`, `check_hello(hello, uses, min_version)`,
  `attach(terminal, cols, rows, AttachOpts) -> Attached`, `Stream::Resize`, lost core = `hc::Unavailable`.
- serde_json `preserve_order` + `float_roundtrip` unify into gateway/ and connector/ (insertion key order).

## Open items handed to later slices
- 26 low review findings in `protocol-review.json` (status `open`).
- Close codes 4400/4408/4413/4429 reconnect behaviour; rea-sync.v1 `ping` reply; `name_changed` vs
  `target_missing` for a missing rename target.

## From S4 (Hub DB v2, pairing, device auth) and its review fixes
- Client IP: by default only X-Forwarded-For from a peer in `REA_GW_TRUSTED_PROXIES`; CF-Connecting-IP only with
  `REA_GW_CLIENT_IP_HEADER=cf-connecting-ip` (otherwise a client could choose its own address through Caddy).
  Rate limits count IPv6 by /64. Production behind cloudflared needs both variables set (S18).
- Pairing: signature and timestamp are checked before the code hash; a wrong code still counts toward the
  5-failure limit (`403 bad_code`). Polls of one request need a fresh, strictly increasing signed `ts`
  (`409 replayed`), at least 1 s apart (`429 rate_limited`). Approve/deny of an expired request: `410 expired`.
  A claimed request whose device is still live gets the same `200 approved` again (re-served approval;
  amends pairing_flow step 5); `410 claimed` means the device is gone.
- Identity conflict also covers a core_id that belongs to a hub-core or hub-ssh machine.
- No step-up to close a window or deny a request (both reduce exposure). Password change is rate-limited and
  audited but needs no step-up (keeps /api/v1). Turning connectors off closes open windows and denies pending requests.
- `REA_HUB_NAME`, when set, wins at every start; `PUT settings {hub_name}` then answers `409 set_by_environment`.
- Device credentials: `x-rea-device*` headers and the Rea-Device, Signature, Ed25519 schemes; refused on browser
  routes. v2 owner routes refuse Bearer; /api/v1 still accepts it.
- `db backup` also writes `<file>.hub.key` (0600); a schema-2 DB without hub.key is refused. backup.sh/restore.sh
  must carry hub.key (S18). The Hub resets SIGINT/SIGQUIT at start so terminals get Ctrl+C under `nohup`.
- Notices for the sync bus: `devices::Notice::{Pairing, Device(id), Revoked(id), Machine(id), Hub}`.

## From S5 (bus, sync, leases, terminal v2) and its review fixes
- `workspace_ops::op_begin(st, op_id, actor, machine_id, kind, body, issued_at)` checks freshness itself; the op log
  is consulted first, so a replayed op_id gets the stored answer for as long as it is kept; a `running` row from an
  earlier process or older than 2 min answers `202 {status:'unknown'}`.
- New POST routes read bodies with `workspace_ops::read_body(headers, body, max)` after the session check (401 before
  the body is read; JSON 413 `too_large`). Global body limit 1.25 MiB + 64 KiB.
- Sync socket limits: 10 msg/s (burst 20), `subscribe` 5 then 1 per 2 s, 8 sockets per session, 64 total; over the
  cap the socket is accepted then closed 4429. Oversized sync (65 KiB) or v2 frames close 4413.
- Leases: `LeaseBook::announce(c, address, Some(epoch))`, `nudge(c)`, `CoreLeases::holds()`, `refused(ip)`;
  streams demote on the announced document while input and resize are gated on the current one. A REST take by a
  client with no stream is announced after 2 s and the PTY may reflow (measured 2420 ms). v1 client ids end in
  `v1v1v1` and are cleared by the next Hub process. Entries granted in the last 10 s survive pruning.
- Resize and fit are gated like input. Phones send `x-rea-client-class: phone`; an edit with `terminals:'end'` from
  a phone needs step-up (`403 reauth_required`).
- Routing: `identity_conflict` rows answer 409 `identity_conflict`; `pending_review`, `revoked` and unreviewed
  hub rows answer 409 `pending_review` (`RouteError::Held`). Held Hub-SSH lines are never bound (`SshUpsert::Held`).
- `ws::still_valid(st, headers, session_id, active)`: terminal input refreshes idle; the sync socket never does.
  Revocation closes sockets with 4401 on the 30 s re-check.
- Hub-SSH with an unreadable `rea.control` falls back to a Hub-only lease; the Hub container core refuses to decide.

## From S6 (connector) and its review fixes
- Before the welcome verifies, a close never deletes keys: pre-welcome 4403 stops as `revoked`/`revoked_unconfirmed`;
  4409/4426 before hello back off and retry. Keys are deleted only after a verified welcome, or on
  `{t:'revoked', sig}` signed over this handshake's device nonce (`auth::sign_revoked`/`verify_revoked`; new
  signed string). After the welcome `revoked` may be unsigned.
- Rotation: a 'next' key that authenticates is promoted right after the welcome, then rotate.done; the Hub must ack a
  re-offered key idempotently.
- `welcome.machine_id` must equal device.json's; otherwise 4401 `server_identity_changed`. No Hub requests before
  `hello.ack` (else 4400). Replays answer `ErrorBody::duplicate(original)`. `DocAssembler::clear` on
  `snapshot.begin` and link close. Pre-auth text capped at `CONNECTOR_PREAUTH_MAX_TEXT`.
- Close handling: 4401 three tries then `auth_required` (`credential_expired` stops at once); 4403 local revoke
  (after welcome); 404/4404 `server_disabled`, retry after 5 min; 4409 `identity_conflict` stops; 4426
  `update_needed` stops; others back off 1-60 s +-20%. Heartbeat: 45 s of silence = dead link.
- Ops past their deadline answer "outcome unknown" while they finish; an op_id replay gets the final result.
  `capabilities.view=false` sends no snapshot. Over-limit ops/messages close 4429; replies over 1 MiB `too_large`.
- CLI: JSON `{ok,...}` / `{ok:false,error:{code,message}}`; exit 0, 1, 2 (usage), `run` exits 3 when stopped for
  the user (systemd `RestartPreventExitStatus=3`). Access secret only via `--client-secret-stdin`.
- `sanitize`: ZWNJ (U+200C) is kept (Persian/Kurdish/Indic spelling); invisible characters otherwise stripped.
  `check_session` refuses reserved names in any case. The desktop keeps a verbatim copy (test-enforced).
- Not yet supported: pairing through Cloudflare Access (no Access headers on probe/pair).

## From S9 (desktop) and its review fixes
- `herdr-app ls` `control` per terminal: mine | theirs | unknown | switching | free. unknown/theirs watch.
  Free only in standalone mode or on a core that keeps no documents (`needs_update`); any unreadable lease watches
  (fail closed) after at most `LEASE_WAIT` 6 s.
- `terminal.take_control` is asynchronous in connected mode (`{pending:true}`): poll `ls` until `mine`. A paste
  while watching or switching returns an error and is never replayed.
- Connected mode needs policy.json `v` == 1 (integer) and `remote_access` true, file at most 256 KiB.
- The desktop only removes its own `rea.control` entry and never prunes. One RESIZE after an in-place promotion.

## From S7 (Hub connector link) and its review fixes
- The Hub re-reads the device row after the proof, before hello.ack/bind, on lost notices and every 30 s:
  revoked -> signed `revoked` + 4403; expired -> 4401 `credential_expired`; unknown -> 4401; connectors off -> 4404.
- Rebind of a revoked machine answers 409 `revoked`; revoked rows are never held, rebound or routed.
- Stream flow control: the Hub coalesces credit per stream (one `stream.credit` per 128 KiB); Hub outbound budget
  200 msg/s (burst 1000) for credit, resize and input; connector paces DATA at 2000 frames/s per session (burst 1000),
  under `limits::DATA_FRAMES_PER_SEC` / `DATA_FRAMES_BURST` (4000/s on the Hub). Input/resize over budget are
  dropped (no queue, no replay); S10 decides how to surface that.
- `limits::CONNECTOR_TERMINALS_MAX = 4096` per connector core; over it closes 4413 with audit `connector_limit`.
- Pre-auth: at most 64 unauthenticated sockets Hub-wide (503 `busy`), 4 KiB buffers/messages until the proof.
- Lease take/release and terminal start through a connector answer `202 {status:'unknown', op_id}` on timeout/loss.
- Connector audit adds `stream_opened` / `stream_closed` (own budget 64/min).

## From S16 (web UI)
- Settings absorbs admin.ts; `/admin` redirects. Single-owner only: no users or invitations built.
- Per-tab client ids: localStorage `rea.tabs.v1` holds random ids and markers only, so a duplicated tab observes
  instead of resuming the other tab's lease.
- Touch targets >= 44 px under `(max-width:760px)` or `(pointer:coarse)`; Playwright checks them with real touch contexts.
- Routes from later slices sit behind one HubApi/FilesService method each and show disabled/empty states on 404/405/501.

## From S15 (desktop Ecosystem settings)
- The page takes the host's `overlay.close` action while one of its questions is open (Esc closes the question, not Settings).
- Requests to the connector: return code `tls` for handshake/certificate failures and code the missing-CA-file error;
  let `probe` use device.json's `ca_file` (or expose `ca_file` in status.json's hub view).

## From S18 (migration and deployment)
- `compose.yaml` needs a project name (`REA_PROJECT` in .env, default `herdr-rea`) so a plain `docker compose`
  in another folder can never act on the live tile. `install.sh` refuses to build a tag whose version differs from
  `gateway/Cargo.toml` and refuses to rebuild an existing tag with another version label; `--no-build` starts an
  existing image. backup.sh/restore.sh carry hub.key; restore keeps the replaced DB/WAL/key as `*.replaced-<UTC>`.
- Proposed AR-7 (trusted-proxy boundary: local processes reaching 127.0.0.1:8792 could set CF-Connecting-IP).

## From S8 (workspace sync end to end) and its review fixes
- New connector error code `outcome_unknown`: an op past its deadline. The Hub maps it to `202 unknown` (a start first
  asks `terminal.find` once); no failure is stored for the op_id.
- Workspace ETag is `"<core_id>:<version>"` only for a live, editable document; read-only or cached answers add
  `:<live|cache>:<reason>`. A workspace is `editable:false` (`capability_disabled`) when the desktop's policy turns
  `layout_edit` or remote access off.
- The cache is served only when the machine is unreachable (offline, lost, timeout, core unavailable); it is deleted
  when `view` or `remote_access` is withdrawn, and not written while `view` is off.
- "Placed" means in a tree pane. Terminals found only in unknown tab/space fields are always detached, never ended.
  Side-effect closes (last pane/tab gone) use detach. Every `tab.move` needs an op_id and a fresh `issued_at`.
- A started terminal gets placement labels only where the fresh document holds it (`placed:false` otherwise).

## From S10 (cross-client control) and its review fixes
- The connector owns the lease arbiter for its desktop core: `lease.take`/`lease.release`, 30 s expiry, epochs
  strictly increasing, `rea.control` names the holder.
- Spike obs-1: a channel that loses control is refused input/resize at once but keeps sizing the PTY until the new
  holder does (at once if attached here, 2 s for a remote holder without a stream, 1.5 s back to the desktop).
  A holder whose socket closes keeps its core channel (read-only) until it returns, the lease moves, or it expires.
- Input or resize over the Hub's 200/s budget is dropped, never queued or replayed: counted as `input_dropped` in
  sync status, and the browser gets `{type:'error', code:'input_dropped'}` at most once a second per stream.
- `control` off: the view is disabled at once, every control stream is demoted (`released`), `lease.take` answers
  `capability_disabled`, and the clear of `rea.control` is retried every second until it lands.
- A second controller of the same client and session demotes the first (`taken`). Opening with the epoch a
  `lease.take` just returned is control with no extra write. New audit kinds `lease_kept` (`ok`/`handback`) and
  `lease_cleared control_off`.

## From S17 (Windows CI and packaging) and its review fixes
- New `ci-connector.yml` (Linux and windows-2022, harness with `--require-take`); blocking `cargo audit` for the
  connector and rea-protocol lockfiles; every action pinned by commit SHA; release-windows passes `VERSION` via env.
- The connector ships in the Linux deb/tar.gz (`/opt/herdr-rea`, `/usr/bin/herdr-rea-connector`) and beside
  `herdr-rea.exe` in the MSI/ZIP. Autostart writes plain (non-`\\?\`) paths; the systemd unit has
  `ConditionFileIsExecutable=`. The MSI has no uninstall action yet (documented manual step).
