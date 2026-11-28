# Post-S19 runs (2026-11-28)

Newly executed on this host after S19, on HEAD `87ea19f` plus the uncommitted post-S19 changes
(`connector/src/streams.rs` fix, the new scripts and spec). Every heavy command ran through
`scripts/heavy.sh` (`HEAVY_WAIT_LOCK=14400`, `RUSTUP_TOOLCHAIN=1.95.0`, `CARGO_INCREMENTAL=0`,
2 jobs), one at a time. Sandbox root: `<repo>/.tools/m08/ps` (see "Sandbox root" below). Raw logs
that hold host paths stay in `<repo>/.tools/m08/post-s19/` (not committed).

## Sandbox root

The requested root `.tools/m08/post-s19` is 6 bytes longer than the default `.tools/m08/sb`;
`m08-sandbox.sh` refused it for the Hub device (`socket path would be 109 bytes (limit 107)` for
run `p` + device `hub`). The runs used `.tools/m08/ps` (same length as `sb`, so the usual
`len(run) + len(dev) <= 6` holds). Outputs and helper scripts are in `.tools/m08/post-s19/`.

## Programs

| Program | sha256 | Note |
|---|---|---|
| desktop | `ce6d7dd10ae90c197ae0cdde057e7b09cdd66c6051d70502bc0bc6f1ef45fb85` | the S19 0.8.0 release build (`.tools/m08/s19-release/bin/herdr-app`, no test-only symbol); `src/` is unchanged since |
| gateway (debug) | `e3405c19a76bb1db7b30aa83d30f9f1becec6d6f6f158b901bdbaa67018d5644` | `cd gateway && cargo build --locked --offline` (19:22) |
| connector (debug, default features) | `a5dc6a0c46e7…` (runs 5, 6) / `b81670d8c767…` (run 3, before the fix) | `cd connector && cargo build --locked --offline` |
| web | `web/dist/web/browser` | `npx ng build` (19:22) |

## scripts/m08/post-s19-e2e.mjs (gates 13, 21, 22)

Real release desktop on Xvfb `:177`, real connector (file key store) linked through `cutproxy`,
sandbox Hub on `127.0.0.1:47951`. Command:
`M08_SANDBOX_ROOT=<repo>/.tools/m08/ps GUI_APP=<repo>/.tools/m08/s19-release/bin/herdr-app heavy.sh 2400 node scripts/m08/post-s19-e2e.mjs 47951 177 <out>`.

| Run | Start (UTC, heavy.log) | End (UTC) | Result | Kept |
|---|---|---|---|---|
| 1 | 13:53:52 | 13:59:04 | 13 passed, 14 failed | no: test bug (panes are `block` nodes, not `pane`) and test bug 2 below |
| 2 | 13:59:29 | 14:04:11 | 20 passed, 7 failed | no: test bug 2: `hub-restart` re-ran the Hub without `REA_HUB_CONNECTORS=1` (launch.sh keeps only `REA_GW_*`), so the connector got 404 and never came back |
| 3 | 14:04:28.801 | 14:05:13.512 | 27 passed, 0 failed | `e2e-run3.json`: shows the product bug: on a core stop the attached browser stream was closed `4000 ended` (21b-1 checked only "closed or lost" then) |
| 4 | 14:05:22 | 14:07:38 | 24 passed, 3 failed | no: the window restarted the core with its own XDG folders (m06-gui.sh gives it separate ones), so a new core identity came up (held `identity_conflict`): a harness difference from a real computer; the window and device now share XDG folders |
| 5 | 14:09:59.876 | 14:10:52.897 | **27 passed, 0 failed** | `e2e-run5.json` (final script, connector fix) |
| 6 | 14:10:52.971 | 14:11:36.647 | **27 passed, 0 failed** | `e2e-run6.json` (same) |

Runs 5 and 6: host snapshot identical before and after (person's core sockets and state,
`~/.bash_history` size 15368 and mtime unchanged), 0 leftover processes, everything destroyed.

What the checks show (runs 5 and 6):

- **Gate 13.** 13a: a web split down (`place.split` direction `down`) appears on the desktop in
  about 0.5 s with both terminals; the core's document holds it as a `column`; after the desktop
  writes its own layout (a desktop rename of that tab) it is still a column of the same two
  panes. 13b: desktop new tab, split down, split right, tab rename, pane close, tab close and new
  space each reach the web (sync event, then `GET /workspace` shows it) in 124-173 ms.
- **Gate 22 (Hub and connector layers).** A marker command typed once by a controlling
  rea-terminal.v2 client lands once. Connector layer: with cutproxy paused, a second marker and a
  `terminal.start` sent, then the link cut and resumed: the paused marker never arrives, the
  paused start answers 202 and never runs (0 terminals with its op_id, also after the client
  resends the identical body). Hub layer: after a Hub restart the identical start body gets the
  stored answer from the persisted op_log (same ref, 1 terminal), a new op_id with a stale
  `issued_at` gets 409 `expired`, the same op_id with another `issued_at` 422. Client layer: a
  resumed re-attach and a fresh client (reload) re-send nothing. The marker is in the file exactly
  once after every leg, and once more after the core restart (21b-3).
- **Gate 21.** 21a: with the connector stopped, a web edit gets 503 `machine_offline` (not queued);
  the desktop renames a space, opens a tab and splits it down on its own core; the Hub keeps the
  stale read-only cache (same version); on `ensure-running` the snapshot replaces the cache
  within about 0.1-0.3 s with the desktop's edits, the refused web edit is never applied, desktop
  and core agree, and a web edit works again. 21b: the device core is stopped: the connector logs
  and reports core `down`, the attached browser stream gets `lost` `core_lost` and closes 1011,
  the Hub drops the core's terminals, a web edit gets 503; the window restarts its core within
  about 1.8 s (the window does this on its own; no manual start was needed), same core id, the
  machine online and its workspace live and editable with the same document version, the kept
  terminal back with a new pid; nothing typed before was run again.

## Product bug found and fixed (gate 21)

A stopping core closes every attach channel just before its link drops. The connector reported
that CLOSE as the program's own exit (`stream.closed` reason `exit`), so the Hub ended the
browser's stream with `4000 ended` and the web stopped (no re-attach to the restarted terminal),
contrary to SYNC-CONFLICT-RESOLUTION ("Core restart: kept terminals report lost, then
restarted"). Fix: `connector/src/streams.rs` waits up to 400 ms after a CLOSE for the core link to
drop; if it does, the stream ends with reason `error`, which the Hub already relays as `lost`
`core_lost`, close 1011 (the web re-attaches). Regression test: `connector/tests/streams.rs`
(`observe_streams_flow_within_credit_and_detach_on_close`, the t5 case): FAILED without the fix
(`left: (Exit, Some(143)) right: (Error, None)`, 19:37), passes with it. Runs 5 and 6 check it end to
end (21b-1 now requires `core_lost` or 1011 and never 4000).

## web/e2e/m08-replay.spec.ts (gate 22, browser layer)

`HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 1800 .tools/m08/post-s19/run-replay.sh <out> 47961`: a
fresh sandbox Hub (run `pw`, its own vendored core, `SHELL=scripts/m08/neutral-shell.sh`,
`REA_GW_WEB=web/dist/web/browser`), then `web/e2e/run-m08.sh pw 47961 <project> m08-replay`.
19:41:44 to 19:42:25 (+05:30).

| Browser | Result | Attaches | Frames the page sent |
|---|---|---|---|
| Chrome | 1 passed (17.2 s) | 6 | 81 |
| Firefox | 1 passed (18.2 s) | 6 | 79 |

The marker command typed once is in the file once; the stream is cut under the page
(`page.routeWebSocket`), reconnects are refused for 4 s while a second marker is typed (it never
arrives), the stream comes back, the page reloads: the page sent none of the earlier keystrokes
again, and a fresh marker typed at the end lands once (file: `TM23_42`, `AFTER_42`). Snapshot
before and after identical, 0 leftovers.

## scripts/m08/m06-standalone.sh (gate 26)

The M06 Phase F and Phase J scripts (`scripts/m06_terminal_test.py`, `scripts/m06_lifetime_test.py`)
driving the release desktop through `m06-gui.sh` inside sandbox device `m6/d` (core session
`rea-m08-m6-d`, the vendored core bundled beside the app), with **no connector** beside the app
and no pairing (0 connector processes seen; the app homes hold no `connector` folder). Display
`:178` and `:193`.

| App | Start | End | m06_terminal_test | m06_lifetime_test |
|---|---|---|---|---|
| 0.8.0 release build (M08 tree) | 19:42:38 | 19:52:26 | 7 pass, 12 fail | aborted at its precondition ("cannot see the test programs in front": `sh`, not `sleep`) |
| **0.6.0 clean release build of `b787985`** (baseline, from the v0.6.0 check) | 19:53:22 | 20:03:10 | 7 pass, 12 fail (the same checks) | the same abort |

The M08 tree and the 0.6.0 baseline give **identical** results in this harness, so nothing
standalone regressed between 0.6.0 and 0.8.0 as far as this suite can see. The suite itself does not
pass here: the session-env check expects `HC_SESSION=rea-m06-<run>` (the M08 sandbox gives
`rea-m08-m6-d` by rule), and from the Ctrl+C check on, the terminal stays in `sleep 300` (the
`hc keys ctrl+c` sent while the window is attached did not interrupt it; the same `hc keys` on a
core with no window attached did, checked by hand at 19:53), so every later check times out. Why
the key does not arrive with the window attached was not found. See the M06_PERSON_SHELL run
below for the shell variant.
