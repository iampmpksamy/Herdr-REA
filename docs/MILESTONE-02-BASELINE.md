# Milestone 02 — baseline (before M02 changes)

Recorded 2026-11-24 before the first M02 edit.

## Source

- Application source: `C:\Web Scraping\Herdr-REA\app` = herdr-app `e7c0296f8fab80d29901a3b065969fef8fa46d3e`
  + Herdr REA M01 changes (all marked `HERDR REA`); version 0.1.17.
- Git: the project folder and `app/` were **not** Git repositories; the remote
  `github.com/iampmpksamy/Herdr-REA` had no refs (`git ls-remote` empty). M01 was never committed.
- Cargo: `Cargo.lock` unchanged from upstream except Herdr REA's version line; builds with `--locked`.
- Toolchain: Rust 1.95.0, Zig 0.16.0, libclang 18.1.1 (`scripts/rea-env.ps1`).

## Artifacts at baseline

| File | SHA-256 |
|---|---|
| `dist/HerdrREA-0.1.17-x64.msi` | `e4413c16ca9315b615d308764baa159f738278d024a9ba74a43ad95845532d2a` |
| `dist/stage/herdr-rea.exe` | `50c7e3c569e105f856f15fe23fe1f8c8fa754fb9a177e4eca56e629187230c54` |
| bundled `herdr-core.exe` 0.1.22 | `9ad0b288251befa6ec6000fbc27e46073af5f9f19717be3bf762e9b876070f7b` |

Installed: Herdr REA 0.1.17 per-user (`%LOCALAPPDATA%\Programs\Herdr REA`), session `herdr-rea`.

## Existing features relevant to M02 (as found)

| Area | Found | Gap |
|---|---|---|
| Files panel | lazy tree, read-only preview, git marks, watch + poll (focused window only) | no file operations, no editing, no navigation above the terminal's folder |
| Changes panel | status, numstat, unified diff, commit box | **Commit ran `git add -A` first (staged everything)**; no stage/unstage/discard; no branch |
| Search | terminal find bar (Ctrl+Shift+F) | no workspace search |
| Palette | upstream command registry + mod `palette` entries | no Files/Changes/Git entries |
| Settings | Look, Machines, Agents (REA), Alerts, Updates, Privacy | no shortcut list, no About |
| Editor | none (EditorState available in gpui-base) | — |

## Test baseline (M01 final run)

`cargo test --locked --release --no-fail-fast`: 493 passed, 5 failed, 1 ignored. The 5 failures
reproduce on pristine upstream on Windows (find bar ×3, popup edge ×2) — not REA regressions.

## Security concerns noted

- Upstream Commit staged every change silently (fixed in M02).
- No file-mutation code existed; M02 adds it, so it gets root-confinement and no-overwrite rules.

## Constraints

- Don't touch the official Herdr install, home or core session.
- Mods are the extension point (upstream AGENTS.md: keep the app core small) → M02 is built as mods.
- Real input testing must not drive the person's desktop: window-targeted messages only.

## Plan

See MILESTONE-02-PLAN.md.
