# Milestone 07 plan and outcome — secure web app and self-hosted gateway

Branch `feature/m07-web-gateway` from the verified M06 candidate `72ff8b9` (local; not pushed).
Target v0.7.0. **Verdict: PARTIAL** — the gateway, web app, PWA foundation and deployment are
built and verified with real execution; release gates that need the M06 release, remote CI on this
branch, WebKit/real devices or the person's approval are open. Nothing is merged, tagged or
published.

## Acceptance gates (Phase P)

| # | Gate | Status | Evidence |
|---|---|---|---|
| 1 | M06 mandatory release dependencies | **PARTIAL** | Windows regression PASS on GitHub CI (514/5/1 = baseline); Linux CI as expected; font parity fixed; PR #1 not merged, v0.6.0 not tagged/published; logged-in desktop and reboot not done |
| 2 | Real web frontend built | PASS | Angular 22 production build |
| 3 | Gateway built and running | PASS | 20 unit tests; runs against herdr-core 0.1.22 |
| 4 | Secure first-run setup | PASS | one-time local token; e2e |
| 5 | Authentication and session revocation | PASS | e2e (incl. open terminal closed on revoke) |
| 6 | Real local terminal in the browser | PASS | Chrome + Firefox, keyboard input |
| 7 | Real SSH remote terminal | PASS | disposable sshd; 20/20 |
| 8 | Persistence after browser closure | PASS | same pid after close/reload |
| 9 | Reconnect without command replay | PASS | effect-checked (runs.txt = 1) |
| 10 | Spaces, tabs and workspace management | PARTIAL | tabs/split/palette VERIFIED; spaces shown from desktop labels, not editable |
| 11 | Files operations | PARTIAL | list/preview/create/rename/duplicate/trash/copy path VERIFIED; upload/download not built |
| 12 | Git Changes and explicit commits | PASS | status/diff/stage/commit in browsers; worktree list (create not in web) |
| 13 | Accurate coding-agent integration | PASS | Claude Code working → done + reply; blocked states; registry ids only |
| 14 | Cross-device session policy | PARTIAL | controller/observer/take VERIFIED across browser clients; desktop+browser on one core documented, not tested |
| 15 | Desktop browser responsive layout | PASS | 1366×768 … 2560×1440, no overflow |
| 16 | Mobile and tablet browser layout | PARTIAL | emulation only (360×800 … 1024×768); no real devices |
| 17 | PWA installation and safe caching | PARTIAL | manifest + service worker; no API/terminal/file data cached (verified after logout); install prompt not exercised |
| 18 | Docker Compose deployment | PASS | hardened container; 52/52 e2e against it |
| 19 | Backup and restore | PASS | loss → restore → owner signs in, workspace back |
| 20 | Security and negative testing | PASS | security report; 0 open critical/high in the gateway |
| 21 | Windows regression | PARTIAL | M06 source PASS on CI; this branch not yet run on Windows (needs push) |
| 22 | Linux regression | PASS | 567/5 known/2 on this branch; mods, Python, delegate green |
| 23 | Required CI workflows passing | BLOCKED | ci-web and fixed security-check prepared; branch not pushed |
| 24 | Architecture and user documentation | PASS | this set of documents |
| 25 | Verified v0.7.0 release artifacts | NOT STARTED | waits for gates 1, 21, 23 and approval |

**16 PASS, 7 PARTIAL (incl. gate 1), 1 BLOCKED, 1 NOT STARTED** — 16 of 25 gates pass (64 %,
counted from this table only).

## Next steps

1. Approve: merge PR #1 (M06), tag v0.6.0, publish the Linux packages (and a Windows build).
2. Approve: push `feature/m07-web-gateway`, open its PR, read ci-web / ci-windows / ci-linux /
   security-check results.
3. Done after approval: WebKit system libraries installed; browser suite 10/10 in Chrome, Firefox, WebKit.
4. Build: Files upload/download, space editing from the browser, worktree creation, a separate
   lost-program list in the web UI, desktop+browser shared-core test.
5. Then v0.7.0.
