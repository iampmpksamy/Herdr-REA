# Upstream sync

OpTermix is herdr-app plus OpTermix's own changes, each marked `HERDR REA` in code. The herdr-app
commit it is built on (the **base**) is recorded in `NOTICE.md`, `docs/ARCHITECTURE.md` and
`packaging/windows/build-msi.ps1` (the build manifest). Our git history does not contain upstream's
commits (the source was imported as files), so upstream changes come in as one three-way patch from the
base to the new upstream commit.

| Date | Base | Upstream changes taken | Overlap with REA changes | Result |
|---|---|---|---|---|
| M01 (2026-11-24) | `e7c0296` (v0.1.17 + 1) | — (initial import) | — | — |
| M05 (2026-11-24) | `2d1464e` | 8 commits, 21 files: editor blur / tab size / hard tabs / soft wrap, markdown editor colours and `raw_html(false)`, divider hover colours, window-wide mouse move/release, mouse back/forward buttons | `defaults/AGENTS.md`, `src/window.rs`, `src/mods/render_tests.rs` | applied cleanly; all `HERDR REA` markers kept; see MILESTONE-05-TEST-REPORT.md |
| 0.9.1 (2026-12-08) | `4db83ff` (v0.1.20) | herdr-app 0.1.18–0.1.20: new layout look, WSL terminals on Windows, full-screen tab bar and WSL worktree fixes, lighter Files/Changes panels, `crates/herdr-shell` | 39 files with conflicts (`Cargo.toml`, `src/setup.rs`, `src/terminal.rs`, `src/window.rs`, settings mods, …) | resolved by hand (PR #65); all `HERDR REA` markers kept; 5 upstream test failures allow-listed in CI |

## Procedure

1. Start from a clean, committed feature branch.
2. `pwsh scripts/upstream-sync.ps1` — fetches `upstream` (fetch-only remote, push disabled), lists the
   upstream commits since the base, the files they change, and which of those carry OpTermix changes.
3. `pwsh scripts/upstream-sync.ps1 -Apply` (or `-Target <tag or commit> -Apply`) — applies the change
   three-way and stages it, reports conflicts, checks that no file lost a `HERDR REA` marker, and records
   the new base in the three files above.
4. On a conflict: keep every OpTermix behaviour (search the file for `HERDR REA`), take upstream's
   change around it, `git add` the file.
5. Build (`cargo build --locked --release`), run the whole suite (`cargo test --locked --release --bin
   herdr-app`; only the known Windows failures may fail, see TEST-REPORT.md), `herdr-app check` every
   shipped mod, and run the M04/M05 scripts that cover what changed.
6. If upstream changed `defaults/AGENTS.md`, `defaults/herdr.d.ts` or `CHANGELOG.md`, re-read OpTermix's
   additions there (they are prose, not just code).
7. Commit as `chore: sync upstream herdr-app <short sha>` with the commit list in the body; record the row
   in the table above.

herdr-core is a separate binary: a newer release is taken by changing `$coreVersion` / `$coreZipSha` in
`packaging/windows/build-msi.ps1` after verifying the download (docs/RELEASE.md), not by this script.
