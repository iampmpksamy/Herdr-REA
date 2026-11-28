# Herdr REA 0.8.0 release (Milestone 08)

**Status on 2026-11-28: prepared, not released.** Nothing is committed, tagged or published.
The 0.8.0 version numbers and the S19 fixes sit uncommitted in the working tree of
`feature/m08-unified-ecosystem`, on top of `f6b4de8` (the head of draft PR #62). The Linux
packages below are **pre-release builds** of that working tree; the Hub image is `f6b4de8` plus the
version bump only (no S19 fixes). Both must be built again from the release commit once the lead
commits it. Gate 30 ("Versioned release
artifacts and documentation prepared and verified") is PARTIAL, and the plan stands at
10 of 30 gates PASS, 19 PARTIAL, 1 BLOCKED
([s19/gates.json](evidence/m08/s19/gates.json)). Corrected after a review of the four reports
(18:13–18:37; [s19/reports/review.json](evidence/m08/s19/reports/review.json)).

Related reports: [test report](MILESTONE-08-TEST-REPORT.md) ·
[security report](MILESTONE-08-SECURITY-REPORT.md) · [handoff](MILESTONE-08-HANDOFF.md) ·
[plan and gates](MILESTONE-08-PLAN.md).

**How to read this document**

- Evidence paths are short for `docs/evidence/m08/<path>`; other paths are from the repository
  root. Each evidence file's own timestamp is listed in [Sources](#10-sources).
- **Cited** means the number comes from the evidence file named next to it. Most were produced
  by the other S19 parts earlier today; this document did not run them again.
- **Newly executed (this document)** marks the few read-only checks run while writing this
  document, with their times. They are listed in [section 10](#10-sources) and in
  [s19/release-doc/checks.json](evidence/m08/s19/release-doc/checks.json).

Contents: [1 What 0.8.0 is](#1-what-080-is) ·
[2 Components and versions](#2-components-and-versions) ·
[3 Artifacts and checksums](#3-artifacts-and-checksums) · [4 Upgrade path](#4-upgrade-path) ·
[5 Compatibility](#5-compatibility) · [6 New and changed settings](#6-new-and-changed-settings) ·
[7 How 0.8.0 was checked](#7-how-080-was-checked) · [8 Known issues](#8-known-issues-and-limits) ·
[9 Before 0.8.0 can be published](#9-before-080-can-be-published) · [10 Sources](#10-sources)

## 1. What 0.8.0 is

0.8.0 joins the desktop app and the web gateway into one system:

- **The Hub** is the M07 web gateway, extended in place. It runs in one container on your own
  server, and it now has an identity, device pairing and a machine registry.
- **Desktops** (Linux and Windows) can link to the Hub through a new program,
  `herdr-rea-connector`, which ships inside the desktop packages. It dials out to the Hub, so
  nothing listens on the desktop. It stays off until you pair the desktop.
- **The web app**, served by the Hub, shows the spaces, terminals and agents of every linked
  machine.

Each piece still works on its own. A desktop without a Hub works as before, and a Hub can be used
without any paired desktop: desktop connections are off by default. On the Hub, some Files and
Git actions changed (sections 6.4 and 6.5).

What you get, and how far each part was verified (statuses from
[s19/gates.json](evidence/m08/s19/gates.json); cited):

| Area | What it does | Gate: status |
|---|---|---|
| Hub sign-in | Step-up sign-in for sensitive actions; correct client addresses behind a trusted proxy; device keys refused on the browser APIs | 4: PASS |
| Pairing | Settings → Ecosystem on the desktop: enter the Hub's address and the code it shows, compare the fingerprint, and the owner approves | Linux 6: PARTIAL; Windows 5: PARTIAL (CI runner only) |
| Device keys | Kept in Secret Service (Linux) or Credential Manager (Windows) | 7: PARTIAL |
| Revocation | Revoking a device cuts its link; its terminals keep running | 8: PASS |
| Machines | One registry for the Hub's own machine, its SSH machines and paired desktops, with import, duplicates and review | 9, 10: PASS |
| Spaces, tabs and panes | Names sync both ways; new tabs and splits from the web appear on the desktop | 12: PASS; 11, 13: PARTIAL |
| Live terminals | A desktop's terminal in the browser, same process, no restart | Linux 15: PARTIAL; Windows 14: PARTIAL; web to desktop 16: PARTIAL |
| One controller at a time | Other clients watch; "Take control" moves input in place | 17: PARTIAL |
| Agents and Needs You | Agent status from every machine; an inbox of agents that need you | 18, 19: PASS |
| Shared settings | Theme and other allowed preferences sync, with conflicts shown | 20: PASS |
| Offline and no replay | Clients and desktops recover after cuts; nothing typed is replayed | 21, 22: PARTIAL |
| Files and Git | On the machine that owns the files, within the folders you share | 23: PARTIAL |
| Web design, phones, tablets | Pages rebuilt from the FigCraft frames; phone and tablet layouts | 24, 25: PARTIAL |
| Standalone desktop | Unchanged when no Hub is used | 26: PARTIAL |
| Upgrade and rollback | Database migration with automatic backup; tested rollback to 0.7.0 | 27: PASS |

PARTIAL mostly means one of three things: the part needs Windows hardware or a real phone; it
needs the person; or one sub-case has not run. Each gate's reasons are in
[s19/gates.json](evidence/m08/s19/gates.json) and in [MILESTONE-08-PLAN.md](MILESTONE-08-PLAN.md).

The desktop's release notes are the `[0.8.0] - 2026-11-28` entry in
[CHANGELOG.md](../CHANGELOG.md). It has 4 "New" items and no spotlight marker, so What's new does
not open by itself ([s19/release/versions.json](evidence/m08/s19/release/versions.json); cited).
Check its date and wording before release.

## 2. Components and versions

The bump was made in S19 and is not committed
([s19/release/versions.json](evidence/m08/s19/release/versions.json); cited).

| Component | Ships as | Before → 0.8.0 |
|---|---|---|
| Desktop app `herdr-app` | Linux DEB and TAR.GZ; Windows MSI and ZIP | 0.6.0 → 0.8.0 |
| Desktop connector `herdr-rea-connector` | inside every desktop package, beside the app | new; 0.8.0 (unchanged by the bump) |
| Hub `herdr-rea-gateway` | container image `herdr-rea-gateway:0.8.0-uid<UID>`, built on your server | 0.7.0 → 0.8.0 |
| Web app `herdr-rea-web` | inside the Hub image | 0.7.0 → 0.8.0 |
| `rea-protocol` | a library inside the Hub and the connector | new; 0.8.0 |
| herdr-core | bundled with the desktop packages | 0.1.22, unchanged |

The lock files changed by one line each. No version string in `src/` was edited, because the
desktop reads its version from `Cargo.toml`
([s19/release/versions.json](evidence/m08/s19/release/versions.json); cited).

**What was published before.** v0.5.0 (Windows) is the latest published release, and v0.6.0 is
a draft (`gh release list`, newly executed by this document at 17:48:49). 0.7.0 was never tagged:
the only tags are v0.3.0 to v0.6.0 ([s19/gates.json](evidence/m08/s19/gates.json) command c4,
17:40:02–17:40:05; cited). The Hub 0.7.0 in use is the live CasaOS tile's image, built on that server
([s19/release/image.json](evidence/m08/s19/release/image.json); cited).

### Fixes made in S19 that 0.8.0 will carry once committed

| Id | What was wrong | Fix (uncommitted) | Evidence (cited) |
|---|---|---|---|
| S19-PERF-1 | After a Hub restart, the Machines API and every client said a desktop was online 0.44 s in, before its link was back; a desktop that never came back stayed "online" | `gateway/src/main.rs` and `machines.rs`: connector desktops are set offline at Hub start until their link connects | [s19/performance/README.md](evidence/m08/s19/performance/README.md), [fixes.json](evidence/m08/s19/performance/fixes.json) |
| S19-PERF-2 | For 123–267 ms, other browsers listed a split's new terminal as "Unplaced"; the layout shift made a click miss (most likely the CI Firefox failure at `m08-sync.spec.ts:72`) | `web/src/app/core/workspace-store.ts`: a terminal is listed as Unplaced only 1.5 s after it was first seen | same files |
| S19-SEC-1 | The Machines page said "Enforced" for a desktop that reports no lease support (threat TM-31); latent, because the shipped connector always reports support | `gateway/src/machines.rs` and `link.rs` | [s19/security/findings.json](evidence/m08/s19/security/findings.json) |
| S19-SEC-2 | A Hub unit test panicked on a Windows (CRLF) checkout | test only, in `gateway/src/api_v2.rs`; verified on Linux only | same file |
| Release review 1 | The first pre-release packages carried a test build of the app | `ci-linux.yml` now packages before the tests and checks the packaged app's checksum | [s19/release/review.json](evidence/m08/s19/release/review.json) |

The pre-release Hub image in section 3.2 contains **none** of these changes. It is `f6b4de8` plus
the version bump only ([s19/release/image.json](evidence/m08/s19/release/image.json); cited).

## 3. Artifacts and checksums

### 3.1 Linux desktop packages (pre-release build)

Built by the S19 release part, run 2, 17:18:27–17:19:03, from `f6b4de8` plus the uncommitted
bump ([s19/release/linux-artifacts.json](evidence/m08/s19/release/linux-artifacts.json);
cited). The files are in `.tools/m08/s19-release/out/` and are not committed.

| File | Bytes | SHA-256 |
|---|---|---|
| `HerdrREA-0.8.0-linux-x86_64.deb` | 32,577,870 | `469bd378c1d7e9a9353935005201d22d9a883844ded66fb24e55e5f0aa76f43e` |
| `HerdrREA-0.8.0-linux-x86_64.tar.gz` | 47,547,607 | `49f79bbb1cfd0c295b05767c66ec3155ea650ddc7c20bbacc9b1039e2fcaa1d1` |
| `HerdrREA-0.8.0-linux-x86_64.manifest.json` | 4,002 | `0843c12ff3db3f113b34d5e4f23348fc901b2fef5905799954a5eeb1026f1b0e` |
| `SHA256SUMS.txt` | 307 | lists the three files above |

Inside the packages (from the manifest; newly read by this document at 17:48:45):

| Binary | Version | SHA-256 |
|---|---|---|
| `herdr-rea` (the desktop app, release build) | herdr-app 0.8.0 (Herdr REA) | `ce6d7dd10ae90c197ae0cdde057e7b09cdd66c6051d70502bc0bc6f1ef45fb85` (99,580,680 bytes) |
| `herdr-rea-connector` (mode 0755) | 0.8.0, protocol `rea-connector.v1` | `991c7dd96e6f04d7831e0ec273507f50d4fc6f680ed87cb9e482d55db470852f` (15,074,136 bytes) |
| herdr-core | 0.1.22 | `b8a6ed378e1c8be04452aa23cf12ddec87f1479627d6b4f9ed7ab65abe8f619f` |

What was checked:

- **Cited** ([s19/release/linux-artifacts.json](evidence/m08/s19/release/linux-artifacts.json)):
  13 checks with exit code 0. They covered `sha256sum -c`, the DEB's info and contents, the
  three connector checks from `ci-linux`, and a manifest check: 31 files, 0 mismatches in the
  tar or the deb, `same_version_as_app` true. A new check confirmed that the packaged app is the
  release build. The DEB says `herdr-rea 0.8.0 amd64`.
- **Newly executed (this document)**, 17:48:41: `sha256sum -c SHA256SUMS.txt` in the output
  folder printed OK for all 3 files, exit 0. The manifest says `source_commit` `f6b4de8`,
  `source_dirty` true, `signed` false and `runtime_acceptance` `NOT_RUN`.
- **Not done:** the install test of the 0.8.0 DEB in a clean `ubuntu:24.04` container. It was
  last done for 0.6.0 ([LINUX-INSTALLATION.md](LINUX-INSTALLATION.md)).

**Do not use these superseded files.** Run 1's packages (tar.gz `2f8a3a8d…`, deb `2c3f51e4…`,
manifest `da57618a…`) shipped a test build of the app (`26854395…`). They are kept in
`.tools/m08/s19-release/superseded-run1-out` with a `SUPERSEDED.txt` note
([s19/release/summary.json](evidence/m08/s19/release/summary.json); cited).

### 3.2 Hub image (pre-release tag, never for the live tile)

| | Value |
|---|---|
| Tag | `herdr-rea-gateway:0.8.0-s19-uid1000` |
| Image id | `sha256:7bd94c76fe88e6942ece351ecfb1eef2446f4f4c5a307724ade20fff671f9272` |
| Size | 325,325,640 bytes; user `rea`; created 2026-11-28T11:30:49Z |
| Labels | version 0.8.0; revision `f6b4de8`; plus a note that the only uncommitted change is the version bump |
| Reports | `herdr-rea-gateway 0.8.0` |

Source: [s19/release/image.json](evidence/m08/s19/release/image.json) (built 16:56:12–17:00:56,
retagged 17:19:52; cited). **Newly executed (this document)**, 17:48:45: `docker image inspect`
shows this tag with the id above, version 0.8.0 and revision `f6b4de8`, and shows that no
`herdr-rea-gateway:0.8.0-uid1000` exists yet (exit 1). That is intended. The release tag must
come from the release commit (runbook step 1), and with `pull_policy: never` a skipped step 1
fails loudly instead of silently starting this image.

### 3.3 Windows MSI and ZIP: not built

The MSI and ZIP come only from `release-windows.yml`. That workflow is started by hand and also
creates a draft GitHub release, so it needs approval. It has run once, for v0.6.0 (run
45485693819, artifact `herdr-rea-0.6.0-windows-x64`, 56,572,491 bytes). Dispatched with
`version=0.8.0` at the release commit, it will produce `HerdrREA-0.8.0-x64.msi`,
`HerdrREA-0.8.0-x64.zip`, `SHA256SUMS.txt` and `build-manifest.json`, with
`herdr-rea-connector.exe` beside `herdr-rea.exe`
([s19/release/ci.json](evidence/m08/s19/release/ci.json); cited).

### 3.4 What CI built on `f6b4de8`

All five workflows succeeded on `f6b4de8`: security-check 46117738428, ci-connector
46117738375, ci-web 46117738327, ci-linux 46117738364 and ci-windows 46117738352
([s19/release/ci.json](evidence/m08/s19/release/ci.json); cited). ci-linux's artifact
`herdr-rea-linux-x86_64` (80,148,557 bytes) predates the bump, so it holds 0.6.0-numbered
packages. That is inferred from `Cargo.toml` at `f6b4de8`; the artifact was not downloaded. Those
packages were built after `cargo test --release` (`ci-linux.yml` at `f6b4de8` runs the headless
tests before packaging), the order that release review finding 1 found to package the
test-feature app (section 2), so they are not usable as release packages either. No CI run has seen
the 0.8.0 tree yet.

### 3.5 Final release checksums (to fill in at the release commit)

| File | SHA-256 | Built from |
|---|---|---|
| `HerdrREA-0.8.0-x64.msi` | — | — |
| `HerdrREA-0.8.0-x64.zip` | — | — |
| `HerdrREA-0.8.0-linux-x86_64.deb` | — | — |
| `HerdrREA-0.8.0-linux-x86_64.tar.gz` | — | — |
| `herdr-rea-gateway:0.8.0-uid1000` (image id) | — | — |

## 4. Upgrade path

**Order.** Upgrade the Hub first. Desktops can be upgraded at any time: their connector does
nothing until you pair them. Desktop connections stay off on the Hub after the upgrade, and
turning them on is a separate decision ([MIGRATION-GUIDE.md](MIGRATION-GUIDE.md), "Before you
start").

### 4.1 What changes on the Hub (0.7.0 → 0.8.0)

From [MIGRATION-GUIDE.md](MIGRATION-GUIDE.md) "What changes":

- `gateway.db` moves from schema 1 to schema 2. Owner, password, sessions and audit rows are
  kept.
- At the first start, 0.8.0 copies the old database to `backups/gateway-v1-<UTC time>.db` and
  checks that copy before migrating in one transaction. If the copy fails its check, the Hub
  stops and changes nothing. The start log names the copy and its SHA-256.
- A new `hub.key` (the Hub's identity, 0600) appears in the data folder. **Treat it as
  sensitive.** Whoever has it can pose as your Hub. Backups made from now on include it.
- 0.7.0 refuses a schema-2 database and changes nothing. A rollback therefore always restores a
  schema-1 copy first.

### 4.2 Self-hosted Compose

Follow [MIGRATION-GUIDE.md → Self-hosted Compose](MIGRATION-GUIDE.md#self-hosted-compose):
`./backup.sh --workspace`, compare `.env` with `.env.example` (`REA_PROJECT` is now required),
`./install.sh`, `./healthcheck.sh`, check `/api/v2/hub`, then `./backup.sh` again. Rollback:
[Rolling back (self-host)](MIGRATION-GUIDE.md#rolling-back-self-host).

### 4.3 The live CasaOS tile: person-gated runbook

The full runbook is
[MIGRATION-GUIDE.md → Upgrade runbook — needs the person's approval](MIGRATION-GUIDE.md#upgrade-runbook--needs-the-persons-approval),
and its way back is
[Rollback runbook (CasaOS)](MIGRATION-GUIDE.md#rollback-runbook-casaos--also-needs-the-persons-approval).
**Nothing from step 3 on may run without the person's explicit approval, given at the time.** The
tile is offline for about a minute plus the time of the cold copy, and terminals running inside
the container end; nothing is re-run.

| Step | What happens | Touches the live tile |
|---|---|---|
| 1 | Build `herdr-rea-gateway:0.8.0-uid1000` from the release commit; check `--version` and the revision label | no |
| 2 | Check the subnet `172.31.92.0/24` is free; run the drill on the new image with `REA_DRILL_EXPECT_VERSION=0.8.0`, then **ask for approval** | no |
| 3 | Online backup with the workspace, a copy of the live deployment file, then stop the tile and make a cold copy of `/DATA/AppData/herdr-rea` | yes |
| 4 | Apply `deployment/casaos/docker-compose.yml`; the database migrates on first start | yes |
| 5 | Checks: image and health, network gateway `172.31.92.1`, the migration line, `/api/v2/hub` with connections off, the device routes answer 404, and Sessions shows your real address | read only |
| 6 | First 0.8.0 backup (with `hub.key`) | yes |
| 7 | After a few days: remove the old network, delete the cold copy once a newer backup exists, keep the 0.7.0 image | yes |

Two extra checks before approving step 3:

- **The release image does not exist yet** (section 3.2). Step 1 must build it.
- **Changes (Git) roots.** In 0.8.0 a Changes root must be the repository's top level itself;
  otherwise it answers "not a git repository". Nobody has checked whether the production
  `REA_GW_ROOTS` entries qualify. That check is read-only and must happen inside the Hub's
  environment ([open-items.md](evidence/m08/open-items.md) row 27 (j)).

At the time of the S19 release part, the live container still ran `herdr-rea-gateway:0.7.0-uid1000`,
started 2026-11-24T22:25:47Z, untouched. The rollback images 0.7.0-uid1000 (`4eb541d3…`) and
0.7.0-uid1000-prev (`13536add…`) are unchanged
([s19/release/image.json](evidence/m08/s19/release/image.json); cited).

### 4.4 What the upgrade drill showed

The drill runs every runbook step in a throwaway Compose project on `127.0.0.1:18792`. It uses
a copied fixture database, never live data. S19 ran it on the pre-release image (cited):

| Shape | S19 review re-run | S19 first run | S18 (0.8.0-dev image) |
|---|---|---|---|
| CasaOS | 44 PASS, 0 FAIL, 1 NOTE (17:21:21–17:21:39) | 44 PASS, 0 FAIL, 1 NOTE (17:01:19–17:01:40) | 43 PASS, 2 NOTE |
| Self-host (with Caddy) | 42 PASS, 0 FAIL, 1 NOTE (17:21:39–17:21:59) | 42 PASS, 0 FAIL, 1 NOTE (17:01:56–17:02:16) | 41 PASS, 2 NOTE |

Sources: [s19/release/rerun/drill-casaos.json](evidence/m08/s19/release/rerun/drill-casaos.json),
[rerun/drill-selfhost.json](evidence/m08/s19/release/rerun/drill-selfhost.json),
[s19/release/summary.json](evidence/m08/s19/release/summary.json),
[s18/summary.json](evidence/m08/s18/summary.json).

- The S18 NOTE on the version the new image reports (0.7.0 then) is now a check, and it passed in
  both shapes (0.8.0). The step count is unchanged at 45 (casaos).
- The rollback steps passed: the v1 backup was restored byte for byte, then 0.7.0 ran on it, then
  the older `-prev` image on the same data, then 0.7.0 under the new deployment file.
- The offline script test (`scripts-test`) gave 32 PASS, 0 FAIL
  ([s19/release/rerun/scripts-test.json](evidence/m08/s19/release/rerun/scripts-test.json)).
- **To repeat** on the release image at the release commit (runbook step 2).

### 4.5 Desktops

- **Linux:** `sudo apt install ./HerdrREA-0.8.0-linux-x86_64.deb` upgrades in place and keeps
  your settings ([LINUX-INSTALLATION.md](LINUX-INSTALLATION.md)). The connector is installed at
  `/opt/herdr-rea/herdr-rea-connector`. The upgrade from 0.6.0 to 0.8.0 has not been tested.
- **Windows:** the MSI is not built yet (section 3.3). Before uninstalling, turn off "Keep remote
  access after sign-in" in Settings → Ecosystem (or run
  `herdr-rea-connector.exe autostart disable`) and stop the connector
  (`herdr-rea-connector.exe stop`; terminals keep running). Source: the README text in
  `packaging/windows/build-msi.ps1`.
- Without pairing, nothing changes for remote access: the connector stays off.

## 5. Compatibility

**Rule: the connector and the Hub ship together.** Release the desktop packages (with their
connector) and the Hub image from the same commit, and upgrade both. Builds from different
points of M08 development do not work together, because S13 and S14 added messages and fields
that older builds refuse
([contract-amendments.md](evidence/m08/contract-amendments.md) "S14 narrowing review";
[open-items.md](evidence/m08/open-items.md) row 27 (g)). The packaging guards help keep them
matched:
- The Linux manifest records `same_version_as_app` (true for these packages).
- `build-msi.ps1` refuses a connector whose version differs from `connector/Cargo.toml`.

| Combination | Result | Source |
|---|---|---|
| 0.8.0 desktop, no Hub | Works as before; the connector stays off until paired | [CHANGELOG.md](../CHANGELOG.md) 0.8.0; the test that standalone attach requests are byte-identical to 0.6.0 passed in ci-linux and ci-windows on `f6b4de8` ([s19/gates.json](evidence/m08/s19/gates.json) gate 26, cited). The M06 GUI suite has not run on the M08 tree (gate 26 PARTIAL) |
| 0.8.0 desktop + 0.8.0 Hub | The supported pair (`rea-connector.v1`) | [SYNC-PROTOCOL.md](SYNC-PROTOCOL.md) |
| 0.8.0 desktop + 0.7.0 Hub | No link: 0.7.0 has no `/api/v2` and no connector link | [MIGRATION-GUIDE.md](MIGRATION-GUIDE.md) rollback check; [contract-amendments.md](evidence/m08/contract-amendments.md) |
| 0.8.0 connector + a Hub from an earlier M08 build | The link does not come up: the older Hub refuses the new policy fields (`git_write`, `read_only`), and it cannot read the `protected_path` error | [open-items.md](evidence/m08/open-items.md) 27 (g) |
| Connector from before the S14 narrowing + 0.8.0 Hub | Not supported: that connector's own policy still allows dotfile writes and commits. The Hub shows commits off and refuses protected paths before sending | [contract-amendments.md](evidence/m08/contract-amendments.md) "S14 narrowing" |
| A desktop whose hello reports no lease support (an app older than 0.8.0) | It does not take part in the controller lease, so the Hub shows **"Shared input"** instead of claiming that one controller is enforced | [ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md) row 31; S19-SEC-1 |
| herdr-core other than generation 1, or older than 0.1.22 | Refused; the connector reports `update_needed` (close 4426) | [SYNC-PROTOCOL.md](SYNC-PROTOCOL.md) |
| Web app and Hub | Ship in the same image; the 0.8.0 web app needs the 0.8.0 Hub (no fallback to `/api/v1`) | [open-items.md](evidence/m08/open-items.md) 27 (g) |
| M07 browser clients and scripts on `/api/v1` | Still served. v1 and v2 clients share one lease, so they cannot both control a terminal. A second v1 client opening the same terminal under another name now watches instead of controlling. Some v1 answers changed (section 6.5) | [SYNC-PROTOCOL.md](SYNC-PROTOCOL.md) "rea-terminal.v1 compatibility" |
| 0.8.0 database opened by 0.7.0 | Refused, unchanged; roll back by restoring the schema-1 copy | [MIGRATION-GUIDE.md](MIGRATION-GUIDE.md) |
| A 0.8.0 backup without `hub.key` | `restore.sh` refuses it | [MIGRATION-GUIDE.md](MIGRATION-GUIDE.md) |
| The Hub on Windows | Not shipped: the Hub ships for Linux only. Its Windows unit-test step is informational; on `f6b4de8` 5 tests failed there, 1 is fixed (S19-SEC-2) and 4 are not | [s19/security/findings.json](evidence/m08/s19/security/findings.json) |

## 6. New and changed settings

**Newly executed (this document)**, 17:49:47: the Hub reads 19 `REA_GW_*`/`REA_HUB_*` settings in
`gateway/src`. The M07 branch (`origin/feature/m07-web-gateway`, `0918a49`) read 14. Five are
new and none were removed: `REA_HUB_CONNECTORS`, `REA_HUB_NAME`, `REA_GW_TRUSTED_PROXIES`,
`REA_GW_CLIENT_IP_HEADER` and `REA_GW_GIT_WRITE`.

### 6.1 Hub settings

Meanings come from [MIGRATION-GUIDE.md → New settings](MIGRATION-GUIDE.md#new-settings).
Self-host defaults come from `deployment/self-host/compose.yaml` and `.env.example`. Tile values
come from `deployment/casaos/docker-compose.yml`.

| Setting | Self-host default | CasaOS tile | What it does |
|---|---|---|---|
| `REA_HUB_CONNECTORS` | `0` | `"0"` | `1` lets the owner turn desktop connections on in Settings; both are needed. While off, the device routes answer 404. Keep `0` unless you pair desktops |
| `REA_HUB_NAME` | empty | `Herdr REA Hub` | The Hub's name on paired desktops (1–64 characters). Empty keeps the stored name; on the first start that is the container's host name |
| `REA_GW_TRUSTED_PROXIES` | empty | `172.31.92.1/32` | The proxies (CIDRs) allowed to report the visitor's address. Empty trusts no one |
| `REA_GW_CLIENT_IP_HEADER` | `x-forwarded-for` | `cf-connecting-ip` | The header those proxies set. Use `cf-connecting-ip` only with Cloudflare in front |
| `REA_GW_GIT_WRITE` | empty | `""` | Git writes on Hub-owned machines (section 6.2) |
| `REA_GW_LOG_SETUP_TOKEN` (changed value) | `0` | `"0"` (was `"1"` in the 0.7.0 file) | The owner exists on the tile, so the setup token is no longer printed. A fresh install sets `1` until the owner is created, then `0` again |
| `REA_PROJECT` (self-host Compose) | `herdr-rea`; **required** | — | The Compose project name. Keep the name 0.7.0 used, or the old volumes are not found |
| `REA_VERSION` (self-host Compose) | `0.8.0` | — | The image tag; set `0.7.0` in `.env` for a rollback |

Also new on the tile: its own network `hub`, with subnet `172.31.92.0/24` and gateway
`172.31.92.1`. Keep the subnet, the gateway and `REA_GW_TRUSTED_PROXIES` together.

**Why the client address settings matter.** Sign-in limits, Sessions and the audit log use the
client address. Without a trusted proxy, everyone behind the tunnel shares one address, so five
failed sign-ins from anyone lock everyone out for ten minutes. **Accepted risk (proposed AR-7, not
signed):** every other local account and host-network container on the Hub's server that connects
to `127.0.0.1:8792` also arrives from `172.31.92.1` and can choose its reported address. Only the
global limit (30 failures in 10 minutes) still applies to them
([MIGRATION-GUIDE.md](MIGRATION-GUIDE.md#new-settings);
[ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md)).

### 6.2 `REA_GW_GIT_WRITE`

- **Off by default.** On the Hub's own machine and its SSH machines, Git is read-only: status and
  diffs work, while stage, unstage and commit answer `403 capability_disabled`. This holds on the
  old `/api/v1/git/stage|commit` routes too.
- **To turn commits on**, set a comma list: `@hub` for the Hub's own machine, plus any SSH alias
  (for example `@hub,nas`). On CasaOS use the app's settings; for self-host use `.env`. Then
  restart the Hub, because the setting is read at start-up.
- **A commit runs the repository's own hooks** on that machine. A signing setup that needs a
  prompt fails or times out.
- **Owner decision, 2026-11-28:** Git writes on the live Hub stay off for 0.8.0. The CasaOS file
  sets the value empty, and so does the self-host default.
- **Desktops decide for themselves.** A paired desktop's Git writes need its own "Git: commits and
  branches" switch (`git_write`, off by default). The Hub does not send a Git write to a desktop
  that reports it off.

Sources: [MIGRATION-GUIDE.md → Upgrading to 0.8.0: Files and Git](MIGRATION-GUIDE.md#upgrading-to-080-files-and-git);
[contract-amendments.md](evidence/m08/contract-amendments.md) "S14 narrowing review (2026-11-28)";
[open-items.md](evidence/m08/open-items.md) 27 (h).

### 6.3 Desktop settings (Settings → Ecosystem)

After pairing, each desktop keeps its own `policy.json`. The Hub only displays what the desktop
reports; the desktop checks every operation against its local file
([DESKTOP-CONNECTOR.md](DESKTOP-CONNECTOR.md) "Local policy").

| Switch | Allows | Default |
|---|---|---|
| `view` | see spaces and terminals, watch terminals, agent status | on |
| `layout_edit` | change spaces, tabs and panes | on |
| `control` | type into terminals (take control) | off |
| `start` / `end` | start terminals (only under the chosen start folders) / end them | off |
| `files` | Files, only inside the folders you share | off |
| `git` | Git status and diffs inside those folders | off |
| `git_write` | stage, unstage, commit, add worktree (also needs `git`) | off |
| `agent_answer` | answer agents (also needs `control`) | off |
| Remote access | the local kill switch: off disconnects within 2 s | on after pairing |
| Keep remote access after sign-in | per-user autostart | off |

The page also says "Local programs on this computer can still type". Programs running as the
same user can type past the controller lease. That is accepted risk AR-2, not yet signed.

### 6.4 Files and Git behaviour changes

From [MIGRATION-GUIDE.md](MIGRATION-GUIDE.md#upgrading-to-080-files-and-git) (owner-approved
2026-11-28):

- **Dotfiles and dot-folders are read-only from the browser** on every machine. That includes
  `.env`, `.gitignore`, `.github/`, `.vscode/` and Windows short names such as `GITIGN~1`.
  Reading, previewing and downloading still work. Any change answers `422 protected_path`;
  make such changes on the machine itself.
- Git is read-only on Hub-owned machines unless `REA_GW_GIT_WRITE` names them (section 6.2).
- A submodule, or a folder holding one, is never staged from the browser. A submodule whose
  files changed but whose commit did not no longer shows in Changes.

### 6.5 Changes for `/api/v1` clients and scripts

From [open-items.md](evidence/m08/open-items.md) row 27 (j), which asks the release notes to list
them:

- `git/stage` takes paths literally.
- `files/change` refuses `.git`, `HEAD`, `commondir` and the workspace root.
- `files/change` also answers `422 protected_path` for a dotfile, a dot-folder, `git~1` or a
  short name anywhere in the path. It refuses a duplicate of a folder holding one, and any change
  on a machine whose `HOME` is unset.
- `files/list` now reports `truncated`.
- A Changes root must be the repository's top level. A root inside a larger repository, or a
  `.git` symlink, answers "not a git repository".
- `git/stage` and `git/commit` answer `403 capability_disabled` unless `REA_GW_GIT_WRITE` names
  the machine. Staging a submodule answers `422 refused`.
- `POST /api/v1/terminals` refuses an unknown agent, a leading `-`, control characters, more than
  4 KiB, and a one-word task for an agent without a task flag. Each refusal is audited as
  `terminal_start_refused`.
- For a Hub-SSH alias held for review, the v1 start and write routes answer
  `409 pending_review|identity_conflict`. The v1 write routes are audited.

### 6.6 Test and drill settings

The drill gained `REA_DRILL_SLICE`, `REA_DRILL_BASE`, `REA_DRILL_EVID`,
`REA_DRILL_EXPECT_VERSION` and `REA_DRILL_OVERWRITE`. They are for development runs only and do
not affect the product ([MIGRATION-GUIDE.md → The upgrade drill](MIGRATION-GUIDE.md#the-upgrade-drill)).

## 7. How 0.8.0 was checked

All results in this section are cited. None was run again for this document. Where a run used
the S19 working tree, that tree is `f6b4de8` plus the uncommitted S19 changes. The gate caveats
apply: the suites must be run again at the release commit
([s19/gates.json](evidence/m08/s19/gates.json) "caveats_on_pass").

**Builds and unit tests at 0.8.0** ([s19/release/tests.json](evidence/m08/s19/release/tests.json),
16:34:56–16:48:39; desktop suite in
[s19/release/linux-artifacts.json](evidence/m08/s19/release/linux-artifacts.json), run 1):

| Suite | Result |
|---|---|
| `rea-protocol` (default / all features) | 145 passed / 161 passed, 1 ignored |
| Hub `cargo test` | 208 passed, 0 failed |
| Web unit tests (`ng test`) | 129 passed in 18 files; production build ok |
| Connector (default / `test-adapters`) | 210 passed, 4 ignored / 216 passed, 4 ignored |
| clippy (protocol, Hub, connector both feature sets) | 0 warnings |
| `test_linux_packaging.py` | 6 ran, OK, 1 skipped (Windows only) |
| Desktop headless suite | 617 passed, 5 failed (the 5 known upstream GPUI tests, allow-listed), 3 ignored |

**CI on `f6b4de8`.** **Newly executed (this document)**, 17:48:49–17:48:50:
`gh pr checks 62` showed 8 of 8 checks passing, and PR #62 is still a draft at `f6b4de8`. The
five run ids are in section 3.4. CI has not yet run on the 0.8.0 tree or the S19 changes.

**Security pass (gate 28: PARTIAL).** From
[s19/security/tm-results.json](evidence/m08/s19/security/tm-results.json) and
[findings.json](evidence/m08/s19/security/findings.json). The official run was 13:11:24–13:50:31
and the review round 14:10:02–14:19:39.

- Of the 31 threat rows:
  - 16 PASS (TM-08 with a flaky history; TM-17 re-evaluated after review, when its desktop decode
    test was found in the release part's own desktop run)
  - 13 PARTIAL (open parts need Windows, the person, or an untested sub-case)
  - 2 accepted risks without sign-off (TM-03/AR-1, TM-30/AR-2)
- `m08-security.mjs`: 35 PASS, 1 OBSERVED (TM-30, as AR-2 describes), 1 INFO, 0 FAIL.
- `m08-connector.mjs`: 53/1 in the official run, then 54/0 in all 6 later runs. Those 6 runs used a
  relaxed TM-08 check (`started` instead of `running`); under the original check, one of them
  (review run 4) would have failed too. The failure was most likely a race in the test itself,
  which review run 4 showed; that cause is inferred, not proven, and gate 9's PASS rests on it.

**Performance (full scale; the 5 s reconnection target missed in two cases: after a 10 s outage in
every full run, and after a Hub restart once the connector's backoff had grown, at smoke scale;
section 8, issues 3 and 4).** From
[s19/performance/README.md](evidence/m08/s19/performance/README.md), run full-run-review,
16:09:46–16:21:18:
- Setup: 3 clients, 2 sandbox desktops plus the Hub core, 20 terminals (14 fake agents),
  50 MiB of output, and network cuts.
- Peak load 4.60; MemAvailable never below 12,204 MiB.

| Measure | p50 / p95 / max (ms) |
|---|---|
| Agent status to every client, baseline (n=1254) | 3 / 9 / 109, none missing (target p95 ≤ 1 s) |
| Agent status during the 50 MiB burst (n=21) | 47 / 144 / 144, none missing |
| Keystroke echo, baseline (n=708) | 1 / 5 / 41 |
| 50 MiB burst | 19.9–29.6 MiB/s per watcher; every byte delivered |
| Desktop link reset (5 rounds): online / streams back | 1062 / 1202 / 1202 and 1527 / 1552 / 1594 |
| Browser path reset: sync caught up / streams back | 556 / 634 and 522 / 534 / 571 |
| Hub restart: Hub answered / links back | 447 / 930 and 1004 |
| 10 s outage: links back / streams back (from `up`) | 4846 and 4967 / 5532–5549: **misses the 5 s target** |
| Hub memory (RSS peak) | 42.2 MiB |

## 8. Known issues and limits

| # | Issue | Effect for you | Where tracked |
|---|---|---|---|
| 1 | Artifacts not built from a release commit | The packages and image in section 3 are pre-release only; gate 30 PARTIAL | [s19/release/summary.json](evidence/m08/s19/release/summary.json) |
| 2 | No 0.8.0 MSI or ZIP; no install test on real Windows; the 0.8.0 DEB not install-tested in a clean container; packages unsigned (`signed: false`) | Windows users have nothing to install yet | section 3; [s19/gates.json](evidence/m08/s19/gates.json) gate 30 |
| 3 | After a network outage, terminal streams in the browser wait out their retry delay | In the latest full run, links came back 4.8 and 5.0 s after the network did, and all streams after 5.5 s (target 5 s) | [s19/performance/README.md](evidence/m08/s19/performance/README.md) open item 1 |
| 4 | After a Hub restart, slow reconnect if the connector's retry delay has grown | In small-scale runs, links took 13.1–15.3 s and streams up to 30.2 s | same, open item 2 |
| 5 | The desktop window repaints continuously while an agent is "working" | About 0.6 of a core under software rendering (Xvfb; window 64 %, of which 61 % llvmpipe); 1 % when idle. Not measured on a real GPU | same, open item 3 |
| 6 | Unplaced terminals now appear 1.5 s later (S19-PERF-2) | Deliberate; it removes a flash that made clicks miss | [s19/performance/fixes.json](evidence/m08/s19/performance/fixes.json) |
| 7 | CI Firefox failed once at `m08-sync.spec.ts:72` (1 of 6 recorded runs) | Most likely fixed by S19-PERF-2; confirm in CI Firefox after the push | [s19/performance/ci-firefox-m08-sync.json](evidence/m08/s19/performance/ci-firefox-m08-sync.json) |
| 8 | After a Hub restart, a desktop's lease status uses its app version until its first hello | The desktop is offline in that window | [s19/security/findings.json](evidence/m08/s19/security/findings.json) S19-SEC-1 |
| 9 | Real coding agents get "Open terminal" and "Mark seen" only. Approve/Deny need a verified adapter, and the release ships none | Answer agents in their terminal | [ARCHITECTURE-DECISIONS.md](ARCHITECTURE-DECISIONS.md) ADR-18; [open-items.md](evidence/m08/open-items.md) 22 (e) |
| 10 | On a Hub-owned machine, an agent that is not installed is not refused before start | The shell says "command not found" | [open-items.md](evidence/m08/open-items.md) 23 (lead decision) |
| 11 | Git from the browser runs the repository's hooks. With Files and Git both on, a program the repository's config takes from a work-tree path without a dot can be replaced through Files | Keep `git_write` and Files narrow; lead decisions pending | [open-items.md](evidence/m08/open-items.md) 27 (h), (k) |
| 12 | Production Changes roots not checked against the new top-level rule | A root that does not qualify shows "not a git repository" after the upgrade | [open-items.md](evidence/m08/open-items.md) 27 (j) |
| 13 | M07 routes still mounted. `POST`/`DELETE /api/v1/machines` skip step-up and host-key confirmation. The v1 files/git routes take no `op_id`. Owner-added SSH machines are reviewed at once | The web no longer calls these routes; lead decisions pending | [open-items.md](evidence/m08/open-items.md) 26 (f), (g), 27 (f) |
| 14 | The image sets no explicit `StrictHostKeyChecking yes` | OpenSSH's default still refuses unknown and changed keys without a terminal | [open-items.md](evidence/m08/open-items.md) 26 (c) |
| 15 | Desktop rough edges | A spurious "Layout changed elsewhere" toast (2 of 4 web placements); Esc in the Machines rename may close Settings; a desktop settings rewrite right after a sync shows as a conflict; desktop typing after a take not verified under Xvfb | [open-items.md](evidence/m08/open-items.md) 18, 19, 21, 25 (a) |
| 16 | Programs running as the same user can type past the controller lease | Shown in the UI; accepted risk AR-2 (TM-30 observed) | [ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md) |
| 17 | Accepted risks AR-1 to AR-6 not signed; AR-7 proposed but not in the table | Needs the person's sign-off | [ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md); [s19/gates.json](evidence/m08/s19/gates.json) gate 28 |
| 18 | Windows coverage is from the CI runner only. The Windows Files cases (junctions, ADS, `CON`, `\\?\`, Recycle Bin) are not written, and 4 Hub unit tests fail on Windows (Hub ships Linux only) | Windows pairing and terminals need a real-PC check | [open-items.md](evidence/m08/open-items.md) 27 (a); [s19/security/findings.json](evidence/m08/s19/security/findings.json) |
| 19 | Phones and tablets tested in emulation only (Chrome, Firefox, WebKit) | Real Android, iPhone Safari and installed PWA not checked | [s19/gates.json](evidence/m08/s19/gates.json) gate 25; [open-items.md](evidence/m08/open-items.md) 16 |
| 20 | Pairing through Cloudflare Access needs a choice of method | Desktop connections stay off on the tile until decided | [MIGRATION-GUIDE.md](MIGRATION-GUIDE.md#pairing-through-cloudflare-access); [open-items.md](evidence/m08/open-items.md) 8 |
| 21 | CI does not run the agent-answer paths. Several M08 browser specs skip in CI, and the new `m08-security.spec.ts` has not run in CI yet | Those paths are covered by local runs only | [open-items.md](evidence/m08/open-items.md) 24; [s19/security/findings.json](evidence/m08/s19/security/findings.json) |
| 22 | The desktop `Cargo.lock` has 19 reported advisories (a CI warning); its fix branch is uncommitted and not pushed | Part of gate 1 (BLOCKED) | [s19/gates.json](evidence/m08/s19/gates.json) gate 1 |
| 23 | The v0.6.0 Linux set (`release/v0.6.0/linux`, built from `b787985`) may hold the test-feature app. Its `herdr-rea` (`db05e48b…`) has the test-only symbol `VisualTestContext::simulate_close`, like the superseded run-1 test build (`26854395…`); the 0.8.0 release build (`ce6d7dd1…`) does not. That it is a test build is an inference | Before the person is asked to publish v0.6.0 (gate 1), the lead compares it with a clean release build of `b787985` (the app-is-release-build check) and repackages if they differ. The ci-linux 0.6.0 packages on `f6b4de8` were built in the same order | `strings` check after review, newly executed 18:17:26–18:17:34 ([s19/reports/review.json](evidence/m08/s19/reports/review.json)); [s19/release/review.json](evidence/m08/s19/release/review.json) finding 1 |

## 9. Before 0.8.0 can be published

| Step | Who |
|---|---|
| Commit the 0.8.0 bump and the S19 changes; check the CHANGELOG 0.8.0 date and wording | lead |
| Push, then confirm all five workflows on the release commit, including the reordered `ci-linux` and CI Firefox (`m08-sync`) | lead |
| Rebuild the DEB and TAR.GZ at the release commit and fill in section 3.5 | lead |
| Build `herdr-rea-gateway:0.8.0-uid1000` at the release commit and run both drill shapes with `REA_DRILL_EXPECT_VERSION=0.8.0` (runbook steps 1–2) | lead |
| Dispatch `release-windows.yml` with `version=0.8.0` at the release commit (it creates a draft release) | lead, with the person's approval |
| Install and uninstall the MSI on a real Windows PC; pair a Windows desktop through the GUI | person |
| Check on a real phone and tablet; sign off AR-1 to AR-6 (and AR-7) | person |
| Before v0.6.0 is published: compare its Linux app with a clean release build of `b787985` and repackage if they differ (known issue 23) | lead |
| The M06/M07 release dependencies: v0.6.0 published, PR #2 merged, v0.7.0 tagged, the desktop dependency fix (gate 1) | person and lead |
| Publish the release | person |
| Upgrade the live tile (runbook steps 3–7) | person's approval, given at the time |

## 10. Sources

Cited evidence files and their own timestamps (all 2026-11-28, +05:30, unless noted):

| File | Its own timestamp |
|---|---|
| [s19/release/summary.json](evidence/m08/s19/release/summary.json) | written 17:25:46 |
| [s19/release/versions.json](evidence/m08/s19/release/versions.json) | `cargo update` 16:32:11–16:32:17 |
| [s19/release/tests.json](evidence/m08/s19/release/tests.json) | run 16:34:56–16:48:39 |
| [s19/release/linux-artifacts.json](evidence/m08/s19/release/linux-artifacts.json) | run 1 16:48:39–16:56:12; run 2 17:18:27–17:19:03 |
| [s19/release/image.json](evidence/m08/s19/release/image.json) | built 16:56:12–17:00:56; retagged 17:19:52 |
| [s19/release/rerun/](evidence/m08/s19/release/rerun/) drill and scripts-test | 17:21:07–17:21:59 |
| [s19/release/ci.json](evidence/m08/s19/release/ci.json) | gh queries 16:31:00–16:49:01 |
| [s19/release/review.json](evidence/m08/s19/release/review.json) | written 17:27:00 |
| [s19/security/tm-results.json](evidence/m08/s19/security/tm-results.json), [findings.json](evidence/m08/s19/security/findings.json) | runs 13:11:24–13:50:31 and 14:10:02–14:19:39; files 14:21:45 and 14:20:50 |
| [s19/performance/README.md](evidence/m08/s19/performance/README.md), [fixes.json](evidence/m08/s19/performance/fixes.json), [ci-firefox-m08-sync.json](evidence/m08/s19/performance/ci-firefox-m08-sync.json) | runs 14:49:30–16:24:42; files 16:27:09, 16:27:09, 16:13:15 |
| [s19/gates.json](evidence/m08/s19/gates.json) | written 17:45:40 |
| [s18/summary.json](evidence/m08/s18/summary.json) | written 2026-11-26T18:46:47 |
| [open-items.md](evidence/m08/open-items.md) | commit `f6b4de8`, 12:10:53 |
| [contract-amendments.md](evidence/m08/contract-amendments.md), [SYNC-PROTOCOL.md](SYNC-PROTOCOL.md), [DESKTOP-CONNECTOR.md](DESKTOP-CONNECTOR.md), `deployment/` | commit `92ecf24`, 08:36:22 |
| [MIGRATION-GUIDE.md](MIGRATION-GUIDE.md), [LINUX-INSTALLATION.md](LINUX-INSTALLATION.md), [CHANGELOG.md](../CHANGELOG.md) | uncommitted S19 edits, saved 17:22:40, 17:23:06, 16:32:37 |
| [ECOSYSTEM-SECURITY.md](ECOSYSTEM-SECURITY.md) | uncommitted S19 edit, saved 13:12:07 |
| [ARCHITECTURE-DECISIONS.md](ARCHITECTURE-DECISIONS.md) | commit `349c787`, 2026-11-27T02:49:58 |

Newly executed while writing this document (read-only, nothing heavy; details in
[s19/release-doc/checks.json](evidence/m08/s19/release-doc/checks.json)):

| Time | Command | Observed |
|---|---|---|
| 17:48:41 | `sha256sum -c SHA256SUMS.txt` in `.tools/m08/s19-release/out` | 3 of 3 OK, exit 0 |
| 17:48:45 | read the manifest; `docker image inspect` of the two 0.8.0 tags | manifest values as in section 3.1; `0.8.0-s19-uid1000` = `sha256:7bd94c76…`, revision `f6b4de8`; `0.8.0-uid1000` absent |
| 17:48:49–17:48:50 | `gh release list`; `gh pr checks 62`; `gh pr view 62` | v0.6.0 Draft, v0.5.0 Latest; 8 of 8 checks pass; PR #62 draft, open, head `f6b4de8` |
| 17:49:47 | compare the `REA_GW_*`/`REA_HUB_*` names in `gateway/src` with `origin/feature/m07-web-gateway` | 19 now, 14 before; 5 new, 0 removed |
| 18:17:26–18:17:34 (after review) | `strings` with `grep -E` for `TestAppContext`, `VisualTestContext` and `test_support` on the app extracted from the v0.6.0, run-1 and run-2 TAR.GZ (copies in the session scratchpad, deleted) | 1, 1 and 0 hits (known issue 23) |
