# Milestone 07 handoff

2026-11-24. **M06: merged (`d6b308c`) and tagged v0.6.0; not published as a release.**
**M07: PARTIAL** — 17 of 25 gates pass ([MILESTONE-07-PLAN.md](MILESTONE-07-PLAN.md)).

## Where things are

| Item | Location |
|---|---|
| Linux checkout | `~/herdr-rea-linux/app` |
| M06 | merged into `main` as `d6b308c` (PR #1, includes `ce9e62a` font weights); tag `v0.6.0` |
| M07 branch | `feature/m07-web-gateway`, pushed; PR #2 (mergeable; CI above) |
| Gateway / web / deployment | `gateway/`, `web/`, `deployment/self-host/` |
| Tests | `gateway/tests/*.mjs`, `web/e2e/`, `scripts/m07-gateway-run.sh` (isolated sandboxes) |
| Evidence (local) | `docs/evidence/m07/` (screenshots, JSON results, audits) |

## How to run it

```sh
bash scripts/m07-gateway-run.sh start dev 18787      # gateway + vendored core in a sandbox
cd web && npx ng build                                # then REA_GW_WEB=$PWD/dist/web/browser for the UI
node gateway/tests/e2e.mjs http://127.0.0.1:18787 .tools/m07/dev/data/setup-token .tools/m07/dev/ws
cd deployment/self-host && ./install.sh              # container deployment
```

## Needs the person

1. Publish the v0.6.0 GitHub release (Linux .deb/.tar.gz/SHA256SUMS from CI or `dist/linux`, plus
   a Windows build), marked unsigned.
2. Review and merge PR #2; then version 0.7.0 and release.
4. Desktop dependency advisories (W2): approve a desktop lockfile update branch.
5. GitHub Project 8 and Wiki: not updated.

## Backlog from M07

Files upload/download; space editing and worktree creation from the browser; a lost-program list
in the web UI; desktop + browser shared-core test; PWA install prompt test; real devices; WebKit;
token auth for future native clients (`/api/v2`); the 18 orchestration backlog items are untouched
(ADVANCED-ORCHESTRATION-BACKLOG.md).

## Recommended next milestone

Close M06/M07 release gates first. Per MASTER-ROADMAP.md the next planned milestone is **08
Android** (native client on this gateway protocol). Do not start it automatically.
