# ChatGPT planning context — analysis (Milestone 02)

Source: `reference/ChatGPT - Chat & Prompt/App Roadmap Planning.md` (47,769 bytes, SHA-256
`ea1794e9…0fd4`), the only file in that folder. Read-only; not modified. Claims in it are treated as
plans, not as evidence: each requirement below is reconciled against code and test evidence.

## 1. Original requirements (from the planning document)

| # | Requirement | Location in document |
|---|---|---|
| R1 | A distinct product "Herdr REA" recreating the Herdr desktop app's look and behaviour | §1–2 (lines 16–132) |
| R2 | Reuse herdr-core rather than rebuilding PTY/persistence/transport | §3 (136–143) |
| R3 | Native desktop: Rust + GPUI; terminal: Ghostty; remote: OpenSSH + `hc connect` | §3 table (186–197) |
| R4 | Agent status only via OSC 7501, never guessed | §3 table, M04 (336) |
| R5 | Milestones 00–12 (Windows → full desktop UX → SSH → agents → reliability → Linux → web → mobile → customization → launch) | §4 (203–398) |
| R6 | "A milestone is complete only after its build, tests, evidence and documentation pass" | line 398 |
| R7 | M02 scope: file browsing, navigation, viewing/editing, Git status/diff, staging, commits, search, shortcuts, fonts, themes, command routing, panel sizing | 316–318 |
| R8 | M02: commits use the actual target repository, report errors, never silently commit unrelated files | 320 |
| R9 | M02 exit gate: file and Git operations against temporary local **and remote** repositories; measured UI parity | 322 |
| R10 | Repository `iampmpksamy/Herdr-REA` was empty when planned | 402 |

## 2. Milestone 01 commitments vs evidence

| Commitment (doc §4 M01, line 310–314) | Evidence | Status |
|---|---|---|
| Rust toolchain + native build | `docs/DEVELOPMENT-LOG.md`, build logs | VERIFIED |
| Pinned herdr-core | 0.1.22 zip SHA-256 checked; `dist/build-manifest.json` | VERIFIED |
| Window, sidebar, tabs, terminal | TEST-REPORT §2–3, screenshots | VERIFIED |
| Local PowerShell | TEST-REPORT §2 | VERIFIED |
| Basic SSH | <lan-server> + 4 refusal cases | VERIFIED |
| Splits, palette, agent launch | TEST-REPORT §3, §6 | VERIFIED |
| Package (exe + installer) | MSI installed/upgraded | VERIFIED (uninstall BLOCKED) |
| "Install on a clean Windows account" (exit gate) | not possible without an administrator-created account | BLOCKED |
| "Initialize the target repository" | not done in M01 | done locally in M02 (see DEVELOPMENT-LOG), not pushed |

## 3. Milestone 02 scope and traceability

| Req | Implementation | Evidence | Status |
|---|---|---|---|
| File browsing, directory navigation | `defaults/mods/files/main.js` (tree, breadcrumb, up, follow terminal) | m02 shots 01, 17 | VERIFIED |
| File operations | `files/ops.js`, `menu.js`, `dialog.js` | MILESTONE-02-TEST-REPORT §B | VERIFIED (local) |
| File viewing/editing | `defaults/mods/editor/` | §C | VERIFIED |
| Git status / diff | `defaults/mods/changes/main.js` | §D | VERIFIED |
| Staging, commits (R8) | `gitRun`, `stage`, `unstage`, `commit` (staged only) | §D | VERIFIED |
| Search | `defaults/mods/search/` | §E | VERIFIED (local) |
| Keyboard shortcuts | `defaults/keys.json`, Settings → Shortcuts | KEYBOARD-SHORTCUTS.md | IMPLEMENTED (live Ctrl chords not injected) |
| Fonts, themes | upstream Settings → Look (unchanged) | M01 | VERIFIED (M01) |
| Command routing | command registry + mod palette entries | COMMAND-REGISTRY.md | VERIFIED (palette open; entries listed) |
| Panel sizing | upstream resizable layout + saved clicks | M01 parity | VERIFIED (M01) |
| R9 remote repositories | Git commands run with `on: machine` (code path); remote file *changes* disabled | — | BLOCKED: needs an authorized disposable remote repo |
| R9 measured UI parity | UI-UX-PARITY-REPORT.md | native compare | VERIFIED for compared states |

## 4. Deferred (assigned)

| Item | Milestone |
|---|---|
| Remote file create/rename/delete, remote editing/saving | 03 (needs remote write transport + authorized test host) |
| SSH profiles, ProxyJump, WSL targets, reconnect state machine | 03 |
| Agent delegation, notifications, approvals | 04 |
| Hunk-level staging, merge-conflict resolution UI | 04/05 backlog (not in the planning doc) |
| Web/PWA, Android, iOS | 07–09 |
| Signed installers | 11 |

## 5. Discrepancies and ambiguities

1. The planning doc refers to `C:\Web Scraping\Herdr - herdr.dev (REA)\reference` (line 130); the real
   project path is `C:\Web Scraping\Herdr-REA\reference`.
2. It mentions an EXE in the reference folder; the folder holds only install instructions.
3. The Craft Anything run was configured with the herdr-app GitHub page as its "website" target;
   its automatic web comparison is not applicable to this desktop app (see UI-UX-PARITY-REPORT.md).
4. M02 asks for "Settings: General, Appearance, Terminal, Keyboard…"; the reference app's Settings
   has Look, Machines, Alerts, Updates, Privacy. Herdr REA keeps the reference sections and adds
   Agents, Shortcuts and About; General/Appearance/Terminal options live under Look and settings.json.

## Milestone 03 status for the roadmap conversation

Done locally in 0.3.0: remote editing/saving with conflict protection, remote file operations
(trash), remote Git and search, machine diagnostics, manual GitHub release check, Windows CI
workflows, Android XAPK static audit and an Android client design. Still needs the person: pushing
to GitHub (and Project/Wiki/Releases), Android dynamic testing (SDK/emulator), DPI/uninstall/reboot
checks, a disposable host for live reconnect tests, code signing.
