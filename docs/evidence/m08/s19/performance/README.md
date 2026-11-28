# S19 performance run: summary

Everything here was run on this Linux host on 2026-11-28 (times +05:30). Each result says which run
it comes from:

- **full-run** and **full-run-fixed**: newly executed by the S19 performance part. Their figures are
  cited here from their own files.
- **full-run-review**: newly executed in the S19 performance review, round 1, with the updated
  harness.

Every command, with its start and end, is in [runs.json](runs.json). The review's findings and
outcomes are in [review.json](review.json). The raw samples and percentiles are in the folders below.

- Percentiles are nearest-rank values from `scripts/m08/measure.mjs`.
- The large sample files are compressed with gzip: read them with `zcat`.
- Memory figures are MiB (2^20 bytes): the sampler divides by 1024 and 1048576.

## What ran

`scripts/m08/s19-perf.mjs` ran at full scale three times.

**[full-run/](full-run/)** used the release Hub and connector built from `f6b4de8`.
- Ran 14:49:30–14:59:03.
- 18 checks passed and 0 failed.

**[full-run-fixed/](full-run-fixed/)** was the same run with the fixed Hub (S19-PERF-1 below).
- Ran 15:30:28–15:40:01.
- 19 checks passed and 0 failed.

**[full-run-review/](full-run-review/)** used the same fixed Hub binary (sha256 `f8ebc3e9…`) with the
updated harness. The harness now:
- waits for every stream after the outage
- checks the brief's 5 s reconnection target
- measures the burst's CPU over its exact window
- adds four 30 s desktop-window controls
- sorts missing status reports into late and not seen
- checks each client's first snapshot after the Hub restart
- records the real command

It ran 16:09:46–16:21:18 under heavy.sh, with rc=1:
- All 19 checks passed.
- The brief's Phase P target was met in 3 of its 4 legs and missed in 1: the streams after the outage.

The topology matched the brief:

- 3 clients, each with its own Hub session, sync socket and terminal streams. The clients are Node
  stand-ins for browser tabs and use the web app's reconnect schedules.
- Desktop A: the real release window on Xvfb, with its connector and core.
- Desktop B: a connector and core with no window, because only one GUI runs at a time on this host.
- The Hub core.
- 10 spaces: 5 made by desktop A's window and 5 made on the Hub through the web API.
- 20 terminals:
  - 14 fake agents that report working or done every 2 s
  - 3 `cat` echo terminals
  - 3 output terminals
- Network cuts through `scripts/m08/cutproxy.mjs`: one proxy for each desktop link and one for the
  clients.

**No run was scaled down.** The heavy.sh watchdog never stopped a job. Its stop threshold is a 1-minute
load of 14.

| Run | Peak 1-minute load | Lowest MemAvailable |
|---|---|---|
| full-run | 7.94 | 11 308 MiB (11.0 GiB) |
| full-run-fixed | 4.74 | 12 069 MiB |
| full-run-review | 4.60 | 12 204 MiB |

## Results of full-run-fixed and full-run

Each cell gives p50 / p95 / max in milliseconds. The full-run-fixed figure comes first, with the
full-run figure in [brackets] on every row.

| Measure | full-run-fixed [full-run] |
|---|---|
| Agent status (report → each client's sync event), baseline, n=1254 [1254] | 3 / 10 / 30 [3 / 10 / 53]; none missing (target p95 ≤ 1 s) |
| Agent status during the 50 MiB burst, n=24 [24] | 42 / 174 / 174 [59 / 206 / 206]; none missing |
| Agent status during 60 s of sustained output, n=1257 [1257] | 3 / 11 / 116 [3 / 12 / 114]; none missing |
| Keystroke echo (C3 → core → C3), baseline, n=711 [708] | 1 / 4 / 16 [1 / 7 / 36] |
| Keystroke echo during the burst, n=45 [51] | 42 / 204 / 204 [73 / 182 / 190] |
| Keystroke echo during sustained output, n=714 [711] | 1 / 26 / 85 [1 / 21 / 44] |
| 50 MiB burst (3 × 16.7 MiB, 2 watchers each) | 17.7–30.2 [17.6–29.3] MiB/s per watcher; every byte delivered (written bytes + 1 CR per line); delivery-delay p95 per watcher 96–178 [114–232] |
| Sustained output (256 KiB/s × 3 terminals × 60 s, about 45 MiB) | delivery delay 1 / 11 / 72, n=16760 [1 / 11 / 86, n=17276]; every byte delivered |
| Link reset on both desktops (5 rounds) | offline after 10 / 15 / 15 [10 / 41 / 41]; online after 1020 / 1217 / 1217 [989 / 1217 / 1217]; streams re-attached after 1524 / 1546 / 1570 [1545 / 1589 / 1589]; first echo after 1712 / 1773 [1653 / 1723] |
| Client-path reset (5 rounds × 3 clients) | sync caught up after 529 / 638 [575 / 666] (no snapshot needed); 95 [95] streams re-attached after 521 / 536 [524 / 551] |
| 10 s outage (connections refused), measured from `up` | links back after 3.9 s (A) and 5.9 s (B) [4.1 s, 3.9 s]; A's 8 streams after 5.5–5.6 s [all 11 after 5.5 s]; B's 3 streams had not re-attached when the metrics were taken 8.9 s after `up`, and later was not measured; first echo A 5.7 s, B not measured [5.6 s, 5.6 s]. **The brief's 5 s target was missed in both runs** (the streams, and B's link in full-run-fixed). |
| 5 s pause (bytes held) | no link went offline and no stream closed [same]; all 38 [40] echoes typed during the pause were answered, after the pause (max 4.8 s) [4.8 s]; agent status: 39 [39] reports (13 × 3 clients) got no event of their own before the agent's next report. These two runs cannot tell late from coalesced or lost (full-run-review below can). |
| Hub restart | the Hub answered after 461 [460] ms; the clients resynced after 623–694 [561–617] ms (epoch); the links came back after 941 / 1283 [1105 / 1260] ms (the Hub's log); streams re-attached after 576–1603 [543–1564] ms |

## Results of full-run-review

Newly executed in the review. The cells use the same format: p50 / p95 / max in ms.

| Measure | full-run-review |
|---|---|
| Agent status, baseline / burst / sustained | 3 / 9 / 109 (n=1254) / 47 / 144 / 144 (n=21) / 3 / 11 / 45 (n=1254); none missing |
| Keystroke echo, baseline / burst / sustained | 1 / 5 / 41 (n=708) / 62 / 134 / 157 (n=51) / 1 / 17 / 46 (n=714) |
| 50 MiB burst / sustained output | 19.9–29.6 MiB/s per watcher, delivery-delay p95 89–170 / delay 1 / 15 / 70 (n=17485); every byte delivered in both |
| Link reset (5 rounds) | offline 9 / 13 / 13; online 1062 / 1202 / 1202; streams 1527 / 1552 / 1594; first echo 1668 / 1733 |
| Client-path reset (5 rounds) | sync 556 / 634; streams 522 / 534 / 571; first echo 668 / 770 |
| 10 s outage, measured from `up` | links back after 4846 ms (A) and 4967 ms (B). The run waited (up to 60 s) for every stream: all 11 re-attached after 5532–5549 ms. First echo after 5774 ms (A) and 5590 ms (B). **5 s target: links met, streams missed (11 of 11 over 5 s).** |
| 5 s pause | no link offline, no stream closed; 38 of 38 echoes answered (max 4.8 s). Agent status: 39 reports got no event of their own before the agent's next report. 15 were **late**: their state arrived 3366–3964 ms after the report, at the moment the pause ended. 24 were **not seen**: all were desktop A's, superseded inside the pause by a later report whose event did arrive. That is consistent with coalescing to the latest state, but the run cannot tell coalescing from loss. |
| Hub restart | the Hub answered after 447 ms; resync after 606–660 ms; links after 930 / 1004 ms (the Hub's log), and the machines API said online at 969 ms; each client's **first** snapshot after the restart (606–659 ms) said offline for both; streams after 539–1556 ms |

### The brief's 5 s reconnection target (Phase P)

The brief says: "Reconnection within five seconds where the core and network are available". Each
leg is timed from the moment the network was back:
- link and client-path resets: from the reset (an `rst` leaves the path usable at once)
- the outage: from `up`
- the Hub restart: from the moment the restarted Hub answered

Figures for full-run, full-run-fixed and restart-fix were recomputed in the review from those runs'
own files (cited). full-run-review checks the target itself (newly executed).

| Leg | full-run | full-run-fixed | full-run-review | restart-fix, smoke scale (control / fixed Hub) |
|---|---|---|---|---|
| Link resets | links ≤ 1.2 s, streams ≤ 1.6 s: met | ≤ 1.2 s, ≤ 1.6 s: met | ≤ 1.2 s, ≤ 1.6 s: met | links ≤ 1.2 s, streams ≤ 1.6 s / links ≤ 1.1 s, streams ≤ 1.6 s: met |
| Client-path resets | sync ≤ 0.7 s, streams ≤ 0.6 s: met | ≤ 0.7 s, ≤ 0.6 s: met | ≤ 0.7 s, ≤ 0.6 s: met | sync ≤ 0.7 s, streams ≤ 0.6 s (both): met |
| 10 s outage | links 4.1 / 3.9 s; streams 5.54–5.55 s: **missed** | links 3.9 / **5.9 s**; streams 5.5–5.6 s, 3 not back after 8.9 s: **missed** | links 4.8 / 5.0 s; streams 5.53–5.55 s: **missed** | links **5.5 / 5.9 s**, A's streams 5.5 s, B's 3 not back when measured / links 3.1 / 3.8 s, streams 5.5 s: **missed** |
| Hub restart | links 0.6 / 0.8 s, streams ≤ 1.2 s: met | links 0.5 / 0.8 s, streams ≤ 1.2 s: met | links 0.5 / 0.6 s, streams ≤ 1.2 s: met | links **13.1 / 15.3 s**, streams up to **30.2 s** / links **13.6 / 14.2 s**, streams up to **15.1 s**: **missed** |

Why the outage leg misses the target: terminal streams retry on the web app's backoff (500 ms × 2ⁿ,
at most 15 s). That puts the attempts 0.5, 1.5, 3.5, 7.5, 15.5 and 30.5 s after the close. After a
10 s outage, the first attempt after `up` comes 15.5 s after the cut, which is 5.5 s after `up`, even
when the link is back sooner.

In the smoke runs the Hub restart also missed it. Their 25 s rounds had grown the connector's backoff,
so the links took 13–15 s to come back and the streams waited for their own next attempt. See the open
items.

### CPU and RSS

100 % = one core; RSS is in MiB. In each cell, the full-run-fixed value comes first, then [full-run],
then the full-run-review value after a semicolon.

The burst lasted about 1 s, so the "1 s sample" column is a single sample, and that sample was out of
step with the burst. In full-run-fixed it covered about 0.2 s before the burst and missed the burst's
last 0.27 s. So it understates the burst. The "exact window" column (full-run-review only) is the CPU
time each group used from just before `go` until every watcher had seen every end marker (0.91 s),
divided by that window.

| Process | Baseline CPU, p50 of 1 s samples | Burst CPU, one 1 s sample | Burst CPU over the exact window (full-run-review) | RSS, baseline p50 | RSS, peak over the whole run |
|---|---|---|---|---|---|
| Hub | 1 % [1 %]; 0 % | 26 % [21 %] | 30 % (0.27 CPU-s) | 36.5 MiB | 42.8 [41.6]; 42.2 MiB |
| Core A | 0 % [0 %]; 0 % | 53 % [44 %] | 66 % | 11.6 MiB | 23.1 [28.4]; 23.6 MiB |
| Core B | 0 % [0 %]; 0 % | 53 % [41 %] | 67 % | 8.6 MiB | 18.9 [21.1]; 18.0 MiB |
| Hub core | 0 % [0 %]; 0 % | 57 % [60 %] | 65 % | 9.3 MiB | 21.6 [21.2]; 22.4 MiB |
| Connector A | 0 % [0 %]; 0 % | 9 % [9 %] | 13 % | 10.4 MiB | 11.4 [10.9]; 11.6 MiB |
| Connector B | 0 % [0 %]; 0 % | 11 % [7 %] | 14 % | 10.4 MiB | 11.4 [11.5]; 11.4 MiB |
| Desktop window | 79 % [85 %]; 77 % | 50 % [37 %] | 68 % | 228.4 MiB | 230.5 [226.9]; 230.6 MiB |

In the exact window the cutproxies used 48 %, the harness 54 % and the 3 output writers 32–34 % each.
Every role and phase is in `run.json` → `metrics.resources`. The exact-window figures are in
`metrics.output_burst_cpu`.

### The desktop window's CPU (full-run-review controls)

full-run-review added four 30 s controls before the baseline. Each phase also breaks the window's CPU
down by thread group (`metrics.desktop_window_cpu`). The figures are p50 (p95).

| Phase | Window CPU | Of which llvmpipe threads (software rendering) |
|---|---|---|
| window-idle: the window up, no space or agent of this run yet | 1 % (4 %) | 0 % |
| agents-quiet: its 5 agent spaces, agents running but not reporting | 1 % (9 %) | 0 % |
| agents-working: every agent reported "working" once and holds it | 64 % (78 %) | 61 % |
| agents-done: every agent reported "done" once and holds it | 1 % (16 %) | 0 % |
| baseline: agents alternate working/done every 2 s | 77 % (133 %) | 73 % |

So the 0.8–1.1 cores the window used in the earlier runs did not come from an idle window.

- The window repaints continuously while an agent is "working". At 1 % when idle or done, it does not
  repaint continuously otherwise.
- Those repaints are rendered in software: llvmpipe threads, because Xvfb has no GPU.
- What repaints (for example a "working" animation) was not profiled.
- How much a real desktop with a GPU spends on these repaints was not measured.

## Bugs found and fixed

Details and tests are in [fixes.json](fixes.json).

1. **S19-PERF-1 (Hub):** after a restart, the Hub reported connector desktops online before their
   links were back.
   - The machines API and every resync snapshot said "online" at 0.44 s.
   - The links actually came back after 1.1–1.3 s in full-run (connector backoff reset by the 65 s
     rounds).
   - They came back after 13.6–15.8 s in the kept control run
     ([restart-fix/control-run.json](restart-fix/control-run.json), smoke scale, backoff grown).
   - Shake-down run 3 measured 16.4–18.6 s (cited excerpt:
     [shakedown/hub-restart-excerpt.json](shakedown/hub-restart-excerpt.json)).
   - A desktop that never reconnects stayed "online" indefinitely.
   - Fix: `machines::connectors_offline_at_start` at Hub start.
   - Tests:
     - A new gateway unit test, and the gateway suite passed.
     - The harness check failed before the fix ([restart-fix/control-run.json](restart-fix/control-run.json)).
     - It passed after the fix ([restart-fix/fixed-run.json](restart-fix/fixed-run.json),
       [full-run-fixed](full-run-fixed/), and [full-run-review](full-run-review/), which checks each
       client's first snapshot after the restart).
2. **S19-PERF-2 (web):** the most likely cause of the CI Firefox wait at `m08-sync.spec.ts:72`. See
   the next section.

## The second browser's panes: product slowness or test flakiness?

The panes themselves are fast, so this is not product slowness. The cold-click figures below are
p50 / p95 over the rounds where the click opened the space. Details are in
[pane-timing/summary.json](pane-timing/summary.json).

| Browser | Cold (new context) | Warm (same tab) |
|---|---|---|
| Chrome, 20 rounds | 118 / 137 ms; 152 ms with the fix | 33 / 41 ms |
| Firefox, 110 rounds before the fix | about 141–145 / 180–216 ms | 45–54 / 68–98 ms |

Blocking service workers made no difference in Chrome (chrome-sw-block against chrome-sw-allow).
Every Firefox variant ran with service workers allowed, so this says nothing about Firefox.

Resource limits for these runs:
- Browsers A and B ran in one Playwright process inside a systemd scope of 2 CPUs and 3 GiB.
- The Hub ran in its own scope of 2 CPUs and 2 GiB.
- The runner is now [`scripts/m08/s19-pane-run.sh`](../../../../../scripts/m08/s19-pane-run.sh) and the
  summary comes from `scripts/m08/s19-pane-summary.mjs`.

**The CI wait was most likely a click that opened nothing.** The CI evidence cannot show it: CI kept
only browser A's page, with no trace, screenshot or browser B errors.

Local Firefox reproduced such a miss in a different spec (`s19-pane-timing`), in 2 of 110 cold opens.
Both were in round 15, where the list first scrolls. In the instrumented miss:

1. The press landed on the new space.
2. 3 ms later, B's list dropped an "Unplaced" row and the page clamped its scroll by 64 px.
3. The release landed on the row above.
4. The click went to the rows' common parent: no navigation, no chunk load, no pane.

Whether B's list in the CI run was scrolled is unknown. Watching CI Firefox after the push is the
confirmation step (open item 5).

The flash itself is a product layout shift. Until B read the new layout, B's list showed the split's
new terminal as "Unplaced":
- It lasted 123–267 ms (p50 152–176 ms per run).
- It began 115–405 ms before the click.
- It happened in 100 of 100 instrumented Firefox cold rounds before the fix (30/30, 60/60 and the final
  spec's 10/10).
- Warm rounds make no split, so they cannot show the flash. They had 0 of 100.
- At page load, every terminal also flashed as Unplaced until the layout arrived.

The fix is `UNPLACED_GRACE_MS` (1.5 s) in `web/src/app/core/workspace-store.ts`, with 3 vitest tests.
After the fix:

- Unplaced flash in 0 of 60 Firefox cold rounds (firefox-fixed), 0 of 20 in the final spec, and 0 of
  20 Chrome cold rounds. Chrome's flash was not measured before the fix.
- No click missed in those rounds: Firefox 80 cold + 80 warm, Chrome 20 + 20.
- The final timing spec fails against the old build (10/10 cold rounds flashed) and passes against
  the fixed one.
- `m08-sync`, `m08-lease`, `m08-inbox`, `m08-mobile` and `workspace` passed in Chrome (13/13) and
  Firefox (13/13).

The CI records are cited in [ci-firefox-m08-sync.json](ci-firefox-m08-sync.json). Firefox failed 1
of 6 recorded executions; Chrome and WebKit passed 6 of 6.

## Gate inputs (for the lead; the gate table itself is not edited here)

- **Phase P reconnection within 5 s:** met for link resets, client-path resets and (at full scale) the
  Hub restart. **Missed** in three cases:
  - after the 10 s outage, in every run: streams 5.5 s, B's link 5.9 s once
  - after a Hub restart when the connector's backoff had grown (smoke control runs)

  Report it as a missed target, not as "19/19 PASS".
- **Gate 18** (status ≤ 1 s at p95, fake agents on two sandbox desktops): every run agrees. Baseline
  p95 was 9–10 ms and the burst p95 144–206 ms, with nothing missing. The gate's own evidence belongs to
  S11.
- **Gate 21** (offline recovery):
  - The proxy pause and the Hub restart recovered with no link offline and no stream lost.
  - The resync is correct after the S19-PERF-1 fix.
  - Status reports made during the pause were late or coalesced. The run cannot tell coalesced from
    lost.
  - Core restart, offline desktop edits and concurrent edits are other slices' evidence.

## Open items

1. **Terminal streams wait out their backoff after an outage** (web app).
   - Streams do not retry when the machine comes back online. So after a 10 s outage they return 5.5 s
     after `up` at best, which misses the 5 s target in every run.
   - When the link comes back later than 5.5 s, the streams wait for the next attempt:
     - In full-run-fixed, B's link was back 5.9 s after `up`, and its streams had not re-attached when
       measured 8.9 s after `up`.
     - By the schedule, the next attempt was 30.5 s after the cut, which is 20.5 s after `up`. That
       figure is inferred, not measured.
     - full-run-review, whose links came back within 5 s, measured 5.5 s for all 11 streams.
   - Suggestion: retry waiting streams on the sync socket's "machine online" event.
2. **Reconnection after a Hub restart depends on the connector's backoff.**
   - At full scale it was within 1.2 s.
   - In the smoke control runs the links took 13.1–15.3 s and the streams up to 30.2 s after the Hub
     answered.
   - Neither the connector nor the web app retries early when the Hub is back.
3. **The desktop window repaints continuously while an agent is "working".**
   - On Xvfb that costs about 0.6 of a core in llvmpipe; idle or done costs 1 %.
   - It was not profiled. Whether this is an intended animation, and its cost on a GPU desktop, are
     open.
   - `src/` is frozen, so there is no patch.
4. **Real hardware not covered.** These are Linux sandbox results only.
   - No Windows hardware, real phone or tablet was used.
   - Fake agents only; no real provider.
5. **Firefox CI after the push** confirms (or not) the S19-PERF-2 attribution.
6. **Docs not updated.** `SYNC-PROTOCOL`/`ECOSYSTEM` docs may need a line on both fixes.
7. **Disk.** Removable caches outside `docs`:
   - `.tools/m08/s19-perf/target` (793 MiB) and `.tools/m08/s19-perf/target-wt` (1.1 GiB): about
     1.9 GiB.
   - Playwright's Firefox 159 (v1572) in `~/.cache/ms-playwright/firefox-1572`, outside the
     repository: 317 MiB (332 MB) on disk, from a 113.5 MiB download. It is kept for future Firefox
     e2e runs unless the person wants it removed.
8. **Host snapshots.**
   - In every run the person's core sockets and state were unchanged.
   - full-run: `login.keyring`'s mtime moved at 09:25:11Z, 55 minutes after its previous write. That
     is the other program; no step used the keyring (the connectors used the file key store).
   - full-run-review: the host snapshot was identical before and after, and no process was left.
