# Machine manager (Settings → Machines)

| Control | What it does | Calls |
|---|---|---|
| Machine row | name, target, state dot (connected / connecting / reconnecting / needs login / unreachable), remote `hc` version | `hc machine ls --json` |
| Diagnose (M03, connected machines) | read-only report: core versions both ends, 3 timed round trips, OS, uptime, shell, home disk free, git version; **Copy report** | `exec` on that machine ([MACHINE-DIAGNOSTICS.md](MACHINE-DIAGNOSTICS.md)) |
| Update (shown when the remote core is older) | copies this computer's herdr-core there; terminals keep running | `hc machine update` — only when clicked |
| Rename / Remove (with confirmation) | rename the machine; remove it from the list (its terminals keep running there) | `hc machine rename` / `rm` |
| needs login | shows `hc machine login <name>` with Copy, to run in the person's own terminal | — |
| Add a machine | picker of ssh-config hosts; unknown host keys and passwords are handled in the person's terminal | `machine-add` mod |
| ⚠ logout | Linux server stops programs at logout: shows the administrator's `loginctl enable-linger` command | — |

Host-key and authentication states are decided by OpenSSH through herdr-core; the manager shows
them and never bypasses them. See [SSH-SECURITY-MODEL.md](SSH-SECURITY-MODEL.md).

## Core compatibility (observed)

| Local core | Remote core | Terminals | exec | file read | file write | Notes |
|---|---|---|---|---|---|---|
| 0.1.22 (bundled) | 0.1.18 | PASS | PASS | PASS | PASS (mode kept, no temp files left) | Update offered (older remote) |
| 0.1.22 | < 0.1.13 | — | — | — | — | upstream: update so children end with their parent |
| 0.1.22 | none | — | — | — | — | `hc machine add --install` (person's choice) |
