# Herdr REA — security

Scope: Milestone 01 (Windows x64). The upstream herdr-app security and privacy notes (mods are
trusted code, what stays on disk) still apply and are kept unchanged in
[upstream-security.md](upstream-security.md).

## Findings and decisions

| Area | Status | Evidence |
|---|---|---|
| SSH host keys | Verified by the system OpenSSH client; never bypassed. An unknown host key was refused ("Host key verification failed") in a test with an empty `known_hosts` and `StrictHostKeyChecking=yes`. | TEST-REPORT §SSH |
| SSH secrets | Herdr REA stores no private keys or passwords. Machines are kept by herdr-core as target/name/host only; authentication is OpenSSH's (keys, agent, `~/.ssh/config`). A login that needs typing is refused with `needs_login` and the command to run yourself. | `hc machine ls --json`, TEST-REPORT |
| Remote installs | Never silent. Add machine reports `hc_missing` and tells the person to run `hc machine add` in a terminal, where herdr-core asks before copying itself. | `defaults/mods/machine-add/main.js` |
| Local API | No HTTP port. The window listens on `~/.config/herdr-rea/herdr-app.sock` (an AF_UNIX socket in the user's profile); herdr-core uses a per-session Windows named pipe owned by the user. | `src/control.rs`, herdr-core `docs/security.md` |
| Elevation | Installer is per-user (`Scope="perUser"`, MSI log: "no elevation required"); app runs as the user. No UAC, firewall or OS settings are changed. | `.tools/logs/msi-install.log` |
| Telemetry | Off by default; even when turned on, Herdr REA has no endpoint (never sends to Herdr's servers). Feedback is never sent. | `src/settings.rs`, `src/telemetry.rs`, `src/feedback.rs`; Settings → Privacy screenshot |
| Updates | No self-update (cannot be replaced by an official Herdr build). | `src/update.rs::checks_app` |
| Isolation from official Herdr | Own home folder and own core session; the person's `~/.config/herdr-app` and default core session are never written. | `src/rea.rs` |
| SSH config | Read only (to list hosts); never modified. | machine-add mod |
| Logs | `HERDR_APP_LOG` tracing to stderr only; no file logging of terminal content. herdr-core keeps its own state under the session directory. | `src/main.rs` |
| Code signing | **Unsigned.** No certificate is available; Windows SmartScreen may warn. Publisher identity is not verified. | RELEASE.md |
| Third-party code | Pinned commits/versions; downloads (Zig, herdr-core, ffmpeg) checked against published SHA-256 before use. | RELEASE.md |

## Known risks (no critical defects open)

- **Mods are trusted code** (upstream design): a mod can run programs and fetch URLs. Only the
  shipped mods are installed by default.
- **Clipboard writes from terminal programs (OSC 52)** are allowed by default (`clipboard_write`);
  reads are never allowed. Turn off in settings.json if unwanted.
- **Remote spaces are shared**: a remote machine's default core session holds one layout document
  that an official Herdr connected to the same machine also shows. Herdr REA doesn't hide this.
- The `NO_COLOR` environment variable, if set where the core starts, makes PowerShell print plain
  text (observed in testing; not a security issue).

## Reporting

Report Herdr REA issues at https://github.com/iampmpksamy/Herdr-REA/issues, not to the Herdr
maintainers.

## Milestone 02 additions

| Area | Rule | Evidence |
|---|---|---|
| File operations | One fixed script; requests as base64 JSON (no names in command lines); every target must resolve inside the space folder; never overwrite; never the space folder itself; delete → Recycle Bin after a confirmation naming the exact path | FILE-EXPLORER-ARCHITECTURE.md; traversal tests refused `..\`, `C:\Windows\Temp`, root delete |
| Remote files | Read/list/search only; changing files on another machine is disabled until M03 | Files menu shows them disabled |
| Editor saves | Atomic temp-file + rename via the app; refused when the file changed since loading; Overwrite is an explicit second choice | conflict test |
| Git | Argument-vector `exec` only; commit takes only staged changes; discard only tracked files with a committed version, after confirmation; never `clean`, `reset --hard`, push or config changes | GIT-INTEGRATION.md; commit/discard tests on a fixture repo |
| Search | `git grep`/`git ls-files` with arguments; dependency folders excluded; results capped at 400 | search tests |
| Test input | Window-targeted messages to the Herdr REA window only (`scripts/ui-input.ps1`); never the person's real pointer or other programs | — |
| Generated files | `herdr-app check` writes `.d.ts`/`jsconfig.json` into checked folders; these are ignored and removed from `defaults/` so they never ship | `.gitignore` |

No critical data-loss or command-injection defect is known. Known limit: closing an editor pane with unsaved text doesn't ask first (the ● shows); planned for M03.

## Milestone 03 additions

Remote writes (editor save, Files operations) go through herdr-core with contents on stdin or as
script arguments, confined to the space folder, never overwriting, and deleting to the machine's
trash. Diagnostics and the GitHub release check are read-only and run only when clicked. Full
review: [MILESTONE-03-SECURITY-REPORT.md](MILESTONE-03-SECURITY-REPORT.md),
[SSH-SECURITY-MODEL.md](SSH-SECURITY-MODEL.md).

## M06 security supplement — 2026-11-24

The Linux Files backend passes requests as JSON argv data and rejects lexical/resolved-parent
escapes, root operations and destination overwrites. Rename uses Linux RENAME_NOREPLACE; trash
uses GIO with no permanent removal fallback. This is not protection against a hostile process
concurrently swapping ancestor directories. Existing remote file-operation symlink/race handling
needs a separate audit; it was not silently advertised as hardened by the new local backend.
Unix viewer IPC now requires socket mode 0600 or refuses to serve; Linux execution remains
untested. The prepared package has no daemon, autostart, firewall, SSH-config or process-kill
maintainer scripts. Core/settings layout migration is not automatic. SSH checks remain upstream.
No signing credentials were inspected or created. No security certification or fully verified
Linux release is claimed; see MILESTONE-05-CLOSURE-REPORT.md for remaining gates.

## M06 Linux security review — measured on Ubuntu 24.04.5

Executed natively; details, reproduction and status in
[MILESTONE-06-SECURITY-REVIEW.md](MILESTONE-06-SECURITY-REVIEW.md). Fixed: remote Files
symlink-folder escape (High; also affects Windows users' remote spaces), control socket readable
by the group/world before chmod (now 0600 from creation), Rename/Move failing on FUSE/NTFS, and
tests that started the person's own herdr-core. Open and documented: shadowed `hc` in terminals
when a shell rc puts an official core first, manual bundled-core update, setuid/capability
programs invisible to the core, no protection against concurrent hostile directory swaps,
unsigned packages.
