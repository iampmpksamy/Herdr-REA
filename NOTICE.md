# OpTermix — notice

OpTermix is an independently built and distributed desktop application. It is
**not an official Herdr release** and is not endorsed by the Herdr maintainers.
Up to version 0.8.0 it was called Herdr REA (renamed in 0.9.0; see
https://github.com/iampmpksamy/OpTermix/blob/main/docs/MIGRATION-GUIDE.md).

## What it is built from

| Component | Source | License |
|---|---|---|
| Desktop app (GPUI client) | https://github.com/herdrdev/herdr-app @ `4db83ff8e282aa4fb2fbfb35b7b3b9b302dd525e` | Apache-2.0 (`LICENSE`) |
| Terminal emulation (libghostty-vt) | https://github.com/ghostty-org/ghostty @ `291fd050b9e9c293c8adb6a140742649b7e42d3a` (submodule) | MIT (see `THIRD-PARTY-NOTICES`) |
| Runtime (herdr-core 0.1.22, bundled in `core\`) | https://releases.herdr.dev/core/0.1.22/herdr-core-windows-x86_64.zip (SHA-256 `37cae9d6c522e205efcdb55a42d354285f41b8cbb4c6e60fb505b73b151966c9`) | Apache-2.0 (`core\LICENSE`, `core\THIRD-PARTY-NOTICES`) |
| ConPTY (bundled with herdr-core) | Microsoft Windows Console | MIT (`core\THIRD-PARTY-NOTICES`) |
| Crates, fonts, sounds, icons | listed in `THIRD-PARTY-NOTICES` and `licenses\` | as listed |

The Linux packages bundle the Linux build of the same herdr-core release in `core/`, with its
`LICENSE` and `THIRD-PARTY-NOTICES`. The OpTermix name, logo and icons (`design/brand/`) belong
to the OpTermix project.

## Changes from herdr-app

OpTermix modifies the herdr-app source (Apache-2.0 section 4(b)); every change
is marked `HERDR REA` in the code (the marker keeps its original spelling so that
upstream merges keep finding it). In summary:

- Its own name, icon, window id and Windows version information.
- Its own settings folder (`~/.config/optermix`; 0.8.0 used `~/.config/herdr-rea`
  and 0.9.0 moves it once) and herdr-core session (`HC_SESSION=herdr-rea`, kept
  from 0.8.0), so it never changes an installed official Herdr.
- Usage telemetry is **off by default** and never sent to Herdr's servers;
  feedback is never sent to Herdr's servers.
- It never replaces itself with an official Herdr release (no self-update).
- It ships herdr-core in its install folder and prefers that copy.
- On Linux it modifies the Files mod for local Linux operations and
  platform-specific labels, secures Unix viewer IPC permissions, and adds its own
  Linux build, test and package tooling.
- It adds a desktop connector (`optermix-connector`), a self-hosted Hub
  (`optermix-hub`) and a web client that reach the same terminals from a browser.

"Herdr" is the name of the upstream project; it is used here only to describe
where this software comes from.
