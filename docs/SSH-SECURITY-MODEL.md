# SSH security model

| Threat | Control | Owner | Verified |
|---|---|---|---|
| Man-in-the-middle on first or later connection | OpenSSH `known_hosts`, strict checking; unknown/changed keys refused; Herdr REA has no "accept anyway" button and never edits `known_hosts` | OpenSSH via herdr-core | PASS (refused with empty known_hosts, M01) |
| Changed host key after a rebuild | the sidebar offers Connect only when a *different core identity* answers; the person must run the ssh/known_hosts fix themselves | herdr-core + upstream UI | documented |
| Password or passphrase stored | never stored by the app; `hc machine login <name>` runs in the person's own terminal | herdr-core | PASS (`needs_login`, nothing stored) |
| Secrets in command lines / logs | remote commands are argument vectors; file contents go on stdin (`hc file write`) or base64 JSON; diagnostics print no host, user or address | Herdr REA | code review + diagnostics output |
| Shell injection through file names | remote Files ops: one fixed `sh` script, names as `$1…$5`; tested with `it's $HOME;x.txt` | Herdr REA | PASS |
| Path escape | remote ops refuse paths outside the space folder and any `.`/`..` segment | Herdr REA | PASS (2 refusals) |
| Silent overwrite of a remote file | editor compares the file with what it loaded before writing; conflict shows Reload / Overwrite | Herdr REA | PASS |
| Unwanted remote install / upgrade | only `hc machine add --install` or Settings → Update, both explicit | person | Update never clicked in tests |
| Destructive delete | remote delete moves to `~/.local/share/Trash` (freedesktop), never `rm` | Herdr REA | PASS (fixture trash) |
| Telemetry leaking machine names | telemetry off by default and Herdr's endpoints never used | Herdr REA | M01 |

Known gap: the editor's compare-then-write on a remote file is two steps; a change landing in the
milliseconds between them is not caught (the write itself is atomic). Local saves re-check inside
the same lock right before the rename.
