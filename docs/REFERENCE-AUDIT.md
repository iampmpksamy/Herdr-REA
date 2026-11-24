# Reference audit — Herdr REA, Milestone 01

Audit date: 2026-11-24. Reference folder: `C:\Web Scraping\Herdr-REA\reference` (read-only;
the person allowed upstream clones into `reference\Git-Repo-Clone`).

## 1. Inventory

| File | Size (bytes) | Type | SHA-256 | Safe to inspect | Useful for | Inspection / limits |
|---|---|---|---|---|---|---|
| `Windows App/UI-UX/Screenshot 2026-11-23 222235.png` | 64,442 | PNG 1917×1009 | `158939dedba10418694f5d19e88e333cbf81e54c052bc4554a1a89da64806108` | yes | UI | Viewed; used for pixel comparison |
| `Windows App/UI-UX/Screenshot 2026-11-23 222319.png` | 88,675 | PNG 1918×1008 | `39caa7152b76f6d2ac6151df5e84f66205f92e135a0f7de8d98cbd2407c247fa` | yes | UI (palette) | Viewed; compared |
| `Windows App/UI-UX/Screenshot 2026-11-24 044311.png` | 89,420 | PNG | `40743a7a32cb724a86684a92a292c625fd9c20fad7860fc1648fc06dfb1008ae` | yes | UI (Files panel) | Viewed |
| `Windows App/UI-UX/Screenshot 2026-11-24 044357.png` | 114,630 | PNG | `61c37ed025bf79ac4daf4ab0e0ca09fe3579b2d2891b9ef26bc982df01e1bee3` | yes | UI (Changes panel) | Viewed |
| `Windows App/UI-UX/Screenshot 2026-11-24 044437.png` | 80,477 | PNG 1918×1007 | `393e36f6f30e092a5e04c7cf2452be1b4ab4e899763b0e1591afe1f33f169e83` | yes | UI (+ menu, agents) | Viewed; compared |
| `Windows App/UI-UX/20261123-1649-49.7463461.mp4` | 15,752,946 | MP4 video | `c5ad151ba7a816749f87ea9bd73f3e89a635df254a4f175302e1ba128a3e39c3` | yes (decoded, not executed) | UI + behaviour | Sampled 1 frame / 6 s (20 frames) with a portable, checksum-verified ffmpeg 9.1; contact sheets kept locally (`docs/evidence/video-sheet-*.png`, git-ignored) |
| `Windows App/Install.txt` | 153 | text | `6d0abfc0c11f6c565cc77d66b1fea32e422e8331dca149ccd2fa776a20738fd1` | yes | install method | Official installer one-liners; not run |
| `Mac-OS App/Install.txt` | 57 | text | `b785dfc46460370530068fc60053b804f7eebb53a02265d176c7d1807f4888c4` | yes | — | macOS out of scope (M01) |
| `Android APK/Herdr Mobile_0.4.3.xapk` | 88,205,053 | XAPK (zip of APKs) | `45e369def3a32aa26c4fc4dcbbbd5c056c6c6e378ac36aefd41f2e7278ce8c74` | static only | mobile milestones (08/09) | **Not inspected in M01** (out of scope); hash recorded only |
| `ChatGPT - Chat & Prompt/App Roadmap Planning.md` | 47,769 | Markdown | `ea1794e96fceca75381e9bdb55dfdfa9baa84bc25ae6449a1b0a48f733f50fd4` | yes | roadmap | Read headings and §2 |
| `Git-Repo-Clone/herdr-app` | — | git clone | HEAD `e7c0296f8fab80d29901a3b065969fef8fa46d3e` | yes | primary implementation | README, AGENTS.md, Cargo manifests, CI, build.rs, src/, defaults/ read |
| `Git-Repo-Clone/herdr-app/vendor/ghostty` | — | submodule | `291fd050b9e9c293c8adb6a140742649b7e42d3a` | yes | terminal VT | Built with Zig 0.16.0 |
| `Git-Repo-Clone/herdr-core` | — | git clone | HEAD `300a455b8cfa91f8f068b49bb9d78b94d3bd4f0e` | yes | runtime reference | LICENSE, docs, install.ps1, security.md read |
| `Git-Repo-Clone/herdr` | — | git clone | HEAD `e8d7d9705a7a2c89cef4dd42079379f05685af87` | yes | TUI reference (separate system) | Not used for the GUI |

No Windows executables or installers of the official app are in the reference folder (only install
instructions). The person's installed official Herdr (`%LOCALAPPDATA%\Programs\herdr-app`) and
herdr-core 0.1.22 were observed but never run, changed or stopped.

## 2. Evidence matrix

Confidence: **O** observed in reference, **S** confirmed in upstream source, **R** re-observed in the built Herdr REA.

| Feature | Source | Observation | Conf. | Implementation requirement → status |
|---|---|---|---|---|
| Window chrome | 222235.png, source `main.json` | Custom title bar (no system caption), tab strip 42 px, window buttons drawn by the app at top-right | O,S,R | Native GPUI window, `titlebar: none` → done |
| Sidebar | screenshots, `main.json` | Brand row 46 px, Spaces with machine groups, Agents list, footer 69 px (Settings, Add machine) | O,S,R | spaces/agents/workspace-chrome mods → done |
| Sidebar width | `~/.config/herdr-app/layouts/.state/main.json` | **242 px is the person's own drag**; upstream default is 268 px | O,S | Keep default 268; resizable → done |
| Machine states | 222235.png, video | `This computer`, `<lan-server>` connected, `nod (detached)`, `<vps-ip> unreachable` | O,R | core machine state → done (connected + unreachable re-observed) |
| Terminal | screenshots | Live bash on remote host; Ghostty-rendered text | O,R | herdr-core PTY + libghostty-vt → done |
| Tabs | screenshots | Pill tabs, active one raised, close × on active | O,S,R | tabs mod → done |
| Splits | video ~20–40 s | Right/down splits, 4-pane grid, pane header (title + cwd) | O,R | recursive tab tree → done |
| Pane context menu | video | Rename, Split right, Split down, Zoom, Send right-clicks to pane, Close pane | O,S | menu mod → present (opened by right-click; not driven in automation) |
| Command palette | 222319.png | Grouped (Tab, Pane…), shortcut chips, Esc hint | O,R | palette frame mod → done |
| + menu / agent launcher | 044437.png, video | Terminal, "Start an agent" list with installed/not installed, New space, worktrees | O,R | new-menu mod + `knownAgents` → done (remote list matched reference exactly) |
| Files panel | 044311.png, video | Tree of the space's folder, header with folder name | O,R | files mod → done |
| Changes panel | 044357.png, video | Count badge, +/− totals, per-file status, unified diff, commit box; "Not a git repository" state | O,R | changes mod → done |
| Settings | video ~50–65 s | Look, Machines, Alerts, Updates, Privacy; Send feedback | O,R | settings frame mod → done (Privacy default changed to off) |
| Add machine | video | ssh-config hosts, "Added", typed `user@host` | O,S | machine-add mod; never installs silently → done |
| Close space confirm | video | "Close space?" Cancel / Confirm | O,S | confirm mod → present |
| Status bar | screenshots | machine name, agent count, "Ctrl+Shift+P commands" | O,R | workspace-status mod → done |
| Agent status | screenshots | "No agent status yet…" | O,R | OSC 7501 only; no fabricated states → verified (Claude launched, status stayed unreported) |
| Local PowerShell space | video (last frames) | `PS C:\Users\pmpks>` in a local space | O,R | pwsh 7 default shell → done |

## 3. Observations vs assumptions

- **Observed**: everything in §2 marked O.
- **Assumption (documented, not verified)**: the reference app is official Herdr 0.1.17 (the video's
  Settings → Updates shows "Herdr 0.1.17", "herdr-core 0.1.22"); Herdr REA is built from master after
  v0.1.17 (`e7c0296`), so small post-release changes may differ from the recording.
- Terminal cwd vs workspace root: the reference shows a terminal in `/etc/cloudflared/...` while Files
  shows `self-host`. The source confirms Files follows the space's first terminal / folder, not every
  terminal's cwd. Herdr REA keeps that rule.

## M06 reference reconciliation — 2026-11-24

The canonical reference directory remains read-only. The existing M01/M02 native screenshot and
video audit is retained as historical evidence. Reference source pins were read again; the
reference herdr-app clone is e7c0296, whereas REA contains the documented M05 integration of
2d1464e. No reference executable, APK or installer was run in this session.
Craft Anything's capture is a GitHub repository website and its login/platform/marketing pages.
The current rebuild_check again measures that website (16% alike); it is NOT_APPLICABLE to the
explicit native Linux product request. Recreating GitHub would violate the requested architecture.
No Linux screenshot or new visual parity score exists. See MILESTONE-06-TEST-REPORT.md.
