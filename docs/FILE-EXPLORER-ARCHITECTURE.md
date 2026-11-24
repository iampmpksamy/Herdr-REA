# File explorer architecture (M02)

Code: `defaults/mods/files/` — `main.js` (panel), `menu.js` (right-click menu), `dialog.js`
(new/rename/delete dialogs), `ops.js` (operations). One mod draws all three views, chosen by
`props().view` (`null` panel, `"menu"`, `"dialog"`), so the menu and dialogs share `ops.js`.

## Which folder is shown

1. The focused terminal pane's live folder (`panes()[i].cwd`), else the space's folder.
2. Unless the person browses: the breadcrumb segments and the ↑ button set an override for the
   current space/pane; "follow terminal" clears it. Switching space or pane clears it too.
The workspace root (space folder), the folder shown and each terminal's cwd are distinct values.

## Listing and refresh (upstream, kept)

- Local Windows: `Get-ChildItem -LiteralPath … -Force` (hidden files included, `.git` skipped,
  links checked for their target); Unix/remote: a fixed `sh` script with the path as an argument.
- Limits: 500 entries per folder, 5,000 total (message shown when reached).
- Git marks from one shared `git status --porcelain -z` per repository.
- Changes are picked up by `watchFolder` (recursive on Windows) plus polling while the window is
  focused (10 s, slower after slow scans); watches are cancelled when the folder changes.
- **M02:** an explicit refresh (after any file operation, the Refresh button or palette command)
  lists again immediately even when the window is in the background, and reloads an open preview.

## Operations (`ops.js`)

| Operation | How | Safety |
|---|---|---|
| New file | `FileMode.CreateNew` | refuses if it exists |
| New folder | `Directory.CreateDirectory` after existence check | refuses if it exists |
| Rename | `File/Directory.Move`; case-only renames go through a temporary name | refuses an existing target; never the space folder |
| Duplicate | `File.Copy(…, overwrite=false)` / `Copy-Item -Recurse` to "name copy", "name copy 2"… | never overwrites |
| Move | `File/Directory.Move` (API only, no UI in M02) | refuses an existing target |
| Delete | `Microsoft.VisualBasic.FileIO` → **Recycle Bin** | dialog names the exact path; never the space folder |
| Reveal | `explorer.exe /select,"path"` | read-only |
| Copy path / relative / name | GPUI `cx.write_to_clipboard` (M06: no PowerShell; same on Linux) | read-only |

All requests go to one fixed PowerShell script as base64-encoded JSON in an environment variable
(no names in the command line, so no quoting or injection). Every target is resolved with
`GetFullPath` and must be inside the space folder (`OrdinalIgnoreCase`, Windows semantics), so
`..\` escapes and absolute paths elsewhere are refused. Names are validated (reserved characters,
reserved device names, trailing dot/space).

Another machine's files: listing, preview and search work (on that machine); create/rename/
duplicate/delete are shown disabled with the reason — remote writes need M03's authorized remote
test setup. Remote paths are never interpreted as Windows paths.

## Known limits

- Drag-and-drop move between folders is not implemented (move exists in `ops.js` only).
- Long paths beyond 260 characters depend on Windows' long-path setting.
- File metadata (`info` op) is available to code but not yet shown in the panel.

## Milestone 03

Remote machines now get new file/folder, rename, move, duplicate, delete (to that machine's trash) and info through a fixed POSIX `sh` script: see [REMOTE-FILES-ARCHITECTURE.md](REMOTE-FILES-ARCHITECTURE.md). The disabled-with-reason note above applies to 0.2.0 only.
