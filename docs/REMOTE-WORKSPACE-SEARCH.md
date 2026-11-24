# Remote workspace search

The search overlay (Ctrl+Shift+H) searches the shown space's folder on that space's machine.

| Step | Command (`exec`, `on` = the space's machine) |
|---|---|
| in a repo? | `git rev-parse --is-inside-work-tree` |
| file names | `git -c core.quotepath=off ls-files -z -co --exclude-standard -- . <excludes>` (60 s limit) |
| text | `git -c core.quotepath=off grep -n -I -i -F --null --no-color -m 20 --untracked --exclude-standard -e <query> -- . <excludes>` (120 s limit) |
| not a repo | no file-name pass; text via `git grep --no-index` (needs Git on that machine) |

Results are capped at 400; Cancel stops waiting; Enter opens the editor at the line, now
**editable** for remote files (M03).

Tested on the test server in the fixture repo: `ls-files` returned `a.txt`, `b.txt` (NUL-separated),
`grep` returned `b.txt␀1␀needle here`. Queries travel as an argument, never through a shell.
