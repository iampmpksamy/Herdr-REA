# Machine diagnostics

Settings → Machines → **Diagnose** (connected machines only). Read-only.

| Line | Source |
|---|---|
| machine, state, herdr-core there | `hc machine ls --json` |
| herdr-core here | the bundled core's version |
| round trip (3 runs) | wall time of `exec("true", [], {on})`: the full app → core → ssh → remote core → process path |
| system | `uname -srm` |
| uptime | `uptime -p` (or `uptime`) |
| hc on PATH | `hc --version` or `~/.local/bin/hc --version` |
| shell | `${SHELL##*/}` |
| home disk | `df -hP "$HOME"`: free of total |
| git | `git --version` |
| checked | ISO time |

The script is a fixed string in `defaults/frame/settings/main.js` (`DIAG_SCRIPT`); no setting or
name is put into it. The report leaves out the ssh target, user name and host name, so **Copy
report** is safe to paste into an issue.

Observed on the test server: round trips 82 / 55 / 54 ms; Linux x86_64; hc 0.1.18; bash;
git 2.43.0. A machine without `sh` (Windows remote) reports the error line instead of facts.
