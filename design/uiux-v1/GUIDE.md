# Herdr REA — UI/UX v1 (Ecosystem) — designer guide

> **Status (2026-12-09).** This is the brief the 0.8.0 canvas was drawn from, kept as a record. The
> canvas is now "OpTermix - UI/UX v1" and follows the code (desktop and Hub 0.9.1, Android app
> 0.10.0): what this guide says about the admin navigation, the phone's bottom tabs, QR pairing and
> browsers in the device list no longer describes it. The colour tokens and the format rules below
> still hold for the desktop and web boards.

Canvas root (write files here only): `ROOT=/home/pmpksamy/.tmp/codex/claude-1000/-DATA-Storage-Developer-FastSSD-Herdr-REA/5a6077cf-93a6-4ca3-a3e6-55c20cf9c39e/scratchpad/herdr-design`
Artboards live at `$ROOT/project/<Name>.dc.html`. Do NOT touch `$ROOT/project/canvas.json` (the lead writes it). Do NOT publish anything.

Reference files you MUST read first:
- Format rules: `/home/pmpksamy/.tmp/codex/claude-1000/-DATA-Storage-Developer-FastSSD-Herdr-REA/5a6077cf-93a6-4ca3-a3e6-55c20cf9c39e/scratchpad/artifact-files/5c5d4d12-1c4a-4dea-90b1-d677b1f41500/artifact-type/reference/format.md`
- Craft rules: `.../artifact-type/reference/craft.md` (same folder); diagrams: `.../artifact-type/reference/diagrams.md` (ONLY for diagram boards).
- Existing artboards = the visual vocabulary to follow exactly: `$ROOT/project/Main.dc.html` (desktop), `Desktop-Palette.dc.html`, `Web.dc.html`, `Tablet.dc.html`, `Mobile-Spaces.dc.html`, `Mobile-Terminal.dc.html`, `Mobile-Agents.dc.html`.

## The product (what you are designing)
Herdr REA is a desktop + web workspace for terminals and coding agents (Claude Code, Codex, OpenCode, Antigravity, Gemini CLI, Copilot CLI, Pi). Model: **Machine → Space → Tab → Pane (terminal)**. Terminals run in **herdr-core** on each machine and keep running when any window closes.
Version 1 "ecosystem" (milestone M08): ONE self-hosted **Herdr REA Hub** (`https://chatagent.6dainas.cloud`) with one owner account; devices **pair** with the Hub (desktop enters a 10-character code shown on the Hub, both screens show a 4×4 hex fingerprint to compare, owner approves); paired desktops run a small **connector** that only dials out; the Hub shows every machine, shared spaces (synced live), agents and a **Needs you** inbox; any client can **attach to the same live terminal**; one client at a time **controls** a terminal (others **observe**), with explicit **Take control**. Nothing typed is ever queued or replayed. Standalone (local-only) mode still works.
Admin & user management + invitations are part of this v1 UI design (owner invites people; roles Owner / Admin / Member / Viewer; per-machine access).

## Copy rules
Plain, short, product words: Machine, Space, Tab, Pane, Terminal, Agent, Needs you, Hub, Device, Pair, Controller, Observer, Take control, Connected, Synchronizing, Up to date, Offline, Conflict, Revoked, Sign-in required, Local mode. No lorem ipsum, no marketing, no emoji, no invented statistics. Realistic sample data only from this list:
- Owner: `pmpksamy` (Owner). Fictional people: `Arun Kumar` arun@example.com (Admin), `Divya Raman` divya@example.com (Member), `Karthik S` karthik@example.com (Viewer, invited, pending), `Meera N` meera@example.com (invitation expired).
- Devices: `PMPK-WIN11` (Windows 11 desktop, Herdr REA 0.8.0), `ubuntu-dev` (Ubuntu 24.04 laptop, 0.8.0), `Chrome on Windows` (browser), `Pixel 8` (Android, browser/PWA), `iPad Air` (Safari, browser).
- Machines: `PMPK-WIN11` (this device / enrolled desktop), `ubuntu-dev` (enrolled desktop), `Hub container` (the Hub's own core), `nas-test · 10.0.0.2` (SSH server), `build-box` (offline).
- Spaces: `herdr-core`, `website` (branch feat/hero), `nod`, `casaos-apps`, `rea-m08`.
- Agents: Claude Code (waiting: wants to run `cargo test -p herdr-core session::reconnect`), Codex (working 4m, nod), OpenCode (done, website), Gemini CLI (no status).

## Tokens (dark graphite — use these exact values)
- Backgrounds: app `#0f1012` (sidebar, mobile bg), main `#141518`, pane/terminal `#121316`, raised `#17181b`, control `#1e2024`, active tab `#24262b`.
- Lines: `#24262b` (dividers), `#2a2c31` (cards), `#34363c` (controls).
- Text: `#e7e7ea` primary, `#c4c6cc` secondary, `#9a9ca3` muted, `#858890` labels (all pass 4.5:1 on the backgrounds above).
- Accent teal: `#2dd4bf` (primary button bg with text `#04201c`; links), logo tile `#157a74`, teal tint bg `#1d3533` / `#26393a`.
- Attention (Needs you / waiting / warning): `#f5a55b` dot & button (text `#1d1206`), text `#f8c08a`, bg `#2a1f14`, border `#5a3d1c`.
- Working/info blue: `#7cb2ff` dot, text `#a9c9ff`, bg `#15243a`, border `#2b4a73`.
- Done/ok green: `#9fd17a` dot, text `#b9dc9f`, bg `#16301f`, border `#2f5a37`.
- Danger red: text `#ff9a9a`, button bg `#e5484d` with text `#ffffff`, bg `#3a1d1f`, border `#6e2c30`.
- Fonts: Inter (UI) + JetBrains Mono (terminals, codes, fingerprints, IDs). Load with one Google Fonts css2 `<link>` in `<helmet>` (`family=Inter:wght@400;500;600;700&family=JetBrains+Mono:wght@400;500`).
- Radii: controls 7–9px, cards 10–14px, chips 99px. Desktop body 13px, web 14px, mobile 15px. Spacing in multiples of 2/4.
- Logo: teal tile `#157a74` with the `>_` prompt stroke icon (copy the svg from Main.dc.html).
- Icons: inline stroke SVG (`stroke="currentColor"`, 2px), `aria-hidden="true"` when decorative. Never emoji.

## Sync / connection status chip (use everywhere the same way)
A pill: dot + label. `Local mode` (grey dot #858890, text #c4c6cc), `Connected` (green), `Synchronizing…` (blue), `Up to date` (green), `Offline` (grey, text #9a9ca3), `Conflict` (attention orange), `Revoked` (danger red), `Sign-in required` (attention orange). Controller/observer pills: `You control` (teal), `Observing · <device> controls` (blue) with a `Take control` button.

## Shared admin navigation (Admin pages — identical on every admin board)
Left sidebar 248px, bg `#0f1012`: logo + "Herdr REA Hub" + chip `Up to date`; section "Workspace": Home (href `Web.dc.html`), Spaces (href `Web-Workspace.dc.html`), Agents (href `#`), Machines (href `#`); section "Admin": Overview (`Admin-Overview.dc.html`), Users (`Admin-Users.dc.html`), Invitations (`Admin-Invite.dc.html`), Devices (`Admin-Devices.dc.html`), Audit log (`Admin-Audit.dc.html`), Security (`Admin-Security.dc.html`); bottom: signed-in owner card `pmpksamy · Owner`. The current page's item: bg `#1e2024`, text `#e7e7ea`, teal 2px left marker is NOT allowed (AI trope) — use bg + bold text instead. Nav items are real `<a href>` elements, 40px tall.
Admin boards are PAGES: root fluid (`min-height: 960px`, side menu + content as a `flex-wrap: wrap` row: menu `flex: 1 1 248px; max-width: 100%`, content `flex: 999 1 560px; min-width: 0`), wide tables inside an `overflow-x: auto` box.

## Mobile rules
390×844 fixed root. No fake status bar, no fake keyboard. Top padding 56px. Touch targets ≥44px. Bottom tab bar (4 items) exactly like Mobile-Spaces.dc.html: Spaces (`Mobile-Spaces.dc.html`), Agents (`Mobile-Agents.dc.html`), Machines (`Mobile-Machines.dc.html`), Settings (`Mobile-Settings.dc.html`); the current tab teal. Links are `<a href>` styled as the control.

## Format essentials (from the type; violations fail silently)
- Skeleton: `<!doctype html><html lang="en"><head><meta charset="utf-8"><title>…</title><script src="./support.js"></script></head><body><x-dc><helmet>…</helmet> ROOT </x-dc><script type="text/x-dc" data-dc-script data-props='{"$preview":{"width":W,"height":H}}'>class Component extends DCLogic { renderVals() { return {…}; } }</script></body></html>` — keep the support.js line EXACTLY.
- Close every non-void element; quote every attribute. All UI is markup (no innerHTML/script-built UI). `{{hole}}` = dotted lookup into renderVals only. Inline `style="…"` for everything visual; `<helmet><style>` only for `body{margin:0}`, `a{…}a:hover{…}`, `button,input{font:inherit;color:inherit}`.
- Fixed device mockups (tablet, mobile): root exactly W×H px. PAGES (desktop/web/admin screens): fluid root (no px width; px `min-height`), `expand: fill` set by the lead.
- Real `<button>`, `<a href>`, `<input>` with `<label>` (visually hidden label is fine: `position:absolute;left:-9999px`). `aria-label` on icon-only buttons. Text contrast ≥4.5:1.
- No HTML comments needed; no `<iframe>`; no global key handlers; no network except the Google Fonts link.
- Repeated rows MAY use `<sc-for>` over data from renderVals (with `hint-placeholder-count`), but headings, labels and button copy stay literal markup.
- Diagram boards: follow diagrams.md exactly (one positioned host, separate cards, one svg per straight arrow segment with its own marker id, aria labels).
