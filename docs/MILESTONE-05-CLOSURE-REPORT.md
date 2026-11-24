# Milestone 05 closure audit

2026-11-24. Baseline `bd9c4c1599c70abea93d9beb5a2cb06754eef4cf`, tag `v0.5.0`;
development branch `feature/m06-linux-desktop`. M05 is **not fully closed**.
No reboot, sign-out, uninstall, network interruption or production-host modification was performed.

## Evidence reconciled

The working tree was clean on main before creating the milestone branch. All local history and
branches were enumerated. `git fsck --connectivity-only` completed without missing/corrupt objects;
it reported dangling blobs, which were preserved. The local v0.3.0/v0.4.0/v0.5.0 tags exist.
The cumulative log reports publication and installation after the older M04/M05 release documents
were written. Those documents' "not published/not installed" statements are historical snapshots.

The existing MSI and ZIP match the M05 release report, freshly hashed in this session:

| Artifact | SHA-256 |
|---|---|
| `dist/HerdrREA-0.5.0-x64.msi` | `00c3953db31122dab2ac5ddc620e69d5b8cc1f7a6302881208783d133d69f26c` |
| `dist/HerdrREA-0.5.0-x64.zip` | `93b87ed3266b6dd6f729c499614bcede1d935dee392a7b8413bdc0bd19cf598c` |

The pre-change release executable had SHA-256
`ce3365465f7ffcf97c35fbbde82fa32c7c423addaabd16ade7b45f014f15c53c`.
Build outputs in target may subsequently change; the distributed MSI/ZIP were not replaced.
`docs/evidence/m05/lifetime.json` was read: seven recorded PASS results include process IDs
before/after viewer termination, replacement shells after core stop, and one-time notices.
These are retained historical evidence, not new execution of the lifetime scenario.

Live publication/CI verification is **BLOCKED**: gh requests fail through the configured local
network proxy, while the connected GitHub account receives HTTP 404 for the repository's release
and Actions endpoints. This does not establish that the repository or release is absent. Project 8
access is also blocked. No push, release, tag rewrite or Project change occurred.

## Closure matrix

| Requirement | Classification | Evidence / next test |
|---|---|---|
| Viewer close/kill preserves core processes | VERIFIED (historical M05 evidence) | Seven-step lifetime JSON and screenshots; not rerun against the person's installed app |
| Lost-program ledger and no command replay | VERIFIED (unit regression), live historical evidence | `src/rea_lost.rs`; current Rust suite retains its passing tests |
| Actual Windows sign-out and reboot | BLOCKED | Needs disposable VM or explicit workstation authorization; core stop is not a reboot test |
| Uninstall/reinstall and registration removal | BLOCKED | Needs disposable Windows profile/VM; no removal of the person's installed product |
| DPI 100/125/150/200%, multiple monitors, clipboard | IMPLEMENTED_UNTESTED for this closure | Existing 100% captures are historical; no current DPI or physical-input run |
| Live SSH interruption/reconnect and no duplicate commands | BLOCKED | No authorized disposable host; production server/network left untouched |
| Changed host-key rejection | IMPLEMENTED_UNTESTED for this closure | Prior strict empty-known-hosts rejection is not a changed-key reconnect test |
| Windows signing | BLOCKED | No reviewed publicly trusted signing identity or signing service configured |
| Linux package signing | DEFERRED | Needs maintainer-controlled package signing key/repository policy after a successful package build |
| GitHub release and CI status | BLOCKED (live verification) | Local refs/artifacts confirmed; remote access failures above |

## Five Windows failures investigated

Fresh corrected run: **514 passed, 5 failed, 1 ignored**. The five names match the recorded
baseline. No tests were removed, skipped, allow-listed in the new Linux gate, or weakened.
The full command returns exit 101; this is not an all-green suite.

| Test | Observed failure | Practical limit |
|---|---|---|
| `terminal::tests::each_terminal_keeps_its_find_bar_inside_its_own_pane` | `debug_bounds("find-bar")` is None | Windows headless find-bar geometry not validated |
| `terminal::tests::find_bar_chevrons_step_older_up_and_newer_down` | `find-up is laid out` fails | Find chevron mouse targeting not validated |
| `terminal::tests::shipped_find_binding_opens_search_but_ctrl_f_reaches_the_program` | `debug_bounds("find-bar")` is None | Live shortcut/focus behavior needs native input test |
| `window::tests::fitted_popups_use_their_rendered_size_at_the_window_edge` | unwrap of missing bounds | Edge fitting not validated by Windows headless renderer |
| `window::tests::popup_at_right_edge_snaps_inside` | `the popup body never laid out` | Right-edge popup placement needs native test |

Existing pristine-upstream logs reproduce the same class of layout failures; their exact older
line numbers differ after synchronization. Source assertions remain intact. This finding does
not prove absence of a live user-visible bug. A disposable native Windows test is still required.

The first current full-suite attempt had 108 failures because `HERDR_TEST_TMPDIR` was unset and
fixtures attempted the unwritable `/var/tmp` default. Correcting the test environment to a folder
inside this project restored the baseline count. Both logs are retained under `docs/evidence/m06/`.

## Signing requirements

Windows public publisher verification requires a trusted code-signing certificate/service,
controlled signing credentials (typically hardware/service protected), SignTool-compatible
signing and a trusted timestamp. Linux .deb content hashes do not authenticate a publisher;
a signed apt repository needs a controlled OpenPGP archive key and signed repository metadata,
with an independently distributed trust anchor. No keys were searched, created, or exported.
All existing Windows installers and any proposed Linux development packages remain unsigned.

Continue Linux source/build work independently. Release acceptance remains gated on the
unexecuted session-integrity, SSH, native-input and installation tests above.
