# Linux environment audit

Measured 2026-11-24 from a native Ubuntu shell (replaces the earlier audit, which was taken from a
restricted Windows builder where WSL access was denied).

| Probe | Result |
|---|---|
| OS | Ubuntu 24.04.5 LTS (Noble), **native install, not WSL** (`/proc/version` has no Microsoft marker) |
| Kernel | 7.0.0-43-generic (HWE), x86_64 |
| CPU / memory | 8 logical CPUs; 31 GiB RAM |
| Disk | Build checkout on ext4 (`~`, 64 GB free). The person's project disks are NTFS via ntfs-3g (FUSE) — unsuitable for builds (no POSIX modes/symlinks) but used for a real Files-panel probe |
| Display | **Headless server**: no running X11 or Wayland session, no `DISPLAY`/`WAYLAND_DISPLAY` |
| GPU | Intel HD Graphics 630 (Mesa ANV, Vulkan 1.4) and llvmpipe (software Vulkan); `/dev/dri/renderD128` accessible |
| Test displays used | Xvfb 21.1.12 (X11) and Weston 13.0.0 (Wayland; X11 backend inside a private Xvfb because the headless backend offers no `wl_seat`). Xvfb has no DRI3, so rendering ran on **llvmpipe**, not the Intel GPU |
| Rust | 1.97.1 default; **1.95.0** installed with rustup for the pinned build (rustup itself self-updated 1.29.0 → 1.29.3 during that install) |
| Zig | **0.16.0** downloaded to `.tools/` (official tarball, SHA-256 `70e49664…3d00` verified) |
| C/C++ | gcc/g++ 13.3.0; **clang 18.1.3** and libclang-18 (installed with the person's approval) |
| pkg-config libraries | x11 1.8.7, xcb 1.15, xkbcommon 1.6.0, xkbcommon-x11 1.6.0, wayland-client 1.22.0, vulkan 1.3.275, fontconfig 2.15.0, freetype2 26.1.20, gio-2.0 2.80.0 |
| Node / Python | Node 22.23.5; Python 3.12.3 |
| Packaging | dpkg-deb 1.22.6, file 5.45, binutils 2.42 |
| Docker | 29.10.0, usable by the person's account — used for disposable SSH servers and clean-install tests (`rea-m06-*` containers only) |
| Other services on the host | Production containers and an official herdr-core 0.1.18 (default session) run here; tests never touched them (see the test report) |

## Packages installed for this milestone (approved by the person)

```
sudo apt-get install -y clang-18 libclang-18-dev libxkbcommon-x11-dev libvulkan-dev \
  weston xdotool imagemagick zsh fish vim
```

The first four are build requirements; weston/xdotool/imagemagick are for headless GUI tests and
screenshots; zsh/fish/vim for the shell and alternate-screen tests. Nothing was removed and no
system configuration, service, firewall or SSH daemon was changed.

## Not available here

- A **logged-in Ubuntu desktop session** (GNOME/KDE): dock grouping, the file-manager "Open
  containing folder", desktop notifications and real-GPU presentation need one.
- Fractional Wayland scaling: Weston headless/X11 backends accept integer scales only.
- A Windows machine: Windows regression could not be re-run from this host.
