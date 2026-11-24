# Milestone 03 security report

## Pre-publication audit (repository)

| Check | Result |
|---|---|
| Private keys, tokens (`BEGIN … PRIVATE KEY`, `ghp_`, `github_pat_`, `sk-ant-`, `AKIA`, Slack) in any commit | none |
| `.env`, `known_hosts`, `id_*`, `.pem/.pfx/.p12`, APK/XAPK, MSI, `dist/`, `reference/`, `capture/` tracked | none |
| Server identifiers (LAN address, server host name, VPS address, account name, data paths) | found in the original M02 commit → redacted to `<lan-server>`, `<vps-ip>`, `<server-hostname>`, `<user>` in `e3fe533`; the unredacted commit is kept only on the local branch `backup/m02-unsanitized-local` (must never be pushed) |
| M03 docs and code | scanned: no server identifiers; M03 screenshots and remote-test JSON are gitignored |
| Generated mod helper files (`gpui-kit.d.ts`, `jsconfig.json`) | removed from `defaults/` before each build; CI refuses them |
| Upstream release/telemetry endpoints | never called (telemetry off; update check only for `HERDR_RELEASES_URL`; feedback disabled) |

## New attack surface in 0.3.0 and its controls

| Surface | Control |
|---|---|
| Remote file write | stdin to `hc file write` (no content in arguments); stale-text check; 1 MiB limit; core's atomic swap |
| Remote file operations | fixed script, arguments only; space-folder confinement; no `.`/`..`; never overwrite; delete → trash |
| Diagnostics | fixed read-only script; report omits target, user and host name |
| GitHub release check | only on click; unauthenticated GET to api.github.com; URL opened only under the fork's releases path; nothing downloaded |
| CI | actions pinned to SHAs (artifact actions tag-pinned, noted); read-only token except the draft-release job; herdr-core download hash-checked |

## Rules followed (from the brief)

No force-push, no push at all (refused by the workspace), no upstream upload, no release published,
no host-key bypass, no `known_hosts` or ssh config change, no secrets stored or logged, no remote
install/upgrade, no mutation outside disposable `/tmp` fixtures, Android protections not bypassed,
no XAPK or decompiled content committed, Craft Anything's approval settings untouched.

## Open items

Code signing (unsigned MSI: SmartScreen warns), artifact-action SHA pinning, the two-step remote
save race (documented in [SSH-SECURITY-MODEL.md](SSH-SECURITY-MODEL.md)).
