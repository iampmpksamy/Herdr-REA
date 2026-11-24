# Editor architecture (M02)

Code: `defaults/mods/editor/main.js`, a pane mod opened with
`pane.split {direction:"right", mod:"editor", props:{file, on?, line?}}` from the Files panel
(Edit button, menu "Open in editor", double-click), a new-file dialog, search results, and
Settings (keys.json, settings.json).

## Text engine

`EditorState` / `Editor` from gpui-base (native GPUI): syntax highlighting (language from the file
extension), line numbers, folding, selection, clipboard, undo/redo, scrollbars. Colours come from
the theme's ANSI palette so the editor follows the person's theme.

## Load

`readTextFile` (UTF-8, up to 1 MiB). Refused with a message: missing file, NUL bytes (binary),
≥ 1 MiB. The BOM and the line-ending style (CRLF if the file has any CRLF, else LF) are recorded;
the editor works on LF text.

## Save

`writeTextFile(path, text, expected)` — the app's atomic writer: it re-reads the file, refuses if it
no longer equals `expected` (the text loaded or last saved), writes a temporary file, checks again
and renames over the target. Herdr REA restores the BOM and line endings before writing.
On refusal the editor shows "Changed on disk since you opened it" with **Reload from disk** and
**Overwrite** (overwrite re-reads the current content and uses it as `expected`, so it replaces
exactly what is there now). Saving with no changes does nothing.

## Keys and state

Ctrl+S save, Ctrl+F find (case-insensitive, match count, F3/Shift+F3), Ctrl+G go to line, Esc closes
the find/go-to strip. The same actions are palette entries (`editor.save`, `editor.find`,
`editor.goto`) for a shown editor. The header shows ● when there are unsaved changes, the line
ending, encoding/BOM and read-only state.

The editor is a pane: it survives tab switches and window restarts (the pane and its props are kept
with the tab), reloading the file from disk when it starts again. Unsaved text is **not** kept
across a window restart (documented limit). Files on another machine are editable since 0.3.0 and save through herdr-core ([REMOTE-FILES-ARCHITECTURE.md](REMOTE-FILES-ARCHITECTURE.md)).

## Known limits

- No "Save As"; no prompt when closing a pane with unsaved changes (the pane closes; the ● shows
  beforehand). Remote saving shipped in M03; the rest stays planned.
- Each "open" adds a pane even if the file is already open in another one.
- Encodings other than UTF-8 are not converted (non-UTF-8 bytes show as replacement characters
  and the file would be rewritten as UTF-8 — avoid editing such files).
