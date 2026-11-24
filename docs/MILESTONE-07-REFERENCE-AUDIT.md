# Milestone 07 reference audit

2026-11-24. What the web app was specified against, and what was not available.

## Scope reconciliation (roadmap)

| Source | M07 definition | Conflict |
|---|---|---|
| `reference/ChatGPT - Chat & Prompt/App Roadmap Planning.md` §333–339 | "Implement an Angular PWA; build a restricted authenticated gateway to `hc`; render terminal streams; support live resize, search, workspace views, SSH machines, file operations and agent status; publish behind HTTPS." Exit gate: a browser uses a real terminal without exposing the core directly. | none |
| `docs/MASTER-ROADMAP.md` row 07 | "Self-hosted web — out of upstream scope; needs its own design (no unauthenticated ports)" | none; the row is updated with the outcome |
| M07 prompt | adds Docker Compose, backup/restore, PWA, responsive/mobile, cross-device policy, CI | consistent extensions |

## Visual and behavioral references used

| Reference | Used for |
|---|---|
| Native Herdr REA (Linux build, this branch): screenshots at 1920×1080 | sidebar hierarchy, tabs, Files/Changes panels, palette, settings, agent rail, status bar |
| Windows REA screenshots (`docs/evidence/shots/*`, local) | welcome-state comparison (SSIM) and layout proportions |
| Desktop source | graphite palette (`src/settings.rs`), registry (`defaults/programs.json`), agent shell wrappers (`src/remote_shell.rs`), Files script (`defaults/mods/files/ops.js`), lost-program wording (`src/rea_lost.rs`), core protocol (`src/hc.rs`) |
| herdr-core 0.1.22 `hc schema` (OpenRPC) | the API the gateway calls; observer/resume semantics |
| Android XAPK (Herdr Mobile 0.4.3) — read-only audit from M03 (`docs/android/`) | mobile navigation (workspace switcher, full-screen terminal, key bar) and connection onboarding patterns; no assets, code or credentials reused |

The Craft Anything website check that compares GitHub's own web pages remains
**NOT_APPLICABLE**; it was not run or optimized for. The unrelated `website/` folder was not
touched.

## Not available

- Real phones and tablets, Safari/WebKit (WebKit needs system libraries not installed).
- A logged-in desktop session for side-by-side visual checks with the native app on the same
  screen; comparisons used captured frames.
- Official Herdr's own web or mobile clients beyond the static XAPK audit.
