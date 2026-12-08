# Milestone 09 plan — rename Herdr REA to OpTermix

Target: **OpTermix v0.9.0 — "One Terminal. Infinite Agents. Anywhere."** Brand colours
`#44E5AE` (accent) and `#0B111A` (ground). Starting point: `main` at v0.8.0 (same tree as
`feature/m08-unified-ecosystem`, `9676ccb`). The person chose the name on 2026-11-29 after the desk
check in [M09-NAME-CHECK.md](M09-NAME-CHECK.md). That check recommended against "OpTermix"
because of the Termix product. The person made the decision knowing this, and the risk is listed
below.

**Verdict: IN PROGRESS, not release-ready. Progress: 3/18 gates PASS (1, 8 Linux leg, 17), plus
the Linux legs of 5, 9, 10, 11 and 13 (S8); see
[Gate status](#gate-status-integration-review-2026-12-05).** S1-S10 and S12 are built and
committed locally; CI (S11: written, never run) and the release (S13) are open. The S8 Linux
upgrade run (2026-12-05, [`s8/upgrade.json`](evidence/m09/s8/upgrade.json), 93 PASS, 0 FAIL) moved
paired 0.8.0 installs (deb, tar.gz, the real 0.9.0 window) to a 0.9.0 test build with the keyring
items, settings, sessions and pairing kept, and rolled back; the Windows gates 6 and 12 and the
Windows legs of 9 need a runner. The full regression of the
committed tree `96c5fa8` passed on 2026-12-05 ([`regression.json`](evidence/m09/regression.json)). This plan comes from a
read-only survey of the tree on 2026-11-29; the status lines were updated by the integration review
on 2026-12-05 and by S8.

## Scope

In scope (0.9.0):

- the product name, window and web titles, PWA, icons, installers, package and binary names,
  release asset names, CasaOS tile text and icon, Docker image name, docs, README, release page
  and the GitHub repository name;
- **one-time migrations** that move every existing 0.8.0 install (Linux desktop, Windows desktop,
  the live CasaOS Hub) to 0.9.0. Pairing, `hub_id`, `device.json`, keyring items, settings,
  layouts, mods, the lost-programs data and running terminals must all survive;
- the identifiers that M10+ (Android, Wear OS) will depend on, fixed now. They are listed
  but not built ([Ids M09 fixes for M10+](#ids-m09-fixes-for-m10)).

Out of scope:

- any protocol, behaviour or feature change;
- renaming the third-party herdr-core runtime (`herdr-core`, `hc`, `releases.herdr.dev`);
- renaming wire protocols, labels, document names or internal crate names (see the decision
  table);
- Android, Wear, iOS and store work (M10+);
- buying domains, filing trademarks or renaming the repository. The person does these.

Rule for every slice: **when in doubt, keep the old identifier and change only the text people
see.** A renamed internal id has no value for users, and every renamed persistent id needs a
migration that can break a working install.

## Inventory summary

Counts come from the tracked files outside `vendor/` and `docs/evidence/` (1,335 files). Evidence
and the CHANGELOG history are records and are never rewritten.

| Pattern (`Herdr REA`, `herdr-rea`, `herdr_rea`, `HerdrREA`) | Lines | Files |
|---|---:|---:|
| `docs/` | 502 | 85 |
| `connector/` | 208 | 35 |
| `scripts/` | 228 | 33 |
| `design/` | 117 | 29 |
| `packaging/`, `distribution/`, `deployment/` | 93 | 10 |
| `defaults/` (mods, frame, `AGENTS.md`) | 51 | 10 |
| `gateway/` | 37 | 15 |
| top-level `README`, `CHANGELOG`, `CONTRIBUTING`, `SECURITY` | 34 | 4 |
| `web/` | 34 | 15 |
| `src/` | 27 | 7 |
| `.github/` | 24 | 6 |
| `protocol/` | 20 | 9 |

Other families, all files:

| Pattern | Lines | Files |
|---|---:|---:|
| `REA_*` environment variables (gateway, scripts, compose) | 730 | 113 |
| `HERDR_*` environment variables (most inherited from upstream herdr-app) | 215 | 94 |
| `HERDR REA` upstream-sync code markers | 248 | 143 |
| wire and signature ids (`rea-connector.v1`, `rea-sync.v1`, `rea-terminal.v2`, `rea-pair.v1`, ...) | 325 | 87 |
| `rea.*` labels, document names and browser storage keys | 270 | 62 |
| `iampmpksamy/Herdr-REA` URLs | 17 | 15 |

### A. User-visible text

| Item | Where (examples) |
|---|---|
| Product name constant | `src/rea.rs:9` `PRODUCT = "Herdr REA"`; `src/main.rs:50,285`; `herdr-app --version` prints `herdr-app 0.8.0 (Herdr REA)` (checked by `scripts/package-linux.py:106`) |
| Desktop frame mods | `defaults/frame/{welcome,settings,palette,feedback}/main.js`, `defaults/frame/settings/ecosystem.js`; `REA_REPO = "iampmpksamy/Herdr-REA"` at `defaults/frame/settings/main.js:12` |
| Web title and pages | `web/src/index.html:5,16`; route titles `web/src/app/app.routes.ts:30-47` ("Sign in · Herdr REA"); `web/src/app/pages/auth-pages.ts:59,61`; `pages/pair.ts:77,92`; `pages/home.ts:119` |
| PWA | `web/public/manifest.webmanifest` (`name`, `short_name` "Herdr REA"; no `id`); `web/public/icons/*`, `favicon.ico` |
| Icons | `assets/icons/herdr-rea.{ico,png}`; the ram-in-tile SVG embedded in `deployment/casaos/docker-compose.yml` (`icon`, `thumbnail`) |
| CasaOS tile | `deployment/casaos/docker-compose.yml`: `title: Herdr REA`, `developer`, `description`, `tagline`, `tips`, `REA_HUB_NAME: Herdr REA Hub`; Hub default name `herdr-rea-hub` (`gateway/src/db.rs:209`) |
| Keyring label | `connector/src/keystore/mod.rs:52` "Herdr REA device key" (visible in Seahorse) |
| systemd unit description | `connector/src/autostart.rs:73` `Description=Herdr REA connector` |
| Release assets | `HerdrREA-<v>-x64.msi`, `HerdrREA-<v>-x64.zip` (`packaging/windows/build-msi.ps1:10-11`); `HerdrREA-<v>-linux-x86_64.tar.gz` (`scripts/package-linux.py:109`); `herdr-rea_<v>_amd64.deb`; CI artifact names (`release-windows.yml:69,85`, `ci-linux.yml:84`) |
| Release page | `packaging/release-page/index.html` (title, nav, download links, `/site/herdr-rea.png`) |
| Docs and website | 85 docs, README, `NOTICE-REA.md`, `docs/LINUX-PRODUCT-IDENTITY.md`, `design/herdr-rea-*.{html,pdf,figcraft}`. There is no public website or store listing yet |

### B. Binaries and packages

| Item | Today | Source |
|---|---|---|
| Desktop executable | Rust package `herdr-app`, staged as `herdr-rea` / `herdr-rea.exe` | `Cargo.toml:9`, `build-msi.ps1:42`, `package-linux.py:56` |
| Connector | package and bin `herdr-rea-connector`, lib `herdr_rea_connector` | `connector/Cargo.toml`; `src/rea.rs:28` |
| Hub | package and bin `herdr-rea-gateway`; `/opt/herdr-rea/herdr-rea-gateway` in the image | `gateway/Cargo.toml`, `deployment/self-host/Dockerfile:39-55` |
| Shared crate | `rea-protocol` | `protocol/rea-protocol/Cargo.toml` |
| herdr-core | `core/herdr-core(.exe)` plus the `hc` copy or link; downloaded from `releases.herdr.dev` and checked by sha256 | `build-msi.ps1:44-45`, all CI workflows |
| deb | `Package: herdr-rea`, `/opt/herdr-rea`, `/usr/bin/herdr-rea`, `/usr/bin/herdr-rea-connector`, `/usr/share/applications/herdr-rea.desktop`, hicolor `herdr-rea.png`, `StartupWMClass=herdr-rea`. No maintainer scripts | `scripts/package-linux.py:25-205` |
| MSI | `Package Name="Herdr REA"`, `Manufacturer="Herdr REA project"`, **UpgradeCode `8AED3FF3-41EA-4313-A2B6-4A0A803D9E62`**, per-user `%LOCALAPPDATA%\Programs\Herdr REA`, `HKCU\Software\Herdr REA`, Start-menu shortcut "Herdr REA", `MajorUpgrade AllowSameVersionUpgrades` | `packaging/windows/HerdrREA.wxs` |
| Docker image | `herdr-rea-gateway:<v>-uid<uid>`, built locally (`pull_policy: never`). The tree builds it locally; since 2026-11-28 the 0.8.0 image is also published privately as `ghcr.io/iampmpksamy/herdr-rea-gateway:0.8.0` (and `:0.8.0-uid1000`), not referenced by the compose files | `deployment/*/compose*.y*ml` |
| CasaOS | app id and `store_app_id` `herdr-rea`, container `herdr-rea-gateway`, data `/DATA/AppData/herdr-rea/{data,home,workspace}`, port 8792 through `cloudflared@6dainas` | `deployment/casaos/docker-compose.yml` |
| npm | `herdr-rea-web` (private) | `web/package.json` |

### C. Persistent identifiers (renaming any of these breaks an existing install)

| Identifier | Value | Source | Who holds it |
|---|---|---|---|
| App home | `$HERDR_APP_HOME`, else `$XDG_CONFIG_HOME/herdr-rea`, else `~/.config/herdr-rea`, **on every OS including Windows** | `src/mods.rs:60-66`, `connector/src/paths.rs:15-20` | settings, layouts, keys, mods, `data/rea-programs.json`, `herdr-app.sock`, `connector/` |
| Connector state | `<home>/connector/{device.json, pairing.json, policy.json, registry.json, answered.json, audit.jsonl, status.json, connector.lock, inbox/, device.key}` | `connector/src/paths.rs` | pairing (`hub_id`, `device_id`) |
| **Home tag** | first 16 hex characters of SHA-256 of the **canonical app home path** | `connector/src/paths.rs:53-56` | **the key that finds the device's keyring items.** Moving the folder changes the tag and makes the keys unreachable |
| Secret Service item | attributes `{application:'herdr-rea-connector', hub_id, home_tag, slot}` | `connector/src/keystore/secret_service.rs:12-15` | device key, `next`, `pending`, `cf-access` |
| Credential Manager | generic credential `herdr-rea-connector/<hub_id>/<home_tag>/<slot>` | `connector/src/keystore/mod.rs:165`, `credman.rs:23` | same |
| File key store | `device.key` `{v:1, hub_id, home_tag, slots}`; a tag mismatch is read as **empty** | `connector/src/keystore/file.rs:32-36` | same, opt-in |
| Autostart | systemd user unit `herdr-rea-connector.service` (+ `default.target.wants` link) or XDG `autostart/herdr-rea-connector.desktop`; another home gets `-<tag>`. Windows `HKCU\...\Run` value `HerdrREAConnector`. All hold the **absolute connector path** (`/opt/herdr-rea/...`, `%LOCALAPPDATA%\Programs\Herdr REA\...`) | `connector/src/autostart.rs:5-19,73,183` | remote access after sign-in |
| Core sessions | `herdr-rea` (desktop, `src/rea.rs:17`), `herdr-rea-web` (Hub container, `gateway/src/config.rs:36`); test sessions `rea-m08-*` | | the running terminals and herdr-core's per-session state |
| Window / app id | `herdr-rea` (Wayland app_id, X11 class, `.desktop` id, icon name); `HERDR_APP_ID` overrides it | `src/rea.rs:13`, `src/main.rs:277` | pinned dock launchers |
| Hub data | `gateway.db` (`hub_id` stored in the DB), `hub.key`, `backups/gateway-v<n>-*.db` | `gateway/src/db.rs:22,326` | the Hub identity |
| Cookies | `__Host-rea_session` (secure) / `rea_session` | `gateway/src/config.rs:181` | browser sign-ins |
| Browser storage | `rea.tabs.v1`, `rea.view.v1`, `rea.client_id` (localStorage/sessionStorage) | `web/src/app/core/{ids,local-view}.ts` | per-browser state |
| Env vars | `REA_GW_*` (19), `REA_HUB_*` (2), `REA_CONN_TTY_CHILD`, `REA_UID`, `REA_PROJECT`, `REA_VERSION`, `REA_PORT`; `HERDR_APP_HOME`, `HERDR_APP_ID`, `HERDR_RELEASES_URL`, `HERDR_TELEMETRY`, `HERDR_TEST_*` ... | `gateway/src/config.rs`, compose files, `.env` files on hosts | the live CasaOS compose and every self-host `.env` |
| Wire protocols | `rea-connector.v1`, `rea-sync.v1`, `rea-terminal.v1/.v2`; auth scheme `rea-device` | `protocol/rea-protocol/src/wire_*.rs`, `gateway/src/api.rs:115` | 0.8.0 peers |
| Signed-string contexts | `rea-pair.v1`, `rea-pair-poll.v1`, `rea-pair-final.v1`, `rea-pair-approved.v1`, `rea-rotate.v1`, `rea-self-revoke.v1` | `protocol/rea-protocol/src/auth.rs:37,45` | every signature check |
| Core documents and labels | doc `rea.control`, `herdr-app`; labels `rea.client`, `rea.op`, `rea.by`, `herdr.seen`, `herdr.space`, `herdr.tab`, `herdr.pinned` | `protocol/rea-protocol/src/labels.rs` | stored inside each core; read by 0.8.0 peers and upstream herdr-app |
| Mod API | module `"herdr"`, `defaults/herdr.d.ts`; control socket `herdr-app.sock` | `src/mods.rs:1185`, `src/control.rs:16` | user and agent-written mods |
| MSI UpgradeCode | `8AED3FF3-41EA-4313-A2B6-4A0A803D9E62` | `HerdrREA.wxs:13` | Windows upgrades |
| GitHub repo | `iampmpksamy/Herdr-REA`; **installed 0.8.0 apps call `api.github.com/repos/iampmpksamy/Herdr-REA/releases`** and accept only URLs starting `https://github.com/iampmpksamy/Herdr-REA/releases` | `defaults/frame/settings/main.js:12-13,1008,1017,1046`; `src/feedback.rs:120`; WiX `ARPHELPLINK` | update checks of installed apps |

Not found in the tree: a separate XDG data or state folder of our own (herdr-core keeps its own
state per session; the app keeps everything in the app home), and a published GHCR image.

### D. Code identifiers

Crates `herdr-app` (upstream package name), `herdr-rea-connector` / `herdr_rea_connector` (127
`herdr_rea` lines, mostly tests), `herdr-rea-gateway`, `rea-protocol`; module `src/rea.rs`,
`src/rea_lost.rs`; Angular component prefix `rea-` (`<rea-icon>`); npm `herdr-rea-web`; CI
workflow files `ci-*.yml` (generic names) with step names such as "Herdr REA identity checks"
(`ci-windows.yml:58-61`, which greps `src/rea.rs`); WiX file `HerdrREA.wxs`; scripts
`make-rea-icon.ps1`, `rea-env.{sh,ps1}`, `m08-sandbox.sh`; 248 `HERDR REA` upstream-sync markers.

## Decision table

R = rename now · M = rename with a migration · K = keep for compatibility · D = defer.
**Bold** rows need the person's confirmation (see [Decisions to confirm](#decisions-to-confirm)).

| Group | New value | Decision | Reason |
|---|---|---|---|
| Product name in every UI, title, about, help, CLI usage text | OpTermix | R | the point of M09 |
| Version suffix | `herdr-app 0.9.0 (OpTermix)` | R | keeps the `herdr-app <v>` prefix that `src/update.rs:402` and packaging parse |
| Web title, route titles, manifest `name`/`short_name` | OpTermix | R | add `"id": "/"` to the manifest so installed PWAs keep their identity (the default id is `start_url`, also `/`) |
| Icons (desktop, web, PWA, CasaOS, ICO, hicolor) | OpTermix logo in #44E5AE / #0B111A | R, **needs the person's logo** | placeholder: a wordmark tile generated from the colours, marked as temporary |
| Desktop executable | `optermix` / `optermix.exe` (Rust package stays `herdr-app`) | R | the package name is upstream's; only the staged name changes |
| Connector binary | `optermix-connector` (lib `optermix_connector`) | M | autostart entries hold the old absolute path: rewrite them, plus compat links for one release |
| Hub binary | `optermix-hub` | R | only inside the image; the entrypoint and healthcheck change together |
| **Linux app id** (Wayland app_id, WM class, `.desktop` id, icon name) | **`com.optermix.OpTermix`** (alternative: `optermix`) | R | reverse-DNS is what Flathub and the GNOME/KDE stores require. Doing it now avoids a second rename later. Pinned dock launchers drop once in either case |
| deb package | `optermix`, `/opt/optermix`, `/usr/bin/optermix`, `/usr/bin/optermix-connector` | M | `Conflicts`/`Replaces`/`Provides: herdr-rea`; compat links (below) |
| Archive and installer names | `OpTermix-<v>-x64.msi`, `OpTermix-<v>-x64.zip`, `OpTermix-<v>-linux-x86_64.tar.gz`, `optermix_<v>_amd64.deb` | R | new files; old releases stay as published |
| **MSI UpgradeCode** | **keep `8AED3FF3-…9E62`** | K | MajorUpgrade replaces Herdr REA in place (see the design) |
| MSI ProductName, Manufacturer, folder, shortcut, registry key | `OpTermix`, `OpTermix project`, `%LOCALAPPDATA%\Programs\OpTermix`, `HKCU\Software\OpTermix` | M | the old product's uninstall removes its own folder and key |
| **App home** | **`~/.config/optermix`** (`$XDG_CONFIG_HOME/optermix`) | M | one-time move with a pinned home tag and a legacy fallback (see the design) |
| `HERDR_APP_HOME` | keep; **no `OPTERMIX_*` alias in 0.9.0** | K | upstream-inherited; used by every sandbox script. Add an alias only if a user asks |
| **Keyring items** (Secret Service `application`, Credential Manager target prefix) | **keep `herdr-rea-connector`**; new items get the label "OpTermix device key" | K | lookup keys, not branding. Keeping them means **no secret is ever copied** |
| Home tag | pinned to the 0.8.0 value for a migrated home | M | see the design |
| Autostart entries | `optermix-connector.service` / `.desktop`; Run value `OpTermixConnector` | M | the old entries point to binaries the upgrade removes |
| Core sessions `herdr-rea`, `herdr-rea-web` | keep | K | renaming would orphan running terminals and the lost-programs record. Never shown to users. Test sessions become `rea-m09-*` |
| Hub DB file, `hub.key`, `hub_id` | keep | K | the Hub identity that every paired device signs against |
| Cookie names | keep `__Host-rea_session` / `rea_session` | K | renaming signs every browser out for no gain |
| Browser storage keys `rea.*` | keep | K | same origin; invisible |
| **`REA_*` env vars** | **keep, no `OPTERMIX_*` aliases in 0.9.0** | K | the live CasaOS compose, every self-host `.env` and CI use them. Two names for one setting invite conflicts. Revisit at 1.0 |
| Other `HERDR_*` env vars | keep | K | upstream herdr-app's |
| Wire protocols, auth scheme, signed-string contexts | keep | K | 0.8.0 desktops and a 0.9.0 Hub (or the reverse) must still talk; a changed signature context breaks every signature |
| Core doc and label names (`rea.control`, `rea.*`, `herdr.*`, `herdr-app`) | keep | K | stored in cores and read by 0.8.0 peers and upstream |
| Mod API module `"herdr"`, `herdr.d.ts`, `herdr-app.sock` | keep | K | upstream API; user mods import it. An `"optermix"` alias is deferred |
| herdr-core, `hc`, `releases.herdr.dev`, `HC_SESSION` | keep | K | third-party runtime. Attribution in About and NOTICE stays ("built from herdr-app, Apache-2.0; uses herdr-core") |
| Docker image | `optermix-hub:<v>-uid<uid>` | R | built locally; the old image stays for rollback |
| **CasaOS app id** | **keep `herdr-rea`** (same tile; title, icon and text become OpTermix) | K | a new id means a new tile, new data paths, a data copy and a changed tunnel target. A move to a new id can come later, at 1.0 |
| CasaOS `container_name` | keep `herdr-rea-gateway` in 0.9.0 | K | the sandbox guards and runbooks name it; renaming adds risk and no value |
| `NOTICE-REA.md` | `NOTICE.md` (OpTermix notice; keeps the herdr-app attribution) | R | Apache-2.0 attribution text is kept word for word |
| Crate and module names `rea-protocol`, `src/rea.rs`, `rea_lost`, `<rea-icon>`, `rea-env.sh` | keep ("REA" becomes an internal codename) | D | churn across 60+ files, no user value, and harder upstream syncs |
| `HERDR REA` code markers | keep | K | the roadmap's upstream-sync rule |
| npm `herdr-rea-web` | `optermix-web` | R | private, no consumers |
| CI step names and artifact names | OpTermix | R | the identity check in `ci-windows.yml` tests the new constants |
| **GitHub repository** | **`optermix/optermix` (new org) or `iampmpksamy/OpTermix`** | M (person) | GitHub redirects web, git and API requests after a rename or transfer, as long as the old name is never reused |
| Docs | rename in current docs; history (CHANGELOG entries, milestone reports, `docs/evidence/`) unchanged | R | records stay true |
| `design/herdr-rea-*` | regenerate as `design/optermix-*` once the logo exists | D | needs the logo |

## Migration designs

All migrations live in one small std-only crate, `crates/optermix-migrate`, used through a path
dependency by the desktop (`herdr-app`) and the connector. Neither binary can then migrate
differently from the other. It writes `<new home>/migrated-from.json`
(`{from, to, at, by, version, pinned_home_tag}`) and appends a line to `connector/audit.jsonl`.

### M1. App home move: `~/.config/herdr-rea` to `~/.config/optermix`

Runs first thing in `main` of both binaries, before `select_core_session`, any thread, the control
socket or the connector lock. It applies only when `HERDR_APP_HOME` and `--home` are unset (the
default home):

1. New exists → use it (done). Neither exists → fresh install, use new.
2. Only the legacy home exists → take `<legacy>/.migrate.lock` (flock / LockFile).
3. If `<legacy>/connector/connector.lock` is held, a 0.8.0 (or orphaned) daemon is running: post
   `stop` to `<legacy>/connector/inbox` (the 0.8.0 inbox format, unchanged) and wait up to 10 s.
   If `<legacy>/herdr-app.sock` answers, an old desktop window is open: **do not migrate this
   run**. Use the legacy home in place (the fallback read), show a one-line notice ("Close the old
   Herdr REA window to finish the move") and try again on the next start.
4. Compute the legacy tag (the same function as `paths::home_tag`, on the canonical legacy path) and
   write it to `<legacy>/connector/home_tag.pinned` (0600) **before** the move.
5. `rename(legacy, new)`, which is atomic on the same filesystem. If the rename fails (cross-device
   `XDG_CONFIG_HOME`, a Windows sharing violation): copy into `<new>.partial`, fsync, compare a file
   list with sizes and SHA-256, rename `<new>.partial` to `<new>`, then rename the legacy folder to
   `herdr-rea.migrated-<stamp>` (kept, never deleted by us). On any error, remove `<new>.partial`
   and fall back to the legacy home for this run.
6. Write `migrated-from.json`, release the lock and continue with the new home.

The fallback read: while a migration is impossible, every path resolves to the legacy home, so
0.9.0 still works exactly like 0.8.0 with the old folder.

As built in S2 (deviations from the steps above, after review):
- The move lock is `<config>/.optermix-migrate.lock`, beside the two folders, not inside the old
  one (an open handle inside a folder stops its rename on Windows). The lock file is never removed:
  removing it would let a start waiting on the removed file and a start that created a new one
  both hold the lock (std opens files with `FILE_SHARE_DELETE`, so this applies on Windows too).
- Step 3's notice: a 0.9.0 window that opens shows the notice as a toast (stderr and the log
  reach nobody when the window starts from the menu). A bare launch that only raises an old 0.8.0
  window (that window cannot show it) sends a desktop notification through `notify-send` on Linux
  when it is installed; on Windows that case still only writes to stderr and the move happens at
  the first start after the old window is closed.
- A connector command whose move stopped a running 0.8.0 connector starts one again for the new
  home, unless the command starts or stops the connector itself.

There is no symlink at the old path. A symlink would canonicalize to the new path, so a downgraded
0.8.0 connector would compute a different tag and lose its keys. **Rollback** to 0.8.0 is
`mv ~/.config/optermix ~/.config/herdr-rea` plus deleting `home_tag.pinned`. The tag then equals the
canonical path again, so the keys are found. This is documented in `MIGRATION-GUIDE.md` and tested
(gate 9).

Path references inside the home that are not hard-coded and need checking:
`policy.json` `start_roots` (refused inside the app home, so there are none), the autostart
`--home` argument (M3), `settings.json` mod and sound paths (relative). The refused-roots check
(`connector/src/policy.rs:341`) must refuse both `.config/optermix` and `.config/herdr-rea`.

### M2. Keyring continuity: pinned home tag, no secret copied

`Home::home_tag()` returns `connector/home_tag.pinned` when it exists and holds 16 hex characters,
otherwise the hash of the canonical path. With the tag pinned, the item names stay as they were:
Secret Service `application='herdr-rea-connector'` and Credential Manager
`herdr-rea-connector/<hub_id>/<tag>/<slot>`. The file store's `home_tag` field stays as well.
After the move the same items are found, and **no secret is read, copied, re-written or deleted**
by the migration. New items written after 0.9.0 (rotation, a new pairing) use the same attributes
with the label "OpTermix device key".

Rejected alternative: copying each slot to `optermix-connector/...` items under the new tag, then
deleting the old items after the first authenticated connect. It needs four slots × two OS stores
of copy-verify-delete code, can leave a half-copied state, and on Linux it can raise an unlock
prompt during an upgrade. It brings no user-visible gain.

Sandboxes keep using explicit `--home` paths and never get a pinned tag, so two sandboxes still
never share a key (gate 7 checks this).

### M3. Autostart replacement

Run by the connector after M1, when the default home is in use, on every start until it succeeds:

- **Linux systemd:** if `~/.config/systemd/user/herdr-rea-connector.service` exists and was
  written by us (its first-line marker `# Written by herdr-rea-connector autostart enable`), write
  `optermix-connector.service` with the same `--session`, the new home and the new executable path.
  Move the `default.target.wants` link, delete the old unit and link, then run
  `systemctl --user daemon-reload` (best effort). Units without the marker are reported and not
  touched.
- **Linux XDG fallback:** the same for `~/.config/autostart/herdr-rea-connector.desktop`.
- **Windows:** if the Run value `HerdrREAConnector` exists, write `OpTermixConnector` with the new
  path, the same session and the new home, then delete the old value.
- Entries for non-default homes (`-<tag>` suffix) are left alone and reported by `status`.
- A **compat link for one release** covers the time between the package upgrade and the first
  0.9.0 start (a reboot before the app is opened). The deb ships
  `/opt/herdr-rea/herdr-rea-connector → /opt/optermix/optermix-connector` and
  `/usr/bin/herdr-rea-connector → /opt/optermix/optermix-connector`. The old unit then still
  starts, runs the 0.9.0 connector, and that connector migrates the home and rewrites the unit.
  The links are removed in 1.0. Windows cannot link through an MSI that removed the old folder.
  There, the Run value fails silently until the app is opened once. The app's existing
  `start_connector` starts the 0.9.0 connector, which rewrites the value. This is documented as a
  known one-time gap.

As built in S3 (`connector/src/autostart.rs` `migrate_legacy`, called from `cli.rs` before every
command except `version`; deviations from the steps above):
- It runs when the command's home is the default one by the desktop's rule (no `--home`, or one
  naming it; `HERDR_APP_HOME` included, since 0.8.0 named that home's entry plainly too) and is not
  the 0.8.0 folder of a deferred move. An entry is replaced only when its `--home` is that home, or
  the 0.8.0 default folder for the new default folder: a plain-named 0.8.0 entry for another
  `HERDR_APP_HOME` is left and reported.
- 0.8.0 wrote no marker into XDG desktop files. One counts as the connector's when its `Name=` is
  0.8.0's and its `Exec=` is `<…/herdr-rea-connector> run --home … --session …`. New desktop files
  carry the marker as their first line, as units do.
- A new entry that already exists is kept (only the old one and its link go); a unit without a
  `default.target.wants` link stays without one. `daemon-reload` runs only when a unit changed,
  and not when this process is itself the 0.8.0 unit's service (its `/proc/self/cgroup` ends in
  that unit; the first boot after the upgrade): a reload would turn the running service into a
  not-found unit without `Restart=on-failure`/`KillMode=process`. systemd reads the new unit and
  link when the user manager next starts.
- An entry of the new name that `autostart enable` wrote while the move was deferred names the
  0.8.0 folder; after the move it is rewritten (same session, link as it was) to name the new home.
- Non-default homes: never replaced automatically. Their own `autostart enable` writes the new
  name and removes their 0.8.0 entry; `autostart disable` (also run by revocation and `forget`)
  removes both, so a revoked home leaves no 0.8.0 entry behind. `autostart status` counts a 0.8.0
  entry of the home as enabled.
- Reporting: `autostart status` has `legacy` (each 0.8.0 entry under the home's name with a note);
  `status` has `autostart_legacy` when there is one; without `--json` a replaced or left entry is
  named on stderr.
- The unit `Description=` and desktop `Name=` say "OpTermix connector" (S5 lists the unit
  description; the writer changed here anyway).

### M4. MSI upgrade from Herdr REA

**Keep the UpgradeCode.** `MajorUpgrade` finds the Herdr REA 0.x product, installs OpTermix 0.9.0
into `%LOCALAPPDATA%\Programs\OpTermix`, and removes the old product: its folder, its Start-menu
shortcut and `HKCU\Software\Herdr REA`. "Apps & features" then shows one entry, "OpTermix".
Consequences and changes:

- A connector or app still running from the old folder blocks file removal (Restart Manager
  prompt, or a reboot request). Add `util:CloseApplication` for `herdr-rea.exe` and
  `herdr-rea-connector.exe` (graceful close, then terminate, `RebootPrompt="no"`). The connector
  daemon has no window, so before the install the MSI runs the old connector's own `stop` as a
  deferred custom action. If that fails, Restart Manager stops it. Verified on the runner (gate 12).
- `DowngradeErrorMessage` names OpTermix. Downgrading to 0.8.0 means uninstall plus the M1
  rollback.
- A new UpgradeCode was considered and rejected: both products would install side by side, two
  connectors could race for one home, and users would have to uninstall Herdr REA by hand.
- Unsigned, as before (code signing is M14–15).

### M5. deb upgrade

Control fields of `optermix 0.9.0`:

```
Package: optermix
Conflicts: herdr-rea
Replaces: herdr-rea
Provides: herdr-rea
```

`apt install ./optermix_0.9.0_amd64.deb` removes `herdr-rea` and installs OpTermix in one
transaction. `Replaces` allows the compat links under `/opt/herdr-rea/` and `/usr/bin/`. User
files are never touched (packages never install autostart, and there are no maintainer scripts;
keep it that way). A transitional `herdr-rea 0.9.0` package (`Depends: optermix`) is only useful
with an apt repository, which does not exist, so it is deferred. The TAR.GZ is portable: the
person extracts it somewhere new, and M1 and M3 do the rest.

As built in S4 (M4 and M5; deviations from the steps above):
- Names: the connector crate, lib and binary are `optermix-connector` / `optermix_connector`; the
  desktop stages `herdr-app` as `optermix` / `optermix.exe` and finds `optermix-connector` beside
  it (`src/rea.rs` `CONNECTOR`); the settings frame runs `optermix-connector`. The Hub binary
  (`optermix-hub`) moves to S7 with the Dockerfile entrypoint, healthcheck and `backup.sh` that
  name it, so the image never ships a half-renamed binary.
- deb (`scripts/package-linux.py`): `optermix_<v>_amd64.deb`, `OpTermix-<v>-linux-x86_64.tar.gz`,
  `.manifest.json` and `SHA256SUMS.txt`; `/opt/optermix`, `/usr/bin/optermix`,
  `/usr/bin/optermix-connector`, `optermix.desktop` (`StartupWMClass=optermix`) and hicolor icons
  16–512 px plus `scalable/apps/optermix.svg` from `design/brand/`. Compat links, deb only:
  `/opt/herdr-rea/{herdr-rea,herdr-rea-connector}` and `/usr/bin/{herdr-rea,herdr-rea-connector}`
  to the new programs, and `/opt/herdr-rea/core/{hc,herdr-core}` to the new core (S4 review). Still no maintainer scripts. Until S5 switches the shown name, the package
  accepts `herdr-app <v> (Herdr REA)` as well as `(OpTermix)` from `--version`, and the window
  still sets the 0.8.0 app id, so the dock does not group the window with `optermix.desktop`
  until S5.
- MSI (`packaging/windows/OpTermix.wxs`): same UpgradeCode; `MajorUpgrade
  Schedule="afterInstallExecute"`, because the util extension schedules `CloseApplication` before
  `InstallFiles`: the default schedule would remove the old product before anything was closed.
  The Start-menu shortcut component gets a new GUID (its key path moved to `HKCU\Software\OpTermix`;
  with the old GUID the old product's uninstall would keep its shortcut). The connector `stop`
  actions are deferred, run after `InstallInitialize`, and only when AppSearch found
  `herdr-rea-connector.exe` in the 0.8.0 folder (or `optermix-connector.exe` in the new one).
  `CloseApplication` covers `herdr-rea.exe`, `herdr-rea-connector.exe`, `optermix.exe` and
  `optermix-connector.exe` (close message, then terminate, `RebootPrompt="no"`). `build-msi.ps1`
  adds `WixToolset.Util.wixext/5.0.2`. Not built here: the runner checks it (gates 4, 6, 12).
- The 0.8.0 core (S4 review, decided): `core\hc.exe` (and `herdr-core.exe`) in the old folder is
  the hc server holding every terminal of the `herdr-rea` session, so the MSI never closes it. It
  is not in `CloseApplication`; `MSIRESTARTMANAGERCONTROL=Disable` keeps Windows Installer's
  Restart Manager dialog (whose default would close it) from appearing; `REBOOT=ReallySuppress`
  keeps a still-running core from turning into a reboot prompt (its files may stay in the old
  folder until the next restart; 0.9.0 never uses that folder, and its own `core\hc.exe` reaches
  the running server, same core 0.1.22 and session). README.txt and the release page keep the
  RELEASE.md instruction: for a clean upgrade, quit and stop the 0.8.0 core first
  (`HC_SESSION=herdr-rea`, `core\hc.exe server stop`). Gate 12 covers the live-core case.
- deb core links (S4 review): `/opt/herdr-rea/core/hc` and `/opt/herdr-rea/core/herdr-core` are
  file links to `/opt/optermix/core/` for one release, because a 0.8.0 connector daemon still
  running across the upgrade re-runs the core path it resolved at start on every reconnect, and a
  0.8.0 window still open has `/opt/herdr-rea/core` first on PATH. File links, not a directory
  link (dpkg cannot replace the 0.8.0 core folder with a link without maintainer scripts).
- Old names left for later slices (S4 review): `web/src/app/core/files.ts` (the
  `herdr-rea-connector policy set capabilities.git_write=true` hint) and
  `web/src/app/pages/machines.ts` (the `herdr-rea-connector status` hint) are S6;
  `defaults/frame/settings/ecosystem.js` "isn't installed beside Herdr REA" (`NOT_INSTALLED`
  text and the Local-mode note "Install a Herdr REA package that includes it") are S5. The
  connector's `policy.rs` `HOME_ROOT` hint was fixed in S4 (`optermix-connector policy set`).
- The deb upgrade from the published 0.8.0 deb is checked without root by
  `scripts/m09-s4-deb-upgrade.sh` (fakeroot `dpkg --root`, bwrap for the program checks); the
  real `apt install` leg stays with gate 5 on the runner.

As built in S5 (desktop user-visible text and the app id; deviations from the steps above):
- `src/rea.rs`: `shown_product()` returns `PRODUCT` ("OpTermix": window title, setup window,
  `--version` prints `herdr-app 0.9.x (OpTermix)`) and `window_app_id()` returns `APP_ID`
  (`optermix`: Wayland app_id and X11 class, matching `optermix.desktop` `StartupWMClass`;
  `HERDR_APP_ID` still overrides it). `scripts/package-linux.py` accepts only `(OpTermix)` from
  `--version` now. `ci-windows.yml` identity checks grep both switches.
- Text: `--help`, the window and setup-window messages that name the app (setup screen titles,
  layout and mod errors, `hc machine` errors), `src/feedback.rs` (repo URL `iampmpksamy/OpTermix`),
  `src/SKILL.md`, the control-lease label ("a newer OpTermix"), `defaults/frame/*` (welcome,
  palette, feedback, settings incl. About, releases and `ecosystem.js`), `defaults/AGENTS.md`,
  `defaults/herdr.d.ts` and the bundled mods (workspace-chrome sidebar name, delegate, editor).
  Settings "Check GitHub" asks `iampmpksamy/OpTermix` (design M8; until the person renames the
  repository it answers "isn't published on GitHub yet").
- The setup window's "this OpTermix is older than your herdr-core" hint pointed at the official
  Herdr app installer (`releases.herdr.dev/app/install.sh`), which installs a different product;
  it now names the OpTermix releases page.
- Keyring: only the item label changed ("OpTermix device key", "OpTermix Cloudflare Access
  token"); attributes and the Credential Manager target are unchanged, items are found by
  attributes, and 0.8.0 items keep their old label until rewritten (rotation). The unit
  `Description=` was already switched in S3.
- Kept on purpose: the plain upstream name "Herdr" where it names upstream (herdr-core, "Coming
  from herdr?", "Not an official Herdr release", Herdr's servers), the shipped layout names
  "Herdr" and "Herdr 98" (Settings > Look, palette), the updater toasts (the updater never runs in
  this build), the macOS menu (macOS is not shipped), and the `herdr-app` command name in
  `--help`. The in-app icons (`defaults/frame/welcome/rea.png`, the setup-window icon) are S9.
- S5 review fixes: the agent guides (`--skill`, `defaults/AGENTS.md`, `herdr.d.ts`) named official
  Herdr's home `~/.config/herdr-app`; they now say `~/.config/optermix` (test
  `m09_agent_guides_name_this_apps_home_not_official_herdrs`). Plain "Herdr" meaning this app was
  also renamed in the file-conflict save error, the feedback image error, the reserved reset-key
  error, Settings (sound, usage-data text) and the What's new window (title and icon: its notes
  are this repo's CHANGELOG). Prose in `defaults/AGENTS.md` that says "Herdr" for the app and
  code comments are left for the docs slices. `scripts/m06-package-test.sh` is now 0.8.0-only and
  refuses an OpTermix package (use `scripts/m09-s4-deb-upgrade.sh`). New unit tests cover the
  setup hint (OpTermix releases, never `releases.herdr.dev/app`) and the keyring labels.

As built in S6 and S9 (web text, PWA and brand assets; deviations from the steps above):
- Web text: `index.html` title and `<noscript>`, every route title, the shell and sign-in/setup
  brand, "Set up OpTermix", the Pair hint and request line, the app-version labels on Home and
  Machines ("OpTermix 0.8.0" for a 0.8.0 desktop: the label names the product line), the
  connector hints (`optermix-connector status`, `optermix-connector policy set ...`; a 0.9.0 deb
  keeps the old command as a link), and the Hub export file name `optermix-hub-export.json`
  (import never reads the file name). The private npm package is `optermix-web`. Storage keys
  (`rea.*`) and the cookie are unchanged.
- PWA: manifest `id: "/"`, `name`/`short_name` "OpTermix", separate `any` and `maskable` icons
  under new file names (`icons/optermix-<n>.png`, `icons/optermix-maskable-<n>.png`) so a browser's
  manifest update sees new icons; the old `icons/icon-*.png` are removed. `apple-touch-icon.png` is
  the full-square 180 px icon. `background_color` (the splash only) is the brand ground #0B111A;
  `theme_color` stays the app chrome.
- Icons are derived by `scripts/m09-s6-brand-icons.py` (Pillow, from the PNG masters in
  `design/brand/icons`; `--check` reports stale outputs): 72–512 px from the master, maskable from
  the mark at 88 % on #0B111A (nothing outside the 80 % safe circle), `favicon.ico` from the
  small-size variant (16, 32, 48 px), the in-app `defaults/frame/welcome/rea.png` (64 px; file name
  kept, three frames use it), and the CasaOS `icon`/`thumbnail` data URIs (the master SVG). The
  desktop setup window embeds `assets/icons/optermix.png`. The rest of the CasaOS file (title,
  texts, image) stays with S7.
- Colours: only the logo slot changed (`--logo` #0B111A, new `--logo-mark` #44E5AE, the in-app
  logo glyph is the OpTermix mark). `--accent` (#2dd4bf) and every other token are unchanged: no
  restyle.
- Left for later slices: `ci-web.yml` and the Dockerfile still name the Hub binary and
  `/opt/herdr-rea` (S7, S11); `assets/icons/herdr-ui-icon-clean.svg` is still used by the legacy
  `scripts/package` and `scripts/install-windows.ps1` (S10/S11 decide whether they stay).

### M6. Hub image and CasaOS tile

- Same app id `herdr-rea`, same volumes `/DATA/AppData/herdr-rea/{data,home,workspace}`, same port
  8792, same tunnel, same `container_name`. `image: optermix-hub:0.9.0-uid1000`; `title`,
  `tagline`, `description`, `developer`, `icon`, `thumbnail` become OpTermix. `REA_HUB_NAME`
  becomes `OpTermix Hub` **only if the person wants it**: paired desktops show this name, and a
  change is harmless (it is a display name; `hub_id` is unchanged).
- No database schema change, so there is no migration step. The S18-style drill still runs on a
  copied fixture (gate 13): owner sign-in survives (same cookie), `hub_id` and `hub.key` are
  unchanged, and a 0.8.0 connector and a 0.9.0 connector both authenticate.
- The `herdr-rea-gateway:0.8.0-uid1000` image is kept as the rollback (`-prev` tag as in M08).
- The live upgrade is a separate step that the person authorizes, as in M08.

As built in S7 (deviations from the steps above):
- Hub program: the `gateway` crate is the package and binary `optermix-hub` (`--version` prints
  `optermix-hub <v>`). The image installs it as `/opt/optermix/optermix-hub` (entrypoint and
  `HEALTHCHECK`), with the web app in `/opt/optermix/web` and the core in `/opt/optermix/core`
  (`REA_GW_WEB`, `REA_GW_HC`, `PATH`). For one release the image keeps the 0.8.0 paths as links:
  `/opt/herdr-rea/herdr-rea-gateway` and `/opt/herdr-rea/core/{hc,herdr-core}`. CI workflows and
  test harnesses that ran `gateway/target/*/herdr-rea-gateway` now run `optermix-hub`.
- CasaOS file: same `name`/`store_app_id` `herdr-rea`, `container_name`, binds, port, network and
  environment; `image: optermix-hub:0.9.0-uid1000`, `REA_HUB_NAME: OpTermix Hub` (owner decision),
  title, developer and description OpTermix (icon and thumbnail from S6).
- Self-host: `image: ${REA_IMAGE:-optermix-hub}:${REA_VERSION:-0.9.0}-uid${REA_UID}`. The 0.8.0
  rollback sets `REA_IMAGE=herdr-rea-gateway REA_VERSION=0.8.0` and runs `install.sh --no-build`
  (no restore: the schema is unchanged). `install.sh` builds only `optermix-hub` images.
  `REA_PROJECT=herdr-rea` stays the default (volume names). `backup.sh` runs whichever Hub program
  the running image has (`/opt/optermix/optermix-hub`, else the 0.8.0 path), so it also backs up a
  0.8.0 rollback container.
- Self-host build (S7 review): `compose.yaml` has no `build:` section and sets `pull_policy: never`;
  the build lives in `compose.build.yaml`, which only `install.sh` adds (after its version,
  repository and backup steps). A plain `docker compose up -d` with a kept 0.8.0 `.env`
  (`REA_VERSION=0.8.0`, no `REA_IMAGE`) now fails with "No such image" instead of building this
  tree under `optermix-hub:0.8.0-uid…`. `install.sh` refusing an old `REA_VERSION` on this tree
  names both ways out: `REA_VERSION=0.9.0` + `./install.sh` (upgrade), or
  `REA_IMAGE=herdr-rea-gateway` + `./install.sh --no-build` (stay on 0.8.0). S10 carries this into
  the 0.8.0 -> 0.9.0 section of MIGRATION-GUIDE: never use plain `docker compose up` to upgrade.
- Versions: `gateway/Cargo.toml` (and the other manifests) still say 0.8.0; the 0.9.0 release
  commit bumps them. Until then the image reports 0.8.0 and `install.sh` (which builds only the
  tree's version) refuses `REA_VERSION=0.9.0`. The drill image is `optermix-hub:0.9.0-dev-uid1000`.
- Version lag outside the Hub (integration review): every manifest on the branch says 0.8.0 (root,
  connector, gateway, protocol, `optermix-migrate`, `web/package.json`), so a build from this
  branch reports 0.8.0 everywhere until the release commit. Two visible effects: the web's
  `connectorCommand()` (`web/src/app/core/terms.ts`) treats a machine reporting 0.8.x as an old
  install and shows `herdr-rea-connector` on the Machines and Files pages, a command that does
  not exist on MSI, ZIP or tar.gz installs of this branch; and `migrated-from.json` records
  version 0.8.0 for the move. Neither affects a released 0.9.0. **Gates 5, 6 and 11 (and any S8
  run) must use a build whose manifests say 0.9.0 (the release commit, or a local `0.9.0-dev`
  bump made only for the test build)**; otherwise a 0.9.0 connector cannot be told from a 0.8.0
  one by version.
- Drill: `scripts/m09-upgrade-drill.sh` (`build`, `run`, `clean`, `scripts-test`), evidence in
  `docs/evidence/m09/s7/`. It checks owner session, sign-in, `hub_id`, Hub key fingerprint and
  `hub.key` bytes, health, rollback (0.8.0 image with the 0.8.0 file, and in place) and
  `restore.sh` across versions. The rollback image is `herdr-rea-gateway:0.8.0-uid1000` itself (no
  `-prev` tag is made). The "paired sandbox desktop reconnects" part of gate 13 is left to S8
  (gate 11's mixed-version runs), since the tile keeps `REA_HUB_CONNECTORS=0`.

### M7. Environment variables

Unchanged: `REA_*`, `HERDR_*` and `HC_SESSION`. `docs/SELF-HOST-DEPLOYMENT.md` gets a sentence
saying that "REA" is the internal name kept for compatibility. If the person prefers aliases (see
decision 6), the rule would be: read `OPTERMIX_X` first, then `REA_X`; when both are set and differ,
refuse to start with a clear message, and log which one was used.

### M8. GitHub repository rename

The person renames the repository (or transfers it to a new `optermix` org) after the 0.9.0
release commit is on `main` and before the 0.9.0 release is published:

- GitHub redirects the web, `git` and REST API (`/repos/…` answers 301 and `fetch` follows it).
  Installed 0.8.0 apps keep finding releases. Their URL prefix check then rejects the new release
  URL and falls back to the old releases link, which also redirects. Acceptable; checked in gate 15.
- **Never create a new repository named `Herdr-REA`** under the old owner: that breaks every
  redirect.
- 0.9.0 sets `REA_REPO` (Settings), `src/feedback.rs`, WiX `ARPHELPLINK`, deb `Homepage`, README
  badges and docs to the new path. Local clones run `git remote set-url origin …`.
- GitHub Actions secrets, environments and branch protection move with the repository. Check
  them afterwards.

## Slices

Owners: **L** = lead agent (integration, review, docs), **D** = developer agent, **T** = test
agent, **P** = the person. Same working rules as M08: worktree per slice, the lead merges, one heavy
job at a time.

| Slice | Owner | Content | Depends on | Status |
|---|---|---|---|---|
| S0 Decisions and branch | L, P | the person confirms the decisions below; branch `feature/m09-optermix` from `main` (v0.8.0); 0.8.0 reference artifacts (deb, tar.gz, MSI, connector and Hub binaries) obtained from the v0.8.0 release or rebuilt from the tag, with sha256 recorded; sandbox guard accepts `rea-m09-*` and refuses `herdr-rea`, `herdr-rea-web`, `default` and the real homes | — | planned |
| S1 Identity module and old-name check | D | `src/rea.rs` constants (PRODUCT, HOME_FOLDER, LEGACY_HOME_FOLDER, APP_ID, CONNECTOR, CORE_SESSION kept); a matching `connector/src/paths.rs` and `gateway` default name; `scripts/name-check.mjs`: fails CI on `Herdr REA`/`herdr-rea` in user-visible files outside an allow-list (evidence, CHANGELOG history, compat ids, markers) | S0 | committed (local) |
| S2 `optermix-migrate` crate: home move (M1) and pinned tag (M2) | D | crate, unit tests (fresh, legacy-only, both exist, cross-device copy, held lock, open old window, failure rollback, Windows sharing violation); wired into desktop `main` and connector `cli` | S1 | committed (local) |
| S3 Autostart replacement (M3) | D | systemd, XDG and Run rewrite; marker check; non-default homes left alone; tests on Linux and on windows-latest | S2 | committed (local, in the S4 commit) |
| S4 Binary and package rename (M4, M5) | D | Cargo package and bin names; `package-linux.py` (paths, control fields, compat links, `.desktop` and icon under the new app id); `OpTermix.wxs` (same UpgradeCode, CloseApplication, stop action); `build-msi.ps1`; asset names; release page | S1 | committed (local) |
| S5 Desktop user-visible text | D | `src/` strings, `--help` and `--version`, `defaults/frame/*` (incl. `ecosystem.js` "isn't installed beside Herdr REA" and "Install a Herdr REA package", S4 review), `defaults/AGENTS.md` and bundled mods' text, keyring label, unit description; app id switch | S1 | committed (local) |
| S6 Web user-visible text and PWA | D | titles, pages, manifest (`id`), icons, favicon; the `herdr-rea-connector` command hints in `core/files.ts` and `pages/machines.ts` (S4 review); storage keys and cookie unchanged; Playwright checks | S1, S9 (logo) | committed (local, with S9) |
| S7 Hub image and CasaOS (M6) | D | Dockerfile paths `/opt/optermix`, `optermix-hub`, compose files, `install.sh`/`backup.sh`/`restore.sh`, CasaOS file (same id), `m09-upgrade-drill.sh` on a copied fixture | S4 | committed (local, in the integration commit); drill `run` re-run on the committed tree `96c5fa8` in the full regression: 33 PASS, 0 FAIL (`regression/drill-casaos.json`); `scripts-test` 38/0 |
| S8 Upgrade test harness (gates 5–14) | T | `scripts/m09/upgrade.sh` (Linux sandbox: install 0.8.0, pair with a sandbox Hub under gnome-keyring, enable autostart, write settings, layout, mod and lost-programs fixtures, upgrade, compare); `scripts/m09/upgrade.ps1` (windows-latest: 0.8.0 MSI → pair → autostart → 0.9.0 MSI → compare); a CI job `ci-upgrade` on both OSes | S2, S3, S4, S7 | committed (local). Linux run on a 0.9.0-dev test build: 93 PASS, 0 FAIL (`s8/upgrade.json`); one connector bug found and fixed (stale `connector_version` in `status`). `upgrade.ps1` and `ci-upgrade.yml` written, **never run** (no Windows here, no Actions minutes; pwsh not installed, so not even parsed) |
| S9 Brand assets | P, then D | the person supplies the logo (SVG); D derives ICO, PNG sizes, hicolor, PWA, maskable, CasaOS tile and favicon; applies #44E5AE / #0B111A as accent and dark ground where the design tokens allow, without restyling the UI | P | committed (local, in the S6 commit) |
| S10 Docs, README, NOTICE, design | L | rename in current docs; `MIGRATION-GUIDE.md` 0.8 → 0.9 section (desktop, Windows, Hub, rollback); `LINUX-PRODUCT-IDENTITY.md`; `NOTICE.md`; `MASTER-ROADMAP.md`; docs check | S1–S7 | committed (local, in the integration commit) |
| S11 CI workflows | D | step and artifact names, identity checks, `ci-upgrade`, `name-check` | S1, S8 | written (workflow renames in the integration commit; S8 added `ci-upgrade.yml` and a `name-check` job in `ci-web.yml`; YAML parses, actionlint not available locally); nothing can run while GitHub Actions has no minutes |
| S12 Ids for M10+ | L | record the reserved ids (below) in `docs/android/` and the roadmap; no code | S0 | committed (local, in the integration commit) |
| S13 Release, repository rename, live Hub upgrade | L, P | release commit and tag v0.9.0; the person renames the repository (M8) and publishes; live CasaOS upgrade after the drill, with the person's approval; M09 TEST-REPORT, RELEASE and HANDOFF | all | planned |

As built in S8 (the upgrade harness; deviations from the row above):
- `scripts/m09/upgrade.sh build` makes the 0.9.0 test build the M6 note asks for: the five
  manifests and three lock files of our crates are set to `0.9.0-dev` in the working tree, the
  connector, Hub and desktop are built (`--locked`, release, `-j 2`), `package-linux.py` makes the
  deb and tar.gz, and exactly those files are checked out again. `run` uses the published v0.8.0
  deb and tar.gz (checked against the release's `SHA256SUMS.txt`) and the 0.8.0 Hub program and
  web app copied out of `herdr-rea-gateway:0.8.0-uid1000` (`docker create` + `docker cp`, never <!-- name-check: keep (0.8.0 image) -->
  started). Without root the deb install is replayed: `dpkg-deb -x` into the device's own root and
  the 0.8.0 file list removed before the new one is unpacked; programs of that root run in bwrap
  with it shown as `/opt` (refused without the sandbox marker), so units, links and the compat
  paths are the real `/opt/...` ones. The dpkg database side stays with `m09-s4-deb-upgrade.sh`;
  the real `apt install` leg is in `ci-upgrade.yml` (runner only).
- Sandbox: per device a throwaway HOME, XDG folders and runtime folder, `HC_SESSION=rea-m09-s8-<dev>`
  (the sandbox stands in for the kept `herdr-rea` session), `HISTFILE=`, no `HERDR_APP_HOME` (the
  default home is what moves), a stub `systemctl` that records its arguments, and one private
  `dbus-run-session` with a throwaway gnome-keyring as the Secret Service. Devices: u (deb; gate 5,
  then rollback), w (deb, opened with the real 0.9.0 window on a private Xvfb), t (tar.gz with XDG
  autostart, `/run/systemd` hidden by bwrap), g (reboot gap), n and e (fresh 0.9.0 / 0.8.0
  connectors against the other Hub version). The Hubs are plain loopback processes on one data
  folder (0.8.0 program, then this tree's `optermix-hub`), so "a paired desktop reconnects
  without re-pairing" (gate 13) is checked across a Hub program upgrade; the image itself stays
  with the S7 drill.
- Gate 10 is simulated without the person's systemd manager: after every process of the device is
  ended, the harness checks the 0.8.0 unit's `default.target.wants` link and
  `ConditionFileIsExecutable`, then runs its `ExecStart` (systemd quoting) as a detached process.
  The connector is then not inside the unit's cgroup, so the "no `daemon-reload` from the 0.8.0
  unit's own service" branch of M3 is not exercised (it calls the stub).
- Bug found and fixed: a daemon started from the `status.json` an older daemon left (a 0.8.0 one
  the move stopped) kept that file's `connector_version` and `protocol`, so `optermix-connector
  status` (and the Settings page that reads it) showed `0.8.0` for the running 0.9.0 daemon.
  `StatusWriter::new` now sets both to its own (`connector/src/status.rs`, test
  `m09_a_daemon_reports_its_own_version_over_an_older_status_file`). After a rollback, the 0.8.0
  daemon keeps showing the 0.9.0 version this way until it rewrites the file; 0.8.0 cannot be
  changed. The harness therefore takes each connector's version from the Hub's link view
  (`/api/v2/sync/status`), not from `status`.
- Gate 14: a Chrome tab (Playwright, channel chrome, headless, throwaway profile) stays open across
  the Hub upgrade. The web app is served by its Angular service worker, so the first reload after
  the upgrade still shows the cached 0.8.0 app; the new title and manifest arrive on a later reload
  (counted in the evidence). An installed PWA is not covered (headless Chrome cannot install one).
- Windows: `scripts/m09/upgrade.ps1` (bump and run) and the `windows` job of `ci-upgrade.yml` are
  written but have never run: this host has no Windows and no `pwsh`, and Actions has no minutes.

As built in S10 (docs; deviations from the row above):
- `NOTICE-REA.md` is now `NOTICE.md` (the Apache-2.0 attribution kept word for word); the MSI,
  deb/tar.gz, Hub image, `upstream-sync.ps1`, `m09-upgrade-drill.sh` and the About text in
  Settings name the new file. `scripts/m08-migrate-drill.sh` still archives `NOTICE-REA.md`: it
  builds 0.8.0 images from a 0.8.0 commit only.
- `MIGRATION-GUIDE.md` starts with the 0.8.0 → 0.9.0 section (what changes and stays, the folder
  move, Linux deb and tar.gz, Windows MSI, self-host and CasaOS runbooks, rollback for each); the
  0.7.0 → 0.8.0 guide follows unchanged, one heading level down. `RELEASE.md` has current 0.9.0
  sections above a "History" section; `LINUX-PRODUCT-IDENTITY.md` describes 0.9.0 and keeps the
  M06 measurements; `README.md`, `MASTER-ROADMAP.md` (M09 status), `design/README.md` and the
  current docs use the new names, keeping the owner's kept ids.
- Records stay as written: the dated reports and audits (M01 reference audit and test report,
  M02 UI/UX parity and planning analysis, M08 Phase A audits, M03 Android reports) and the 0.8.0
  design records in `design/` (their FigCraft and PDF files are rendered from them) are path
  entries in `scripts/name-check.allow.json`; the old sections of `MIGRATION-GUIDE.md`,
  `RELEASE.md` and `LINUX-PRODUCT-IDENTITY.md` are history entries.
- To reach a clean `name-check`, S10 also renamed the last user-visible strings outside docs: the
  `rea-protocol` `GIT_WRITE_OFF` hint (`optermix-connector policy set …`), the protocol crate
  description, the `ci-windows.yml` identity step name and `scripts/ui-input.ps1`'s error text.

Order: S0 → S1 → (S2 → S3) in parallel with (S4, S5, S6 without icons) → S7 → S8 → S11 → S10 →
S13. S9 can land at any point before S13. Placeholder icons are allowed until then, but gate 3
fails without the real logo.

## Acceptance gates

| # | Gate | Evidence required | Slices |
|---|---|---|---|
| 1 | Decisions confirmed | the person's answers recorded in this plan | S0, P |
| 2 | No old name in user-visible text | `name-check` green with a reviewed allow-list; screenshots of the desktop (welcome, About, Settings, title bar), the web (sign-in, Home, Pair) and the CasaOS tile | S1, S5, S6 |
| 3 | Brand assets applied | real logo in every icon slot; the CasaOS tile, PWA install and Windows Start menu show it | S9 |
| 4 | Packages named and built | DEB, TAR.GZ, MSI, ZIP, image, SHA256SUMS, manifests from the release commit; `dpkg -c` and `msiinfo` show the new names, the same UpgradeCode, compat links and no maintainer scripts | S4, S7 |
| 5 | **Linux desktop 0.8.0 → 0.9.0 upgrade keeps everything** (CI `ci-upgrade` Linux and the local sandbox) | after `apt install ./optermix_0.9.0_amd64.deb` over a paired 0.8.0 install: `~/.config/optermix` exists, the legacy folder is gone, `migrated-from.json` written; `settings.json`, `keys.json`, layouts, mods, `rea-programs.json` byte-identical; `device.json` same `device_id` and `hub_id`; the Secret Service items unchanged (same attributes, count and modified time), and **the 0.9.0 connector authenticates to the Hub as the same device** (Hub device list unchanged, no re-pair); autostart rewritten to `optermix-connector.service` with the same session; a terminal started before the upgrade is still running in the `herdr-rea` session | S8 |
| 6 | **Windows desktop 0.8.0 → 0.9.0 upgrade keeps everything** (windows-latest) | 0.8.0 MSI installed and paired with Credential Manager, Run value set; 0.9.0 MSI installed over it: one ARP entry "OpTermix", the old folder and key removed, no reboot request; home moved; Credential Manager targets unchanged; the connector authenticates as the same device; the Run value is `OpTermixConnector` with the new path and `HerdrREAConnector` is gone | S8 |
| 7 | Sandboxes stay isolated | two explicit `--home` sandboxes migrate nothing, have no pinned tag and never share an item; the M08 sandbox guard tests still pass | S2, S8 |
| 8 | Migration failure paths are safe | tests: held 0.8.0 lock, an open 0.8.0 window, cross-device copy, a forced copy failure, both homes present, a read-only parent. Each ends with a working app on one home, nothing deleted, and a clear message | S2 |
| 9 | Rollback works | 0.9.0 → 0.8.0 by the documented steps (Linux deb and Windows MSI): the 0.8.0 connector authenticates with the same keys | S8, S10 |
| 10 | Reboot gap covered | Linux: after the package upgrade and before the app is opened, the old unit starts the 0.9.0 connector through the compat link, which migrates and rewrites (simulated with `systemctl --user start` in the sandbox; the real reboot is the person's) | S3, S8 |
| 11 | Mixed versions interoperate | a 0.8.0 connector with a 0.9.0 Hub, and a 0.9.0 connector with a 0.8.0 Hub: pairing, sync, terminal attach and Needs You pass (the M08 e2e subset) | S8 |
| 12 | MSI closes running processes | the runner upgrades while `herdr-rea.exe` and the connector daemon run: both stop, the upgrade completes, the daemon restarts as `optermix-connector`. Also (S4 review) with a 0.8.0 core (`HC_SESSION=herdr-rea`) holding a live terminal: no Restart Manager dialog and no reboot request (exit code 0 or 3010 recorded, no prompt with `/qb`), the core and its terminal survive, and 0.9.0 reaches that terminal | S4, S8 |
| 13 | Hub upgrade drill | the M08 drill adapted: copied fixture of the live tile's layout, `herdr-rea-gateway:0.8.0` → `optermix-hub:0.9.0` under the same app id: owner session cookie still valid, `hub_id`/`hub.key` unchanged, a paired sandbox desktop reconnects without re-pairing, rollback to the `-prev` image | S7 |
| 14 | Browser state survives | an installed PWA and a signed-in tab across the Hub upgrade: still signed in, `rea.tabs.v1`/`rea.view.v1` kept, the PWA name updates without a reinstall (Chromium; best effort for others) | S6, S8 |
| 15 | Repository rename redirects | after the rename: `git fetch` on the old URL, `api.github.com/repos/iampmpksamy/Herdr-REA/releases` (301 to the new repo), and the 0.8.0 Settings "Check GitHub" button all work | S13, P |
| 16 | CI green | `ci-connector`, `ci-web`, `ci-windows`, `ci-linux`, `security-check` and the new `ci-upgrade` on the M09 branch; blocking audits unchanged | S11 |
| 17 | Docs complete | `MIGRATION-GUIDE.md` 0.8 → 0.9, README, NOTICE, roadmap and identity docs; docs check run | S10 |
| 18 | Released and live | v0.9.0 tagged and published by the person; the live CasaOS tile upgraded with approval; the person's own desktop(s) upgraded by the person | S13, P |

### Gate status (integration review, 2026-12-05)

PASS only with evidence in `docs/evidence/m09/`. "Open" means no end-to-end evidence yet.

Full regression of the committed tree `96c5fa8` (2026-12-05 00:57-01:27, newly executed,
[`regression.json`](evidence/m09/regression.json)): protocol 145/0 and 161/0 (all features),
`optermix-migrate` 36/0, connector 231/0 and 237/0 (test-adapters), gateway 209/0, clippy
`-D warnings` clean on all four; desktop `--release` 623 passed with only the 5 known headless
failures; web unit 132/0, type check and production build; gateway e2e 53/0; Playwright Chrome
17/0, Firefox 16/0, WebKit 16/0 (one worker; connector specs skip as in `ci-web`); node script
tests 22/0; `name-check` green; `scripts-test` 38/0; S7 drill 33/0; syntax checks clean. No fix
was needed. This re-confirms gates 8 and 17 and the Hub part of 13 on the committed tree; it does
not close any open gate.

S8 (2026-12-05, newly executed, [`s8/results.json`](evidence/m09/s8/results.json)) updated rows 5,
6 and 9-14: the Linux upgrade run on a 0.9.0-dev build of `afefe93` plus the S8 change, 93 PASS,
0 FAIL. "PASS (Linux ...)" below means the Linux sandbox leg only; the Windows legs have never run.

| # | Status | Evidence / what is missing |
|---|---|---|
| 1 | **PASS** | [Owner decisions (2026-11-29)](#owner-decisions-2026-11-29) |
| 2 | open (partial) | `name-check` green (0 text findings; `integration/results.json`, again in `regression.json` on `96c5fa8`), desktop screenshots (`s5/`), web screenshots and Playwright brand spec (`s6/`); the CasaOS tile screenshot needs the live upgrade (S13) |
| 3 | open (partial) | the logo is in every icon slot of the tree (S6/S9); the PWA install, CasaOS tile and Windows Start menu were not seen |
| 4 | open | no release commit yet; deb layout checked in `s4/deb-upgrade.json`; MSI/ZIP need the Windows runner |
| 5 | **PASS (Linux sandbox)**; CI apt leg open | `s8/upgrade.json` (2026-12-05, newly executed, 0.9.0-dev build): published 0.8.0 deb paired with the Secret Service, autostart on, a live terminal and a blocked agent; package replay under the running 0.8.0 daemon; first 0.9.0 start: the 0.8.0 daemon stopped through its inbox, `~/.config/optermix` with `migrated-from.json` and the pinned tag, settings/keys/layout/mod/`rea-programs.json`/`device.json`/`policy.json` byte-identical, Secret Service items unchanged (attributes, count, label, created/modified, secret), the Hub's link shows the same machine with connector 0.9.0-dev, device list unchanged, `optermix-connector.service` with the same session, the terminal the same process. The same with the real 0.9.0 window (Xvfb) and with the tar.gz and XDG autostart. The real `apt install` leg is in `ci-upgrade.yml` (never run) |
| 6 | open (needs Windows runner) | `scripts/m09/upgrade.ps1` and the `windows` job of `ci-upgrade.yml` written (S8), never run: no Actions minutes, no `pwsh` here. The 0.8.0 MSI is published (`v0.8.0`) |
| 7 | open (partial) | S2 unit tests and `s2/sandbox-home-move.json` (explicit homes migrate nothing); the S8 part is open |
| 8 | **PASS (Linux)** | `optermix-migrate` unit tests 36 passed, 0 failed (`integration/results.json`, re-run on `96c5fa8` in `regression.json`; S2 cases: held lock, open window, cross-device copy, forced copy failure and rollback, both homes, read-only parent). The Windows sharing-violation case runs only on Windows CI (open) |
| 9 | **PASS (Linux deb)**; Windows leg open | `s8/upgrade.json`: the MIGRATION-GUIDE steps (autostart disable, stop, package back to 0.8.0, folder back, pin removed) on the upgraded device: the 0.8.0 connector authenticates with the same Secret Service items (Hub link 0.8.0), the terminal is the same process. Windows rollback is in `upgrade.ps1` (never run) |
| 10 | **PASS (simulated)** | `s8/upgrade.json`: after the package upgrade every process of the device ended; the 0.8.0 unit (still enabled, its condition true through the compat link) started as the user manager would: `/opt/herdr-rea/herdr-rea-connector` ran the 0.9.0 connector, which moved the folder, rewrote the unit and authenticated as the same device. Not through a systemd manager (the person's is never used), so the "no `daemon-reload` from inside the old unit" branch is not exercised; the real reboot is the person's <!-- name-check: keep (0.8.0 compat path) --> |
| 11 | **PASS (Linux)** | `s8/upgrade.json`: pairing, sync (the device's terminal listed), attach (rea-terminal.v2 observe: live output, the core's pid and created_ms) and Needs You (the blocked fake agent, kind permission) for: 0.8.0/0.8.0 (baseline), a fresh 0.9.0-dev connector with the 0.8.0 Hub, the upgraded connector with the 0.8.0 and the 0.9.0 Hub, a fresh 0.8.0 connector with the 0.9.0 Hub, and the rolled-back 0.8.0 connector with the 0.9.0 Hub. The Windows attach check is in `upgrade.ps1` |
| 12 | open (needs Windows runner) | `upgrade.ps1` (window and daemon running, `/qb`, exit code, core alive, 0.9.0 reaches its terminal) written, never run |
| 13 | **PASS (Linux)** | S8 (`s8/upgrade.json`): five paired desktops (0.9.0-dev upgraded, window, tar.gz, reboot-gap, fresh) reconnect to the 0.9.0 Hub program on the same data without re-pairing (same `hub_id` and key fingerprint, device list unchanged, the 0.8.0 owner cookie still valid). Hub part (S7 drill): `scripts/m09-upgrade-drill.sh run` on a copied fixture with the CasaOS layout: 33 PASS, 0 FAIL (`integration/drill-casaos.json`; image built from the integration tree, `integration/build.json`; re-run on an image built from the committed tree `96c5fa8`: 33 PASS, 0 FAIL, `regression/drill-casaos.json`, `regression/build.json`): owner cookie kept, sign-in, same `hub_id`, Hub key fingerprint and `hub.key` bytes, health, rollback to the 0.8.0 image (old file and in place), `restore.sh` across versions, live app untouched. The image reports 0.8.0 until the release commit (the S13 precheck re-runs the drill on the 0.9.0 image) |
| 14 | open (partial) | `s8/upgrade.json`: one Chrome tab across the Hub upgrade: still signed in (same cookie, API 200), `rea.view.v1` kept, the tab's client id kept and listed again in `rea.tabs.v1`, title and manifest name OpTermix after the service worker serves the new app (a later reload), manifest identity unchanged (`/`). Not covered: an installed PWA (headless) |
| 15 | open | after the repository rename (the person) |
| 16 | open | GitHub Actions has no minutes; nothing dispatched |
| 17 | **PASS** | `s10/results.json`: MIGRATION-GUIDE 0.8 -> 0.9, README, NOTICE.md, roadmap, identity docs; link check 51 files / 0 broken; `name-check` green |
| 18 | open | release, live Hub upgrade and the person's desktops (S13, P) |

**0.9.0 is not release-ready** until gates 2-4, 6, 7, 12, 14-16 and 18 and the Windows legs of 9 have
evidence (and gate 5 its CI `apt install` leg); the upgrade-safety claim rests on the S8 sandbox run for Linux, and on unit tests and code
review only for Windows.

## Testing rules (homelab)

The same limits as M08 ([MILESTONE-08-PLAN.md](MILESTONE-08-PLAN.md#resource-limits-homelab)):

- One heavy job at a time through `scripts/heavy.sh`. `CARGO_BUILD_JOBS=2`. The desktop GPUI build
  runs alone. No VMs, sudo or reboots.
- Upgrade tests run only in `scripts/m08-sandbox.sh`-style sandboxes: a private `HOME`,
  `XDG_CONFIG_HOME`, `XDG_STATE_HOME` and `XDG_RUNTIME_DIR`, `dbus-run-session` with a throwaway
  gnome-keyring, `HC_SESSION=rea-m09-<run>-<dev>`, a loopback sandbox Hub. Installing a deb with
  `apt` needs root, so the real `apt install` leg of gate 5 runs on the GitHub runner (which has
  sudo).
  Locally, without root, the sandbox upgrade replays the package layout with `dpkg-deb -x`.
- **Never** the person's `~/.config/herdr-rea`, their keyring, the `herdr-rea` or `herdr-rea-web`
  sessions, the production container `herdr-rea-gateway`, its data, or `cloudflared`. The migration
  code's tests set `HOME` and `XDG_CONFIG_HOME` explicitly and refuse to run when they point at the
  real ones.
- Every started core and Hub is stopped afterwards; leftovers are checked as in M08.

## Ids M09 fixes for M10+

Fixed now so that no second rename is needed (nothing is built):

| Id | Proposed value | Why now |
|---|---|---|
| Android applicationId (phone) | `com.optermix.app` | permanent after the first Play upload |
| Wear OS applicationId | `com.optermix.app` (the same id as the phone app, for the Data Layer and Play pairing) | same |
| Reverse-DNS namespace | `com.optermix` (needs `optermix.com` owned) | used by package ids, the Linux app id and the App Links domain |
| App Links / deep links | `https://optermix.app/...` (or `.com`) with `/.well-known/assetlinks.json`; custom scheme `optermix://` | needs the domain |
| Linux app id | `com.optermix.OpTermix` | Flathub |
| Hub device kind for phones and watches | stays inside the existing `/api/v2` and `rea-*` wire names | wire names are kept |
| Play developer name, Microsoft Partner Center name | "OpTermix" | reserved at M14–15; noted only |

As built in S12: the ids are recorded in [android/RESERVED-IDS.md](android/RESERVED-IDS.md),
linked from `android/FUTURE-ANDROID-ARCHITECTURE.md` and the M10/M11 rows of `MASTER-ROADMAP.md`.
The Linux app id there is `optermix`, following owner decision 2026-11-29, not the
`com.optermix.OpTermix` proposed in the table above.

## What needs the person

| Item | Gates | Why the person |
|---|---|---|
| Confirm the decisions below | 1 | owner decisions |
| Logo and icon set (SVG master; optional mono and maskable variants), or approve a generated wordmark | 3 | brand |
| Buy domains (at least `optermix.com` for the `com.optermix` namespace; also `.app`, `.dev`, `.io`, `.in`, all unregistered on 2026-11-28) | M10 prerequisites | money and accounts |
| Create the GitHub org `optermix` (free on 2026-11-28), or choose to keep `iampmpksamy` | 15 | account |
| Manual trademark searches for OPTERMIX in classes 9 and 42: EUIPO eSearch, WIPO Global Brand Database, India TM public search (captcha); consider a lawyer before store releases | — | browser and captcha; legal |
| Accept the Termix confusion risk in writing (the name check recommended against the name) | — | owner decision |
| Rename or transfer the repository after the release commit | 15 | repository admin |
| Publish v0.9.0; authorize the live CasaOS upgrade; upgrade their own desktops | 18 | approvals |
| A real reboot or logout on a desktop after the upgrade (gate 10's real leg), and optionally a logged-in Windows PC | 10, 6 | hardware and session |

## Decisions to confirm

1. **App home moves** to `~/.config/optermix`, with a pinned home tag and a legacy in-place
   fallback, **instead of** keeping `~/.config/herdr-rea` for existing installs forever.
2. **Keyring item names stay** (`herdr-rea-connector` attributes and targets). No secrets are
   copied; only the label of new items changes.
3. **MSI keeps the UpgradeCode** (in-place upgrade, one ARP entry, new install folder).
4. **CasaOS keeps app id `herdr-rea`**, the container name and the data paths; only the
   title, icon, text and image name change.
5. **Core sessions stay** `herdr-rea` / `herdr-rea-web` (terminals survive the upgrade).
6. **Env vars stay `REA_*` / `HERDR_*`**, with no `OPTERMIX_*` aliases in 0.9.0.
7. **Linux app id becomes `com.optermix.OpTermix`** (reverse-DNS) rather than `optermix`.
8. **Repository target**: a new org `optermix/optermix`, or `iampmpksamy/OpTermix`.
9. **Wire protocols, signed-string contexts, cookies, storage keys, labels, `rea-protocol` and the
   `"herdr"` mod API stay** as they are.
10. **Hub display name**: change `REA_HUB_NAME` on the live tile to "OpTermix Hub", or keep it.

## Risks

- **Name and trademark (high):** "OpTermix" contains "Termix", an active product in the same
  market, plus a second Termix iOS app and the TermiX AI crypto-agent platform
  ([M09-NAME-CHECK.md](M09-NAME-CHECK.md)). EU, WIPO and India searches are still open. A later
  forced rename would hit store ids, which are permanent. Mitigation: finish the manual searches
  before S13 and before any store upload; keep internal ids brand-neutral (`rea-*`), as this plan
  does.
- **Lost pairing through the home tag:** the main technical risk. Mitigated by M2 (pinned tag)
  and gates 5, 6, 7 and 9.
- **Migration against a running 0.8.0 process:** an old window or daemon holds the home.
  Mitigated by the lock, the stop request and the in-place fallback (gate 8).
- **Windows file locks and Restart Manager prompts** during the MSI upgrade (gate 12).
  Only runner evidence exists until the person tests on real Windows.
- **Reboot before first start:** covered by compat links on Linux. A one-time gap on Windows
  (documented).
- **Dock and taskbar pins** drop once (new `.desktop` id and new shortcut). Release notes say so.
- **Upstream sync:** renames inside upstream files make the scripted sync harder. Kept
  small by renaming only constants and strings, and keeping crate and module names.
- **Repository redirects** break if anyone reuses the old name; GitHub Actions and integrations
  must be re-checked.
- **Scope creep** into a visual redesign with the new colours: S9 applies the logo and accent
  only.
- **0.8.0 reference artifacts:** published on 2026-11-28: GitHub release `v0.8.0` (Linux deb/tar.gz, manifest, SHA256SUMS; Windows MSI/ZIP to follow when GitHub Actions minutes are available) and the private image `ghcr.io/iampmpksamy/herdr-rea-gateway:0.8.0`. The upgrade gates use these (the Windows leg needs the 0.8.0 MSI from release-windows first). (Corrected by the lead: the survey session could not see the releases.)

## Effort estimate

Rough, in agent working days, with the homelab one-heavy-job limit (builds are the bottleneck):

| Slices | Estimate |
|---|---|
| S0, S1 | 1 |
| S2, S3 (migration crate, autostart, failure tests on two OSes) | 3–4 |
| S4 (packages, WiX changes, compat links) | 2 |
| S5, S6 (text, PWA) | 1.5 |
| S7 (image, CasaOS, drill) | 1 |
| S8, S11 (upgrade harness and CI on Linux and Windows) | 3–4 |
| S9 (icons, after the logo arrives) | 0.5–1 |
| S10, S12 (docs) | 1.5 |
| S13 (release, reports, live upgrade) | 1, plus the person's time |
| **Total** | **about 15–18 agent days** (about 3 calendar weeks at the M08 pace), plus waits on the person (logo, domains, searches, repository rename, approvals) |

## Owner decisions (2026-11-29)

- **Name:** OpTermix. It stays after the name check (`docs/M09-NAME-CHECK.md`); the owner accepts the Termix name-confusion risk. The manual EUIPO, WIPO and India trademark searches are still open.
- **Compatibility:** accepted as proposed.
  - The config folder moves to `~/.config/optermix`, using the pinned home tag and a fallback to the old folder.
  - These stay the same: the keyring item names, the MSI UpgradeCode, the CasaOS app id `herdr-rea` with its container and data folders, the core session names, the `REA_*` / `HERDR_*` env vars, and the protocol, signature, cookie, storage and label names, `rea-protocol` and the `"herdr"` mod module.
- **Linux app id:** `optermix`. The owner chose this over `com.optermix.OpTermix`; Flathub would need its own id later.
- **Repository:** `iampmpksamy/OpTermix`, renamed after the 0.9.0 release commit.
- **Live Hub display name:** "OpTermix Hub", set with `REA_HUB_NAME` at the 0.9.0 upgrade. `hub_id` and the Hub key stay the same.
