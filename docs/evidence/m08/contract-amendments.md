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
  detail `<op_id> <agent_id|-> <task flag | invalid request | unknown agent | one-word task>`). (The M07
  `POST /api/v1/terminals` did none of this, although ECOSYSTEM-SECURITY row 25 said it refused a leading `-`; it
  does since the S11-S14 integration review, below.)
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
  {status:'unknown'}`), audited `answer_sent`/`unknown`; never `{sent:true}`. Any other refusal at the connector
  is audited **`answer_refused`** (result = the refusal code, detail = the action, with the address; a noisy kind
  in the audit's budget, since a Hub can trigger it at will; recorded here by the S11-S14 integration review).
- Web: an answer error is "Not sent" only for a definite Hub refusal (a Hub JSON error code in `ANSWER_REFUSALS`:
  stale_prompt, not_holder, expired, capability_disabled, machine_offline, busy, rate_limited, invalid,
  bad_request, not_found, too_large, unauthenticated, csrf, identity_conflict; or `reauth_*`, `not_available`);
  anything else (a proxy's error page such as a 502 without a Hub error body, `internal`, `duplicate`) is
  "Outcome unknown: look at the terminal before answering again". (S11-S14 integration review: `csrf` was never
  a gateway code; the set now holds the change guard's and the route's real codes `bad_csrf`, `bad_origin`,
  `device_credential_refused`, `pending_review` and `gone` as well.)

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

## From S13 (machine import, duplicates, migration review)
- **Sightings** (`machine_sightings`, one row per (machine that lists it, alias)): from a reviewed, unheld connector
  link's `sightings` (snapshot) and `registry.sightings` answers, and from the Hub core's own `machine.list` lines whose
  core belongs to another route's machine (`seen_by` = the Hub container). Each message replaces that machine's set: rows
  of aliases it no longer lists go; a row whose core id changed is `new` again (status and link reset). An unreviewed
  machine's sightings are not kept. A `sightings` message over 1000 machines is a protocol error (4400; new malicious
  fixture `connector-c2h-sightings-too-many`). Cores list added machines with targets as `ssh://user@host:port`; the Hub
  takes that form as `user@host:port` (`hostkey::normalize_target`).
- **Classification** (`import::classify`): `certain` = the sighting's core id is a live row's current core id;
  `possible` = otherwise its host equals a live row's `hostname` or `core_name` (trimmed, case-insensitive); else `new`.
  Never by alias, target or IP. `ImportCandidate` gains `reason` (`same_core_id`|`same_hostname`), `state`, `last_seen`
  and `addable` (an ssh target the Hub can dial); `ImportPreview` gains `asked`/`answered`: the preview first asks every
  online, reviewed, unheld, view-sharing desktop for `registry.sightings` (5 s each, at once).
- **Import commit** (step-up) checks the whole batch first and refuses it with `422 {error, sighting_id}`, nothing done:
  `not_found`, `already_done` (not `new`), `invalid` (named twice, a target the Hub cannot dial, a bad name), `not_certain`
  (`link` of a non-`certain` sighting: a host name match is never enough), `already_known` (`add_to_hub` of a `certain`
  one: link it), `fingerprint_required`; since S13 review round 2 an `add_to_hub` item also names the candidate's
  `target` and `core_id` as the preview showed them (`invalid` without a target), and the batch is `409
  sighting_changed {error, sighting_id, target, core_id}` (what it names now; nothing done) when the sighting names
  another target or core by the commit. Then each item runs: `link` (status `linked`, `linked_machine`), `ignore`
  (hidden while listed), `add_to_hub` (as `POST /machines`, below, with the item's target and core; undone with `machine.rm`
  and `409 core_mismatch` when the Hub reaches another core there than the sighting names, e.g. a desktop's own hc
  session; an import outcome's error carries `{code, message}` only). Answer `{results:[{sighting_id, ok, machine_id?, error?:{code,
  message}}]}`. Audit `machine_imported` (`link|ignore|add_to_hub <sg> <alias>`).
- **Host keys (open item 12, TM-18).** New `POST /api/v2/machines/host-key {target}` (owner + CSRF, no step-up; POST, not
  GET, because it dials out) → `HostKeyPreview {target, host, port, known_as, key_type, fingerprint, keys, trust:
  trusted|unknown|changed, known, strict}`: `ssh -G` (with `-p` for `host:port`) names host, port, HostKeyAlias, the
  known_hosts files and StrictHostKeyChecking exactly as the core's own ssh reads them; `ssh-keyscan -T 5 -t
  ed25519,ecdsa,rsa` reads the offered keys; `ssh-keygen -F` what known_hosts holds (hashed lines too, `@revoked` never
  trusted). Fingerprints are OpenSSH's `SHA256:` + 43 base64; the key shown is the one ssh uses (S13 review: the
  best-ranked offered key known_hosts trusts, since ssh puts known algorithms first; with none trusted, ed25519 > ecdsa >
  rsa; `hostkey::shown_key`). At most 2 checks at once, 10 s per program. `host_key_fpr_confirmed` (add and import) is
  that `SHA256:` string; a boolean, a malformed or no value is `422 fingerprint_required`. At the add the keys are read
  again and the confirmed fingerprint must be the shown key's (`hostkey::check_confirmed`): another fingerprint is `409
  fingerprint_mismatch` (naming the shown key); a name known_hosts already holds another key for is `409
  host_key_changed` (never replaced or removed from the web); StrictHostKeyChecking `no`/`off`/`false` is `409
  host_key_checking_off`; a trusted key is left alone; an unknown one is appended to the first UserKnownHostsFile ssh
  names (folder 0700, file 0600, audited `host_key_trusted` with the name and fingerprint). Unreachable: `502
  unreachable`. S13 review round 2: an add that fails or is undone after that takes back exactly the line it appended
  (audited `host_key_untrusted`), except `alias_left` (the alias stays on the Hub core and needs the key; the message
  says it stays trusted); the confirmation and the add are one alias change, so no other add relies on a key that is
  taken back.
- **`POST /api/v2/machines {name?, target, host_key_fpr_confirmed}`** (step-up) answers the `Machine` view; the row stores
  the confirmed `host_key_fpr`. Core errors: `409 name_taken|already_added`, `502 unreachable` (the core's message, e.g.
  "Host key verification failed"), `422 hc_missing|incompatible|invalid`, `503 core_unavailable`. A core that is already
  a registry machine under another alias (the same server added with another spelling of its target), as its current
  core or in its history (S13 review: `holder_of_core`), is `409 already_known` and the new alias is removed again (one
  core, one name); a paired desktop's core is `409 identity_conflict` (removed again too); since S13 review round 2 a
  name the Hub core gave it that a live Hub-SSH row with another core has is `409 name_in_registry {machine_id,
  alias}` (removed again), unless that row waits for exactly this core (`identity_note core_id_changed:<core>`: the
  `alias_removed` recovery), which answers with that row, still held for the rebind, its `host_key_fpr` kept (a held
  row's fingerprint is never overwritten). Every such undo checks its
  `machine.rm`: a remove that fails is `502 alias_left {alias, cause}` (the alias stays on the Hub core and is held: the
  Hub does not use it until the owner reviews it), never "nothing was added". A name follows
  `ids::is_machine_alias`. The watcher is asked for a poll at once (bound without the 5 s wait).
- **Owner-added Hub-SSH machines are reviewed** (`POST /machines`, import `add_to_hub`): the step-up and the confirmed
  host key are the owner's acceptance (S5's rule). Deviation from conflict_and_offline ("a newly imported machine stays
  pending_review"): `pending_review` is for newly paired desktops and for forgotten cores that come back. **Awaiting the
  lead's decision** (S13 review finding 10, not approved yet): keep it, or hold import `add_to_hub` rows (and maybe
  `POST /machines` rows) in `pending_review` until `/review`. `machines::upsert_line(.., held)` already creates a row
  held for review, so the second option is a one-line change in `import::add_steps` plus the web notice.
- **Forget** (`DELETE /machines/{id}?confirm=forget`, step-up): `422 invalid` without the confirm, `422 not_allowed` for the
  Hub's own core; a Hub-SSH alias is removed from the Hub core first (`machine.rm`; `503 core_unavailable` / `502
  refused` change nothing). Then the tombstone (`deleted`), its workspace cache and the sightings its core reported are
  deleted, sightings linked to it are `new` again, its core history stays (that core comes back as `pending_review`); a
  connector link closes 1012 `machine forgotten`; the core leaves the watcher (terminals removed, workspace delete event).
  Answer `ForgetResult {machine_id, forgotten, alias_removed?, returns_on_connect}`. Forgotten rows answer `410 gone` on
  GET, PATCH (was 404), review, review-preview, rebind routes and forget; `workspace_cache` is never written for one.
- **A forgotten desktop comes back** (was 4409 `machine_forgotten` for ever): at `auth.proof`, a non-revoked device with no
  live machine gets its newest tombstone back as `pending_review` with the same id (device.json pins it), not reviewed,
  its core kept unless another live machine holds it now (then cleared, and the hello is 4409). Audit `machine_added …
  (forgotten, connected again)`. A paired device's tombstone is never pruned.
- **Tombstones** older than 30 days are removed with their core history, sightings and cache (checked with the 30 s link
  tick), except a connector row whose device is still paired.
- **Merge** = a stale record folded into the live machine: `{id}` is the stale record, `into` keeps its id, name, role,
  route and core; `{id}` is forgotten and its core ids move to `into`'s history (retired), its sightings are dropped,
  sightings linked to it are linked to `into`. Refused: into itself (`422 invalid`), the Hub's own core as `{id}` (`422
  not_allowed`), `{id}` routed now (a live link, a Hub-SSH line online or connecting: `409 source_online`), a connector
  `{id}` whose device is still paired (`409 device_active`: it would come back for review). CAS on `{id}`'s rev. A Hub-SSH
  `{id}`'s alias is removed from the Hub core first. `MergePreview {machine, into, allowed, refused?, cores_moved,
  alias_removed?, sightings_dropped, sightings_relinked}`. Audit `machine_merged`.
- **Review preview** (`ReviewPreview` adds `machine_id`, `source: live|none`, `note`, `read_only_reason`, `prefs_known`):
  a connector machine's spaces and live-terminal count come from what its link sent before the review (the last
  snapshot's `herdr-app` and terminals, kept in memory on the link for the preview only; nothing reaches the sync
  state); a Hub-SSH or Hub machine's are read through the Hub core (`doc.get`, `terminal.list` through the alias) without
  binding it. `duplicates`: live rows with the same core id (current or historical) or the same host name;
  `conflicting_space_names`: names (trimmed, case-insensitive) used by other machines' layouts (live, else cached).
- **`prefs.offer` (open item 25 (g)).** New connector message `{t:'prefs.offer', values:{key: value|null}}`, sent once a
  session right after the hello snapshot when this computer shares any key (normalized values of the shared keys;
  `null` = not set here; a value the Hub would refuse is left out; nothing when settings.json is missing or unreadable).
  The Hub: more than 14 keys is 4400, other keys or refused values are dropped, counted against the prefs budget (5/s,
  burst 20); kept on the link only while the machine is not reviewed, never applied, stored as a preference or fanned
  out, dropped at the review. `prefs_differences` compares it with the Hub's values by `prefs::same` (`{key, hub, here}`).
  Compatibility: a connector with S13 needs a Hub with S13 (an older Hub closes 4400 on the unknown message).
- **Hub-SSH identity** (found on the real core): herdr-core 0.1.22 refuses a line whose remote core changed (its state
  wiped, a reinstall): `machine.list` keeps the old `id`, state `unreachable`, why `a different core answers there
  ("<id>")`. The S5 hold (an alias answering with another id) therefore never fired; the Hub now reads that why
  (`machines::changed_core`) and holds the row (`identity_conflict`, `identity_note = core_id_changed:<id>`, never bound);
  its own core answering again ends the hold. **Rebind of a Hub-SSH row** (`import::rebind`, S13 review): every
  registry check first and read only (`machines::rebind_check`: `404`, `410 gone`, `409 not_held|identity_conflict|revoked`
  with the Hub core untouched); then the alias is added again on the Hub core (target and session from the core's
  `machine.list`, only with its host key still trusted, then `machine.rm` + `machine.add {target, name: alias,
  session}`; an add that fails after the remove is `502 alias_removed {alias, target, session, cause}`, saying how to add
  it again; another core answering is `409 core_mismatch` and the alias is removed again), then the registry rebind (old
  core retired, same machine id); should that still fail, the re-added alias is removed again (`409
  identity_conflict|revoked|gone|not_held`, "… removed from the Hub core again"). Adds and rebinds change aliases one
  at a time (one lock).
- **`POST /api/v2/machines/{id}/connect`** (CSRF, no step-up): Hub-SSH only (`422 invalid` otherwise), `409
  identity_conflict|pending_review` for held rows, `machine.connect` → `{machine_id, state, why}`.
- **Web.** Machines › Add SSH machine: Check host key → `SHA256:` fingerprint and a 4×4 grid (11 groups of 3, 5 of 2:
  `web/src/app/core/hostkey.ts`), trust text; the confirmation checkbox is disabled until a fingerprint is shown (and for a
  changed key), a new target hides it; the add names that fingerprint (only through `/api/v2`; a Hub without the
  host-key route cannot add from the web). Import: certain → "It is <machine>", possible/new → Add to the Hub (with the same host-key check) or Ignore,
  "Decide later" by default (nothing chosen for the owner), per-item results. Review shows spaces, live terminals,
  duplicates, shared space names and preference differences; merge shows the preview and its refusal. The page is
  zoneless and OnPush: dialog inputs update the dialog signal (an in-place `[(ngModel)]` mutation re-rendered late).
  S13 review: no M07 fallback any more (a Hub without the host-key route cannot add from the web); the Rebind dialog
  starts with the core id the machine waits for (`pending_core_id` of `GET /sync/status`, `HubApi.pendingCoreId`) and
  has its own text for a Hub-SSH machine.
- **Tests and helpers.** `gateway/tests/m08-machines.mjs` (gate 10, TM-18, open items 9 and 12) through
  `scripts/m08/s13-machines-e2e.sh suite|web|down` (the sshd fixture `rea-m06-s13` on 127.0.0.1:22313, isolated ssh
  wrappers in `.tools/m08/s13/ssh/{hub,desk,web}`, never ~/.ssh); `web/e2e/m08-machines.spec.ts` (needs
  `REA_SSH_TARGET`, optional `REA_SSH_FPR`; skips otherwise; in run-m08.sh's default list; since the S13 review also
  `REA_SSH_ISOLATED=1`, below).

### S13 review round 1 (2026-11-27)
- **Hub-SSH rebind** (finding 1): see the Hub-SSH identity bullet above. A refusal never changes the Hub core (before,
  the alias was removed and added again first, and a `409 identity_conflict` left a second alias of another machine's
  core behind). Tests: `machines::tests::rebind_check_refuses_before_anything_changes`,
  `import::tests::a_hub_ssh_rebind_never_leaves_a_second_alias_behind` (a scripted core), the `api_v2` router test (a
  rebind to a core another machine holds answers 409 without a core; rebind of a forgotten machine is 410), and
  `m08-machines.mjs` (after the rebind the Hub core lists exactly one name for the server).
- **Host keys** (finding 2): see the Host keys bullet above. Test
  `hostkey::tests::the_key_shown_and_confirmed_is_the_one_ssh_uses` (offered ed25519 new + ecdsa known: ecdsa shown as
  trusted and accepted, ed25519 refused).
- **Found on the real core**: herdr-core 0.1.22 refuses a second alias of a server it already has (`machine.add` of
  `fxalias`, an ssh config Host leading to the same `user@host:port`, answered `already_added`), so the same server
  added again under another spelling never reaches the Hub as a second alias (neither through `/api/v2` nor the M07
  route). The Hub's `already_known` undo is reached when the Hub core has no line for a core the registry knows (its
  alias was removed outside the Hub, or the core is in a machine's history): `m08-machines.mjs` removes `fx2` on the
  Hub core, adds the server as `fxk` (409 `already_known`, `fxk` removed again) and puts `fx2` back. The one-alias-per-core
  rule below stays as a guard for other cores and failed undos.
- **The watcher and alias changes** (findings 1, 4 and 5). An add being decided or a rebind's re-add marks an alias
  change (`Watch::alias_change`, an epoch): a `machine.list` read while one was under way makes no row of an alias no row
  has (the change may still remove it), keeps the Hub core's sightings and marks nothing `no_route`. When the Hub core
  lists one core under several aliases (another spelling added outside the owner's flow, e.g. the M07 route, or an undo
  that failed), only one is applied (the alias the core's row has, else the first by name): a row's alias no longer
  flips at every poll. An alias the Hub could not remove again (`alias_left`) is held: a row made of it waits in
  `pending_review`. Test `corewatch::tests::alias_changes_and_second_aliases_never_rewrite_the_registry`.
- **Cores in another machine's history** (finding 6): a Hub-SSH line whose core is bound retired to a live machine (a
  merge folded it in, a rebind left it) makes a new row in `pending_review` and leaves the binding; only once the owner
  accepts that row (its review preview lists the other machine as a same-core duplicate) does the core move to it. Add and
  import `add_to_hub` of such a core are `409 already_known`. Test
  `machines::tests::a_core_in_another_machines_history_comes_back_only_for_review`; `merge_plan`'s doc corrected.
- **Import dialog** (finding 8): every candidate starts at "Decide later" (a `certain` one was pre-set to link).
- **M07 machine routes** (finding 5): `POST /api/v1/machines` and `DELETE /api/v1/machines/{name}` are still mounted and
  need only the cookie, CSRF and Origin (no step-up, no confirmed host key, no tombstone, no audit). The web no longer
  calls them (`HubApi.addSshMachine` is v2 only). **Lead decision pending**: answer `410` pointing to `/api/v2` (design-final
  kept `/api/v1` "until S16 lands", and S16 has; `gateway/tests/ssh-e2e.mjs`, the M06 suite, still adds through v1), or
  route them through `add_to_hub_core`/forget with step-up and a fingerprint. Until then a v1 add of a second spelling no
  longer flips a row's alias (one alias per core, above); ssh's `StrictHostKeyChecking accept-new` would make a v1 add
  trust a new key silently (open item 26 (c)).
- **Browser tests and the person's known_hosts** (finding 9): `web/e2e/run-m08.sh` refuses (exit 2) when
  `REA_SSH_TARGET` is set unless the sandbox Hub process's own PATH (`/proc/<gw.pid>/environ`) leads to an ssh under
  `<repo>/.tools/m08` that names its own config there (`-F`) and whose `ssh -G` lists only known_hosts files there; it
  then sets `REA_SSH_ISOLATED=1`, without which `m08-machines.spec.ts` skips. (OpenSSH finds `~` through the passwd entry,
  so a sandbox `HOME` does not protect `~/.ssh/known_hosts`.)
- **Browser tests** (finding 12): `m08-machines.spec.ts` also covers merge refusals (a reachable record; the Hub's own
  core), forget through the dialog, the same server added again coming back for review (the review dialog's preview,
  Accept), and the import dialog (nothing picked, Apply off; the confirmation off until a host key is shown; only the
  picked candidate is sent with the shown fingerprint; per-item results), with the import preview and commit stubbed in
  the page and the Hub's real host-key route.
- **Unit tests never reach a core**: `State::for_tests` names a nonexistent `hc`, so a route that tried would answer 503
  instead of starting the `hc` on PATH.

### S13 review round 2 (2026-11-27)
- **Import `add_to_hub` is bound to what the owner checked** (finding 1): `ImportItem` gains `target` and `core_id`
  (the candidate's, as the preview showed them; `rea-protocol` `wire_sync`). The commit refuses `409 sighting_changed
  {sighting_id, target, core_id}` (the sighting's values now; nothing done) when a desktop's machine list changed the
  sighting's target (compared normalized) or core since the preview, and adds exactly the item's target expecting the
  item's core. The web sends both (`web/src/app/core/machine-import.ts`), and on `sighting_changed` reads the preview
  again and drops the host key and confirmation of every candidate whose target or core changed. Tests: the `api_v2`
  router test (`record_sightings` between preview and commit: target changed, core changed, 409; the current values
  pass the check), `m08-machines.mjs` (another target: 409, nothing done), `m08-machines.spec.ts` (409, the preview read
  again, the key checked again, the commit names the new target), `machine-import.spec.ts`.
- **An add never takes over another machine's name** (finding 2): `409 name_in_registry`, see the `POST /machines`
  bullet. The web says "Added." only for an online (or connecting) machine; a held one says what it waits for
  (`addedNotice`). Test `import::tests::an_add_never_takes_over_another_machines_name` (scripted core).
- **Forget and merge are alias changes** (finding 3): `DELETE /machines/{id}` and `POST /machines/{id}/merge` of a
  Hub-SSH machine take the alias-change lock and `Watch::alias_change` (`import::alias_work`) from before `machine.rm`
  until the record's route ended. A poll that still listed the alias then makes no row of it (before: a ghost
  `pending_review` card of an alias no longer on the Hub core, or, after a merge, a row taking the core from `into`'s
  history). During any alias change a line whose alias row has another core is left for a settled poll too (no
  `identity_conflict` naming a core an add removes again). Tests `corewatch::tests::a_forget_or_add_under_way_never_makes_a_ghost_row`
  and the router test (a forget and a merge with the Hub core down move the alias epoch).
- **The `alias_left` hold survives a restart** (finding 4): when an undo's `machine.rm` fails, a row is made of the
  alias at once, in `pending_review` (never bound or routed until accepted), when no live machine has its core
  (current or history) and no live Hub-SSH row has its name (otherwise the watcher's own rules keep it unused). Test:
  `import::tests::every_undone_add_leaves_the_hub_core_and_the_registry_as_they_were` (a fresh `State` over the same
  data directory, no hold in memory: its first poll keeps the row held, unrouted).
- **A failed add takes back the key it trusted** (finding 5): see the Host keys bullet. Tests
  `hostkey::tests::an_appended_line_is_taken_back_exactly`, `import::tests::a_failed_add_takes_back_the_key_it_trusted`,
  `m08-machines.mjs` (its last step: the fixture as a user it refuses, its key under a name of its own, `fxnouser` in
  the Hub's ssh config: the key is appended at the confirmation, the add fails, known_hosts byte for byte as before).
- **Pure host-key decisions** (finding 8): `hostkey::preview_of` and `hostkey::confirm_plan` hold what `preview` and
  `confirm` decide once ssh, ssh-keyscan and ssh-keygen ran; `hostkey::tests::the_preview_shows_the_key_the_confirmation_takes`
  covers a machine with a new ed25519 key and a trusted ecdsa key (the preview shows ecdsa as trusted, that fingerprint
  passes the confirmation, ed25519 is a mismatch).
- **Rebind's host-key gate** (finding 9): `hostkey::still_trusted` (pure): trusted only; a changed key `409
  host_key_changed`; a key known_hosts no longer holds `409 host_key_not_trusted` (new code: a rebind never adds a
  key; before it answered `host_key_changed` with an empty `known`); checking off `409 host_key_checking_off`. Tested in
  the hostkey unit test and end to end in `m08-machines.mjs` (the fixture's first key put back, its core wiped, then its
  key rotated: the rebind to the core it waits for is 409 `host_key_changed`, `fx2` stays the Hub core's only name,
  known_hosts unchanged).
- **Browser tests and the person's known_hosts** (finding 6): `web/e2e/run-m08.sh` checks that the process in
  `<run>`'s `gw.pid` holds the LISTEN socket on `127.0.0.1:<port>` (`/proc/net/tcp` and its fds) and runs `ssh -G -p
  <port> -- <user>@<host>` of `REA_SSH_TARGET` itself (a `Host` block of the target naming another known_hosts file is
  refused). `REA_SSH_CHECK_ONLY=1` runs only the check.
- **Fixture cleanup** (finding 10): `scripts/m08/s13-machines-e2e.sh suite|web` run `down` from an EXIT/INT/TERM trap
  (`REA_S13_KEEP_FIXTURE=1` keeps the fixture for a next step) and no longer `exec`; `down` removes a
  `.tools/ssh-test/config` that `up` created (no backup existed).

## From S14 (Files and Git on owning machines)
- **Connector files** (`connector/src/files/`, open item 4's last part): a root is named by its id in `policy.roots`
  and canonicalized for every op (an unknown id: `404 not_found` "no such shared folder on this machine", one answer;
  a root that is gone: `404`). The gate's lexical rules are checked once more inside (`files::lexical`, whoever calls
  it). **Linux**: every path is resolved from the root's descriptor with `openat2(RESOLVE_BENEATH |
  RESOLVE_NO_MAGICLINKS)` (atomic: a folder swapped for a link while an op runs cannot carry it outside, TM-19's race);
  where openat2 answers ENOSYS or EPERM (Linux < 5.6, a seccomp filter) every component is opened with `O_NOFOLLOW`
  (every link refused, stricter). Reads follow a link only while it stays inside (a link out, absolute or with `..`:
  `422 invalid` "refused: the path leads outside this shared folder", nothing read); writes act on (parent
  descriptor, name) with the `*at` calls, and **a final link is refused for every write op** (create, mkdir and
  uploads never open an existing name; rename, move, duplicate and trash of a link itself are refused too: "a link is
  never written through or changed from the Hub"). Never overwrite: `O_CREAT|O_EXCL|O_NOFOLLOW`, `mkdirat`,
  `renameat2(RENAME_NOREPLACE)` (on a file system without it: link + unlink for a file, a folder refused); an existing
  name is `422 invalid` "<name> already exists; nothing was overwritten" (no new error code). `rename` keeps the
  folder (`invalid` otherwise: use `move`); a folder never moves into itself. Duplicate: "<base> copy<ext>", then
  "copy N" (folders keep their whole name, as the desktop's Files does); a folder of up to 10,000 entries, 1 GiB and
  depth 64 (`413 too_large` before anything is written), links copied as links, pipes, sockets and devices left out.
  **Trash**: the freedesktop.org specification implemented here (not the `trash` 5 crate the design named: no new
  crate family, and the moves are race-free `*at` calls): the home trash (`$XDG_DATA_HOME/Trash`, default
  `~/.local/share/Trash`) when it is on the entry's file system, else `$top/.Trash/$uid` (a sticky folder) or
  `$top/.Trash-$uid`; the `.trashinfo` is written first with `O_EXCL` (Path percent-encoded, DeletionDate local time),
  then `renameat2` NOREPLACE; a second entry of the same name is `<name>.2`; no trash that can take it: `500
  internal` "nothing was deleted" (never a permanent delete). **Windows** (`files/windows.rs`, compile-checked here
  only): canonicalize-then-prefix (case-insensitive), reads checked again on the opened handle's final path
  (`GetFinalPathNameByHandleW`), a final reparse point refused for writes, `MoveFileExW` without
  `MOVEFILE_REPLACE_EXISTING`, the Recycle Bin only on a drive where `SHQueryRecycleBinW` answers
  (`FOF_ALLOWUNDO|FOF_WANTNUKEWARNING`). New windows-sys features `Win32_Storage_FileSystem`, `Win32_UI_Shell`; new
  Linux dependency `rustix` 1.1.6 (fs, process), already in Cargo.lock through tempfile and zbus (no new package).
- **Files results** (raw JSON, as S3 left them): `list {path, entries:[{name, kind: folder|file|link|other, size,
  mtime_ms}], truncated, skipped}` (folders first, then by name case-insensitively; non-UTF-8 names skipped and
  counted; at most 5,000 entries and ~900 KiB); `stat {path, kind, size, mtime_ms}`; `preview {path, size, mtime_ms,
  binary, truncated, text|null}` (1 MiB read; binary = a NUL in the first 8 KiB; the text is cut at a character
  boundary until the reply fits); `read_chunk {path, size, mtime_ms, offset, data, eof}` (256 KiB, base64url without
  padding; a file over 100 MiB `413 too_large`); `mkdir|create {path}`; `rename|move|duplicate {path, from}`; `trash
  {path, trashed:true}`; `write_begin {path, transfer, max, chunk}` (the connector issues `tr_` + 32 hex; a hidden
  `.<name>.rea-upload-<transfer>` beside the target, `O_EXCL`; the target name must be free); `write_chunk {path,
  transfer, written}` (in order: `offset` must equal the bytes written, else `invalid`; over 25 MiB the upload is
  dropped, `413`); `write_finish {path, size}` (fsync, then `renameat2` NOREPLACE into the name: a name taken
  meanwhile is `invalid` and the temporary file is removed); `write_abort {path, aborted:true}`. An upload is bound to
  (root, path, client_id): another client's chunk is `404 not_found`; 8 at once (`429 busy`), 10 minutes idle; they
  are dropped with their temporary files when `files` is turned off, the roots change or remote access goes off.
- **Upload data** is base64url without padding; the crate's size check is now exact: at most
  `(TRANSFER_CHUNK * 4).div_ceil(3)` = 349,526 characters (it allowed 349,528, i.e. 262,146 bytes); the Hub decodes a
  chunk and refuses one over 256 KiB with `413` before anything is sent.
- **Connector git** (`connector/src/git.rs`): `git -C <canonical root> -c core.fsmonitor=false -c core.pager=cat -c
  diff.external= -c core.quotePath=false -c color.ui=false --no-pager --literal-pathspecs <subcommand>` (client paths
  after `--`, literal: no glob, no `:(magic)`), every `GIT_*` variable of the connector's environment removed, then
  `GIT_CEILING_DIRECTORIES=<canonical parent of the root>`, `GIT_TERMINAL_PROMPT=0`, `GIT_EDITOR=true`,
  `GIT_SEQUENCE_EDITOR=true`, `GIT_PAGER=cat`, `LC_ALL=C`, and `GIT_OPTIONAL_LOCKS=0` for reads; stdin closed; its own
  process group, ended at 45 s (a read then answers `internal`, a write `outcome_unknown`: it may have happened);
  stdout capped at 8 MiB (both pipes read in their own tasks; at the cap git and its group are ended at once and the
  answer says `truncated`). **Every op first requires `git rev-parse --is-inside-work-tree` = `true`** (outside a work tree
  `git diff` acts as `diff --no-index` on the paths it is given): otherwise `404 not_found` "this shared folder is not a
  git repository (a repository around it is not used)". Results: `status {branch, oid, upstream, ahead, behind,
  files:[{path, index, worktree, unmerged?, from?}], truncated}` (porcelain v2 `-z`, `u ` records as `unmerged:true`, at
  most 5,000); `diff {path, staged, diff, truncated}` (`--no-color --no-ext-diff --no-textconv [--cached]`, cut to fit);
  `stage {staged}` / `unstage {unstaged}` (1 to 256 paths; `restore --staged`, or `rm --cached -r` on an unborn HEAD);
  `commit {commit}` (the message trimmed and non-empty, 4 KiB or less; `commit -q -m`; the repository's own hooks run as
  configured; never pushes); `branch {current, branches:[{name, current, upstream, head}], truncated}`; `worktree_list
  {worktrees:[{path, head, branch, bare, detached, locked, prunable}]}`; `worktree_add {path, branch}`: the folder is
  `<settings.json worktrees.directory, default ~/.herdr/worktrees>/<root folder name>/<name>` (the desktop's worktree
  convention, defaults/mods/worktree), made only when it lies under the policy's `roots` or `start_roots` (else `403
  capability_disabled`: every folder a client makes stays under the policy), never over an existing folder; with
  `base` a new branch `name` at `base` (an existing branch is `invalid`), without it the existing branch, else a new
  one at HEAD.
- **Connector audit**: `file_write` (detail `files.<op>`; an upload's begin, finish and abort, not each chunk) and
  `git_write` (`git.<op>`), result `ok` or the error code, `path_class: in_root`; a confinement refusal is `op_refused`
  with `path_class: refused` (the noisy budget). Never a path, a name, a content or a commit message. (Both kinds were
  unbudgeted until the S11-S14 integration review: see its "Connector audit budget".)
- **Hub routes** (`gateway/src/files_v2.rs`, under `/api/v2/machines/{id}`; client_sync_api FILES AND GIT): `GET
  files/roots` → `{roots:[{id, label}], files, git, route}` (a desktop's local paths stay on the Hub; `files`/`git` are
  its policy's); `GET files/list|stat|preview?root&path`; `GET files/download?root&path` (the chunks streamed in order,
  `Content-Disposition: attachment` with an ASCII and a UTF-8 name, `Content-Length`, `no-store`, `nosniff`; a file that
  changes size or mtime while it is read ends the stream, never a mixed file; a busy link is waited out); `POST
  files/change {op_id, issued_at, op: mkdir|create|rename|move|duplicate|trash, root, path, to?}`; `POST files/upload
  {op_id, issued_at, step: begin|chunk|finish|abort, root, path, transfer?, offset?, data?}` (512 KiB body; every step
  its own op_id); `GET git/status?root`, `git/diff?root&path&staged`, **`git/branches?root`** (new: the crate's
  `git.branch`), `git/worktrees?root`; `POST git/stage|unstage {op_id, issued_at, root, paths}`, `git/commit {op_id,
  issued_at, root, message}`, `git/worktrees {op_id, issued_at, root, name, base?}`. Every POST passes the change guard
  and the op log (a repeat of an op_id gets its stored answer and never runs again; a lost or late reply is `202
  {status:'unknown', op_id}`, never retried); paths follow the crate's `check_path` on every route (`422 invalid`,
  nothing sent). Hub audit `file_changed` / `git_changed`, detail `<op_id> <op> <status>` (no path, no message).
- **Hub-core and Hub-SSH machines** keep the M07 scripts through `machine.exec` (`on: <alias>`): roots are that
  machine's `REA_GW_ROOTS` entries, id `m07-` + 16 hex of sha256("<alias or empty>\n<path>"), label the path; change
  ops map to the desktop's REMOTE script (mkdir → new-folder, create → new-file, trash → delete; the root itself is
  refused); its refusals are `422 refused` with the script's message, a root that is no repository `404 not_found`;
  `upload`, `download`, `git/branches` and `POST git/worktrees` are `501 not_available` there; a diff needs a path.
- **M07 git hardening** (`gateway/src/workspace.rs` `GIT`, also behind the `/api/v1/git/*` routes): a fixed `sh`
  wrapper resolves the root physically, unsets every `GIT_*` variable, sets `GIT_CEILING_DIRECTORIES=<physical parent>`,
  no prompt, editor or pager, `LC_ALL=C`, `GIT_OPTIONAL_LOCKS=0` for reads, requires a work tree (exit 3 "not a git
  repository (a repository around the workspace folder is not used)"), then `exec git -C <root> -c core.fsmonitor=false
  -c core.pager=cat -c diff.external= -c core.quotePath=false -c color.ui=false --no-pager --literal-pathspecs`; diffs add
  `--no-textconv` (with `--no-ext-diff`); commits `-q`; porcelain v2 `u ` records were already there. **Changed for
  v1 too**: a workspace root inside a larger repository no longer shows that repository, and a v1 stage path is
  literal (a glob no longer matches several files).
- **Web** (`web/src/app/core/files.ts`, `ui/panels.ts`): /api/v2 for every machine (the M07 v1 fallback is gone: a
  Hub without the S14 routes shows "not available through this Hub yet"). `FsRoot {key, label, machineId, root, files,
  git, transfers}`; the UI's change names map to the Hub's (new-file → create, new-folder → mkdir, delete → trash);
  every change is sent once with its own op_id; a 202, a request lost on the network or an error without a Hub refusal
  (a proxy's page, `internal`, `unknown`, a `duplicate` without its answer) is "The outcome is unknown: refresh and look
  before you try again", never retried; the Commit button is disabled while a commit is under way and keeps the message
  when its outcome is unknown. Files: Upload (desktops: 25 MiB in 256 KiB base64url chunks, aborted on a failure) and a
  Download link (same origin, the session cookie); new names checked by the crate's rules (`badName`: device names,
  `:`, a trailing dot or space); "Files/Git are turned off on <machine>" when its policy says so. `panelKey` adds
  files/git and the root ids, so the panels reload when the desktop's owner changes them; the panel header keeps clear
  of the space page's close button.
- **Tests and helpers**: `connector/tests/files.rs` (TM-19 Linux: traversal, links in a parent and at the end, a
  swapper thread racing 3,000 rounds of reads/lists/creates, a root inside a larger repository, textconv/external
  diff/pathspec magic never run, never overwrite, trash, uploads and downloads; through the link `files`/`git` off is
  `capability_disabled` and a commit's op_id replay is `duplicate` with the first answer, one commit; the audit);
  `files::linux::tests::the_fallback_walk_follows_no_link`; gateway `files_v2::tests` (a test link: reads, refusals
  that never leave the Hub, commit never replayed or retried, CSRF, stale `issued_at`, uploads and a streamed download)
  and `workspace::tests::the_git_wrapper_uses_only_the_root_itself_without_textconv_or_external_diff` (renamed in review round 1);
  `gateway/tests/m08-files.mjs` (gate 23: the Hub core, the sandbox desktop with the real connector, and with
  `REA_S14_SSH_*` a Hub-SSH machine on the sshd fixture); `web/e2e/m08-files.spec.ts` with `scripts/m08/files-cmd.sh`
  (`REA_FILES_CMD`; `run-m08.sh` sets it from `REA_FILES_CONNECTOR` or `REA_PAIR_CONNECTOR` and runs `m08-files` in
  its default list after `m08-prefs`; it skips without it); `web/src/app/core/files.spec.ts`.

### S14 review round 1 (2026-11-27)
(Superseded in part by round 2 below: the `.git` rule alone did not keep a client out of a git directory without a
`.git` name, such as a `.bare` or `proj.git` repository, or behind an in-root link `g -> .git`; nor did it stop a
client from building a bare repository; and the repository was found again by every git run.)
- **No write names `.git`** (TM-19, TM-09/TM-11; `rea_protocol::paths::check_write_path`, `is_git_dir_name`): a
  write's paths (files `mkdir`, `create`, `rename`/`move` and their `to`, `duplicate`, `trash`, the upload steps) are
  refused when any component is git's own folder: `.git` compared ASCII case-insensitively, with the code points HFS+
  ignores (U+200C..200F, U+202A..202E, U+206A..206F, U+FEFF) removed and trailing dots and spaces dropped, or the NTFS
  short name `git~1` (git's `is_hfs_dotgit`/`is_ntfs_dotgit`). The answer is `422 invalid` "refused: '.git' is git's
  own folder: nothing in it is created, changed, moved or deleted from the Hub"; the connector audits it as
  `op_refused` with `path_class: refused`. Applied in `files::run_with` (connector), `files_v2` for every machine
  before anything is sent (`files/change` path and `to`, `files/upload` path), the M07 `workspace::change` (Hub-core and
  Hub-SSH machines, so also `/api/v1/files/change`), and the web (`badName` refuses the name, `FilesService.change` and
  `upload` refuse such a path before sending). Reads (list, stat, preview, download) may still name it. Why: git trusts
  whatever `.git` holds; a planted `[filter "x"] clean = <cmd>` with an uploaded `.gitattributes` ran `<cmd>` on
  `git.stage`, and an uploaded `.git` file (`gitdir: <elsewhere>`) made a root act on a repository outside every
  root; neither `--no-textconv` nor the fixed `-c` options cover filter drivers, `gpg.program` or `core.worktree`.
  The person's own configured programs (hooks, filter drivers such as git-lfs) still run as they would for them.
- **The repository must be the root itself** (connector `git::repo_is_root`, the M07 `GIT` wrapper): every git op first
  runs `rev-parse --is-inside-work-tree --show-toplevel --absolute-git-dir --git-common-dir` and requires a work tree
  whose top level (canonical) is the root, and either `<root>/.git` a real folder (not a link) that is the git dir, or
  `<root>/.git` a real file (a linked worktree, a submodule) whose git dir and common dir both lie under the policy's
  `roots` or `start_roots` (the M07 wrapper: under that machine's `REA_GW_ROOTS` entries, passed to it as `$3` = their
  count, then the paths); else `404 not_found` "not a git repository". This also closes the
  `GIT_CEILING_DIRECTORIES` gap when the root's parent path holds the separator (':' on Unix, ';' on Windows: git
  splits there and walked up into the larger repository) and refuses a `core.worktree` elsewhere. **Changed**: a root
  that is a linked worktree or submodule works only when its repository lies under the policy's folders (on Hub-owned
  machines: under that machine's workspace roots); a root whose `.git` is a symlink is "not a git repository".
- **Uploads follow the live policy** (connector `files::Transfers`): a transfer records its root's canonical folder
  and its folder's components; `write_chunk`, `write_finish` and `write_abort` check them against the policy in force
  (the root still in `policy.roots`, at the same canonical folder, and the upload's folder still that folder beneath
  it: Linux compares the device and inode of the folder resolved again from the root with the held descriptor's;
  Windows the canonical paths) and otherwise drop the upload with its temporary file: `404 not_found` "no such upload
  (its shared folder is no longer shared here, or its folder moved); it was dropped". `Transfers::policy_changed(old,
  new)` ends every upload when remote access or Files goes off or the roots change, and is called for every policy
  change: online (`on_control`), offline (the daemon's core-wait loop and `wait`), and when a session re-reads
  policy.json (at its start and at hello). A `clear()` bumps a generation: a chunk that held its transfer during the
  clear never puts it back (its temporary file removed, `not_found`). The daemon clears them when it stops (and
  `Drop for Transfers`), and keeps a journal `connector/uploads.json` (the temporary files under way, rewritten at
  every begin and end): at the next start, files it names whose name is an upload temporary file
  (`.<name>.rea-upload-tr_<hex>` or `.rea-upload-tr_<hex>`) and that are regular files (not links) are removed (a crash,
  SIGKILL).
- **Hub-owned machines: a write whose outcome is unknown is `202 {status:'unknown', op_id}`** (`files_v2::hub_write_err`;
  stored in the op log, never retried): the Hub core's `Unavailable` (also returned after the request was sent: no
  reply, lost the core), and a script the core ended at its time limit (`ExecResult.timed_out`) or a signal (`code`
  null) (`workspace::OutcomeUnknown`), for `files/change`, `git/stage`/`unstage` (every path of the loop) and
  `git/commit`. `503 machine_offline` "nothing was queued" only for the core's own error kinds `unavailable`,
  `machine_unknown`, `needs_update` (as `workspace_ops` since S9). A commit that ran but whose `rev-parse --short HEAD`
  failed is `200 {commit: null}` (it happened; also `/api/v1/git/commit`). Reads that time out are `504 unknown` "The
  machine did not answer in time". `workspace::exec` keeps its `(code, stdout, stderr)` shape (code -1 for a time-out
  or a signal); `exec_full`/`exec_result` give `timed_out`. The workspace scripts take any `import::CoreCalls` (an
  `Arc<T>` impl added) so the tests script a core.
- **Hub-owned machines, result shapes** (documentation; open item 27 (e)): `GET files/stat` is `501 not_available`
  there too (with upload, download, `git/branches` and `POST git/worktrees`); `files/list` entries are `{name, kind,
  size}` (no `mtime_ms`), and `files/preview` is `{path, binary, truncated, text}` (no `size`, no `mtime_ms`); a diff
  needs a path. The web treats `mtime_ms` as optional.
- **Windows files** (compile-checked only; S17 runs them): the folder a write acts in is pinned: opened with
  `FILE_FLAG_OPEN_REPARSE_POINT | FILE_FLAG_BACKUP_SEMANTICS` and without `FILE_SHARE_DELETE` (it cannot be renamed,
  moved, deleted or swapped for a junction while the op runs) and its handle's final path checked inside the root just
  before the write; what a write creates (`create`, `mkdir`, an upload's temporary file, a duplicate's files and
  folders) is opened without following a reparse point (`create_new` with `FILE_FLAG_OPEN_REPARSE_POINT`) and its final
  path checked inside, else deleted again through its own handle (`FileDispositionInfo`) and refused; a duplicate's
  sources are opened without following a final reparse point and checked inside; `write_finish` pins the folder, checks
  it is the one the upload began in and still holds the temporary file, then moves it without replace. Residual risks
  (open item 27 (a)): a rename of an *ancestor* of the pinned folder during an op (Windows refuses to rename a folder
  while a handle inside it is open, relied on but not tested here), and an item too large for the Recycle Bin, for
  which the shell asks the desktop's person "permanently delete?" (`FOF_WANTNUKEWARNING`: nothing is deleted unless
  they answer yes; while nobody answers, the op's thread waits and the Hub reports `202 unknown`). The planned fix is
  `IFileOperation` with `FOFX_RECYCLEONDELETE | FOF_NO_UI` and a progress sink whose `PreDeleteItem` fails without
  `TSF_DELETE_RECYCLE_IF_POSSIBLE`, with an over-size test, on S17's runner.
- **The fallback walk** (Linux without openat2) answers a link opened as a folder as the link it is (`ELOOP`:
  `422 invalid` "refused: the path goes through a link that is not followed here", audited `path_class: refused`), not
  ENOTDIR "a part of the path is not a folder" (found by the extended race test).
- **Git status replies** stay within the reply budget (~900 KiB): entries are counted against it as `list_reply` does
  (then `truncated`), so 5,000 long untracked paths no longer turn the reply into `413 too_large`; exactly 5,000 short
  paths are complete (`truncated: false`).
- **Tests**: protocol `paths::tests::writes_never_name_the_git_folder`; connector `git::tests::{a_status_of_long_paths_
  fits_the_reply, the_repository_must_be_the_root_itself}`, `tests/files.rs` `git_folder_writes_are_refused_so_no_filter_
  can_be_installed` (with the positive control: the same config planted locally runs the filter),
  `a_gitdir_file_or_a_separator_in_the_parent_never_reaches_another_repository` (controls: plain git follows the gitdir
  file and splits the ceiling at ':'; a root whose own repository sets `core.worktree` to the folder around it is
  refused; a linked worktree works only with its repository shared),
  `an_upload_ends_when_its_folder_stops_being_shared_or_moves`, `upload_temporary_files_never_outlive_the_connector`
  (Drop, the journal sweep), `an_upload_ends_when_its_folder_stops_being_shared_offline_and_with_the_connector`
  (through the link: the roots change while the link is down; restart), the race test now runs rename, move,
  duplicate (file and folder), trash and upload begin/chunk/finish against the swapped folder, once with openat2 and
  once with the fallback walk forced on its thread (`files::force_fallback_walk_on_this_thread`, tests only), and the
  textconv test has two separate positive controls; gateway `files_v2::tests::{hub_writes_whose_outcome_is_unknown_are_
  202_never_a_failure (a scripted core: lost, timed out, machine_unknown/unavailable/needs_update, a commit whose hash
  was lost), writes_into_the_git_folder_never_leave_the_hub}`, `workspace::tests::{the_git_wrapper_refuses_any_
  repository_but_the_roots_own, git_folder_paths_are_found_below_the_root, exec_results_say_when_the_time_ran_out}`;
  `gateway/tests/m08-files.mjs` adds `.git` refusals on all three machine kinds, a desktop root whose `.git` file names a
  repository outside the roots, positive textconv controls on all three, and checks "files off" at 2,000 ms with the
  error code; web `files.spec.ts` "nothing in .git is written".

### S14 review round 2 (2026-11-27)
- **No write reaches a git directory** (TM-19, TM-09/TM-11; replaces round 1's "no write names `.git`" as the rule):
  - `rea_protocol::paths::check_write_path` also refuses a last component named `HEAD` (`is_head_name`: ASCII
    case-insensitive, HFS-ignorable code points removed, trailing dots and spaces dropped) for every write's `path`
    and `to` (mkdir, create, rename, move, duplicate, trash, uploads): git takes a folder for a git directory only
    with a valid `HEAD` in it, so no client can build a repository by name (a bare one needs no `.git` name: `objects/`,
    `refs/`, a `config` with a filter, `core.bare=false`, `core.worktree`; **superseded in part by round 3**: a
    duplicate of the person's git directory, raced by a client's rename into the copy, could still produce one, and
    two renames swap it in; see "S14 review round 3"), which the person's next local git,
    the desktop's own Files and Changes panels included, would trust. It also refuses any component holding
    `.rea-upload-` (`UPLOAD_TEMP_MARK`, `is_upload_temp_name`): upload temporary names are reserved.
  - The connector (Linux) walks the folder a write acts in from the root one component at a time with `O_NOFOLLOW`
    (`files::linux::Root::wdir`): **a write never goes through a link, not even one that stays inside the root**
    (`422 invalid` "refused: the path goes through a link that is not followed here"; changed: round 0 followed
    in-root links for writes), and no folder on the walk, the root included, may hold `HEAD` or `commondir`
    (`files::GIT_DIR_MARKERS`, checked with `statat` on each folder's descriptor before the next step; else `422
    invalid` "refused: it is inside a git repository's own folder (one that holds HEAD) ..."); a root whose
    canonical path lies inside such a folder refuses every write. Reads (list, stat, preview, download) still
    resolve with openat2 `RESOLVE_BENEATH` and follow in-root links. Windows: the pinned folder's final path must be
    `<root>\<components>` (no link or junction on the way) and no folder from the root down to it may hold `HEAD` or
    `commondir` (path checks on the pinned folder; compile-checked only, open item 27 (a)).
  - Hub-owned machines: `workspace::change` applies `check_write_path` to the path and `to` relative to the root,
    and runs `workspace::GUARD` before the desktop's REMOTE script in the same `sh`: no folder above the root, the
    root, or any folder from the root down to the physical parent of the path (and of `to`) may hold `HEAD` or
    `commondir` or be named `.git` (physically: an in-root link into `.git` is caught), exit 3 "refused: ..." (`422
    refused`). `/api/v1/files/change` gets the same.
  - The web (`core/files.ts`): `badName` refuses `HEAD` and names holding `.rea-upload-`; `writeRefusal(rel)` (the
    crate's rule) is checked for `change` (path and `to`) and `upload` before anything is sent.
- **A shared folder never moves**: a Files rename, move or trash whose source is one of the policy's shared or start
  folders, or a folder above one, is refused (`422 invalid` "refused: a shared or start folder of this machine, or a
  folder that holds one, is never moved or deleted from the Hub"; connector `files::linux::Protected` by device and
  inode, Windows by canonical path). On Hub-owned machines the guard refuses a rename, move or delete of a workspace
  root of that machine (`REA_GW_ROOTS`), or of a folder that holds one (physical paths).
- **git runs on the repository it checked**: `git::check_repo` answers a `git::Repo {root, git_dir}` and every later
  run of the op passes `--git-dir=<git dir> --work-tree=<root>` (`git::run_in`), so a folder put at the root's path
  after the check is never discovered as a repository; the fixed argv adds `-c safe.bareRepository=explicit` (a bare
  repository is used only when named). `repo_is_root` answers the canonical git dir and requires, for a `.git` file
  (linked worktree, submodule, `.bare` layout), that the git dir and the common dir are **protected**: under the
  policy's folders and either holding `HEAD` (Files writes nothing inside such a folder) or outside every shared
  folder; for a `.git` folder whose common dir is elsewhere (a `commondir` file in it), the same for the common dir.
  The M07 `GIT` wrapper: `held "$g"` and `held "$c"` (`HEAD` present) for a `.git` file, the common dir of a `.git`
  folder equal to it or under the roots and holding `HEAD`, `-c safe.bareRepository=explicit` on every git it runs,
  and `GIT_DIR=$g GIT_WORK_TREE=$r` exported before the `exec`.
- **Uploads remove or link in only their own file**: Linux records the temporary file's device and inode at
  `write_begin`; `write_abort`, a failed `write_finish` and every drop (idle, policy change, clear) unlink the
  temporary name only while `statat(NOFOLLOW)` shows a regular file with that identity, and `write_finish` links it
  in only then (else `500 internal` "the upload's temporary file was changed on this machine; nothing was written",
  nothing removed). The journal `connector/uploads.json` is now `[{path, dev, ino}]` (`files::JournalEntry`); the
  start-up sweep removes a file only with that identity (an older journal of paths removes nothing). Windows: the
  temporary file is deleted only through its own handle (no path fallback), the journal records its volume serial
  and file index, the sweep opens without following a reparse point and deletes through the handle, and
  `write_finish` checks the temporary name still names its file.
- **Hub-owned machines say when the core cut an output** (`machine.exec` keeps the first 8 MB, `truncated`):
  `workspace::ExecOut.truncated`; `files/list`, `git/status` and `git/diff` answer `truncated: true` then, and drop the
  last NUL-terminated record (a listing's or a status's), which may be cut (a rename whose original path was cut is
  dropped too). `/api/v1/files/list` adds `truncated`; `workspace::list` answers `(entries, truncated)` and
  `workspace::git_diff` `(diff, truncated)`.
- **Windows `files.list`** enumerates through a handle of the folder itself (`GetFileInformationByHandleEx`
  `FileIdBothDirectoryInfo`, entries' kind, size and mtime from the records), after checking the handle's final path
  inside the root: no second lookup by path (compile-checked only).
- **openat2 is probed once** (on the first root opened: `openat2(root, ".", RESOLVE_BENEATH)`); only that probe's
  ENOSYS or EPERM switches the process to the `O_NOFOLLOW` walk. A later EPERM (fanotify, DLP, FUSE) is that op's
  "permission denied"; EAGAIN after four tries is `429 busy`.
- **Desktop panels** (not S14's paths): `.tools/m08/s14/desktop-safe-bare-repository.patch` adds
  `-c safe.bareRepository=explicit` to every git call of `defaults/mods/files/main.js` and
  `defaults/mods/changes/main.js` (defense in depth; for the desktop owners).
- **Not changed (open item 27 (h), lead)**: programs the repository's own config takes from the work tree (hooks such
  as husky's, a filter or diff driver like `sh tools/clean.sh`, an `include.path` into the work tree) can be replaced
  through Files when Files and Git are both on, and run on the next diff, status, stage or commit (not only commit);
  `-c core.hooksPath=/dev/null` would not cover drivers.
- **Tests**: protocol `paths::tests::writes_never_create_a_head_or_take_an_upload_temporary_name`; connector
  `git::tests::{the_argv_is_fixed_and_paths_are_literal (pinning), the_repository_must_be_the_root_itself
  (protected)}`, `files::linux::tests::one_eperm_never_switches_off_openat2`, `tests/files.rs`
  `no_write_reaches_a_git_directory_through_a_link_or_a_bare_layout`, `no_client_can_build_a_repository_without_a_
  dot_git_name`, `a_nested_shared_folder_never_moves_and_git_stays_on_the_checked_repository`,
  `an_upload_removes_or_links_in_only_its_own_temporary_file`, the journal test (identity), the link test (writes
  through in-root links refused) and the race test (every name an op acts on also a decoy under outside, a final
  entry swapped too, uploads finished and aborted); gateway `workspace::tests::{the_guard_keeps_changes_out_of_git_
  directories_and_workspace_roots, the_git_wrapper_pins_the_checked_repository, cut_outputs_say_so_and_drop_their_
  last_record}`, `files_v2::tests::{hub_reads_the_core_cut_say_truncated, hub_changes_never_name_head_and_run_behind_
  the_guard}`; `gateway/tests/m08-files.mjs` (HEAD, link into `.git` and a folder holding HEAD on the Hub core and the
  desktop); web `files.spec.ts` "no HEAD and no upload temporary name is written".

### S14 review round 3 (2026-11-28)
- **Files never makes, copies or moves a git directory** (TM-19, TM-09/TM-11; completes round 2's rule, whose "no
  client can build a repository" did not hold: `Root::duplicate` checked only the source's parents and built the copy
  in the open (`mkdirat` of the copy name first, entries in readdir order), so a client renaming the copy's `config`
  aside and moving its own `config` in (or a `commondir`) before `HEAD` was copied got a folder holding the person's
  `HEAD` and its own filter driver; `rename .bare .bare.orig` and `rename '.bare copy' .bare` then swapped it in, and
  `check_repo` accepted it because it held `HEAD`; reproduced by the judge, git ran the filter on `git.stage` and on
  the person's own `git status`):
  - a duplicate refuses a folder that is or holds a git directory (`HEAD` or `commondir`): the source, every folder
    `measure` visits and every folder the copy reads, on their descriptors (`422 invalid` "refused: it is, or holds,
    a git repository's own folder (one that holds HEAD): it is never duplicated from the Hub; copy it on this
    machine"); **changed**: a project folder that holds `.git` is no longer duplicated from the Hub;
  - every copy (file or folder) is built under a reserved hidden name `.<name>.rea-dup-<16 hex>` (or
    `.rea-dup-<16 hex>`; `files::dup_temp_name`) and renamed to its copy name with `RENAME_NOREPLACE` only once
    complete (a taken name: the next copy name, the copy stays hidden); a copy that fails is removed (only while its
    name still names it, nothing followed), never left behind under a copy name;
  - on Linux a folder duplicate first renames its empty hidden top folder once with `RENAME_NOREPLACE`: a file system
    without it (NFS, sshfs) refuses the duplicate before anything is copied ("this file system cannot move a folder
    without the risk of overwriting; nothing changed"; **changed**: a folder was duplicated in place there before);
  - a rename, move or trash refuses a source that is itself a git directory (`422 invalid` "refused: it is a git
    repository's own folder (it holds HEAD): it is never renamed, moved or deleted from the Hub"); a folder that holds
    one deeper moves as a whole;
  - `rea_protocol::paths::check_write_path` also refuses a last component `commondir` (`is_commondir_name`, the same
    spellings as `HEAD`) and any component holding `.rea-dup-` (`DUP_TEMP_MARK`, `is_dup_temp_name`); the gateway
    (every machine), the M07 change script and the web (`isCommondirName`, `isDupTempName`, `badName`,
    `writeRefusal`) follow;
  - Hub-owned machines: `workspace::GUARD` refuses a `duplicate` of a folder that is or holds `HEAD`/`commondir`
    (`find` without following links, any case: REMOTE's `cp -R` still builds at the final name there) and a rename,
    move or delete of a folder that holds one;
  - Windows (compile-checked only, open item 27 (a)): the same rules by path (`has_git_marker`, `Root::copyable`,
    `Root::movable`), the copy built under the reserved name and moved with `MoveFileExW` without replace,
    `remove_dir_all` of a failed copy;
  - `check_repo` is unchanged (the optional hardening was not needed): with the rules above a folder that holds `HEAD`
    is again one the person (or their git) made.
- **The app home is never read or written, git's own settings never written** (TM-11, TM-19; DESKTOP-CONNECTOR
  "policy.json: local consent ... never by the Hub"): with a shared folder holding the app home (a shared home folder,
  `~/.config`), a Files client could read `connector/device.key`, upload a policy with control, start and
  agent_answer on and rename it over `connector/policy.json` (the daemon's 500 ms watch applies it live), trash
  `connector/`, or write the desktop's mods and settings and `~/.gitconfig`. Now `files::run` takes the app home
  (`ctx.app_home`; `files::run_with(.., app_home)`, `files::run_guarded(.., &Private)` for tests) and
  `files::Private` holds `hidden` (the app home: never read or written) and `kept` (`~/.gitconfig`, `~/.config/git`,
  `$XDG_CONFIG_HOME/git`: never written, created, moved or deleted; reads allowed), canonical or as they would be once
  made (`files::planned`):
  - a root inside the app home: every op `422 invalid` "refused: it is this app's own folder (its local consent,
    keys, settings and mods): nothing in it is read or written from the Hub";
  - Linux: reads (list, stat, preview, read_chunk) check the opened descriptor's path (`/proc/self/fd`, so an in-root
    link into the app home is caught); writes check the path the entry has or would have in its walked parent, and
    the write walk refuses a private folder by device and inode (a bind mount too); a rename, move or trash never
    takes a private folder or one that holds one (path, and `Protected` by device and inode), nor renames anything
    to a path in or above one; a duplicate never copies a folder that holds the app home ("refused: it is git's own
    settings for this computer's user (~/.gitconfig, ~/.config/git): nothing there is created, changed, moved or
    deleted from the Hub" for the kept ones); Windows: the same by canonical and final paths;
  - `git.worktree_add` refuses a worktree folder in a private folder;
  - `policy set roots=...` refuses a shared folder at or inside the app home (`invalid`) and answers `"warnings":
    [...]` for one that holds the home folder (Files can write its dotfiles, some of which run programs at the next
    login) or the app home; `policy set capabilities.files=...` answers the same warnings; the desktop's Ecosystem
    page shows them (`defaults/frame/settings/ecosystem.js` `setPolicy`); documented in ECOSYSTEM-SECURITY TM-19.
- **The rename fallback never removes another file** (TM-19): `rename_noreplace` falls back on EINVAL/ENOSYS (NFS,
  FUSE without rename2: sshfs) to `linkat` + `unlinkat`, which unlinked the old name by name: three ops racing on the
  same names (A links f to g; C moves f away; B moves the person's file under f; A unlinks f) removed that file's last
  link. Now every fallback holds one process-wide lock (no other Files op of the connector can rename between its link
  and its unlink) and unlinks the old name only while both names still name the file it checked (device and inode);
  else it takes back the link it made and answers `429 busy` ("it is in use on this machine"), nothing moved. Folders
  stay refused there. Residual: another program on that machine (or another machine on the same NFS export) renaming
  within the instant between the check and the unlink. Not refused outright (the finding's preferred fix) because
  every rename, move, trash and upload on an NFS or sshfs shared folder would then fail.
- **Tests**: protocol `paths::tests::writes_never_create_a_commondir_or_take_a_copy_temporary_name`; connector
  `files::linux::tests::the_rename_fallback_unlinks_only_the_file_it_linked`, `policy::tests::shared_folders_around_
  the_app_home_are_refused_or_warned_about`, `tests/files.rs` `no_duplicate_or_move_ever_makes_a_git_directory` (the
  judge's race for `.bare`, `proj.git` and a folder holding a repository, a repository moved into a folder while it
  is copied, the judge's swap refused, git runs nothing), `a_copy_is_built_out_of_reach_and_never_left_half_made`,
  `the_app_home_is_never_read_or_written_and_git_settings_never_written` (the judge's chain),
  `the_rename_fallback_never_loses_a_file` (`files::force_rename_fallback_on_this_thread`, tests only); gateway
  `workspace::tests::the_guard_never_copies_or_moves_a_git_directory` (with REMOTE alone as the control) and the
  `check_write` cases; `gateway/tests/m08-files.mjs` (Hub core and desktop: duplicate/rename/trash of a git directory
  and a folder holding one, commondir and copy names; a shared folder holding the desktop's app home: the warning,
  nothing read, listed, uploaded, renamed or trashed); web `files.spec.ts` "no commondir and no copy temporary name";
  `scripts/ecosystem.test.ts` (the Ecosystem page shows the warning).

## S11-S14 integration review (2026-11-28)
Eight verified findings over S11-S14 (`docs/evidence/m08/integration-s11-s14/review.json`).
- **TM-25 on the M07 start route** (finding 1): `POST /api/v1/terminals` applies the task rules of `/api/v2` and the
  connector through one shared function, `rea_protocol::wire_connector::check_task` (4 KiB or less, never a leading
  `-`, no control characters but newline and tab; `TerminalStartParams::check` calls it too), and builds the Hub
  registry's agent argv through `workspace_ops::agent_argv` (shared with the v2 Hub-core start: an unknown agent, and a
  one-word task for an agent without a task flag, are refused). The answer keeps the M07 shape, `400 bad_request`.
  Every refused agent start is audited `terminal_start_refused` with detail `v1 <agent_id|-> <why>` (`v1` in place of
  the op_id the route does not have; why: `task flag`, `invalid request`, `unknown agent`, `one-word task`; never the
  task). A task on a shell start is checked by the same rules (it was only length and NUL) and still ignored.
- **The registry's holds on `/api/v1`** (findings 1 and 3): the start and the three write routes (`files/change`,
  `git/stage`, `git/commit`) check the machine they name (`machine`, a Hub-core alias) with `endpoint::alias_route`: a
  Hub-SSH row in `pending_review`, `revoked` or not reviewed, and an alias the Hub could not remove again
  (`alias_left`, held in memory), answer `409 pending_review`; a row in `identity_conflict`, an alias the watcher now
  sees answering with another core than its row's, and an alias whose core is another route's machine (a desktop's own
  hc session added as an alias on the Hub core) answer `409 identity_conflict`. An alias the registry has no row for
  yet goes on as in M07 (the watcher's next poll makes the row). The Hub's own core (no `machine`) is not held. Reads,
  `/attach`, `DELETE /terminals` and the v1 machine routes are unchanged (open items 26 (f), 27 (f)).
- **M07 write audit** (finding 3, TM-27): `files/change`, `git/stage` and `git/commit` write `file_changed` /
  `git_changed` rows like their v2 counterparts, detail `v1 <op> <status>` (`files.<new-file|new-folder|rename|move|
  duplicate|delete>`, or `files.invalid` for an op outside that list; `git.stage|unstage|commit`), one per request past
  the change guard, refusals (the hold, a path outside the roots) included, with the machine id when the registry has
  one (the Hub's own core, or the Hub-SSH row of the alias). Never a path, a name or a message. Still without op_id or
  issued_at (no replay protection: a client that retries a lost commit reply commits twice): open item 27 (f).
- **`/api/v2/machines/{id}/files|git` writes** (finding 4): a path segment that is no machine id (`ids::is_id(Machine)`)
  answers `404 not_found` "No such machine" right after the change guard, before the body is read: no op_log row and no
  audit row under an owner-chosen string. `file_changed` / `git_changed` rows name the machine only when the registry
  has it (a well-formed id of no machine: `machine_id` null).
- **Connector audit budget** (finding 2, TM-11/TM-27): `file_write` / `git_write` lines with a result other than `ok`
  share the noisy budget (`NOISY_PER_MIN` 10); successful ones have their own, `audit::FS_WRITE_PER_MIN` = 60 lines a
  minute. The first line of each op (`files.<op>`, `git.<op>`) and outcome (ok, failed) in a minute is always written;
  past the budgets they are counted in one `{kind, result:'suppressed', detail:<count>}` line per kind and minute
  (successful and failed together), so every write is accounted for and a Hub repeating failed (or create-then-trash)
  writes at the link's op limit can no longer roll the 15 MiB audit within the hour.
- **Web** (finding 5): `ANSWER_REFUSALS` (`web/src/app/core/hub.ts`) holds the codes the Hub really sends before an
  answer goes out: `bad_csrf` (it named `csrf`, which the gateway never sends), and `bad_origin`,
  `device_credential_refused`, `pending_review`, `gone` added; a definite "not sent" is no longer shown as "outcome
  unknown" for those.
- **Evidence** (finding 6): `docs/evidence/m08/s14/host-safety.json` loses the round-2 summariser's stale `rerun.sh`
  entry and `rerun-leftovers` (round 3 had no rerun step).
- **Operations** (finding 7): S14's hardened git wrapper also changed what `/api/v1` and the Hub-owned v2 routes accept
  as a repository (the root itself with a real `.git` folder, or a `.git` file whose git and common dirs lie under the
  machine's `REA_GW_ROOTS` entries and hold `HEAD`). Before the planned live Hub upgrade the production `REA_GW_ROOTS`
  entries used for Changes are to be checked against that rule (open item 27 (j)).
- **Documentation** (finding 8): `answer_refused` is recorded above (From S11, review round 2); ECOSYSTEM-SECURITY row 25
  now states what the M07 start path refuses.
- **Tests**: protocol `wire_connector::tests::check_task_is_the_start_routes_one_rule_set`; gateway
  `api::tests::{the_m07_start_refuses_task_flags_and_one_word_tasks_and_audits_them,
  the_m07_routes_honour_the_registrys_holds_and_audit_their_writes}`,
  `files_v2::tests::writes_to_a_path_that_names_no_machine_store_nothing_under_it`; connector
  `audit::tests::file_and_git_writes_cannot_flood_the_audit`, `ops::tests::failed_file_writes_a_hub_repeats_are_budgeted`;
  web `hub.spec.ts` (the change guard's and the route's codes are refusals; `csrf` is not in the set).

### S14 review round 4 (2026-11-28)
Ten verified findings (`docs/evidence/m08/s14/review.json`, round `review-fix-4`).
- **What git reads is never written from the Hub** (finding 1, TM-19/TM-09): `files::Private.kept` is no longer three
  fixed paths. It holds git's own settings (`~/.gitconfig`, `<config>/git` for `$XDG_CONFIG_HOME` and `~/.config`,
  `/etc/gitconfig`) and every path they name: each `include.path` and `includeIf.<cond>.path` (whatever the condition,
  also ones that do not exist yet, followed recursively: depth 10, 64 files; `~/` expanded, a relative target taken
  from the including file's folder as named and as canonical) and the absolute `core.hooksPath`,
  `core.attributesFile` and `core.excludesFile` (`files::git_named`). git itself parses the files
  (`git config -f <file> --null --get-regexp ...`, the connector's git environment, nothing runs); the answer is cached
  until one of the files read changes (size, time, inode of the link and its target). Every kept path is stored as
  `files::planned` (canonical, or its deepest existing folder canonical plus the rest) and, for a link, also as the link
  itself. **Changed**: such a file in a shared folder (the common `~/work/.gitconfig`) is no longer created, uploaded,
  renamed over, moved or trashed from the Hub (`422 invalid` "refused: it is git's own settings ..."); reads stay. A
  relative `core.hooksPath` (inside each repository) is the repository's own config: open item 27 (h).
- **Startup files are never written, and `agents.detect` runs no shell without `start`** (finding 2): `Private.startup`
  (`files::HOME_STARTUP`, `CONFIG_STARTUP`): `~/.profile`, `.bash_profile`, `.bash_login`, `.bashrc`, `.bash_logout`,
  `.zshenv`, `.zprofile`, `.zshrc`, `.zlogin`, `.zlogout` (also under `$ZDOTDIR`), `.xprofile`, `.xsessionrc`,
  `.xsession`, `.xinitrc`, `.pam_environment`, the whole `~/.ssh`, and under `$XDG_CONFIG_HOME` and `~/.config`:
  `fish`, `autostart`, `autostart-scripts`, `systemd` (the connector's own unit among the user units), `environment.d`,
  `plasma-workspace` and `herdr-core` (its `shell` is the program of every new terminal). Never created, written,
  moved or trashed (`422 invalid` "refused: it is read when this computer's user signs in, ..."), reads stay. The
  connector's `agents.detect` asks the login shell only when the policy allows `start`; otherwise it answers
  `agents::detect()` (the cached or PATH answer; runs nothing). **Changed**: with `start` off the Agents page shows
  "unknown" for an agent found only through the shell's rc files.
- **Git is not offered for a shared folder in or holding the app home** (finding 3): `git::execute` answers `422 invalid`
  "refused: this shared folder holds this app's own folder (its local consent, keys and settings): Git is not offered
  for it" for every op (`Private::git_refuses`), before the repository check: git's stage and then the staged diff (or
  a path-less diff, a commit, a stage of a parent folder) read any work-tree file. With Git on, any other
  non-ignored work-tree file is readable that way even with Files off (TM-19).
- **Hub-owned machines: one change at a time, nothing overwritten** (finding 4): `workspace::change` holds a per-machine
  async lock (`MACHINE_LOCKS`, keyed by `root.machine`; v1 `files/change` and v2 `files/change` share it) around the
  guarded script. `GUARD` refuses a rename, move or delete of a link ("refused: a link is never written through or
  changed from the Hub"), sets `set -C` (the trash's `.trashinfo` never replaces a file) and defines `mv` and `cp`
  functions that REMOTE's calls resolve to: a no-clobber rename (GNU coreutils: `mv -n -T`, i.e.
  `renameat2(RENAME_NOREPLACE)`, then the source must be gone; elsewhere a check right before a plain `mv`), and a copy
  built under `.<name>.rea-dup-<16 hex>` then renamed so (removed when it fails). **Changed**: on Hub machines a link
  is no longer renamed, moved or deleted from the Hub; a move or duplicate whose name was taken meanwhile fails
  ("already exists ... nothing was overwritten").
- **Trash folders are never written by a client** (finding 5): the home trash (`files::home_trash`, or the trash a test
  names) is in `Private.trash`; a component named `.Trash` or `.Trash-<digits>` (`files::is_trash_name`) refuses any
  write ("refused: it is a trash folder of this computer ..."); reads stay. A trash op removes its own `.trashinfo`
  after a failed write or move only while that name still names the file it made (device and inode).
- **The M07 routes and listed aliases** (findings 6 and 9): the watcher records every alias the Hub core lists with its
  core (`Watch::listed_core`; a settled poll replaces the map, another adds to it), whatever it made of the line: an
  alias of another route's core (a desktop's: only a sighting) and a second alias of a Hub-SSH machine's core
  (dropped by `one_alias_per_core`) included. `endpoint::alias_route` looks that core up in the machines and their core
  history (`machines::holder_of_core`): another route's machine is `409 identity_conflict`, a held Hub-SSH machine its
  hold, a core that is in a machine's history only `identity_conflict`; a row whose alias now lists another core is
  `identity_conflict` too. The M07 reads (`GET /api/v1/files/list`, `files/preview`, `git/status`, `git/diff`,
  `git/worktrees`, and `GET /api/v1/agents`, which runs the machine's login shell) check it before anything runs
  (open item 27 (f) narrowed).
- **Policy and the Ecosystem page** (finding 7; open item 27 (i)): `policy set` **refuses a newly added shared folder that
  is or holds the home folder** unless the command has `--allow-home-root` (the person's opt-in on this computer; the
  default chosen for M08 until the owner decides otherwise); a folder already shared stays when other keys or roots
  change. `policy get` and every `policy set` answer `warnings` (`policy::root_warnings_for`): a folder holding the home
  folder; one that is, holds or lies in a home dot-folder (`~/.config`, `~/.local`, `~/.ssh`, a dotfiles folder) or
  `$XDG_CONFIG_HOME`, `$XDG_DATA_HOME`, `$XDG_STATE_HOME` (other programs' settings and data are readable, some
  settings run programs); one holding the app home (Git not offered); a project or dotfiles folder holding a file git's
  settings read or a startup file's link target. The Ecosystem page shows them under the roots in the warning style,
  from `policy get` on load and after every policy change (they were a passing success message).
- **Reads by identity** (finding 8): `Root::readable` (list, preview, download, stat) also compares what was opened and
  every folder from the root down to it, opened from the root without following a link, with the app home's device
  and inode, so a bind mount or second mount of the app home inside a shared folder is refused too.
- **`/api/v2/machines/{id}/workspace/ops` and `/terminals`** (finding 10): a path segment that is no machine id answers
  `404 not_found` before the body is read (`workspace_ops::machine_path`, shared with `files_v2::begin_write`).
- **Tests**: connector `files.rs` `files_that_git_settings_include_and_startup_files_are_never_written`,
  `a_trash_op_never_removes_a_file_put_under_its_info_name`, `trash_folders_are_never_written_by_a_client`,
  `reads_never_reach_the_app_home_through_a_second_path`; the new binary `connector/tests/person_home.rs` (a stand-in
  HOME: the `includeIf` recipe with its positive control through the connector's git, `git.status`/`stage`/`diff` run
  nothing; startup files refused and `agents.detect` with `start` off runs no shell, the control with `start` on);
  `policy::tests::shared_folders_around_the_app_home_and_the_home_folder_are_refused_or_warned_about`; gateway
  `workspace::tests::{the_guard_never_overwrites_under_racing_changes, files_changes_run_one_at_a_time_per_machine}`,
  `api::tests::the_m07_routes_honour_the_registrys_holds_and_audit_their_writes` (now driven by
  `corewatch::apply_lines`, reads and the agents route included),
  `files_v2::tests::writes_to_a_path_that_names_no_machine_store_nothing_under_it` (workspace ops, terminals);
  `scripts/ecosystem.test.ts` (warnings next to the roots); `gateway/tests/m08-files.mjs` (the app-home folder's
  warnings, git status refused there).

### S14 narrowing (2026-11-28)
Approved by the owner on 2026-11-28 after five review rounds each found a new way for a Files client to make git or a
shell run a program (planted `.git/config` filters; git dirs named `.bare` or `proj.git`; a duplicate building a
repository; the connector's app home; `include.path` targets; shell startup files; GNU-stow-linked dotfiles). Instead
of closing each instance, Files and Git are narrowed so the class cannot occur. Every round-4 mechanism stays as
defence in depth.
- **Files write denylist** (`rea_protocol::paths::check_protected_path`, `is_protected_component`, `PROTECTED_PATH`):
  every write (mkdir, create, upload `write_begin`/`chunk`/`finish`/`abort`, rename and move by source and destination,
  duplicate, trash) refuses a path with a component that starts with '.' (after the code points HFS+ ignores are
  removed: `.git`, `.gitattributes`, `.gitmodules`, `.gitignore`, `.config`, `.ssh`, `.bashrc`, `.envrc`, ...), names
  `git~1`, or has the shape of an NTFS 8.3 short name (1 to 6 characters, `~`, digits, 8 at most, an extension of 3
  or fewer: `GITIGN~1`, `BASHRC~1`; Windows opens the long name through it). `check_write_path` applies it too.
  Trailing dots and spaces, `:` streams and device names were already refused by `check_path`. **New wire error
  code** `protected_path` (`ErrorCode::ProtectedPath`, REST `422 {error:{code:'protected_path'}}`), audited as
  `op_refused` with `path_class: 'refused'`. **Changed**: dotfiles and dot-folders were writable before (except the
  round 1-4 lists); they are now read-only from the Hub on every machine. Reads (list, stat, preview, download) are
  unchanged.
- **Duplicates**: a duplicate of a folder that holds any protected name, at any depth, is refused `protected_path`
  (`files::HOLDS_PROTECTED`; Linux checks every entry `measure` visits and again every entry the copy reads, Windows
  likewise; the Hub guard runs `find <src> -mindepth 1 -name '.*'`). **Changed**: a project folder with a `.git`,
  `.gitignore` or `.env` is no longer duplicated from the Hub.
- **Links into dot-folders and dotfile link targets** (bug 7): a connector write reaches its folder without following
  any link, so the lexical components are the names on disk. The Hub guard (`workspace::GUARD`) also refuses a
  physical folder from the root down to the write's parent whose name starts with '.' (an in-root `cl -> .config`),
  exit 4 = `protected_path` (`workspace::Protected`, `workspace::PROTECTED_EXIT`, `workspace::ScriptExit`). The
  targets of links among the home folder's dot entries (three levels: `~/.vimrc`, `~/.config/nvim`,
  `~/.config/tmux/tmux.conf`; not `~/.cache` and `~/.ssh`, which are kept whole) are never written either: on the
  connector `files::Private.linked` (`files::dotfile_links`, at most 4096 entries looked at, a target that holds the
  home folder left out; refusal `files::DOTFILE_LINK`, `422 invalid` "refused: one of this computer's user's dotfiles
  links here ..."), on Hub machines `GUARD`'s `gkeep` (`find $HOME -maxdepth 3 ... -type l`, `readlink -f`, exit 4).
  This closes GNU stow's `--dotfiles` layout (`dotfiles/vim/dot-vimrc`), whose names carry no dot.
- **Git read-only by default**: status, diff, branch list and worktree list stay under `git`; stage, unstage, commit
  and worktree add (which also creates a branch) need the new capability **`git_write`** besides `git`
  (`Capability::GitWrite`, `Capabilities.git_write`, `GIT_WRITE_OPS` → `[Git, GitWrite]`). Default off; a policy or
  hello without the key reads as off (`#[serde(default)]`), and the key is left out of the JSON while off
  (`skip_serializing_if`), so a Hub from before still reads the hello. Refusal: `403 capability_disabled`
  `GIT_WRITE_OFF` ("Commits are off on this machine: ... \"Git: commits and branches\" (git_write) ... or
  herdr-rea-connector policy set capabilities.git_write=true"); `git::execute` checks it again for every caller.
  `policy set capabilities.git_write=<bool>`; the desktop's Settings › Ecosystem has the toggle "Git: commits and
  branches". **Hub-owned machines**: the Hub's new `REA_GW_GIT_WRITE` (comma list: `@hub` for the Hub core's own
  machine, Hub-SSH aliases; default empty) is the per-machine setting; `POST /api/v2/machines/{id}/git/stage|unstage|
  commit` and `/api/v1/git/stage|commit` answer `403 capability_disabled` naming it before anything reaches the
  machine. `GET .../files/roots` answers `git_write` (connector: `remote_access && git && git_write`; Hub-owned:
  `REA_GW_GIT_WRITE` names it). The web's Changes panel shows "Commits are off on <machine>" with how to turn them on
  and disables stage, unstage and commit.
- **Submodules never run anything**: every git the connector and the M07 wrapper run passes
  `-c diff.submodule=short -c diff.ignoreSubmodules=dirty -c status.submoduleSummary=false -c submodule.recurse=false
  -c fetch.recurseSubmodules=false`; status adds `--ignore-submodules=dirty`, diff `--submodule=short
  --ignore-submodules=dirty`. No git ever runs inside a submodule (its dirty check ran its clean filter, a
  `diff.submodule=diff` its textconv: the mutation check reproduced "status ran [clean]" without these flags).
- **Web**: `core/files.ts` `isProtectedName`, `protectedPath`, `PROTECTED_TEXT` (refused before sending as
  `protected_path`), `badName` refuses dot names, `FsRoot.gitWrite`/`route`, `gitWriteHelp`; the Files panel disables
  Rename/Duplicate/Delete on a protected entry and New/Upload inside a dot-folder, saying why.
- **Tests**: protocol `paths::tests::writes_never_name_a_dot_component_or_a_short_name`,
  `wire_connector::tests::git_writes_need_their_own_capability_and_old_policies_read_as_off`; connector
  `tests/narrowing.rs` (a throwaway HOME under the sandbox root: every write op and protected spelling refused with
  nothing changed and reads unchanged, the controls; GNU stow `--dotfiles` targets; `git_write` off/on in
  `git::execute` and through the link, an old policy file reading as off; a submodule with a hostile global config:
  status, diffs, stage, commit and unstage run no driver, the positive control with plain git runs them); gateway
  `files_v2::tests::{protected_writes_never_leave_the_hub_and_git_write_is_its_own_switch,
  hub_changes_refuse_protected_paths_and_git_writes_are_off_by_default}`,
  `api::tests::v1_git_writes_are_off_by_default_and_dotfile_changes_are_protected`,
  `config::tests::git_writes_on_hub_machines_are_off_unless_named`; `gateway/tests/m08-files.mjs` (Hub core and
  desktop: protected writes, git writes off then on), `gateway/tests/e2e.mjs` (v1 protected_path; run with
  `REA_GW_GIT_WRITE=@hub`); web `core/files.spec.ts`, `ui/panels.spec.ts`; `scripts/ecosystem.test.ts`.
- **Compatibility**: a connector from before the narrowing paired with this Hub still allows dotfile writes and git
  writes under `git` alone (its own policy decides); this Hub answers `git_write: false` for it in `files/roots`, so
  the web shows commits off, and the Hub's own `files/change` and `files/upload` refuse protected paths before
  sending. An older Hub cannot parse `protected_path` from a newer connector (its `ErrorCode` has no such variant): ship
  together (open item 27 (g)).

### S14 narrowing review (2026-11-28)
Two independent reviews of the narrowing (a bypass review and a regression review). **Owner decisions (2026-11-28,
binding):**
- **Strict dotfiles stay for 0.8.0.** No allowlist: project dotfiles (`.env`, `.gitignore`, `.github/`, `.vscode/`)
  stay read-only from Files on every machine; they are changed on the machine itself. Reads are unchanged.
- **Live Hub git writes stay off.** `REA_GW_GIT_WRITE` is not set to `@hub` in `deployment/casaos` or
  `deployment/self-host`: the CasaOS file sets it empty (`""`, an optional setting of the tile), the self-host file
  passes it through empty by default (`${REA_GW_GIT_WRITE:-}`, `.env.example` `REA_GW_GIT_WRITE=`). **To turn commits
  on** for the Hub's own machine: set `REA_GW_GIT_WRITE=@hub` (CasaOS: the app's settings; self-host: `.env`), and
  restart the Hub; for a Hub-SSH machine add its alias (`@hub,nas`). It is read at start-up. A commit runs the
  repository's hooks on that machine (open item 27 (h)). Desktops decide with their own `git_write`.

What changed (each verified first; reproductions under the reviewers' scratch folders `m08/nr-bypass`,
`m08/nr-regress`):
- **B1 Windows (AppData, Startup, PowerShell profiles)**: `files::Places` gains `app_data` and `win_startup`; on Windows
  `Places::current` asks `SHGetKnownFolderPath` (`KF_FLAG_DONT_VERIFY`) for RoamingAppData, LocalAppData, Startup and
  Documents (OneDrive can move it; fallback `<home>\Documents`) (`files::windows::known_places`,
  `Places::windows_places`). AppData (the two and the `AppData` folder holding them) is never written
  (`Private.app_data`, refusal `files::APP_DATA`), and a shared folder that is or lies in it is read-only like a home
  dot-folder (`Private::read_only_root`, `422 protected_path`). The Startup folder and `Documents\PowerShell`,
  `Documents\WindowsPowerShell` (profiles and auto-loaded modules) join the startup set (`STARTUP` names them).
  `policy set`/`get` warn ("... is read-only from the Hub: it is in AppData ..."). git's global `core.hooksPath` (also
  without a dot, where git for Windows runs any `#!` file) is kept by round 4's `git_named` (verified in
  `connector/tests/windows.rs`); a repository-relative `core.hooksPath` stays open item 27 (h). Windows: compile-checked
  here; `connector/tests/windows.rs` `the_known_folders_are_found` and
  `startup_profiles_and_app_data_are_never_written` run on the GitHub-hosted Windows runner. Windows `%TEMP%` lies in
  LocalAppData, so a Windows Files test with a shared folder there needs a stand-in `Private` (open item 27 (a)).
- **B2 dotfile links (fail closed, cap, skips, order, cache)**: `files::dotfile_links` returns `DotfileLinks {targets,
  capped}`; the cap counts **links** (`DOTFILE_LINKS_MAX` 4096; and 200,000 entries looked at); `~/.config`,
  `~/.local/bin` and `$XDG_CONFIG_HOME` are walked first; `DOTFILE_SKIP` (`.cache`, `.ssh`, `.tmp`, `.npm`,
  `.cargo/registry`, `.rustup`, `.gradle`, `.android`, `.vscode/extensions`, `.mozilla`, `.var`) is never looked into.
  **Capped: no Files write in a shared folder that is, holds or lies in the home folder** (`Private.links_capped`,
  `files::DOTFILE_LINKS_CAPPED`, `422 protected_path`), said by `policy get`/`set` warnings and the Hub's view (below).
  On Hub machines the guard's `gkeep` likewise refuses every change once more than 4096 links lie among the home
  folder's dot entries (exit 4, "more dotfile links than the Hub checks"), where it looked at the first 4096 only.
  On the review host the new walk reads 159 folders, 980 entries, 62 links (the old one stopped at 4,096 of 6,483
  entries walked, 18 links past it). **F10**: the result is cached (`LinksWalk`) and reused while every folder it read keeps its size, time and
  inode (as `git_named`'s stamps), at most 60 s; a folder whose time lies within 2 s of the walk is not trusted
  ("racy", as git's index), so a change in the same clock tick is never missed. Before, every op (each download chunk
  too) walked the home folder.
- **B3 sourced files**: `files::startup_sourced` follows literal `source`/`.` targets (`~/`, `$HOME/`, `${HOME}/`,
  absolute; `files::sourced_targets`) of the shell startup files, ZDOTDIR's and fish's `config.fish`, recursively (64
  files, 10 deep, cached like `git_named`), into the startup set: never written, also when they do not exist yet; a
  relative path or another variable is left out. `policy` warns about a shared folder holding one ("... that such a
  file sources ...").
- **B4 submodules and `git add`/`git rm --cached`**: before `stage` (and `unstage` before the first commit) the
  connector runs `git ls-files -s -z -- <paths>` (index only, runs nothing) and refuses a path that is, or holds, a
  mode-160000 entry (`git::SUBMODULE_STAGE`, `422 invalid` refused); the unstage without HEAD is now `git rm --cached -r
  -q -f`. The M07 wrapper (`workspace::git_stage`, `/api/v1` and Hub-owned `/api/v2`) does the same
  (`workspace::SUBMODULE_STAGE`, `422 refused`). Reproduced first: `git add -- sub`, `git add -- libs` (holding
  `libs/inner`) and `git rm --cached -r -q -- sub` ran the submodule's clean filter when its files changed but its HEAD
  did not. **Changed**: a submodule (or a folder holding one) is never staged from the Hub (stage the files around it,
  or the submodule on the machine); a moved-on submodule pointer staged on the machine is still diffed and committed.
- **B5 dangling dotfile links on Hub machines**: `GUARD`'s `gtarget` resolves a link with `readlink -m` (a target whose
  folders are missing too), then `readlink -f`, then a fallback without GNU readlink (one level of the link, made
  physical as far as it exists). Before, a stow link whose package folder was missing was skipped, and a client could
  build the target under another name and rename its folder into place.
- **B6**: a `$XDG_CONFIG_HOME` the home walk does not reach (a folder without a dot inside the home folder, or one
  outside it) is walked too.
- **B7**: the Hub answers a git write (`git/stage|unstage|commit|worktrees`) for a desktop whose reported policy has
  `git_write` off with `403 capability_disabled` (`GIT_WRITE_OFF`) and sends nothing. **Changed**: a connector from
  before the narrowing (which reports no `git_write`) gets no git writes through this Hub any more (before: its own
  policy decided).
- **B8**: the 8.3 short-name shape takes the last `~` and allows an empty stem: `~LOCKX~1.ODT`, `A~B~1`, `~1` are
  protected now (`paths::is_short_name`; the web's `isShortName` likewise).
- **B9**: `GUARD` refuses every change (exit 4, `protected_path`, "this machine's home folder is unknown") when `HOME`
  is unset or not a folder. **Containerised Hub core**: the core's environment must carry `HOME`; the images set it from
  their user (`rea`, `/home/rea`), so the CasaOS tile and self-host are unaffected; a core started with `env -i` or an
  image without a user home refuses Files changes until `HOME` is set.
- **27 (k), the desktop's own Changes panel**: `defaults/mods/changes/main.js` and the Files panel's identical status
  poll (`defaults/mods/files/main.js`, which shares its scan) pass the submodule `-c` flags and
  `--ignore-submodules=dirty`; the panel's diffs (`--numstat`, the preview) add `--ignore-submodules=dirty`, the
  preview `--submodule=short` (desktop JS; `src/` unchanged).
- **F1** `ci-web.yml` starts both CI gateways with `REA_GW_GIT_WRITE=@hub` (e2e.mjs and workspace.spec commit on the
  Hub core). **F2/F3** `gateway/tests/m08-files.mjs` restarts the Hub with the isolated ssh wrapper's PATH, runs
  `run-m08.sh`'s isolated-ssh check (`REA_SSH_CHECK_ONLY=1`) before the Hub-SSH leg, checks fxf's dotfile writes (`422
  protected_path`) and its git writes off (`@hub` only), then on (`@hub,fxf`). **F4** non-dot fixtures prove the older
  rules alone (app home at `cfg/herdr-rea`, startup folders under `$XDG_CONFIG_HOME=cfg`, the trash at `data/Trash`,
  person_home's `~/cfg`), with non-dot positive controls. **F8** `files_v2::hub_git_route` (the routes' Hub-owned arm)
  and its test. **F9** the warning texts say what is read-only now; the connector's hello and `policy.changed` carry
  `policy.read_only` (`{<root id>: why}`, left out while empty; `Policy::check` requires known root ids and 512
  characters at most), `GET .../files/roots` answers `read_only` per root, and the web's Files panel disables New,
  Upload, Rename, Duplicate and Delete there and shows why. **F11** `docs/SYNC-PROTOCOL.md` (error codes,
  REST mapping, `git_write` ops, `policy.read_only`).
- **Changed**: **dirty submodules no longer show in Changes** (web and desktop): a submodule whose files changed but
  whose commit did not is not listed (`--ignore-submodules=dirty`); a moved-on submodule still is.
- **Compatibility** (open item 27 (g)): an M08 Hub from before this review cannot parse a hello whose policy carries
  `read_only` (its `Policy` denies unknown fields) or `git_write: true`: ship the connector and the Hub together (M08
  development builds only; 0.7.0 Hubs have no connector link).
