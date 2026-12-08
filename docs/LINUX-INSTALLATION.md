# Installing OpTermix on Linux

Supported: **Ubuntu 24.04 LTS, x86-64** (glibc 2.39 or newer), on X11 or Wayland. Other
distributions and ARM64 are not built or tested yet. Packages are **unsigned**; check the
SHA-256 sums before installing.

## Debian package (recommended)

```sh
sha256sum -c SHA256SUMS.txt            # in the folder with the downloads
sudo apt install ./optermix_0.9.0_amd64.deb
```

`apt` installs the declared dependencies (libc6 ≥ 2.39, libxcb1, libxkbcommon0,
libxkbcommon-x11-0, libwayland-client0, libvulkan1, python3, libglib2.0-bin, xdg-utils) and
recommends `mesa-vulkan-drivers` and `libegl1`.

| Installed | Where |
|---|---|
| App | `/opt/optermix/optermix` |
| Launcher | `/usr/bin/optermix` → the app |
| Bundled herdr-core 0.1.22 (`herdr-core`, `hc`) | `/opt/optermix/core/` |
| Desktop connector (optional remote access, off until paired) | `/opt/optermix/optermix-connector`, `/usr/bin/optermix-connector` → it |
| Menu entry / icon | `/usr/share/applications/optermix.desktop`, `/usr/share/icons/hicolor/*/apps/optermix.png` |
| Licenses and notices | `/opt/optermix/` (LICENSE, THIRD-PARTY-NOTICES, NOTICE.md, licenses/, core/) |

The package has no install scripts, services or autostart entries. For one release (0.9.0) it
also keeps links at the 0.8.0 program paths, so a 0.8.0 autostart entry keeps working until the
first start ([MIGRATION-GUIDE.md](MIGRATION-GUIDE.md)).

Start it from the applications menu (OpTermix) or run `optermix`.

## Portable archive

```sh
tar -xzf OpTermix-0.9.0-linux-x86_64.tar.gz
./OpTermix-0.9.0-linux-x86_64/optermix
```

The archive carries the same app and core. Install the runtime libraries listed above first
(`sudo apt install python3 libglib2.0-bin xdg-utils libvulkan1 libwayland-client0
libxkbcommon-x11-0 mesa-vulkan-drivers`). The bundled `optermix.desktop` points at `/opt`
and is only meant for the .deb.

## Where your data lives

| What | Where |
|---|---|
| Settings, layouts, keys, mods, mod data | `$HERDR_APP_HOME`, else `$XDG_CONFIG_HOME/optermix`, else `~/.config/optermix` |
| Command socket | `<home>/herdr-app.sock`, owner-only (0600) |
| Terminals and their programs | herdr-core session `herdr-rea` (kept from 0.8.0; runtime sockets in `$XDG_RUNTIME_DIR/herdr-core/`, 0700) |

OpTermix never reads or changes an official Herdr install (`~/.config/herdr-app`, the default
core session, `~/.local/bin/hc`). Both can be installed and running at the same time.

## Upgrade, reinstall, uninstall

- Upgrade: `sudo apt install ./optermix_<newer>_amd64.deb`. Settings are kept. From 0.8.0 (the
  last release under the former name) the same command replaces the old package, and the first
  start moves the settings folder once: see [MIGRATION-GUIDE.md](MIGRATION-GUIDE.md).
- Uninstall: `sudo apt remove optermix`. Your settings in `~/.config/optermix` stay, and
  **running terminals are not ended** (the core that holds them keeps running until you close
  them or log out). To also delete your settings: `rm -r ~/.config/optermix`.

Verified for 0.6.0 (M06) in a clean `ubuntu:24.04` container: install, launcher, menu entry, icon,
first start, terminal, reinstall, upgrade from 0.5.0, uninstall and the portable archive — see
[MILESTONE-06-TEST-REPORT.md](MILESTONE-06-TEST-REPORT.md). The 0.8.0 and 0.9.0 packages (with
the connector) have not had this install test yet.
