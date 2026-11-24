# Milestone 06 test report

Date: 2026-11-24. Platform actually executed: restricted Windows x86-64, Rust 1.95.0,
Zig 0.16.0, existing libclang 18.1.1. Native Linux execution is BLOCKED.
Generated evidence is local under `docs/evidence/m06/` (gitignored), fixtures under `.tools/`.

| Command / check | Result | Evidence and scope |
|---|---|---|
| `git fsck --connectivity-only` | PASS | No missing/corrupt objects; dangling blobs left untouched |
| Existing M05 MSI/ZIP SHA-256 | PASS | Exact matches in closure report |
| `cargo test --locked --offline --release --bin herdr-app rea::tests` | PASS, 1 test | `rust-identity-tests.log`; native Windows test binary compiled in 3m22s |
| First full Rust attempt | FAIL: 411 pass, 108 fail, 1 ignored | `windows-regression-tests.log`; incorrect unset HERDR_TEST_TMPDIR caused access-denied fixtures; preserved |
| Corrected full Windows unit suite | FAIL: 514 pass, 5 known failures, 1 ignored | `windows-regression-tests-rerun.log`; same five names as M05; exit 101 retained |
| `tests/commands.rs` | PASS 1, IGNORE 1 | Commands without app home pass; native-desktop check is explicitly ignored upstream |
| `tests/notices.rs` | PASS 2 | Lock fingerprint and license inventory pass |
| `tests/skill.rs` | PASS 1 | Printed manual matches source |
| First Node worker attempt | BLOCKED/FAIL: spawn EPERM | `files-and-delegation-tests.log`; default Node test-worker isolation unavailable |
| `node --test --test-isolation=none scripts/delegate-plan.test.mjs` | PASS 9 | `delegation-tests-rerun.log`; unchanged assertions in one process |
| First Python packaging guard run | FAIL | Private TemporaryDirectory inaccessible in this Windows sandbox; retained first log |
| `python -m unittest discover -s scripts -p test_linux_packaging.py -v` | PASS 4 | `packaging-tests-rerun.log`; actual fixture files using inherited project permissions |
| `python -m unittest discover -s scripts -p test_linux_files.py -v` | PASS 3, SKIP 2 | `filesystem-tests.log`; actual creation/duplication/confinement against exact embedded backend; renameat2/symlinks require Linux |
| Local Linux rename, symlink behavior | SKIP on Windows | Exact tests included; not claimed verified from source |
| GIO trash/restore, xdg-open, GPUI clipboard on X11/Wayland | BLOCKED | Need Linux desktop; no mock successful clipboard/trash operation claimed |
| Unix socket 0600 test | BLOCKED | Unix-only code/test; Windows compile cannot exercise it |
| Linux Rust compile/full GPU suite | BLOCKED | WSL E_ACCESSDENIED; workflow prepared but not executed |
| Linux terminal/SSH/agents/session persistence | BLOCKED | No native executable or disposable SSH host |
| Linux package construction/install/removal | BLOCKED | No reviewed Linux app/core pair or native dpkg environment |
| Linux visual comparison and DPI | BLOCKED | No Linux frames; no numeric parity score reported |
| Live GitHub release/CI/Project verification | BLOCKED | Proxy errors and connector HTTP 404; cannot infer current remote state |

## Correct Windows command environment

Dot-source `scripts/rea-env.ps1`; set TEMP, TMP and **HERDR_TEST_TMPDIR** to
`app/.tools/test-tmp/m06`, HERDR_APP_HOME to `app/.tools/test-home-m06`, and HC_SESSION to
`rea-m06-check`, then run:

```
cargo test --locked --offline --release --no-fail-fast --bins --test commands --test notices --test skill
```

No tests were disabled or weakened to match the baseline. The initial erroneous run is recorded
separately from the corrected run. The exact five unresolved failures and user-impact limits are
in [MILESTONE-05-CLOSURE-REPORT.md](MILESTONE-05-CLOSURE-REPORT.md).

Further Windows build/mod-check results, checker output and final source revision are recorded
in [MILESTONE-06-DEVELOPER-REPORT.md](MILESTONE-06-DEVELOPER-REPORT.md).
