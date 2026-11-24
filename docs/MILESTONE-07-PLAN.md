# Milestone 07 plan and outcome — secure web app and self-hosted gateway

Branch `feature/m07-web-gateway` from the verified M06 candidate `72ff8b9`; pushed, PR #2.
Target v0.7.0. **Verdict: PARTIAL** — the gateway, web app, PWA foundation and deployment are
built and verified with real execution; release gates that need the M06 release, remote CI on this
branch, WebKit/real devices or the person's approval are open. Nothing is merged, tagged or
published.

## Acceptance gates (Phase P)

| # | Gate | Status | Evidence |
|---|---|---|---|
| 1 | M06 mandatory release dependencies | **PARTIAL** | PR #1 merged (`d6b308c`) after CI on its final head (Windows 514/5/1 = baseline; Linux 567/5 known/2; security pass); **v0.6.0 tagged**; GitHub release/artifacts not published; logged-in desktop and OS reboot not done |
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
| 21 | Windows regression | PASS | `ci-windows` on this branch (`c53e28b`): 514 passed / 5 known / 1 ignored = baseline |
| 22 | Linux regression | PASS | 567/5 known/2 on this branch; mods, Python, delegate green |
| 23 | Required CI workflows passing | PARTIAL | PR #2 at `c53e28b`: ci-web PASS (gateway 20, e2e 52/52, browsers 10 in Chrome/Firefox/WebKit, image + compose smoke), ci-windows PASS, security-check PASS; ci-linux red only on the 5 known headless tests (not allow-listed, by decision) |
| 24 | Architecture and user documentation | PASS | this set of documents |
| 25 | Verified v0.7.0 release artifacts | NOT STARTED | waits for gates 1, 21, 23 and approval |

**17 PASS, 7 PARTIAL (incl. gates 1 and 23), 1 NOT STARTED** — 17 of 25 gates pass (68 %,
counted from this table only).

## Next steps

1. Done after approval: PR #1 merged, v0.6.0 tagged. Open: publish a GitHub release with the
   Linux packages (and a Windows MSI/ZIP built by `release-windows`).
2. Done after approval: PR #2 opened; CI results above. Open: review and merge.
3. Done after approval: WebKit system libraries installed; browser suite 10/10 in Chrome, Firefox, WebKit.
4. Build: Files upload/download, space editing from the browser, worktree creation, a separate
   lost-program list in the web UI, desktop+browser shared-core test.
5. Then v0.7.0.
