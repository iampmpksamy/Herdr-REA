# Gateway security controls

| Control | Implementation | Verified by |
|---|---|---|
| No default credentials, no first-visitor takeover | one-time `setup-token` (0600, private data folder), removed after use; setup inside a DB lock | unit test; e2e (wrong token 403, second setup 403, other Origin 403) |
| Password storage | Argon2id (argon2 0.6 defaults), ≥ 12 characters, ≤ 1024 bytes; constant-time-ish failure path (dummy verify) | unit tests |
| Sessions | 256-bit random token, cookie `HttpOnly; SameSite=Strict` (+ `__Host-`/`Secure` behind HTTPS); DB stores SHA-256 only; 12 h absolute, 2 h idle; revoke one/all others; password change revokes others | unit tests; e2e |
| CSRF | per-session token, header `x-csrf-token`, constant-time compare; required on every POST/DELETE | e2e (missing token 403) |
| Origin | exact allow-list (`REA_GW_ORIGINS`, no wildcards) for changes and WebSocket upgrades | e2e (other Origin 403, cross-site WebSocket refused) |
| Rate limiting | 5 failed logins / 10 min per address, 30 overall | unit + e2e (429) |
| No generic execution | terminals: `kind` shell or a registry agent id; argv built by the gateway; agents in the machine's shell with arguments as data | e2e (`argv` and `/bin/sh` refused); unit (literal `a; rm -rf x`) |
| Files confinement | configured roots; lexical + physical-parent checks on the owning machine; never overwrite; trash | e2e local (traversal, absolute, symlinked folder) and remote over SSH |
| Git | fixed commands, `--` before paths, option-like paths refused, fsmonitor/pager/external diff off, commit only on request | unit + e2e |
| SSH | herdr-core + OpenSSH; targets validated (no options/shell chars); host keys never accepted from the browser | SSH e2e (unknown/changed key refused, `-oProxyCommand` refused) |
| Resource limits | body 256 KiB, WS message 64 KiB, 32 terminal streams, preview 1 MiB, credit-based backpressure, timeouts | e2e (50k lines), code review |
| Headers | CSP (`script-src 'self'`, `connect-src 'self'`, `frame-ancestors 'none'`, `object-src 'none'`, `base-uri 'self'`), nosniff, `X-Frame-Options: DENY`, `Referrer-Policy: no-referrer`, Permissions-Policy, COOP/CORP, HSTS when all origins are https, `no-store` on /api | e2e; browsers report 0 CSP violations |
| Process | refuses to run as root; container non-root, read-only rootfs, `cap_drop: ALL`, `no-new-privileges`, pid/memory/cpu limits, 127.0.0.1 publish, no Docker socket | `docker inspect` in deployment test |
| Data at rest | data folder 0700, `gateway.db` 0600, backups 0600 with SHA-256 | deployment test |
| Logging | no bodies, tokens, terminal output; core stderr discarded; audit table (setup, login, failures, revocations, password change). One opt-in exception: with `REA_GW_LOG_SETUP_TOKEN=1` (default 0; the CasaOS / 6DAiNAS-OS app sets 1 because it gives no shell) the one-time setup token is logged at every start while no owner exists. Creating the owner deletes the token file, so a logged token stops working, but the line stays in the container log: set it back to 0 after setup | code review (`gateway/src/main.rs` setup-token branch, `gateway/src/auth.rs` `ensure_setup_token`/`setup`); no unit test |
| Dependencies | `cargo audit` 0.23.0: gateway 0 advisories; `npm audit`: 0 | security report |
