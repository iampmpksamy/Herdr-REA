# M08 S1: core-fact spike (herdr-core 0.1.22)

Raw evidence: [spike.json](spike.json), written by [scripts/m08/spike.mjs](../../../scripts/m08/spike.mjs).
Final run: 2026-11-26 02:51 UTC, all 12 checks confirmed, 0 refuted, 0 not tested.

## How it ran

- Core: the vendored `.tools/vendor-core-linux/0.1.22/herdr-core` (sha256 `b8a6ed37…f619f`, hello version 0.1.22, generation 1). No other core was used.
- Sandbox: S0's `scripts/m08-sandbox.sh` with `M08_SANDBOX_ROOT=.tools/m08/s1`. Devices `spike/a` (`HC_SESSION=rea-m08-spike-a`) and `spike/b` (`rea-m08-spike-b`) each had their own `XDG_STATE_HOME` and a private `XDG_RUNTIME_DIR`. The script refuses any other session name or path.
- Transport: `hc connect` child processes speaking the framed protocol, the same way as `gateway/src/core.rs`. There are 4 connections on core a: main, controller, observer, and observer with resize_notifications.
- Remote leg: `scripts/m06-ssh-fixture.sh` (Docker sshd on 127.0.0.1, its own key and known_hosts, never `~/.ssh`). Core b ran `machine.add` with session `rea-m08-spike-r` inside the container.
- Command: `scratchpad/m08/heavy.sh 900 node scripts/m08/spike.mjs --remote`, which took 22 s.
- Cleanup was recorded in `spike.json` under `cleanup`:
  - `hc server stop` for a and b, with no device processes left and an empty runtime dir;
  - fixture container and volume removed, and its known_hosts line and config `Host` block taken out again;
  - run folder destroyed;
  - `/run/user/1000/herdr-core/default*.sock` inode and mtime identical before and after.

## Results

| id | fact | result | key evidence |
|---|---|---|---|
| a | Doc events are `{type:'doc', data:{name, version}, seq}` with no value | confirmed | Unfiltered: heard herdr-app, rea.control and other.doc. `docs:['herdr-app','rea.*']`: heard herdr-app and rea.control only, with 0 other.doc events, 0 terminal events and an empty snapshot. |
| a-remote | Doc events of an added machine are forwarded with `machine` | confirmed | `doc.set{on:'rmt'}` produced `{machine:'rmt', data:{name:'rea.control', version:1}}`. A write made **on the remote core itself** (its own `hc connect` through `machine.exec`, with the same core id as `machine.add`) also reached core b with `machine:'rmt'`. The docs filter applies to remote docs. A local doc has no `machine` field. |
| b | `observe:true`: DATA and AUTOMATIC_INPUT dropped, RESIZE ignored | confirmed | The observer sent `OBSDATA\r` (DATA), `OBSAUTO\r` (AUTOMATIC_INPUT) and RESIZE 61x17. None of it reached the screen, and the size stayed 80x24 (the program printed `24 80`). Controller DATA and AUTOMATIC_INPUT were delivered. The observer still received output. |
| c | `resize_notifications:true` gives core-to-observer RESIZE frames | confirmed | The attach result had `resize_notifications:true`. The first frame was the current size (80x24), then 90x30 after the controller resized. The plain observer and the controller got 0 RESIZE frames. A `size` event is emitted as well (the fallback source). |
| d | `terminal.label {k:''}` removes the label and emits `labels` | confirmed | After the clear, labels were `{rea.keep:'yes'}` and the event's `data.labels` had no `rea.k`. A `labels:{rea.k:'v1'}` subscriber also heard the clearing event (without a record). |
| e | Attaching or getting by name or alias reports the canonical `tN` | confirmed | `spk-main`, `t1`, `<core-name>/t1`, `<core-id>/t1` and `<core-name>/spk-main` all report `address:'t1'`, and events use `t1`. |
| f | An unfiltered subscribe hears terminal and doc events | confirmed | One stream carried created, foreground, size, labels and doc. |
| g | `rea.control` is accepted, null keeps the version, stale writes give `conflict` | confirmed | The versions went 0, 1, then null at 2 (`doc.get` gives `{value:null, version:2}`). A stale v1 gave `{code:-32000, data:{kind:'conflict', hint}, message}`, and v2 then wrote to 3. |
| h | `hc connect` with an explicit `HC_SESSION` starts only that session | confirmed | The runtime dir went from none, to `rea-m08-spike-a.sock`, to that plus `.holder.<hex>.sock` after the first terminal. The only processes were `herdr-core serve` and `hold`. The person's sockets were unchanged, and sandbox verify was ok. |
| i | `doc.set` latency with a 900 KiB herdr-app present | confirmed (measured) | See the latency section below. |
| j | `terminal.send` and `terminal.keys` inject input while a controller and an observer are attached | confirmed | Sent from a connection with no attach stream: `GOT:SENDINJECT` (0.9 s) and `GOT:keyz` (2.1 s). **The Hub and connector must gate send and keys themselves.** |
| k | Process identity facts | confirmed | `server.status`: pid (exe is the vendored core), core{id,name}, version, uptime_ms, holder{pid,instance,current,terminals}, live, finished. `terminal.get`: pid, created_ms, foreground{pid,name,argv,cwd}; at rest, foreground.pid equals pid. |

### Latency (i)

docs.json held 921,633 bytes.

| measurement | p50 | p95 | max |
|---|---|---|---|
| Small rea.control `doc.set` without the big doc (n=50) | 1.0 ms | 1.2 ms | 1.6 ms |
| Small rea.control `doc.set` with the big doc (n=50) | 6.9 ms | 15.2 ms | 116.5 ms (one outlier) |
| herdr-app 900 KiB rewrite (n=10) | 142 ms | 173 ms | |

- The doc event arrives about when the reply does: it is emitted after the atomic docs.json rewrite.
- `doc.get` of the 900 KiB document took 102 ms.
- Two earlier runs that I watched (scratch output) gave a p95 of 10.0 and 10.5 ms with the big doc present, and 119 to 129 ms for the 900 KiB rewrites.
- Every `doc.set` rewrites the whole docs.json, so the cost grows with the largest document. Lease writes remain cheap. Frequent herdr-app writes are the expensive path and should be coalesced.

## Fallback decisions

No fact was refuted, so none of the contract fallbacks are triggered:

- No `doc.get` polling.
- Endpoint-only enforcement is not forced by (b).
- `size` events are not the primary source for (c); they remain a confirmed backup.

Gate 17 can still PASS at core level. The same-user bypass stays: (j) shows that send and keys ignore attach roles, and any non-observe attach (desktop, `hc` CLI) can type.

## Extra observations (in `observations`)

- **obs-1:** when the last non-observe viewer detaches, the PTY returns to the core's headless size even though 2 observers stay attached. Here it went from 90x30 to 200x120, and the notified observer got a RESIZE 200x120. So demoting the only controller in place (re-attaching with `observe:true`) reflows the program unless another typing viewer stays. S10's demotion and fit=keep must account for this.
- **obs-2:** an observer's attach result reports the terminal's size, not the size the observer asked for.
- **a-remote:** when the machine line connects, every document subscriber on the adding core gets a `missed` notification with a fresh snapshot. Readers must re-fetch docs then, as the core says.
