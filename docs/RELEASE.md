# OpTermix — release

How OpTermix is built and packaged. Releases are **unsigned** (code signing is planned for
M14–15): check `SHA256SUMS.txt`, which is a checksum, not a signature. OpTermix is not an
official Herdr release. Upgrading from 0.8.0 (the last release under the former name):
[MIGRATION-GUIDE.md](MIGRATION-GUIDE.md).

## Artifacts (0.9.0 and later; in `dist/`, not committed to Git)

| File | What |
|---|---|
| `OpTermix-<v>-x64.msi` | per-user Windows Installer package (WiX 5.0.2); installs `optermix.exe`, `optermix-connector.exe`, `core\` and the notices into `%LOCALAPPDATA%\Programs\OpTermix`. Same UpgradeCode as 0.8.0, so it replaces that install |
| `OpTermix-<v>-x64.zip` | the same files, portable |
| `optermix_<v>_amd64.deb` | Ubuntu 24.04 x86-64: `/opt/optermix`, `/usr/bin/optermix`, `/usr/bin/optermix-connector`, `optermix.desktop` and hicolor icons; no maintainer scripts |
| `OpTermix-<v>-linux-x86_64.tar.gz` | Linux, portable (`./optermix`) |
| `*.manifest.json`, `build-manifest.json` | toolchain, upstream commits, bundled core URL and hash, connector version and hash |
| `SHA256SUMS.txt` | SHA-256 of every file above and of every staged file |
| `optermix-hub:<v>-uid<uid>` | the Hub image, built locally from `deployment/self-host/Dockerfile` ([SELF-HOST-DEPLOYMENT.md](SELF-HOST-DEPLOYMENT.md)) |

## Build

Windows (prerequisites in the history section below; nothing is installed system-wide):

```powershell
. .\scripts\rea-env.ps1
cargo build --locked --release                                              # target\release\herdr-app.exe
cargo build --locked --release --manifest-path connector/Cargo.toml         # optermix-connector.exe
pwsh -NoProfile -File packaging\windows\build-msi.ps1                       # dist\OpTermix-<v>-x64.msi and .zip
```

`build-msi.ps1` stages `herdr-app.exe` as `optermix.exe` and refuses a missing connector or one
whose `version --json` differs from `connector/Cargo.toml`.

Linux ([LINUX-BUILD-REQUIREMENTS.md](LINUX-BUILD-REQUIREMENTS.md)):

```sh
bash scripts/build-linux.sh
cargo build --locked --release --manifest-path connector/Cargo.toml
python3 scripts/package-linux.py --core-dir .tools/vendor-core-linux/0.1.22 \
  --core-sha256 b8a6ed378e1c8be04452aa23cf12ddec87f1479627d6b4f9ed7ab65abe8f619f --output dist/linux
```

No package installs a service, an autostart entry or a maintainer script. "Keep remote access
after sign-in" writes a per-user entry (HKCU Run `OpTermixConnector`, a systemd user unit
`optermix-connector.service` or an XDG autostart file), and an uninstall leaves it in place.
Before uninstalling, turn it off in Settings > Ecosystem (or `optermix-connector autostart
disable`) and run `optermix-connector stop`. Stop only detaches: terminals keep running.

## History (0.8.0 and earlier)

Kept as written at the time, under the former product name and file names.


**Herdr REA 0.1.17 for Windows x64 — unsigned.** Built 2026-11-24 from herdr-app `e7c0296` with
herdr-core 0.1.22. Not an official Herdr release.

### Artifacts (in `app/dist/`, not committed to Git)

| File | What |
|---|---|
| `HerdrREA-0.1.17-x64.msi` | Per-user Windows Installer package (WiX 5.0.2) |
| `stage/` | Exactly what the MSI installs (`herdr-rea.exe`, `core\`, licenses) |
| `SHA256SUMS.txt` | SHA-256 of the MSI and every staged file |
| `build-manifest.json` | Toolchain, upstream commits, bundled core URL + hash, MSI hash |

SHA-256 values are in `SHA256SUMS.txt` and `build-manifest.json` (regenerated on every build).

### Build prerequisites (Windows)

| Tool | Version | How it was obtained |
|---|---|---|
| Visual Studio Build Tools (MSVC, Windows SDK) | 2022 / 18 | already installed |
| Rust | 1.95.0 | `rustup toolchain install 1.95.0 --profile minimal` (user-level) |
| Zig | 0.16.0 | `https://ziglang.org/download/0.16.0/zig-x86_64-windows-0.16.0.zip`, SHA-256 `68659eb5f1e4eb1437a722f1dd889c5a322c9954607f5edcf337bc3684a75a7e`, unzipped to `app/.tools/` |
| libclang | 18.1.1 | `pip download libclang==18.1.1 --only-binary=:all: --platform win_amd64`, `libclang.dll` from the wheel → `app/.tools/libclang/` |
| herdr-core (bundled) | 0.1.22 | `https://releases.herdr.dev/core/0.1.22/herdr-core-windows-x86_64.zip`, SHA-256 `37cae9d6c522e205efcdb55a42d354285f41b8cbb4c6e60fb505b73b151966c9` (from the release manifest) → `app/.tools/vendor-core/0.1.22/` |
| .NET SDK | 10.0.202 | already installed; WiX 5.0.2 as a local tool (`dotnet tool restore`) |
| ghostty submodule | `291fd050b9e9c293c8adb6a140742649b7e42d3a` | `git submodule update --init` in the herdr-app clone |

Nothing was installed system-wide.

### Build

```powershell
cd app
. .\scripts\rea-env.ps1
cargo build --locked --release
pwsh -NoProfile -File packaging\windows\build-msi.ps1
```

### Install / upgrade / uninstall

- Install or upgrade: double-click the MSI, or `msiexec /i HerdrREA-0.1.17-x64.msi`. Per-user, no
  administrator rights; installs to `%LOCALAPPDATA%\Programs\Herdr REA`; Start menu → Herdr REA.
- Before upgrading or uninstalling, quit Herdr REA and stop its core so no file is in use:
  `$env:HC_SESSION='herdr-rea'; & "$env:LOCALAPPDATA\Programs\Herdr REA\core\hc.exe" server stop`
  (this parks Herdr REA's terminals; they come back as fresh shells in their folders).
- Uninstall: Settings → Apps → Installed apps → Herdr REA → Uninstall, or
  `msiexec /x <ProductCode>`. Settings in `%USERPROFILE%\.config\herdr-rea` are left in place;
  delete that folder yourself to remove them. Herdr REA's core state lives in herdr-core's
  session `herdr-rea`.
- **Not verified in M01**: uninstall (blocked by the workspace's safety rules; needs your OK).

### Release notes — 0.1.17 (Herdr REA M01)

#### New
- Herdr REA for Windows: spaces, tabs and split panes of real terminals that keep running when the
  window closes; Files and Changes panels; command palette; SSH machines; coding-agent launcher.
- Its own name, icon, settings folder and core session, so it runs beside an official Herdr.
- Settings → Agents lists the coding agents this computer can start.
- herdr-core 0.1.22 ships inside the install folder.

#### Changed from upstream
- Usage data is off by default and never sent; feedback is never sent.
- No automatic updates.

#### Known limitations
- Unsigned (SmartScreen may warn).
- 5 upstream unit tests fail on Windows (also on unmodified upstream); see TEST-REPORT.md.
- PowerShell prints plain text if `NO_COLOR` is set in the environment the core starts from.
- Agents in Herdr REA terminals find `hc` from PATH; if a separate herdr-core is installed it may be
  found first (same session is still used via `HC_SESSION`).

### 0.3.0

`packaging/windows/build-msi.ps1` now also writes `dist/HerdrREA-<version>-x64.zip` (portable) and
lists it in `SHA256SUMS.txt` and `build-manifest.json`. Hashes and the publish checklist:
[MILESTONE-03-RELEASE.md](MILESTONE-03-RELEASE.md). The GitHub workflow `release-windows.yml` builds
the same files and makes a draft release.

### Current release status — 2026-11-24, M06 work

The M01 section above is historical. Local v0.5.0 Windows artifacts and hashes were reverified;
see MILESTONE-05-CLOSURE-REPORT.md and MILESTONE-05-RELEASE.md. Remote release/CI access is blocked.
There is no v0.6.0 Linux executable, installer, signature or artifact hash to publish. The prepared
Linux packager requires a real Linux build and separately reviewed core, creates .deb and tar.gz,
and does not install or publish. Do not label the existing Windows artifacts as Linux releases.

### 0.6.0 Linux release candidate — 2026-11-24 (not published)

Built natively on Ubuntu 24.04.5 from `feature/m06-linux-desktop`; artifacts, sizes and
SHA-256 values are in [MILESTONE-06-TEST-REPORT.md](MILESTONE-06-TEST-REPORT.md).

```sh
bash scripts/build-linux.sh
python3 scripts/package-linux.py --core-dir .tools/vendor-core-linux/0.1.22 \
  --core-sha256 b8a6ed378e1c8be04452aa23cf12ddec87f1479627d6b4f9ed7ab65abe8f619f --output dist/linux
bash scripts/m06-package-test.sh dist/linux          # clean ubuntu:24.04 container lifecycle
```

Outputs: `HerdrREA-0.6.0-linux-x86_64.deb`, `HerdrREA-0.6.0-linux-x86_64.tar.gz`,
`HerdrREA-0.6.0-linux-x86_64.manifest.json`, `SHA256SUMS.txt`. **Unsigned**; checksums are not
signatures. Not published: the release gates in MILESTONE-06-HANDOFF.md (Windows regression,
remote CI, approval) are open. No Windows 0.6.0 build was made.

### M08: the desktop connector in every package (S17)

`herdr-rea-connector` (optional remote access through a Herdr REA Hub, off until the computer is
paired) ships beside the app:

- Windows: `herdr-rea-connector.exe` next to `herdr-rea.exe` in the MSI and the portable ZIP. Build
  it before `build-msi.ps1`: `cargo build --locked --release --manifest-path connector/Cargo.toml`.
  `build-msi.ps1` refuses a missing connector or one whose `version --json` differs from
  `connector/Cargo.toml`. It lists the connector in `SHA256SUMS.txt` and `build-manifest.json`
  (`connector`: version, protocol, sha256, Cargo.lock sha256, `same_version_as_app`).
  `release-windows.yml` builds it.
- Linux: `/opt/herdr-rea/herdr-rea-connector` (0755) and the `/usr/bin/herdr-rea-connector` link in
  the deb, and the root of the tar.gz. Pass `--connector connector/target/release/herdr-rea-connector`
  to `scripts/package-linux.py` (that path is the default). The manifest has the same `connector`
  entry, and the file's hash is also in `files`.

No package installs a service, an autostart entry or a maintainer script. "Keep remote access after
sign-in" writes a per-user entry (HKCU Run `HerdrREAConnector`, or a systemd user unit or XDG
autostart file), and an uninstall leaves it in place. Before upgrading or uninstalling, turn it off
in Settings > Ecosystem (or `herdr-rea-connector autostart disable`) and run
`herdr-rea-connector stop`. Stop only detaches: terminals keep running. Tests, the Windows CI and
open items: [WINDOWS-CONNECTOR-CI.md](WINDOWS-CONNECTOR-CI.md).
