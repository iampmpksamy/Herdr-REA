# Remote files architecture (M03)

## Editor save on another machine

`writeTextFile(path, text, expected, { on })` (Rust, `src/mods.rs` `write_remote`):

1. Refuse text over 1 MiB.
2. Read the file there (same bounded reader as `readTextFile`) and compare with `expected`
   (`null` = must not exist). Different → "The file changed outside Herdr…" → the editor shows
   **Changed on disk since you opened it** with Reload / Overwrite.
3. `hc file write --json --on <machine> -- <path>` with the text on **stdin** (never on a command
   line). herdr-core swaps the file in whole, keeps its mode, follows symlinks, makes missing folders.
4. Overwrite re-reads the current text and passes it as `expected` (the person chose to replace it).

The editor keeps BOM and CRLF/LF as on local files; the header shows `LF · UTF-8 · <machine>`.

## Files panel operations on another machine

`defaults/mods/files/ops.js` `REMOTE`: one fixed POSIX `sh` script run with
`exec("sh", ["-c", REMOTE, "sh", op, root, path, to, urlPath], { on })`.

| Operation | Rule |
|---|---|
| new file / new folder | refuse if anything (even a dangling link) has the name; file created with noclobber |
| rename / move | inside the space folder; refuse an existing target; never the space folder itself |
| duplicate | "name copy.ext", "name copy 2.ext", …; folders copied recursively with modes |
| delete | moved to `${XDG_DATA_HOME:-~/.local/share}/Trash/files` with a `.trashinfo` (restorable, freedesktop spec); never `rm` |
| info | size, modified time, writable, symlink |
| reveal, copy to clipboard | this computer only (copy uses the local clipboard for remote paths) |

Every path must start with the space folder and contain no `.`/`..` segment. Names are typed by the
person and checked by `badName` (no `/`, `\`, control characters, reserved names).

## Tests (fixture `/tmp/herdr-rea-m03-*` on the test server, isolated core session) <!-- name-check: keep (the M03 test fixture name) -->

Editor via the app API: create, read back, save with correct expected, stale expected refused,
create-over-existing refused, final content correct (6/6). Editor UI: typed + Save → remote content
changed; out-of-band change → conflict banner, remote untouched; Overwrite → replaced.
Files ops: 17/17 including refusals (outside root, `..`, existing target, space folder) and a name
with `'`, `$` and `;`. Evidence: [MILESTONE-03-TEST-REPORT.md](MILESTONE-03-TEST-REPORT.md).

Not done: driving the remote Files *panel* UI (it needs a remote space, which would be written into
the server's shared layout document that the person's official Herdr also shows).
