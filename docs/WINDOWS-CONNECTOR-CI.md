# Windows connector CI and packaging (M08 S17)

Since 2026-12-08 these are the `connector-linux` and `connector-windows` jobs of `.github/workflows/ci.yml`
([CI-CD-PIPELINE.md](CI-CD-PIPELINE.md)); "ci-connector" below means those jobs.

What `ci-connector.yml` runs, how the connector ships in the Windows and Linux packages, and what
is still open. Contract: design-final.json slice S17, [DESKTOP-CONNECTOR.md](DESKTOP-CONNECTOR.md)
"Packaging", ECOSYSTEM-SECURITY TM-rows on file confinement, device pairing and revocation.

## ci-connector.yml

Two jobs, both on GitHub-hosted runners. The workflow runs on every pull request (any push to a
PR branch), on pushes to main and on dispatch. The Linux job runs every time. The Windows job runs
**only on dispatch** until both patches under "Open" below are in the tree; without them it fails
for those reasons alone. Remove its `if:` when they have landed. Their logs are uploaded as artifacts named
`ci-connector-github-hosted-linux-runner` and `ci-connector-github-hosted-windows-runner`, with an
`ENVIRONMENT.txt` naming the runner image. These results come from CI runners only. Pairing from
the desktop on a logged-in Windows PC is a separate, manual check.

| Step | Linux (ubuntu-24.04) | Windows (windows-2022, pinned like ci-windows and release-windows) |
|---|---|---|
| herdr-core 0.1.22 | `.tar.gz` and `herdr-core`, SHA-256 pinned, as in ci-linux.yml | `.zip` `37cae9d6…` (release manifest) and `herdr-core.exe` `9ad0b288…` (as shipped since M02), copied to `hc.exe` |
| rea-protocol | `cargo test --locked`, then `--all-features` | same |
| connector | `cargo test --locked` | same, plus `connector/tests/windows.rs` (below); one known issue runs as a reported, non-blocking step |
| Hub | `cargo build --locked` (test fixture) | `cargo build --locked` (gateway.exe, **test only, never shipped**); its unit tests run reported, not blocking, with a 15-minute step limit (the known-issue step has 5) so a hang cannot skip the harness |
| end to end | `scripts/ci/connector-harness.mjs` | same harness, plus the Job-object phase |

### connector/tests/windows.rs (Windows only)

| Test | Checks |
|---|---|
| `credential_manager_round_trip` | pending → current (approval), next → current (rotation), another home sees nothing, the item read back with `CredReadW` under `herdr-rea-connector/<hub_id>/<home_tag>/<slot>` (local-machine persistence, user `herdr-rea-connector`; kept from 0.8.0), the cf-access slot, the 2560-byte limit, `delete_all` <!-- name-check: keep (kept keyring names) --> |
| `start_roots_are_canonical_and_case_insensitive` | stored roots are canonical, case-insensitive prefix check, component-wise (`RepoX` is not under `Repo`), missing, a file or outside give one answer |
| `junctions_cannot_leave_a_root` | `mklink /J` out of the root refused, a junction inside the root followed, a junction as a start root stored as its target |
| `directory_symlinks_cannot_leave_a_root` | same with a directory symlink, when the runner may create one |
| `alternate_data_streams_are_refused` | `file.txt:secret` (really written on NTFS), `::$DATA`, `::$INDEX_ALLOCATION`, an ADS start root |
| `device_names_are_refused` | `CON`, `nul`, `NUL.txt`, `con.txt`, `COM1`, `lpt1.log`, `CONIN$`, `com1 .log`, `LPT¹` as a component anywhere |
| `device_unc_and_verbatim_prefixes_are_refused` | `\\?\`, `\\.\`, `\\?\UNC\`, `\\localhost\C$`, `//localhost/C$`, `\??\`, trailing dot or space, drive-relative `C:x`, rooted `\x`, forward slashes after the drive, `..`; the plain spelling of the same folder is accepted |
| `autostart_writes_and_removes_its_own_hkcu_run_value` | `OpTermixConnector-<tag>` for a non-default home, the value read with `reg query`, the daemon it starts finds the value again, disable removes it |
| `the_default_homes_autostarted_daemon_finds_its_run_value` | ignored, known issue (below); fails if a `OpTermixConnector` value already exists (a fresh runner has none, so it leaked) |
| `the_daemon_holds_no_handle_of_its_caller` | `ensure-running` with piped stdout and stderr plus one more inheritable pipe end (a handle a caller leaked to it): all three reach their end within 5 s of its exit while the daemon it started still runs (it inherits `\\.\NUL` alone: `connector/src/detach.rs`); `stop` then ends the daemon. It checks `detach::spawn`'s handle list only: `detach::stdio_not_inherited` (the caller's std handles not inheritable, for the `hc` and `git` a command starts) is defensive and not covered by a test |

`credential_manager_round_trip`, `autostart_writes_and_removes_its_own_hkcu_run_value` and the
ignored test write to the user's Credential Manager or HKCU Run key, and
`the_daemon_holds_no_handle_of_its_caller` starts a background daemon, so they run only on a
GitHub-hosted runner (`GITHUB_ACTIONS=true` and `RUNNER_ENVIRONMENT=github-hosted`) and print
"skipped" anywhere else, including `cargo test` on a person's PC. Each removes what it wrote or
started with a drop guard (`CredDeleteW`, `autostart disable` and `reg delete /f`, `stop` then
TerminateProcess while the daemon holds its lock), also when an assertion fails.

### scripts/ci/connector-harness.mjs

The same Node 22 script on both systems. On Linux it can use `scripts/m08-sandbox.sh` devices
(`--sandbox`, the way it runs on the homelab host) or its own device folders (`--self`, disposable
runners). On Windows it always uses its own folders (`--root`, `--hc`). Every device has its own
app home and core session `rea-m08-<run>-<dev>`. Results are PASS, FAIL, PENDING (not built yet,
with the slice that builds it), KNOWN (an open issue, named with its owner), SKIP or INFO. The exit
code is 1 on any FAIL.

Take control is PENDING only while the connector answers `lease.take` with this build's stub
(`internal` with "lease.take is not available in this connector build"); any other error is a FAIL,
and `--require-take` turns the stub into a FAIL too (pass it once S10 lands). On Windows an existing
`OpTermixConnector` Run value is a FAIL (it can only have leaked from an earlier step).

Every exit path stops what the harness started: the 20-minute watchdog (`--watchdog-minutes`), an
uncaught exception or an unhandled rejection record a FAIL, run the cleanup once (stop, forget,
cores, Hub, or `m08-sandbox.sh destroy`; at most 3 minutes) and then exit 1, with a hard exit 60 s
after that as a backstop. A frame from `hc connect` that is not JSON is logged and skipped; a bad
hello fails the open.

| Phase | Checks |
|---|---|
| flow | owner setup, login, step-up, connectors on; a pairing window; `pair` (returns within 15 s and closes its output, so no daemon holds an inherited pipe); approval; device.json; online; the key in the file store or Credential Manager; review; `policy set` reaches the Hub; a marker terminal (Node) on the device core listed with the same pid; v2 attach through the connector (hello pid and created_ms, the marker counts); observer input never reaches the PTY; take control (PENDING until the connector's lease arbiter, S10); a space made through the Hub, renamed with `space.rename`, read back with `doc.get` on the device core; the started terminal's cwd; revocation (stream closed 4403, connector `revoked`, credential deleted, the Hub shows the device revoked); the terminal's process alive afterwards with the same pid and created_ms, the marker still counting |
| survival | `stop` detaches only; a launcher runs `ensure-running` and is killed with its process tree (Linux: its process group; Windows: `taskkill /T /F`); the daemon stays online with the same pid and still relays the terminal |
| job (Windows) | `scripts/ci/job-survival.ps1`: a kill-on-close Job object (with BREAKAWAY_OK) runs `ensure-running`; when the job closes, a control process in it is ended and the daemon, started with `CREATE_BREAKAWAY_FROM_JOB`, lives on |
| autostart | `autostart enable/status/disable` for the device home: the systemd user unit (or XDG autostart file) under the device's `XDG_CONFIG_HOME`, or the HKCU Run value; removed again |
| cleanup | `stop`, `forget` (no Credential Manager item of the test Hub left), cores stopped, the Hub stopped (or `m08-sandbox.sh destroy`) |

Output: `--out` JSON (`label: "newly executed"`, environment, platform, versions, metrics,
counts, results) and `--logs` (Hub log, each device's connector.log, audit.jsonl, status.json and
policy.json). Key-shaped strings, cookies, the checkout path and the home folder are redacted, and
the setup token is never logged (`REA_GW_LOG_SETUP_TOKEN=0`).

Local run on the homelab host (one heavy job at a time):

```sh
M08_SANDBOX_ROOT=$PWD/.tools/m08/s17 HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 1800 \
  node scripts/ci/connector-harness.mjs --sandbox --run k --port 18793 \
  --hub-bin <gateway> --connector-bin <connector> --key-store file \
  --environment "homelab Linux host, m08-sandbox devices" --out <json> --logs <dir>
```

## Blocking audits

`security-check.yml` runs `cargo audit` on `gateway/Cargo.lock`, `connector/Cargo.lock` and
`protocol/rea-protocol/Cargo.lock`, and any advisory in one of them fails the check. Warnings about
unmaintained crates are printed but do not fail. The connector has three: zbus_names, zvariant and
zvariant_derive, all through oo7. The desktop `Cargo.lock` stays report-only. Every third-party
action in the workflows is pinned by commit SHA.

## The connector in the packages

| Package | Where | Checked by |
|---|---|---|
| MSI (per user) and portable ZIP | `optermix-connector.exe` beside `optermix.exe`; `core\hc.exe` beside it | `build-msi.ps1`: the connector exists, `version --json` equals `connector/Cargo.toml`; in `SHA256SUMS.txt` (every staged file) and `build-manifest.json` (`connector`: version, protocol, sha256, Cargo.lock sha256) |
| DEB | `/opt/optermix/optermix-connector` (0755), `/usr/bin/optermix-connector` link | `package-linux.py`: x86-64 ELF, `version --json` equals `connector/Cargo.toml`; the manifest's `files` and `connector` entries; ci-linux checks the deb contents and the tar listing |
| TAR.GZ | `OpTermix-<v>-linux-x86_64/optermix-connector` at the root | same |

`release-windows.yml` and `ci-linux.yml` build the connector with
`cargo build --locked --release --manifest-path connector/Cargo.toml` before packaging.

Autostart: packages install no service, autostart or maintainer script. "Keep remote access after
sign-in" is a per-user entry the connector itself writes (`autostart enable`): a systemd user unit
or XDG autostart file on Linux, and the HKCU Run value `OpTermixConnector` on Windows. An uninstall
does not remove that entry. Before uninstalling, turn it off in Settings > Ecosystem or with
`optermix-connector autostart disable`, then stop the connector (`optermix-connector stop`). The
terminals keep running. The README.txt (Windows) and INSTALL.txt (Linux) in the packages say the
same.

## Open (S17 report)

- `gateway/src/main.rs` uses `tokio::signal::unix` unconditionally, so gateway.exe does not build on
  Windows until the Hub track applies `.tools/m08/s17/patches/gateway-windows-signal.patch` (the
  Windows cross-check confirmed both the failure and the fix).
- `connector/tests/windows.rs` is delivered as `.tools/m08/s17/patches/connector-windows-tests.patch`
  for the connector track. ci-connector expects it.
- Known issue: `autostart enable` writes canonical paths, which on Windows carry `\\?\`. The daemon
  started from the Run value then sees a home that is not the default home's spelling, so it looks
  for `OpTermixConnector-<tag>` and on revocation leaves `OpTermixConnector` in place. The proposed
  fix (plain paths, plus `ConditionFileIsExecutable=` so a removed package does not leave a unit
  that restarts every 10 s) is `.tools/m08/s17/patches/connector-autostart-paths.patch`.
- The connector is a console program: started from the Run value at sign-in, it has a console
  window for its whole life. A fix needs connector code (for example a hidden relaunch, or
  `FreeConsole` when it owns its console). Not decided in S17.
- An MSI uninstall leaves the per-user Run value, and an upgrade while the daemon runs from the
  install folder hits files in use. A custom action (`autostart disable` and `stop` before
  InstallValidate) is possible but has not been built or tested. For now this is documented.
