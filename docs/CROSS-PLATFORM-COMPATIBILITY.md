# Cross-platform compatibility (Windows / Linux)

One source tree, one architecture: Rust + GPUI + Ghostty + JavaScript mods + herdr-core 0.1.22.
Platform differences are confined to the places below. Everything else (UI, layouts, mods,
command registry, SSH through herdr-core, agent registry) is shared.

| Concern | Windows | Linux | Where |
|---|---|---|---|
| Windowing | Win32, app-drawn title bar | X11 (xcb) and Wayland, client-side decorations; `WM_CLASS`/`app_id` = `herdr-rea` | GPUI, `src/main.rs` |
| Rendering | DirectX via GPUI | Vulkan (wgpu); llvmpipe fallback | GPUI |
| First window size | 1280×820 centred | same, limited to the screen; on Wayland shrunk once outputs are reported | `src/place.rs` |
| Terminal PTY | ConPTY (herdr-core) | Unix PTY (herdr-core) | herdr-core |
| Default shell | PowerShell 7 | the person's login shell (`$SHELL`) | herdr-core |
| Programs started with an argv | run directly | wrapped `bash -ic '"$@"; exec "$0" -i'` so a shell remains | app/core |
| Local Files backend | fixed PowerShell script, Recycle Bin | fixed Python 3 script, `renameat2(RENAME_NOREPLACE)` (fallback on FUSE/NTFS), GIO Trash | `defaults/mods/files/ops.js`, `linux.js` |
| Remote Files backend | POSIX `sh` script on the remote, ~/.local/share/Trash | same | `ops.js` `REMOTE` |
| File-name rules | Windows reserved names/characters refused | only `/`, NUL/control characters, `.`/`..` refused | `ops.js` `badName` |
| "Reveal" | Reveal in File Explorer | Open containing folder (`xdg-open`) | `files/menu.js` |
| Clipboard | GPUI | GPUI (X11 selections / Wayland data device), no helper program | `ops.js` `copyText` |
| Control socket | AF_UNIX via `uds_windows` | AF_UNIX, bound in a 0700 dir, 0600, renamed into place | `src/control.rs` |
| App home | same rule: `$HERDR_APP_HOME` → `$XDG_CONFIG_HOME\herdr-rea` → `%USERPROFILE%\.config\herdr-rea` | `$HERDR_APP_HOME` → `$XDG_CONFIG_HOME/herdr-rea` → `~/.config/herdr-rea` | `src/mods.rs` `app_dir()` |
| Bundled core | `core\` beside the exe | `core/` beside the exe; `/opt/herdr-rea/core` in the .deb | `src/rea.rs` |
| Packaging | MSI + ZIP (WiX) | .deb + portable .tar.gz (`scripts/package-linux.py`) | |
| Lost-program notice wording | "Windows ended the session…" | "the computer ended the session…" | `src/rea_lost.rs` |
| About screen | "Windows x64", `core\` | "Linux x86-64", `core/` | `defaults/frame/settings/main.js` |

## Known platform-specific limitations

- Linux: programs with setuid/file capabilities (e.g. Ubuntu's `ping`, anything under `sudo`)
  are invisible to herdr-core's foreground detection, so their loss is not named.
- Linux: Indic clusters (Tamil) are compressed to the terminal grid; emoji are monochrome.
- Linux: Weston/Wayland fractional scaling not measured (integer scales only on the test host).
- Both: the same 5 headless GPUI layout unit tests fail (find bar, popup edges) — see the test report.

## Tests per platform

Windows tests that need PowerShell/ConPTY are `#[cfg(windows)]`; Linux-only tests
(`renameat2`, symlinks, Unix socket permissions, core fixtures) are `#[cfg(unix)]` or skipped
on Windows by the Python suites. Neither platform's result is reported for the other.
