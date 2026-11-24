# Milestone 03 baseline

State before M03 work started (2026-11-24).

| Item | Baseline |
|---|---|
| App | Herdr REA 0.2.0, installed per-user (MSI `939e3c12…`) |
| Git | `app/` repo; `main` = `e3fe533` (M01+M02, server identifiers redacted); `eefc943` upstream import; local backup branch `backup/m02-unsanitized-local` (never to be pushed) |
| Remote | `origin` = `https://github.com/iampmpksamy/Herdr-REA.git` (repository exists and is public with no releases, observed through the GitHub API from Settings → Updates) |
| Push | refused by the workspace's "publish" approval: **nothing pushed** |
| Bundled core | herdr-core 0.1.22 (`9ad0b288…`); test server runs herdr-core 0.1.18 |
| Remote features | terminals, spaces, `exec`, read-only Files and editor, read-only Changes |
| Tests | 493 pass / 5 known upstream Windows failures / 1 ignored |
| CI | upstream workflows (Linux, Herdr's release infra) |

Gaps M03 set out to close: remote writes (editor, Files operations, Git actions), machine
diagnostics, an update check for the fork's own releases, Windows CI, cross-platform protocol docs,
Android reference analysis.
