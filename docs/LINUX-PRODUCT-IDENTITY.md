# Linux product identity and isolation (M06 Phase E)

2026-11-24. This doc records decisions taken from source review. **None of it has run on Linux
yet.** The Ubuntu WSL setup was postponed by the person, so every runtime claim below is
IMPLEMENTED_UNTESTED unless it is marked otherwise.

## Identity

| Item | Value | Where |
|---|---|---|
| Product name | Herdr REA | `src/rea.rs` `PRODUCT` |
| Packaged executable | `herdr-rea` (Cargo still builds `herdr-app`; the packager renames it) | `scripts/package-linux.py` |
| Version string | `herdr-app <version> (Herdr REA)`; the packager refuses any other | `package-linux.py` |
| Wayland app_id / X11 WM_CLASS | `herdr-rea` (`HERDR_APP_ID` overrides, for tests) | `src/rea.rs` `APP_ID`, `src/main.rs:270` |
| Desktop entry | `herdr-rea.desktop`, `StartupWMClass=herdr-rea`, icon `herdr-rea` | `package-linux.py` |
| Install root (.deb) | `/opt/herdr-rea`, plus the `/usr/bin/herdr-rea` symlink | `package-linux.py` |
| Bundled core | `/opt/herdr-rea/core/{herdr-core,hc}` goes first on PATH; it is found through `current_exe()`, which resolves the symlink | `src/rea.rs` `bundled_core_dir` |
| Core session | `HC_SESSION=herdr-rea` unless one is set | `src/rea.rs` `CORE_SESSION` |
| Update metadata | Independent GitHub release check, as on Windows; `HERDR_APP_RELEASE` is unset at build time, so upstream self-update stays off | `scripts/build-linux.sh`, `docs/UPDATE-ARCHITECTURE.md` |

The Wayland compositor matches windows to `herdr-rea.desktop` by app_id, which is why the app_id,
the desktop file's basename and `StartupWMClass` must stay identical. A reverse-DNS id
(`io.github.<owner>.HerdrREA`) would only be needed for Flatpak/AppStream. It is not adopted now,
because it would also change Windows taskbar grouping for installed users.

Official Herdr on Linux uses `herdr-app`, `~/.config/herdr-app`, `herdr-app.desktop` and the
default core session. None of these names collide with Herdr REA's, so both can be installed side by side.

## Directories: one XDG config home, unchanged

The prompt suggested splitting config, data, state and cache. **Decision: keep one home folder**,
the same way upstream herdr-app does and the same way Herdr REA already works on Windows:

```
$HERDR_APP_HOME                       (tests and experiments), else
$XDG_CONFIG_HOME/herdr-rea            else
~/.config/herdr-rea
```

`src/mods.rs` `app_dir()` already does this on every OS, and empty variables are ignored. The
folder holds settings, `layouts/` (plus `.state`), `mods/`, `data/<mod>/store.json`,
`installed.json`, `rea-programs.json` and the control socket `herdr-app.sock`.

Why the folder is not split:

- `HERDR_APP_HOME` means "everything for this instance". The tests, the M03–M05 isolated homes and
  the agent guide (`defaults/AGENTS.md`) all depend on that.
- Mods address their storage relative to the home. Splitting would fork the mod API from upstream
  and make every `scripts/upstream-sync.ps1` run harder.
- Nothing large or disposable lives there. Terminal scrollback and processes belong to herdr-core,
  not to the app.

herdr-core keeps its own session state (sockets, terminal records) under paths it owns, keyed by
`HC_SESSION`. Those paths come from the separate herdr-core 0.1.22 binary. They must be **measured
on Linux** before they are documented (BLOCKED: no Linux run yet).

Control socket: `$HOME_DIR/herdr-app.sock` is chmod 0600 right after bind, and the app fails
closed if it can't do that (`src/control.rs`). Before the chmod, the socket's mode follows the
umask, and the home folder's own mode applies. Unix socket paths are limited to 108 bytes, so a
very deep `HERDR_APP_HOME` fails to bind and the app logs a warning. The default path is far
shorter than that.

## Migration

No migration is needed and none runs. Herdr REA has never shipped on Linux, and the default home
is the same path it would have used anyway. The app never reads `~/.config/herdr-app` (official
Herdr's) and never copies anything from it. If the folder is split in a future milestone, the
migration must be explicit and opt-in, copy without deleting, and leave a record. It must never
move data silently.

## Open gates (need Linux)

1. Launch on X11 and on Wayland, and confirm that the dock or taskbar groups the window under
   `herdr-rea.desktop` with the right icon.
2. Confirm `herdr-rea` from `/usr/bin` finds `/opt/herdr-rea/core` and talks to session `herdr-rea`.
3. Run beside an official Herdr: neither app reads or changes the other's home, desktop entry or session.
4. Record the herdr-core state paths for `HC_SESSION=herdr-rea`.
5. Check the socket's mode is 0600 and the home folder's mode on a fresh profile.
