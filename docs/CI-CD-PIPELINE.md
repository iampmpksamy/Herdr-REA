# CI/CD pipeline

Upstream's Linux CI and Herdr release workflow were removed (they publish to Herdr's servers).
Herdr REA's workflows (`.github/workflows/`, commit `3d0c00c`):

| Workflow | Trigger | Does | Permissions |
|---|---|---|---|
| `ci-windows.yml` | push to `main`, PRs, manual | windows-2022: Rust 1.95.0 + Zig 0.16.0; identity checks (home/session names, telemetry never on in defaults); `cargo build --locked --release`; headless tests that **fail only on new failures** (the 5 known upstream Windows failures are listed by name); `herdr-app check` on every shipped mod with a scratch home and session; uploads the test log | `contents: read` |
| `security-check.yml` | push to `main`, PRs, weekly, manual | secret patterns over the whole history; refuses tracked keys, `.env`, `known_hosts`, APK/XAPK/MSI, `dist/`, `reference/`; generated mod helper files kept out of `defaults/`; `cargo audit` (warning only) | `contents: read` |
| `release-windows.yml` | manual only (version input) | version must equal Cargo.toml; downloads herdr-core 0.1.22 and checks its SHA-256 (`37cae9d6…`); builds; `build-msi.ps1`; uploads artifacts; creates a **draft** GitHub release (a person publishes) | build: read; draft job: `contents: write` |

Hardening: third-party actions pinned to commit SHAs (checkout, rust-toolchain, setup-zig, cache);
`persist-credentials: false`; no secrets other than the default `GITHUB_TOKEN` for the draft.
Open item: `actions/upload-artifact@v4` / `download-artifact@v4` are tag-pinned; pin to SHAs after
verifying them.

Not run in CI: UI tests that need an interactive desktop (`tests/shot_pixels.rs`, window-message
input), SSH tests (no server), MSI install/uninstall.

Status: running on GitHub since 2026-11-24. Pushes trigger only on `main` (a commit pushed to a feature branch and `main` used to run every workflow twice); feature branches are checked through their pull request or with Run workflow.
A separate `build-windows.yml` was not added: `ci-windows.yml` already builds on every push.
