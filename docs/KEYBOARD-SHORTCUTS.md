# Keyboard shortcuts (M02)

Source of truth: `defaults/keys.json` (installed as `~/.config/herdr-rea/keys.json`). Settings →
Shortcuts lists every binding, searchable, and marks global keys a terminal binding overrides;
"Edit keys.json" opens it in the editor. Edits apply live; mistakes go to `keys.error`.

## Defaults (Windows)

| Keys | Action |
|---|---|
| Ctrl+Shift+P | command palette |
| Ctrl+Shift+H | **find in workspace (new in 0.2.0)** |
| Ctrl+Shift+K | go to space or tab |
| Ctrl+Shift+T / Ctrl+Shift+N | new tab / new space |
| Ctrl+Shift+W | close tab |
| Ctrl+Tab, Ctrl+PageDown, Alt+] / Ctrl+Shift+Tab, Ctrl+PageUp, Alt+[ | next / previous tab |
| Ctrl+Shift+O / Ctrl+Shift+E | split right / down |
| Alt+H/J/K/L | focus pane left/down/up/right |
| Ctrl+Shift+B | toggle sidebar |
| Ctrl+Shift+F | find in the focused terminal |
| F2 | rename tab |
| Ctrl+, | settings |
| Alt+1…9 | select space |
| Esc | close the top dialog or popup |
| Editor (focused): Ctrl+S, Ctrl+F, F3/Shift+F3, Ctrl+G, Esc | save, find, next/previous, go to line, close strip |

Plain Ctrl+letters (Ctrl+C, Ctrl+V on Windows terminals pastes via the app, Ctrl+R, Ctrl+A…) stay
with terminal programs unless bound. Ctrl+F is *not* bound globally so shells and TUIs keep it;
the editor handles its own Ctrl+F/Ctrl+S only while it has focus. Ctrl+Alt is AltGr on Windows
and is never used for defaults.

## Upgrades

Untouched keys files from 0.1.4–0.1.17 (`src/keys/shipped/`) upgrade to the new defaults; any edit
keeps the person's file (they then add Ctrl+Shift+H themselves if wanted).

## Validation

Invalid JSON or unknown commands → `keys.error` and a toast when pressed; JSON objects can't hold
duplicate keys in one section; Settings → Shortcuts flags cross-section overrides.

## Verification status

Bindings verified by listing (`keys()` in Settings) and upstream key tests. Live Ctrl/Shift chords
were **not** injected (window-message input can't set modifier state); Enter, Escape and typing
were verified with window-targeted input. Marked IMPLEMENTED_UNTESTED for chord presses.
