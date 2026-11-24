# Web app architecture (`web/`)

Angular 22 standalone components with signals, built by `@angular/build` into static files the
gateway serves from the same origin (so the strict CSP and `SameSite=Strict` cookies apply).

| Part | File | Role |
|---|---|---|
| API client | `core/api.ts` | `fetch` with same-origin cookies, CSRF header on changes, structured errors, offline signal; nothing in localStorage |
| Terminal stream | `core/terminal-socket.ts` | `rea-terminal.v1`: control/observe, reconnect with backoff (`resumed=true`), no reconnect after exit or a revoked session, **no input queue** |
| Terminal view | `ui/terminal-view.*` | xterm.js 6 (graphite palette, JetBrains Mono, unicode11, search, fit), touch key row, take-control banner, state overlay; OSC 8 links never open |
| Panels | `ui/panels.*` | Files (list, preview as text, new/rename/duplicate/delete-to-trash, copy path) and Changes (status, diff, stage, explicit commit) per configured root |
| Pages | `pages/` | setup, login, workspace (sidebar machines → spaces → terminals, agent rail, tabs, split, palette, launcher), settings (gateway, machines, sessions, password, audit) |
| Routing | `app.routes.ts` | guard: first run → `/setup`, no session → `/login` |
| PWA | `ngsw-config.json`, `public/manifest.webmanifest` | service worker caches static app files only; `/api/**` excluded from navigation; no data groups |

Layouts: ≥ 1101 px docked 268 px sidebar, optional 368 px right panel; 761–1100 px drawer sidebar
and overlay panels; ≤ 760 px one full-screen terminal, touch key row (Ctrl, Alt, Esc, Tab, arrows,
Home, End, PgUp, PgDn, Paste, Find), `interactive-widget=resizes-content` for the soft keyboard.
Design tokens are the desktop's (sampled from the native app; graphite terminal palette from
`src/settings.rs`); fonts are the bundled Geist and JetBrains Mono (OFL).

Spaces: the browser shows terminals grouped by the core label `where` (set by the desktop), so
desktop spaces on a shared core session appear; spaces themselves (layout documents) are not
edited from the browser in M07.
