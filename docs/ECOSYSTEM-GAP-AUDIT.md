# Ecosystem gap audit (M08 Phase A)

2026-11-26. Starting point: `e996580` on `feature/m08-unified-ecosystem`. That commit is
`feature/m07-web-gateway` `f28944c` plus the seven M07 deployment fixes, committed today as
`e996580` (local, not pushed). Brief: Phase A, `brief:294-327`.

In one paragraph: Herdr REA today is three separate core islands. The Linux desktop, the Windows
desktop and the deployed web gateway each talk to their own herdr-core, with their own machine
list. Two desktops that share one core already share spaces, tabs, panes, terminals, agent status
and seen/pinned state. The web shares none of that. Its gateway runs a private core in its
container, reads no core documents and ignores core events; the browser polls the terminal list
every 4 s. The
core itself has no authentication, no controller arbitration, no machine-state events and no
replay cursor. A Hub therefore has to supply identity, routing, event fan-out and control policy
on top of it, without inventing core methods.

## 1. Scope and method

### Sources read

| Source | What was used |
|---|---|
| Seven read-only audits, 2026-11-26: core protocol, desktop sync, gateway, web UI, M06/M07 status, dependencies, references | findings with file:line evidence |
| An adversarial verification pass on each audit | every key claim re-checked against code and live state; **where the verifier corrected a claim, this document uses the correction** |
| herdr-core source, `reference/Git-Repo-Clone/herdr-core` at `v0.1.22-1-g300a455` (crate 0.1.22) | protocol behaviour; cited as `core:<file>:<line>` under `crates/herdr-core/src/` |
| herdr-core 0.1.22 OpenRPC schema, `reference/Git-Repo-Clone/herdr-core/schema/hc.openrpc.json` (info.version 0.1.22, 36 methods; byte-identical to the audit copy `hc-openrpc-0.1.22.json`) | method list, params, descriptions; cited as `schema` |
| This repository at `e996580` | desktop (`src/`), gateway (`gateway/src/`), web (`web/src/`), docs |
| M08 brief, `reference/ChatGPT - Chat & Prompt/MILESTONE-08-MASTER-DEVELOPMENT-PROMPT.md` | Phase A scope, gates, prohibitions; cited as `brief:<line>` |
| FigCraft design, `design/herdr-rea-ui.figcraft` and its generator `design/build-figcraft.py` (outside git) | the 7 frames |
| Architecture doc, `design/herdr-rea-architecture.html` and `.pdf` pages 3, 6, 8, 10, 14, 17 (outside git) | the current documented model |
| GitHub state via `gh`, `docker ps/inspect/logs`, and facts checked by the lead on 2026-11-26 | release, PR, CI and deployment state |

`reference/` and `design/` paths are relative to the project folder that holds the reference
material, not to this repository.

**Schema warning.** The audit file `hc-schema-0.1.22.json` is the **0.1.18** API (32 methods), not
0.1.22. `hc schema` only sends `rpc.discover` to whichever core serves the caller's `HC_SESSION`
(`core:cli.rs:537-541`). With `HC_SESSION` unset on this host it reaches the official herdr-core
0.1.18 default-session core (`~/.local/bin/herdr-core serve`). If nothing listens, it autostarts a
core (`core:client.rs:76-123`). Nothing in this document cites that file as 0.1.22. Tools and
agents on this host must always set `HC_SESSION`.

### What was run, and what was not

- No builds. No tests. No requests to the deployed gateway. No `docker exec` into the container.
  `gateway.db` was not read.
- No REA core was contacted. Three audit passes ran `hc schema`, one read-only `rpc.discover`
  each. All three reached the host's official 0.1.18 default-session core (already running, so
  nothing was started, stopped or changed).
- No live `herdr-app` document was inspected. There is no `docs.json` for the `herdr-rea` session
  on this host, and no REA desktop core was running at audit time. The official default session's
  document was deliberately not read. The document shape below comes from serde code.
- The Windows host was not reached. The Windows checkout (`ac9739a`) was compared by diff only.
- Read-only commands that did run include: `git`, `gh` (including `gh release download` of two
  v0.6.0 assets into the scratchpad), `docker ps/inspect/logs/images` (token lines redacted), `ps`,
  `ls`, `find`, `grep`, `strings`, `pdftotext`, `sha256sum -c`, `cargo tree --offline --locked`,
  `cargo audit` against the local advisory DB.

Test results quoted anywhere below are historical unless stated otherwise:

| Result | Label |
|---|---|
| Gateway e2e 52/52, SSH 20/20, agents 9/9, lifetime 10/10, gateway unit 20, Playwright 10 passed + 2 skipped, web unit 4 | historical (M07 report, 2026-11-24) |
| ci-linux 567 passed / 5 failed / 2 ignored; ci-windows 514 / 5 / 1 (allow-listed) | GitHub CI on `f28944c`, logs read 2026-11-26, not re-run |

`e996580` has not been pushed, so no CI has run on it.

## 2. Current topology

```
  Browser (any device)
     |  HTTPS, Cloudflare Tunnel hostname (deployment/casaos/docker-compose.yml:4,18)
     v
  cloudflared (host) --> 127.0.0.1:8792 --> docker-proxy --> container :8787
                                                               |
  +-- container herdr-rea-gateway (image sha256:4eb541d363ca) -+-------------+
  |  herdr-rea-gateway 0.7.0 (Axum) + Angular web app                         |
  |     | child process `hc connect`, HC_SESSION=herdr-rea-web                |
  |     v                                                                     |
  |  herdr-core 0.1.22, session herdr-rea-web                                 |
  |     socket in tmpfs /run/rea (container-private)                          |
  |     machine list: its own (no machines file in its state dir)             |
  |  gateway.db: owner / sessions / audit                                     |
  +---------------------------------------------------------------------------+
          no link: no shared socket, no machine.add, no document access
  +-- Linux desktop (same host) ------+    +-- Windows desktop (other PC) --------+
  | Herdr REA 0.6.0 (GPUI)            |    | Herdr REA (GPUI), version unchecked   |
  | herdr-core session herdr-rea      |    | bundled core <exe>\core\,             |
  | doc "herdr-app" per machine       |    |   session herdr-rea                   |
  | machine list: its own             |    | doc "herdr-app"; machine list: own    |
  +-----------------------------------+    | inbound SSH: not set up, not checked  |
                                           +---------------------------------------+
  Also on the host: official herdr-core 0.1.18, default session (not part of REA).
```

The Linux box shows where the desktop runs, not a running instance. At audit time this host had no
Herdr REA desktop package, no app home `~/.config/herdr-rea` and no `herdr-rea` core state
(`dpkg -l`, `ls`; only the `default` and `rea-test` sessions exist under
`~/.local/state/herdr-core/`). The Windows host was not reached, so its installed version and its
SSH server state are unknown; Herdr REA itself never enables OpenSSH Server
(`docs/MOBILE-INTEGRATION-PLAN.md:10-12`).

| Component | Identity today | Core session | Machine list | Evidence |
|---|---|---|---|---|
| Linux desktop | v0.6.0 tag `57d5f94` -> `d6b308c`; GitHub release v0.6.0 is a **draft with Windows assets only**; v0.5.0 is Latest | `herdr-rea` | the local core's `machine.list` | `src/rea.rs:17`; lead, 2026-11-26 |
| Windows desktop | Windows checkout `ac9739a`, 14 commits behind main; its sync code (`mirror_sync`, `mirror`, `model`, `hc`, `window`, `terminal`, `mods`, `persist`) matches Linux, line endings aside | `herdr-rea`, bundled core in `<exe>\core\` | its own core's list | `src/rea.rs:21-25`; desktop-sync audit diff of `ac9739a` vs `f28944c` |
| Gateway + web | container `herdr-rea-gateway`, tag `0.7.0-uid1000`, image `sha256:4eb541d363ca`, built from exactly the changes now in `e996580`; healthy; read-only rootfs, 2 CPU, 2 GiB, pids 512 | `herdr-rea-web` (default and configured) | the container core's own list; its state dir has no machines file (inferred: none added) | `gateway/src/config.rs:85`; `deployment/casaos/docker-compose.yml:22,37-42`; `deployment/self-host/Dockerfile:43,47`; lead, 2026-11-26 |
| Deployed instance | **no owner account yet; the one-time setup token is still logged** (`REA_GW_LOG_SETUP_TOKEN=1`) | | | lead, 2026-11-26; `deployment/casaos/docker-compose.yml:23`; `gateway/src/main.rs:110` |
| PR #2 (M07) | OPEN at `f28944c`; ci-web, ci-windows and security-check pass; ci-linux fails on the 5 known headless GPUI layout tests | | | lead, 2026-11-26 |

An audit-time inference (the setup-token file was absent from the data folder) suggested the owner
existed. The lead's check on 2026-11-26 supersedes it: there is no owner yet.

Consequences:

- The web and the desktops share no terminal, document or machine. On the deployed instance
  terminals come from the browser (labelled `rea.client=web`, grouped under "Web") or from programs
  running inside the container. None carries a desktop `where` label, so none appears under a
  desktop space (section 5).
- The documented shared mode, "Host core" (run the gateway binary on the host with
  `REA_GW_CORE_SESSION=herdr-rea`, `docs/SELF-HOST-DEPLOYMENT.md:11`), is documented but not tested
  (M07 gate 14, `docs/MILESTONE-07-PLAN.md:26`; backlog in `docs/MILESTONE-07-HANDOFF.md:36-37`).
  In that mode the gateway acts as the host user.
- Machine names are aliases local to each core. The same SSH host added to two cores has two
  independent entries, possibly under different names (`schema` MachineView.name: "What this core
  calls it").

## 3. What already synchronizes when two clients share one core

### What "two clients on one core" means today

- Only one desktop window runs per `HERDR_APP_HOME`. A second launch raises the first and quits
  (`src/control.rs:93-107`, `src/main.rs:142`). Two desktops on one core therefore means two
  homes with the same `HC_SESSION`, or two computers whose cores are linked as machines.
- Desktop + web on one core needs the untested host-core mode (section 2).
- Remote machines' documents are read and written through the local core with
  `doc.get`/`doc.set {name:"herdr-app", on:<alias>}` (`src/mirror_sync.rs:76,94`). "Per machine"
  means per core session.

### Shared through the core

| Item | Mechanism | Two desktops | Desktop + web (host-core mode) | Evidence |
|---|---|---|---|---|
| Spaces: ids, names, folders, order within a machine | core document `herdr-app` | yes | **no**: the gateway never reads documents | `src/mirror.rs:9-25`; `gateway/src/core.rs:29` |
| Tabs: ids, names, order; pane split tree and split sizes; pane -> terminal address; mod panes | same document | yes | no | `src/mirror.rs:27-38`; `src/layout.rs:10-31,312-331` |
| Unknown space and tab fields | kept by `#[serde(flatten)] rest` | preserved on round trip | n/a | `src/mirror.rs:15-38`; test `src/mirror.rs:305-327` |
| Terminals: existence, lifecycle (created, lost, restarted, finished, removed), keep flag | core registry + `events.subscribe` | yes, pushed | yes, but polled every 4 s | `src/hc.rs:481-491`; `web/src/app/pages/workspace.ts:30,95,104` |
| Terminal output and input | `terminal.attach` streams | both can type | both can type (the browser controller is not exclusive at core level) | `core:viewers.rs:286-305`; `gateway/src/ws.rs:114-124`; `src/hc.rs:494-498` |
| Terminal size | core rule: the most recently active non-observe viewer sets it | yes | yes; a phone in control reflows the desktop | `core:viewers.rs:385-411`; `web/src/app/core/terminal-socket.ts:131-133` |
| Agent status (OSC 7501 `status`, `turn`) | core events / `status` field | yes, pushed | yes, from the poll | `core:viewers.rs:262-273`; `gateway/src/api.rs:330` |
| Seen/done: label `herdr.seen=<turn>` | terminal label, last writer wins | yes | **no**: web neither reads nor writes it | `docs/labels.md:16-49`; `src/window.rs:1716-1752` |
| Pins: label `herdr.pinned` | terminal label | yes | no | `src/window.rs:1988,3483` |
| Placement: labels `herdr.space`, `herdr.tab` | terminal labels; a desktop adopts a live labelled terminal that has no pane | yes | web ignores them; web-started terminals carry only `rea.client=web`, so no desktop adopts them | `src/window.rs:2446-2490,5596-5602`; `gateway/src/api.rs:387` |
| Label `where` = `"<space name> / <tab name>"` | written by the desktop for hc's picker and `ls` | informational | the web's only layout signal (section 5) | `src/window.rs:2022-2064` |
| Machine list and line state | the core's `machine.list` (no events) | same list; each desktop polls | same list; `/machines` and the admin page poll | `src/window.rs:758,783`; `web/src/app/pages/admin.ts:128-137` |

### Write rules that already apply

- **Document: compare-and-set, first commit wins.** `doc.set` sends the version it read. On error
  kind `conflict` the desktop re-reads, replaces that machine's spaces with the core's copy and
  drops its own unsent edit with the toast "Layout changed elsewhere / The other screen's layout is
  shown." (`src/mirror_sync.rs:94-101`; `src/window.rs:2166-2175,2199-2206`). The same discard
  happens on a plain read when a newer version arrives while a different local edit is unsent
  (`src/window.rs:2167-2172`). There is no merge and no operation queue (`src/mirror_sync.rs:1`).
  The granularity is the whole document, so edits to different spaces on one machine still
  conflict.
- **Labels: last writer wins.** `terminal.label` has no version (`docs/labels.md:48`).
- **Size: last active non-observe viewer.** Typing, resizing, attaching (unless `resumed`) or
  gaining focus makes a viewer active (`core:viewers.rs:91,286-296,348-351,385-411`).
- **Triggers.** One `events.subscribe` stream on the local core. Any `doc` or `missed` event marks
  every machine slot dirty (`src/hc.rs:127-137`; `src/window.rs:2080`). The drain loop runs every
  500 ms (`src/window.rs:814`). Writes flush from a 400 ms poll, right after each command and at
  the end of a divider drag. `machine.list` runs every 5 ticks (about 2.5 s) or when terminal
  events arrive (`src/window.rs:758,783`).

### Per screen and per browser (not shared)

| Where | What | Evidence |
|---|---|---|
| `view.json` | active space; selected tab per space; per tab: focused, before, zoomed, settled; recently closed spaces; fallback seen map | `src/mirror.rs:44-65`; `src/window.rs:594,1218-1226` |
| `window.json` | window bounds | `src/place.rs:41` |
| `settings.json` | preferences (Person) | `src/settings.rs:366-422,685-687` |
| `keys.json`, `programs.json`, `themes/` | key bindings, programs, custom themes | `src/keys.rs:114`; `src/programs.rs:170`; `src/settings.rs:103-118` |
| `layouts/<name>.json`, `layouts/.state/` | window chrome layout and its clicks (sizes, hidden, theme) | `src/window.rs:1183-1197`; `src/layout_sync.rs:1` |
| `shared.json` | mods' shared store: `layout`, `space.colors`, `sidebar.width`/`collapsed`, `agents.sort`, `workspace.panels`, `frame.welcomed` | `src/mods.rs:490-498` |
| `seen.json`, `data/<mod>/store.json` | fallback seen state, mods' localStorage (plaintext) | `src/window.rs:525,1549`; `src/mods.rs:1526-1529` |
| Alerts and sounds | ring only for terminals in this screen's spaces | `src/model.rs:564-572` |
| Browser | open tabs, active tab, split, side panel: component signals; nothing in localStorage; lost on reload | `web/src/app/pages/workspace.ts:46-49`; `web/src/app/core/api.ts:17` |
| Gateway process | which browser controls each terminal | `gateway/src/ws.rs:36` |

Space colours are per screen (`shared.json` `space.colors`) although spaces are shared. Settling a
tab is per screen by design.

`src/layout_sync.rs` (420 lines), which the brief lists next to `mirror_sync.rs`, is not network
sync. It reconciles the chrome layout file with per-screen clicks in `layouts/.state/`
(`src/layout_sync.rs:1`). Only `src/mirror_sync.rs` (191 lines) talks to the core.

## 4. What does not synchronize today, and why

| Not synchronized | Why | Evidence |
|---|---|---|
| Workspace between web and any desktop | The gateway reads no documents and drops all core notifications. On the deployed instance it also runs a different core. | `gateway/src/core.rs:29,149-159`; `deployment/self-host/Dockerfile:43`; `gateway/src/config.rs:85` |
| Workspace between the Linux and the Windows desktop | Separate cores. They meet only if one core `machine.add`s the other over SSH. Herdr REA does not set up inbound SSH on Windows (OpenSSH Server is the person's decision; the host was not checked), and the remote probe does not find REA's bundled core (`hc_missing`, section 6). | `core:machines.rs:240-255`; `src/rea.rs:21-25`; `docs/MOBILE-INTEGRATION-PLAN.md:10-12` |
| Machine lists | Kept per core in its own `state/machines.json`, keyed by local alias. The desktop keys slots by name and gives mods only `{name, layout}`. | `core:machines.rs:101-106`; `src/window.rs:2211-2223`; `defaults/herdr.d.ts:158` |
| Preferences, themes, key bindings | Files in each app home. The web has its own fixed tokens and no preferences. | `src/settings.rs:685-687`; `src/mods.rs:64-66` |
| Controller and observer state | An in-memory map in one gateway process. The desktop is not part of it. Lost on gateway restart. | `gateway/src/ws.rs:31-70` |
| Device identity | None anywhere. The desktop's only id is the telemetry `install_id`, which exists only while telemetry is on. Gateway sessions are browser cookies with user agent and peer address; the owner row is fixed at `id = 1`. | `src/telemetry.rs:643-655`; `gateway/src/auth.rs:315-316` |
| Needs You and seen state between web and desktop | The web derives "Needs you" from `status.state == 'blocked'` in its poll and ignores `herdr.seen`. Alerts are per screen on the desktop. | `web/src/app/pages/workspace.ts:123-126`; `src/model.rs:564-572` |
| Browser tabs and split | Component signals only | `web/src/app/pages/workspace.ts:46-49` |
| Agent install detection | Computed per request with `machine.exec`, never stored | `gateway/src/registry.rs:62-91`; `gateway/src/api.rs:422-445` |

Agent registry (Phase A item 8). Both the desktop and the gateway use the build-time registry
`defaults/programs.json` (`gateway/src/registry.rs:18-42`; `src/programs.rs:2-3,13`). The desktop
also layers the person's own `programs.json` from its app home on top (`src/programs.rs:2-3,170`);
the gateway does not. The gateway builds argv from the registry only. "Detection" in the gateway
means install detection (`command -v` in the machine's login shell,
`gateway/src/registry.rs:62-91`). Activity status always comes from the core, never from screen
text. Apart from those per-home `programs.json` overrides, there is no registry state to
synchronize. An Agents view across machines is new work (M08 gate 18).

## 5. Why the browser groups terminals by the `where` label

The chain, in code:

1. The gateway never calls `doc.get` or `doc.set`. Its capability list is `terminal.run`,
   `terminal.list`, `terminal.attach`, `terminal.kill`, `machine.list`, `machine.exec` and
   `server.status` (`gateway/src/core.rs:29`). A grep for `doc.`, `herdr-app`,
   `events.subscribe` and `terminal.label` in `gateway/src` and `gateway/tests` finds nothing.
2. It has no event subscription. Its channel-0 reader delivers only replies whose `id` matches a
   pending call and drops everything else, including notifications (`gateway/src/core.rs:149-159`).
3. So the only layout signal the gateway has is the labels that `terminal.list` returns. It passes
   them through in `GET /api/v1/terminals` (`gateway/src/api.rs:320-336`).
4. The desktop writes `where = "<space name> / <tab name>"` on every terminal it places, via
   `terminal.label`, as words for hc's picker and `ls`. The comment says the ids `herdr.space` and
   `herdr.tab` are what the app groups by (`src/window.rs:2022-2064`).
5. The web groups by machine (the address prefix before `/`, else "This computer"), then by
   `labels.where.split(' / ')[0]`. Without the label it falls back to "Web" (`rea.client=web`) or
   "Other" (`web/src/app/pages/workspace.ts:63-64`).
6. This was the M07 decision: `docs/WEB-ARCHITECTURE.md:22-24`; ADR-6 (gateway metadata only in
   SQLite: "Terminals, layouts and machines stay in herdr-core",
   `docs/ARCHITECTURE-DECISIONS.md:49-53`); M07 gate 10 PARTIAL,
   "spaces shown from desktop labels, not editable" (`docs/MILESTONE-07-PLAN.md:22`).

What follows from it:

- Two spaces with the same name merge. A ` / ` inside a space name splits it wrongly.
- The tab half is discarded. There is no split tree, tab order, active tab or remote-machine
  document.
- Spaces and machines without a live terminal vanish (`workspace.ts:105` keeps only `live`).
- A rename shows only after the desktop rewrites the label.
- On a core with no desktop attached, which is the deployed case, no `where` exists at all.
- Building M08 sync on `where` would inherit all of this. M08 must use the `herdr-app` tree and
  the `herdr.space`/`herdr.tab` ids.

## 6. herdr-core 0.1.22: capabilities and hard limits for M08

**Measured (S1 spike, 2026-11-26).** Every row below that M08 depends on was re-checked against a real sandboxed 0.1.22 core: 12 of 12 facts confirmed, none refuted, no contract fallback triggered. Evidence: [`evidence/m08/spike.json`](evidence/m08/spike.json) and [`evidence/m08/spike.md`](evidence/m08/spike.md); the follow-up contract changes are in [`evidence/m08/contract-amendments.md`](evidence/m08/contract-amendments.md).

The 0.1.22 API has 36 methods: `hello`, `server.status/stop/restart`,
`terminal.run/list/get/kill/rm/keep/label/read/attach/send/wait/keys/interrupt/put`,
`terminal.put_begin/put_chunk/put_finish/put_abort`, `templates.list`,
`machine.exec/add/list/connect/rename/rm`, `file.read/write/edit`, `doc.get/doc.set`,
`events.subscribe`, `rpc.discover` (`schema`). Nothing outside this list may be assumed
(`brief:317`).

| Area | 0.1.22 behaviour | Evidence | Consequence for M08 |
|---|---|---|---|
| Authentication | **None.** "Anyone who can connect to its API can run commands, read and change files, and control its terminals with that access." "There is no separate API password or per-client permission check." The only gates are OS-level (Unix 0700 directory, Windows pipe ACL). `caller`, hello `core{id,name}` and attach `observe` are self-asserted. The only access error, `denied`, appears at three sites, all restricting remote cores, none restricting local clients. | `reference/Git-Repo-Clone/herdr-core/docs/security.md:3-4,24`; `core:remote.rs:623,762,867` | The Hub is the only policy point. It must never pass raw core RPC through (`brief:474`). |
| Controller arbitration | **None.** Every non-observe viewer can type at once. `observe` is declared by the client on each attach. One input Gate per terminal only serializes agent input against human input. `terminal.send`, `terminal.keys` and `terminal.interrupt` inject input without attaching (`terminal.put` only writes a file beside the terminal: "Types nothing"). | `core:viewers.rs:286-305`; `core:api.rs:468-475`; `core:input.rs:1-2`; `schema` terminal.put | A browser lease alone is insufficient (`brief:649`). Enforcement needs every client, the desktop included, to cooperate through the Hub. Against local processes on the core's host it can only be advisory. |
| Documents | `doc.get {name, on?}` returns `{value, version}` (version 0 if never written). `doc.set {name, value, version, on?}` is strict compare-and-set: mismatch fails with kind `conflict`, and the current version is only in the message text. Success adds 1 (u64). `null` deletes the value; that write also adds 1, and the version is never reset ("Deletions retain their version"). At most 1 MiB per value. Names: 1-32 chars of `a-z 0-9 - _ .`, starting with a letter or digit, not id-shaped (e.g. `t7`). No `doc.list`, history, patch, transactions or per-document ACL. Every set rewrites the whole `docs.json` under the core lock. | `core:api/doc.rs:4-40`; `core:addr.rs:6-14`; `schema` doc.set | Keep core documents coarse. Live, high-rate state (focus, presence) belongs in the Hub, not in core documents. |
| Document events | Each successful `doc.set` emits `event {type:"doc", data:{name, version}}` with no value. Changes on added machines arrive with `machine:"<local name>"`, first hop only (a third core's are dropped). Delivered only to subscribers with no terminal, `children_of` or label filter, or that name the document in `docs` (0.1.22 only). | `core:events.rs:50-56,179-185`; `core:remote.rs:546-555`; `schema` events.subscribe | No polling is needed for documents. The 0.1.18 API has no `docs` param. If, as the app's comment says, released cores ignore unknown params (`src/hc.rs:469`; not tested, 0.1.18 source not available here), a docs-only subscription on a 0.1.18 core becomes an unfiltered stream. Check the version first. |
| Events, snapshot, missed | Reply: snapshot `{seq, terminals}` (no documents). Then `event`, `heartbeat` every 15 s, and `missed` + fresh snapshot for a subscriber that fell behind (framed: out of credit; plain: queue of 1024). Types: created, lost, restarted, keep, finished, removed, status, turn, title, labels, size, foreground, doc. | `core:events.rs:13,128-130,186-189,213-238`; `schema` | Re-read documents after subscribe, after `missed`, after reconnect. |
| Replay | **No cursor, no `since`, no replay.** `seq` is one in-memory counter per core process; it restarts with the process, and filtered subscribers see gaps. | `core:events.rs:16-20,186-188` | Durable catch-up and history live in the Hub. Never forward core `seq` to devices as a cursor. |
| Machine state | **No events** for connecting, connected, needs_login or unreachable. Only `machine.list`/`machine.connect` report it. A remote line coming back, or a `missed` from it, produces a local `missed` for document subscribers, the only indirect signal. | grep of every emit kind in `core:`; `core:remote.rs:405-411,534-537`; `core:events.rs:244-272` | The Hub must poll `machine.list` and push changes itself. |
| Routing | Visibility (lists, events, mirrors) and `on`-routed calls are **one hop**. A dialed-in core gets a `here_only` subscription, so the Hub cannot see machines a desktop added itself. Addressed terminal calls such as `D/x/t3` are not blocked by the code (only the first `/` is split); this is an undocumented loophole, not tested. | `core:events.rs:32-35`; `core:remote.rs:844-878`; `core:addr.rs:29-45` | Add every machine to the Hub directly. Do not treat "one hop" as a security boundary. |
| Machine lists | Per core, in `state/machines.json`. Names are local aliases. The remote core id is pinned: a different id on redial marks the line down. `machine.rename` breaks name-prefixed addresses; id-prefixed ones (`<core-id>/t7`) survive. `hc machine update` and `hc machine login` are CLI only: there is no `machine.update` method, and login maps to `machine.connect`. | `core:machines.rs:14-34,101-106`; `core:remote.rs:295-298,829-835`; `core:cli.rs:799-830`; `core:cli/machine.rs:6-21,126-139` | Key machines by remote core id, not by name. Do not merge machines because host names or IPs match (`brief:517`). |
| Identity | `core.id`: 128-bit random, kept in `core.json`. It resets when state is wiped or the OS machine id changes (clone detection also forgets terminals, peers, screens, files and execs). Terminal addresses (`t` + base-30 counter) are never reused within one core's state. No public process start time or attestation; only `pid`, `created_ms`, `foreground.pid` and `restarted` events. | `core:server.rs:123-169`; `core:terminals.rs:166-184,257-260` | Global terminal key: `(core.id, address)`. Process continuity claims must compare PIDs, not addresses. |
| Agent status | `status` events `{status, records, reported}` from OSC 7501 (state idle, working, done, blocked, error; blocked kind permission, question, auth), plus `turn` each time status leaves working. Never inferred from the screen. No inbox or acknowledgement state; read state is the app's `herdr.seen` label. | `core:viewers.rs:262-273`; `core:status.rs:12-20` | A Hub-wide Needs You inbox is Hub work, keyed by `(core.id, address)`. |
| Windows as a dialed machine | The remote command looks only for `.\AppData\Local\Programs\herdr-core\herdr-core.exe` (the upstream installer's location). REA bundles its core in `<exe>\core\` and its MSI installs to `%LOCALAPPDATA%\Programs\Herdr REA`. Result: `hc_missing`. `hc machine add --install` would place a second core. On Windows, an SSH-started core is refused when the SSH token is elevated and the user has a desktop session. On Unix, `hc connect` autostarts a core under the SSH login. | `core:machines.rs:240-255,378-383`; `src/rea.rs:21-25`; `packaging/windows/HerdrREA.wxs:27-29`; `core:platform/windows_session.rs:13-27` | Hub-dials-desktop over SSH does not work for a Windows REA desktop as shipped. Enabling Windows OpenSSH needs explicit approval (`brief:478`). |

What M08 can build on without core changes: framed `events.subscribe` with credit (the desktop
already does it, `src/hc.rs:481-491`), document CAS with push events, `observe` for watch-only
viewers, `resize_notifications` for observers, `(core.id, address)` as a stable key, OSC 7501
status, and `machine.list` state for polling.

## 7. Gateway gaps

Gateway: 2,331 lines of Rust in 8 modules (`gateway/src/*.rs` at `e996580`). 29 method+path routes under `/api/v1`
(`gateway/src/api.rs:50-78`; `gateway/src/main.rs:55`). One of them, `GET /attach/{*address}`, is the
only WebSocket, subprotocol `rea-terminal.v1` (`gateway/src/ws.rs:24`).

| Gap | Detail | Evidence |
|---|---|---|
| No device or bearer auth | Single owner (`CHECK (id = 1)`), browser cookie only, schema v1 with three tables: owner, sessions, audit. No devices table, no pairing, no per-device revocation. `migrate()` refuses a newer `user_version`, so after a v2 migration a 0.7.0 rollback will not start without a backup. | `gateway/src/auth.rs:18,307-324` |
| Auth chokepoints are cookie- and Origin-bound | `origin_ok` fails when Origin is missing (`api.rs:90-92`); `session()` reads the cookie only (`api.rs:94-97`); `change_guard` needs exact Origin + CSRF (`api.rs:100-110`). Setup and login decide on their own (`api.rs:140-188`). Native clients would have to forge an Origin. | `gateway/src/api.rs:90-110,140-188` |
| WebSocket Origin checked once | Origin is checked at upgrade only (`ws.rs:84`). The 30 s tick re-checks only the session, through a separate first-match cookie parser (`ws.rs:201-204,216-221`). Low impact today; bearer clients will need a credential-type branch here. | `gateway/src/ws.rs:84,201-221` |
| No documents | No `doc.get`/`doc.set`, no CAS or conflict API, no validation against the desktop's Document model. `MAX_BODY` is 256 KiB against 1 MiB documents. | `gateway/src/core.rs:29`; `gateway/src/api.rs:18` |
| No events | Channel-0 notifications are dropped; there is no `Core::subscribe`. Only `Core::attach` registers a stream today, so a subscribe function must register its channel, grant credit and reassemble JSON lines, as `src/hc.rs:107-145` does. | `gateway/src/core.rs:149-159,222-244` |
| Polling | The workspace polls `GET /terminals` every 4 s while visible; the admin page polls `/machines` every 3 s while any machine is not connected. `terminal.list` has a 15 s timeout across SSH machines. | `web/src/app/pages/workspace.ts:30,95`; `web/src/app/pages/admin.ts:128-137`; `gateway/src/api.rs:323` |
| Rate limit and client IP behind the proxy | Failures are keyed by the TCP peer (`ConnectInfo`); `X-Forwarded-For` and `CF-Connecting-IP` are never read. Behind cloudflared -> docker-proxy every client probably shares one peer address, so 5 failures in a sliding 600 s window would lock out everyone, and every session records the same address. Inferred, not observed. | `gateway/src/auth.rs:22-24,164-177`; `gateway/src/api.rs:144,172`; grep for forwarded headers: 0 hits |
| Controller keyed by the raw address string | `claim()` runs before attach and keys on the URL path. The core accepts `t7`, a name, or `machine/t7`, so `/attach/t3` and `/attach/<name>` probably give two controllers (plausible, not tested). The canonical address from the attach result is never used. The map is in memory and lost on restart. | `gateway/src/ws.rs:50-62,114,124`; `gateway/src/api.rs:338-340`; `gateway/src/core.rs:243` |
| Capability check incomplete | `USES` omits `machine.add`, `machine.connect` and `machine.rm`, which `api.rs:292,302,316` call. | `gateway/src/core.rs:29` |
| One core only | `State` holds one `CoreHandle`; fan-out to several cores needs a map of handles or the core's own `on` routing. | `gateway/src/main.rs:25-30`; `gateway/src/core.rs:279-300` |
| Web-started terminals have no placement | Labels are only `{rea.client: web}`. | `gateway/src/api.rs:387` |
| Setup token logging | `REA_GW_LOG_SETUP_TOKEN=1` logs the token until the owner exists. Deployed with it on and no owner yet. The brief restricts this to initial setup and asks to disable it afterwards. | `gateway/src/main.rs:110`; `brief:1010-1012` |
| Agent task argv | The client's `task` is appended as a raw positional argument. For agents without a task flag, a task starting with `-` is parsed as an option. | `gateway/src/registry.rs:49-55`; `gateway/src/api.rs:366` |
| Git hardening | Textconv and clean/smudge filters are not disabled; repository discovery is not bounded, so a root inside a larger repo acts on the enclosing repo. Hooks run on commit (documented). | `gateway/src/workspace.rs:147-162` |
| Open review findings (P2) | Unmerged `u ` porcelain records never reach Changes; `REA_GW_ORIGINS` does not follow `REA_PORT`. | `gateway/src/workspace.rs:180-191`; `deployment/self-host/compose.yaml:18,20` |
| Minor | `display {"client":"herdr-rea-web"}` is not a Display schema field (works in production, so presumably ignored). Frames arriving after detach stay in `Routes.early`, up to 1024 per channel (plausible, low). | `gateway/src/core.rs:229-230,173-178` |

## 8. Desktop gaps

| Gap | Detail | Evidence |
|---|---|---|
| No device identity | No device id, no Hub URL or token setting, no outbound connector. | `src/telemetry.rs:643-655` |
| OS credential store unused | GPUI already has `write_credentials`/`read_credentials`/`delete_credentials` (Secret Service through oo7 on Linux, `CredWriteW` on Windows, Security.framework on macOS). Nothing in `src/` calls them. No new crate is needed. | `vendor/gpui-pre/src/app.rs:1680-1697`; grep in `src/`: 0 hits |
| No native TLS/WebSocket client in the app | TLS exists only inside gpui-shell for mods. A native Hub client should use rustls >= 0.23.46 and rustls-webpki >= 0.103.17, which means landing the `deps-wt` lockfile first. | deps audit; `~/herdr-rea-linux/deps-wt` Cargo.lock |
| Mods lack core RPC and credentials | No allowlisted `herdr.core()` and no secret storage. The hc 0.1.22 CLI has no `doc` subcommand and `herdr.hc` takes no stdin. The only route is unrestricted `herdr.exec` of a shell pipeline into `hc connect`, which is neither safe nor convenient. `localStorage` and `shared.json` are plaintext. Mods have unrestricted execute and network grants, so a connector mod holding Hub credentials would expose them to every mod. | `src/mods.rs:1187-1225,1482-1483` |
| Top-level document fields dropped | `Document` has only `spaces` and no catch-all, so unknown top-level keys vanish on the next desktop write. Unknown node fields are dropped too; an unknown node type fails to decode and blocks the slot. Hub metadata must go in a separate document name or per-space/per-tab fields. | `src/mirror.rs:9-13`; `src/layout.rs:355-431`; `src/mirror_sync.rs:80` |
| Every doc event re-reads every machine's document | The event's `name` and `machine` are not inspected. A Hub writing other documents on the same core would cause needless re-reads. | `src/hc.rs:136-137`; `src/window.rs:2080` |
| Machines keyed by alias | Slots and mods use the local name; the permanent id is used only to normalize `parent`. | `src/window.rs:2211-2223`; `src/hc.rs:87-94`; `defaults/herdr.d.ts:158` |
| Always a full controller | Attaches without `observe` and sends raw DATA. No hook to watch only when another device holds control. | `src/hc.rs:494-498,512-524`; `src/terminal.rs:429,682-690` |
| Conflict drops the whole edit | First commit wins; the loser's edit is not re-applied. A terminal created by a losing edit keeps running and is re-placed only if its labels still match a space. | `src/window.rs:2199-2206,2447-2456` |
| No preference sync | Candidates to share: theme, appearance, colors, fonts and weights, ligatures, line height, cell width, minimum contrast, copy on select, pane scrollbars, UI font, `sounds.enabled`, plus custom theme files. Keep per device: zoom, core path, sound file paths, `option_as_alt`, scroll speed, telemetry, `clipboard_write`. | `src/settings.rs:366-422`; `src/main.rs:236-241` |
| Windows control socket | Bound without an explicit ACL (Unix gets the M06 0700/0600 hardening). Matters only if it becomes a connector entry point. | `src/control.rs:59-63` |
| Document size | No size check before `doc.set` (limit 1 MiB). | `src/mirror_sync.rs:94` |

## 9. Web gaps against the 7 FigCraft frames

The web app is about 1,600 lines of TypeScript, HTML and CSS, specs excluded: Angular 22 signals, xterm.js 6,
four routes (`setup`, `login`, `admin`, `''` workspace) and a wildcard
(`web/src/app/app.routes.ts:18-24`). FigCraft has exactly 7 frames in total
(`design/build-figcraft.py:494-497`). Two are desktop frames.

| Frame | Size | Exists in the web today | Missing |
|---|---|---|---|
| Desktop · Workspace | 1440x900 | Desktop frame. The web workspace is the analogue: sidebar with spaces (by `where`) and an Agents rail, tabs, a two-tab split, status bar | Needs-you card, space tiles and colours, real machine status (the dot is hard-coded, `workspace.html:12`), split tree, pane state pills, inline answer bar, tab status dots |
| Desktop · Command palette + Changes | 1440x900 | **Exists:** Ctrl+K palette with "Split right" (`workspace.ts:74-88`); Changes panel with stage and explicit commit (`ui/panels.ts:195-295`) | Arrow-key selection (Enter runs item 0, `workspace.html:130`; capped at 12, `workspace.ts:87`), split down, shortcut hints, STAGED/CHANGES sections with counts, ahead/behind, "Commit N files", line-numbered diff, Changes badge |
| Web · Browser access | 1440x960 | Nothing comparable; `''` opens the terminal workspace directly; machines only as an `/admin` table (Name, Reached as, State, Core) | Home overview: top nav (Home, Spaces, Agents, Machines), search, avatar, greeting with counts, Needs-you banner, machine cards (latency, OS and core, last seen, counts), Spaces table (branch, agent state, last active) |
| Tablet · Terminal + key bar | 1180x820 | **Exists in part:** at 1180 px the web docks a 268 px sidebar; the touch key row exists (`ui/terminal-view.ts:22-26`) | 761-1100 px uses a drawer instead of a docked sidebar (`workspace.css:59-67`); keys are 36 px high against 44 px (`ui/terminal-view.css:12`); no Split key |
| Mobile · Spaces | 390x844 | Hamburger drawer listing terminals by space | Spaces screen, bottom tab bar (Spaces, Agents, Machines, Settings), per-space subtitles (tab count, branch, last active), machine groups with latency |
| Mobile · Terminal | 390x844 | **Exists in part:** full-screen terminal with key row and observe banner | Back header with space name, tab strip with status dots, inline "is asking" card, Aa key |
| Mobile · Agents inbox | 390x844 | Nothing; the Agents rail only opens a terminal on click | NEEDS YOU cards, RUNNING list with sub-status and elapsed time, START AN AGENT buttons |

Cross-cutting web gaps:

- **Data.** Polling instead of push; grouping by `where` text (section 5); no deep links (no route
  params); `error` status shown raw (`workspace.ts:123-126`).
- **Needs You.** Only a label for `blocked`. FigCraft puts Approve/Deny/Yes/Always/No in 6 places
  (`design/build-figcraft.py:117,176-177,294,342,416-417,436`), while the documented policy is
  "the gateway never answers for you" (`docs/WEB-TROUBLESHOOTING.md:11`). Any answer action is
  input injection into an agent PTY: it must go through the controller check, never be queued or
  replayed (`brief:582-589`), never auto-select "Always" (`brief:701`) and never be inferred from
  terminal text (`brief:697`). No PWA push exists.
- **Control and presence.** The UI never names the controller ("taken by another device" only).
  There is no release or request. Every opened tab mounts a WebSocket even while hidden, and can
  hold control (`workspace.html:63-68`; `workspace.css:40-41`). The controller's resize applies to
  everyone.
- **Tokens.** The web uses the desktop's graphite palette with Geist and JetBrains Mono
  (`web/src/styles.css:2-22`; `docs/DESIGN-SYSTEM.md:109-111`). FigCraft uses Inter and Liberation
  Mono, a teal primary `#2dd4bf` and an orange attention family `#f5a55b`. The only shared hex is
  the border `#24262b`. `--accent` is defined but unused; the primary button is near-white.
- **Tests.** Vitest: 1 trivial test + 3 TerminalSocket tests, including "observers cannot type".
  Playwright: 4 tests on chrome, firefox and webkit (historical (M07 report, 2026-11-24): 10
  passed, 2 skipped). They drive setup, sign-in, the workspace, Files, Changes, the palette and
  settings end to end (`web/e2e/workspace.spec.ts:43,77,106,130`), but the workspace, panels, admin
  and auth pages have no component test, and no browser test exercises the Take control banner
  (`web/src/app/ui/terminal-view.html:1-5`).

What FigCraft does not cover: no text node for pairing, server connection, device management, sync
status, conflict, revoked device, authentication required, or controller/observer and takeover
(scan of 309 text nodes). The brief requires these states (`brief:761-771`) and the Ecosystem
Settings screens (`brief:831-873`). They need a separately named revised design, with the original
reference archive preserved (`brief:1205-1207`).

## 10. Documentation drift

| Document | Says | Actually | Evidence |
|---|---|---|---|
| `docs/CROSS-PLATFORM-PROTOCOL.md:23`; `design/herdr-rea-architecture.html:275` | `herdr-app` layout: "last writer wins" | Versioned compare-and-set; the first commit wins and the loser's edit is dropped | `src/mirror_sync.rs:94-101`; `src/window.rs:2199-2206` |
| `docs/CROSS-PLATFORM-PROTOCOL.md:24` | `hc events` carries "machine state changes" | 0.1.22 emits no machine-state events | section 6 |
| `docs/RECONNECT-ARCHITECTURE.md:5-7` | On loss the core "reports `reconnecting`"; states reach the app "through `hc machine ls` / the core's events" | MachineView.state is connecting, connected, needs_login or unreachable; the app polls `machine.list` | `schema` MachineView; `src/window.rs:758,783` |
| `docs/CROSS-PLATFORM-PROTOCOL.md:22` | Machine methods include "login, update" | Both are CLI only; login maps to `machine.connect` | `core:cli.rs:799-830`; `core:cli/machine.rs:6-21` |
| `docs/ARCHITECTURE-DECISIONS.md:78-82` (ADR-10) | Native clients can reuse `/api/v1` cookie auth unchanged | Changes and the WebSocket require an allow-listed Origin header | `gateway/src/api.rs:90-110`; `gateway/src/ws.rs:84` |
| `docs/GATEWAY-SECURITY.md:19` | Logging: no tokens | False while `REA_GW_LOG_SETUP_TOKEN=1` and no owner exists (deployed state) | `gateway/src/main.rs:110` |
| `docs/WEB-ARCHITECTURE.md:22-24` | Desktop spaces appear "on a shared core session" | True only in the untested host-core mode; the deployed core is separate | section 2 |
| `docs/MASTER-ROADMAP.md:28-30` | M06 "PR #1 open; not tagged"; M07 "16/25; branch not pushed"; 08-09 Android/iOS | PR #1 merged and tagged; M07 17/25 with PR #2 open; M08 is the Hub | `docs/MILESTONE-07-PLAN.md:39`; lead, 2026-11-26 |
| `docs/MILESTONE-07-HANDOFF.md:28,37,43-44` | Linux assets "from CI or `dist/linux`"; WebKit in backlog; next milestone "08 Android" | `dist/linux` was built from `a1f58d8` (no static Geist weights); the matching set is `~/herdr-rea-linux/release/v0.6.0/linux`. WebKit passed in CI. M08 is the Hub. | m06-m07 status audit |
| `design/herdr-rea-architecture.html:210`; `docs/MOBILE-INTEGRATION-PLAN.md:7-9`; `docs/android/FUTURE-ANDROID-ARCHITECTURE.md:24` | "No Herdr REA cloud and no relay"; state only in the cores | Still true today, but the M08 Hub changes it; needs an ADR before implementation (`brief:376`) | references audit |
| `brief:570` | "the existing per-core last-writer-wins document behavior" | Compare-and-set (first row of this table) | as above |
| `web/e2e/workspace.spec.ts:3`; `docs/WEB-FEATURE-PARITY.md:5` | Browsers: Chrome and Firefox | Config and CI also run WebKit | `web/e2e/playwright.config.ts:9-14` |

## 11. Classification

Classes:

- **M07 closure**: part of an original M07 gate or an M06/M07 release dependency (Phase 0, `brief:201-290`).
- **M08 ecosystem**: new account- or device-level function required by the 30 M08 gates
  (`brief:1215-1273`; cited as G1-G30).
- **Out of scope**: needs an upstream herdr-core change, belongs to a later milestone, or is
  excluded by the brief.

| # | Gap | Class | Gate | Notes |
|---|---|---|---|---|
| 1 | Space create and edit from the browser | M07 closure | M07 10; G12 | Needs the document proxy (row 25); one foundation serves both |
| 2 | Tab and pane parity in the web (split down, nested tree) | M07 closure | M07 10; G13 | |
| 3 | File upload and download | M07 closure | M07 11; G23 | |
| 4 | Worktree creation from the browser | M07 closure | M07 12 | Listed under the gate 12 note |
| 5 | Desktop + browser shared-core test (host-core mode) | M07 closure | M07 14 | The base case for continuity |
| 6 | ci-linux red on the 5 headless GPUI layout tests | M07 closure | M07 23; G29 | Person decides fix or allow-list; red on main too |
| 7 | v0.6.0 release: draft, Windows assets only; Linux set must come from `release/v0.6.0/linux`; `SHA256SUMS.txt` name clash | M07 closure | M07 1; G1 | Publication needs approval (`brief:267`) |
| 8 | Real devices and installed-PWA tests | M07 closure | M07 16, 17; G25 | Person |
| 9 | Verified v0.7.0 artifacts | M07 closure | M07 25; G30 | |
| 10 | No owner on the deployed instance; setup token still logged | M07 closure | G2, G28 | Person creates the owner; then set `REA_GW_LOG_SETUP_TOKEN=0` (`brief:1010-1012`) |
| 11 | Rate limit keyed by the proxy peer address | M07 closure | M07 20; G28 | Trusted-proxy handling also serves device audit (row 27) |
| 12 | Controller key is the raw address string | M07 closure | M07 14; G17 | Canonicalize from the attach result |
| 13 | Open P2 findings: `u ` records; `REA_GW_ORIGINS` vs `REA_PORT` | M07 closure | M07 12, 18 | |
| 14 | Agent `task` passed as a raw argv element | M07 closure | M07 20 | |
| 15 | Git textconv/filters; unbounded repository discovery | M07 closure | M07 20; G23 | |
| 16 | `USES` omits `machine.add/connect/rm` | M07 closure | M07 3 | |
| 17 | Desktop advisories: `deps-wt` lockfile (19 -> 1) unvalidated; RSA `rsa 0.10.0-rc.18` dormant, needs an `llrt_crypto` patch; main still pins cargo-audit 0.21.2 | M07 closure | M07 20; G1, G28 | `brief:232-252`; Windows CI needed |
| 18 | Stale status docs and drift in section 10 | M07 closure | M07 24; G30 | Phase T forbids leaving them (`brief:1330`) |
| 19 | Gateway minor: `display` field; `Routes.early` growth | M07 closure | M07 3 | Low |
| 20 | No device identity, pairing, bearer tokens or per-device revocation in the gateway | M08 ecosystem | G4-G8, G27 | v2 migration; credential branch in `origin_ok`, `session`, `change_guard`, the WebSocket and its re-check; pairing endpoints with their own rate limit |
| 21 | Desktop: no device id, Hub setting or connector; credential store unused | M08 ecosystem | G5-G7 | GPUI credentials API already present |
| 22 | Desktop: no native TLS/WebSocket client | M08 ecosystem | G5, G6, G14 | Build on the `deps-wt` rustls versions (row 17) |
| 23 | Hub cannot reach desktop cores: separate cores; inbound SSH on Windows not set up by REA (host not checked); `hc_missing` for REA's bundled core | M08 ecosystem | G14-G16 | Compare outbound connector, private network, approved SSH (`brief:447-478`); no public connector endpoint by default (`brief:1014`) |
| 24 | No event relay: notifications dropped; no Hub cursor | M08 ecosystem | G12, G13, G18, G21 | `Core::subscribe`, resubscribe after loss, SSE or WS to clients |
| 25 | No document proxy with CAS (409 on `conflict`), 1 MiB body, schema validation | M08 ecosystem | G12, G13 | Must not be a competing writer (`brief:572`) |
| 26 | Web groups by `where` text instead of the `herdr-app` tree and `herdr.space`/`herdr.tab` ids | M08 ecosystem | G11-G13 | Section 5 |
| 27 | No central machine registry; per-core alias lists; no duplicate reconciliation | M08 ecosystem | G9, G10 | Key by remote core id |
| 28 | Gateway holds one core handle | M08 ecosystem | G9, G14-G16 | |
| 29 | Web-started terminals lack `herdr.space`/`herdr.tab` | M08 ecosystem | G16 | With `herdr.space` set, a desktop adopts them, but only on a core it reads (its own or a machine it lists) |
| 30 | Top-level document fields dropped by the desktop | M08 ecosystem | G12 | Separate document name or per-space fields |
| 31 | Desktop re-reads all documents on any doc event | M08 ecosystem | G12; perf (`brief:1074-1104`) | Use the event's `name`/`machine`; `docs` filter only on 0.1.22 cores |
| 32 | Whole-document conflict drops the loser's edit | M08 ecosystem | G21 | Retry with intent or space-level merge, plus conflict UX |
| 33 | Cross-client controller enforcement; desktop always a full controller; `send`/`keys` bypass | M08 ecosystem | G17 | Hub lease the desktop honours (attach `observe`); advisory against local processes |
| 34 | No controller identity or presence; map lost on restart | M08 ecosystem | G17 | |
| 35 | PTY size policy across devices; hidden web tabs hold sockets and control | M08 ecosystem | G17, G25 | Observers must not resize (`brief:653`) |
| 36 | No machine-state events | M08 ecosystem | G9, G21 | Hub polls `machine.list` and pushes |
| 37 | Needs You inbox across machines; safe answer semantics | M08 ecosystem | G19 | Keyed by `(core.id, address)`; `herdr.seen` already shared |
| 38 | Agents view across machines, including `error` and unknown states | M08 ecosystem | G18 | |
| 39 | Shared settings with an allowlist and per-device overrides | M08 ecosystem | G20 | Theme files must travel with the theme name |
| 40 | Mod host API: allowlisted core RPC and credentials | M08 ecosystem | G5-G7 | Only if the connector is built as a mod |
| 41 | Web Home, Spaces, Agents, Machines; mobile bottom tab bar; tablet docked sidebar; 44 px keys; palette and Changes parity; tokens | M08 ecosystem | G24, G25 | Section 9 |
| 42 | FigCraft has no ecosystem states | M08 ecosystem | G24 | Revised, separately named design |
| 43 | ADR replacing "no server, no relay"; roadmap renumbering (M08 Hub, M09 Android) | M08 ecosystem | G3, G30 | |
| 44 | Host-core mode makes the gateway act as the host user | M08 ecosystem | G3, G28 | Threat model revision if used |
| 45 | Windows control socket without explicit ACL | M08 ecosystem | G28 | Only if it becomes a connector entry point |
| 46 | Core-level exclusive controller, lease, viewer presence events | Out of scope | | Upstream herdr-core; do not invent methods (`brief:317`) |
| 47 | Event replay cursor; machine-state events; `doc.list`, history, patch | Out of scope | | Upstream; the Hub compensates (rows 24, 36) |
| 48 | Multi-hop routing and federation | Out of scope | | Upstream; add every machine to the Hub directly |
| 49 | Multi-user accounts and RBAC (`owner CHECK (id = 1)`) | Out of scope | | `brief:439`; later roadmap |
| 50 | Native Android and iOS clients | Out of scope | | `brief:45,1342`; M09 and later |
| 51 | Advanced orchestration AO-01 to AO-18 | Out of scope | | Preserve the backlog (`docs/ADVANCED-ORCHESTRATION-BACKLOG.md`) |
| 52 | Full source replication across devices | Out of scope | | `brief:825` |
| 53 | Cloudflare Access in front of the deployed instance | Out of scope | | The person's deployment decision; app auth must not be weakened because of it (`brief:1018`) |
| 54 | Untracked `website/` in the Windows checkout (Craft Anything copy of GitHub pages) | Out of scope | | Not applicable to the app |

Properties that already hold and must be kept: neither the web client nor the gateway queues or
replays terminal input (`web/src/app/core/terminal-socket.ts:124-128`;
`gateway/src/ws.rs:168-173`); reconnect never restarts programs
(`docs/RECONNECT-ARCHITECTURE.md:9-10`); standalone desktops work with no server (G26).

## 12. Decisions left to MILESTONE-08-PLAN.md

1. Reach: does the Hub dial desktop cores (SSH, needs approvals and a Windows install-path
   answer), or do desktops connect out to the Hub (connector, no inbound ports)?
2. Authority: does the Hub proxy each core's `herdr-app` document as the source of truth, or keep
   its own model and project it into the core documents?
3. Control: is a Hub lease that the desktop honours, advisory against local processes, acceptable
   for G17, given that a core change is out of scope?
4. Answers: what exactly do Approve, Deny and Always send, and who may press them while another
   device holds control?
5. Size: who owns the PTY size when several devices attach?
6. Design: adopt FigCraft tokens (teal/orange, Inter) or keep the graphite tokens; who designs the
   ecosystem states?
