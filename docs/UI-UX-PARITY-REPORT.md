# UI/UX parity report (M02, build 0.2.0)

## Method (reproducible)

- Reference: the person's own screenshots of the official Herdr app in
  `reference/Windows App/UI-UX/` (native Windows, 1915–1919 × 1007–1010, 100 % scaling).
- Herdr REA: `herdr-rea shot` of the same state at 1919 × 1009, zoom 1, sidebar 242 px and panel
  357 px (the widths the person had saved in the reference app), same remote spaces on <lan-server>.
- Metric: Craft Anything `web_pixels_compare` with `common_area: true`, `tolerance: 16`:
  **layout similarity** (16 px tiles with matching mean colour) and **perceptual similarity**
  (mean SSIM of brightness). Images are native-vs-native; the GitHub web page is not used.
- The Craft Anything project's automatic "website" check compares against the herdr-app GitHub
  page; it is not applicable to this desktop app and is not used as parity evidence.

## Results (current build, recalculated — M01 numbers not reused)

| State | Reference | Herdr REA | Layout | Perceptual | Evidence id |
|---|---|---|---|---|---|
| Remote bash space | `222235.png` | `m02/30-parity-remote.png` | **99.5 %** | **97.5 %** | `ev_b25b3d88…` |
| Command palette | `222319.png` | `m02/31-parity-palette.png` | **99.3 %** | **97.7 %** | `ev_b8872962…` |
| Files panel (remote "nod" space) | `044311.png` | `m02/32-parity-files-remote.png` | 97.8 % | 91.1 % | `ev_23809bcb…` |
| Changes panel (remote "nod" space) | `044357.png` | `m02/33-parity-changes-remote.png` (pre-fix capture) | 95.9 % | 86.6 % | `ev_44524981…` |

## Known differences (and why)

| Difference | Reason |
|---|---|
| "Herdr REA" name and teal `>_` icon | intentional distinct identity |
| Files header has New file / New folder / Search / Refresh icons and a breadcrumb row | M02 features absent in the reference |
| Changes has a branch / staged / unstaged row, per-file stage (+) and discard (↺) controls, dot markers | M02 Git workflow |
| Local spaces differ ("REA renamed", "git fixture" vs "~") | test data |
| "Updated to 0.2.0 · What changed" corner note | first start after the version change; dismissable |
| + menu centred when opened by command | the reference opened it from the + button (anchored) |

## Interaction parity

Verified with window-targeted input: right-click context menus at the pointer, dialogs with Enter /
Escape, typing into inputs and the editor, panel buttons. Window controls (maximize / restore /
minimize, raise on relaunch) verified in M01 via Win32 state. Sizes 1920×1080, 1440×900, 1366×768
verified in M01; not re-captured for 0.2.0 (layout code unchanged). DPI 125 %/150 %: BLOCKED.

## Accessibility note

UI Automation exposes only the native title bar of the GPUI window (Window, TitleBar, Minimize,
Maximize, Close); the app's drawn controls are not in the accessibility tree (upstream limitation).
