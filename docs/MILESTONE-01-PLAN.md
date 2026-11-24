# Milestone 01 — Standalone Windows application: plan and outcome

| # | Phase | Plan | Outcome |
|---|---|---|---|
| A | Reference reconnaissance | Inventory + hash every reference file; view screenshots; sample the video; clone upstream | Done — `REFERENCE-AUDIT.md` |
| B | Architecture | Prove herdr-app (GPUI + Ghostty + herdr-core) builds on Windows at pinned commits before deciding | Baseline built (7 m 36 s); native route kept — `ARCHITECTURE.md` |
| C | App shell | Use upstream layout and mods; give Herdr REA its own identity | Done; window controls verified |
| D | Local terminals | herdr-core ConPTY, PowerShell 7 | Verified (input, Ctrl+C, Unicode, ANSI, 50k lines, resize) |
| E | Tabs / spaces / splits | Recursive tab tree, core-stored layout document | Verified |
| F | Palette / shortcuts | Command registry, Ctrl+Shift+P | Palette verified; live keypress not injected |
| G | SSH | `hc machine add` over system OpenSSH; host keys verified | Verified against <lan-server> + 4 failure cases |
| H | Agent launcher | programs table + `knownAgents`, OSC 7501 status | Verified (Claude Code launch, no fake status); Settings → Agents added |
| I | Files / Changes | Upstream mods on real folders/repos | Verified with a git fixture |
| J | Persistence | Core owns processes | Verified: window close, core restart, core stop |
| K | Config / security | Own home, telemetry off, no endpoints, no self-update | Done — `SECURITY.md` |
| L | Visual comparison | Pixel compare at reference size | 99.6 % layout / 98 % perceptual on 2 states |
| M | Tests | Upstream suite + functional checks | 493/498 unit (5 upstream Windows failures) — `TEST-REPORT.md` |
| N | Packaging | WiX MSI per-user, bundled core, notices, hashes | MSI built, installed, upgraded; uninstall blocked (needs approval) |

## Remaining to close M01 fully

1. Person approves and runs the uninstall test (or allows it), and a reinstall.
2. 125 % / 150 % display-scaling check on a display the person is happy to change.
3. Live keyboard-shortcut and mouse checks by a person (or an isolated VM where input can be injected).
4. Git: create the repository history on `feature/m01-windows-native` after the person's review
   (see DEVELOPMENT-LOG "Next actions"); vendor/ghostty should become a submodule.
5. Windows reboot test.
