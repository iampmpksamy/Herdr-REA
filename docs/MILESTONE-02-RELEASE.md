# Herdr REA 0.2.0 — Milestone 02 release

**Windows x64, unsigned.** Built 2026-11-24 from herdr-app `e7c0296` + Herdr REA changes, bundling
herdr-core 0.1.22. Not an official Herdr release.

## Artifacts (`app/dist/`, not committed)

| File | SHA-256 |
|---|---|
| `HerdrREA-0.2.0-x64.msi` (23,609,344 bytes) | `939e3c12935547069a6a3c5ea68ecb01f9a2c9c7bd467b0fe78d071cd50fde3b` |
| `stage/herdr-rea.exe` | `f1201f0174653b5ab860a4e2ac65c3218395163cd7e996012b71835577625d9e` |
| `stage/core/herdr-core.exe` = `hc.exe` (official 0.1.22) | `9ad0b288251befa6ec6000fbc27e46073af5f9f19717be3bf762e9b876070f7b` |

Full list: `dist/SHA256SUMS.txt`; toolchain and inputs: `dist/build-manifest.json`.

## Install / upgrade

Run the MSI (per-user, no administrator). It upgrades 0.1.17 in place (Windows Installer major
upgrade): verified — one registered product afterwards, settings and spaces kept. Quit Herdr REA and
stop its core first (`$env:HC_SESSION='herdr-rea'; & "$env:LOCALAPPDATA\Programs\Herdr REA\core\hc.exe" server stop`)
so no file is in use; your terminals come back as fresh shells in their folders.

Uninstall: Settings → Apps → Herdr REA → Uninstall (not verified here — needs your approval).

## What's new

See `CHANGELOG.md` → 0.2.0: editor, Files panel operations, Git stage/unstage/commit/discard,
workspace search (Ctrl+Shift+H), palette entries, Settings Shortcuts and About, agent versions.

## Build

```powershell
cd app
. .\scripts\rea-env.ps1
cargo build --locked --release
pwsh -NoProfile -File packaging\windows\build-msi.ps1
```

## Source control

Local repository in `app/`, branch `feature/m02-desktop-workspace`: commit 1 imports pristine
herdr-app `e7c0296` (ghostty as a submodule at `291fd050`), commit 2 holds every Herdr REA change.
Not pushed — publishing to `github.com/iampmpksamy/Herdr-REA` waits for your approval.
