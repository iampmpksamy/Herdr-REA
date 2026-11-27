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

## From S11 (agents and Needs You)
- Inbox items exist only for live terminals (a finished or lost terminal keeps its last report, with nothing to
  answer). `done` counts as unseen while `herdr.seen` (absent = 0) < turn.
- Item actions: `open` always; `mark_seen` only on `done` items (a blocked prompt or an error stays until the
  agent's own report changes, on the desktop as on the Hub, so Mark seen there changed nothing visible);
  `approve`/`deny` only for a blocked prompt of a connector core whose policy allows answers (remote access,
  `control`, `agent_answer`) and whose hello lists a matching adapter. Never an "Always" (`action:'always'` is 400).
- `Adapter` (hello) gains `kinds` (the 7501 blocked kinds it answers: permission, question, auth; omitted when
  empty); `versions` can only be `*` on herdr-core 0.1.22, which reports no program version (any other range
  never matches: fail closed). The registry is empty unless the connector is built with `--features
  test-adapters` (the fake agent `rea-fake-agent`: `y` approves, `n` denies).
- `agent.answer` at the connector: a prompt with no matching adapter answers `capability_disabled` (not
  `stale_prompt`); a prompt is answered at most once per connector process, whatever op_id or client asks
  again (`stale_prompt`). The holder check is the arbiter's `View::current`; the stream must be the asking
  client's own control stream on that terminal at that epoch, holding now (`Streams::answer_channel`).
- `POST /api/v2/inbox/{id}/answer`: the Hub writes on the newest stream that client (tab) opened on that
  terminal (none: `403 not_holder`); refusals before the send (stale_prompt, expired, capability_disabled,
  not_holder, machine_offline) store nothing; once sent the answer is kept for the op_id (a lost reply is
  `202 {status:'unknown'}`). An unknown or outdated item id is `409 stale_prompt`.
- The web answers only from the terminal view, on that tab's control stream (a Needs-you bar with Approve/Deny);
  the Agents page offers "Take control & answer", which takes the lease for the tab and opens the terminal.
- `agents.detect` runs the desktop's own login-shell check (src/remote_shell.rs `check`, the script the Hub
  runs for its machines), 5 s, cached 60 s; the shell is its own process group, ended on a timeout. Unknown is
  `null`, never `false`.

### S11 review round 1 (2026-11-27)
- One shell answers "installed" and runs the agent at the connector (TM-25): `terminal.start` of a registry
  agent is gated by the same check `agents.detect` answers with (`agents::installed`), and on Unix the core runs
  the agent inside the user's login and interactive shell (the desktop's and the Hub's `launch` wrapper:
  `sh -c <script> sh <argv...>`, the shell stays when the agent exits). When the shell answered, an agent is
  installed exactly when that shell found it (no longer "or on the connector's PATH"); a shell that did not
  answer falls back to the PATH (`true` or `null`), cached 15 s instead of 60 s. Concurrent checks share one
  shell run. Windows: the PATH/PATHEXT lookup and the registry argv as it is (no login shell).
- The hello's `agents` is informational (the Hub gates nothing on it): the cached check while fresh, else the
  PATH lookup with `null` for a program not on PATH.
- An agent start the connector refuses is audited `op_refused`/`invalid` with detail `terminal.start agent:
  unknown agent | one-word task | not installed` (budgeted kind; never the task). The Hub-owned start path now
  refuses a one-word task for an agent without a task flag too (`rea_protocol::wire_connector::task_is_one_word`,
  shared by both routes), and the Hub audits the agent starts it refuses itself (`terminal_start_refused`,
  detail `<op_id> <agent_id|-> <task flag | invalid request | unknown agent | one-word task>`).
- "Answered once" outlives the connector process: (core id, address, turn, status_ms) of each answered prompt is
  kept in `connector/answered.json` (0600, atomic, at most 1024), written before the key goes to the core; a
  record that cannot be written refuses the answer (`internal`, nothing sent). This replaces "at most once per
  connector process" above.
- Adapter matching fails closed on an unknown 7501 kind: a report with no kind is a `question`, `permission`,
  `question` and `auth` are themselves, any other word matches no adapter.
- Web: `POST /inbox/{id}/answer` shows "Sent" only for `200 {sent:true}`; `202 {status:'unknown'}` and a request
  that failed on the network show "Outcome unknown: look at the terminal before answering again" (never
  retried). `herdr.seen` is read as the Hub reads it (missing or not a decimal number = 0). The epoch of a take
  ("Take control & answer") is offered once to the next attach of that terminal, within 10 s, and never when
  the sync state shows another holder (or a release) at that epoch or later.
- Test helpers: `scripts/m08/answer-cmd.sh` (REA_ANSWER_CMD, needs `REA_ANSWER_CONNECTOR`, a connector built with
  `--features test-adapters`), `scripts/m08/pair-cmd.sh` (REA_PAIR_CMD, `REA_PAIR_CONNECTOR`) and
  `scripts/m08/neutral-shell.sh` (SHELL for a sandbox Hub); `web/e2e/run-m08.sh` uses the first two when their
  connector variable is set.

### S11 review round 2 (2026-11-27)
- The connector's login-shell check runs in its own session (`setsid`, no controlling terminal), not only its
  own process group: a connector started from a terminal otherwise saw the interactive shell stop on SIGTTIN
  and every check fall back to the PATH after 5 s. On a timeout the whole group (pgid = the shell's pid) is ended.
- `agent.answer` at the connector checks everything again after it claims the prompt, right before the key
  (prompt turn/status_ms, the arbiter's holder, the asking client's own control stream). A refusal there gives
  the claim back (round 3; round 2 kept it, which refused the prompt's legitimate answer later with an untrue
  "answered already"): no key went out, so the prompt can still be answered once. The claim is reserved
  in memory first and `answered.json` is written off the async workers (`spawn_blocking`, one write at a time).
  When the core link ended while the key was handed over the answer is `outcome_unknown` (the Hub: `202
  {status:'unknown'}`), audited `answer_sent`/`unknown`; never `{sent:true}`.
- Web: an answer error is "Not sent" only for a definite Hub refusal (a Hub JSON error code in `ANSWER_REFUSALS`:
  stale_prompt, not_holder, expired, capability_disabled, machine_offline, busy, rate_limited, invalid,
  bad_request, not_found, too_large, unauthenticated, csrf, identity_conflict; or `reauth_*`, `not_available`);
  anything else (a proxy's error page such as a 502 without a Hub error body, `internal`, `duplicate`) is
  "Outcome unknown: look at the terminal before answering again".

### S11 review round 3 (2026-11-27)
- **An answer is never written after its op deadline or after `agent_answer` is turned off.** The op carries its
  deadline (`OpCtx.deadline` = its start + `Op::timeout_ms`, when the link would tell the Hub `outcome_unknown`);
  the key is handed to the core no later than `answers::KEY_MARGIN` (3 s) before it, else `expired` with nothing
  written. Both terminal.get calls of an answer are bounded by that time (`call_with`, never the core's default
  15 s). The Hub waits the op timeout + 2 s, so a request may spend up to 5 s on its way to the connector before a
  late key could cross the Hub's `202 {status:'unknown'}`.
- The last checks also read the person's policy as it is now (`Answered::set_live`, set by the online session on
  each policy change and cleared when the session ends): remote access, `agent_answer` and `control` (the gate's
  own rule, `allowed_by`), else `capability_disabled`. Turning `agent_answer` off alone (control still on) changes
  neither the lease nor the streams, so this is what stops an answer already on its way. A policy that arrives
  while the session loop waits on another step (a snapshot, a document or status read, a key rotation step)
  reaches the answers at once too (`race` passes it on; the loop applies the rest when the step ends).
- A refusal after the claim and before the key (a core read that fails, a changed prompt, holder or stream, the
  policy, the deadline) gives the claim back (`Answered::release`: memory at once, `answered.json` rewritten in
  the background; a rewrite that fails leaves it claimed, the safe side). Only a key handed to the core keeps its
  claim, `outcome_unknown` included. A second answer while the first is still on its way gets `stale_prompt`
  ("answered already, or an answer to it is on its way").
- Evidence rule for GUI and browser suites that run a connector: they are given an explicit copy of a default
  build (`GUI_CONNECTOR`, `REA_PAIR_CONNECTOR`) checked to hold no test adapter (`grep -c -a
  rea-fake-agentpermission` = 0, with the test-adapters copy as the positive control); `connector/target/debug/
  herdr-rea-connector` holds whichever feature set cargo built last (`cargo test --features test-adapters` puts
  that build there).
