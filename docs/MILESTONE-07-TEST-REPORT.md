# Milestone 07 test report

2026-11-24, native Ubuntu 24.04.5 x86-64 (8 CPUs, 31 GiB), Rust 1.95.0, Node 22.23.5, herdr-core
0.1.22 (checksum-verified), Docker 29.10. Every test ran against a real gateway and a real core in
an isolated sandbox (own data folder, `HC_SESSION=rea-m07-*`, `XDG_*`); never the person's core,
home, `~/.ssh` or Trash. Raw evidence is local and gitignored (`docs/evidence/m07/`).

## Phase 0 — M06 closure evidence

| Check | Result |
|---|---|
| Source sync | GitHub has `72ff8b9`; the Windows repo fetched it as `origin/feature/m06-linux-desktop` (its `ac9739a` checkout is an ancestor; working tree untouched) |
| **Windows regression (GitHub `ci-windows`, M06 source)** | **514 passed, 5 failed, 1 ignored** — identical to the baseline; the same five names; "only the known upstream Windows failures failed" |
| Linux CI (`ci-linux`, M06 source) | 567 passed, 5 failed (the same five), 2 ignored; packages built, `SHA256SUMS: OK`, 70 MB artifact uploaded; job red as designed (no allow-list) |
| security-check on PR #1 | secrets/files PASS; dependency audit **ineffective** (see W1) |
| Linux font weights | static Geist weights: welcome SSIM layout 0.963 → 0.973, full 0.915 → 0.919; headings semibold like Windows |
| Linux desktop regression on this branch | 567 / 5 known / 2; other targets green; mods/Python/delegate green |
| Not done | merge, tag, publication; logged-in desktop; OS reboot; MSI/ZIP 0.6.0 build |

## Gateway

| Suite | Result |
|---|---|
| Unit (`cargo test`) | 20 passed: config, core capability check and framing, auth (setup token, sessions digest-only, revocation, rate limits, password change, backup), files confinement, BROWSE symlink refusal (executed), git path rules, registry rules, desktop shell-wrapper drift + executed launch, multi-viewer policy, cookies, addresses, ssh targets |
| End-to-end (`gateway/tests/e2e.mjs`) | **52/52**: auth and security negatives, real terminal (output, Tamil, true colour, resize, Ctrl+C), 50,000 lines in 0.15 s (~2.5 MB/s loopback), type→echo median 51 ms (upper bound: 50 ms polling), observers and take-over, close/reattach with the same pid and no replay, files incl. traversal/absolute/symlink/metacharacters/no-overwrite/trash, git status/stage/commit/option injection, agents registry, revocation closing an open terminal (4401), rate limit |
| SSH (`gateway/tests/ssh-e2e.mjs`) | **20/20** on disposable sshd containers |
| Agents (`gateway/tests/agents-e2e.mjs`) | **9/9**: Claude Code 2.1.331 none → working → done, reply "● OK" in the stream; Antigravity 1.5.8 blocked (trust/sign-in) reported and left unanswered; Codex/Claude/agy detected, OpenCode/Pi/Gemini/Copilot not installed |
| Lifetime (`gateway/tests/lifetime-e2e.mjs`) | **10/10**: gateway restart keeps the program (same pid, session valid); core restart ends it, browser told (`server_stop`), fresh shell, nothing re-run |

## Browser

| Suite | Result |
|---|---|
| Web unit (vitest) | 4 passed (incl. no input queue, observer cannot type, no reconnect after 4401/4000, `resumed=true`) |
| Playwright (`web/e2e`) in **Google Chrome 158**, **Playwright Firefox 159** and **Playwright WebKit 27.2** | **10 passed** (+2 skipped by design): setup/sign-in, real terminal by keyboard, reload keeps the pid, Files preview, Changes stage + explicit commit, palette, settings/sessions, sign-out with no API data in caches, **0 CSP violations** |
| Responsive (Chrome) | 360×800, 390×844, 768×1024, 1024×768: drawer + touch keys; 1366×768 … 2560×1440: docked; no horizontal overflow at any size |
| Machines UI (Chrome) | untrusted host → "Host key verification failed" + guidance; trusted → connected 0.1.22 |
| Not run | Edge, real Safari (macOS/iOS), real Android/iOS devices. WebKit ran after the person approved its system libraries |

## Deployment

| Check | Result |
|---|---|
| Image | `docker build` 143 s, 315 MB |
| Container | healthy; user `rea`; read-only rootfs; `cap_drop ALL`; no-new-privileges; pids 512; 2 GiB; published 127.0.0.1 only; not privileged; volumes only |
| e2e against the container | **52/52** |
| Backup → loss → restore | owner signs in again (200), workspace marker back; backups 0600 with SHA-256 |

## Remote CI (GitHub)

| PR | Head | Result |
|---|---|---|
| #1 (M06) | `ce9e62a` | ci-windows **514/5/1** (baseline); ci-linux 567/5 known/2, packages OK; security-check pass → merged `d6b308c`, tagged **v0.6.0** |
| #2 (M07) | `c53e28b` | ci-web **pass**: gateway 20, e2e 52/52, Playwright 10 (Chrome, Firefox, WebKit), image + compose smoke; ci-windows **514/5/1**; security-check pass (gateway audit clean, npm 0, desktop 19 reported); ci-linux 567/5 known/2 |

## Security tooling

`cargo audit` 0.23.0: gateway 0 advisories (142 crates); desktop app 19 pre-existing advisories
(W2). `npm audit`: 0 (prod and dev). Found that the CI's `cargo-audit` 0.21.2 scanned nothing (W1,
fixed). Details: [MILESTONE-07-SECURITY-REPORT.md](MILESTONE-07-SECURITY-REPORT.md).
