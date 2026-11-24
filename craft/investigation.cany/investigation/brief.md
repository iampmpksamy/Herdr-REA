# Brief

**Question:** Build Herdr REA: a standalone Windows x64 desktop app recreating the Herdr terminal/coding-agent workspace (spaces, tabs, split panes, real terminals via herdr-core, SSH machines, agent launcher, Files/Changes panels, persistence), with tests, packaging and evidence docs.

**Purpose:** The person is developing a distinct product (Herdr REA) from Apache-2.0 Herdr sources; Milestone 01 is a real, installable Windows app.

**Targets:**
- C:\Web Scraping\Herdr-REA\reference
- https://github.com/herdrdev/herdr-app
- https://github.com/herdrdev/herdr-core
- C:\Users\pmpks\AppData\Local\Programs\herdr-core\herdr-core.exe

**Constraints:**
- Reference folder read-only (clones into reference/Git-Repo-Clone allowed by the person)
- Never touch the person's installed official Herdr app/core: separate home and HC_SESSION
- No remote installs, pushes or system-level installs without approval
- No fabricated terminals, agents, SSH or git state
- The Craft Anything capture (GitHub web page) does not match the request; the request wins

**Done when:** The Windows app builds, runs standalone, passes functional tests (terminal, tabs/splits, persistence, files, changes, agents), is packaged with an installer or the packaging block is reported, and docs record evidence and limits.
