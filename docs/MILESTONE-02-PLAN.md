# Milestone 02 — plan and outcome

Approach: extend the existing app through its own extension point (mods, the command registry and
keys), not a rewrite. Every new mutation path is confined, confirmed where destructive, and tested
against disposable fixtures (`app/.tools/fixtures/`), never the source tree.

| Step | Work | Outcome |
|---|---|---|
| 01 | Read roadmap + docs | CHATGPT-CONTEXT-ANALYSIS.md |
| 02 | Inspect source, installer, Git | MILESTONE-02-BASELINE.md |
| 03 | Baseline tests | M01 run reused (493/5/1); re-run after M02 |
| 04 | Feature matrix | FEATURE-PARITY.md (M02 rows) |
| 05 | Files explorer | menu, dialogs, toolbar, breadcrumb, ops with confinement + Recycle Bin — VERIFIED locally |
| 06 | Editor | `editor` pane mod — VERIFIED |
| 07 | Git | stage/unstage/stage all/unstage all/commit staged/discard tracked/branch — VERIFIED |
| 08 | Search | `search` mod (git ls-files / git grep), Ctrl+Shift+H — VERIFIED; terminal find = upstream |
| 09 | Palette + keys | mod palette entries, toggle-files/toggle-changes, Ctrl+Shift+H, shipped-keys migration |
| 10 | Settings + UX | Shortcuts, About, agent versions; file list refresh after operations |
| 11 | Native visual/interaction | window-message input tests; native screenshot comparisons |
| 12 | Outstanding M01 gaps | DPI, uninstall, reboot: BLOCKED (approval / admin); PowerShell colour explained |
| 13 | Regression + security | MILESTONE-02-TEST-REPORT.md, SECURITY.md |
| 14 | Release | 0.2.0 MSI, upgrade over 0.1.17 |
| 15 | Docs + Git | docs updated; local repository on `feature/m02-desktop-workspace` |
| 16 | Report | final message + MILESTONE-02-RELEASE.md |
