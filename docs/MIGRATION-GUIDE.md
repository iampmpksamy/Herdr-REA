# Upgrading OpTermix (and rolling back)

One section per upgrade, newest first. Read the whole section, including its rollback, before
you start.

- [0.11.x to 0.12.0: Android 10 and 32-bit phones, pages that scroll](#011x-to-0120-android-10-and-32-bit-phones-pages-that-scroll): no
  change of the database; the way back is the 0.11.0 image.
- [0.10.x to 0.11.0: the pairing QR code, Get the apps](#010x-to-0110-the-pairing-qr-code-get-the-apps): no
  change of the database; the way back is the 0.10.0 image.
- [0.9.x to 0.10.0: phones and tablets](#09x-to-0100-phones-and-tablets): the Hub's database
  moves to schema 3; the Android app; rollback.
- [0.8.0 to 0.9.0: the rename to OpTermix](#080-to-090-the-rename-to-optermix): desktop (Linux,
  Windows), Hub (self-hosted Compose, CasaOS tile), rollback.
- [0.7.0 to 0.8.0: the gateway becomes the Hub](#070-to-080-the-gateway-becomes-the-hub): the
  database migration of M08 (written when the product was still called by its 0.8.0 name).

## 0.11.x to 0.12.0: Android 10 and 32-bit phones, pages that scroll

0.12.0 makes the Android app install on Android 10 or later and on 32-bit ARM phones, and fixes
the web app: a page taller than the window scrolls inside it (until 0.11.0 it did not, and
"Approve device" on Pair a device could lie out of reach). Nothing of an installation's data
changes.

- **Hub**: only the web app it serves changes; the Hub's own code and its database (schema 3)
  are as in 0.11.0. **Going back is starting the 0.11.0 image on the same data**: nothing is
  restored. Still take a backup first. After the upgrade, reload the web app in the browser once
  (it is a new set of files).
- **Android app**: install `OpTermix-0.12.0.apk` over 0.11.0 or 0.10.0. The pairing stays (the
  same signing key; the key in the device's hardware is not touched). On Android 10, 11 and 12
  the app is installed for the first time: pair it as any new device. What differs on those
  versions is in [ANDROID-APP.md](ANDROID-APP.md) (screenshots of the app are blocked; no
  notification permission is asked for).
- **Desktop apps** (Windows MSI, Linux packages): install over 0.11.x, 0.10.x or 0.9.x as usual;
  settings, pairing, device keys and running terminals stay. Only a text changes ("Android 10
  or later" under Get the apps).

Drilled on throwaway data with the real 0.11.0 image and the 0.12.0 image (identity, key,
sessions, sign-in, schema 3 before and after, no migration copy, back to 0.11.0 on the same data,
forward again): `scripts/m10-upgrade-drill.sh` with `REA_DRILL_OLD_IMAGE=optermix-hub:0.11.0-uid1000`
and `REA_DRILL_NEW_IMAGE=optermix-hub:0.12.0-uid1000`; record in
`docs/evidence/m10/release-0120/drill.json`.

Self-hosted Compose, from `deployment/self-host/` of the 0.12.0 release:

```sh
./backup.sh
sed -i 's/^REA_VERSION=.*/REA_VERSION=0.12.0/' .env
./install.sh                                  # builds optermix-hub:0.12.0-uid<REA_UID>, backs up again, starts it
./healthcheck.sh
curl -s http://127.0.0.1:8787/api/v2/hub      # the same id and key fingerprint, version 0.12.0
```

CasaOS tile: the 0.12.0 `deployment/casaos/docker-compose.yml` changes `image:
optermix-hub:0.12.0-uid1000` and nothing else. The steps are those of 0.9.0 below (image, drill
as above, backup, apply, checks), each live step with the person's approval; to go back, apply the
0.11.0 file again (`git show v0.11.0:deployment/casaos/docker-compose.yml`).

## 0.10.x to 0.11.0: the pairing QR code, Get the apps

0.11.0 adds the pairing QR code (the web app shows it, the Android app scans it), "Get the apps"
in every app, Synchronization in the Android app and the choice "this computer only or a Hub" in
the desktop welcome. Nothing of an installation's data changes.

- **Desktop apps** (Windows MSI, Linux packages): install over 0.10.x or 0.9.x as usual;
  settings, pairing, device keys and running terminals stay.
- **Android app**: install `OpTermix-0.11.0.apk` over 0.10.0. The pairing stays (the same
  signing key; the key in the device's hardware is not touched). To scan the QR code the Hub
  must be 0.11.0 too.
- **Hub**: the database stays schema 3; the image changes. **Going back is starting the 0.10.0
  image on the same data**: nothing is restored. Still take a backup first.

Drilled on throwaway data with the real 0.10.0 image and the 0.11.0 image (identity, key,
sessions, sign-in, schema 3 before and after, no migration copy, back to 0.10.0 on the same data,
forward again): `scripts/m10-upgrade-drill.sh` with `REA_DRILL_OLD_IMAGE=optermix-hub:0.10.0-uid1000`
and `REA_DRILL_NEW_IMAGE=optermix-hub:0.11.0-uid1000`; record in
`docs/evidence/m10/release-0110/drill.json`.

Self-hosted Compose, from `deployment/self-host/` of the 0.11.0 release:

```sh
./backup.sh
sed -i 's/^REA_VERSION=.*/REA_VERSION=0.11.0/' .env
./install.sh                                  # builds optermix-hub:0.11.0-uid<REA_UID>, backs up again, starts it
./healthcheck.sh
curl -s http://127.0.0.1:8787/api/v2/hub      # the same id and key fingerprint, version 0.11.0
```

CasaOS tile: the 0.11.0 `deployment/casaos/docker-compose.yml` changes `image:
optermix-hub:0.11.0-uid1000` and nothing else. The steps are those of 0.9.0 below (image, drill
as above, backup, apply, checks), each live step with the person's approval; to go back, apply the
0.10.0 file again (`git show v0.10.0:deployment/casaos/docker-compose.yml`).

## 0.9.x to 0.10.0: phones and tablets

0.10.0 adds the OpTermix app for Android and lets the Hub pair phones and tablets
([ANDROID-APP.md](ANDROID-APP.md); design and tests: [MILESTONE-10-PLAN.md](MILESTONE-10-PLAN.md)).
The desktop apps only change their version: upgrade them as usual (the Windows MSI and the Linux
packages keep everything, as from 0.9.0).

### What changes on the Hub

- **The database moves from schema 2 to schema 3 on the first start of 0.10.0** (new tables for
  phones and tablets; nothing existing is rewritten). Before it changes anything, the Hub writes
  a verified copy `backups/gateway-v2-<UTC>.db` (readable by its account only) in its data folder.
- **A 0.9.x image does not open a schema-3 database** ("gateway.db is from a newer gateway").
  Going back means restoring that copy together with `hub.key` (below).
- The Hub's id, key, owner account, sessions and paired desktops stay as they were.
- Phones and tablets are off until the owner turns them on: the Hub needs `REA_HUB_MOBILE=1`
  (the CasaOS file sets it; self-host `.env` has `REA_HUB_MOBILE=0`), and then the owner's switch
  in Settings › Server connection, "Allow phones and tablets" (asks for the password).

Drilled on throwaway data with the real 0.9.0 image and the 0.10.0 image (identity, key, session,
sign-in, schema 3, the pre-upgrade copy, the refusal by 0.9.0, rollback and upgrade again):
`scripts/m10-upgrade-drill.sh`, record in `docs/evidence/m10/s12/drill.json`.

### Hub: self-hosted Compose

From `deployment/self-host/` of the 0.10.0 release (update the same checkout):

```sh
./backup.sh                                   # 1. a 0.9.x backup (gateway.db and hub.key)
sed -i 's/^REA_VERSION=.*/REA_VERSION=0.10.0/' .env
echo 'REA_HUB_MOBILE=1' >> .env               # 2. only if phones and tablets should be able to pair
./install.sh                                  # 3. builds optermix-hub:0.10.0-uid<REA_UID>, backs up again, starts it
./healthcheck.sh
curl -s http://127.0.0.1:8787/api/v2/hub      # 4. the same id and key fingerprint, version 0.10.0
```

### Hub: CasaOS tile

The 0.10.0 `deployment/casaos/docker-compose.yml` changes `image: optermix-hub:0.10.0-uid1000` and
adds `REA_HUB_MOBILE: "1"`; everything else stays. The steps are those of 0.9.0 below with
`0.10.0` for `0.9.0`, and with this drill in step 2:

```sh
HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 3600 scripts/m10-upgrade-drill.sh build   # or build the release image as in step 1
REA_DRILL_NEW_IMAGE=optermix-hub:0.10.0-uid1000 HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 1200 scripts/m10-upgrade-drill.sh run
```

**Every live step needs the person's explicit approval for this upgrade, given at the time.** After
step 5 also check that `data/backups/` in the tile's data folder holds the new
`gateway-v2-<UTC>.db`, and keep `optermix-hub:0.9.0-uid1000` until the next release: with that
copy it is the rollback.

### Rolling back to 0.9.x

Stop the 0.10.0 Hub, then put the pre-upgrade copy in place of the database and start the 0.9.x
image. `restore.sh` does this from a backup folder made by `backup.sh` before the upgrade; to use
the Hub's own copy instead, in the data folder (as the Hub's account):

```sh
mv gateway.db gateway.db.v3-aside
cp -p backups/gateway-v2-<UTC>.db gateway.db     # hub.key stays: the copy was made next to it
```

Anything done on 0.10.0 after the upgrade (phones paired, devices revoked, sessions) is not in the
copy. A phone paired on 0.10.0 must pair again after a later upgrade.

## 0.8.0 to 0.9.0: the rename to OpTermix

0.9.0 is the first release under the name OpTermix. It is a rename, not a new product: an
upgrade keeps your settings, layouts, mods, paired Hub, device keys, autostart choice, running
terminals and the Hub's data. Nothing has to be paired, signed in or set up again. The design and
its tests are in [MILESTONE-09-PLAN.md](MILESTONE-09-PLAN.md) (M1–M8).

### What changes

| | 0.8.0 | 0.9.0 |
|---|---|---|
| Name in windows, menus, the web app and the tile | Herdr REA <!-- name-check: keep (the 0.8.0 name) --> | OpTermix |
| Settings folder (Linux and Windows) | `~/.config/herdr-rea`, `%USERPROFILE%\.config\herdr-rea` (or `$XDG_CONFIG_HOME/herdr-rea`) <!-- name-check: keep (0.8.0 folder) --> | `~/.config/optermix`, `%USERPROFILE%\.config\optermix` (or `$XDG_CONFIG_HOME/optermix`), moved once (below) |
| Linux package | `herdr-rea`, `/opt/herdr-rea`, `/usr/bin/herdr-rea` <!-- name-check: keep (0.8.0 package and paths) --> | `optermix` (`Conflicts`/`Replaces`/`Provides` the old package), `/opt/optermix`, `/usr/bin/optermix`, `optermix.desktop` |
| Linux app id (Wayland app_id, X11 `WM_CLASS`) | `herdr-rea` <!-- name-check: keep (0.8.0 app id) --> | `optermix` |
| Windows installer | `HerdrREA-<v>-x64.msi`, `%LOCALAPPDATA%\Programs\Herdr REA` <!-- name-check: keep (0.8.0 MSI and folder) --> | `OpTermix-<v>-x64.msi`, `%LOCALAPPDATA%\Programs\OpTermix`; the same UpgradeCode, so it replaces the old product |
| Connector program | `herdr-rea-connector` <!-- name-check: keep (0.8.0 connector) --> | `optermix-connector` |
| Autostart entry | `herdr-rea-connector.service`, `herdr-rea-connector.desktop`, Run value `HerdrREAConnector` <!-- name-check: keep (0.8.0 autostart names) --> | `optermix-connector.service`, `optermix-connector.desktop`, Run value `OpTermixConnector`, rewritten once (below) |
| Hub image and program | `herdr-rea-gateway:0.8.0-uid1000`, `/opt/herdr-rea/herdr-rea-gateway` <!-- name-check: keep (0.8.0 image and program) --> | `optermix-hub:0.9.0-uid1000`, `/opt/optermix/optermix-hub` (the old paths stay as links for one release) |
| Hub display name (CasaOS tile) | `Herdr REA Hub` <!-- name-check: keep (0.8.0 Hub name) --> | `OpTermix Hub` (`REA_HUB_NAME`; a display name only) |

### What stays the same

These keep their 0.8.0 names on purpose (owner decisions of 2026-11-29), so that nothing has to be
re-created:

- the core session `HC_SESSION=herdr-rea` (the Hub's is `herdr-rea-web`): terminals started by
  0.8.0 keep running and 0.9.0 shows them;
- the key-store items of a paired desktop (Secret Service `application=herdr-rea-connector`, <!-- name-check: keep (kept keyring names) -->
  Credential Manager `herdr-rea-connector/<hub id>/<tag>/<slot>`). <!-- name-check: keep (kept keyring names) -->
  No secret is read, copied or rewritten by the upgrade;
- the CasaOS app id `herdr-rea`, its container `herdr-rea-gateway`, its data in <!-- name-check: keep (kept CasaOS app id and container) -->
  `/DATA/AppData/herdr-rea/{data,home,workspace}`, port 8792 and the tunnel;
- the Hub's `hub_id`, `hub.key`, database (no schema change, no migration) and the owner's
  sign-in cookie;
- the environment variables `REA_*` and `HERDR_*` ("REA" is the internal name kept for
  compatibility), the protocol, signature, cookie and browser-storage names;
- the self-host Compose project name `REA_PROJECT=herdr-rea` (your volumes are named after it). <!-- name-check: keep (self-host project name) -->

### The settings folder moves once

The first start of 0.9.0 (the app or the connector, whichever comes first) moves the 0.8.0 folder
to the new one, only for the default folder (a `HERDR_APP_HOME` or `--home` folder is used as
given and never moved):

1. If the new folder exists, it is used. If neither exists, it is a fresh install.
2. A running 0.8.0 connector is asked to stop. If an old 0.8.0 window is still open, the move
   waits: 0.9.0 uses the old folder in place this time and says "Close the old Herdr REA window to <!-- name-check: keep (the 0.8.0 name in the notice) -->
   finish the move"; the next start after that window is closed moves it.
3. The device's key-store tag is written to `connector/home_tag.pinned` (this is what keeps the
   keys reachable after the move), then the folder is renamed. On another file system, or when
   Windows refuses the rename, it is copied, checked file by file (size and SHA-256), and the old
   folder is kept beside it as `herdr-rea.migrated-<time>` (delete it yourself once 0.9.0 works). <!-- name-check: keep (the kept 0.8.0 folder) -->
4. `migrated-from.json` in the new folder and a `home_migrated` line in
   `connector/audit.jsonl` record the move. Any error leaves the old folder as it was and 0.9.0
   uses it in place.

A connector that was stopped for the move is started again for the new folder.

### Linux desktop (deb or tar.gz)

1. Optional but cleanest: quit the 0.8.0 window. Terminals keep running.
2. Install the package:

   ```sh
   sha256sum -c SHA256SUMS.txt --ignore-missing
   sudo apt install ./optermix_0.9.0_amd64.deb     # removes the herdr-rea package in the same step # name-check: keep (0.8.0 package)
   ```

   Your files are never touched by the package (it has no maintainer scripts). For one release
   it keeps links at the old program paths (`/usr/bin/herdr-rea`, `/usr/bin/herdr-rea-connector`, <!-- name-check: keep (0.8.0 compat links) -->
   `/opt/herdr-rea/…` and `/opt/herdr-rea/core/{hc,herdr-core}`) that run the new programs, so <!-- name-check: keep (0.8.0 compat links) -->
   an old autostart entry or a still-running 0.8.0 connector keeps working until the next start.
3. Open OpTermix from the menu. The folder moves (above), and the connector replaces the 0.8.0
   autostart entry: `optermix-connector.service` (or `~/.config/autostart/optermix-connector.desktop`)
   with the same session and the new folder; the old unit and its `default.target.wants` link go.
   Only entries the connector wrote itself are replaced; anything else is reported by
   `optermix-connector autostart status` and left alone.

If you restart before opening the app once, the old unit still starts (through the link), runs
the 0.9.0 connector, and that connector moves the folder and rewrites the unit.

The **tar.gz** is portable: extract `OpTermix-0.9.0-linux-x86_64.tar.gz` into a new folder and run
`./optermix`. The first start moves the folder and rewrites the autostart entry the same way. If
your 0.8.0 autostart entry pointed into the old extracted folder, keep that folder until the
first start of 0.9.0.

### Windows desktop (MSI)

1. Quit the 0.8.0 window. Terminals keep running: the installer closes `herdr-rea.exe` and a <!-- name-check: keep (0.8.0 program) -->
   running connector itself, but never the 0.8.0 core that holds your terminals, and 0.9.0
   reaches that same core.

   A running 0.8.0 core does not stop the installer and no "close these applications" box
   appears: the installer moves the core's two files (`hc.exe`, `herdr-core.exe`) to
   `%LOCALAPPDATA%\OpTermix\legacy-core`, and the core keeps running from there. That folder
   is only a leftover of the old core; a later OpTermix upgrade deletes it once that core has
   ended (after a sign-out or restart), or you can delete it yourself then.

   Optional: stopping the 0.8.0 core first **ends every terminal** (they come back as fresh
   shells in their folders). Its only benefit is that no `legacy-core` folder is left:

   ```powershell
   $env:HC_SESSION='herdr-rea'; & "$env:LOCALAPPDATA\Programs\Herdr REA\core\hc.exe" server stop   # name-check: keep (0.8.0 core path)
   ```
2. Run `OpTermix-0.9.0-x64.msi` (unsigned: SmartScreen may warn). It installs into
   `%LOCALAPPDATA%\Programs\OpTermix` and removes the 0.8.0 product, its folder, Start-menu
   shortcut and registry key. "Apps & features" then lists one entry, OpTermix.
3. Open OpTermix from the Start menu. The folder moves, and the connector replaces the Run value
   `HerdrREAConnector` with `OpTermixConnector` (same session, new path and folder). <!-- name-check: keep (0.8.0 Run value) -->

Known one-time gap: if Windows restarts after the install and before OpTermix is opened once,
the old Run value points at a removed program and does nothing. Opening the app once fixes it.

### Hub: self-hosted Compose

From `deployment/self-host/` of the 0.9.0 release (update the same checkout):

```sh
./backup.sh                                   # 1. a 0.8.0 backup (gateway.db and hub.key)
sed -i 's/^REA_VERSION=.*/REA_VERSION=0.9.0/' .env
./install.sh                                  # 2. builds optermix-hub:0.9.0-uid<REA_UID>, backs up again, starts it
./healthcheck.sh                              # 3. health and core readiness
curl -s http://127.0.0.1:8787/api/v2/hub      # 4. the same id and key fingerprint as before
```

There is no database change. Keep `REA_PROJECT` as it was (`herdr-rea` unless you set another): <!-- name-check: keep (self-host project name) -->
the volumes are named after it. **Never upgrade with a plain `docker compose up`**: the 0.9.0
`compose.yaml` has no build step and `pull_policy: never`, so with an old `.env` it stops with
"No such image" instead of starting something you did not build. `install.sh` refuses an old
`REA_VERSION` on the 0.9.0 tree and names both ways out.

### Hub: CasaOS tile

The 0.9.0 `deployment/casaos/docker-compose.yml` keeps the app id, container, data folders, port,
network and environment; it changes `image: optermix-hub:0.9.0-uid1000`, `REA_HUB_NAME: OpTermix
Hub`, the title, developer and description, the icon and the thumbnail. Desktop connections stay
off (`REA_HUB_CONNECTORS=0`).

**Every live step (3 on) needs the person's explicit approval for this upgrade, given at the
time.** It takes the tile offline for about a minute; terminals inside the container end. `B` and
`C` are set as in the 0.8.0 runbook below (a new backup folder, and the live tile addressed on
purpose).

1. **Image (no live change).** From a clean export of the 0.9.0 release commit with the capped
   builder, one heavy job at a time:

   ```sh
   ctx=$(mktemp -d) && git archive HEAD web gateway protocol/rea-protocol defaults/programs.json \
     defaults/mods/files/ops.js distribution/core-version LICENSE NOTICE.md deployment/self-host | tar -x -C "$ctx"
   HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 3600 docker buildx build --builder rea-capped --load \
     -f "$ctx/deployment/self-host/Dockerfile" --build-arg REA_UID=1000 \
     --label org.opencontainers.image.version=0.9.0 --label "org.opencontainers.image.revision=$(git rev-parse HEAD)" \
     -t optermix-hub:0.9.0-uid1000 "$ctx"
   docker buildx stop rea-capped
   docker run --rm --network none --entrypoint /opt/optermix/optermix-hub optermix-hub:0.9.0-uid1000 --version   # optermix-hub 0.9.0
   ```

2. **Drill (no live change).** On a copied fixture with the tile's layout, never the live data:

   ```sh
   REA_DRILL_NEW_IMAGE=optermix-hub:0.9.0-uid1000 REA_DRILL_EXPECT_VERSION=0.9.0 REA_DRILL_SLICE=release \
     REA_DRILL_BASE=.tools/m09/release REA_DRILL_EVID=docs/evidence/m09/release/precheck \
     HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 1800 scripts/m09-upgrade-drill.sh run
   ```

   0 FAIL in `docs/evidence/m09/release/precheck/drill-casaos.json`. Ask for approval now.

3. **Backups (live).**

   ```sh
   curl -s http://127.0.0.1:8792/api/v2/hub > "$B/hub-0.8.0.json"
   "${C[@]}" REA_BACKUP_DIR="$B" deployment/self-host/backup.sh --workspace
   sudo cp /var/lib/6dainas-os/apps/herdr-rea/docker-compose.yml "$B/docker-compose.0.8.0-live.yml"   # name-check: keep (CasaOS app id)
   ```

4. **Apply 0.9.0 (live).**

   ```sh
   sudo 6dainas-cli app-management apply herdr-rea -f deployment/casaos/docker-compose.yml   # name-check: keep (CasaOS app id)
   ```

5. **Checks.**

   ```sh
   docker inspect herdr-rea-gateway -f '{{.Config.Image}} {{.State.Health.Status}}'   # optermix-hub:0.9.0-uid1000 healthy # name-check: keep (CasaOS container)
   curl -s http://127.0.0.1:8792/api/v2/hub > "$B/hub-0.9.0.json"
   jq -r '.hub_id, .hub_fpr' "$B/hub-0.8.0.json" "$B/hub-0.9.0.json"            # the same pair twice
   ```

   The owner is still signed in at https://chatagent.6dainas.cloud, and the tile and the browser
   tab show OpTermix. An installed PWA picks up the new name and icon on its next manifest update.
6. **Backup** with `backup.sh` as in step 3, and keep `herdr-rea-gateway:0.8.0-uid1000` until the <!-- name-check: keep (0.8.0 rollback image) -->
   next release: it is the rollback.

### Rolling back to 0.8.0

**Linux desktop:**

```sh
optermix-connector autostart disable     # removes the new entry (and any 0.8.0 one)
optermix-connector stop                  # detaches; terminals keep running
sudo apt remove optermix
sudo apt install ./HerdrREA-0.8.0-linux-x86_64.deb                   # name-check: keep (the 0.8.0 package)
mv ~/.config/optermix ~/.config/herdr-rea                            # name-check: keep (back to the 0.8.0 folder)
rm ~/.config/herdr-rea/connector/home_tag.pinned                     # name-check: keep (back to the 0.8.0 folder)
```

Without the pinned tag, the 0.8.0 connector computes the tag from the folder path again, which is
the tag the keys were stored under, so it authenticates with the same keys. Turn "Keep remote
access after sign-in" on again in 0.8.0's Settings if you used it. If the move had copied the
folder, the kept `herdr-rea.migrated-<time>` copy is older than what you just moved back: delete it. <!-- name-check: keep (the kept 0.8.0 folder) -->

**Windows desktop:** an MSI cannot install 0.8.0 over 0.9.0 ("A newer version of OpTermix is
already installed"), so uninstall first:

```powershell
& "$env:LOCALAPPDATA\Programs\OpTermix\optermix-connector.exe" autostart disable
& "$env:LOCALAPPDATA\Programs\OpTermix\optermix-connector.exe" stop
$env:HC_SESSION='herdr-rea'; & "$env:LOCALAPPDATA\Programs\OpTermix\core\hc.exe" server stop   # name-check: keep (kept core session)
# Settings > Apps > Installed apps > OpTermix > Uninstall, then:
Move-Item "$env:USERPROFILE\.config\optermix" "$env:USERPROFILE\.config\herdr-rea"             # name-check: keep (back to the 0.8.0 folder)
Remove-Item "$env:USERPROFILE\.config\herdr-rea\connector\home_tag.pinned"                     # name-check: keep (back to the 0.8.0 folder)
# then run HerdrREA-0.8.0-x64.msi                                                               # name-check: keep (the 0.8.0 MSI)
```

**Hub, self-hosted:** no restore is needed (the database is unchanged):

```sh
./backup.sh
printf 'REA_IMAGE=herdr-rea-gateway\n' >> .env                       # name-check: keep (0.8.0 image, rollback)
sed -i 's/^REA_VERSION=.*/REA_VERSION=0.8.0/' .env
./install.sh --no-build                                              # starts the 0.8.0 image you still have
```

**Hub, CasaOS tile** (needs the person's approval, like the upgrade):

```sh
"${C[@]}" REA_BACKUP_DIR="$B" deployment/self-host/backup.sh
test -s "$B/docker-compose.0.8.0-live.yml" && sudo 6dainas-cli app-management apply herdr-rea -f "$B/docker-compose.0.8.0-live.yml"   # name-check: keep (CasaOS app id)
docker inspect herdr-rea-gateway -f '{{.Config.Image}}'     # herdr-rea-gateway:0.8.0-uid1000 # name-check: keep (0.8.0 rollback image)
```

The Hub's id, key and owner sign-in are the same on both versions, and paired desktops of either
version keep working.

## 0.7.0 to 0.8.0: the gateway becomes the Hub


0.8.0 turns the M07 web gateway into the Hub (M08). The upgrade changes the data folder, so it
is planned like any database migration: back up, upgrade, check, and know the way back before you
start. This guide covers the self-hosted Compose setup and the 6DAiNAS-OS / CasaOS tile. The
upgrade drill `scripts/m08-migrate-drill.sh` runs every step below in a throwaway Compose project;
its results are in `docs/evidence/m08/s18/`.

### What changes

| | 0.7.0 | 0.8.0 |
|---|---|---|
| `gateway.db` | schema 1 (`owner`, `sessions`, `audit`) | schema 2: adds `hub`, `devices`, `pairing_windows`, `pairing_requests`, `machines`, `machine_cores`, `machine_sightings`, `workspace_cache`, `op_log`, `prefs`; new columns on `sessions` and `audit`. Owner, password, sessions and audit rows are kept as they are |
| `hub.key` | none | the Hub's identity key (32-byte Ed25519 seed, 0600) in the data folder. Paired desktops trust only this key. **Sensitive**: whoever has it can pose as your Hub |
| `backups/` | none | `backups/gateway-v1-<UTC time>.db` (0600, folder 0700) with its `.sha256`: the automatic, verified copy of the schema-1 database taken just before the migration |
| `/api/v2/hub` | (the web app's page) | public Hub identity: id, name, version, key fingerprint, `connectors_enabled`, `pairing_open` |
| Desktop connections | none | off unless `REA_HUB_CONNECTORS=1` **and** the owner's toggle in Settings. While off, the device routes answer 404: `GET /api/v2/connector`, `POST /api/v2/pairing/requests`, `POST /api/v2/pairing/requests/<id>/poll` and `POST /api/v2/device/self/revoke` (pairing requests also need an open window). `GET /api/v2/hub` is always public. The owner's pairing routes (`/api/v2/pairing/windows`, `GET /api/v2/pairing/requests`, `.../<id>/approve`, `.../<id>/deny`) do not depend on that setting: they need the owner's sign-in (and a step-up), and opening a window while connections are off answers `409 connectors_disabled` |

The migration runs once, at the first start of 0.8.0 on a schema-1 database: it copies the
database to `backups/`, re-opens and checks the copy (integrity, schema 1, same owner), and only
then migrates in one transaction. If the copy fails its check the gateway stops with the database
unchanged. The start log says where the copy is and its SHA-256:

```
gateway.db migrated from schema 1 to 2; the previous database is backed up at /data/backups/gateway-v1-20261126T123019Z.db (sha256 0bce…)
```

0.7.0 refuses a schema-2 database ("gateway.db is from a newer gateway (schema 2); refusing to
change it") and changes nothing. A rollback therefore always restores a schema-1 copy first.

#### New settings

| Variable | Default | Meaning |
|---|---|---|
| `REA_HUB_CONNECTORS` | `0` | `1` lets the owner turn desktop connections on in Settings. Keep `0` unless you pair desktops |
| `REA_HUB_NAME` | empty | the Hub's name on paired desktops (1-64 characters); empty keeps the stored name (first start: the container's host name) |
| `REA_GW_TRUSTED_PROXIES` | empty | comma-separated CIDRs (a bare address is one host) of the proxies allowed to report the client address; empty trusts no one |
| `REA_GW_CLIENT_IP_HEADER` | `x-forwarded-for` | the header those proxies set: `x-forwarded-for` (Caddy, nginx, Traefik) or `cf-connecting-ip` (only with Cloudflare in front) |
| `REA_GW_GIT_WRITE` | empty | S14 narrowing: Git is read-only on Hub-owned machines unless named here: a comma list of `@hub` (the Hub's own machine) and Hub-SSH aliases. Read at start-up. See "Upgrading to 0.8.0: Files and Git" below |
| `REA_PROJECT` (self-host Compose) | `herdr-rea` in `.env.example`; **required** | the Compose project name (containers, volumes, network). An installation made before 0.8.0 keeps its volumes only under the name it used (`herdr-rea` unless you set another; `docker compose ls`) |
| `REA_VERSION` (self-host Compose) | `0.8.0` | the image tag `herdr-rea-gateway:<REA_VERSION>-uid<REA_UID>`. `install.sh` builds only this tree's version and never over a tag it did not build from it; a rollback sets `0.7.0` in `.env` and starts with `./install.sh --no-build` |

The client address feeds sign-in rate limits, the Sessions list and the audit log. Without a
trusted proxy every visitor behind a tunnel or Caddy has the same address, so five failed
sign-ins from anyone lock everyone out for ten minutes (threat TM-28). Per setup:

| Setup | `REA_GW_TRUSTED_PROXIES` | `REA_GW_CLIENT_IP_HEADER` |
|---|---|---|
| Published port only (`http://127.0.0.1:8787`) | empty | (default) |
| Caddy `https` profile (this repository's Caddyfile) | this deployment's network subnet (`<REA_PROJECT>_default`, never another project's): `./install.sh` prints it, or see [SELF-HOST-DEPLOYMENT.md](SELF-HOST-DEPLOYMENT.md#https-on-a-private-lan-caddy-profile) | `x-forwarded-for` |
| Cloudflare Tunnel (cloudflared on the host to `127.0.0.1:<port>`) | the deployment network's gateway address only, as `/32` (the address docker-proxy connects from; `./install.sh` prints it). Accepted risk: every local account and host-network container that can reach `127.0.0.1:<port>` arrives from that address too and can choose its reported address with `CF-Connecting-IP`; only the global sign-in limit (30 failures per 10 minutes) still applies to them | `cf-connecting-ip` |
| Tailscale `serve` | empty (only your tailnet reaches it; its visitors share one address for the limits) | (default) |

Never set `cf-connecting-ip` without Cloudflare in front: anyone who reaches the trusted peer
could then choose their own address. The shipped Caddyfile removes `Cf-Connecting-Ip` and
`True-Client-Ip` from requests (`header_up -…`) and replaces `X-Forwarded-For` with the address
it sees, so a browser cannot forge either through Caddy.

**Accepted risk (deployment).** The trusted peer is the network's gateway address (behind Caddy,
the whole subnet, which includes it), and every connection to the published `127.0.0.1` port
comes from that address: not only cloudflared, but also any other local account and any
host-network container on that host. They can set the
client-address header themselves, so they can avoid the per-address limit (5 failed sign-ins per
address in 10 minutes; the global limit of 30 still applies) and choose the address shown in
Sessions and the audit log. This is not threat TM-30 (same-user processes on a desktop that owns
a core): here it is every local user of the Hub's host. On a single-person host it is accepted;
on a shared host, leave `REA_GW_TRUSTED_PROXIES` empty (everyone then shares one address for the
limits) or keep other accounts off that host.

#### Upgrading to 0.8.0: Files and Git

0.8.0 narrows what the browser can change in shared folders (S14 narrowing, approved
2026-11-28; the owner kept it strict for 0.8.0):

- **Dotfiles and dot-folders are read-only from the browser** on every machine: no file or folder
  whose name (or a folder above it) starts with `.` is created, changed, renamed, moved, copied,
  duplicated or deleted, and neither are Windows short names such as `GITIGN~1`. That includes
  project files such as `.env`, `.gitignore`, `.github/` and `.vscode/`: change them on the
  machine itself. Reading, previewing and downloading them is unchanged. The answer is
  `422 protected_path`, on `/api/v1/files/change` as well.
- **Git is read-only on the Hub's own machine and its SSH machines by default**: status and diffs
  work; stage, unstage and commit answer `403 capability_disabled` until `REA_GW_GIT_WRITE` names
  the machine (`@hub` for the Hub's own machine, an SSH alias for another; comma separated), on
  `/api/v1/git/stage|commit` too. The CasaOS tile and the self-host Compose file leave it empty;
  to turn commits on, set it (for example `REA_GW_GIT_WRITE=@hub`) and restart. A commit runs the
  repository's hooks on that machine.
- **Desktops decide for themselves**: a paired desktop's Git writes need its own "Git: commits and
  branches" setting (`git_write`, off by default); the Hub answers `403` without asking a desktop
  that reports it off.
- **Submodules**: a submodule (or a folder holding one) is never staged from the browser, and a
  submodule whose files changed but whose commit did not no longer shows as changed in Changes.

### Before you start

- Keep the 0.7.0 image: the upgrade builds a new tag and never overwrites the old one. Check with
  `docker images herdr-rea-gateway`.
- Free disk space for at least two copies of the data folder.
- Read the rollback section below.
- Desktop connections stay off after the upgrade. Turning them on is a separate decision
  ([DEVICE-PAIRING.md](DEVICE-PAIRING.md); behind Cloudflare Access see
  [Pairing through Cloudflare Access](#pairing-through-cloudflare-access)).

### Self-hosted Compose

From `deployment/self-host/` of the 0.8.0 release, in the same folder 0.7.0 was installed from
(update that checkout): the scripts act only on a gateway container created from their own folder.

```sh
./backup.sh --workspace              # 1. backups/<UTC time>/: gateway.db (schema 1), workspace, SHA256SUMS
diff .env .env.example               # 2. add the new variables you need (defaults are safe). REA_PROJECT is
                                     #    now required: the name 0.7.0 used, herdr-rea unless you set another
./install.sh                         # 3. checks REA_VERSION=0.8.0 is this tree's version, builds
                                     #    herdr-rea-gateway:0.8.0-uid<REA_UID>, backs up again (the running
                                     #    image differs), starts it, prints the migration line and the
                                     #    network values for REA_GW_TRUSTED_PROXIES
./healthcheck.sh                     # 4. health and core readiness
curl -s http://127.0.0.1:8787/api/v2/hub        # 5. "connectors_enabled": false, "pairing_open": false
./backup.sh                          # 6. the first backup with hub.key (schema 2)
```

Then sign in with your existing password. Your open browser sessions keep working.

`install.sh`, `backup.sh` and `restore.sh` act only on a gateway container created from their own
folder, unless `COMPOSE_FILE` or `COMPOSE_PROJECT_NAME` names a deployment on purpose (as the
CasaOS runbook below does). On a host where another deployment has the same Compose project name
(the CasaOS app is `herdr-rea`, like the self-host default) they stop with "nothing was changed";
give the self-hosted deployment its own `REA_PROJECT` in `.env`. **Plain `docker compose`
commands have no such check**: on a host that runs the CasaOS app, set `REA_PROJECT` to another
name before running any `docker compose` command in `deployment/self-host`, or it stops, replaces
or removes the app's container. This guide uses the scripts for every step that changes something.

Backups made from now on hold `hub.key` too:

```
backups/<UTC time>/   (0700)
  gateway.db          consistent online copy (SQLite backup API), 0600
  hub.key             the Hub identity key, 0600 (0.8.0 and later)
  workspace.tar.gz    with --workspace
  INFO                schema, image, time
  SHA256SUMS          every file above; restore.sh checks it before changing anything
```

Copy backups to another machine you control, and keep them private: they hold the password hash,
session ids and `hub.key`.

#### Rolling back (self-host)

```sh
./backup.sh                                            # the 0.8.0 state, in case you come back to it
./restore.sh backups/<the 0.7.0 backup> --no-start     # schema-1 gateway.db back, gateway stays stopped
sed -i 's/^REA_VERSION=.*/REA_VERSION=0.7.0/' .env     # in .env, so every later start keeps 0.7.0
./install.sh --no-build                                # starts herdr-rea-gateway:0.7.0-uid<REA_UID>; never builds
```

Keep `REA_VERSION=0.7.0` in `.env` while 0.7.0 runs: a version set only on one command line is
lost on the next `docker compose up`, which would start 0.8.0 again, migrate again and make a new
Hub identity. While it is set, never build from the 0.8.0 tree: `./install.sh` without
`--no-build` refuses (the tree is 0.8.0, the tag would be 0.7.0, and the 0.7.0 tag was not built
by it), but a hand-typed `docker compose ... --build` would put 0.8.0 code under the 0.7.0 tag.
To go forward again later, set `REA_VERSION=0.8.0` and run `./install.sh`.

Without a `backup.sh` copy, use the automatic one from the data volume
(`/data/backups/gateway-v1-<time>.db`): copy it out, put it in a folder as `gateway.db`, create
`SHA256SUMS` (`sha256sum gateway.db > SHA256SUMS`) and restore that folder.

What a rollback loses: everything written while 0.8.0 ran (paired devices, pairing records,
the machine registry, sign-ins and audit rows since the upgrade). Files in the workspace and the
terminals' home are not touched by `restore.sh` without `--workspace`. `restore.sh` keeps the
current database (with its `-wal`/`-shm`) as `gateway.db.replaced-<UTC time>` and moves the
current `hub.key` aside as `hub.key.replaced-<UTC time>` (both 0600) so the folder looks as it did
on 0.7.0; upgrading again later creates a new Hub identity, and desktops paired before have to
pair again (their device records were rolled back anyway). Delete the `*.replaced-*` files once
you no longer need them: they hold the password hash, session ids and the old Hub key.

#### Restoring a 0.8.0 backup

```sh
./backup.sh                                     # first, unless the current data is lost
./restore.sh backups/<UTC time> [--workspace]
```

A schema-2 database opens only next to the `hub.key` it was made with; `restore.sh` puts both
back and refuses a schema-2 backup without `hub.key`. It never deletes the current files: it
copies the backup's files into the data folder first, then keeps the current `gateway.db` (with
its `-wal`/`-shm`) as `gateway.db.replaced-<UTC time>` and a different current `hub.key` as
`hub.key.replaced-<UTC time>` (both 0600), and says so in its output. A failed copy leaves the
current database in place. The kept copies are a safety net, not a backup: a `backup.sh` folder
is what `restore.sh` can put back. Restoring an old schema-1 backup onto 0.8.0 (without
`--no-start`) simply migrates it again.

The realistic disaster path is covered by the drill: the data is lost, the gateway restarts on
the empty folder (a new database and a new Hub identity), and only then is the backup restored;
the original Hub id and key come back and the new ones are kept aside.

### CasaOS / 6DAiNAS-OS tile (`herdr-rea`)

The tile runs `deployment/casaos/docker-compose.yml`: image `herdr-rea-gateway:<version>-uid1000`
built on this host, `127.0.0.1:8792`, data in `/DATA/AppData/herdr-rea/{data,home,workspace}`,
HTTPS through the `cloudflared@6dainas` tunnel (`chatagent.6dainas.cloud`).

The 0.8.0 file differs from 0.7.0 in:

- `image: herdr-rea-gateway:0.8.0-uid1000` (0.7.0's image stays for the rollback);
- the container moves to its own network `hub` with a fixed subnet `172.31.92.0/24`, gateway
  `172.31.92.1`. cloudflared on the host connects to `127.0.0.1:8792`, docker-proxy forwards it,
  and the gateway sees every request coming from that network's gateway address. A fixed subnet
  makes that address known in advance (`REA_GW_TRUSTED_PROXIES=172.31.92.1/32`, with
  `REA_GW_CLIENT_IP_HEADER=cf-connecting-ip`); this host's default Docker address pools are used
  up, so a new network needs an explicit subnet anyway. The drill checked the address on the real
  images: without a header the client is the network's gateway, with `CF-Connecting-IP` from it
  the header's address, with two `CF-Connecting-IP` values the gateway address again. Accepted
  risk: every other local account and host-network container on this host that connects to
  `127.0.0.1:8792` also comes from `172.31.92.1` and can choose its reported address (see
  [Accepted risk](#new-settings) above);
- `REA_GW_LOG_SETUP_TOKEN: "0"`: the owner exists, so the setup token is never printed (TM-26).
  A fresh install sets it to `1`, creates the owner from the token in the app's Logs, then sets
  it back to `0`;
- `REA_HUB_CONNECTORS: "0"`, `REA_HUB_NAME: Herdr REA Hub`.

#### Upgrade runbook — needs the person's approval

**Nothing in this runbook from step 3 on may run without the person's explicit approval for this
upgrade, given at the time.** Steps 1 and 2 do not touch the live tile. The upgrade takes the
tile offline for about a minute plus the time of the cold copy; terminals running inside the
container end (nothing is re-run).

Every command runs from the repository checkout (`~/herdr-rea-linux/app`) at the 0.8.0 release
commit; no step changes the working folder. `B=~/herdr-rea-backups/$(date -u +%Y%m%dT%H%M%SZ)`
names this upgrade's backup folder; `mkdir -p "$B" && chmod 700 "$B"`. `C` addresses the live tile
on purpose for the backup and restore scripts:
`C=(env COMPOSE_PROJECT_NAME=herdr-rea COMPOSE_FILE="$PWD/deployment/casaos/docker-compose.yml")`.
Never run a plain `docker compose` command for the tile from `deployment/self-host`.

1. **Image (no live change).** The release commit's `gateway/Cargo.toml` (and `Cargo.lock`) and
   `web/package.json` say 0.8.0 (bumped in S19), so the image reports 0.8.0 on `--version` and in
   `/api/v2/hub`; step 2's drill checks that. Build from a clean export of that commit with the
   capped builder, one heavy job at a time, never re-tagging 0.7.0. Always build
   `0.8.0-uid1000` here, from the release commit: S19's pre-release image is
   `herdr-rea-gateway:0.8.0-s19-uid1000` (f6b4de8 plus the version bump only, without the other
   S19 changes) and is never the live image. Its revision label must name the release commit:

   ```sh
   ctx=$(mktemp -d) && git archive HEAD web gateway protocol/rea-protocol defaults/programs.json \
     defaults/mods/files/ops.js distribution/core-version LICENSE NOTICE-REA.md deployment/self-host | tar -x -C "$ctx"
   HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 3600 docker buildx build --builder rea-capped --load \
     -f "$ctx/deployment/self-host/Dockerfile" --build-arg REA_UID=1000 \
     --label org.opencontainers.image.version=0.8.0 --label "org.opencontainers.image.revision=$(git rev-parse HEAD)" \
     -t herdr-rea-gateway:0.8.0-uid1000 "$ctx"
   docker buildx stop rea-capped
   docker images herdr-rea-gateway        # 0.8.0-uid1000 new; 0.7.0-uid1000 and 0.7.0-uid1000-prev unchanged
   docker run --rm --network none --entrypoint /opt/herdr-rea/herdr-rea-gateway herdr-rea-gateway:0.8.0-uid1000 --version
   docker image inspect -f '{{index .Config.Labels "org.opencontainers.image.revision"}}' herdr-rea-gateway:0.8.0-uid1000   # = git rev-parse HEAD
   ```

2. **Pre-checks (no live change).** The fixed subnet is free; the drill passes on this image:

   ```sh
   docker network ls -q | xargs docker network inspect -f '{{.Name}} {{range .IPAM.Config}}{{.Subnet}}{{end}}' | grep 172.31.92.   # nothing
   ip -4 route | grep '^172\.31\.92\.'                                                                                           # nothing
   REA_DRILL_NEW_IMAGE=herdr-rea-gateway:0.8.0-uid1000 REA_DRILL_EXPECT_VERSION=0.8.0 \
     REA_DRILL_SLICE=release REA_DRILL_BASE=.tools/m08/release REA_DRILL_EVID=docs/evidence/m08/release/precheck \
     HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 1800 scripts/m08-migrate-drill.sh run casaos
   ```

   It writes `docs/evidence/m08/release/precheck/drill-casaos.json`, 0 FAIL, including the PASS
   "the new image reports version 0.8.0". It refuses to replace an existing evidence file (a
   second attempt: a new `REA_DRILL_EVID` folder, or `REA_DRILL_OVERWRITE=1` on purpose).

   Ask for approval now, naming the downtime, the backup folder and the rollback.

3. **Backups (live; the app keeps running for the first one).** An online, checksummed copy of
   the database and the workspace, then the current deployment file, then a cold copy of the whole
   data folder with the app stopped:

   ```sh
   df -h /DATA/AppData "$B"; sudo du -sh /DATA/AppData/herdr-rea/workspace   # room for the copies
   "${C[@]}" REA_BACKUP_DIR="$B" deployment/self-host/backup.sh --workspace
   sudo cp /var/lib/6dainas-os/apps/herdr-rea/docker-compose.yml "$B/docker-compose.0.7.0-live.yml"
   sudo 6dainas-cli app-management stop herdr-rea
   sudo tar --numeric-owner -C /DATA/AppData -czpf "$B/appdata-herdr-rea.tar.gz" herdr-rea
   sudo chown "$(id -u):$(id -g)" "$B"/*; chmod 600 "$B"/*.yml "$B"/*.tar.gz
   (cd "$B" && sha256sum docker-compose.0.7.0-live.yml appdata-herdr-rea.tar.gz > SHA256SUMS)
   ```

   `backup.sh` finds the running container by its project and service labels (`docker compose
   ps`; the repository's file is enough for that) and uses `docker compose exec` and `docker cp`.
   It does write into the live data folder: the gateway's `backup` command puts a temporary copy
   of the database (and, on 0.8.0, of `hub.key`) into `/data` (`/DATA/AppData/herdr-rea/data`),
   which is copied out and removed again, also on failure. The workspace archive is streamed out
   of the container (`tar … -czf -`) and never staged in `/data`.

4. **Apply 0.8.0 (live).**

   ```sh
   sudo 6dainas-cli app-management apply herdr-rea -f deployment/casaos/docker-compose.yml
   ```

   The container is recreated on `herdr-rea-gateway:0.8.0-uid1000` and the `herdr-rea_hub`
   network, and migrates the database on its first start. The old `herdr-rea_default` network
   stays behind without containers: keep it until 0.8.0 is accepted (step 7).

5. **Checks.**

   ```sh
   docker inspect herdr-rea-gateway -f '{{.Config.Image}} {{.State.Health.Status}}'     # herdr-rea-gateway:0.8.0-uid1000 healthy
   docker inspect herdr-rea-gateway -f '{{range $k,$v := .NetworkSettings.Networks}}{{$k}} {{$v.Gateway}}{{end}}'   # herdr-rea_hub 172.31.92.1
   docker logs herdr-rea-gateway 2>&1 | grep -m1 'gateway.db migrated'                   # names the automatic backup and its sha256
   curl -s http://127.0.0.1:8792/api/v2/hub                                               # connectors_enabled false, pairing_open false
   curl -s -o /dev/null -w '%{http_code}\n' http://127.0.0.1:8792/api/v2/connector       # 404
   curl -s -o /dev/null -w '%{http_code}\n' -X POST http://127.0.0.1:8792/api/v2/pairing/requests   # 404
   ```

   Then the owner signs in at https://chatagent.6dainas.cloud, and Settings → Sessions shows the
   real public address of this sign-in (not `172.31.92.1`). If it shows `172.31.92.1`, the
   tunnel does not reach the gateway through that network's gateway: compare
   `docker network inspect herdr-rea_hub` with `REA_GW_TRUSTED_PROXIES` before going on.

6. **First 0.8.0 backup (with `hub.key`).**

   ```sh
   "${C[@]}" REA_BACKUP_DIR="$B" deployment/self-host/backup.sh
   ```

7. **Accept.** After a few days without problems: remove the empty old network
   (`docker network rm herdr-rea_default`), delete the cold copy when a newer backup exists, and
   keep the 0.7.0 image until the next release.

#### Rollback runbook (CasaOS) — also needs the person's approval

From the repository checkout, with `C` as in the upgrade runbook and `B` set to that upgrade's
backup folder (`B=~/herdr-rea-backups/<UTC time of the upgrade>`).

1. If the 0.8.0 tile still runs, a backup of its state; then stop the tile:

   ```sh
   "${C[@]}" REA_BACKUP_DIR="$B" deployment/self-host/backup.sh
   sudo 6dainas-cli app-management stop herdr-rea
   ```

2. Put the schema-1 database back (the workspace and terminal home stay as they are now; the
   current database and `hub.key` are kept beside them as `*.replaced-<UTC time>`):

   ```sh
   "${C[@]}" deployment/self-host/restore.sh "$B/<UTC time of the step-3 backup>" --no-start
   ```

   (or, to return the whole folder to the moment before the upgrade, workspace included:
   `sudo tar -C /DATA/AppData -xzpf "$B/appdata-herdr-rea.tar.gz"` after moving the current
   `/DATA/AppData/herdr-rea` aside.)
3. Start 0.7.0 with the saved deployment file:

   ```sh
   test -s "$B/docker-compose.0.7.0-live.yml" && sudo 6dainas-cli app-management apply herdr-rea -f "$B/docker-compose.0.7.0-live.yml"
   ```

   This needs the old `herdr-rea_default` network (step 7 above keeps it). If it is gone or the
   apply fails on the network, roll back in place instead: the 0.8.0 file with only the image set
   back (0.7.0 ignores the new variables and keeps the `hub` network). The file is written and
   checked before anything is applied:

   ```sh
   R="$B/docker-compose.rollback.yml"
   sed 's/herdr-rea-gateway:0\.8\.0-uid1000/herdr-rea-gateway:0.7.0-uid1000/' deployment/casaos/docker-compose.yml > "$R" \
     && test -s "$R" && grep -q 'image: herdr-rea-gateway:0.7.0-uid1000' "$R" \
     && sudo 6dainas-cli app-management apply herdr-rea -f "$R"
   ```
4. Check: `docker inspect herdr-rea-gateway -f '{{.Config.Image}}'` is `herdr-rea-gateway:0.7.0-uid1000`,
   and the owner signs in. `curl -s http://127.0.0.1:8792/api/v2/hub` now returns the web app's
   HTML page (0.7.0 has no `/api/v2`).

#### Pairing through Cloudflare Access

Desktop connections stay off on the tile (`REA_HUB_CONNECTORS=0`). If they are turned on later
and `chatagent.6dainas.cloud` is behind a Cloudflare Access policy, every option below is a live
change and a decision for the person. The Access identity layer must stay on every owner route
(the web app, `/api/v1/*`, and the owner's `/api/v2` routes, including `/api/v2/pairing/windows`
and the approve and deny routes): [SELF-HOST-DEPLOYMENT.md](SELF-HOST-DEPLOYMENT.md#cloudflare-tunnel)
never publishes the gateway without both layers.

What the connector sends today (open item 8): when a service token is stored
(`herdr-rea-connector access set --client-id <id> --client-secret-stdin`, the secret on stdin,
kept in the OS keystore slot `cf-access`), it sends `CF-Access-Client-Id` and
`CF-Access-Client-Secret` on the `/api/v2/connector` WebSocket, on the pairing polls and on
self-revoke. Only the probe (`GET /api/v2/hub`) and the first pairing request
(`POST /api/v2/pairing/requests`) go without them, and `access set` works only once a pairing
request exists (it needs the Hub id). The daemon reads the token when it starts waiting for the
approval: if `access set` answers `"restart_needed": true`, restart the connector.

1. **Service token (recommended; the contract's "Cloudflare Access with MFA plus a service
   token").** One Access application for the whole hostname with two policies: the person's
   identity policy (with MFA) and a Service Auth policy that admits one service token made for
   the connector. Nothing is bypassed. Pairing itself (the probe and the first request) then has
   to happen through option 2 for the few minutes of a pairing window, or over a path without
   Access (option 4). Right after `pair`, store the token with `access set`; the polls, the
   connector link and self-revoke then pass Access with it.
2. **A narrow bypass for the device paths only.** At most `GET /api/v2/hub`, the exact path
   `/api/v2/pairing/requests`, `/api/v2/pairing/requests/*/poll` (not needed when the token is
   stored before the wait starts), `/api/v2/connector` and `/api/v2/device/self/revoke`. Access
   rules match paths, not methods: a rule for `/api/v2/pairing/requests` also exposes the owner's
   `GET` list of pending requests on that path (it still needs the owner's sign-in), and a path
   rule may also cover the paths below it. Never bypass `/api/v2/pairing/windows*`,
   `*/approve` or `*/deny`; if your rule covers sub-paths, add more specific rules that keep the
   identity policy on `/api/v2/pairing/requests/*/approve` and `/deny`. Check from outside that
   they still answer with Access (a redirect to the Access sign-in, or Cloudflare's 401/403), not
   with the gateway's JSON:
   `curl -s -o /dev/null -w '%{http_code}\n' -X POST https://chatagent.6dainas.cloud/api/v2/pairing/requests/x/approve`.
   The bypassed routes answer 404 while connections are off, pairing needs an open window, and
   each has its own rate limits and device signatures. Remove the bypass for the request path
   once pairing is done if option 1 covers the rest.
3. **A separate hostname** for the device paths, without Access, pointing at the same tunnel.
4. **Pairing only on the LAN** or another address without Access (the desktop then keeps that
   address as its Hub URL).

### The upgrade drill

This is the 0.7.0 → 0.8.0 drill. The 0.8.0 → 0.9.0 drill is `scripts/m09-upgrade-drill.sh`
(above). `build` archives whichever notice file the commit has (`NOTICE.md` from 0.9.0,
`NOTICE-REA.md` before), so it still builds from a newer HEAD. <!-- name-check: keep (0.8.0 notice file) -->

```sh
export REA_DRILL_SLICE=s19 REA_DRILL_BASE=.tools/m08/s19-x REA_DRILL_EVID=docs/evidence/m08/s19/x   # this run's own folders
HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 3600 scripts/m08-migrate-drill.sh build            # herdr-rea-gateway:0.8.0-dev-uid1000 from HEAD
HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 1800 scripts/m08-migrate-drill.sh run casaos       # or: run selfhost
scripts/m08-migrate-drill.sh clean                                                        # after a run with REA_DRILL_KEEP=1
scripts/m08-migrate-drill.sh scripts-test                                                 # offline: backup/restore/install refusals and guards
```

| Setting | Default | Meaning |
|---|---|---|
| `REA_DRILL_SLICE` | `s18` | the `slice` label in the evidence (`s<N>` or `release`) |
| `REA_DRILL_BASE` | `.tools/m08/s18` | work data (`drill/`, `scripts-test/`); a folder directly in `.tools/m08` |
| `REA_DRILL_EVID` | `docs/evidence/m08/s18` | evidence: `drill-<shape>.json`, `scripts-test.json`; inside `docs/evidence/m08` |
| `REA_DRILL_NEW_IMAGE` | `herdr-rea-gateway:0.8.0-dev-uid1000` | the image upgraded to (never a 0.7.0 or `latest` tag) |
| `REA_DRILL_EXPECT_VERSION` | (none) | e.g. `0.8.0`: the version the new image reports becomes a PASS/FAIL check (otherwise a NOTE) |
| `REA_DRILL_OVERWRITE` | `0` | `1` replaces an existing evidence file on purpose |
| `REA_DRILL_KEEP` | `0` | `1` keeps the drill project and folder after the run (then `clean`) |

A run, and `scripts-test`, refuse (exit 3, before any Docker call) when their evidence file exists
already. The defaults are S18's folders, which hold S18's committed evidence, so a new run sets the
three folder settings (or `REA_DRILL_OVERWRITE=1`). Each evidence file's `command` lists the
`REA_DRILL_*` settings it ran with.

Compose project `rea-m08-drill` on `127.0.0.1:18792` (`18793` for Caddy), data under
`$REA_DRILL_BASE/drill`, never the live app, its volumes, CasaOS or `6dainas-cli`. It builds a v1
fixture with the real 0.7.0 image (owner, a session, a failed sign-in), runs `backup.sh`, upgrades
to the new image, checks the migration and its automatic backup, owner sign-in, the old session,
`/api/v2/hub`, the 404 routes and the client address, backs up with `hub.key`, shows that 0.7.0
refuses the migrated database untouched, loses the 0.8.0 data, lets the gateway come back on the
empty folder (a new database and a new Hub identity), restores the 0.8.0 backup over it (the
original Hub comes back; the new database and key are kept aside as `*.replaced-*`, 0600), rolls
back with `restore.sh --no-start --workspace` and the 0.7.0 image (and the older `-prev` image,
and 0.7.0 under the new file), and checks sign-in each time. The first backup includes the
workspace (streamed out of the container), and the rollback brings a changed workspace file back. `selfhost` also puts Caddy in front and sends forged
`X-Forwarded-For`, `CF-Connecting-IP` and `True-Client-IP`. Each step is a PASS/FAIL record with
the database's SHA-256 before and after (`$REA_DRILL_EVID/drill-<shape>.json`; S18's are in
`docs/evidence/m08/s18`). Afterwards
it removes the project's containers, volumes, networks and folder.
