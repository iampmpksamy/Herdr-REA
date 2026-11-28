# Installing Herdr REA on Linux

Supported: **Ubuntu 24.04 LTS, x86-64** (glibc 2.39 or newer), on X11 or Wayland. Other
distributions and ARM64 are not built or tested yet. Packages are **unsigned**; check the
SHA-256 sums before installing.

## Debian package (recommended)

```sh
sha256sum -c SHA256SUMS.txt            # in the folder with the downloads
sudo apt install ./HerdrREA-0.8.0-linux-x86_64.deb
```

`apt` installs the declared dependencies (libc6 ≥ 2.39, libxcb1, libxkbcommon0,
libxkbcommon-x11-0, libwayland-client0, libvulkan1, python3, libglib2.0-bin, xdg-utils) and
recommends `mesa-vulkan-drivers` and `libegl1`.

| Installed | Where |
|---|---|
| App | `/opt/herdr-rea/herdr-rea` |
| Launcher | `/usr/bin/herdr-rea` → the app |
| Bundled herdr-core 0.1.22 (`herdr-core`, `hc`) | `/opt/herdr-rea/core/` |
| Desktop connector (0.8.0; optional remote access, off until paired) | `/opt/herdr-rea/herdr-rea-connector`, `/usr/bin/herdr-rea-connector` → it |
| Menu entry / icon | `/usr/share/applications/herdr-rea.desktop`, `/usr/share/icons/hicolor/*/apps/herdr-rea.png` |
| Licenses and notices | `/opt/herdr-rea/` (LICENSE, THIRD-PARTY-NOTICES, NOTICE-REA.md, licenses/, core/) |

The package has no install scripts, services or autostart entries.

Start it from the applications menu (Herdr REA) or run `herdr-rea`.

## Portable archive

```sh
tar -xzf HerdrREA-0.8.0-linux-x86_64.tar.gz
./HerdrREA-0.8.0-linux-x86_64/herdr-rea
```

The archive carries the same app and core. Install the runtime libraries listed above first
(`sudo apt install python3 libglib2.0-bin xdg-utils libvulkan1 libwayland-client0
libxkbcommon-x11-0 mesa-vulkan-drivers`). The bundled `herdr-rea.desktop` points at `/opt`
and is only meant for the .deb.

## Where your data lives

| What | Where |
|---|---|
| Settings, layouts, keys, mods, mod data | `$HERDR_APP_HOME`, else `$XDG_CONFIG_HOME/herdr-rea`, else `~/.config/herdr-rea` |
| Command socket | `<home>/herdr-app.sock`, owner-only (0600) |
| Terminals and their programs | herdr-core session `herdr-rea` (runtime sockets in `$XDG_RUNTIME_DIR/herdr-core/`, 0700) |

Herdr REA never reads or changes an official Herdr install (`~/.config/herdr-app`, the default
core session, `~/.local/bin/hc`). Both can be installed and running at the same time.

## Upgrade, reinstall, uninstall

- Upgrade: `sudo apt install ./HerdrREA-<newer>-linux-x86_64.deb`. Settings are kept.
- Uninstall: `sudo apt remove herdr-rea`. Your settings in `~/.config/herdr-rea` stay, and
  **running terminals are not ended** (the core that holds them keeps running until you close
  them or log out). To also delete your settings: `rm -r ~/.config/herdr-rea`.

Verified for 0.6.0 (M06) in a clean `ubuntu:24.04` container: install, launcher, menu entry, icon,
first start, terminal, reinstall, upgrade from 0.5.0, uninstall and the portable archive — see
[MILESTONE-06-TEST-REPORT.md](MILESTONE-06-TEST-REPORT.md). The 0.8.0 packages (with the
connector) have not had this install test yet.
