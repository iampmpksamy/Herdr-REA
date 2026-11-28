# Milestone 07 security report

2026-11-24, native Ubuntu 24.04.5. Threat model: [WEB-THREAT-MODEL.md](WEB-THREAT-MODEL.md);
controls: [GATEWAY-SECURITY.md](GATEWAY-SECURITY.md). Every row was executed, not inferred.

## Negative tests (all refused as intended)

| Attack | Result |
|---|---|
| Unauthenticated REST (`/terminals`) | 401 |
| Unauthenticated WebSocket | refused before upgrade (no hello, no bytes) |
| Cross-site WebSocket hijacking (foreign Origin + valid cookie) | refused |
| CSRF: change without token / foreign Origin | 403 `bad_csrf` / 403 `bad_origin` |
| First-user takeover: wrong token, second setup, foreign Origin | 403 each |
| Brute force | 429 after 5 failures |
| Revoked session (REST and an open terminal) | 401 at once; terminal closed with 4401 within the 30 s check |
| Session replay after logout | 401 (server-side revocation, not just cookie deletion) |
| Generic exec: `{kind:"program", argv:["rm","-rf","/"]}` | 400 |
| Agent injection: `agent: "/bin/sh"`, `"claude; rm -rf ~"` | 400 |
| Path traversal `ws/../outside`, absolute `/etc/passwd` | refused |
| Symlinked folder escape (local and remote, preview and create) | refused; nothing written |
| Shell metacharacters in names `x $(touch PWNED) & ; \`id\`.txt` | created literally; no `PWNED` |
| Overwrite by rename | refused |
| Git option injection `--output=/tmp/x` | refused |
| SSH: unknown key, changed key, `-oProxyCommand=…` target | refused |
| Observer typing into a controlled terminal | refused by the gateway and the core (`touch OBSERVER_RAN` never ran) |
| Service worker caching private data | none: cache holds static files only after logout; API 401 |
| CSP | 0 violations in Chrome and Firefox (after removing Angular's inline critical-CSS script and allowing `base-uri 'self'`) |

## Findings during M07

| # | Severity | Finding | Status |
|---|---|---|---|
| W1 | High (process) | **Security CI audited nothing**: `cargo-audit` 0.21.2 (pinned in `security-check.yml`) cannot parse CVSS 4.0 advisories and stopped before scanning, while the step still passed on PR #1. | FIXED `e6d0057`: 0.23.0; gateway audit blocking; npm audit added |
| W2 | Medium | Desktop app `Cargo.lock` (pre-existing, also in 0.5.0/0.6.0): 19 RustSec advisories, e.g. rustls 0.23.43 (4, ≤ medium; used by the app's HTTPS client), rsa 0.10.0-rc.18 Marvin (medium; via the QuickJS mod runtime's crypto), crypto-bigint/ctutils timing; quinn-proto/quinn-udp (not compiled on Linux). | OPEN, reported in CI; fix needs a desktop lockfile update validated on Windows (recommended next: `cargo update -p rustls` and the crypto crates) |
| W3 | Medium | Gateway could not start agents found by detection (service PATH lacks `~/.local/bin`). | FIXED `ccf933f` (desktop's shell wrappers) |
| W4 | Low | `gateway.db` was created 0644 (folder 0700). | FIXED `1bc1084`: 0600 |
| W5 | Low | Strict CSP blocked Angular's critical-CSS inline script and `<base href>`. | FIXED: inlining off, `base-uri 'self'` |

No critical or high-severity gateway vulnerability is open. Gateway: `cargo audit` 0 advisories
(142 crates); web: `npm audit` 0 (production and development).

## Limitations (documented, not claimed)

Single owner only; HC_SESSION is not an authorization boundary. Files operations are not
hardened against concurrent hostile directory swaps. Git hooks of a repository run on commit (as on
the desktop). Desktop + browser on one shared core: the gateway coordinates browsers; desktop
windows remain ordinary core viewers. The WebKit engine was tested (Playwright); real Safari and real mobile devices were not.
