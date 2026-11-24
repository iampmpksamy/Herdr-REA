# Remote Git integration

The Changes panel runs every Git command as an argument vector with `exec("git", args, { cwd, on })`,
so a space on another machine runs Git **there** with that machine's Git and identity. Since M03
the remote file save also lets the editor change files there.

| Action | Git command (same locally and remotely) |
|---|---|
| status | `git --no-optional-locks -c core.fsmonitor=false status --porcelain=v1 -z --no-renames --untracked-files=all` |
| branch | `symbolic-ref --short -q HEAD`, else `rev-parse --verify -q HEAD` → "detached HEAD" |
| diff | `diff HEAD --no-ext-diff --no-textconv --no-color -- <path>` |
| stage / stage all | `add -- <path>` / `add -A` |
| unstage | `restore --staged -- <path>`; before the first commit `rm --cached -q -- <path>` (index only) |
| discard (after confirmation) | `restore --source=HEAD --staged --worktree -- <path>` |
| commit staged only | `commit -m <message>` |

## Tested on the test server (Git 2.43.0) in a fresh fixture repo under `/tmp`

init → untracked status → stage → unstage before first commit → stage all → commit (the server's
own Git identity worked; no test identity needed) → remote editor save → `M a.txt` → diff HEAD →
stage + restore --staged → discard restores `one\ntwo\n` → detached HEAD gives symbolic-ref 1 /
verify 0 (the header's fallback). All as expected.

Never run remotely by Herdr REA: push, pull, fetch, reset --hard, clean, force operations.
