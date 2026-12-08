# GitHub workflow

Repository: `https://github.com/iampmpksamy/OpTermix` (the person's fork; never Herdr's upstream).
Until the person renames it after the 0.9.0 release commit (M09 plan, M8) it is
`https://github.com/iampmpksamy/Herdr-REA`; GitHub then redirects the old URL. <!-- name-check: keep (the repository before the rename) -->

## Branches (local state at the end of M03)

| Branch | Commit(s) | Pushed |
|---|---|---|
| `main` | `eefc943` upstream import → `e3fe533` M01+M02 (identifiers redacted) | **no** |
| `feature/m03-ssh-multi-machine` | `main` + CI workflows + M03 work (this milestone) | **no** |
| `backup/m02-unsanitized-local` | the pre-redaction M02 commit | **never push** (contains server identifiers) |

Every `git push` from this workspace was refused by its "publish" approval rule, as the brief
requires approval for pushes. Nothing was force-pushed, no branch deleted, no history rewritten on
a remote.

## To publish (the person runs these, or allows the agent to)

```powershell
cd "C:\Web Scraping\Herdr-REA\app"   # name-check: keep (the local checkout folder)
git push -u origin main                                  # baseline
git push -u origin feature/m03-ssh-multi-machine         # this milestone
# then open a pull request feature/m03-ssh-multi-machine → main on GitHub and review it
```

Before pushing: `git log -p main feature/m03-ssh-multi-machine | Select-String '10\.0\.|<real host names>'`
should print nothing (the security workflow runs the same kind of check on every push).

## Releases

1. Merge the PR. 2. Run **release-windows** (Actions → Run workflow, version `0.3.0`): it builds
the MSI, zip, `SHA256SUMS.txt` and manifests and creates a **draft** release. 3. The person reviews
and publishes the draft. Or attach the locally built `dist/` files by hand
([MILESTONE-03-RELEASE.md](MILESTONE-03-RELEASE.md)).

## Project #8 and Wiki

BLOCKED here: they need the pushed repository and a signed-in `gh` (not installed). Suggested
Project columns: Backlog / M04 / In progress / Review / Done; cards from
[MASTER-ROADMAP.md](MASTER-ROADMAP.md). Wiki pages can be copied from `docs/` (README, SSH-ARCHITECTURE,
MACHINE-MANAGER, UPDATE-ARCHITECTURE, RELEASE).
