# OpTermix brand assets (M09)

| File | Use |
|---|---|
| `optermix-icon.svg` | Master app icon: dark rounded square (#0B111A) with the green (#44E5AE) terminal mark. Use it for 64 px and up. |
| `optermix-icon-small.svg` | The same icon with thicker lines, for 16–48 px (taskbar, favicon, tray). |
| `optermix-icon-square.svg` | Full square, no rounding: PWA maskable icon, Apple touch icon. |
| `optermix-mark.svg` | The mark only, on a transparent background. |
| `icons/optermix-icon-<n>.png` | 16–1024 px. 16–48 px are rendered from the small variant. |
| `icons/optermix-icon-square-<n>.png` | 180 (Apple touch), 192 and 512 (PWA). |
| `icons/optermix-mark-<n>.png` | Mark only, 512 and 1024 px. |
| `icons/OpTermix.ico` | Windows icon: 16, 24, 32, 48, 64, 128 and 256 px. |
| `optermix-logo-wordmark.png` | The owner's full logo: mark, "OpTermix" (with a green "x") and the tagline "One Terminal. Infinite Agents. Anywhere." The raster original. |
| `optermix-logo.svg` | The same full logo as a vector (1448 × 1086, on #0B111A). |
| `optermix-wordmark.svg` | "OpTermix" alone, white with the green "x", transparent: for dark backgrounds. |
| `optermix-wordmark-light.svg` | "OpTermix" alone in #0B111A with the green "x": for light backgrounds. |
| `compare.png`, `compare-small.png` | The owner's original icon next to the clean set. The original had a stray white bar bottom-left and no transparency. |

The SVG masters redraw the owner's logo mark exactly (2026-11-29). The owner's originals are in `reference/OpTermix - Logo & Icons/`, outside the repository. Brand colours are #44E5AE and #0B111A.

The wordmark SVGs are made by `scripts/m09-wordmark.py` from Montserrat Bold (name) and SemiBold
(tagline), SIL Open Font License 1.1 (https://github.com/JulietaUla/Montserrat). The letters are
converted to outlines, so the SVGs need no font installed; the font files are not in the repository.
