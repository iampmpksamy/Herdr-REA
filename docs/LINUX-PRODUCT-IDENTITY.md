# Linux product identity and isolation

First written for M06 Phase E (2026-11-24), when the product was called Herdr REA; updated for <!-- name-check: keep (the former product name) -->
the M09 rename to OpTermix (0.9.0). The M06 measurements at the end are kept as they were taken
(0.8.0 names); the 0.9.0 names were measured in M09 S5 (`docs/evidence/m09/s5/`).

## Identity (0.9.0)

| Item | Value | Where |
|---|---|---|
| Product name | OpTermix | `src/rea.rs` `PRODUCT` |
| Packaged executable | `optermix` (Cargo still builds `herdr-app`; the packager renames it) | `scripts/package-linux.py` |
| Version string | `herdr-app <version> (OpTermix)`; the packager refuses any other | `package-linux.py` |
| Wayland app_id / X11 WM_CLASS | `optermix` (`HERDR_APP_ID` overrides, for tests); measured `WM_CLASS = "optermix", "optermix"`, `WM_NAME = "OpTermix"` | `src/rea.rs` `APP_ID`, `window_app_id` |
| Desktop entry | `optermix.desktop`, `StartupWMClass=optermix`, icon `optermix` (hicolor 16–512 px and `scalable/apps/optermix.svg`) | `package-linux.py` |
| Install root (.deb) | `/opt/optermix`, plus the `/usr/bin/optermix` and `/usr/bin/optermix-connector` links | `package-linux.py` |
| Package | `optermix`; `Conflicts`, `Replaces` and `Provides` the 0.8.0 package, so `apt install` replaces it in one step; no maintainer scripts | `package-linux.py` |
| Compat links (0.9.0 only, removed in 1.0) | the 0.8.0 program paths under `/opt/` and `/usr/bin/` and the 0.8.0 core paths point at the new programs, so a 0.8.0 autostart entry or a still-running 0.8.0 connector keeps working until the first 0.9.0 start | `package-linux.py` |
| Connector | `optermix-connector`, beside the app (`src/rea.rs` `CONNECTOR`) | `connector/` |
| Bundled core | `/opt/optermix/core/{herdr-core,hc}` goes first on PATH; it is found through `current_exe()`, which resolves the symlink | `src/rea.rs` `bundled_core_dir` |
| Core session | `HC_SESSION=herdr-rea` unless one is set: **kept from 0.8.0** (owner decision), so terminals survive the upgrade | `src/rea.rs` `CORE_SESSION` |
| Update metadata | Independent GitHub release check, as on Windows; `HERDR_APP_RELEASE` is unset at build time, so upstream self-update stays off | `scripts/build-linux.sh`, `docs/UPDATE-ARCHITECTURE.md` |

The Wayland compositor matches windows to `optermix.desktop` by app_id, which is why the app_id,
the desktop file's basename and `StartupWMClass` must stay identical. The owner chose the plain id
`optermix` over a reverse-DNS id (`com.optermix.OpTermix`) on 2026-11-29. A Flathub or AppStream
listing would need its own reverse-DNS id later.

Official Herdr on Linux uses `herdr-app`, `~/.config/herdr-app`, `herdr-app.desktop` and the
default core session. None of these names collide with OpTermix's, so both can be installed side
by side.

## Directories: one XDG config home

The prompt suggested splitting config, data, state and cache. **Decision: keep one home folder**,
the same way upstream herdr-app does and the same way OpTermix works on Windows:

```
$HERDR_APP_HOME                       (tests and experiments), else
$XDG_CONFIG_HOME/optermix             else
~/.config/optermix
```

`src/mods.rs` `app_dir()` (through `crates/optermix-migrate`, `locate`) does this on every OS, and empty variables are ignored. The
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

## Migration (0.8.0 to 0.9.0)

0.9.0 moves the 0.8.0 folder (`$XDG_CONFIG_HOME/herdr-rea` or `~/.config/herdr-rea`) to the new <!-- name-check: keep (the 0.8.0 folder) -->
one once, at the first start of the app or the connector, and only for the default folder
(`HERDR_APP_HOME` and `--home` folders never move). It is a rename on one file system, or a
checked copy that keeps the old folder; it waits while an old 0.8.0 window is open; it pins the
device's key-store tag first so that the stored keys keep their names; and it never deletes
anything but its own partial copy. Details, rollback and the autostart rewrite:
[MIGRATION-GUIDE.md](MIGRATION-GUIDE.md); design: M1–M3 in
[MILESTONE-09-PLAN.md](MILESTONE-09-PLAN.md).

The app never reads `~/.config/herdr-app` (official Herdr's) and never copies anything from it.
If the folder is split in a future milestone, the migration must be explicit and opt-in, copy
without deleting, and leave a record. It must never move data silently.

## Gates measured on Linux (M06, 0.8.0 names)

| Gate | Result |
|---|---|
| X11 identity | `WM_CLASS = "herdr-rea", "herdr-rea"`, `WM_NAME = "Herdr REA"` (xprop) — matches `StartupWMClass` |
| Wayland identity | `xdg_toplevel.set_app_id("herdr-rea")`, `set_title("Herdr REA")` (WAYLAND_DEBUG) |
| Desktop entry | `desktop-file-validate` passes; icon in `hicolor/<size>/apps` |
| Bundled core | `/usr/bin/herdr-rea` (symlink) runs `/opt/herdr-rea/core/herdr-core serve` with `HC_SESSION=herdr-rea`; the portable copy runs its own `core/` |
| Side by side | An official core 0.1.18 in the default session (with a running job) kept its pid and job through REA's install, use and uninstall; separate `default.sock` / `herdr-rea.sock` |
| Separate config | REA never created or read `~/.config/herdr-app` |
| Control socket | 0600 from creation (bound in a 0700 dir, renamed into place) |
| App home mode | `~/.config/herdr-rea` is created 0775 under Ubuntu's default umask 002 (0755 under 022). It holds no secrets; the socket inside is 0600 |
| herdr-core state | Runtime sockets `$XDG_RUNTIME_DIR/herdr-core/<session>.sock` and `<session>.holder.*.sock` (directory 0700); persistent state under `~/.local/state/herdr-core/` keyed by session |
| Update metadata | Build from source/packages: "no updates" (self-update off); independent GitHub release check unchanged |

Coexistence caveat: a shell rc that puts `~/.local/bin` first makes `hc` inside REA terminals the
official binary (it still talks to session `herdr-rea`). See MILESTONE-06-SECURITY-REVIEW.md S5.
