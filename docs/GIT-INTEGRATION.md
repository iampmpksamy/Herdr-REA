# Git integration (M02)

Code: `defaults/mods/changes/main.js`. Git is the person's installed `git`; every call is
`exec("git", [args…], { cwd: repoRoot, on: machine })` — an argument list, never a shell string —
so file names with spaces, Unicode or shell characters are passed exactly. On another machine the
same calls run there (`on`), never local Git against a remote path.

## Status

- Repository root: `git rev-parse --show-toplevel` from the shown folder (nested repositories are
  separate: the nearest one wins). Not a repository → "Not a git repository".
- `git status --porcelain=v1 -z --no-renames --untracked-files=all` (shared scan with Files).
- Index (X) and work-tree (Y) columns are kept: **staged** = X set; **unstaged** = Y set or
  untracked; **conflict** = U/AA/DD. Rows show the status letter (A/M/D/U) and a dot:
  ● staged, ◐ partly staged, ○ not staged. Header: branch (or "detached HEAD", or "no commits yet"),
  staged and unstaged counts, +/− totals.
- Renames appear as a deletion plus an addition (`--no-renames`, kept for the shared scan).
- Diff: `git diff HEAD -- path` (`--cached` / work tree before the first commit); new files shown
  as all-added; binary → "Binary file"; 1,500-line / 4,000-character display limits.

## Actions (each only when clicked)

| Action | Command |
|---|---|
| Stage file | `git add -- <path>` |
| Unstage file | `git restore --staged -- <path>` (no commits yet: `git rm --cached -q -- <path>`) |
| Stage all | `git add -A` |
| Unstage all | `git reset -q` (no commits yet: `git rm -r --cached -q -- .`) |
| Commit | `git commit -m <message>` — **only staged changes**; refuses an empty message or nothing staged; shows the new short id |
| Discard file | after an inline confirmation naming the file: `git restore --source=HEAD --staged --worktree -- <path>`; offered only for tracked files with a committed version |

Never done: `git clean`, `reset --hard`, push, force operations, changing Git config. Missing author
identity is reported from Git's own message. Untracked files are removed from the Files panel
(Recycle Bin), not by Discard. Operations are serialized (one at a time; buttons ignore repeats
while busy).

## Palette

`changes.stage-all`, `changes.unstage-all`, `changes.commit` (focuses the message), `changes.refresh`
for a shown Changes panel.

## Known limits

Hunk/line staging, conflict resolution, branch switching, stash, push/pull: not in M02.
