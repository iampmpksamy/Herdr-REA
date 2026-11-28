# Gateway architecture (`gateway/`)

```
browser ──HTTPS (reverse proxy)──► herdr-rea-gateway (127.0.0.1:8787)
                                      │  /api/v1 REST · /api/v1/attach WebSocket · static web app
                                      │  auth (SQLite gateway.db) · CSRF/Origin · limits · headers
                                      ▼
                         `hc connect` child (stdin/stdout, framed)   ← no socket exposed
                                      ▼
                         herdr-core (session REA_GW_CORE_SESSION, default herdr-rea-web)
                           │ terminals (Unix PTYs) · machine.exec · history · events
                           └─ OpenSSH ─► remote herdr-core on other machines
```

| Module | Responsibility |
|---|---|
| `config.rs` | Environment-only configuration, validated at start (bind, data, web, hc, core session, exact origins, workspace roots, cookie mode, session lifetimes, terminal limit) |
| `core.rs` | `hc connect` client: hello and capability check (generation 1, ≥ `distribution/core-version`, required methods), RPC with timeouts, stream routing, credit/resize/detach, reconnect on demand |
| `auth.rs` | Owner setup with the local token, Argon2id, sessions (SHA-256 stored), CSRF, expiry/idle/revoke, rate limits, audit, online backup, `user_version` migrations |
| `api.rs` | `/api/v1` handlers: guards, validation, explicit operations, structured errors |
| `ws.rs` | Terminal WebSocket: attach, controller/observer policy, credit after delivery, 30 s session re-check, heartbeats, close codes |
| `workspace.rs` | Files and Git via `machine.exec` on the owning machine; the desktop's REMOTE script; BROWSE script for list/preview |
| `registry.rs` | `defaults/programs.json` agents and the desktop's shell wrappers for detection and launch |
| `main.rs` | Startup (refuses root, first-run token), routing, security headers, request ids, graceful shutdown; `healthcheck`, `backup` subcommands |

Limits: request body 256 KiB; WebSocket message 64 KiB; 32 concurrent terminal streams
(`REA_GW_MAX_TERMINALS`); file preview 1 MiB; `machine.exec` timeouts 20–60 s; core frames ≤ 16 MiB;
RPC timeouts 10–60 s. Logs never include request bodies, tokens or terminal output; the one
exception is opt-in: with `REA_GW_LOG_SETUP_TOKEN=1` (CasaOS / 6DAiNAS-OS app) the one-time setup
token is logged at start-up until the owner account exists, after which it is deleted.

Configuration (environment): `REA_GW_BIND` (127.0.0.1:8787), `REA_GW_DATA`, `REA_GW_WEB`,
`REA_GW_HC`, `REA_GW_CORE_SESSION`, `REA_GW_ORIGINS`, `REA_GW_ROOTS` (`/path` or `machine:/path`,
comma separated), `REA_GW_COOKIE_SECURE`, `REA_GW_SESSION_HOURS`, `REA_GW_IDLE_MINUTES`,
`REA_GW_MAX_TERMINALS`, `REA_GW_LOG`, `REA_GW_LOG_SETUP_TOKEN` (0), `REA_GW_ALLOW_ROOT` (refused by default),
`REA_GW_GIT_WRITE` (empty: S14 narrowing, Git is read-only on every Hub-owned machine; a comma
list of `@hub` for the Hub core's own machine and Hub-SSH aliases turns stage, unstage and commit
on there, `/api/v1` and `/api/v2` alike; read at start-up, so change it and restart the Hub;
desktops decide with their own `git_write`).
