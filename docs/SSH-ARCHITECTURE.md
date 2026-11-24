# SSH architecture (audit, M03)

Herdr REA has **no SSH code of its own**. Every remote action goes through herdr-core (`hc`),
which reaches other machines with the system's OpenSSH client (or a `--via` command).

```
Herdr REA window ──named pipe (HC_SESSION=herdr-rea)──► local herdr-core 0.1.22
                                                          │ OpenSSH (ssh), your ~/.ssh/config,
                                                          │ keys, agent and known_hosts
                                                          ▼
                                                remote herdr-core (hc connect)
                                                          │
                                                   terminals, exec, files
```

## What the app sends where

| App feature | Call | Remote side |
|---|---|---|
| Remote space / tab / split | core layout document + `hc run --on` | remote core starts the terminal |
| Mods' `exec(cmd, args, {on})` | `hc exec --json --on <m> --timeout <s> -- cmd args…` (argument vector) | remote core runs it, returns stdout/stderr base64 |
| `readTextFile(path, {on})` | a fixed `sh` reader through `exec` (regular files only, 1 MiB limit) | |
| `writeTextFile(path, text, expected, {on})` (M03) | read + compare, then `hc file write --on <m> -- path` with the text on stdin | core swaps the file in whole, keeps its mode, follows symlinks |
| Files operations (M03) | fixed `sh` script via `exec`, paths as arguments | |
| Machine list / add / login / update / rename / rm | `hc machine …` | |

## Verified facts (evidence in [TEST-REPORT.md](TEST-REPORT.md) §5 and [MILESTONE-03-TEST-REPORT.md](MILESTONE-03-TEST-REPORT.md))

- Host keys come from OpenSSH `known_hosts`; an unknown key with strict checking is refused
  ("Host key verification failed"), and the machine is not added.
- Authentication failures become state `needs_login`; nothing is stored.
- Wrong port / unreachable host become `unreachable` with OpenSSH's message.
- A local 0.1.22 core works with a remote 0.1.18 core for `exec`, `file read` and `file write`.
- No private-key contents reach Herdr REA; it only ever sees machine names and targets.

## Files Herdr REA never writes

`~/.ssh/config`, `~/.ssh/known_hosts`, keys, and the ssh agent. Removing a machine
(`hc machine rm`) removes it from the core's list only.

See [SSH-SECURITY-MODEL.md](SSH-SECURITY-MODEL.md), [MACHINE-MANAGER.md](MACHINE-MANAGER.md).
