# OpTermix

**One Terminal. Infinite Agents. Anywhere.**

Status (2026-12-05): **M09 in progress**: the rename to OpTermix (0.9.0) on
`feature/m09-optermix` ([plan and gates](docs/MILESTONE-09-PLAN.md)). The latest release is 0.8.0,
published under the former name Herdr REA; upgrading keeps everything <!-- name-check: keep (the former product name) -->
([migration guide](docs/MIGRATION-GUIDE.md)). See the [roadmap](docs/MASTER-ROADMAP.md).
Do not use upstream Herdr's installer to install this independent product.

OpTermix is a desktop app for terminals and coding agents on Windows and Linux: keep work in
**spaces**, split **tabs** into **panes**, see which agents need you, open your other machines
over SSH, and leave terminals running when you close the window. A self-hosted **Hub** brings the
same terminals to a browser.

It is built from the Apache-2.0 [herdr-app](https://github.com/herdrdev/herdr-app) source (native
Rust + GPUI, Ghostty terminal emulation) and runs its terminals in
[herdr-core](https://github.com/herdrdev/herdr-core). **It is not an official Herdr release.** See
[NOTICE.md](NOTICE.md) for what it is built from and what was changed.

## Install (Windows 10/11 x64)

Run `OpTermix-<version>-x64.msi`. It installs for your user only (no administrator rights) into
`%LOCALAPPDATA%\Programs\OpTermix` and adds **OpTermix** to the Start menu. herdr-core is included.
The installer is **unsigned**, so Windows may show a SmartScreen warning.

Uninstall: Settings → Apps → Installed apps → OpTermix → Uninstall. Quit OpTermix first; your
settings in `%USERPROFILE%\.config\optermix` are kept. Installing 0.9.0 over 0.8.0 replaces the
old install and moves its settings once ([migration guide](docs/MIGRATION-GUIDE.md)).

Coding agents (Claude Code, Codex, Copilot, Antigravity, Pi, OpenCode, …) are not included: install
them yourself; OpTermix finds the ones on each machine and starts them in a terminal.

## Install (Linux: Ubuntu 24.04 x86-64)

`sudo apt install ./optermix_<version>_amd64.deb` installs to `/opt/optermix` with an
`optermix` launcher and a menu entry; or extract the portable `.tar.gz` and run `./optermix`.
herdr-core is included. Packages are **unsigned**: check `SHA256SUMS.txt`. Settings live in
`~/.config/optermix`; an official Herdr can stay installed beside it. Details:
[docs/LINUX-INSTALLATION.md](docs/LINUX-INSTALLATION.md),
[docs/LINUX-TROUBLESHOOTING.md](docs/LINUX-TROUBLESHOOTING.md).

## In a browser (self-hosted Hub)

The Hub you run yourself serves OpTermix as an installable web app: sign in, real terminals
that keep running when the page closes, SSH machines, Files, Git changes and agent status, on
desktop, tablet and phone browsers. Private by default (127.0.0.1); HTTPS through your own proxy,
Tailscale or Cloudflare Tunnel. `cd deployment/self-host && ./install.sh` —
[docs/SELF-HOST-DEPLOYMENT.md](docs/SELF-HOST-DEPLOYMENT.md), [docs/WEB-INSTALLATION.md](docs/WEB-INSTALLATION.md).
On 6DAiNAS-OS / CasaOS it runs as one tile (`deployment/casaos/`).

## Use

- **+** (top right): a terminal, any installed agent, a new space or a git worktree.
- **Ctrl+Shift+P**: every command with its shortcut. Ctrl+Shift+T new tab, Ctrl+Shift+O split
  right, Ctrl+Shift+E split down, Ctrl+Shift+W close tab, Alt+] / Alt+[ next/previous tab,
  Ctrl+Shift+N new space, Ctrl+Shift+B sidebar, F2 rename tab.
- **Files / Changes** (top right): the space's folder and its Git changes with diffs.
- **Files panel (0.2.0):** right-click a file or folder to open it in the editor, open a terminal
  there, copy its path, create, rename, duplicate, delete (to the Recycle Bin, after asking) or reveal
  it in File Explorer. Click the path at the top to go up a folder.
- **Editor (0.2.0):** opens beside your terminal. Ctrl+S saves, Ctrl+F finds, Ctrl+G goes to a line.
  If the file changed on disk meanwhile, it asks before replacing it. Line endings are kept.
- **Changes (0.2.0):** + stages a file, − unstages it, ↺ discards its changes (after asking);
  Commit takes only what's staged and shows the new commit id.
- **Ctrl+Shift+H:** find file names and text in the space's folder.
- **Other machines (0.3.0):** in a space on another machine, the editor saves there (with the same
  "changed meanwhile" protection), the Files panel creates, renames, duplicates and deletes there
  (delete goes to that machine's trash), and Changes and search use that machine's Git.
- **Settings → Machines → Diagnose (0.3.0):** versions, round-trip time and system facts, with a
  report you can copy (no host or user names in it).
- **Settings → Updates → Check GitHub (0.3.0):** looks for newer OpTermix releases only when you
  press it; download and install the MSI yourself.
- **Add machine** (sidebar): pick a host from `~/.ssh/config` or type `user@host[:port]`.
- Closing the window leaves terminals running; closing a pane or tab ends its terminals.

OpTermix keeps its own settings (`~/.config/optermix`) and its own core session
(`HC_SESSION=herdr-rea`), so it runs beside an official Herdr without touching it. Telemetry is off.

## Build from source (Windows)

Prerequisites: Rust 1.95.0 (`rustup toolchain install 1.95.0`), Visual Studio Build Tools (MSVC),
Zig 0.16.0 and libclang (placed in `.tools/` — see [docs/RELEASE.md](docs/RELEASE.md)), .NET SDK
for the installer.

```powershell
. .\scripts\rea-env.ps1          # ZIG, LIBCLANG_PATH, RUSTUP_TOOLCHAIN for this shell
cargo build --locked --release   # target\release\herdr-app.exe
cargo test  --locked --release   # see docs/TEST-REPORT.md for known upstream Windows failures
pwsh -File packaging\windows\build-msi.ps1   # dist\OpTermix-<version>-x64.msi
```

## Build from source (Linux)

Ubuntu 24.04 x86-64 with Rust 1.95.0, Zig 0.16.0, clang 18/libclang-18 and the X11, xkbcommon,
Wayland, Vulkan, fontconfig and freetype dev packages
([docs/LINUX-BUILD-REQUIREMENTS.md](docs/LINUX-BUILD-REQUIREMENTS.md)):

```sh
git submodule update --init --recursive
bash scripts/build-linux.sh        # locked build into target/linux, nothing installed
bash scripts/test-linux.sh         # isolated home, XDG folders and core session
```

## Documentation

[Reference audit](docs/REFERENCE-AUDIT.md) · [Architecture](docs/ARCHITECTURE.md) ·
[Design system](docs/DESIGN-SYSTEM.md) · [Feature parity](docs/FEATURE-PARITY.md) ·
[Roadmap](docs/MASTER-ROADMAP.md) · [Migration guide](docs/MIGRATION-GUIDE.md) · [Milestone 01 plan](docs/MILESTONE-01-PLAN.md) ·
[Development log](docs/DEVELOPMENT-LOG.md) · [Security](docs/SECURITY.md) ·
[Test report](docs/TEST-REPORT.md) · [Release](docs/RELEASE.md) ·
Linux (M06): [install](docs/LINUX-INSTALLATION.md), [troubleshooting](docs/LINUX-TROUBLESHOOTING.md),
[cross-platform](docs/CROSS-PLATFORM-COMPATIBILITY.md), [test report](docs/MILESTONE-06-TEST-REPORT.md),
[security review](docs/MILESTONE-06-SECURITY-REVIEW.md), [handoff](docs/MILESTONE-06-HANDOFF.md) ·
Upstream docs: [README](docs/UPSTREAM-README.md), [mods](docs/mods.md), [commands](docs/commands.md).

## License

Apache-2.0 ([LICENSE](LICENSE)); third-party notices in [THIRD-PARTY-NOTICES](THIRD-PARTY-NOTICES),
[licenses/](licenses/) and, for the bundled core, `core\LICENSE` and `core\THIRD-PARTY-NOTICES`.
