# Herdr REA — master roadmap

Source: the person's roadmap (`reference/ChatGPT - Chat & Prompt/App Roadmap Planning.md`), adjusted
to what Milestone 01 established: Herdr REA tracks the herdr-app source and herdr-core runtime, so
most later milestones are about verification, packaging and Herdr REA-specific additions (as mods
where possible), not rewriting the app.

| Milestone | Goal | Status |
|---|---|---|
| 00 Reference analysis | Inventory, evidence matrix | Done (in M01) |
| **01 Windows app** | Native app, terminals, splits, SSH, agents, Files/Changes, persistence, MSI | **Built and tested; uninstall/DPI/reboot checks pending** |
| **02 Full desktop UX** | Files operations, editor, Git stage/commit/discard, workspace search, palette/keys, Settings Shortcuts/About (0.2.0) | **Built and tested locally; remote file writes, DPI, uninstall and live chord tests pending** |
| 03 SSH management | Multi-machine, reconnect tests, remote core install review, session choice per machine (`--session`) | Planned |
| 04 Coding agents | Status reporting per agent (OSC 7501 hooks), notifications, delegation via `hc run` | Planned |
| 05 Reliability | Upstream sync process (rebase REA changes on new herdr-app tags), crash recovery, Windows CI | Planned |
| 06 Linux | Upstream supports Linux (Vulkan); package Herdr REA AppImage/tarball | Planned |
| 07 Self-hosted web | Out of upstream scope; needs its own design (no unauthenticated ports) | Planned |
| 08–09 Android / iOS | Study `Herdr Mobile 0.4.3` XAPK (hash recorded, not inspected yet) | Planned |
| 10 Customization | Layouts, themes, mods (already supported by the engine) | Partly available |
| 11–12 Launch / commercial | Branding, signing, distribution, licensing review | Planned |

## Upstream sync rule

Every Herdr REA change is marked `HERDR REA` in code. To update: diff against the pinned upstream
commit, re-apply the marked changes on the new upstream commit, rebuild, re-run TEST-REPORT §1–9.
