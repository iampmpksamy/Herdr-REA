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
