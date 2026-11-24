# Herdr REA gateway protocol — `/api/v1` and `rea-terminal.v1`

Version 1 (gateway 0.7.0). Same origin as the web app. JSON bodies ≤ 256 KiB. Every response
carries `x-request-id`; `/api` responses are `Cache-Control: no-store`. Errors:
`{"error": {"code": "<code>", "message": "<text for a person>"}}`.

## Authentication

| Rule | Detail |
|---|---|
| Session | Cookie `__Host-rea_session` (behind HTTPS; `rea_session` for plain-HTTP localhost tests), `HttpOnly; SameSite=Strict; Path=/` |
| Changes | `POST`/`DELETE` need an allowed `Origin` and header `x-csrf-token: <csrf>` from `login`/`me` |
| WebSocket | Allowed `Origin` and the session cookie; subprotocol `rea-terminal.v1` |
| Codes | `unauthenticated` 401, `bad_origin`/`bad_csrf`/`setup_refused` 403, `rate_limited` 429, `bad_request` 400, `refused` 422 (a refused path, a git or core message), `core_unavailable` 503, `busy` 503, `internal` 500 |

## Endpoints

| Method and path | Auth | Purpose |
|---|---|---|
| `GET /health` | none | `{"status":"ok"}` (no version or detail) |
| `GET /ready` | none | `{"ready": bool}` — core reachable (503 when not) |
| `GET /setup` / `POST /setup {token, username, password}` | Origin | first-run owner creation with the local setup token |
| `POST /auth/login {username, password}` | Origin | sets the cookie; returns `{username, csrf}` |
| `POST /auth/logout`, `GET /auth/me`, `POST /auth/password {current, new}` | session | password change revokes other sessions |
| `GET /sessions`, `DELETE /sessions/{id}` | session | list and revoke browser sessions |
| `GET /admin/info` | session | gateway/core status, origins, roots, audit tail |
| `GET /machines`, `POST /machines {target, name?}`, `POST /machines/{name}/connect`, `DELETE /machines/{name}?confirm=remove` | session | herdr-core machines over its OpenSSH |
| `GET /terminals` | session | live terminals (address, name, cwd, state, status, foreground, labels, pid) |
| `POST /terminals {kind: "shell"\|"agent", agent?, task?, machine?, cwd?, name?, cols?, rows?}` | session | start a shell or a registered agent |
| `DELETE /terminals/{address}?confirm=end` | session | end the program (never on browser close) |
| `GET /agents?machine=` | session | registry with `installed: true/false/null` from that machine's shell |
| `GET /files/roots`, `GET /files/list?machine=&path=`, `GET /files/preview?machine=&path=` | session | inside configured roots; preview ≤ 1 MiB, text only |
| `POST /files/change {machine?, op, path, to?}` | session | `new-file`, `new-folder`, `rename`, `move`, `duplicate`, `delete` (to trash) |
| `GET /git/status`, `GET /git/diff?file=&staged=`, `GET /git/worktrees` (`machine`, `path` = a root) | session | |
| `POST /git/stage {machine?, root, file, stage}`, `POST /git/commit {machine?, root, message}` | session | explicit actions only |
| `GET /attach/{address}?cols&rows&mode=observe\|take&resumed=true` | session, WebSocket | terminal stream |

Addresses are `tN` or `machine/tN`; machine names `[A-Za-z0-9._-]{1,64}` not starting with `-`.

## WebSocket `rea-terminal.v1`

| Direction | Frame | Meaning |
|---|---|---|
| server → browser | text `{"type":"hello","protocol":"rea-terminal.v1","mode":"control"\|"observe","terminal":{address,cols,rows,state}}` | attached; up to 2000 lines of history follow as output |
| server → browser | binary | terminal output bytes (UTF-8 may split across frames) |
| server → browser | text `{"type":"exit","reason","exit_code"}` then close 4000 | the program ended (e.g. `reason: server_stop` after a core restart) |
| server → browser | text `{"type":"lost","reason"}` | the core connection dropped; reattach with `resumed=true` |
| server → browser | text `{"type":"control","mode":"observe","reason"}` then close 4001 | another device took control |
| server → browser | close 4401 | the session ended (revoked, expired, idle) — sign in again |
| server → browser | text `{"type":"error","message"}` | e.g. typing while observing |
| browser → server | binary | typed bytes (controller only; ≤ 64 KiB per message) |
| browser → server | text `{"type":"resize","cols","rows"}` (10–500 × 4–300), `{"type":"ping"}` | controller only for resize |

Flow control: the gateway credits herdr-core only for bytes delivered to the browser, so a slow
browser slows that terminal, not memory. Heartbeat: gateway WebSocket ping every 30 s (with the
session re-check), browser `ping` every 25 s. Input is never buffered for later delivery; after a
reconnect nothing is replayed. Closing the socket detaches; the program keeps running.
