# 🗂️ OpTermix (Herdr REA) — Version Control

> **Last updated:** 2026-12-08
> **Repository:** `github.com/iampmpksamy/OpTermix` (renamed from `Herdr-REA` on 2026-12-08; old links redirect) — public since 2026-12-08 temporarily, owner switches it back to private
> **Default branch:** `main` (at `c99cd16`, Merge M09)

---

## 🏷️ Releases

| Tag | Date | Title | Assets |
|---|---|---|---|
| v0.9.1 | 2026-12-08 | OpTermix 0.9.1 (upstream herdr-app 0.1.20) — **Latest** | Windows MSI/ZIP, Linux deb/tar.gz; Hub unchanged (0.9.0) |
| v0.9.0 | 2026-12-08 | OpTermix 0.9.0 (M09 rename) | Windows MSI/ZIP, Linux deb/tar.gz, SHA256SUMS(-windows); GHCR private `optermix-hub:0.9.0(-uid1000)` |
| v0.8.0 | 2026-11-28 | Herdr REA 0.8.0: unified ecosystem Hub (M08) | Windows MSI/ZIP, Linux deb/tar.gz, SHA256SUMS; GHCR private image `herdr-rea-gateway:0.8.0-uid1000` |
| v0.7.0 | 2026-11-28 | secure web app and self-hosted gateway (M07) | tag |
| v0.6.0 | 2026-11-25 | native Linux desktop (Ubuntu 24.04 x86-64) | release |
| v0.5.0 | 2026-11-24 | Reliability | release |
| v0.4.0 | 2026-11-24 | Coding agents | release |
| v0.3.0 | 2026-11-24 | SSH & multi-machine | release |

## 🔀 Pull Requests

| PR | Title | State | Merged |
|---|---|---|---|
| #65 | OpTermix 0.9.1: sync upstream herdr-app 0.1.20 | merged | 2026-12-08 |
| #64 | M09 close-out: one ci.yml, wordmark, gate 7 | merged | 2026-12-08 |
| #63 | M09: rename to OpTermix (0.9.0) | merged | 2026-12-08 |
| #62 | M08 Unified ecosystem Hub (0.8.0) | merged | 2026-11-28 |
| #2 | M07: secure web app and self-hosted gateway | merged | 2026-11-28 |
| #1 | M06: native Linux desktop | merged | 2026-11-24 |

## 🌿 Branches

| Branch | Purpose |
|---|---|
| `main` | released code (0.9.0) |
| `feature/m09-optermix` | M09 work, PR #63 |
| `craft-anything` | Craft Anything project snapshot (M01–M03) |
| `feature/m06-linux-desktop` | old M06 branch (this share's checkout) |

## 📜 M09 commits (`main..feature/m09-optermix`)

| Commit | Date | Message |
|---|---|---|
| `e401a98` | 11-29 | OpTermix brand assets |
| `3f49e75` | 11-29 | S1 Identity module and old-name check |
| `9eee7a8` | 12-04 | S2 optermix-migrate: home move and pinned tag |
| `3376789` | 12-04 | S4 Binary and package rename |
| `3559f31` | 12-04 | S5 Desktop user-visible text |
| `dcc6e91` | 12-04 | S6 Web text, PWA and brand assets (incl. S9) |
| `96c5fa8` | 12-05 | Integration review and regression |
| `afefe93` | 12-05 | Full regression of 96c5fa8 (newly executed) |
| `8a860f4` | 12-05 | S8 upgrade harness |
| `f84bb71` | 12-05 | curve25519-dalek 5.1.0, pin-project-lite and sha2 |
| `0f70939` | 12-08 | CI fixes for PR #63 |
| `5d41867` | 12-08 | serde_json 1.0.157, notices, Windows tests |
| `26d155c` | 12-08 | ci-upgrade: node path, Windows diagnostics |
| `d0ed814` | 12-08 | ci-upgrade: S8_NODE, msiexec full paths |
| `b07d55a` | 12-08 | CI artifacts only on failure, short retention |
| `9ce12ce` | 12-08 | node outside /opt, Windows ARP, Hub diagnostics, msiexec timeout |
| `8447625` | 12-08 | Windows test Hub without workspace roots |
| `d566dc8` | 12-08 | print the 0.9.0 MSI log on failure |
| `adcda88` | 12-08 | show where the 0.9.0 MSI waited |
| `f753c05`…`0c77568` | 12-08 | gate 12 option D: move the running 0.8.0 core aside |
| `22f8500` | 12-08 | Windows device-list check |
| `a067c02` | 12-08 | release: OpTermix 0.9.0 (versions, CHANGELOG) |
| `5817d90` | 12-08 | notices for 0.9.0; harness builds a release commit |
| `c99cd16` | 12-08 | Merge M09, tag v0.9.0 |

## ⚙️ CI workflows

`ci-linux`, `ci-windows`, `ci-web`, `ci-connector`, `security-check`, `ci-upgrade` (new in M09). Artifacts only on failure, 5–7 days; repo retention 7 days. Planned: one `ci.yml` with a changes filter (after M09).

## 🚀 Production (CasaOS)

| Item | Value |
|---|---|
| App | `herdr-rea` at chatagent.6dainas.cloud (port 8792, cloudflared tunnel) |
| Running | `optermix-hub:0.9.0-uid1000` (healthy), "OpTermix Hub", same hub_id |
| Rollback | image `herdr-rea-gateway:0.8.0-uid1000` + live 0.8.0 compose and backups in `~/herdr-rea-backups/20261208T122111Z` |
| Upgraded | 2026-12-08 12:21 UTC with owner approval; drill 34/0 before |

## ♻️ Compatibility names kept in 0.9.0

Keyring item names, MSI UpgradeCode, CasaOS app id `herdr-rea` and its data, core sessions `herdr-rea` / `herdr-rea-web`, `REA_*` / `HERDR_*` env vars, protocol, cookie and storage names, `rea-protocol`.
