# Cross-platform architecture

M06 work in progress, based on v0.5.0. One native application and one shared source tree.
Rust, GPUI, Ghostty, JavaScript mods and herdr-core remain the architecture. No web frontend,
cloud renderer, replacement PTY parser or alternate framework has been introduced.

| Concern | Shared implementation | Windows boundary | Linux boundary |
|---|---|---|---|
| Layout/model/commands | `src/model.rs`, `layout.rs`, `commands.rs`, `mirror_sync.rs` | Same code | Same code |
| Windows, drawing, input | GPUI 0.3.8 | Vendored Windows backend, `win32_keys.rs` | Existing `gpui-pre-linux` X11/Wayland, Vulkan renderer |
| Terminal emulation | `terminal.rs`, `vt.rs`, `ghostty-sys` | ConPTY in bundled core | Existing Unix PTY implementation in core |
| Local/remote runtime | `hc.rs`, `core_bin.rs`, `rea.rs` | Core session over named pipes | Core session over upstream Unix sockets |
| SSH/reconnect | Existing core transport, machine APIs | System OpenSSH | System OpenSSH; no host-key bypass added |
| Files listing/editor/Git/search | Existing mods and host API | Existing PowerShell operations | New fixed Python backend for local changes; existing POSIX listing |
| Files on remote machines | Existing `files/ops.js` REMOTE and core APIs | Same shared transport | Same shared transport; no new remote installs |
| Agents/status/delegation | `programs.rs`, programs.json, Delegate plan | Existing shell discovery/launch | Existing Unix shell discovery/launch; live Linux smoke pending |
| Viewer control IPC | `control.rs` | Existing uds_windows behavior unchanged | Unix socket chmod 0600, fail closed on error |
| Packaging | Product identity from `rea.rs` | Existing MSI/ZIP scripts | Proposed .deb/portable packager, independently named executable and icon |

Existing Unix paths, shell handling, filesystem watchers, links and process handling were inspected
before adding a replacement. `spawn.rs`, `remote_shell.rs`, `process_cwd.rs`, `core_bin.rs`, GPUI's
backends and herdr-core retain platform ownership. There is no second Linux workspace model.
The new Files backend is a small feature-specific boundary rather than new command/protocol APIs.

## Identity and directories

The app id is `optermix` (`src/rea.rs` `APP_ID`, from 0.9.0), distinct from upstream `herdr-app`.
Packaged executable and desktop entry use that same id. Bundled core is found under `core/`
beside the executable and prepended to the app/child PATH by existing code. Default
`HC_SESSION=herdr-rea` remains overridable; `HERDR_APP_HOME` remains authoritative.

The app uses `$XDG_CONFIG_HOME/optermix` or `~/.config/optermix` for its home, including
settings, mods and app data (0.9.0 moves the 0.8.0 folder there once, with a record; see
MIGRATION-GUIDE.md). Content is not silently split into XDG
data/state paths. Upstream core owns `$XDG_STATE_HOME/herdr-core/herdr-rea` (or its fallback) and <!-- name-check: keep (core state of the kept session) -->
its private runtime endpoints. Its `herdr-core/config.toml` is an upstream shared configuration
location; a separate core session does not by itself create a separate core configuration file.
This compatibility detail must be considered before introducing a core-config migration.

Proposed future app data/state/cache split: explicit versioned migration, backup, preview, and
rollback, preserving `HERDR_APP_HOME` isolation. No such migration is claimed in this increment.
The current Linux app home is not a wholesale implementation of the suggested new directory map.
Runtime socket relocation into XDG_RUNTIME_DIR likewise needs long-path and multi-view compatibility
tests; this increment secures the existing viewer socket without moving it.

## Lifecycle and release boundaries

Closing the viewer must continue to detach. Explicit terminal close belongs to core; package
removal scripts must never kill a core or replay programs. `rea_lost` remains the loss-report
ledger, and no process is claimed to survive reboot. No protocol version is changed.
See M05 closure and M06 test reports for which invariants have current versus historical evidence.

Linux native build, X11/Wayland desktop behavior, dependency closure, SSH reconnect, package
installation and clean-profile launch remain release gates. Source compatibility or a Windows
compile does not establish these. Cargo package version remains 0.5.0 until a reviewed v0.6.0
candidate can be built and tested; no published tag or Windows installer was overwritten.
