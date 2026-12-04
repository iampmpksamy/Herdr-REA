# OpTermix — architecture (Milestone 01)

M06 supplement: [CROSS-PLATFORM-ARCHITECTURE.md](CROSS-PLATFORM-ARCHITECTURE.md) and
[LINUX-PLATFORM-ABSTRACTIONS.md](LINUX-PLATFORM-ABSTRACTIONS.md). Native stack and protocol
are retained. Linux source changes are under development; a successful Linux build is not claimed.

## Decision

**Native Rust + GPUI, built from the Apache-2.0 herdr-app source, with herdr-core as the runtime.**
This is the preferred strategy in the milestone brief, and it was verified to build and run on this
Windows 11 x64 machine before any product change was made (baseline release build: 7 min 36 s,
exit 0). No architecture decision record for an alternative stack is needed: the native route is
not unsuitable. Tauri/xterm.js was not used.

Pinned inputs:

| Input | Version / commit |
|---|---|
| herdr-app | `2d1464e02ddad5484eaaf9a5b59b594e3930aeba` (package version 0.1.17) |
| ghostty (libghostty-vt) | `291fd050b9e9c293c8adb6a140742649b7e42d3a` |
| herdr-core runtime (bundled) | 0.1.22 release zip, SHA-256 `37cae9d6…66c9`; source reference `300a455b…` |
| Rust | 1.95.0 (`RUSTUP_TOOLCHAIN`, same as upstream CI) |
| Zig | 0.16.0 (zip SHA-256 `68659eb5…7a7e`) |
| libclang (bindgen) | 18.1.1 from the `libclang` PyPI wheel |
| Crates | `Cargo.lock` unchanged, `cargo build --locked` |
| WiX | 5.0.2 (project-local dotnet tool, `dotnet-tools.json`) |

## Processes

```
 optermix.exe   (GPUI window; one per app home)
   │  spawns `hc connect` (JSON API over stdin/stdout; schema: `hc schema`)
   ▼
 herdr-core server, session herdr-rea     ← Windows named pipe, per session
   │  ConPTY (bundled OpenConsole/conpty.dll)
   ├─ pwsh / powershell / git-bash / agents (claude, codex, …)   local terminals
   └─ ssh → remote herdr-core (`hc connect` there)               remote terminals
```

- **The window arranges, the core runs.** Every terminal is a core terminal. Closing the window
  leaves the core and its terminals running; closing a pane/tab ends its terminals; a lost terminal
  (core crash, reboot) comes back as a fresh shell in its last folder, never re-running its program.
- **Isolation from an official Herdr install** (OpTermix changes, all marked `HERDR REA`):
  - app home `~/.config/optermix` (`src/mods.rs::app_dir`, `src/rea.rs`);
  - core session `HC_SESSION=herdr-rea` set in `main` before any thread/child (`rea::select_core_session`);
  - window app id `optermix`, title "OpTermix", own icon and version resource (`build.rs`).
- **Bundled core**: `core\herdr-core.exe` (+ `hc.exe`, ConPTY) beside `optermix.exe` is found first
  (`core_bin::find` → `rea::bundled_core_dir`) and its folder is put first on PATH for child processes.
- **Remote machines**: `hc machine add <ssh target>` uses the system OpenSSH client
  (`C:\Windows\System32\OpenSSH\ssh.exe`) with the person's own `~/.ssh/config`, keys and agent.
  Host keys are verified by OpenSSH (`StrictHostKeyChecking` as configured; never bypassed).
  The remote side runs that machine's default core session unless `--session` is given.

## Workspace model

- Machine → spaces → tabs → recursive split tree of panes (`src/model.rs`, `src/layout.rs`).
  Stable ids: spaces `sp…`, tabs `tb…`, panes `p…`, terminals `t7` / `machine/t7`.
- Each machine's structure is a core document named `herdr-app` (`src/mirror_sync.rs`), so it
  persists in the core and is shared by every connected screen. Focus, zoom and recent spaces are
  per screen (`view.json`).
- Workspace root vs live cwd: a space's folder follows its first terminal's live cwd unless named;
  each pane reports its own cwd (`panes()[i].cwd`); Files/Changes use the space's folder.

## UI

- GPUI (`gpui-pre` 0.3.8, vendored patches) renders natively (DirectX on Windows).
- Terminals: libghostty-vt parses VT/ANSI (alternate screen, Kitty graphics, OSC 8, OSC 52, OSC 7501
  agent status), drawn by the app's own text pipeline.
- Everything around terminals is a **mod**: JavaScript (QuickJS) describing GPUI elements —
  sidebar (`spaces`, `agents`, `workspace-chrome`), tab strip (`tabs`), `+` menu (`new-menu`),
  `files`, `changes`, `menu`, `confirm`, `machine-add`, and frame screens (`palette`, `settings`,
  `welcome`). Layouts (`defaults/layouts/*.json`) place them.
- **Command registry**: every action is a named command with typed arguments (`src/commands.rs`);
  keys (`keys.json`), palette, menus, mods and the CLI (`optermix do <command>`) all go through it,
  so custom keybindings and plugins (mods) are already supported.

## Agents

`programs.json` + built-in table define each agent adapter: id, display name, icon, `run` argv,
process `match` names. `knownAgents({on})` checks installation in the target machine's own shell
(cached ≤ 1 min), launch = `tab.new {argv}` inside the interactive shell. Status comes only from
OSC 7501 reported by the agent (working / blocked / done / idle); otherwise none is shown.
Claude Code, Codex, Copilot, Antigravity, Pi, OpenCode and ~118 other programs are in the table.

## Configuration

`~/.config/optermix/`: `settings.json` (person: zoom, fonts, theme, telemetry off by default…),
`layouts/`, `keys.json`, `programs.json`, `mods/`, `view.json`, `window.json`; versioned/migrated
by the app (shipped files replaced on start; edited ones kept as personal copies). Machine profiles
live in herdr-core (`hc machine ls`) and contain no secrets; SSH secrets stay in OpenSSH/agent.

## Network

OpTermix contacts nothing by default: no update checks for the app, no telemetry, no feedback.
Core update checks happen only in builds marked `HERDR_APP_RELEASE` (OpTermix isn't).
Mods (trusted code) may use `fetch`; the shipped ones don't, except release-notes media from the
upstream changelog when opened.

## Milestone 02 additions (0.2.0)

New mods, all in `defaults/mods/` and embedded at build:

- `files` (extended): panel + right-click menu + dialogs in one mod (`props().view`), `ops.js` for
  confined file operations (FILE-EXPLORER-ARCHITECTURE.md).
- `editor`: text editor pane on gpui-base's native `Editor` (EDITOR-ARCHITECTURE.md).
- `changes` (extended): staging, commit-staged-only, discard, branch (GIT-INTEGRATION.md).
- `search`: workspace search popup, Ctrl+Shift+H.
- `toggle-files`, `toggle-changes`: palette/keys entry points that show or hide the right panel.
- Settings frame: Shortcuts and About sections; agent versions.

Rust changes in M02 are limited to the version (0.2.0), the shipped-keys list (`src/keys.rs`) and a
test mock; the app core was not grown (upstream AGENTS.md: features belong in mods).

## Milestone 03: remote writes and machines

- Host API `writeTextFile` takes `{ on }`: `write_remote` in `src/mods.rs` (stale check, then `hc file write --on` via stdin).
- `defaults/mods/files/ops.js` `REMOTE`: one POSIX script for operations on other machines.
- `defaults/frame/settings/main.js`: `diagnose()` (Machines) and `checkReleases()` (Updates).
- Big picture across clients: [CLIENT-ARCHITECTURE.md](CLIENT-ARCHITECTURE.md), [CROSS-PLATFORM-PROTOCOL.md](CROSS-PLATFORM-PROTOCOL.md), [SSH-ARCHITECTURE.md](SSH-ARCHITECTURE.md).

## Milestone 06: Linux (0.6.0)

Same architecture on Linux; no second framework or SSH stack. Processes: `optermix` (GPUI
window, X11 via xcb or Wayland, Vulkan through wgpu with an llvmpipe fallback) → bundled
`core/herdr-core` (Unix PTYs, session `herdr-rea`, sockets in `$XDG_RUNTIME_DIR/herdr-core/`,
state in `~/.local/state/herdr-core/herdr-rea/`) → remote cores over the system OpenSSH client. <!-- name-check: keep (core state of the kept session) -->
Programs started with an argv run as `bash -ic '"$@"; exec "$0" -i'` so a shell remains after
them. Linux-specific code is limited to: the local Files backend (`defaults/mods/files/linux.js`,
Python 3 + GIO), the private control-socket bind (`src/control.rs`), first-window fitting on
Wayland (`src/place.rs`), wording (`src/rea_lost.rs`, Settings → About) and packaging
(`scripts/package-linux.py`). The platform map is in
[CROSS-PLATFORM-COMPATIBILITY.md](CROSS-PLATFORM-COMPATIBILITY.md).

## Milestone 07: web gateway and browser app (0.7.0 candidate)

Browser → HTTPS proxy → `optermix-hub` (Rust, axum; `gateway/`) → private `hc connect` child
→ herdr-core. The gateway adds single-owner authentication, explicit `/api/v1` operations and the
`rea-terminal.v1` WebSocket; it reuses the desktop's registry, Files script and agent shell
wrappers. The Angular app (`web/`) is served by the gateway. No second terminal runtime and no
exposed core socket. See [GATEWAY-ARCHITECTURE.md](GATEWAY-ARCHITECTURE.md),
[WEB-ARCHITECTURE.md](WEB-ARCHITECTURE.md), [PROTOCOL-SPECIFICATION.md](PROTOCOL-SPECIFICATION.md),
[ARCHITECTURE-DECISIONS.md](ARCHITECTURE-DECISIONS.md).