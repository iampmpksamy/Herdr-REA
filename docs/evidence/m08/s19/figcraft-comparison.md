# FigCraft parity: web screenshots against the FigCraft design (gate 24)

Written after S19 (2026-11-28), for the person's review. It compares the M08 web screenshots in
[`docs/evidence/m08/shots`](../shots) with the FigCraft design
[`design/herdr-rea-uiux-v1.figcraft`](../../../../design/herdr-rea-uiux-v1.figcraft), using the
exported board images in [`design/figcraft-uiux-v1/previews/`](../../../../design/figcraft-uiux-v1/previews)
(the converter scores those exports at a mean of 1.51 % pixels off the canvas,
`design/figcraft-uiux-v1/score.json`).

**How it was made.** Read only, 2026-11-28 (post-S19): the design board and the first web
screenshot named for each frame in section 1, and the Approve a device pair in section 2, were opened
and compared by eye, side by side, at their stored size (18 images). Screenshots marked "(not
opened)" are related captures listed for the person's review. Nothing was rendered again, so no heavy job ran. The screenshots are the
S16 to S19 Playwright captures (Chromium) against a sandbox Hub. The sandbox has one machine (the
Hub's own core) and no paired desktop in most captures, so the data shown is thinner than the
design's sample data. That is a difference in content, not in layout, and it is not counted
below.

**The 7 frames.** Gate 24 names "the 7 FigCraft frames". These are the 7 frames of the first,
hand-built FigCraft file (`design/herdr-rea-ui.figcraft`, `ECOSYSTEM-GAP-AUDIT.md` section 9). The
UI/UX v1 file has a board for each of them, with the same names. Section 1 compares those 7.
Section 2 covers the other web, tablet and mobile boards of UI/UX v1 that have a web screenshot.

Legend: **Matches** = same structure, tokens and wording within a few pixels. **Differs** = a
visible gap that is not a decision. **Deliberate** = a documented decision (ADR, design system
or security rule); these need the person's acknowledgement, not a fix.

## 0. Decisions for the person

| # | Choice | Design | Web today | Where it is decided |
|---|---|---|---|---|
| F1 | **Fonts** | Inter (UI) and Liberation Mono (terminal, code). FigCraft has no Inter Medium or JetBrains Mono, so the file uses Inter SemiBold and Liberation Mono (`design/README.md`) | Geist (UI) and JetBrains Mono, bundled (`web/src/styles.css:4-5,66-67`), the same faces as the native desktop app | `docs/DESIGN-SYSTEM.md` "Web (M08)": switching is a two-line change in `styles.css`. **The person chooses**: keep Geist and JetBrains Mono (web and desktop read the same), or switch the web to Inter and Liberation Mono (matches the frames) |
| F2 | **Answer buttons for real agents** (Approve, Deny, Yes, Always, No, "Yes, run it", "Always for cargo test") | Drawn in 6 places: Home banner, Tablet sidebar card, Mobile terminal card, Mobile Agents card, Web Hub and Desktop workspace answer bars | Not built for real providers. The inbox offers Open terminal and Mark seen; answers exist only through the test-only adapter. No "Always" anywhere | ADR-18 (`docs/ARCHITECTURE-DECISIONS.md:263`), TM-24. **The person acknowledges** (HANDOFF section 5, item 5) |
| F3 | **Tokens** | Teal accent `#2dd4bf`, attention orange `#f5a55b`, graphite surfaces | The same values, taken from the frames (`docs/DESIGN-SYSTEM.md` "Web (M08)") | Nothing to choose unless the person wants the M07 graphite-only palette back |

## 1. The 7 frames

### 1.1 Web Hub · Ecosystem home (was "Web · Browser access"), 1440 x 1040

Design: `Web Hub - Web Hub · Ecosystem home.png`. Web: `Web-home-chromium.png` (1440 x 900).

| | |
|---|---|
| Matches | Top bar: logo tile, "Herdr REA" with the "Web" pill, Home/Spaces/Agents/Machines nav with the active pill, search field with the Ctrl+K hint, the green "Up to date" chip, avatar. Greeting line "Good evening, <name>" with the counts line below. "New terminal" (outlined) and "Start an agent" (teal, filled) buttons at the top right. Machine cards: dot, name, "on the Hub" or connector tag, the OS and core line, spaces and agents counts. "Recent spaces" table with coloured letter tiles, Machine, Agent with status dot, Last active and a teal row action. "Sync health" card with the Hub chip, rows and the "Nothing you type is queued or replayed" note. Card radius, line colours and spacing |
| Differs | Order: the web shows Machines, then Recent spaces and Sync health, then Devices at the bottom; the design puts Devices first, then Machines. The Recent spaces table has a **Folder** column where the design has **Branch**, and the row action reads **Open** where the design says **Resume**. The admin button ("Admin" with a shield) is not in the top bar (the M08 Hub is single-owner; admin screens are design only, `design/README.md`). Machine cards add "seen 33 s ago" on the card itself. Sync health rows differ: "Last message, Machines online, Live terminals, Protocol" against "Last sync, Pending changes, Conflicts, Protocol", and the link reads "Details" rather than "Audit log". The search placeholder says "Search spaces, terminals…" against "Search spaces, files…" |
| Deliberate | No Approve button on the "waiting for you" banner (F2: the web offers Open terminal). Fonts (F1) |

### 1.2 Web Hub · Terminal workspace, 1440 x 900

Design: `Web Hub - Web Hub · Terminal workspace.png`. Web: `Web-Workspace-split-chromium.png`,
`Web-Workspace-chromium.png`; `Web-Workspace-observing-chromium.png` (not opened).

| | |
|---|---|
| Matches | 268 px Spaces sidebar with machine headers (icon, name, "on the Hub" or "connector", status dot) and letter-tiled spaces; the Agents list at the bottom of the sidebar; tab strip with "+"; panes with a header (terminal icon, name, folder), the blue "Observing · … controls" pill and a "Take control" button; the observer footer line ("Typing is off while you watch. Nothing you type is queued."); the status bar with "Attached to t<n> · pid <n>" and "Ctrl+K commands"; the focused pane's teal outline |
| Differs | The web adds a top nav row (Home/Spaces/Agents/Machines) above the workspace where the design shows a breadcrumb "PMPK-WIN11 / rea-m08" in the top bar; the web puts the breadcrumb on the second row with **Split right, Split down, Files, Changes** as text buttons, where the design has a right-hand icon rail (Changes with a count badge, Files) and a "2 devices attached" indicator. The web adds per-pane split and close icons. The design's status bar shows "1 needs you · 1 working"; the web shows the machine and the sync chip instead. The sidebar footer (Pair a device, Admin, Settings) is not in the web sidebar (they live in the top nav and avatar menu). Tab status dots (orange/blue) are not shown on web tabs |
| Deliberate | The answer bar under an agent's pane ("Yes, run it", "Always for cargo test", "No, tell Claude") is not built (F2). The whole-width "Watching · Chrome · Linux is in control" banner above the panes is an M08 addition for the lease (TM-11/TM-23 wording) not drawn in the design. Fonts (F1) |

### 1.3 Desktop · Workspace (connected), 1440 x 900

Design: `Windows desktop - Desktop · Workspace (connected).png`. This is a **desktop** frame (the
native app, not the web). The web analogue compared is `Web-Workspace-chromium.png`; the native
desktop itself is the M02/M06 parity work (`docs/UI-UX-PARITY-REPORT.md`) and S8's screenshot
`s19-s8-web-space-on-desktop.png`.

| | |
|---|---|
| Matches | The same sidebar grammar on the web (machine header, tiles, Agents list with status words "done", "waiting", "working 4m"), the "Waiting for you" pill vocabulary, the teal focus outline, the status bar on the bottom edge |
| Differs | The web has no "Needs you · 1" card at the top of the sidebar (the web shows needs-you on Home and in Agents). The design's top-right "Hub" chip with the connection dot is the web's top-bar sync chip. The status bar's "Connected · Up to date · This computer · 1 needs you · 1 working" is reduced on the web to the machine and the sync chip |
| Deliberate | Approve/Open card and the answer bar (F2). Fonts (F1). The desktop frame's native features (Alt+N, Ctrl+Shift+P) are the native app's, not the web's |

### 1.4 Desktop · Command palette + Changes, 1440 x 900

Design: `Windows desktop - Desktop · Command palette + Changes.png`. Web:
`Desktop-Palette-web-chromium.png` (the web palette over the Changes panel);
`Web-Workspace-changes-chromium.png` (not opened).

| | |
|---|---|
| Matches | Centred palette over a dimmed workspace with a search field; "Split right" first, "Split down" second, the selected row highlighted; the Changes panel on the right with the branch name in the header, per-file status letters and "+" stage buttons, the commit message field and a teal Commit button at the bottom |
| Differs | The web palette has no keyboard-shortcut column (Ctrl+Shift+O, Ctrl+Shift+E) and no footer hint row ("↑↓ move · Enter run · Tab show shortcut"); rows carry a "Space" group label on the left instead. The extra rows "Split right with Claude Code" and "Split right on nas-test" are not offered. The Changes panel has no STAGED/CHANGES sections with counts and no "main ↑1" ahead count; the commit button reads "Commit" rather than "Commit 1 file". The open diff with line numbers (left side of the frame) is not shown in the web capture |
| Deliberate | Git writes on the live Hub stay off (owner decision 2026-11-28, open item 27(k)); the commit shown was on the sandbox Hub's own machine with `REA_GW_GIT_WRITE=@hub` |

### 1.5 Tablet · Terminal + key bar, 1180 x 820

Design: `Tablet - Tablet · Terminal + key bar.png`. Web: `Tablet-Split-chromium.png`,
`Tablet-chromium.png` (1180 x 820).

| | |
|---|---|
| Matches | Docked sidebar (300 px on the web, about 330 px in the frame) with the logo row and a "+" button, machine groups with tiles; terminal-first main area; tab strip; "Files" and "Changes" in the top right of the main area |
| Differs | **No key bar at 1180 px.** The web shows the touch key bar (Esc, Tab, Ctrl, Alt, arrows, Paste, Split) only at phone widths (`[touch]="phone()"`, `web/src/app/pages/space.html:188`); the frame shows it on the tablet too. The web sidebar adds the Home/Spaces/Agents/Machines/Settings nav at its top and a sync chip, search and sign-out at its bottom. Changes has no count badge ("Changes 4") |
| Deliberate | The "Claude Code needs you" card with Approve/Deny in the sidebar (F2). Fonts (F1) |

### 1.6 Mobile · Spaces, 390 x 844

Design: `Mobile - Mobile · Spaces.png`. Web: `Mobile-Spaces-chromium.png`;
`Mobile-Spaces-needs-chromium.png` (not opened).

| | |
|---|---|
| Matches | Large "Spaces" title, "+" button (the web's is outlined, the design's teal), grouped list cards per machine with an uppercase machine header and status dot, letter tiles, "1 tab · <folder>" subtitles, status dots on the right, the bottom tab bar Spaces/Agents/Machines/Settings with the teal active tab, safe-area spacing |
| Differs | The web has no search button in the header and shows the "Up to date" chip there instead. Rows carry a chevron (">") the design does not draw. The design's subtitles show the branch ("3 tabs · main"); the web shows the folder ("1 tab · ws"). The Agents tab has no count badge on the web capture (the design shows "1"), and this capture has no needs-you banner (its agent had finished; `Mobile-Spaces-needs-chromium.png`, not opened, is the capture with one). The footer line "Terminals keep running when this page is closed." is a web addition |
| Deliberate | Fonts (F1) |

### 1.7 Mobile · Terminal, 390 x 844

Design: `Mobile - Mobile · Terminal.png`. Web: `Mobile-Terminal-own-chromium.png`;
`Mobile-Terminal-watching-chromium.png` (not opened).

| | |
|---|---|
| Matches | Back chevron with the space name and "<machine> · <branch or tab>" subtitle, the "…" menu, the tab strip with the active tab pill, a full-width terminal, the bottom key bar with Esc, Tab, Ctrl, arrows and the teal **Aa** key |
| Differs | The web adds a control row ("You're in control" + Release; the watching capture's Take control row was not opened) and, for a terminal kept at another device's size, a "Fit to this screen" row; neither is in the frame. The web key bar has Alt and Split where the frame has a down arrow; the frame has one more arrow |
| Deliberate | The "Claude Code is asking" card with Yes / Always / No (F2). The control and fit rows come from the lease rules (gate 15, TM-11): they are kept on purpose |

### 1.8 Mobile · Agents inbox, 390 x 844

(Counted in the 7 frames as the 7th; numbered 1.8 because 1.3 is the desktop frame.)

Design: `Mobile - Mobile · Agents inbox.png`. Web: `Mobile-Agents-chromium.png`.

| | |
|---|---|
| Matches | "Agents" title with "<n> running on <n> machines", the NEEDS YOU, RUNNING and START AN AGENT sections, a tinted needs-you card with the agent name, time ("12 s ago"), the space and machine line and two buttons, a RUNNING list with status words on the right ("done"), the bottom tab bar with Agents active |
| Differs | START AN AGENT is a machine selector plus one button per detected agent (the sandbox has Codex) where the design shows three agent buttons in a row; the needs-you card here is a "finished" (green) card because the capture's agent finished, where the frame shows a "waiting" (orange) card with the command preview |
| Deliberate | **Open terminal and Mark seen instead of Approve / Deny / ">"** (F2, ADR-18). Fonts (F1) |

## 2. Other UI/UX v1 boards with a web screenshot

Only "Approve a device" was opened side by side in this pass. The other rows name the matching
screenshot so the person can review them; they were **not compared** here.

| Board | Screenshot | Compared | Notes |
|---|---|---|---|
| Web Hub · Approve a device | `Web-Approve-chromium.png` | yes | **Matches:** title and lead line, "Pairing window open" card with the large code, "expires in", Close window; the "<device> wants to join" card with the orange "Waiting for you" pill and the 4 x 4 fingerprint grid; the confirm checkbox; Approve device and a red Deny; the right column "How pairing works" (3 steps, same wording) and "Paired devices · n" with Manage. **Differs:** the design shows an Admin sidebar (Workspace and Admin sections, owner card) and a breadcrumb; the web uses its top nav (single-owner Hub). The design asks for the password inline ("Confirm with your password") and shows "Access" toggles (remote access, sync workspace metadata); the web asks for the password in a step-up dialog ("Approving asks for your password", `Web-stepup-chromium.png`) and says the access choices are made on the desktop, with an optional Name field. **Deliberate:** the access toggles live on the desktop (the desktop's policy decides what the Hub may do: DEVICE-PAIRING.md, TM-03/TM-05) |
| Web Hub · Sign in | `Web-Login-chromium.png`, `Mobile-Login-chromium.png` | no | |
| Mobile · Machines | `Mobile-Machines-chromium.png` | no | |
| Mobile · Settings | `Mobile-Settings-chromium.png`, `Web-Settings-*-chromium.png` | no | |
| Mobile · Pair this phone | `Mobile-Pair-chromium.png` | no | |
| Tablet · Ecosystem home | `Tablet-chromium.png`, `Tablet-Home-chromium.png` | partly | `Tablet-chromium.png` was opened for 1.5: the Home of 1.1 in the docked-sidebar layout |
| Tablet · Split workspace | `Tablet-Split-chromium.png` | partly | opened for 1.5 |
| Admin · Overview, Devices, Security, Audit log | `Admin-*-chromium.png` | no | the Users, People, Invite and User detail boards are design only (single-owner Hub, `design/README.md`) |
| Ecosystem map, Flows, UX principles, Linux app and other Windows desktop boards | none | — | not web screens |

## 3. Summary

- **Matches:** the information architecture of all 7 frames (top nav or bottom tabs by width,
  sidebar grammar, cards, tables, status chips, the colour tokens and spacing) and every mobile
  frame's layout.
- **Differs, fixable in the web if wanted** (none is a gate requirement; listed for the person's
  review): Home section order and the Branch column (1.1); the workspace's right-hand rail and tab
  status dots (1.2); palette shortcut hints and footer, Changes sections and counts (1.4); the
  tablet key bar at 1180 px (1.5); search button and agent badge on mobile Spaces (1.6); key bar
  keys (1.7).
- **Deliberate, needs the person:** fonts (F1) and the missing answer buttons for real agents
  (F2, ADR-18). The lease banners, control rows, fit row and step-up dialogs are M08 security
  additions that the frames do not draw.

Gate 24 stays **PARTIAL** after this document: its target also needs the person's review of the
screenshots, fonts and tokens (HANDOFF section 5, item 6) and the ADR-18 acknowledgement (item 5).
