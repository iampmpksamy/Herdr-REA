# Milestone 04 plan and outcome

Target: Herdr REA 0.4.0 — coding agents. Baseline: [MILESTONE-04-BASELINE.md](MILESTONE-04-BASELINE.md).
Status legend: DONE, PARTIAL, BLOCKED (needs the person), NOT RUN, TODO.

Rule kept from the reference roadmap: an agent's status comes only from its own OSC 7501 report.
Herdr REA never guesses a status from screen text.

## Decisions (the person, 2026-11-24)

- Real-agent tests: launch each installed agent in the REA test session and send one trivial prompt
  (small quota use).
- Delegation: a **Delegate…** dialog only. Nothing is written to `~/.config/herdr-core/templates`
  (shared with official Herdr).

| # | Step | Status |
|---|---|---|
| 01 | Baseline | DONE |
| 02 | **Unreported state**: a terminal running a known agent with no 7501 report is listed as `unreported` ("Not reporting"), never alerts, never counts as working | DONE (only while a non-shell process is in front) |
| 03 | **Detection with versions**: Settings → Agents shows each agent's version from `--version` (bounded time); a command that exists but can't answer (e.g. the VS Code Copilot shim) shows "found, not working" instead of installed | DONE |
| 04 | **Delegate dialog**: from an agent row or the palette: agent, folder, task, limits (read-only / may edit, no sub-agents), machine; shows the exact `hc run` command; runs only after confirm; child of the chosen parent | DONE; real delegation run through its exact command |
| 05 | Unit tests (Rust model/programs, mod checks) | DONE |
| 06 | Real-agent status test: Claude Code, Codex, OpenCode, Antigravity — launch, prompt, compare `hc events` with the app's `agents()` | DONE: all 4 match; found and fixed OpenCode/Antigravity first-message launch ([test report](MILESTONE-04-TEST-REPORT.md)) |
| 07 | Build 0.4.0, MSI, checksums | DONE ([release](MILESTONE-04-RELEASE.md)) |
| 08 | Docs: AGENT-INTEGRATION.md, test report, release notes, roadmap | DONE ([AGENT-INTEGRATION.md](AGENT-INTEGRATION.md)) |
| 09 | Commit on the feature branch; push and release on request | DONE (commit); push/release on request |
