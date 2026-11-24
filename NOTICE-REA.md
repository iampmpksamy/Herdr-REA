# Herdr REA — notice

Herdr REA is an independently built and distributed desktop application. It is
**not an official Herdr release** and is not endorsed by the Herdr maintainers.

## What it is built from

| Component | Source | License |
|---|---|---|
| Desktop app (GPUI client) | https://github.com/herdrdev/herdr-app @ `2d1464e02ddad5484eaaf9a5b59b594e3930aeba` | Apache-2.0 (`LICENSE`) |
| Terminal emulation (libghostty-vt) | https://github.com/ghostty-org/ghostty @ `291fd050b9e9c293c8adb6a140742649b7e42d3a` (submodule) | MIT (see `THIRD-PARTY-NOTICES`) |
| Runtime (herdr-core 0.1.22, bundled in `core\`) | https://releases.herdr.dev/core/0.1.22/herdr-core-windows-x86_64.zip (SHA-256 `37cae9d6c522e205efcdb55a42d354285f41b8cbb4c6e60fb505b73b151966c9`) | Apache-2.0 (`core\LICENSE`, `core\THIRD-PARTY-NOTICES`) |
| ConPTY (bundled with herdr-core) | Microsoft Windows Console | MIT (`core\THIRD-PARTY-NOTICES`) |
| Crates, fonts, sounds, icons | listed in `THIRD-PARTY-NOTICES` and `licenses\` | as listed |

## Changes from herdr-app

Herdr REA modifies the herdr-app source (Apache-2.0 section 4(b)); every change
is marked `HERDR REA` in the code. In summary:

- Its own name, icon, window id and Windows version information.
- Its own settings folder (`~/.config/herdr-rea`) and herdr-core session
  (`HC_SESSION=herdr-rea`), so it never changes an installed official Herdr.
- Usage telemetry is **off by default** and never sent to Herdr's servers;
  feedback is never sent to Herdr's servers.
- It never replaces itself with an official Herdr release (no self-update).
- It ships herdr-core in its install folder and prefers that copy.

"Herdr" is the name of the upstream project; it is used here only to describe
where this software comes from.

## M06 source preparation (not a Linux release)

Herdr REA additionally modifies the Files mod for local Linux operations and
platform-specific labels, secures Unix viewer IPC permissions, and adds its own
Linux build/test/package tooling and Ubuntu CI definition. These changes are
marked HERDR REA in source and documented in docs/MILESTONE-06-DEVELOPER-REPORT.md.
The original native stack and herdr-core protocol remain in use. Linux build,
runtime and installer acceptance are still blocked; no v0.6.0 release is claimed.
