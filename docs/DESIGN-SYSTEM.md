# OpTermix — design system

Values come from the source (`defaults/layouts/main.json`, `src/settings.rs`, mods) and were
checked against the reference screenshots (1917–1919 × 1007–1009 px, 100 % scaling, zoom 1).

## Geometry (zoom 1, logical px)

| Element | Value | Reference check |
|---|---|---|
| Sidebar width | 268 default (min 44, max 480; < 160 draws a rail) | reference 242 = the person's saved drag; matched by `layout.resize` |
| Brand row | 46 | ✓ |
| Sidebar footer (Settings, Add machine) | 69 | ✓ |
| Tab strip / title bar | 42, window-draggable | ✓ |
| Tab pill | h 29, px 10, gap 7, radius 7, text 12.8 | ✓ |
| Work area padding / gap | 8 / 8 | ✓ |
| Pane card | radius 10, border 1 `border`, focus border 1 `accent`, gap 8, header 30 | ✓ |
| Terminal padding | 14 vertical, 12 horizontal | ✓ |
| Right panel (Files/Changes) | 368 default (280–900) | reference 357 = saved drag |
| Status bar | 28 | ✓ |
| Minimum usable window | sidebar folds to a 44 px rail; panes keep ≥ 1 column | see TEST-REPORT |

## Colour (theme "graphite", dark default)

| Token | Hex |
|---|---|
| background (terminals, cards) | `#17191d` |
| foreground | `#d2d4d9` |
| selection | `#394454` |
| ANSI 0–7 | `#45484f #dc8c95 #a6bd91 #d8be87 #96b2d7 #b5a2ce #8cbdc3 #d2d4d9` |
| ANSI 8–15 | `#818793 #f0a5ad #bad5a2 #ead2a1 #b0cbef #cbb7e6 #a4d5db #f0f0f2` |

Panel colours (`canvas`, `chrome`, `surface`, `raised`, `hover`, `selected`, `border`, `input`,
`muted`, `dim`, `accent`, status `working/blocked/done/idle`) are derived from the palette in
`src/settings.rs`; mods read them through `theme()`. Other presets: `ink`, `moss` (dark), `paper`
(light), plus `atom-one-dark` and `win98` files. Appearance: System / Light / Dark.

## Typography

| Use | Font | Size |
|---|---|---|
| Terminal | JetBrains Mono (bundled), weight 500 / bold 700 | 14 |
| UI | Geist (bundled) | 12–14 per mod |
| Ligatures | off by default | — |

## Icons

Lucide-style 14–15 px stroke SVGs in `defaults/mods/workspace-chrome/`, tinted with text colour.
Program icons (Claude Code, Codex, …) in `defaults/icons/`. **OpTermix's own mark**
(`assets/icons/optermix.*`, `defaults/frame/welcome/rea.png`, the web and PWA icons): the OpTermix
logo from `design/brand/` (mark #44E5AE on the ground #0B111A), derived by
`scripts/m09-s6-brand-icons.py` — deliberately different from the Herdr logo. Only the logo slot
uses the brand colours (`--logo`, `--logo-mark`); the UI tokens are unchanged. 0.8.0's mark (a
teal rounded square with a white `>_` prompt, from `scripts/make-rea-icon.ps1`) is no longer used.

## States

Spaces: selected row `selected` background, radius 7; machine rows show `+`, status dot
(connected green, unreachable grey + "unreachable"), chevron. Space suffixes: `(detached)`, folder
name. Agents: spinner (working), dot (blocked/done), nothing when unreported.

## Milestone 02 components

All reuse the theme tokens above (`theme()` in mods), the 12.5–13 px UI text and JetBrains Mono for code.

| Component | Geometry / tokens |
|---|---|
| Files toolbar icons | 24 px squares, radius 6, `muted` → `foreground` on hover; disabled = `dim` with a reason tooltip |
| Breadcrumb row | 26 px, 11.5 px text, `dim`; last segment `muted`; "follow terminal" in `accent` |
| Context menu (files) | 230 px popup, 28 px rows, radius 6, icons 14 px `muted`, separators 1 px `border` |
| File dialogs | 460 × 210–230 dialog, 36 px input radius 9 (`accent` border, `blocked` on error), 32 px buttons radius 8; destructive = `blocked` fill |
| Editor header | 34 px: ● `accent` dirty / ○ `dim` clean, name semibold, path `dim`, encoding chip 11 px, Save button 24 px (`solid` when dirty) |
| Editor strips (find, go to line, conflict) | 36 px on `chrome`; conflict text `blocked` |
| Changes branch row | 30 px, 11.5 px; detached HEAD in `blocked` |
| Changes row controls | 20 px buttons: + `ansi2`, − `ansi1`, ↺ `muted`; dots ● staged (`ansi2`), ◐ partly, ○ unstaged |
| Discard confirmation | inline strip, `raised` with `blocked` top border |
| Search popup | 760 px wide, 46 px input row, 26 px status row, 28 px results, match highlighted with `selection` |

## Milestone 03 components

The Diagnose report is a `raised` card with 12 px `muted` lines and the standard secondary buttons
(Copy report, Close); the OpTermix releases section reuses the Settings `heading` / `row` /
`button` styles. Remote files show `· <machine>` in the editor's status text. No new colours or sizes.

## M06 development supplement — 2026-11-24

The shared native UI and measured theme tokens are retained. Linux introduces platform-correct
folder/trash labels in the existing Files dialogs, not a redesigned layout. Native Linux fonts,
DPI, input, X11 and Wayland rendering have not been captured or measured. Existing Windows parity
numbers are historical and must not be reported as a new Linux score.

## Linux (M06)

The Linux build draws the same layouts, themes (graphite default), fonts (bundled JetBrains Mono
for terminals, the UI font as on Windows) and spacing; X11 and Wayland frames match the Windows
first-launch frame element for element (see the M06 test report for the measured comparison).
Linux differences, intentional or platform-imposed:

- Window controls: GPUI client-side decorations (minimise, maximise, close at the top right) on
  Wayland; on X11 the window manager decides. No Windows-style caption buttons are drawn.
- Text that names the OS: "Open containing folder" (not File Explorer), "Move to trash" (not
  Recycle Bin), "Linux x86-64" in About, Linux key labels (`ctrl shift p`).
- First window on small screens is limited to 95% × 90% of the screen (Linux only).
- Terminal text: Indic clusters are compressed to the cell grid and emoji are monochrome.
- Default UI zoom: the Windows reference was captured at 120 %; Linux starts at 100 % except on
  very wide screens (upstream `first_zoom`).
- Appearance "System" follows the desktop's light/dark preference (XDG portal over D-Bus). With no
  portal (minimal or remote sessions) GPUI reports light, so the paper theme opens; choose Dark
  in the welcome or Settings to get graphite there.

## Web (M07)

The browser app uses the desktop's tokens (chrome `#101114`, surface `#17191d`, active `#262629`,
focus `#96b2d7`, text `#d2d4d9`), the graphite terminal palette, and the bundled Geist and
JetBrains Mono (browsers render the variable weights). Layout: 268 px sidebar (spaces and agents),
compact tabs, terminal-first panes with a focus outline, 368 px Files/Changes panel, status bar,
command palette. Tablets: drawer sidebar and overlay panels. Phones: one full-screen terminal and a
touch key row. Linux desktop: static Geist Medium/SemiBold/Bold now give semibold headings
(welcome layout SSIM vs Windows 0.973).
## Web (M08)

The M08 web (UI/UX v1 "ecosystem" frames) keeps the graphite base and the native typography and
adds the ecosystem tokens (`web/src/styles.css`): app `#0f1012`, main `#141518`, pane `#121316`,
card `#17181b`, control `#1e2024`, active tab `#24262b`; lines `#24262b` / `#2a2c31` / `#34363c`;
text `#e7e7ea` / `#c4c6cc` / `#9a9ca3` / `#858890`; accent `#2dd4bf` on `#04201c`, logo tile
`#157a74`; attention `#f5a55b` (text `#f8c08a`, bg `#2a1f14`, line `#5a3d1c`); working/info
`#7cb2ff`; done/ok `#9fd17a`; danger `#e5484d`; space tiles `#4f7ee8`, `#8b5cf6`, `#e07a3f`,
`#13a89e`. One status chip vocabulary (Connected, Online, Synchronizing, Up to date, Offline,
Conflict, Revoked device, Authentication required); "Local mode" is desktop-only.

Layout: 1181 px and wider a top nav (Home, Spaces, Agents, Machines, Ctrl+K, sync chip, avatar
menu) and, in a space, the 268 px Spaces/Agents sidebar; 761-1180 px a docked 300 px sidebar (the
FigCraft tablet frame is 1180x820), no drawer; 760 px and narrower bottom tabs (Spaces, Agents,
Machines, Settings) with safe-area padding, a space or terminal fills the screen and shows the
key bar (Esc, Tab, Ctrl, Alt, arrows, Paste, Split, Find, Aa). Touch targets are 44 px or more.

For review: the FigCraft frames use Inter and Liberation Mono; the web keeps Geist and
JetBrains Mono, the same faces as the native app, so desktop and web read the same. Switching is a
two-line change in `styles.css` if the frames' fonts are preferred.
