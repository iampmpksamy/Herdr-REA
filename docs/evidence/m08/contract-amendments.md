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

## From S12 (shared preferences)
- **Opt-ins.** A key syncs on a desktop only when `policy.sync.prefs` (the master switch) and its topic are on:
  `theme` = theme, appearance, colors; `fonts` = font, font_weight, font_weight_bold, font_ligatures, ui_font;
  `terminal` = terminal_line_height, terminal_cell_width, copy_on_select, pane_scrollbars, minimum_contrast
  (`rea_protocol::prefs::topic`). `favorites` is the Hub's own: kept in `prefs-applied.json` for the desktop's Shared
  preferences page (with `sync.prefs` on), never written into settings.json and never published by a connector (the
  Hub answers such a change `ok:false` with its value).
- **Values.** `null` means "not set" (the key is removed from settings.json; the desktop's default applies). A value
  equal to the desktop's own default (`appearance:"system"`, `colors:{}`, `font_ligatures:false`, line height, cell
  width and minimum contrast `1.0`, `copy_on_select`/`pane_scrollbars:true`) is the same preference as `null`
  (`prefs::normalize`/`same`; numbers compare as numbers), so the defaults the desktop writes out are never edits.
  Every value is checked per key (`prefs::check_value`: theme a file name or `{light, dark}` of them: 64 characters at
  most, any script (since review round 1; it was ASCII letters, digits, space, `_ - .` only), nothing `sanitize` strips,
  none of `/ \ : * ? " < > |`, no `..`, no leading or trailing dot or space, no DOS device name (the desktop reads
  `themes/<name>.json`), appearance system|light|dark, colors
  name → `#rrggbb[aa]` (256 at most), fonts 1-128 characters with nothing `sanitize` strips, weights 100-900 integers,
  booleans, line height/cell width 0.8-2, contrast 1-21, favorites ≤ 500 distinct space refs; 64 KiB at most). The
  Hub refuses a bad value with 422; a connector never writes or publishes one.
- **CAS.** Per key on `base_rev` (0 for a key never written). A write of the value the Hub already holds succeeds
  whatever its base (`ok:true`, the rev unchanged, nothing written or audited); otherwise a mismatch keeps the Hub's
  value: `{key, ok:false, rev, current}` (`current` is the Hub's value; `null` (not set) may arrive as no `current` at all:
  `PrefResult.current` is an `Option`, so readers take a missing one as `null`).
- **`PATCH /api/v2/prefs`** refuses the whole batch with `422 {error:{code:'invalid', message}, key}` for a key outside
  the allow-list (device-local ones included), a bad value, a key twice, no change or more than 14
  (`limits::PREFS_CHANGES_MAX`); nothing is written then. Its `op_id` is kept in `op_log` (a repeat gets the stored
  answer); no `issued_at` (prefs are not in the never-replayed list). Read through `read_body` after the session/CSRF
  check (256 KiB). Writes record `updated_by` `owner:<session8>` or `device:<dv_>`; audit `prefs_changed` (keys only;
  actor `owner` or `device:<dv_>` with its machine).
- **Sync bus.** Topic `prefs` events carry the preference itself as `value` (`null` allowed) and its `rev`; the web's
  sync model reads it so (S16 expected a `{value, rev}` wrapper; adopted here).
- **Connector link.** The Hub pushes `{t:'prefs'}` with every allow-listed key after hello.ack, on resume and after any
  change, to every link whose first message (hello.ack or hold) is out and whose machine the owner has reviewed (held
  links too: preferences are the owner's, not the machine's). A machine not reviewed yet (a newly paired desktop)
  gets no push until the review (the review pushes them), and its `prefs.local` is answered `ok:false` with the Hub's
  values, nothing stored (review round 1; a connector sends nothing before the Hub's first push of a session, so this
  is a defence). Pushes after a change go through each link's actor and read the preferences when they go out (one
  due at a time), so no link gets an older state after a newer one; the sync bus events of a change are published
  under the database lock of its commit, in commit order. `prefs.local` is answered while held too; more than 14
  changes is a protocol error (4400); over 5 a second (burst 20) closes 4429. A change the connector may not make (not
  a settings key, a bad value, a key twice) is answered `ok:false` with the Hub's current value and never stored. A
  database error while a `prefs.local` is applied (or the Hub's values are read for its answer) is never answered:
  the link closes 1001 `internal`, nothing is stored, and the connector sends its edits again next session (review
  round 2; `ok:false` would have listed conflicts that never happened). A held link whose machine is reviewed gets
  its first push right after its `hold` (review round 2: it used to wait for the next change anywhere). A
  `prefs.result` or `{t:'prefs'}` push that cannot be queued (4096 messages wait: the connector is not reading)
  closes the link 4408 `not reading`, as an unqueued `stream.close` does (review round 3: both were dropped
  silently, and a lost answer kept that key's send in flight on the connector for the rest of the session); the
  connector sends its edits again next session and gets the hello push. Refused changes are answered, not logged
  one by one: the Hub logs one summary line for the first message with refused changes and one line for the first
  message before the review, per link session (review round 3; it was one warning per refused change, about 70
  lines a second from one paired connector).
- **Review preview (S13).** The Hub learns no preferences of a machine before its review: `hello` carries none, the
  connector sends nothing before the Hub's first push of a session, and that push waits for the review. So the
  review preview's `prefs_differences` (MACHINE-REGISTRY "allow-listed preferences that differ from the Hub",
  design-final MIGRATION "differing prefs") has **no data source yet** (review round 3). S13 adds it; the
  recommended source: a connector message sent once per session while its machine is not reviewed (no push has
  come), `{t:'prefs.offer', values}` with the normalized values (`prefs::normalize`) of the keys this computer
  shares and `check_value` accepts, which the Hub keeps per machine (bounded like `prefs.local`, replaced by the
  next offer, deleted at the review or forget) and never applies, stores as preferences or fans out; the preview
  compares it with the Hub's values by `prefs::same`. Until then the preview cannot show them, and at the review a
  key this computer sets that the Hub does not hold is published from it with `base_rev` 0 (the first-sync rule)
  and reaches every sharing desktop without having been previewed; a key set differently on both sides is listed
  as a conflict on that desktop (never chosen silently). Open item 25 (g).
- **Connector behaviour.** settings.json is polled every 500 ms (length and mtime). A shared key whose value differs
  from the one last applied is a local edit, pending against that rev (one per key, the latest wins), and it is never
  overwritten: a Hub value is written only when the file still holds the value last applied (compare-before-write) and
  differs. First sync of a key: set here and absent on the Hub, it is published with `base_rev` 0; set differently on
  both, it becomes a listed conflict; not set here, the Hub's value applies. Pending edits go out only after the Hub's
  first `prefs` push of a session (answers that settle by equal values need no round trip); an edit in flight when
  the link drops is sent again next session (the CAS makes that safe). Turning a topic off drops its pending edits and
  conflicts (the applied rev is kept as the base for when it is turned on again; then the Hub's latest value applies
  unless the file changed meanwhile); so does a daemon start after `policy set` while it was stopped, and `prefs
  status`/`prefs resolve` show and resolve only shared keys (review round 1).
- **Connector behaviour, review round 1.** One send per key is in flight until its own `prefs.result` (a push that
  settles the edit does not end it; an edit made meanwhile waits and goes against the answer's rev). Within a session
  a pushed key whose rev is lower than one already heard for it (push or answer) is never applied. A Hub value that
  `check_value` refuses is never written or listed, wherever it comes from: a push, a refusal's `current` (no conflict;
  the send stays in flight for the session; audit `hub_protocol_error`/`ignored`), a conflict stored in
  `prefs-pending.json` (dropped on load); `write_settings` itself refuses such a value. A Hub value that could not be
  written (settings.json unreadable, invalid, or changing 3 times) is written once it can: on the next change of the
  file (the watcher's Settings runs a full reconcile, not only a scan) and every 2 s while the link is up. status.json
  gains `prefs_error` (why preferences wait) and `prefs_unsupported` (shared keys whose value here the Hub would refuse:
  not shared from this computer; an older edit of such a key waiting to go out, or its conflict, is dropped because the
  file no longer holds it); both are omitted when empty, and Settings › Ecosystem shows them. The file going back to
  the exact value an apply replaced within `PREFS_SETTLE_MS` (2 s) is listed as a conflict (server = the applied
  value), never published as an edit. Commands a session took and never handled (its dial or authentication failed)
  that still mean something offline (a policy, settings.json changed, `prefs resolve`) are handled by the daemon's
  wait instead of being dropped.
- **Connector behaviour, review round 2.** A `{t:'prefs'}` push keeps only allow-listed keys that have a rev and a
  value `check_value` accepts; everything else it names is dropped on arrival (TM-09: a Hub could otherwise grow the
  session's memory without limit and make every later reconcile warn once per key), with one `hub_protocol_error`
  /`ignored` audit line per push (detail `prefs <count>`) and one connector.log line per session; a `prefs.result`
  repeating a refused value for a key is reported once per key and message. The Hub's own pushes never name other
  keys (`prefs::state` filters them), so this only ever fires for a misbehaving Hub. A proven revocation also clears
  status.json's `pending_prefs`, `conflicts`, `prefs_error`, `prefs_unsupported` and `prefs_resolved`.
- **Files.** `prefs-pending.json` entries gain an optional `conflict:{server, server_rev}` (set when the Hub refused the
  edit; such an entry is not sent again until resolved); status.json `pending_prefs` counts the others and
  `conflicts` lists the conflicted ones. `forget` and a proven revocation delete `prefs-applied.json` and
  `prefs-pending.json` (revs belong to that Hub).
- **settings.json edits** change only the shared keys' own top-level members (`connector/src/settings_file.rs`): a value
  replaces its own span, a new key follows the last member with the same lead and indentation, a removed key takes its
  comma; every other byte (unknown keys, order, spelling of numbers, escapes) stays. The result must parse to the
  original plus exactly those changes. A file that is not one JSON object, names a changed key twice or is over 256 KiB
  is never edited (the error is logged; nothing pending is lost). The new file is prepared first (written, synced, its
  permissions set) beside the file; then the file is read again and the rename follows at once, or the edit is redone
  if the desktop wrote it meanwhile (3 attempts; review round 1: the comparison used to come before the slow write and
  sync). A settings.json kept as a symlink (a chain, a dangling last link) stays one: the target is replaced, as the
  desktop's own writer does (`src/persist.rs` `resolve_target`). A missing settings.json (a dangling last link
  included) is never created and never read as values: nothing is recorded, published or written until the desktop
  writes it (it does, with its defaults, whenever it loads its settings), and status.json `prefs_error` says
  "settings.json is missing; shared preferences wait until the desktop writes it" (review round 3: it was read as an
  empty object, so a briefly absent file, such as an editor renaming the original away before writing, published
  `null` for every shared key the Hub held, and the Hub's CAS took them; a missing file used to be created with the
  shared keys only). With nothing shared from this computer the file is not read at all (no `prefs_error`).
- **CLI.** `version` lists `features:["prefs"]` (the desktop's Use server / Use this computer buttons wait for it);
  `prefs status` → `{pending, conflicts, applied}`; `prefs resolve --key <k> --use server|local` (codes `usage`,
  `invalid`, `no_conflict`, `not_done`, `not_applied`, `changed`). With the daemon running the choice goes through the inbox
  (`{cmd:'prefs-resolve', key, use, id}`, `id` 16 hex) and the CLI waits for it (5 s at most); the daemon notes each
  such request's outcome in status.json `prefs_resolved:[{id, key, use, ok, code?, message?}]` (the 8 latest, omitted
  when empty), and the CLI answers with it as soon as it is there: `not_applied` (settings.json could not take the
  Hub's value; the daemon's reason as the message; the conflict stays) or `no_conflict` (review round 2: a refusal
  used to reach the person only as `not_done` after 5 s). `not_done` remains for a daemon that has not handled it
  within 5 s. Otherwise it is applied to the files under the daemon's lock (same codes), and a `local` choice is
  published at the next connection. `server` writes the Hub's value into
  settings.json and applies its rev, only while the file still holds the value the conflict lists as this
  computer's (compare-before-write; review round 3: a listing read while the daemon was stopped can be older than
  the file, and the newer edit was overwritten without ever being shown): otherwise nothing is written, the
  conflict stays and now lists the file's value (status.json and `prefs status` too, also on the CLI's own path),
  and the answer is `changed`. A `server` choice that wrote the file counts as an apply for the desktop's stale
  rewrite (see Residual risk). `local` publishes this computer's value again against the Hub's rev (a newer Hub
  change becomes a new conflict, never overwritten).
- **Connector audit** kinds: `prefs_applied` (keys; in the noisy budget, the Hub can trigger it), `prefs_published`
  (keys), `prefs_conflict` (`listed`, the key), `prefs_resolved` (`server`|`local`, the key). Never values.
- **Residual risk.** The desktop writes settings.json from its in-memory settings (zoom keys, its Settings page); a write
  in the few milliseconds between the connector's write and the desktop's reload puts the older value back. Until
  review round 1 the connector then published that older value as an ordinary edit (`base_rev` = the rev just
  applied, so the Hub took it): the remote change was undone on every sharing desktop with no conflict anywhere, a
  silent last-writer-wins (the earlier text here, "published, or listed as a conflict: visible, never silent", was
  wrong). Since round 1 the file going back to the exact value an apply replaced within `PREFS_SETTLE_MS` is listed as
  a conflict instead (the person chooses); since round 3 a "Use server" choice that wrote the file counts as such an
  apply too (it did not: the old value the person had just rejected was published at the new rev and reached every
  sharing desktop). What remains: a desktop write later than 2 s after the apply is taken as an
  edit made here, and a person who deliberately goes back to the old value within 2 s is asked once. A desktop that
  writes only the keys it changed (`src/settings.rs` `write_person`) would close it (src/ is frozen in S12).
- **Web.** Settings › Shared preferences lists every allow-listed key by topic (theme, fonts, terminal look, on the
  Hub) with its Hub value and rev and a typed editor (`web/src/app/core/prefs.ts`, the same checks as the crate; the
  Hub decides); a refused CAS shows "Changed elsewhere: the Hub now has … (rev N); yours is …" with **Use mine** (the
  same value against rev N: a newer change conflicts again) and **Keep server** (the edit is dropped). Font names use
  the crate's full `sanitize` stripped set (`isFontName`, review round 2; it had only the controls and bidi).
- **Desktop.** Settings › Ecosystem needs no change beyond error texts (`no_conflict`, `not_done`, `not_applied`,
  and since review round 3 `changed`; `not_applied` also names a missing file): its
  Use server / Use this computer buttons turn on when `version` lists `prefs`. `scripts/ecosystem.test.ts` (S15) now
  expects the real connector's `prefs resolve` (`no_conflict` on an empty home) and `features:["prefs"]`.
- **Test helpers.** `scripts/m08/prefs-cmd.sh` (REA_PREFS_CMD: sandbox device `<run>/dp`, `pair`, `policy`,
  `settings`, `write`, `status`, `stop`; `pair` writes the desktop's default settings.json first when there is none,
  since review round 3); `web/e2e/run-m08.sh` sets it when `REA_PREFS_CONNECTOR` (or
  `REA_PAIR_CONNECTOR`) is set and runs `m08-prefs` in its default list (after m08-pair; it skips without the helper,
  as in ci-web). `scripts/m08/s12-prefs-e2e.mjs` is the GUI suite (real desktop + connector, a second desktop device,
  sandbox Hub; sandbox root `.tools/m08/s12`, run `pf`, display 214). `connector/tests/common::start_with` starts the
  test daemon with a settings.json.

### S12 review round 1 (2026-11-27)
Fifteen verified findings (`docs/evidence/m08/s12/review.json`); the shapes above already include them. In short:
- **TM-11 at the connector.** No Hub value that `rea_protocol::prefs::check_value` refuses reaches settings.json by any
  route: pushes (as before), a refusal's `current` (never listed, so "Use server" has nothing to write; the send stays
  in flight for the session; audit `hub_protocol_error`/`ignored`), stored conflicts (dropped on load), and
  `write_settings` refuses such a value itself (`prefs resolve --use server` online and offline go through it).
- **Review gate (Hub).** Shared preferences start for a machine at the owner's review (design-final MIGRATION:
  "differing prefs" are part of the review preview, S13; the Hub has no data for that yet: see "Review preview
  (S13)" above and review round 3). Before it: no push, `prefs.local` answered `ok:false` with
  the Hub's values, nothing stored. `POST /api/v2/machines/{id}/review` pushes them to a live link.
- **Order.** Hub pushes go through each link's actor, after its hello.ack or hold, and read the preferences when they
  go out (`Cmd::Prefs`, one due at a time); sync bus events are published under the commit's database lock. The
  connector ignores, within a session, a pushed key older than one it already heard; the web's sync model ignores a
  `prefs` upsert whose rev is lower than the one it shows.
- **Connector.** One in-flight send per key until its own answer; Hub values that could not be written are written on
  the next settings.json change and retried every 2 s; the temp file is prepared before the last comparison and the
  rename; symlinked settings.json files stay links; values here the Hub would refuse are reported
  (`prefs_unsupported`) and drop the stale edit of their key; `prefs_error` in status.json; the daemon's start and the
  CLI follow the policy for pending edits; the desktop's stale rewrite right after an apply is listed, not published;
  commands a failed dial took (a `prefs resolve`, a policy, a settings change) are handled offline, not dropped
  (open item 25 (e)).
- **Theme names** may use any script (see Values); `web/src/app/core/prefs.ts` has the same rule (`isThemeName`).
- **Not changed:** `prefs.local` still answers a refused change with the Hub's value in `current` (the connector now
  checks it); `favorites` handling; the 422 shapes.

### S12 review round 2 (2026-11-27)
Eleven verified findings (`docs/evidence/m08/s12/review.json`, round `review-fix-2`); the shapes above include them:
- **Pushes are filtered on arrival** (TM-09/TM-11): only allow-listed keys with a rev and an accepted value are kept;
  one audit line per push, one log line per session (see "Connector behaviour, review round 2").
- **`prefs resolve` says why** with the daemon running: inbox `id`, status.json `prefs_resolved`, CLI `not_applied` /
  `no_conflict` with the daemon's message (see CLI). `Prefs::resolve` returns its code (`no_conflict`, `not_applied`).
- **Held links:** one rule; a reviewed, held link gets the hello-time push too (`link::after_first`).
- **Hub database errors** on `prefs.local` close the link 1001 `internal` instead of answering `ok:false`.
- **Revocation** clears the preference fields of status.json.
- **Web font names** use the full stripped set.
- **Tests:** `FakeCore::methods_since` is strict again (round 1 had dropped every `doc.get` of `rea.control` from it
  for all callers); tests that count the core's calls from right after going online wait for
  `Env::arbiter_settled` (the arbiter's start read, the hello snapshot's and, with `control` off, its first clear's,
  then two quiet ticks) before taking their window. The rest are new or sharper tests (op_id replay after a newer
  change, the 2 s retry tick with settings.json unchanged, a conflict made unshareable, the GUI defaults check).

### S12 review round 3 (2026-11-27)
Nine verified findings, all low (`docs/evidence/m08/s12/review.json`, round `review-fix-3`); the shapes above include
them:
- **"Use server" and the desktop's stale rewrite.** A `server` choice that wrote settings.json records the value it
  replaced like an apply does, so the desktop writing its in-memory settings (the zoom keys) before it reloads is
  listed again, never published at the rev just applied (see Residual risk).
- **"Use server" on an old listing.** The write compares against the value the conflict lists; a newer edit answers
  `changed` and is listed instead of overwritten (see CLI).
- **A missing settings.json** is no longer read as an empty object (every shared key reset to `null` and published),
  and the connector no longer creates it (see settings.json edits). `prefs-cmd.sh pair` and the S12 GUI suite's
  windowless second desktop now start from the desktop's own default file, as a real desktop has.
- **Hub link.** An unqueued `prefs.result` or push closes the link 4408 `not reading`; refused changes are logged
  once per link session (see Connector link). Not added: a connector-side deadline for an answer in flight (the
  Hub now ends the link instead of dropping one; a Hub that never answers would make the connector reconnect in a
  loop, which a deadline would not improve).
- **Review preview data source** recorded (see "Review preview (S13)"; open item 25 (g)).
- **Tests and evidence.** The S12 GUI suite now presses the desktop's own zoom keys (`app.zoom_in`/`zoom_out`, which
  rewrite settings.json from memory) in steady state, 0-150 ms after a web theme change and right after a "Use
  server" (check 8, after the byte check 6); check 3b says it edits settings.json by hand; check 3a compares the
  Hub's theme value and rev around the mixed batch and reads d's file half a second later.
  `review-2-runs.json` names the commands its development runs really ran (`--test prefs` only; the gateway run
  filtered on `prefs`, 141 filtered out).
