# Feature parity across clients (M07)

States: VERIFIED (executed with evidence), IMPLEMENTED_UNTESTED, PARTIAL, BLOCKED, FAILED, DEFERRED,
NOT_APPLICABLE. Windows/Linux columns summarize [FEATURE-PARITY.md](FEATURE-PARITY.md). Web
columns: automated tests against a real gateway + herdr-core (Chrome 158 and Playwright Firefox;
phone/tablet by emulation). Android/iOS native: future milestones.

| Feature | Windows | Linux | Web desktop | PWA | Mobile browser | Tablet browser | Android (native) | iOS (native) |
|---|---|---|---|---|---|---|---|---|
| Sign-in, first-run owner setup | n/a (local app) | n/a | VERIFIED | VERIFIED (same app) | VERIFIED (emulated) | VERIFIED (emulated) | DEFERRED | DEFERRED |
| Session list / revoke / password | n/a | n/a | VERIFIED | VERIFIED | IMPLEMENTED_UNTESTED | IMPLEMENTED_UNTESTED | DEFERRED | DEFERRED |
| Real local terminal | VERIFIED | VERIFIED | VERIFIED | VERIFIED | VERIFIED (emulated) | VERIFIED (emulated) | DEFERRED | DEFERRED |
| Unicode / Tamil / true colour | VERIFIED | PARTIAL (Tamil compressed) | VERIFIED | VERIFIED | VERIFIED | VERIFIED | DEFERRED | DEFERRED |
| Resize, Ctrl+C, alt screen, 50k lines | VERIFIED | VERIFIED | VERIFIED | VERIFIED | IMPLEMENTED_UNTESTED (touch keys) | IMPLEMENTED_UNTESTED | DEFERRED | DEFERRED |
| Terminal search | IMPLEMENTED_UNTESTED (find-bar unit tests fail headless) | IMPLEMENTED_UNTESTED (same) | IMPLEMENTED_UNTESTED (xterm search add-on) | same | same | same | DEFERRED | DEFERRED |
| Clipboard copy/paste | see FEATURE-PARITY.md (not re-run in M06/M07) | VERIFIED (X11) | PARTIAL (paste by button/keyboard; browser permission) | same | PARTIAL | PARTIAL | DEFERRED | DEFERRED |
| Persistence across close/reload | VERIFIED | VERIFIED | VERIFIED (same pid) | VERIFIED | VERIFIED | VERIFIED | DEFERRED | DEFERRED |
| Reconnect without replay | VERIFIED | VERIFIED | VERIFIED | VERIFIED | VERIFIED | VERIFIED | DEFERRED | DEFERRED |
| Multi-viewer control / observe / take | n/a | n/a | VERIFIED | VERIFIED | IMPLEMENTED_UNTESTED | IMPLEMENTED_UNTESTED | DEFERRED | DEFERRED |
| Spaces | VERIFIED | VERIFIED | PARTIAL (shows desktop spaces by label; no space editing) | same | same | same | DEFERRED | DEFERRED |
| Tabs / split | VERIFIED | VERIFIED | VERIFIED (split ≥ 1101 px) | same | NOT_APPLICABLE (one terminal) | VERIFIED (drawer layout) | DEFERRED | DEFERRED |
| Command palette | VERIFIED | VERIFIED | VERIFIED | VERIFIED | IMPLEMENTED_UNTESTED | IMPLEMENTED_UNTESTED | DEFERRED | DEFERRED |
| Files: list/preview/new/rename/duplicate/trash/copy path | VERIFIED | VERIFIED | VERIFIED | VERIFIED | IMPLEMENTED_UNTESTED | IMPLEMENTED_UNTESTED | DEFERRED | DEFERRED |
| Files: upload/download | n/a | n/a | DEFERRED | DEFERRED | DEFERRED | DEFERRED | DEFERRED | DEFERRED |
| Git: status/diff/stage/commit | VERIFIED | VERIFIED | VERIFIED | VERIFIED | IMPLEMENTED_UNTESTED | IMPLEMENTED_UNTESTED | DEFERRED | DEFERRED |
| Git: worktree list / create | VERIFIED | VERIFIED | PARTIAL (list via API; no create) | same | same | same | DEFERRED | DEFERRED |
| SSH machines: add/reconnect/remove, host-key refusal | VERIFIED | VERIFIED | VERIFIED (API + Chrome UI) | VERIFIED | IMPLEMENTED_UNTESTED | IMPLEMENTED_UNTESTED | DEFERRED | DEFERRED |
| Remote terminal, files, git | VERIFIED | VERIFIED | VERIFIED (API) | same | IMPLEMENTED_UNTESTED | IMPLEMENTED_UNTESTED | DEFERRED | DEFERRED |
| Agents: detection, launch, status, trust prompts | VERIFIED | VERIFIED | VERIFIED (Claude Code live; Antigravity blocked) | same | IMPLEMENTED_UNTESTED | IMPLEMENTED_UNTESTED | DEFERRED | DEFERRED |
| Lost-program after core restart | VERIFIED (notice) | VERIFIED (notice) | VERIFIED (terminal says why; no separate notice list) | same | same | same | DEFERRED | DEFERRED |
| Installable app | MSI | .deb / tar.gz | n/a | PARTIAL (manifest + SW verified; install prompt not exercised) | IMPLEMENTED_UNTESTED | IMPLEMENTED_UNTESTED | DEFERRED | DEFERRED |
| Offline screen | n/a | n/a | VERIFIED (reconnecting state) | IMPLEMENTED_UNTESTED (offline navigation) | same | same | DEFERRED | DEFERRED |
| Safari / WebKit | n/a | n/a | VERIFIED in Playwright WebKit 27.2 (engine, not Safari); real Safari BLOCKED (no macOS) | same | BLOCKED (no iOS device) | BLOCKED (no iPad) | DEFERRED | DEFERRED |
