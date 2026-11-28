# Synchronization feature parity (M08 Phase A)

Date: 2026-11-26. Branch `feature/m08-unified-ecosystem`, starting commit `e996580`
(`feature/m07-web-gateway` `f28944c` plus the seven M07 deployment fixes, committed today; local,
not pushed). This file is one of the three Phase A outputs of the M08 brief (brief:294-325).

For each item it records what each client does today, whether anything is shared, what M08 must
deliver, and who owns the value. It is a matrix, not a design. It closes no M08 gate.

## How to read this

| Column | Meaning |
|---|---|
| Item | One feature or piece of state. |
| Windows desktop today | The desktop source at `e996580`, built for Windows. See "Baseline" for why this is the same code as Linux. Behaviour on the person's Windows PC was not observed. |
| Linux desktop today | The same source, built for Linux. "Same" means the code path is shared. |
| Web today | Gateway 0.7.0 and the Angular app at `e996580`. The deployed container (image `sha256:4eb541d363ca`) was built from exactly these changes. |
| Shared across clients today? (how) | Whether two clients see the same value, and through what (core document, core label, core terminal, nothing). |
| M08 target | The brief's requirement and gate number. "Proposed" marks a mechanism this audit suggests and the brief does not fix. |
| Authority | Who owns the value: a core (session, document or label), a file in the app home, `gateway.db`, or a Hub table. No Hub table exists yet. |
| Notes | Limits, risks, open points. |

Evidence rules:

- "Today" cells come from reading the code at `e996580`. Nothing was built, run or tested for this
  file, and no herdr-core or gateway was contacted.
- Earlier test results carry their source: "historical (M07 report, 2026-11-24)" or
  "historical (M06 report, 2026-11-24)". None was re-run.
- "unverified" means no evidence was found either way.

Paths are relative to the app repository unless they start with one of these prefixes:

| Prefix | Path |
|---|---|
| brief | `/DATA/Storage/Developer-FastSSD/Herdr-REA/reference/ChatGPT - Chat & Prompt/MILESTONE-08-MASTER-DEVELOPMENT-PROMPT.md` |
| schema | `/DATA/Storage/Developer-FastSSD/Herdr-REA/reference/Git-Repo-Clone/herdr-core/schema/hc.openrpc.json`: the herdr-core 0.1.22 API, 36 methods |
| core-src | `/DATA/Storage/Developer-FastSSD/Herdr-REA/reference/Git-Repo-Clone/herdr-core/crates/herdr-core/src` (upstream `v0.1.22-1-g300a455`) |
| core-docs | `/DATA/Storage/Developer-FastSSD/Herdr-REA/reference/Git-Repo-Clone/herdr-core/docs` |

A schema dump saved during the M08 audit as `hc-schema-0.1.22.json` is the 0.1.18 API (32
methods; `hc schema` reached the official default-session core). It is not cited here.

## Baseline

| Fact | Evidence |
|---|---|
| Windows and Linux desktops build from one source. `src/` and `defaults/` are unchanged between v0.6.0 (`d6b308c`) and `e996580`. | `git diff --stat d6b308c e996580 -- src/ defaults/` prints nothing |
| The Windows-side checkout (`ac9739a`, pre-M07) matches Linux for the sync code: mirror.rs, mirror_sync.rs, model.rs, hc.rs, window.rs, terminal.rs, mods.rs, persist.rs, line endings ignored. control.rs differs by the M06 Unix socket hardening; settings.rs by the Linux static Geist weights. | M08 desktop-sync audit (`diff --strip-trailing-cr`); re-run 2026-11-26 with the same result, layout.rs and commands.rs also identical |
| Which desktop build runs on the person's Windows PC is unverified. v0.5.0 is the Latest release. v0.6.0 is a draft with Windows assets only. | lead, 2026-11-26 (`gh release`) |
| The desktop uses core session `herdr-rea`. | src/rea.rs:17 |
| The deployed gateway runs its own core in the container: session `herdr-rea-web`, runtime dir on a container tmpfs. Desktop and web share no terminal, label or document today. | gateway/src/config.rs:85; deployment/self-host/Dockerfile:43; deployment/casaos/docker-compose.yml:22, 34-36; docs/ARCHITECTURE-DECISIONS.md:70-76 |
| After `hello`, the gateway calls 10 core methods: the 7 in its start-up capability list, plus `machine.add`, `machine.connect` and `machine.rm`, which that list leaves out. It calls none of doc.get, doc.set, events.subscribe or terminal.label. | gateway/src/core.rs:29, 112; gateway/src/api.rs:292, 302, 316; grep of gateway/src |
| "Host core" mode (gateway on the host, session `herdr-rea`) is documented. The M07 plan lists desktop plus browser on one core as not tested. | docs/SELF-HOST-DEPLOYMENT.md:11; docs/MILESTONE-07-PLAN.md:26 |
| Two desktops can share today in two ways: two app homes (`HERDR_APP_HOME`) on one core session, or one core adding the other as a machine over SSH. One window runs per app home. | src/mods.rs:64-66; src/control.rs:93-107; src/mirror_sync.rs:76,94 (`on`) |
| herdr-core 0.1.22 has no authentication, no controller lease, no machine-state events and no event replay or cursor. Machine lists, events and `on` calls reach one hop. A nested terminal address (`D/x/t3`) is not rejected by the routing code; this is untested and must not be relied on either way. | core-docs/security.md:3-4,24; schema (36 methods); core-src/remote.rs:844-878; M08 core-protocol audit (verify) |
| Owner account on the deployed instance: the evidence conflicts. The lead reports no owner yet, with the setup token still logged. The data folder mounted at `/data` holds `gateway.db` but no `setup-token` file, and the gateway deletes that file once an owner exists (gateway/src/auth.rs:132-136, 159). The docker log keeps an old token line either way. Unverified until the gateway is asked. | lead, 2026-11-26; `ls /DATA/AppData/herdr-rea/data` (2026-11-26); deployment/casaos/docker-compose.yml:25-27; M08 gateway and status audits |

## Summary

- Desktop to desktop: spaces, tabs, pane trees and split sizes (core document `herdr-app`),
  terminals, and the seen and pinned labels are shared when both use the same core or a linked
  machine.
- Desktop to web: nothing is shared in the deployed setup.
- Web to web: terminals and the controller lease are shared between browsers of one gateway. Open
  tabs and split live in one browser tab's memory and are lost on reload.
- Preferences: nothing is shared anywhere.
- M08 adds: account and devices, a machine registry, a pushed event stream, web edits of
  `herdr-app` under compare-and-set, control that holds across clients, and a Needs You inbox.

## 1. Identity and devices

| Item | Windows desktop today | Linux desktop today | Web today | Shared across clients today? (how) | M08 target | Authority | Notes |
|---|---|---|---|---|---|---|---|
| Owner account | None. Local app; the OS account is the only identity. | Same. | Single owner. `owner` table limited to `id = 1` (gateway/src/auth.rs:313-321). Deployed instance: whether the owner exists is unverified; the evidence conflicts (see "Baseline"). | No. | One Hub owner used by web and paired desktops (gate 4). No multi-user until execution isolation is designed (brief:439). | `gateway.db` `owner`, schema v1 (auth.rs:18). | `migrate()` refuses a newer schema (auth.rs:308-311): a v2 migration blocks rollback without a backup. |
| Device identity | None. The only id is the telemetry install id, made only while telemetry is on (src/telemetry.rs:643-655). | Same. | None. Browser sessions store user agent and peer address (auth.rs:313-321). | No. | Device record: name, ID, OS/arch, version, last seen, online, capabilities, token expiry and rotation, revocation (brief:380-439; gates 5, 6). | None today. Hub device table (planned). | The gateway ignores forwarded-IP headers. Behind the tunnel every session probably records the docker-proxy address (inferred, M08 gateway audit). |
| Pairing | None. | None. | None. | No. | Desktop asks, person signs in and approves, desktop gets a scoped credential. Single-use expiring tokens; no long-lived credential in a QR code or URL (brief:380-439, 422; gates 5, 6). | Hub (planned). | Figcraft has no pairing screen (M08 references audit). |
| Credential storage on the device | None used. GPUI has `write_credentials` / `read_credentials` / `delete_credentials` (vendor/gpui-pre/src/app.rs:1679-1697) backed by CredWriteW (vendor/gpui-pre-windows/src/platform.rs:1021-1059). src/ never calls them. | None used. Same API backed by oo7 Secret Service (vendor/gpui-pre-linux/src/linux/platform.rs:1019-1036; Cargo.lock:5718). | HttpOnly session cookie: `__Host-rea_session` when `REA_GW_COOKIE_SECURE` is on, as in the CasaOS deployment; `rea_session` otherwise. CSRF token in memory only (gateway/src/api.rs:112-115; gateway/src/config.rs:98, 105-107; deployment/casaos/docker-compose.yml:19; web/src/app/core/api.ts:15-18). | n/a. | Windows Credential Manager, Linux Secret Service (brief Phase C; gate 7). | OS store on each device. | Mods have unrestricted exec and network and only plaintext storage (src/mods.rs:1474-1487). A Hub token must not be reachable by mods. |
| Revocation | n/a. | n/a. | `DELETE /sessions/{id}`; open terminal sockets close with 4401 at the 30 s re-check (gateway/src/api.rs:59-60; gateway/src/ws.rs:201-207). Historical (M07 report, 2026-11-24): revocation closes an open terminal (docs/MILESTONE-07-TEST-REPORT.md:25). | No. | Per-device revocation. It must not kill unrelated terminals (brief:437; gate 8). | `gateway.db` `sessions`; Hub device table (planned). | |
| Core identity | Reads `hello.core.id` only to normalize terminal `parent` references (src/hc.rs:82-95). Everything else is keyed by machine alias. | Same. | Not used. | Yes: every client of one core sees the same `core.id`. | Stable ids with explicit machine and core ownership. Global terminal key is (core id, address) (brief:551-553). | Each core's `core.json` (core-src/server.rs:123-169). | 128-bit random. Resets on a state wipe or an OS machine-id change, which also forgets terminals.json. |
| Native client path into the gateway | None. | None. | Cookie plus exact Origin plus CSRF. The WebSocket refuses a request with no Origin (gateway/src/api.rs:90-110; gateway/src/ws.rs:84-90). | n/a. | Device tokens for native clients (gates 5-7). ADR-10 proposes token mode under `/api/v2` (docs/ARCHITECTURE-DECISIONS.md:78-82). | Gateway. | Setup and login make their own auth decisions (api.rs:140-188) and also need device-aware rate limits. |

## 2. Machines

| Item | Windows desktop today | Linux desktop today | Web today | Shared across clients today? (how) | M08 target | Authority | Notes |
|---|---|---|---|---|---|---|---|
| Machine list | Local core's `machine.list` (session `herdr-rea`); temporary machines left out (src/window.rs:783, 2209-2224). | Same. | Gateway core's `machine.list` (session `herdr-rea-web`), passed through (gateway/src/api.rs:261-266). The workspace sidebar lists only machines with live terminals (web/src/app/pages/workspace.ts:60-70). | No. Each core keeps its own `machines.json` (core-src/machines.rs:101-106). | Central registry: stable ID, display name, owning device, type, OS/arch, core id and version, connectivity, capabilities, last seen, authorized roots (brief:486-529; gate 9). | Each core's `machines.json` today; Hub registry (planned). | The registry must tell apart this device, another desktop, the Hub container, the NAS host, an SSH server and an offline machine (brief:508-513). |
| Machine key | Local alias name (src/window.rs:2213-2221). Mods see only `{name, layout}` (defaults/herdr.d.ts:156-158). | Same. | Name in the URL (`/machines/{name}`, gateway/src/api.rs:62-64). | No. Names are per-core aliases; `machine.rename` breaks addresses that use the old name (schema `machine.rename`). | Key by remote core id (`MachineView.id`). Never merge on hostname or IP (brief:517). | Core per alias today; Hub registry (planned). | Addresses that use the core id survive a rename (core-src/remote.rs:829-835). |
| Add / remove / reconnect | Machine-add mod runs `hc machine add` (defaults/mods/machine-add/main.js:1-7, 127). Spaces mod removes with `hc machine rm` (defaults/mods/spaces/main.js:192). | Same. | `POST /machines`, `POST /machines/{name}/connect`, `DELETE /machines/{name}?confirm=remove` (gateway/src/api.rs:62-64). | No. Each client changes its own core. | Import existing SSH machines with user review; duplicate handling (brief:519-521; gate 10). Renames reach every client (brief:523). | Each core. | `machine.add`, `machine.connect` and `machine.rm` are called but missing from the gateway capability check (gateway/src/core.rs:29). |
| Connection state | Polled: `machine.list` every 5 ticks of the 500 ms loop, or on terminal events (src/window.rs:758, 783, 814). Shows needs_update / needs_login reasons (src/window.rs:2216-2220). | Same. | `/admin` table polls every 3 s while a machine is not connected (web/src/app/pages/admin.ts:126-137). Workspace dot is hard-coded green (web/src/app/pages/workspace.html:12). | No. Core 0.1.22 sends no machine-state events (schema `events.subscribe` event list). | Pushed status: Local, Connected, Online, Synchronizing, Up to date, Offline, Conflict, Revoked device, Authentication required (brief:761-771). | Each core's line state. | docs/CROSS-PLATFORM-PROTOCOL.md:24 says machine state arrives as events; 0.1.22 has none. |
| Reaching another machine's core | One hop through the local core: `doc.get`/`doc.set` with `on`, `<machine>/tN` addresses (src/mirror_sync.rs:76, 94). | Same. | Same mechanism on the gateway core. The deployed core state dir has no machines file (M08 gateway audit; inferred, not queried). | n/a. | Compare SSH, private network and an outbound connector; prefer no public inbound ports (brief:447-453). No Windows OpenSSH Server, firewall or SSH change without approval (brief:478). No exposed core socket, no raw RPC forwarding (brief:472-474). | Each core. | A Hub dialing a Windows desktop over SSH gets `hc_missing`: the core looks in `%USERPROFILE%\AppData\Local\Programs\herdr-core`, REA ships its core in `<exe>\core` (core-src/machines.rs:237-258; src/rea.rs:21-25). |
| Latency, last seen, counts | None. | None. | None. `/admin` shows Name, Reached as, State, Core (web/src/app/pages/admin.ts:53-65). | No. | Machine cards with status, version and last seen (brief Phase E and I). | Hub (planned). | |
| SSH credentials for machines | Stay on the host whose core dials. The core dials with `BatchMode=yes` (core-src/machines.rs:262-265). | Same. | The container home has no `.ssh` folder (M08 web-ui audit, host listing). | No. | Never synced. A registry entry does not grant access (brief:525-527, 873). | The dialing host. | See "Never synchronized or replayed". |

## 3. Workspace structure: spaces, tabs, panes, split sizes, folders

The desktop keeps the workspace in one core document per core session, named `herdr-app`:
`{spaces:[{id, name, folder, tabs:[{id, name, root}], …}]}` (src/mirror.rs:9-38). Writes are
compare-and-set: `doc.set` carries the version (src/mirror_sync.rs:94). On a `conflict` error,
or on a read that brings a newer version while a local edit is unsent, the desktop loads the
core's copy, drops its own edit and shows "Layout changed elsewhere" (src/mirror_sync.rs:90-111;
src/window.rs:2166-2175, 2199-2207). The first commit wins, for the whole document, with no merge.
docs/CROSS-PLATFORM-PROTOCOL.md:23 ("last writer wins") does not match the code; brief:570 repeats
the same wording.

| Item | Windows desktop today | Linux desktop today | Web today | Shared across clients today? (how) | M08 target | Authority | Notes |
|---|---|---|---|---|---|---|---|
| Machine-to-space hierarchy | Spaces belong to one machine; each machine's document holds only its own spaces (src/mirror.rs:96-104). | Same. | Grouped by address prefix, then by the first part of the `where` label; otherwise "Web" or "Other" (web/src/app/pages/workspace.ts:60-70). | Desktop to desktop: yes, through each core's `herdr-app`. Web: label text only, and only on a shared core (not deployed). | Shared machine-to-space hierarchy (brief:609-620; gate 11). | Owning core's `herdr-app`. | `where` is display text (src/window.rs:2022-2026). Same-named spaces merge; a " / " in a name splits wrongly. |
| Space create, rename, close, reorder | `space.new`, `space.rename`, `space.close`, `space.move` (src/commands.rs:32-36). | Same. | None. | Desktop to desktop through `herdr-app`. | Create, rename and remove from the web; a web rename reaches the Windows desktop (brief:609-622, 628-637; gate 12). | Owning core's `herdr-app`. The Hub may keep an index and cached metadata, reconciled with the owning core (brief:574-576). | One document per core: edits to different spaces still conflict. |
| Space folder | `SharedSpace.folder` (src/mirror.rs:20). | Same. | No folder concept; the launcher takes a `cwd`. | Desktop to desktop. | Workspace folder mapping (brief:622). | `herdr-app`. | |
| Space colour | `shared.json` key `space.colors`, per app home (defaults/mods/spaces/main.js:538). | Same. | None. | No, although spaces are shared. | Shared candidate. Proposed: a space field; unknown space fields survive a desktop write (src/mirror.rs:22-24). | App home today. | |
| Tabs: create, rename, close, reorder | `tab.new`, `tab.close`, `tab.rename`, `tab.move` (src/commands.rs:37-41). | Same. | Per-browser-tab list in memory; not persisted; lost on reload (web/src/app/pages/workspace.ts:46-49). | Desktop to desktop. | Shared tabs (gate 13). | `herdr-app`. | |
| Pane split tree | `SharedTab.root`: a node tree of block, row, column and stack (src/layout.rs:312-331, 355-420). | Same. | One "Split right" toggle between two tabs; no tree (web/src/app/pages/workspace.ts:80, 154-157). | Desktop to desktop. | Pane split trees (gate 13). | `herdr-app`. | An unknown node type fails to decode and blocks that machine's layout (src/mirror_sync.rs:80; src/window.rs:2176-2193). Web writes must be validated against the desktop model. |
| Split sizes | `size` on each node, in the document. Written when a divider drag ends, never during one (src/window.rs:2083, 4925-4929). | Same. | None. | Desktop to desktop. | Shared with the pane layout (gate 13). | `herdr-app`. | Window dimensions are device-local (brief:595); split ratios are not on that list. |
| Pane-to-terminal mapping | Block content `Terminal{terminal}` (src/layout.rs:10-31). The address is stored without a machine prefix in its own machine's document (src/mirror.rs:67-93). | Same. | Tabs hold addresses in memory. | Desktop to desktop. | Terminal references with machine and core ownership; no collisions between equal ids (brief:551-553). | `herdr-app`. | Addresses are not always `t<N>` (`t1b` is valid; `hc --help`). |
| Mod, context and agent panes | Block content `Mod{mod, props}`, `Context`, `Agent` (src/layout.rs:10-31). | Same. | Cannot render them. | Desktop to desktop. | Unverified how the web shows them. They must survive a web write unchanged. | `herdr-app`. | |
| Unknown fields | Kept on spaces and tabs (src/mirror.rs:22-24, 35-37; test src/mirror.rs:305-327). Dropped at document top level and on nodes (src/mirror.rs:9-13; src/layout.rs:355-431, no catch-all field). | Same. | n/a. | n/a. | Hub metadata must not go in top-level fields: the next desktop write erases them. Proposed: a separate document name, or space/tab fields. | `herdr-app`. | |
| IDs | `sp`, `tb`, `p`, `s` plus 32 hex (src/model.rs:173-177). A tab's root node id is the tab id. Adopted spaces and tabs take their ids from labels (src/window.rs:2453-2455). | Same. | None. | Desktop to desktop. | Stable ids with explicit machine and core ownership (brief:551). | `herdr-app`. | view.json also stores machine-qualified ids (src/mirror.rs:197-202). |
| Update delivery | Pushed. `events.subscribe`; any `doc` or `missed` event re-reads every machine's document (src/hc.rs:126-141; src/window.rs:2080). Writes go out from the 400 ms poll, after each command and after a drag (src/window.rs:668-675, 3170-3172, 4929). | Same. | Polled. `GET /terminals` every 4 s while the page is visible (web/src/app/pages/workspace.ts:30, 95). | Desktop: core push. Web: none. | Snapshot, incremental events, cursors, dedupe, tombstones, schema versioning, full resync (brief:557-568). p95 metadata at most 1 s (brief Phase P). | Core events; Hub stream (planned). | The core has no replay or cursor and `seq` restarts with each core process (schema `events.subscribe`; core-src/events.rs:186-189). Cursors must live in the Hub. |
| Conflict handling | First commit wins; the losing edit is dropped with a toast (see above). | Same. | n/a. | Desktop to desktop. | Explicit conflict behaviour. No competing writer that silently overwrites desktop changes (brief:572, 578; gate 21). | `herdr-app` version. | More writers (web, several desktops) mean more dropped edits. |
| Adoption of labelled terminals | A live terminal with a non-empty `herdr.space` label and no pane is placed in that space. The desktop sets `keep` and writes the document (src/window.rs:2446-2460, 2464-2490). | Same. | Web terminals get only `rea.client=web` (gateway/src/api.rs:387), so none are adopted. They show under "Web". | Desktop to desktop. | Web-to-desktop interaction (gate 16). Proposed: web-started terminals land in a chosen space and tab by setting `herdr.space` and `herdr.tab`. | Core labels plus `herdr-app`. | Two desktops adopting the same terminal race on the document. |
| Active space, selected tab, focused and zoomed pane, settled tabs, recently closed spaces | `view.json` per app home (src/mirror.rs:44-59; src/window.rs:594, 1218-1226). Test `focus_zoom_and_settle_are_private` (src/mirror.rs:236-250). | Same. | Signals in memory (web/src/app/pages/workspace.ts:46-49). | No, by design. | Device-local (brief:591-599). | App home. | See "Device-local by design". |

## 4. Terminals and sessions

| Item | Windows desktop today | Linux desktop today | Web today | Shared across clients today? (how) | M08 target | Authority | Notes |
|---|---|---|---|---|---|---|---|
| Discovery | `events.subscribe` snapshot and events; one stream carries local and forwarded remote terminals (src/hc.rs:480-492). | Same. | `terminal.list` every 4 s (gateway/src/api.rs:320-336; web/src/app/pages/workspace.ts:30, 95); only `live` terminals kept (workspace.ts:105). | Same terminals for clients of one core. Desktop and deployed web see different cores. | Discovery of existing terminals across machines (brief:609-620; gate 11). | Owning core (`terminals.json`). | Addresses are unique per core only. |
| Start a terminal | `terminal.run` with labels `herdr.space`, `herdr.tab`, `herdr.seen=0` (src/window.rs:2685). | Same. | `POST /terminals`: `terminal.run`, `keep: true`, label `rea.client=web`, 120x32 by default (gateway/src/api.rs:384-389). | The process is shared once started, for clients of that core. | Web-to-desktop interaction (gate 16). Proposed: start into a chosen space from any client. | Owning core. | |
| Attach and stream | `terminal.attach`, 2000 lines of history, no `observe` (src/hc.rs:494-498). | Same. | WebSocket `rea-terminal.v1` to `terminal.attach`, 2000 lines (gateway/src/ws.rs:26, 124). | Each client attaches itself; the core serves many viewers. | Attach the original terminal and verify its process (brief:628-637; gates 14, 15). | Owning core. | |
| Observe | Never. The desktop has no observe mode (src/hc.rs:494-498). | Same. | `mode=observe` attaches with core-level `observe: true`; the core drops observer input and resize (gateway/src/ws.rs:114-124; schema:2507). | Observe is declared by each client on attach. | Observers never send input or resize the PTY (brief:653). | Core flag per viewer. | |
| Control: typing and resize | Always a controller. Keys go out as raw DATA frames (src/hc.rs:512-516; src/terminal.rs:682-690). | Same. | First browser controls. The lease is an in-memory map in the gateway, keyed by the raw address string, lost on restart (gateway/src/ws.rs:31-38, 50-69). | Between browsers of one gateway only. The desktop, `hc send`/`keys`, mods (`herdr.hc`, `herdr.exec`) and `herdr-app do terminal.paste` all bypass the lease. Core 0.1.22 has no lease method (schema:2451-2520). | Enforced control ownership or a verified shared-input policy. A browser-only lease is not enough (brief:647-653; gate 17). | None in the core. Gateway memory for browsers. | Historical (M07 report, 2026-11-24): observers and take-over passed between browsers (docs/MILESTONE-07-TEST-REPORT.md:25). Desktop plus browser on one core was not tested (docs/MILESTONE-07-PLAN.md:26). Against local processes on the core's host a lease can only be advisory. `/attach/t3` and `/attach/<name>` may yield two controllers (plausible, untested). |
| Takeover | None. | None. | "Take control": the old controller gets `taken by another device` and close code 4001 (gateway/src/ws.rs:191-199; web/src/app/ui/terminal-view.html:1-5). | Between browsers of one gateway. | Explicit takeover with the controller named (brief:651). | Gateway memory. | The web never names who controls. |
| Terminal size | The core follows the most recently active non-observe viewer (core-src/viewers.rs:385-411). | Same. | The controller sends a resize on open and on every fit (web/src/app/ui/terminal-view.ts:70-84). | One PTY size for all viewers; the last active controller sets it. | Size policy to be decided (unverified which). Observers never resize (brief:653). | Owning core. | On a shared core, a phone taking control reflows the desktop's terminal. |
| Input from other paths | `herdr-app do terminal.paste` over the control socket (src/commands.rs:73). Mods run any command (src/mods.rs:1187-1191, 1222-1225). | Same. | Only through the controller socket. | `terminal.send`, `terminal.keys` and `terminal.interrupt` need no attach (schema:2630, 2881, 2962). | Every input path the Hub adds (for example Approve) passes the controller check (gates 17, 19). | Owning core. | Windows control socket has no explicit ACL (src/control.rs:59-63). |
| Kill | `terminal.kill` (src/commands.rs:49). | Same. | `DELETE /terminals/{address}?confirm=end` (gateway/src/api.rs:403-413). | The process ends for every client. Desktop sees an event; web sees it on the next poll. | Explicit termination only; never queued or replayed (brief:589; gate 22). | Owning core. | |
| Keep and park | `terminal.keep`, `terminal.park` (src/commands.rs:45-46). | Same. | Terminals start with `keep: true` (gateway/src/api.rs:385). | The `keep` flag is a core fact. | Persist metadata where appropriate (brief:641-643). | Owning core. | |
| Lost program after a core restart | The program is reported as ended from a ledger in `data/rea-programs.json` (src/rea_lost.rs:1-8, 76-78). | Same. | The terminal says why; no notice list. Historical (M07 report, 2026-11-24): a core restart ends the program, a fresh shell starts, nothing is re-run (docs/MILESTONE-07-TEST-REPORT.md:28). | Core `lost` and `restarted` events are shared; the desktop ledger is per device. | Report lost programs accurately; never rerun them (brief:641-643). | Core events; per-device ledger. | |
| Reconnect without replay | Re-subscribes with a fresh snapshot (src/window.rs:781-782). Input is never queued. | Same. | Typing while disconnected or observing is dropped, never queued (web/src/app/core/terminal-socket.ts:124-129). Historical (M07 report, 2026-11-24): same pid, no replay (docs/MILESTONE-07-TEST-REPORT.md:25). | n/a. | No replay (gate 22). | n/a. | |
| Process identity | pid, `created_ms`, `foreground.pid` from the core; no start time or attestation (schema `Terminal`). | Same. | pid and `created_ms` projected (gateway/src/api.rs:330-332); the UI ignores `created_ms`. | Core facts, same for every client. | Verify the original process (brief:633). Proposed key: core id, address, `created_ms`, pid. | Owning core. | PIDs can be reused. |

## 5. Agents: detection, status, Needs You, seen, pinned, delegate

| Item | Windows desktop today | Linux desktop today | Web today | Shared across clients today? (how) | M08 target | Authority | Notes |
|---|---|---|---|---|---|---|---|
| Provider registry | `defaults/programs.json` plus the person's `programs.json` (src/programs.rs:1-6). | Same. | The same `defaults/programs.json`, embedded at build time; entries with a `run` command (gateway/src/registry.rs:18-42). | The built-in table is the same; the person's `programs.json` is per device. | Registry covering Claude Code, Codex CLI, Antigravity, OpenCode, Gemini CLI, Copilot CLI, Pi (brief:661-670). | Repo default plus app home. | |
| Install detection | `knownAgents()` runs `command -v` on the chosen machine, at most once a minute (src/mods.rs:954-955; src/remote_shell.rs:4-5). | Same. | `GET /agents` runs the same check through `machine.exec` (gateway/src/api.rs:422-444; gateway/src/registry.rs:62-91). A drift test ties it to src/remote_shell.rs (registry.rs:98-105). | No. Each client asks per machine. | Discover capabilities on each enrolled machine; never assume a provider is installed (brief:672-675). | The machine itself. | |
| Launch with a task | New-menu, `space.new` / `tab.new` with `argv` and `task` (src/commands.rs:32, 37). | Same. | `POST /terminals {kind: agent, agent, task}` (gateway/src/api.rs:355-395). | The started terminal is shared. | Start from any client ("Start agent", brief:740). | Owning core. | The web `task` is appended as a raw argument with no leading-dash check (M08 gateway audit). |
| Status: working, blocked, done, idle, error | Core `status` and `turn` events from OSC 7501 (src/hc.rs:126-141; src/model.rs:596-605). | Same. | `status` from the polled `terminal.list` (gateway/src/api.rs:330). `error` is shown raw (web/src/app/pages/workspace.ts:123-126). | Yes, for clients of one core: the core reports it. Never inferred from screen text. | Real-time status including unknown/unreported (brief:677-690; gate 18), propagated within 1 s (brief:1081). | Owning core (OSC 7501). | |
| Needs You | `blocked` or `error` shows as blocked. Needing you always alerts: a sound when sounds are on, and a toast "<name> needs you" unless the person is looking at that agent. Only terminals with a pane in this window's spaces alert; sub-agents do not (src/model.rs:550-572, 596-605; src/window.rs:2395-2429). | Same. | `blocked` shows the label "Needs you" in the Agents rail; the entry opens the agent's terminal. No count, inbox or answer action (web/src/app/pages/workspace.ts:125; web/src/app/pages/workspace.html:28). | No. Each client decides what it shows. | One inbox for all machines; open the agent's terminal from another client (gate 19). | Core status today. Inbox membership: Hub (proposed). | Two desktops on one core both ring. |
| Seen / done | `herdr.seen=<turn>` label: raised only, once per turn, only while the agent is visible in the active window (src/window.rs:1716-1752; docs/labels.md:16-49). Fallback seen state per home in `view.json` (`attention`, src/mirror.rs:50, 61-65). | Same. | Neither reads nor writes `herdr.seen`. | Desktop to desktop through the core label; last writer wins (docs/labels.md:48). | Shared across all clients. Proposed: keep the label convention. | Core label `herdr.seen`. | |
| Pinned | `herdr.pinned` label through `terminal.pin` (src/window.rs:3483; src/commands.rs:48). | Same. | None. | Desktop to desktop through the core label. | Favorites and optional pinned workspaces are sync metadata (brief:547, 549). | Core label `herdr.pinned`. | Labels end with the terminal (docs/labels.md:8). |
| Agent order | `shared.json` key `agents.sort`, per home (defaults/mods/agents/main.js:68, 164). | Same. | None. | No. | Shared candidate (low priority). | App home. | |
| Delegate and sub-agents | Delegate mod; a helper becomes a sub-agent through `hc run --parent` (defaults/mods/delegate/main.js:1-4). Historical (M06 report, 2026-11-24): Delegate dialog not run live (docs/MILESTONE-06-TEST-REPORT.md:126). | Same. | None. | Parent links live in the core and are shared. | Not required by Phase H. Orchestration stays in the 18-item backlog (brief:703-705). | Owning core. | |
| Approval actions (Approve, Deny, Always) | None. The person answers in the terminal. | Same. | None. "The gateway never answers for you" (docs/WEB-TROUBLESHOOTING.md:11). | n/a. | Only on a genuine current prompt, by the authorized controller. No inference from terminal text. Never auto-select Always Allow (brief:695-701; gate 19). | n/a. | Figcraft shows Approve, Deny and Always buttons in 6 places (M08 web-ui audit). |

## 6. Files and Git

Files stay on the machine that owns them. No client copies project files today, and M08 must not
(brief Phase J).

| Item | Windows desktop today | Linux desktop today | Web today | Shared across clients today? (how) | M08 target | Authority | Notes |
|---|---|---|---|---|---|---|---|
| File tree and preview | Files mod (defaults/mods/files/), remote machines through their core. | Same. | `/files/roots`, `/files/list`, `/files/preview` through `machine.exec` on the owning machine, inside `REA_GW_ROOTS` (gateway/src/workspace.rs:24-69; gateway/src/config.rs:45-65). | Same files when both act on the same machine. Nothing is synced. | Operate on the owning machine (gate 23). | The owning machine's filesystem. | |
| Create, rename, duplicate, trash, move | Files mod operations script (defaults/mods/files/ops.js). | Same. | `POST /files/change` runs the same script, embedded at build time (gateway/src/workspace.rs:16-20, 124-143). | Nothing synced. | Same set plus safe delete (brief Phase J). | Owning machine. | The script never overwrites. File writes are never queued or replayed (brief:588). |
| Upload and download | n/a. | n/a. | Not built (docs/WEB-FEATURE-PARITY.md:24). | n/a. | Required (brief Phase J). | Owning machine. | |
| Editor | Editor mod (defaults/mods/editor/). | Same. | None; preview only. | n/a. | Editor with changed-on-disk detection (brief Phase J). | Owning machine. | |
| Changed-on-disk detection | `watchFolder` (defaults/mods/files/main.js:126). | Same. | None. | No. | File-change notifications where supported (brief Phase J). | Owning machine. | |
| Git status, diff, stage, unstage, commit | Changes mod (defaults/mods/changes/). | Same. | `/git/status`, `/git/diff`, `/git/stage` (add, or `restore --staged`), `/git/commit`; the path must equal a configured root (gateway/src/workspace.rs:147-162, 210; gateway/src/api.rs:511-517). | Same repository on disk. Nothing synced. | Same set, on the owning machine (gate 23). | The repository. | Commits only on an explicit action; never queued or replayed (brief:587). |
| Worktrees | Worktree mod (defaults/mods/worktree/). | Same. | List only (`GET /git/worktrees`); create not built (docs/WEB-FEATURE-PARITY.md:26). | No. | Worktree operations (brief Phase J). | The repository. | |
| Branch information, ahead/behind | Changes mod shows the branch name, or "detached HEAD" (defaults/mods/changes/main.js:221-226, 370). No ahead/behind found (grep). | Same. | Branch name from `git status --branch`, shown in the Changes panel (gateway/src/workspace.rs:173-179; web/src/app/ui/panels.ts:203, 263). No ahead/behind. | No. | Branch information (brief Phase J). | The repository. | Figcraft shows `main ↑1`. |
| Confinement | None beyond OS permissions. | Same. | Per-machine roots; lexical and physical (`pwd -P`) checks; final symlinks refused on read (gateway/src/workspace.rs:24-69). Shell terminals and their `cwd` are not confined (gateway/src/api.rs:361-365). | n/a. | Revalidate symlink and traversal checks. Do not describe the Files panel as a terminal sandbox (brief:823). | Gateway config. | |

## 7. Preferences

The desktop keeps preferences in `<app home>/settings.json` (src/settings.rs:685-687), struct
`Person` (src/settings.rs:369-422). Saving keeps keys that mods own (src/settings.rs:742-765). The
web has no settings: its colours, fonts and terminal theme are fixed in code
(web/src/styles.css:5-22; web/src/app/ui/terminal-view.ts:8-20), and it uses no localStorage,
sessionStorage or IndexedDB (web/src/app/core/api.ts:17; grep of web/src). No preference is shared
today.

M08 needs per-category sync toggles for Machines, Workspace metadata, Layout metadata, Favorites,
Theme, and Keyboard preferences where compatible (brief:848-855; gate 20). Device-specific state
stays local unless the person opts in (brief:591-599).

Classes used below: **Shared candidate** (sync when its category is enabled), **Opt-in**
(device-local unless the person enables it), **Device-local** (never synced).

### settings.json fields

| Item | Windows desktop today | Linux desktop today | Web today | Shared across clients today? (how) | M08 target | Authority | Notes (reason) |
|---|---|---|---|---|---|---|---|
| `zoom` | settings.json (src/settings.rs:371). First value from the display width (src/main.rs:236-241). | Same. | None. | No. | Device-local. | App home. | Depends on the screen. |
| `sounds.enabled` | settings.json (src/settings.rs:542). | Same. | No sounds. | No. | Shared candidate, with a per-device override. | App home; Hub shared preferences (planned). | A person-level choice, but one device may need silence. |
| `sounds.done`, `sounds.blocked` | settings.json (src/settings.rs:544-546). | Same. | n/a. | No. | Device-local. | App home. | Local MP3 file paths (src/settings.rs:536-538). |
| `core` | settings.json (src/settings.rs:373-375). | Same. | n/a. | No. | Device-local. | App home. | Path to a local herdr-core binary. |
| `font` | settings.json (src/settings.rs:378). | Same. | Fixed: Geist UI, JetBrains Mono terminal. | No. | Shared candidate. | App home; Hub (planned). | The font may be missing on another device; it needs a fallback. |
| `font_size` | settings.json (src/settings.rs:380). | Same. | Fixed. | No. | Opt-in. | App home. | The brief names device-specific terminal font size as device-local (brief:597). |
| `font_weight`, `font_weight_bold` | settings.json (src/settings.rs:383, 386). | Same (Linux ships static Geist weights). | Fixed. | No. | Shared candidate. | App home; Hub (planned). | Goes with `font`. |
| `font_ligatures` | settings.json (src/settings.rs:388). | Same. | Fixed. | No. | Shared candidate. | App home; Hub (planned). | Rendering preference. |
| `terminal_line_height`, `terminal_cell_width` | settings.json (src/settings.rs:390, 392). | Same. | Fixed. | No. | Shared candidate. | App home; Hub (planned). | Rendering preference; depends on the font. |
| `terminal_scroll_speed` | settings.json (src/settings.rs:394). | Same. | Fixed. | No. | Device-local. | App home. | Depends on the input device (wheel or trackpad). |
| `ui_font` | settings.json (src/settings.rs:397). | Same. | Fixed. | No. | Shared candidate. | App home; Hub (planned). | Same fallback caveat as `font`. |
| `telemetry` | settings.json (src/settings.rs:400); off unless true. | Same. | None. | No. | Device-local. | App home. | Consent per install; the install id exists only while it is on (src/telemetry.rs:643-655). |
| `clipboard_write` | settings.json (src/settings.rs:401-403). | Same. | n/a. | No. | Device-local. | App home. | Lets terminal programs, remote ones included, write this device's clipboard: a per-device security choice. |
| `copy_on_select` | settings.json (src/settings.rs:406). | Same. | Unverified. | No. | Shared candidate. | App home; Hub (planned). | Behaviour preference. |
| `pane_scrollbars` | settings.json (src/settings.rs:409). | Same. | n/a. | No. | Shared candidate. | App home; Hub (planned). | Behaviour preference. |
| `minimum_contrast` | settings.json (src/settings.rs:411). | Same. | n/a. | No. | Shared candidate. | App home; Hub (planned). | Accessibility preference. |
| `option_as_alt` | settings.json (src/settings.rs:414). No effect: macOS only (src/settings.rs:412). | Same. | n/a. | No. | Device-local. | App home. | macOS keyboard setting. |
| `appearance` | settings.json (src/settings.rs:417). | Same. | Fixed dark tokens. | No. | Shared candidate (Theme). | App home; Hub (planned). | "System" follows each device's OS setting. |
| `theme` | settings.json (src/settings.rs:419). A layout's picked theme is also saved in `layouts/.state` (src/window.rs:1190-1191). | Same. | Fixed graphite theme (web/src/app/ui/terminal-view.ts:8-20). | No. | Shared candidate (Theme; brief:854). | App home; Hub (planned). | Custom `themes/<name>.json` must travel with it, or the name does not resolve (src/settings.rs:103-118). |
| `colors` | settings.json (src/settings.rs:421). | Same. | Fixed. | No. | Shared candidate (Theme). | App home; Hub (planned). | Overrides that go with the theme. |
| Keys owned by mods | Kept on save (src/settings.rs:742-765). Which keys exist is unverified. | Same. | n/a. | No. | Device-local until each key is classified. | App home. | |

### Other files in the app home

| Item | Windows desktop today | Linux desktop today | Web today | Shared across clients today? (how) | M08 target | Authority | Notes (reason) |
|---|---|---|---|---|---|---|---|
| `keys.json` | App home (src/keys.rs:114). | Same. | Shortcuts fixed in code (web/src/app/pages/workspace.ts:211-224). | No. | Shared candidate where compatible (brief:855). | App home; Hub (planned). | macOS uses `keys.macos.json` defaults (src/keys.rs:31-33). On Windows Ctrl+V pastes clipboard text (src/commands.rs:74). |
| `themes/` | App home (src/settings.rs:116-117). | Same. | n/a. | No. | Shared candidate, with `theme`. | App home; Hub (planned). | |
| `programs.json` | App home (src/programs.rs:1-6). | Same. | n/a. | No. | Device-local until reviewed. | App home. | Entries can carry start commands (src/programs.rs:43). Syncing them pushes command lines to other machines. |
| `shared.json` `space.colors` | App home (defaults/mods/spaces/main.js:538). | Same. | n/a. | No. | Shared candidate (workspace metadata). | App home. | See section 3. |
| `shared.json` `agents.sort`, `workspace.panels` | App home (defaults/mods/agents/main.js:164; defaults/mods/tabs/main.js:132). | Same. | n/a. | No. | Shared candidate. | App home. | UI preferences. |
| `shared.json` `sidebar.width`, `sidebar.collapsed`, `files.refresh` | App home (defaults/mods/agents/main.js:22-24; defaults/mods/files/main.js:95). | Same. | n/a. | No. | Device-local. | App home. | Screen size and local refresh state. |
| `shared.json` `layout` (chosen window layout) | App home (src/window.rs:654, 1076). | Same. | n/a. | No. | Opt-in. | App home. | A person may want different chrome per device. |
| `layouts/<name>.json`, `layouts/.state/` | App home (src/window.rs:188, 200). | Same. | n/a. | No. | Device-local. | App home. | Window chrome and its clicks. Despite its name, src/layout_sync.rs is local: "Layout clicks live apart from the layout file in layouts/.state/" (src/layout_sync.rs:1). |
| Mods' localStorage (`data/<mod>/store.json`) | App home, plaintext (src/mods.rs:1526-1529). | Same. | n/a. | No. | Device-local. | App home. | Never a place for secrets. |

## 8. Notifications and alerts

| Item | Windows desktop today | Linux desktop today | Web today | Shared across clients today? (how) | M08 target | Authority | Notes |
|---|---|---|---|---|---|---|---|
| Agent needs you / finished | A sound when sounds are on, and an in-app toast with a Focus action unless the person is looking at that agent (src/window.rs:2395-2429). Windows plays the sound itself (src/sound.rs:1-4). Needing you always alerts; finishing alerts only when the person was not looking. Only for terminals with a pane in this window's spaces (src/model.rs:550-572). | Same; sound through an MP3-capable player (src/sound.rs:15). | None beyond the rail label. | No. Each desktop alerts on its own. | Needs You inbox (gate 19). Proposed: per-device notification choice. | Core status; per device. | Two desktops on one core ring twice. |
| OS notification or push | No OS notification call found in src/ (grep). | Same. | No Notification or SwPush (M08 web-ui audit grep). | No. | Not named by the brief. Decide in MILESTONE-08-PLAN.md. | n/a. | |
| App icon badge | No effect: macOS only (src/badge.rs:1-3). | Same. | None. | No. | Unverified need. | n/a. | |
| Layout conflict | Toast "Layout changed elsewhere" (src/window.rs:2205-2206). | Same. | n/a: no document access. | Desktop to desktop. | Conflict state shown (brief:761-771; gate 21). | `herdr-app` version. | |
| Connection state | Per-machine reasons such as needs_login (src/window.rs:2216-2220). | Same. | Offline bar "Reconnecting to the gateway…" (web/src/app/core/api.ts:38-42; web/src/app/pages/workspace.html:60); terminal overlays; close 4401 on sign-out. | No. | The status set of brief:761-771. | Each client. | |
| Control taken | n/a. | n/a. | "taken by another device" (gateway/src/ws.rs:191-199). | Between browsers. | Controller identity shown (brief:651). | Gateway memory. | |
| Lost program | Notice from the per-device ledger (src/rea_lost.rs:1-8). | Same. | The terminal says why. | Core events shared; notices per device. | Accurate lost-program reports (brief:641-643). | Core events. | |

## 9. Search and palette

| Item | Windows desktop today | Linux desktop today | Web today | Shared across clients today? (how) | M08 target | Authority | Notes |
|---|---|---|---|---|---|---|---|
| Command palette | `ctrl-shift-p` to `app.palette` (defaults/keys.json:52) over the command registry (src/commands.rs). | Same. | Ctrl+K or Ctrl+Shift+P (web/src/app/pages/workspace.ts:211-224). At most 12 items; Enter runs the first one (workspace.ts:74-88, 204-208; workspace.html:130). | No. | Figcraft palette parity (gate 24). Shared spaces appear once synced. | Each client. | |
| Find in workspace | Search mod, `ctrl-shift-h` (defaults/keys.json:53). Runs on the folder's own machine (defaults/mods/search/main.js:1-5). | Same. | None. | No. | Spaces and files in search (Figcraft "Search spaces, files…"). | Owning machine. | |
| Find in terminal | `ctrl-shift-f` to `terminal.search` (defaults/keys.json:70). | Same. | xterm search add-on, Ctrl+Shift+F (web/src/app/ui/terminal-view.ts:4, 48, 64). | No. Each client searches its own scrollback copy. | Keep per client. | Each client. | Three of the five known headless failures in ci-linux are find-bar tests in src/terminal.rs (M08 status audit). |
| Recently closed spaces | `view.json` `recent` (src/mirror.rs:49). | Same. | None. | No. | Device-local ("recently selected view", brief:599). | App home. | |
| Keybindings | `keys.json` per home. | Same. | Fixed in code. | No. | See section 7. | App home. | |

## Never synchronized or replayed

The brief forbids queuing or replaying these (brief:582-589) and syncing the secrets below
(brief:525, 873). Gate 22 checks terminal commands and agent prompts; the brief's other no-replay
items have no gate of their own.

| Item | Rule (source) | Today (evidence) | M08 enforcement point |
|---|---|---|---|
| Terminal input | Never queued or replayed (brief:584). | Desktop sends DATA at once (src/hc.rs:512-516). Web drops typing while disconnected or observing (web/src/app/core/terminal-socket.ts:124-129); the gateway forwards input only from the controller (gateway/src/ws.rs:168-172). No client keeps an input queue. | The Hub and connector buffer no input across a disconnect. Event `seq` is never used to re-send anything. |
| Agent prompts | Never queued or replayed (brief:585). | The web `task` is passed once, at launch, in the argument list (gateway/src/api.rs:374-382). Nothing stores it for a re-run. | A launch is a one-shot request; it is not retried after reconnect. |
| Approval decisions | Never queued or replayed; never inferred from text; never auto Always Allow (brief:586, 695-701). | No approval action exists in any client. | Only on a genuine current prompt by the controller; refused when stale. |
| Git commits | Never queued or replayed (brief:587). | Explicit action only (web `POST /git/commit`; desktop Changes mod). | No offline commit queue. |
| File writes | Never queued or replayed (brief:588). | The operations script refuses to overwrite (gateway/src/workspace.rs:124-143). | No offline write queue. Changed-on-disk check before saving. |
| Destructive commands | Never queued or replayed (brief:589). | Kill needs `confirm=end`, machine removal `confirm=remove` (gateway/src/api.rs:312-313, 408-409); `space.close` asks unless confirmed (src/commands.rs:34). | Tombstones change metadata only, never processes. Revoking a device kills no unrelated terminal (brief:437). A rollback replays no input (brief:903). |
| SSH keys and SSH auth material | Stay on their execution host (brief:525, 873). | Keys stay on the host whose core dials (core-src/machines.rs:262-265). The container home has no `.ssh` (M08 web-ui audit). | Registry entries carry no key. Access is shown as missing when a device has none (brief:527-529). |
| Provider credentials | Not synced (brief:873). | Agents run in terminals on the owning machine. No code in src/, gateway/src or web/src reads provider credentials (unverified by exhaustive search). The running container's environment holds an `OPENAI_API_KEY` variable that is not in deployment/casaos/docker-compose.yml; its origin is unverified (M08 gateway audit). | The Hub never reads, stores or forwards them. |
| Shell history | Not synced (brief:873). | Stays in each shell on its own machine. No client reads it (unverified by exhaustive search). | Never part of any sync payload. |
| Terminal transcripts and scrollback | Not synced (brief:873). | The owning core keeps the screen. Clients request 2000 lines on attach (src/hc.rs:497; gateway/src/ws.rs:26). The service worker caches only app files and static assets; it has no data groups, so `/api/**` is not cached (web/ngsw-config.json:4-29), and `/api/**` is left out of navigation (web/ngsw-config.json:30-34). | Streamed on demand from the owning core. The Hub stores no transcript. |

## Device-local by design

These stay on the device unless the person explicitly enables sync for them (brief:591-599).

| Item | Where it lives today | Why it is device-local |
|---|---|---|
| Window bounds | `window.json` in the app home (src/place.rs:41). | Depends on the screen. Brief:595 names window dimensions. |
| Focused pane (also previous focus, zoomed pane, settled tabs) | `view.json`, per tab (src/mirror.rs:53-59). Test `focus_zoom_and_settle_are_private` (src/mirror.rs:236-250). | What one screen looks at. Brief:596 names focused pane. |
| Zoom | settings.json `zoom` (src/settings.rs:371), first value from the display width (src/main.rs:236-241). | Depends on the display. |
| `view.json` | Active space, selected tab per space, tab views, recently closed spaces, fallback seen state (src/mirror.rs:44-51; src/window.rs:594, 1218-1226). Written only after a document has loaded (src/window.rs:1224); views of machines not loaded yet are kept (src/mirror.rs:197-202). | This screen's view. Brief:599 names recently selected view. |
| Core path | settings.json `core` (src/settings.rs:373-375). | A local binary path. |
| Sound file paths | settings.json `sounds.done`, `sounds.blocked` (src/settings.rs:536-546). | Local files. |
| `option_as_alt` | settings.json (src/settings.rs:412-414). | macOS keyboard only. |
| Scroll speed | settings.json `terminal_scroll_speed` (src/settings.rs:393-394). | Depends on the input device. |
| Telemetry | settings.json `telemetry` (src/settings.rs:398-400) and the install id (src/telemetry.rs:643-655). | Consent per install. |
| `clipboard_write` | settings.json (src/settings.rs:401-403). | Security choice per device. |

Also device-local today, and kept so in M08: `layouts/` and `layouts/.state/`, `shared.json`
`sidebar.*` and `files.refresh`, mods' localStorage, `seen.json` (view placements and link
enrollments already offered to a layout, not agent seen state; src/window.rs:425-426, 525), the lost-program ledger
`data/rea-programs.json`, the control socket `herdr-app.sock` (src/control.rs:15-17), and the web's
open tabs, active tab and split (web/src/app/pages/workspace.ts:46-49).

## Corrections for Phase R

Found while building this matrix. Not changed here.

| Document | Says | Code or core says |
|---|---|---|
| docs/CROSS-PLATFORM-PROTOCOL.md:23 | `herdr-app` is "last writer wins". | Compare-and-set; the first commit wins and the other edit is dropped (src/mirror_sync.rs:90-111; src/window.rs:2199-2207). Brief:570 repeats the old wording. |
| docs/CROSS-PLATFORM-PROTOCOL.md:24 | Machine state changes arrive as events. | Core 0.1.22 has no machine-state event (schema `events.subscribe`). The desktop polls `machine.list` (src/window.rs:783). |
| docs/WEB-ARCHITECTURE.md:22-24 | Desktop spaces appear in the browser on a shared core session. | True only in the untested host-core mode. The deployed gateway has its own core. |
| src/layout_sync.rs (name) | Suggests cross-device sync. | Stores per-screen clicks in `layouts/.state/` (src/layout_sync.rs:1). |

## Unverified

- Remote `doc` events on the local stream. The desktop relies on it (comment at src/window.rs:762).
  The core source supports it: a core subscribes to each machine with no filter and re-emits that
  machine's own `doc` events locally (core-src/remote.rs:368, 549-554). Not observed against a live
  core.
- `doc.get` with `on`. The core source forwards it to that machine; no cache is involved
  (core-src/remote.rs:844-856). Not observed against a live core.
- Whether `/attach/t3` and `/attach/<name>` give two browser controllers for one terminal.
- Which desktop build runs on the person's Windows PC.
- Whether the deployed instance has an owner account (see "Baseline": the lead's report and the
  data folder disagree).
- Which peer IP the gateway sees behind the tunnel.
- The shape of a live `herdr-app` document. The shape above comes from the serde code; no live
  document was read.
- Which mod-owned keys exist in settings.json.
- The web's copy-on-select behaviour.
