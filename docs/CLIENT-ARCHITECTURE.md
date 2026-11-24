# Client architecture

```
┌──────────────────────── Herdr REA (Windows, GPUI) ────────────────────────┐
│ window.rs / model      layouts (JSON)      keys.json      settings.json   │
│ terminal.rs (libghostty-vt)                                               │
│ mods (QuickJS + gpui-kit): spaces, tabs, files, editor, changes, search,  │
│                            settings (machines, updates, diagnostics) …    │
│ host API: exec · hc · readTextFile · writeTextFile{on} · watchFolder …    │
└───────────────┬───────────────────────────────────────────────────────────┘
                │ named pipe, HC_SESSION=herdr-rea
        bundled herdr-core 0.1.22 ──ssh──► remote herdr-core (any version ≥ 0.1.13)
```

| Concern | Lives in | Platform-specific? |
|---|---|---|
| Drawing, input, windows | GPUI (vendored) | per OS backend |
| Terminal emulation | libghostty-vt (Zig) | no |
| Workspace model, commands | Rust (`src/`) | no |
| Features (panels, dialogs, settings) | JavaScript mods in `defaults/` | only where a mod shells out (Files ops: PowerShell locally on Windows, `sh` remotely) |
| Terminals, SSH, files on machines | herdr-core | no (core is per OS) |
| Identity (home, session, app id, icon) | `src/rea.rs`, `build.rs` | no |

Porting to macOS/Linux: the Rust and mods build there already upstream; Herdr REA-specific work is
the local Files operations (a POSIX twin of the PowerShell script — the remote `sh` script is that
twin), the packaging (dmg / AppImage), and the identity paths. Android is a separate client
([MOBILE-INTEGRATION-PLAN.md](MOBILE-INTEGRATION-PLAN.md)).
