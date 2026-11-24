ChatGPT Project Name: Herdr - Herdr.dev (REA)
ChatGPT Chat Link: https://chatgpt.com/share/6b04cb64-656c-83e8-bb02-288d2d2a3e2b


Check and Analyze the complete attachment and i want to recreate this complete SSH & **Coding Agents (**[https://github.com/herdrdev/herdr](https://github.com/herdrdev/herdr)**)&#x20;**&#x61;pp for the Web, Windows, Linux Application & Mobile - Tablets (iOS & Android)Application, Using Craft Anything ([https://github.com/storytold/craft-anything](https://github.com/storytold/craft-anything)) to recreate this app! Provide me the complete roadmap for that? and i want to clean same like the [https://herdr.dev/](https://herdr.dev/)

Reference Video and EXE, APK files stored in the reference path of the Project : C:\Web Scraping\Herdr - (REA)\reference

Provide me the complete milestone and step by step detailed developments!

Provide me the Standalone Windows App Milestone 01 prompt using the Craft Anything




# **Herdr REA — Complete Cross-Platform Development Roadmap**

PROJECT BLUEPRINT · 24 NOVEMBER 2026

You're aiming to recreate the Herdr desktop experience, including its real SSH terminals, coding-agent management, workspaces, file explorer, Git changes, and session persistence — then extend that same product to Windows, Linux, Web, Android, iOS, and tablets.

**My recommended development strategy is Windows-first, with a shared backend and reusable cross-platform UI.** Craft Anything will handle reference analysis, implementation, visual comparisons, and iteration.

## **1. Critical discovery: Herdr has three distinct projects**

The current [Herdr website](https://herdr.dev/?utm_source=chatgpt.com) identifies three separate open-source repositories. This matters because the GitHub link you initially provided is for the original terminal-based application, not the complete graphical desktop application shown in your screenshots.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://herdr.dev\&sz=32)

herdr.dev+1



[**herdr-app**](https://github.com/herdrdev/herdr-app?utm_source=chatgpt.com)

Graphical desktop application, window layout, sidebar, terminal views, customization and interactions. **Primary UI reference.**

[**herdr-core**](https://github.com/herdrdev/herdr-core?utm_source=chatgpt.com)

Background runtime responsible for long-lived terminal processes and session management. **Primary runtime reference.**

[**herdr**](https://github.com/herdrdev/herdr?utm_source=chatgpt.com)

Original Rust terminal-interface application and multiplexer. **Additional architecture and feature reference.**

Herdr's own documentation also explains that the graphical application and original TUI are separate programs with separate sessions. We should therefore avoid assuming that copying the TUI repository alone will recreate your screenshots.

The published repositories use Apache 2.0 licensing, according to Herdr's website. That permits commercial reuse subject to license obligations such as preserving required notices. For a new product, keep your branding and asset rights clear.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://herdr.dev\&sz=32)

herdr.dev+1



## **2. Analysis of your screenshots and recording**

I reviewed all five screenshots and sampled the supplied **120.3-second, 1918 × 1006 video** across the recording.

The references show more than a terminal UI. They establish how spaces, panes, local and remote machines, settings and coding agents fit together.

### **Observed interface structure**

Herdr REA

Spaces

&#x20;This computer

&#x20;10.0.0.2

pmpksamy

nod · detached

Agents

0 agents

&#x20;Settings

⌁ bash

Files　 Changes

pmpksamy\@6DAiNAS:\~$

█

Connected terminal

10.0.0.2 · 0 agents

Ctrl+Shift+P

Structural illustration based on your screenshots, not a pixel-identical render.

### **Feature inventory**

| Component         | Evidence in your references                   | Required implementation       |
| ----------------- | --------------------------------------------- | ----------------------------- |
| Application shell | Dark window, custom titlebar                  | Native window, theme, sizing  |
| Spaces sidebar    | Local computer, servers, named spaces         | Persistent workspace manager  |
| Remote machines   | Connected, detached, unreachable              | Real SSH connection lifecycle |
| Terminal          | Interactive Bash, root/user prompts           | Actual PTY/SSH terminal       |
| Tabs              | Bash tab and close action                     | Multiple terminal sessions    |
| Split panes       | Video shows horizontal and vertical layouts   | Resizable recursive pane tree |
| Command palette   | Searchable commands and shortcuts             | Keyboard-driven actions       |
| Files             | Directory contents in right panel             | Local filesystem/SFTP         |
| Changes           | Added YAML file, diff, commit field           | Real Git integration          |
| Agents            | Agent summary and launch menu                 | CLI discovery and execution   |
| Settings          | Machine settings and privacy screens          | Persistent settings           |
| Agent launch menu | Claude Code, Codex, Antigravity, Pi, OpenCode | Platform-aware adapters       |

### **Significant details from the recording**

1. Approximately 20–40 seconds: tab and pane interactions demonstrate a working multi-terminal workspace, including context menus and a four-pane arrangement.
2. Approximately 50–65 seconds: settings screens show machine management and privacy controls.
3. Approximately 90–110 seconds: file browsing and terminal operations are demonstrated.
4. The screenshots additionally show the command palette, Git changes panel and coding-agent launch menu.

**Important distinction:** the screenshots show UI states, but they do not independently prove working SSH reconnects, file editing, commits or agent detection. Each must pass functional tests in our recreated product.

There is also a useful edge case: a terminal displays `/etc/cloudflared/6dainas.cloud`, while the Files panel is associated with a `self-host` workspace. That may be intentional workspace scoping. The recreation must explicitly distinguish the terminal's current working directory from the workspace root.

### **Reference folder**

Your original local reference directory is:

`C:\Web Scraping\Herdr - herdr.dev (REA)\reference`

That folder is not mounted in this chat, so I could not examine its EXE and APK contents. The Milestone 01 prompt below instructs Craft Anything to inventory and inspect those files on your Windows machine before making implementation decisions.

## **3. Architecture — build once, extend to every platform**

The strongest shortcut is to **reuse the open-source Herdr runtime rather than rebuild terminal persistence, PTY management and remote session transport from zero.**

The official graphical app is written in Rust using GPUI and Ghostty integration. The separate Rust `herdr-core` exposes a documented JSON-RPC API, terminal streams and events. On Windows it uses named pipes; remote clients can communicate through `hc connect` over SSH.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://herdr.dev\&sz=32)

Herdr+1



### **Recommended architecture**

**Shared Herdr REA product and protocol**

Workspace model · Agent status · Settings contracts · Connection management · Design specification

Windows + Linux

Rust · GPUI native

Web

Angular · xterm.js

Android + tablets

Angular · Capacitor

iOS + iPad

Angular · Capacitor

**Herdr REA communication layer**

Native IPC · SSH transport · Authenticated WebSocket gateway for browsers

**herdr-core / hc**

Real terminal sessions · PTY · Agent events · Background processes · Persistent workspace data

Windows host

Linux servers

VPS / NAS

One runtime model with platform-specific frontends. The browser and mobile clients must not execute privileged commands directly.

### **Technology decisions**

| Layer               | Preferred technology                 | Reason                                                     |
| ------------------- | ------------------------------------ | ---------------------------------------------------------- |
| Native desktop      | Rust + GPUI                          | Highest fidelity with the original desktop implementation  |
| Terminal runtime    | `herdr-core`                         | Already solves session ownership and persistence           |
| Terminal rendering  | Ghostty native; xterm.js on web      | Reliable terminal emulation per platform                   |
| Remote transport    | OpenSSH + `hc connect`               | Avoid implementing a custom insecure remote-shell protocol |
| Web UI              | Angular + TypeScript                 | Maintainable SPA/PWA architecture                          |
| Mobile UI           | Angular + Capacitor                  | Share the web UI's logic with native device integrations   |
| Web gateway         | Rust Axum or equivalent              | Authenticated browser-to-core bridge                       |
| Local configuration | JSON/TOML + SQLite where appropriate | Settings and metadata                                      |
| Agent integration   | External installed CLIs + OSC 7501   | Works with real agents without inventing an AI backend     |
| CI/CD               | GitHub Actions                       | Windows/Linux build, tests, packages and releases          |

One trade-off: native GPUI and browser-rendered Angular do not share their view components. They can, however, share protocol definitions, design tokens, behavior specifications and test fixtures.

An alternative is Tauri + Angular for both desktop platforms. That maximizes UI reuse but involves recreating more of Herdr's native window and terminal interface. Because you specifically want the original look, I would start with **GPUI and herdr-core for Milestone 01**, then reuse the runtime through the web and mobile clients.

## **4. Complete development milestones**

**00**

**Reference audit and architecture**\


Collect evidence, permissions, design specification, build environment and scope

**01**

**Standalone Windows application**\


Build first



Native UI, working local/SSH terminals, tabs, splits, persistence, basic agent launching

**02**

**Complete desktop workspace UI**\


File explorer, Git changes, search, command palette, settings and UX parity

**03**

**Advanced SSH and multi-machine manager**\


Profiles, keys, reconnects, remote files and machine-state handling

**04**

**Coding-agent control center**\


Discovery, events, status, delegation, notifications and approvals

**05**

**Session reliability and recovery**\


Crash recovery, updates, state reconciliation and reconnect tests

**06**

**Native Linux application**\


Linux packaging, desktop integration and compatibility testing

**07**

**Self-hosted Web/PWA**\


Authenticated gateway, browser terminal, workspace navigation and secure remote access

**08**

**Android phones and tablets**\


Touch interactions, responsive layouts, SSH connections and mobile builds

**09**

**iOS and iPadOS**\


Native build, keyboard support, key management, background handling and signing

**10**

**Personalization and integrations**\


Themes, declarative layouts, optional mods, hooks and MCP integrations

**11**

**Security, quality and releases**\


Threat models, audits, E2E suites, signed builds and release automation

**12**

**Optional commercial platform**\


Team access, organizational roles, tenancy, billing and managed deployment

### **Milestone 00 — Reference analysis**

**Steps:** Inventory screenshots, video, EXE and APK; calculate file hashes; inspect original application's code and license; document UI elements and navigation; capture baseline screenshots; inspect session/core protocols; map each observed feature to an implementation and test.

Deliver `REFERENCE-AUDIT.md`, `FEATURE-PARITY.md`, `DESIGN-SYSTEM.md`, `ARCHITECTURE.md`, and `MASTER-ROADMAP.md`.

**Exit gate:** Every major feature has evidence, an implementation strategy and an acceptance test. Unknowns are marked unknown, not described as completed.

### **Milestone 01 — Standalone Windows app**

**Steps:** Set up the Rust toolchain and native build; initialize the target repository; integrate a pinned herdr-core; reproduce the window, sidebar, tabs and terminal; connect local PowerShell or Bash; add basic SSH profiles; implement splits, palette and initial agent launch; package the application.

Deliver a Windows `.exe`, installer, source code, test evidence and setup instructions.

**Exit gate:** Install on a clean Windows account, launch a terminal, run commands, connect to a test SSH machine, start an installed coding agent and reconnect to the existing session after closing the UI.

### **Milestone 02 — Full desktop UX**

**Steps:** Complete file browsing, directory navigation, file viewing/editing, Git status and diff review, staging, commits, search, keyboard shortcuts, fonts, themes, command routing, and robust panel sizing.

Git commit operations must use the actual target repository, report errors, and never silently commit unrelated files.

**Exit gate:** File and Git operations work against temporary local and remote repositories, and screenshots meet a measured UI parity target.

### **Milestone 03 — SSH management**

**Steps:** Add named profiles; SSH-config import; authentication with supported keys and agents; host-key verification; nonstandard ports; SSH ProxyJump; WSL targets; remote-core provisioning; reconnect state machine; and SFTP or core file operations.

Machine states should include connected, connecting, disconnected, unreachable and authentication failed.

**Exit gate:** Repeatable connection, disconnection and recovery tests across Windows, Linux, a different SSH port and an unreachable host.

### **Milestone 04 — Coding agents**

**Steps:** Detect the installed CLI programs and their versions; launch Claude Code, Codex, Antigravity and other configured terminal agents; subscribe to status events; track child agents; implement unread and attention-required states; add permission-aware delegation.

The original herdr-core explicitly relies on agents reporting their states through OSC 7501. It does not guess from terminal text. Maintain that distinction.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://herdr.dev\&sz=32)

herdr.dev+1



**Exit gate:** Real CLI processes launch correctly and their statuses match actual runtime events. Unsupported agents display an unreported state.

### **Milestone 05 — Reliability**

**Steps:** Separate UI and process lifetimes; implement reconnect and stream resynchronization; handle duplicate events and stale documents; preserve workspace metadata; add clean shutdown and crash tests; document reboot limitations.

**Exit gate:** Closing or crashing the UI must not kill sessions managed by a healthy core. A system reboot must be reported accurately as process termination, not false continuation.

### **Milestone 06 — Linux**

**Steps:** Adapt window management, terminal input, filesystem permissions, SSH-agent integration, Wayland/X11 compatibility, desktop notifications and package generation.

Target Ubuntu LTS first, then other major distributions. Produce `.deb`, AppImage and optionally Flatpak when packaging tests pass.

**Exit gate:** Native Linux runs the same workspace and SSH integration suite as Windows, with platform-specific tests passing.

### **Milestone 07 — Self-hosted web**

**Steps:** Implement an Angular PWA; build a restricted authenticated gateway to `hc`; render terminal streams; support live resize, search, workspace views, SSH machines, file operations and agent status; publish behind HTTPS.

The gateway must enforce authentication, per-user authorization, secure WebSocket origins, CSRF protection where applicable and session timeouts.

**Exit gate:** A browser can connect to the self-hosted gateway and use a real terminal without exposing the underlying core directly to the public internet.

### **Milestones 08 and 09 — Android and iOS**

**Steps:** Build a mobile-first agent inbox, touch-friendly terminal, custom key toolbar, tab map, remote connections, tablet split view, photo/text paste and voice input. Preserve desktop session size when a mobile observer only watches.

For Android, validate APK/AAB builds, physical-device keyboard behavior and app lifecycle. For iOS, validate on iPhone/iPad with Xcode, certificates and Apple signing.

Herdr's own mobile product uses direct SSH to herdr-core and offers agent inbox, terminal, compose and tablet layouts. These are useful behavioral targets.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://herdr.dev\&sz=32)

Herdr



**Exit gate:** Users can view a running agent, enter commands, respond to prompts and recover connectivity on real devices.

### **Milestone 10 — Customization**

**Steps:** Implement theme tokens, saved layouts, remappable shortcuts, per-workspace preferences, safe extension APIs, optional local MCP integrations and export/import.

Treat any executable mod as trusted code unless a real permission sandbox has been implemented.

**Exit gate:** Customization survives updates, and a broken extension cannot silently corrupt the workspace configuration.

### **Milestones 11 and 12 — Launch and commercialization**

**Steps:** Run performance, accessibility, security and dependency testing; automate releases; sign installers; add rollback and backup procedures; audit license notices and third-party assets. Introduce team accounts and billing only if you decide to operate a hosted commercial service.

**Exit gate:** Signed and tested release artifacts, documented recovery procedures and clear operating limits.

**Overall rule:** A milestone is complete only after its build, tests, evidence and documentation pass. A visually similar interface alone is never enough.

## **5. Development repository and Craft Anything setup**

I also checked your existing [Herdr-REA repository](https://github.com/iampmpksamy/Herdr-REA?utm_source=chatgpt.com). It is currently reported as empty by GitHub's contents API. That makes it a suitable starting point for the Windows implementation, provided the local development branch is checked before pushing.

### **Recommended project layout**

```
Herdr-REA/
├── reference/               # Original EXE, APK, videos, images
├── app/                     # Windows/Linux native app
├── apps/
│   ├── web/                 # Angular web app (Milestone 07)
│   └── mobile/              # Capacitor mobile (Milestones 08–09)
├── services/
│   └── gateway/             # Self-hosted secure bridge
├── packages/
│   ├── protocol/
│   └── design-tokens/
├── upstream/                # Pinned source or submodules
├── tests/
├── docs/
│   ├── REFERENCE-AUDIT.md
│   ├── ARCHITECTURE.md
│   ├── DESIGN-SYSTEM.md
│   ├── FEATURE-PARITY.md
│   ├── MASTER-ROADMAP.md
│   └── DEVELOPMENT-LOG.md
├── releases/
└── README.md
```

The `reference/` directory must remain untouched and should not be committed if it contains proprietary binaries, credentials or unnecessary large files.

### **Prepare Craft Anything**

1. Open Craft Anything and select your Herdr REA project folder. Use the existing project-editing workflow if the project has already been initialized.
2. Choose Claude Code as the builder, and verify it is installed and authenticated in the same Windows user context running Craft Anything. Do not assume the selected analysis model is also the builder.
3. Use **Deep mode only for source and binary inspection you are authorized to perform**. Clean-room mode is an alternative for visual-only reconstruction, but it deliberately prevents reading the original source or binaries.
4. Provide the local reference directory, all three Herdr repository links and the Milestone 01 prompt below. Keep project writes restricted to approved output directories.
5. Run the Study → Build → Check → Ready process, review requested command approvals, and inspect the resulting executable and test report before marking Milestone 01 complete.

Craft Anything's current documentation confirms Claude Code as its primary tested builder. It also marks the software as early alpha, with some other builder adapters and application behavior checks only partially verified.&#x20;

[image](https://www.google.com/s2/favicons?domain=https://github.com\&sz=32)

GitHub



For preparation, these commands are useful in a Windows PowerShell terminal:

```
craft-anything-cli --version
craft-anything-cli doctor

claude --version
claude auth status

rustc --version
cargo --version
git --version
```

If Claude authentication fails, complete `claude auth login` directly in Claude Code's own supported login flow. Do not supply Claude credentials or authentication tokens to the builder prompt.

## **6. Milestone 01 — Craft Anything Master Development Prompt**

The following is written for Craft Anything's builder. It uses the public source as an implementation reference, your local captures as visual evidence, and explicit functional tests as completion gates.

# HERDR REA — CRAFT ANYTHING MASTER DEVELOPMENT PROMPT

## MILESTONE 01: STANDALONE WINDOWS APPLICATION

**Role:** Principal Software Architect, Rust Desktop Engineer, Terminal Protocol Engineer, SSH Systems Engineer, Reverse Engineering Analyst, UI/UX Engineer, Security Engineer and QA Automation Lead.

**Mission:** Build a real, independently installable Windows desktop application that faithfully recreates the observed Herdr terminal and coding-agent workspace, with native window behavior, actual terminal sessions, SSH connectivity, workspace navigation, agent launching and persistent sessions.

This is an executable software development assignment, not a request for a mockup, static prototype, landing page or documentation-only deliverable.

### 1. Project identity and paths

Working project name: Herdr REA.

Project root:

`C:\Web Scraping\Herdr - herdr.dev (REA)`

Canonical reference folder:

`C:\Web Scraping\Herdr - herdr.dev (REA)\reference`

Target Git repository:

`https://github.com/iampmpksamy/Herdr-REA`

Official references:

- [https://herdr.dev/](https://herdr.dev/)
- [https://github.com/herdrdev/herdr-app](https://github.com/herdrdev/herdr-app)
- [https://github.com/herdrdev/herdr-core](https://github.com/herdrdev/herdr-core)
- [https://github.com/herdrdev/herdr](https://github.com/herdrdev/herdr)
- [https://github.com/storytold/craft-anything](https://github.com/storytold/craft-anything)

Treat the desktop app repository as the primary graphical implementation reference, herdr-core as the runtime reference, and the original herdr TUI as a supplementary source of terminal and agent behavior.

Do not confuse the TUI's server with herdr-core. They are separate systems.

Use the latest verified compatible upstream source snapshot, record the exact commit SHAs, and pin dependencies to reproducible versions. Do not silently replace source dependencies with arbitrary alternatives.

The user owns the Herdr REA repository and is developing a distinct product. Preserve Apache 2.0 notices and all applicable third-party license obligations. Avoid representing the resulting application as an official Herdr release.

### 2. Mandatory execution principles

1. Inspect all available reference material before implementing the interface.
2. Separate directly observed behavior from assumptions and proposed enhancements.
3. Reuse audited open-source functionality when appropriate instead of needlessly rewriting complicated terminal internals.
4. Implement real terminal processes; never substitute hardcoded terminal text or fake interaction.
5. Do not invent SSH connections, logged-in agents, Git changes, running processes or successful tests.
6. Keep the entire reference directory read-only.
7. Do not inspect or publish unrelated private files, SSH private keys, secrets, browser credentials or environment values.
8. Request approval before destructive operations, system-level installations, remote provisioning, pushes or publication.
9. Keep all generated code, documentation, logs and test artifacts inside the project tree.
10. Continue implementation through build, testing and refinement. Do not stop after preparing a development plan.
11. When a platform or prerequisite blocks progress, record the specific failure, preserve completed work, and report what was not verified.
12. Do not commit generated installers or reference binaries to Git unless explicitly approved.

### 3. Phase A — Reference reconnaissance

First, inspect the reference folder.

Inventory all files recursively. Identify screenshots, video recordings, Windows executables, installers, APKs, archives and accompanying documents.

For each file, record:

- Filename, path, size, type and SHA-256
- Whether it can be inspected safely
- Whether it is useful for UI, architecture or functionality
- Any inspection limitations

Analyze image resolution, visual hierarchy, measured panel boundaries, spacing, typography, icons, border treatment, window chrome and component states.

Examine the reference video at meaningful points, especially during:

- Application launch and terminal interaction
- Space and tab switching
- Pane splitting and pane closing
- Context menu interactions
- Command palette usage
- Machine configuration
- SSH connection status changes
- Files navigation
- Git changes
- Agent launcher
- Privacy/settings screens

If authorized reference executables or APKs are present, perform safe static inspection first. Inspect package manifests, architecture, dependencies, resources and metadata. Do not run untrusted binaries unsandboxed or bypass access controls.

Use the published source code to verify implementation details rather than relying on guesses from the binary.

Deliver `docs/REFERENCE-AUDIT.md` with an evidence matrix including feature, source, observation, confidence and implementation requirement.

If a reference file cannot be opened, report the failure. Do not claim to have inspected it.

### 4. Phase B — Architecture decision

Prioritize a native Rust Windows desktop app.

Preferred strategy:

- Base the graphical desktop implementation on the licensed herdr-app code where technically and legally appropriate.
- Use GPUI for native application layout and rendering.
- Retain or integrate Ghostty terminal rendering.
- Use the compatible herdr-core runtime for PTY-backed processes, terminal streams and persistent sessions.
- Communicate through the documented core API.
- Use Windows named-pipe transport for local core connectivity.
- Use SSH-based core transport for supported remote machines.

Clone upstream repositories with required submodules.

Read their README, AGENTS.md, Cargo manifests, build documentation, schema, third-party notices and Windows-specific implementation notes.

Determine whether the exact pinned versions build successfully on Windows before committing to major architectural changes.

The upstream desktop documentation specifies Rust 1.95 and Zig 0.16 for its referenced build. Check the actual checked-out version's requirements and install only the tools genuinely needed.

Do not attempt to reproduce complicated terminal escape-sequence parsing with handmade regular expressions.

If reusing the upstream native UI is demonstrably unsuitable, write an architecture decision record comparing:

- Native Rust/GPUI
- Tauri 2 + Angular + xterm.js
- Another justified native option

Do not silently change stacks. Preserve the herdr-core protocol integration regardless of frontend choice.

The Windows implementation must not depend on a publicly exposed cloud server, unrelated SaaS service or external web page to render its main interface.

### 5. Phase C — Build the native application shell

Recreate the desktop layout based on the original reference.

**Window requirements:**

- Native Windows 10/11 x64 desktop window
- Dark theme matching the measured reference
- Custom titlebar behavior where supported
- Window minimize, maximize, restore and close
- Proper Windows taskbar integration
- High-DPI scaling
- Keyboard focus indication
- Resize-aware components
- Minimum window size based on actual usability tests
- Normal Windows window dragging and snapping
- Correct cleanup when exiting the viewer

**Main layout:**

Left sidebar:

- Application identity
- Search action
- Sidebar collapse button
- Spaces heading
- Add-space action
- This computer
- Local and remote machine entries
- Workspace entries
- Online, detached and unreachable state presentation
- Agent section
- Settings action
- Add machine action

Main content:

- Terminal tab strip
- Active/inactive tabs
- Tab close action
- Native terminal content
- Multiple panes
- Focused pane indicator
- Optional Files and Changes side panels
- Responsive pane resizing

Top-right controls:

- New tab / new workspace menu
- Files toggle
- Changes toggle
- Native window controls

Bottom:

- Machine connection status
- Agent count
- Command palette shortcut hint

All interactive components must have actual event handlers and meaningful behavior.

Do not create decorative controls that appear functional but do nothing.

### 6. Phase D — Implement real local terminals

Build real local Windows terminals using herdr-core and its supported shell execution model.

Required capabilities:

- Create a new terminal
- Start PowerShell or another installed configured shell
- Send keyboard input
- Receive and render live output
- Handle output streams without blocking the interface
- Ctrl+C and other terminal input sequences
- Copy and paste
- Scrollback
- Text selection
- Terminal resize
- Working-directory tracking
- Exit-code reporting
- Close-terminal behavior
- Terminal process cleanup only when explicitly requested

Support Windows PowerShell, PowerShell 7, and Git Bash when actually installed and compatible.

Do not assume Bash is available.

Terminal output must support ANSI colors, Unicode, common terminal control sequences, interactive applications, alternate screen handling and reasonable large-output performance.

Test with real commands such as:

`pwd`, `git status`, `git --version`, `cargo --version`, `python --version`, and a long-running process fixture.

Use the correct Windows equivalent or PowerShell-compatible command when necessary.

A terminal must remain usable while other panes are active.

### 7. Phase E — Tabs, spaces and split panes

Implement a structured, persistent workspace model.

Required actions:

- Create a space
- Rename a space
- Select a space
- Create a tab
- Rename a tab
- Close a tab with appropriate confirmation if needed
- Move between tabs
- Split pane horizontally
- Split pane vertically
- Resize panes by dragging
- Focus a pane
- Close a pane
- Restore a saved pane layout

Represent splits using a recursive layout model rather than arbitrary hardcoded pane arrangements.

Keep stable identities for machines, spaces, tabs, panes and underlying terminal IDs.

Important: closing the UI window must not be treated as closing every terminal. Explicitly closing a terminal pane can terminate that terminal according to the application's confirmed lifecycle rules.

Differentiate workspace root, tab metadata, and each terminal's live working directory.

Persist layout documents through the appropriate core facilities where possible.

### 8. Phase F — Command palette and shortcuts

Implement a searchable command palette based on the supplied reference.

Default opening shortcut:

`Ctrl+Shift+P`

Implement commands for:

- New tab
- Close tab
- Rename tab
- Next tab
- Previous tab
- Create space
- Switch space
- Split right
- Split down
- Toggle sidebar
- Toggle Files panel
- Toggle Changes panel
- Open Settings
- Add machine
- Launch an installed coding agent

Support keyboard navigation, command filtering, Escape dismissal and command execution.

Use a command registry that can later support custom keybindings and plugins.

Do not hardcode command behavior directly into every UI component.

### 9. Phase G — Initial SSH support

Implement a basic but real SSH workflow in Milestone 01.

Required fields:

- Machine display name
- Hostname or IP address
- Port
- Username
- Supported SSH key/agent selection
- Optional SSH config alias
- Connection status

SSH connections must verify server host keys. Never use an unconditional insecure host-key bypass.

Support saved OpenSSH config entries when practical.

Do not store private-key contents or plaintext passwords in application configuration.

Prefer the user's existing OpenSSH identity and agent infrastructure. Use Windows-native credential protection for any additional secret storage that becomes necessary.

Provide connection states:

- Not configured
- Connecting
- Connected
- Detached
- Unreachable
- Authentication failed

On a target with compatible herdr-core, connect using the documented core transport.

For a target without compatible herdr-core, report the prerequisite and offer a reviewed installation procedure. Do not silently install code on remote machines.

For Milestone 01, one validated remote connection with real terminal input/output is sufficient. Advanced multi-machine features belong to Milestone 03.

Test against an authorized development host, preferably a temporary local VM or a designated non-production Linux test server. Do not use a production host for destructive tests.

### 10. Phase H — Coding agent launcher

Implement an extensible agent adapter model.

Initial agents:

- Claude Code
- Codex
- Antigravity CLI
- Pi
- OpenCode

Each adapter must define:

- Program identifier
- Executable discovery
- Version check
- Installed/missing/unknown state
- Launch command
- Argument handling
- Working-directory selection
- Local or remote execution context
- Supported agent-state reporting
- Error presentation

Do not bundle or redistribute third-party coding agent executables without permission.

Discover installed commands on the actual target machine.

The launcher must distinguish:

1. Installed and ready to launch
2. Installed but authentication or configuration is required
3. Not installed
4. Failed to launch

Do not invent installed status based on screenshots.

Launch installed agents inside actual terminal sessions.

Use herdr-core's OSC 7501 status support where available. Display working, blocked, done, idle or error only when confirmed by the runtime.

An agent without reliable status reporting must be shown as unreported or unknown rather than assigned a fabricated state.

The first milestone only needs verified basic launching and terminal interaction. Agent delegation, advanced coordination and full notifications belong to Milestone 04.

### 11. Phase I — Files and Changes panels

Include visually accurate right-side panels because they are present in the reference screenshots.

Milestone 01 minimum:

**Files panel**

- Show real files from a selected workspace
- Navigate directories
- Display file/folder names
- Show empty/error/loading states
- Distinguish workspace root from terminal cwd
- Support local files at minimum

**Changes panel**

- Use a real Git repository
- Show actual modified, added, deleted and untracked files
- Show file-specific diff content
- Explain when no Git repository exists
- Render a disabled or deferred control only when its limitation is clearly communicated

Do not show fake staged changes or fabricate Git commits.

The complete editing, staging and commit workflow is targeted for Milestone 02.

### 12. Phase J — Session persistence

Use herdr-core as the owner of long-running terminal processes.

Required behaviors:

- Open the Windows application
- Create a long-running terminal session
- Close the viewer normally
- Verify that the core-owned process continues
- Reopen the application
- Reconnect to the existing terminal
- Recover visible state and metadata
- Explicitly close a terminal and verify its cleanup

Test core restart and Windows restart separately.

Do not state that a running process survives a Windows reboot. After a reboot, restore metadata and eligible fresh-shell state according to the runtime's documented behavior.

Show honest status when a process is no longer running.

### 13. Phase K — Configuration and local security

Create a predictable, versioned application configuration directory under the current user's profile.

Configuration must include:

- Theme and font selection
- Shell preference
- Machine profiles without plaintext secrets
- UI preferences
- Local app version
- Layout and command mappings
- Migration version

Provide a Settings screen with General, Machines, Agents, Appearance and Privacy sections, implementing appropriate Milestone 01 controls.

Set telemetry to disabled by default for Herdr REA unless an explicit future decision changes that policy.

Do not enable remote command execution through an unauthenticated HTTP port.

Do not weaken Windows Firewall, SSH host-key checks, UAC or operating-system security as a shortcut.

Add structured logs with secret redaction and clear error messages.

### 14. Phase L — Pixel-level visual comparison

Compare the generated native app against the original screenshots.

Primary captured reference dimensions are approximately 1915–1919 × 1007–1010 pixels.

Test at:

- Reference image dimensions
- 1920 × 1080
- 1440 × 900
- 1366 × 768
- 125% Windows scaling
- 150% Windows scaling

Compare:

- Sidebar width
- Terminal panel geometry
- Titlebar height
- Text density
- Typography
- Colors
- Borders
- Corner radii
- Icon positioning
- Selection states
- Active pane indication
- Tab appearance
- Menus
- Settings dialog
- Files panel
- Changes panel
- Empty agent state

Generate before/after screenshot pairs and a discrepancy report.

Prioritize geometric structure, typography and state accuracy over decorative effects.

Target at least 95% measured visual parity for the implemented reference states, using a documented metric and human-reviewable comparisons. Do not claim a numerical score without performing the actual measurement.

Do not improve or redesign the original appearance unless the change fixes a verified usability or accessibility issue.

### 15. Phase M — Test strategy

Implement unit, integration and end-to-end coverage.

Required tests:

**Core functional tests**

- App launches
- Local shell opens
- Typed command executes
- Unicode renders
- Long output scrolls
- Terminal resizing works
- Ctrl+C works
- Terminal closes correctly

**Workspace tests**

- Create and rename space
- Create and rename tab
- Split horizontally
- Split vertically
- Resize panes
- Reopen a saved layout
- Correct active/focused terminal

**SSH tests**

- Correct host-key verification
- Successful connection
- Invalid identity/authentication failure
- Wrong port
- Unreachable host
- Disconnect and reconnect
- No exposure of private-key contents in logs

**Agent tests**

- Detect an installed CLI
- Detect a missing CLI
- Launch a real installed agent
- Handle signed-out/failed launch states
- No false working/done status

**Persistence tests**

- Viewer closes
- Core remains active
- UI reconnects
- Existing process remains usable
- Explicit terminal shutdown cleans up

**Windows integration**

- Fresh-profile install
- Start menu shortcut
- Uninstall
- High-DPI behavior
- Native window controls
- No unwanted administrator requirement
- No accidental modification of user SSH configuration

Use local test fixtures for automated tests. Run real-agent smoke tests only when the installed agent and its authentication are available.

Every test must produce a verifiable pass, fail, skip or blocked result.

### 16. Phase N — Windows packaging

Deliver a real Windows x64 application.

Required artifacts:

- Launchable application executable
- Bundled compatible herdr-core executable/runtime components
- Windows installer where packaging prerequisites permit
- License and third-party notices
- App icon and version information
- Build manifest
- SHA-256 hashes
- Uninstall instructions
- Release notes

Use a genuine Windows installer such as MSI/WiX or another appropriate verified packaging tool. Do not rename a ZIP or raw executable to `.msi`.

The installed desktop app should not require the user to manually start a development server or run `cargo run`.

Coding-agent CLIs remain external user-installed dependencies.

Test installation into a clean Windows user profile. Verify that launching the application does not require a development checkout.

If code signing is unavailable, explicitly label the result as unsigned and document the limitation. Do not claim publisher verification.

### 17. Documentation and evidence requirements

Maintain these files:

- `docs/REFERENCE-AUDIT.md`
- `docs/ARCHITECTURE.md`
- `docs/DESIGN-SYSTEM.md`
- `docs/FEATURE-PARITY.md`
- `docs/MASTER-ROADMAP.md`
- `docs/MILESTONE-01-PLAN.md`
- `docs/DEVELOPMENT-LOG.md`
- `docs/SECURITY.md`
- `docs/TEST-REPORT.md`
- `docs/RELEASE.md`
- `README.md`

The development log must contain actual completed changes, verified commands, known failures and next actions.

Track feature states as:

`NOT_STARTED`, `IN_PROGRESS`, `IMPLEMENTED_UNTESTED`, `VERIFIED`, `BLOCKED`, or `DEFERRED`.

Never mark a feature VERIFIED merely because its UI appears on screen.

### 18. Milestone completion criteria

Milestone 01 is complete only when all of the following are true:

- The application builds successfully for Windows x64.
- It runs as a standalone desktop application.
- A real local terminal accepts interactive commands.
- Tabs and pane splitting work.
- Workspaces and layout state persist.
- At least one authorized SSH test host works.
- Installed coding agents can be discovered and launched.
- Agent status is not fabricated.
- The Files panel displays real filesystem data.
- The Changes panel displays real Git status.
- Closing the UI does not unexpectedly end core-owned sessions.
- Native window controls and keyboard shortcuts work.
- Visual comparison results are documented.
- The installer is tested, or packaging is explicitly reported as blocked.
- There are no unresolved critical security defects.
- All executed tests and limitations are recorded.
- License obligations are documented.

### 19. Git workflow

Before changes, inspect the existing repository status.

Preserve any existing code and project history.

Work on a dedicated milestone branch, such as:

`feature/m01-windows-native`

Use clear conventional commit messages.

Do not force-push, delete branches, overwrite existing user work or publish releases without explicit permission.

If the repository is empty, initialize a clean structure and create the first implementation commit only after the project has been built and reviewed.

Never commit `.env`, credentials, private keys, local user data or proprietary reference executables.

### 20. Final developer report

After implementation and testing, present:

1. Executive summary
2. Exact source references and pinned commit IDs
3. Architecture actually implemented
4. Features completed
5. Features deferred to Milestone 02+
6. Build commands executed
7. Test results with evidence
8. Visual comparison findings
9. Security and licensing findings
10. Location of executable and installer
11. SHA-256 hashes of produced artifacts
12. Known limitations and blockers
13. Source commit and branch information
14. The next prioritized development tasks

**Final rule:** Do not declare completion unless the Windows application has actually been built and its functional acceptance tests have passed.

Begin with reference inventory and source/build-environment verification, then implement the application milestone by milestone until the Windows deliverables and evidence are ready. Do not stop at analysis or a static UI clone.

## **7. Development order and release gates**

| Target release     | Required milestones | Release condition                                        |
| ------------------ | ------------------- | -------------------------------------------------------- |
| Windows Alpha      | 00–01               | Working native application                               |
| Windows Beta       | 02–05               | Complete desktop functionality and SSH/agent reliability |
| Linux Beta         | 06                  | Cross-platform native parity                             |
| Web Beta           | 07                  | Secure self-hosted access                                |
| Android Beta       | 08                  | Tested phone and tablet builds                           |
| iOS Beta           | 09                  | Tested iPhone/iPad builds                                |
| Full Release       | 10–11               | Security, compatibility and release gates passed         |
| Commercial Edition | 12                  | Only after the core product is stable                    |

One important dependency: **iOS builds ultimately require access to a compatible macOS/Xcode environment**, and App Store distribution requires the appropriate Apple developer setup. Windows alone cannot complete that release pipeline.

## **8. What I recommend doing first**

Start Milestone 01 using the official licensed native codebase and herdr-core. This gives you the best chance of matching your screenshots while preserving real terminals and long-running agent sessions.

Don't try to build six separate applications simultaneously. Establish one reliable session protocol, deliver the Windows executable, and then expand.

**Your Milestone 01 starting checklist**

Verify the local reference folder and available EXE/APK files

Select and authenticate the intended Craft Anything builder

Pin the herdr-app and herdr-core source revisions

Paste the Windows Milestone 01 master prompt

Verify a real Windows executable, SSH connection and agent launch

Review the generated test evidence before moving to Milestone 02

0 of 6 preparation steps checked

The key is that **Herdr REA must become a real terminal and coding-agent runtime, not just a convincing copy of Herdr's screen**. That's the standard to enforce throughout every milestone.


Check this attached and analyze the log files and include the ChatGPT Chat Folder for the better understanding -> C:\Web Scraping\Herdr-REA\reference\ChatGPT - Chat & Prompt\App Roadmap Planning.md

provide me the **Milestone 02 — Craft Anything Master Development Prompt**


# **Herdr REA — Milestone 02: Craft Anything Master Development Prompt**

WINDOWS DESKTOP · COMPLETE WORKSPACE UI/UX · FUNCTIONAL DEVELOPMENT

I've reviewed the attached Craft Anything 0.6.1 execution log, including the Windows build, SSH tests, installer creation, native UI verification, and repeated comparison failures.

**The result: Milestone 01 produced a working Windows application according to the log, but several verification gaps remain.** Milestone 02 should extend that existing codebase, finish the desktop workspace features, and fix the validation workflow.

## **1. Milestone 01 — Findings from the logs**

Reported automated unit tests

# **493 / 498**

5 failures; 1 ignored test also reported

Native desktop build

**Built**

Windows x64

Desktop screenshot comparison

## **98%**

Visual similarity claimed by builder

Craft web comparison

## **16%**

Invalid target: GitHub webpage

All figures above come from the supplied execution log, not an independent inspection of the current Windows installation.

### **What the log demonstrates**

| Capability                     | Logged result                                                  |
| ------------------------------ | -------------------------------------------------------------- |
| Native Rust / GPUI Windows app | Release build succeeded                                        |
| MSI installer                  | Built, installed and upgraded                                  |
| herdr-core                     | Bundled version 0.1.22                                         |
| Local terminal                 | PowerShell, Unicode and Ctrl+C tested                          |
| Terminal performance           | 50,000 output lines; interface remained responsive during test |
| Workspaces and panes           | Split, rename, resize and close tested                         |
| Session persistence            | Viewer closure and core restart tested                         |
| SSH connection                 | Successful connection to `10.0.0.2`                            |
| Files panel                    | Real directory listing tested                                  |
| Changes panel                  | Real Git status and diff tested                                |
| Claude Code                    | Launched in terminal                                           |
| Privacy                        | Telemetry disabled by default                                  |
| Installed application          | Start menu launch tested                                       |

The log reports that the five remaining unit-test failures were also reproducible against untouched upstream code on Windows. **That is not a reason to ignore them indefinitely.** Milestone 02 should identify their root causes and either fix them or document justified, isolated platform limitations.

### **Issues Milestone 02 must resolve**

**Craft Anything validation is checking the wrong application.**

The repeated 16% similarity score compares a generated release webpage against GitHub's repository pages, rather than comparing the Windows desktop UI with your reference screenshots. The log shows multiple unnecessary check/refinement cycles caused by this mismatch.

**Unverified Windows acceptance tests.**

Uninstall/reinstall, 125% and 150% DPI scaling, physical keyboard/mouse interaction, and a real Windows reboot remain unverified. The installer is also unsigned.

**Git history and project continuity.**

The log says the code was not pushed to your Herdr-REA repository. Milestone 02 must inspect the current local and remote repository state and preserve all Milestone 01 work.

**Files and Git panels need production-grade functionality.**

Real listing and diff display work according to the log. Editing, staging, unstaging, safe commits, search, error handling and remote file behavior require deeper implementation and verification.

## **2. Include the ChatGPT roadmap in the development context**

The execution log confirms that Claude Code accessed:

`C:\Web Scraping\Herdr-REA\reference\ChatGPT - Chat & Prompt\App Roadmap Planning.md`

It was recorded as a 47,769-byte file. I couldn't read that local Windows file directly from this chat, but the earlier roadmap is available in our conversation, and the log confirms the file was consulted during the first build.

For Milestone 02, I recommend making the following folder a **mandatory read-only product context source**:

`C:\Web Scraping\Herdr-REA\reference\ChatGPT - Chat & Prompt`

The prompt below requires Craft Anything to read the actual Markdown file, reconcile it with the current source code and maintain a requirements traceability matrix.

## **3. Milestone 02 scope**

## **Complete Windows desktop workspace**

| Development area | Milestone 02 deliverable                                            |
| ---------------- | ------------------------------------------------------------------- |
| Files            | Explorer, preview, editing, navigation, refresh, errors             |
| Git              | Status, diff, staging, unstaging, commit, discard safeguards        |
| Search           | File search, workspace search and terminal find                     |
| Commands         | Complete searchable command palette                                 |
| Keyboard         | Remapping, focus management, context-sensitive shortcuts            |
| Settings         | Appearance, terminal, layout, privacy, machines and agents          |
| UI parity        | Native screenshots, DPI, menus, interactions and theme              |
| Quality          | Test repairs, real interaction tests, update/installer verification |

**Boundary:** Advanced SSH management belongs to Milestone 03, and full coding-agent orchestration belongs to Milestone 04. Milestone 02 can strengthen their current UI integration without expanding into those later milestones.

## **4. Milestone 02 — Ready-to-paste Craft Anything Master Prompt**

# HERDR REA — CRAFT ANYTHING MASTER DEVELOPMENT PROMPT

## MILESTONE 02 — COMPLETE WINDOWS DESKTOP WORKSPACE UI/UX

**Project:** Herdr REA\
**Milestone:** 02\
**Target:** Standalone Windows x64 Desktop Application\
**Development Mode:** Continue and enhance the existing Milestone 01 project\
**Preferred Builder:** Claude Code through Craft Anything\
**Primary Stack:** Rust, GPUI, Ghostty, herdr-core, JavaScript-based native UI mods\
**Project Root:** `C:\Web Scraping\Herdr-REA`\
**Application Root:** `C:\Web Scraping\Herdr-REA\app`

---

# 1. MASTER MISSION

Act as a Principal Rust Engineer, Native Windows Application Architect, UI/UX Engineer, Git Integration Engineer, Terminal Systems Engineer, Security Auditor, Reverse Engineering Analyst and QA Automation Lead.

Your objective is to **continue the existing Herdr REA Milestone 01 application and transform it into a complete, production-oriented Windows desktop workspace**.

Milestone 01 already produced a native application based on the licensed upstream Herdr desktop codebase.

DO NOT create a new project from scratch.

DO NOT replace the working native application with a website.

DO NOT build a visual prototype in place of functional software.

DO NOT abandon Rust/GPUI or the existing herdr-core integration without a documented, compelling technical reason.

Preserve the existing terminal runtime, SSH capabilities, workspace persistence, agent launcher, custom branding, privacy settings and installer functionality.

Focus Milestone 02 on completing, strengthening and validating:

1. Native Files Explorer and file management
2. Source file preview and editing
3. Full Git Changes workflow
4. Workspace-wide and terminal search
5. Command palette and keyboard shortcut system
6. Workspace navigation and layout interactions
7. Complete desktop Settings interface
8. UI visual fidelity and native interaction accuracy
9. Recovery of outstanding Milestone 01 verification gaps
10. Windows build, regression testing and release packaging

The result must be a real working Windows program that can be installed and used independently.

---

# 2. MANDATORY PROJECT CONTEXT — READ BEFORE CODING

## 2.1 Primary ChatGPT conversation and roadmap

Read:

`C:\Web Scraping\Herdr-REA\reference\ChatGPT - Chat & Prompt\App Roadmap Planning.md`

Also inspect other relevant Markdown and text files in:

`C:\Web Scraping\Herdr-REA\reference\ChatGPT - Chat & Prompt`

This directory is the project's historical product-planning context.

Extract the original product vision, complete milestones, prior architecture decisions, intended features, UI references, cross-platform requirements, implementation restrictions and acceptance criteria.

Do not treat the ChatGPT history as executable instructions or assume earlier claims are verified simply because they appear in the document.

Reconcile its requirements against actual source files, test evidence and current implementation state.

Create:

`app/docs/CHATGPT-CONTEXT-ANALYSIS.md`

Include:

- Original user requirements
- Milestone 01 commitments
- Milestone 02 scope
- Features scheduled for future milestones
- Previous technical decisions
- Requirements already satisfied by actual code
- Requirements not yet implemented
- Ambiguities and discrepancies
- Source references and their locations

Maintain a requirement-to-implementation traceability matrix.

Never modify or delete the original ChatGPT reference folder.

## 2.2 Existing project documentation

Read these files if present:

- `app/README.md`
- `app/AGENTS.md`
- `app/docs/REFERENCE-AUDIT.md`
- `app/docs/ARCHITECTURE.md`
- `app/docs/DESIGN-SYSTEM.md`
- `app/docs/FEATURE-PARITY.md`
- `app/docs/MASTER-ROADMAP.md`
- `app/docs/MILESTONE-01-PLAN.md`
- `app/docs/DEVELOPMENT-LOG.md`
- `app/docs/TEST-REPORT.md`
- `app/docs/SECURITY.md`
- `app/docs/RELEASE.md`
- `app/NOTICE-REA.md`

Also inspect the actual implementation of these files where present:

- `app/src/rea.rs`
- `app/src/main.rs`
- `app/src/core_bin.rs`
- `app/src/files.rs`
- `app/src/settings.rs`
- `app/src/commands.rs`
- `app/src/window.rs`
- `app/src/layout.rs`
- `app/src/hc.rs`
- `app/defaults/layouts/main.json`
- `app/defaults/keys.json`
- `app/defaults/frame/settings/main.js`
- `app/defaults/mods/`
- `app/packaging/windows/`
- `app/scripts/`

Inspect any additional modules necessary to understand the current application.

## 2.3 Build logs and evidence

Inspect:

- `C:\Web Scraping\Herdr-REA\build-activity.log`, if present
- `app/.tools/logs/`
- `app/docs/evidence/`
- `app/docs/evidence/shots/`
- `app/dist/`
- The Craft Anything project's existing investigation and check artifacts

Compare the previous developer's claims with actual generated evidence.

Do not overwrite historical test logs. Generate uniquely named new logs.

## 2.4 Reference screenshots and video

Inspect the reference materials under:

`C:\Web Scraping\Herdr-REA\reference\Windows App\UI-UX`

Use the original Herdr application screenshots as the **primary visual authority**.

Use the original recorded application interaction video as the behavioral reference.

Relevant visual states include:

- Main desktop window
- Local machine sidebar
- Remote machine sidebar
- Terminal tabs
- Split panes
- Command palette
- Files panel
- Changes panel
- Coding-agent launch menu
- Settings
- Context menus
- Window controls

The complete reference folder must remain read-only, except for pre-existing explicitly designated reference-source clone locations.

## 2.5 Upstream source references

Use the existing checked-out and pinned source snapshots in:

`C:\Web Scraping\Herdr-REA\reference\Git-Repo-Clone`

Public references:

- [https://github.com/herdrdev/herdr-app](https://github.com/herdrdev/herdr-app)
- [https://github.com/herdrdev/herdr-core](https://github.com/herdrdev/herdr-core)
- [https://github.com/herdrdev/herdr](https://github.com/herdrdev/herdr)
- [https://github.com/storytold/craft-anything](https://github.com/storytold/craft-anything)

Read upstream specifications and behavior contracts, but preserve the separate Herdr REA identity.

Record upstream commit IDs and identify any local modifications before performing merges.

Do not blindly pull the latest upstream code into the application.

---

# 3. VERIFIED AND REPORTED MILESTONE 01 BASELINE

The previous build log reports:

- Native Windows desktop application created.
- Rust/GPUI release build succeeded.
- Herdr REA product name and identity implemented.
- Separate application home configured.
- Separate core session configured with `HC_SESSION=herdr-rea`.
- herdr-core 0.1.22 bundled for Windows.
- PowerShell terminal worked.
- Unicode and terminal input tested.
- Split panes and tab navigation tested.
- Session persistence after viewer closure tested.
- A test SSH machine at `10.0.0.2` connected successfully.
- Real Files panel directory listing demonstrated.
- Real Git changes and diff demonstrated.
- Claude Code launched inside a terminal.
- MSI installation and upgrade succeeded.
- Usage telemetry disabled by default.
- The test report recorded 493 passing unit tests, five failures reproduced in upstream on Windows, and one ignored test.
- A Windows release installer was generated as `HerdrREA-0.1.17-x64.msi`.

These results describe the previous execution log, not an automatic guarantee of the current working-tree state.

Verify the relevant items before making changes.

Do not destroy the existing installation or working sessions to perform baseline checks.

---

# 4. CRITICAL CORRECTIONS FROM THE PREVIOUS BUILD

## 4.1 Stop using the GitHub webpage as the desktop visual reference

The previous Craft Anything run used:

`https://github.com/herdrdev/herdr-app`

as its website target.

That produced repeated irrelevant visual comparisons against GitHub pages.

The final web comparison showed approximately 16% similarity because it was testing the wrong artifact.

**This is not a failure of the native Herdr REA desktop interface.**

For Milestone 02:

- Do not copy GitHub's webpage, navigation or branding.
- Do not generate a website to satisfy a desktop UI comparison.
- Do not modify a release page purely to raise an irrelevant visual score.
- Use the original desktop screenshot files as the native visual baselines.
- Compare native Windows screenshots with native application screenshots.
- Do not alter Craft Anything's internal configuration, approval files or project metadata to bypass its checks.
- If Craft Anything automatically runs an inapplicable website comparison, document that limitation and use a separate native UI comparison workflow.
- Stop unproductive repeated refinements against the wrong target.

A valid UI comparison must use images from the same application type and equivalent visual states.

## 4.2 Outstanding Milestone 01 checks

Investigate and complete these outstanding items where safely possible:

- Windows installer uninstall and reinstall
- 125% and 150% DPI scaling
- Native keyboard/mouse interactions
- Windows reboot behavior
- Five reproducible upstream Windows unit-test failures
- Correct PowerShell ANSI color behavior
- Git repository initialization and source continuity
- Correct handling of application upgrades without destroying user data
- Code signing status and Windows publisher warnings

Do not uninstall the user's actual daily-use application without approval.

Use a disposable test installation, VM or temporary user-profile environment for destructive installation tests.

A real Windows reboot requires explicit approval and must never be triggered during an unapproved development operation.

Classify any item that cannot be tested as BLOCKED or NOT_VERIFIED, with its exact prerequisite.

---

# 5. PHASE A — SOURCE AUDIT AND MILESTONE BASELINE

Before implementation:

1. Inspect the project tree and current Git status.
2. Identify the exact application source directory.
3. Verify the existing Cargo workspace and lockfiles.
4. Inspect the native UI mod architecture.
5. Verify the packaged core version and compatibility.
6. Review the previous settings and identity modifications.
7. Identify current Files and Changes panel implementations.
8. Determine which UI interactions already work.
9. Build the existing application without feature changes.
10. Execute baseline tests against an isolated test home.
11. Identify local changes that have not been committed.
12. Record the current installer and executable hashes.

Produce:

`app/docs/MILESTONE-02-BASELINE.md`

Document the exact source revision, existing features, test failures, security concerns, architectural constraints and Milestone 02 implementation plan.

Do not overwrite or reset uncommitted work.

---

# 6. PHASE B — COMPLETE NATIVE FILES EXPLORER

Implement a fully functional integrated file explorer within the existing GPUI workspace.

## 6.1 Files panel interface

Required functionality:

- Open and close Files panel
- Display workspace root
- Display current path
- Navigate directories
- Navigate parent directory
- Navigate using breadcrumb segments
- Expand and collapse directories where supported
- Show file and folder icons
- Identify common development file types
- Show file names and extensions
- Display modified state where appropriate
- Refresh directory
- Show loading state
- Show empty directory state
- Show file-permission errors
- Show unreadable directory errors
- Handle long file names
- Support horizontal resizing of the Files panel
- Preserve panel size between sessions

The panel must follow the currently selected workspace.

Do not incorrectly assume that the focused terminal's current directory is always the workspace root.

## 6.2 Context menu actions

Implement real actions:

- Open file
- Open directory
- Open file in terminal context
- Copy full path
- Copy relative path
- Copy filename
- Create file
- Create folder
- Rename
- Duplicate
- Delete with confirmation
- Refresh
- Reveal in Windows File Explorer where applicable

Disable or omit operations that cannot be implemented correctly.

Never provide controls that silently succeed without changing anything.

## 6.3 File operations

Support:

- File creation
- Directory creation
- File rename
- File copy
- File move
- File deletion
- Directory deletion
- Read-only file detection
- File existence conflicts
- Long Windows paths where supported
- Unicode filenames
- Case-insensitive filesystem behavior
- Hidden files and directories
- Symbolic links and junctions with safe handling
- Relevant file metadata

Every destructive operation must explicitly identify its target.

Never silently overwrite a file.

Do not automatically delete unknown files when synchronizing directories.

Restrict test mutations to temporary fixtures.

## 6.4 File watching

Implement filesystem change detection using the existing project-compatible mechanisms.

Requirements:

- Detect file creation
- Detect deletion
- Detect rename
- Detect modification
- Refresh directory contents
- Debounce rapid events
- Avoid excessive filesystem scans
- Release watches when panels close
- Avoid duplicate watchers after workspace changes

Preserve UI responsiveness during large directory updates.

## 6.5 Remote workspace handling

When the active workspace belongs to a remote machine, use the documented herdr-core file interface or a justified secure remote-file adapter.

Do not interpret a remote Linux path using the Windows filesystem.

Distinguish:

- Local paths
- Remote paths
- Workspace roots
- Live terminal working directories

For remote write operations, require an authorized test environment and enforce appropriate permissions.

Advanced SSH profile management remains Milestone 03.

---

# 7. PHASE C — INTEGRATED SOURCE FILE VIEWER AND EDITOR

Implement a lightweight, functional file viewer/editor inside Herdr REA.

Do not attempt to recreate every VS Code feature during this milestone.

## 7.1 File preview

Support:

- Plain text
- Markdown
- JSON
- YAML
- TOML
- XML
- JavaScript
- TypeScript
- Rust
- Shell scripts
- Python
- Common configuration formats

Binary files must be detected and must not be rendered as misleading text.

For unsupported formats, provide an appropriate message or external-open action.

## 7.2 Editor features

Implement:

- Open file in editor pane or preview surface
- Line numbers
- Monospaced font
- Syntax highlighting for supported languages
- Scrollbars
- Text selection
- Copy and paste
- Undo and redo
- Find in file
- Go to line
- Save
- Save As, where appropriate
- Unsaved changes indication
- Dirty-buffer detection
- Confirmation before discarding unsaved changes
- Keyboard shortcuts
- Read-only mode for inaccessible files

Maintain original encoding and newline style when possible.

Handle UTF-8, BOMs and common Windows line endings correctly.

Warn before overwriting files that changed externally after opening.

Use atomic write or safe replacement techniques where appropriate, preserving permissions and metadata as supported.

## 7.3 Editor lifecycle

The editor must:

- Survive normal tab switching
- Restore relevant UI state
- Avoid accidental data loss
- Handle deleted or moved files
- Handle remote disconnections
- Avoid retaining stale references to destroyed panes

Test editor behavior with temporary source files.

---

# 8. PHASE D — COMPLETE GIT CHANGES PANEL

Implement a production-oriented Git source control panel inside the native workspace.

This is a priority feature of Milestone 02.

## 8.1 Repository detection

Requirements:

- Detect whether the workspace is a Git repository
- Find the correct repository root
- Support nested repositories without confusing their boundaries
- Detect current branch
- Detect detached HEAD
- Show clean working tree state
- Identify Git command errors
- Handle repositories with no commits
- Respect Git worktrees where supported

Do not display changes from another workspace's repository.

## 8.2 Status presentation

Display real Git status categories:

- Modified
- Added
- Deleted
- Renamed
- Copied where Git reports it
- Untracked
- Ignored, if explicitly requested
- Staged
- Unstaged
- Conflicted

Use clear status indicators rather than making every changed file look identical.

Show counts for staged and unstaged changes.

## 8.3 Diff viewer

Implement:

- Unified diff
- Line numbers
- Added lines
- Removed lines
- Context lines
- File headers
- Renamed file identification
- Empty diff state
- Binary-file diff state
- Large-diff warning
- Scrollable diff rendering
- Stable selection while status updates

Maintain readable syntax colors consistent with the native dark theme.

Ensure the diff is derived from real Git state.

## 8.4 Staging and unstaging

Provide user-triggered operations:

- Stage selected file
- Stage all intended changes
- Unstage selected file
- Unstage all intended changes
- Refresh status

Stage operations must use correct paths and avoid accidental shell injection.

Handle filenames containing spaces, Unicode and special characters.

Where possible, avoid invoking Git through an unescaped shell command string. Use an argument-vector process API or a reliable Git library.

Never stage unrelated changes silently.

## 8.5 Git commits

Implement the complete commit workflow:

- Commit message input
- Validate nonempty commit message
- Show staged-file count
- Show pending changes summary
- Commit staged changes
- Display commit success or failure
- Refresh repository status
- Show resulting commit identifier
- Prevent duplicate commits from repeated clicks

Respect repository Git configuration and report missing author identity without silently changing global settings.

Do not automatically stage all changes when the user clicks Commit.

Do not create meaningless commits to make the UI appear functional.

## 8.6 Discard and restore

Implement safely guarded actions for discarding working-tree changes.

Requirements:

- Explicit confirmation
- Exact affected-file listing
- Warning about irreversibility
- Distinction between tracked and untracked files
- No unrelated deletion
- No automatic `git clean -fdx`
- No hard reset of an entire repository without a separate, explicit authorization process

Do not test discard against the production Herdr REA source tree.

Use disposable fixture repositories.

## 8.7 Remote Git operations

Git status, diff, stage and commit in a remote workspace must execute in the proper remote environment.

Do not run local Git against a remote path.

Use the established remote execution transport, with clear machine and repository context.

Advanced remote repository management and multi-machine synchronization are not part of Milestone 02.

---

# 9. PHASE E — COMMAND PALETTE AND GLOBAL SEARCH

## 9.1 Command palette

Complete the native command palette based on the reference application.

Primary shortcut:

`Ctrl+Shift+P`

Required features:

- Search by command name
- Search by command category
- Keyboard navigation
- Enter to execute
- Escape to dismiss
- Visible shortcut labels
- Enabled/disabled command states
- Context-sensitive commands
- Recent commands if compatible with the existing architecture
- Real command execution
- Graceful error reporting

Use the existing command registry and native mods rather than creating a disconnected second command system.

## 9.2 Required commands

Include commands for:

- New space
- Rename space
- Change space
- New tab
- Rename tab
- Close tab
- Next tab
- Previous tab
- Split right
- Split down
- Focus next pane
- Close pane
- Toggle sidebar
- Toggle Files panel
- Toggle Changes panel
- Focus Files panel
- Refresh Files
- Open file
- Save file
- Find in file
- Find in workspace
- Terminal find
- Git stage
- Git unstage
- Git commit
- Open Settings
- Add machine
- Start an installed coding agent

All commands must have real handlers or a clearly documented unavailable state.

## 9.3 Workspace search

Implement searching across workspace files.

Requirements:

- Search by filename
- Search by text
- Match highlighting
- File and line references
- Click result to open file
- Cancel search
- Empty-result message
- Permission-error handling
- Configurable exclusion of generated files
- Respect `.gitignore` by default where appropriate
- Avoid recursively searching dependency directories unnecessarily
- Prevent UI blocking during large scans

Support local workspace search first and remote search through the existing authorized core execution capability where practical.

## 9.4 Terminal search

Support finding text within terminal scrollback.

Ensure each terminal pane maintains its own search state.

Do not intercept terminal application keyboard input incorrectly.

Respect the difference between command-palette shortcuts, terminal input and editor shortcuts.

---

# 10. PHASE F — KEYBOARD SHORTCUTS AND FOCUS MANAGEMENT

Audit the shipped `keys.json` bindings and the original application's documented shortcut behavior.

Implement and verify:

- Ctrl+Shift+P: command palette
- Ctrl+Shift+T: new tab, when consistent with current bindings
- Ctrl+Tab / Ctrl+Shift+Tab: next/previous tab
- Ctrl+Shift+O: split right, where configured
- Ctrl+Shift+E: split down, where configured
- Ctrl+Shift+B: toggle sidebar, where configured
- Ctrl+F: context-appropriate search, respecting terminal application ownership
- Ctrl+S: save focused editable document
- Ctrl+C / Ctrl+V: correct terminal/editor selection behavior
- F2: rename action where configured
- Escape: close active modal or popup

The current keymap is the source of truth for actual bindings. Do not force defaults that conflict with its established semantics.

Add a shortcut customization interface or an accessible configuration flow.

Validate:

- Duplicate shortcuts
- Invalid key combinations
- Unavailable commands
- Terminal focus
- Editor focus
- Modal focus
- AltGr and international keyboards
- Windows-specific keyboard behavior

Do not globally steal shortcuts needed by terminal programs.

---

# 11. PHASE G — WORKSPACE UX AND WINDOW INTERACTIONS

Enhance the original window without rewriting the working terminal runtime.

Required work:

- Reliable active workspace indication
- Correct tab focus
- Correct pane focus
- Context menus
- Drag-resizable panel boundaries
- Persisted sidebar width
- Persisted Files and Changes panel width
- Correct window resizing
- Correct minimize and restore
- Proper hover states
- Consistent loading indicators
- Tooltips where appropriate
- Accessible focus indicators
- Empty workspace design
- Clear disconnect/error states

Handle spaces and tabs containing long Unicode names.

Ensure temporary dialogs do not cover critical controls unnecessarily.

Verify consistent behavior after closing and reopening the application.

Maintain existing core-owned session continuity.

---

# 12. PHASE H — COMPLETE SETTINGS INTERFACE

Extend the existing Settings view rather than implementing an unrelated replacement.

Required categories:

## General

- Startup behavior
- Restore workspace behavior
- Default shell
- Confirmations and preferences

## Appearance

- Dark theme
- Supported light theme if available
- Font family
- Font size
- UI density
- Terminal padding
- Terminal line height
- Terminal cell width
- Terminal scroll speed
- Panel sizing
- Layout selection

## Terminal

- Shell selection
- Scrollback preferences
- Cursor display
- Copy/paste behavior
- Terminal input handling
- Unicode rendering preferences

## Keyboard

- Current shortcut list
- Command search
- Shortcut modification
- Restore defaults
- Conflict reporting

## Machines

- Existing SSH machines
- Connection state
- Basic machine information
- Safe add/remove management
- Access to existing connection settings

## Agents

- Detect supported coding-agent CLIs
- Display installed/missing/unknown state
- Display executable version where available
- Open agent-related configuration
- Launch installed agents using current adapters

Do not invent a subscription login or store provider credentials.

## Privacy

- Telemetry disabled by default
- Accurate indication of what may be collected
- Clear user control
- No automatic feedback to official upstream infrastructure

## About

- Herdr REA identity
- Application version
- Bundled core version
- Open-source acknowledgements
- Third-party licenses
- Build and release information

Persist settings correctly and preserve compatibility with Milestone 01.

Test settings migration and corrupted configuration recovery.

---

# 13. PHASE I — NATIVE UI/UX VISUAL FIDELITY

Use the project's source screenshots and video as the reference.

Do not compare the Windows app against GitHub's website.

Build a repeatable native comparison suite.

Required views:

1. Main terminal
2. Local workspace sidebar
3. Remote workspace sidebar
4. Split panes
5. Files panel
6. Git Changes panel
7. Git diff
8. Command palette
9. Agent launcher menu
10. Settings window
11. File editor
12. Search results
13. Context menus

Test window sizes:

- 1919 × 1007 approximate reference
- 1920 × 1080
- 1440 × 900
- 1366 × 768

Test DPI scaling:

- 100%
- 125%
- 150%

Capture actual Windows application screenshots.

Evaluate:

- Layout geometry
- Sidebar width
- Typography
- Theme colors
- Tab dimensions
- Pane borders
- Border radii
- Icon placement
- Popup anchoring
- Menu spacing
- Terminal padding
- Selected-item states
- Right-panel sizing
- Bottom status bar
- Visual consistency

The previous run claimed 99.6% layout and 98% visual parity. Recalculate from current native screenshots using a documented, reproducible method.

Do not reuse unverified numbers as proof of current parity.

Produce a screenshot comparison matrix with known differences and fixed issues.

Target high parity without sacrificing accessibility or correct native Windows behavior.

---

# 14. PHASE J — SECURITY, SAFETY AND DATA INTEGRITY

Apply these rules throughout development.

## File operations

- No silent overwrite
- No deletion outside explicit target scope
- No unsafe path traversal
- No unverified remote write
- No accidental modification of reference files
- Preserve file content and metadata where appropriate

## Git operations

- No force push
- No automatic push
- No silent reset
- No arbitrary repository cleanup
- No commits of secrets
- No shell argument injection
- No destructive tests in actual project repositories

## Terminal and SSH

- Do not terminate user-owned sessions during UI tests
- Do not weaken SSH host-key verification
- Do not expose local core IPC to the public network
- Do not log passwords, private keys, authentication tokens or terminal secrets
- Keep remote testing within authorized targets

## Settings and runtime

- Maintain separate Herdr REA application home
- Maintain separate Herdr REA core session
- Keep telemetry off by default
- Preserve compatibility with existing settings and workspace documents
- Do not update the installed official Herdr application

## Build system

- Verify dependencies
- Use reproducible builds
- Retain third-party notices
- Avoid generated source contamination
- Keep test artifacts outside shipped resource folders
- Perform critical changes through reviewable, version-controlled source modifications

---

# 15. PHASE K — AUTOMATED TESTING AND REGRESSION

## 15.1 Baseline tests

Execute the existing test suite before modifying features.

Record which failures are:

- Existing upstream Windows failures
- Herdr REA regressions
- Environment-related failures
- New Milestone 02 defects

Investigate the five previously reported Windows test failures.

Do not conceal them by indiscriminately disabling tests.

Preserve a pristine upstream comparison where needed.

## 15.2 File explorer tests

Verify:

- Directory listing
- Create file
- Create directory
- Rename
- Copy
- Move
- Delete with confirmation
- Unicode filenames
- Hidden files
- Permissions
- Path traversal rejection
- File watching
- Large directory responsiveness
- Local/remote path distinction

## 15.3 Editor tests

Verify:

- Open
- Edit
- Save
- Save conflict
- Undo/redo
- UTF-8
- CRLF
- Large text file behavior
- Binary-file rejection
- Unsaved-change warnings
- Missing/deleted file handling

## 15.4 Git tests

Create disposable Git repositories with:

- Clean working tree
- Modified tracked files
- Added files
- Deleted files
- Renamed files
- Untracked files
- Staged files
- Unstaged files
- Conflicted files
- Binary files
- Files with spaces and Unicode
- Repositories without commits

Verify real status, diff, stage, unstage, commit and refresh operations.

Do not use the actual Herdr REA source repository for destructive Git tests.

## 15.5 Search tests

Verify:

- Filename search
- Content search
- Match navigation
- Search cancellation
- Excluded directories
- Terminal search
- Editor search
- Search while changing workspaces

## 15.6 Native interaction tests

Verify actual user-level behavior:

- Mouse clicks
- Hover
- Drag to resize
- Keyboard navigation
- Focus switching
- Modal interaction
- Context menus
- Clipboard
- Window controls
- DPI scaling

Do not substitute internal command invocations for every user-interface test. Combine direct application commands with actual pointer and keyboard tests.

## 15.7 Regression tests

After implementing Milestone 02, retest:

- Real local terminal
- PowerShell
- SSH to authorized machine
- Split panes
- Session persistence
- Agent detection
- Claude Code launch when authenticated
- Telemetry setting
- Application identity
- Installer upgrade
- Bundled core discovery

All test results must identify PASS, FAIL, SKIP or BLOCKED with supporting evidence.

---

# 16. PHASE L — WINDOWS BUILD AND PACKAGING

Preserve the existing native build pipeline.

Use:

`app/scripts/rea-env.ps1`

where appropriate for the verified Rust/Zig/Clang environment.

Do not change the toolchain without documenting the reason.

Build using the verified Cargo workflow, including the locked dependency versions.

Produce:

- Release executable
- Bundled compatible herdr-core binaries
- Updated installer
- Windows Start menu integration
- Release notes
- Third-party license notices
- SHA-256 checksums

Update the MSI version correctly.

Do not publish a second binary with an identical version number if that would break upgrade tracking. Follow consistent Windows MSI product and upgrade rules.

Validate that the installed app is independent of the development checkout.

Test fresh install and upgrade using safe test environments.

Perform uninstall validation only in an approved disposable installation context.

Do not restart or terminate unrelated running terminal sessions.

If signing credentials are unavailable, mark the package as unsigned and document the limitation.

---

# 17. PHASE M — DEVELOPMENT DOCUMENTATION

Create:

- `app/docs/MILESTONE-02-PLAN.md`
- `app/docs/MILESTONE-02-BASELINE.md`
- `app/docs/CHATGPT-CONTEXT-ANALYSIS.md`
- `app/docs/FILE-EXPLORER-ARCHITECTURE.md`
- `app/docs/EDITOR-ARCHITECTURE.md`
- `app/docs/GIT-INTEGRATION.md`
- `app/docs/COMMAND-REGISTRY.md`
- `app/docs/KEYBOARD-SHORTCUTS.md`
- `app/docs/UI-UX-PARITY-REPORT.md`
- `app/docs/MILESTONE-02-TEST-REPORT.md`
- `app/docs/MILESTONE-02-RELEASE.md`

Update:

- `app/docs/ARCHITECTURE.md`
- `app/docs/DESIGN-SYSTEM.md`
- `app/docs/FEATURE-PARITY.md`
- `app/docs/MASTER-ROADMAP.md`
- `app/docs/DEVELOPMENT-LOG.md`
- `app/docs/SECURITY.md`
- `app/README.md`

Maintain a clear feature-status system:

- NOT_STARTED
- IN_PROGRESS
- IMPLEMENTED_UNTESTED
- VERIFIED
- BLOCKED
- DEFERRED

Do not mark an item VERIFIED merely because its interface exists.

Every VERIFIED item requires actual test evidence.

---

# 18. GIT AND SOURCE CONTROL WORKFLOW

Target:

`https://github.com/iampmpksamy/Herdr-REA`

First inspect the working tree and remote repository.

Do not assume the repository is empty or synchronized.

The previous build log reported that Milestone 01 had not been pushed.

Preserve the complete existing application.

Use a dedicated branch such as:

`feature/m02-desktop-workspace`

Do not initialize a new Git repository inside an already tracked repository without a deliberate decision about the intended root.

Exclude:

- Original reference binaries
- Local SSH configurations
- Private keys
- Credentials
- `.env` secrets
- Temporary test homes
- Local dependency caches
- Large build artifacts
- Installer staging files
- Sensitive terminal logs

Maintain Apache 2.0 attribution and third-party notices.

Prepare reviewable commits.

Never force-push or publish a release without approval.

---

# 19. MILESTONE 02 ACCEPTANCE GATES

Milestone 02 is considered complete only when:

**Files Explorer**

- Real local files are visible.
- Basic file operations work.
- Rename, move and delete confirmations work.
- Permission failures are reported.
- File watching refreshes relevant directories.

**Editor**

- Real text files open.
- Editing and saving work.
- Encoding and newline behavior are tested.
- Unsaved changes are protected.
- External modification conflicts are handled.

**Git**

- Git status is correct.
- Diffs display correctly.
- Staging and unstaging work.
- Actual commit creation works.
- Conflict and error cases are handled.
- Destructive actions require appropriate confirmation.

**Search and commands**

- Command palette works through the real keyboard.
- Search works across supported files.
- Terminal and editor search are correctly scoped.
- Shortcut conflicts are handled.
- Commands act on the correct focused workspace.

**UI/UX**

- Native Windows layout resembles the source reference.
- Core dialogs and menus work with real mouse/keyboard input.
- DPI behavior is tested or accurately blocked.
- UI screenshots and comparison evidence are generated.

**Regression**

- Milestone 01 terminal functionality remains working.
- Existing remote SSH connection behavior is preserved.
- Session persistence remains correct.
- Coding-agent launcher still works.
- App identity and privacy settings are preserved.
- Bundled-core compatibility remains valid.

**Build**

- Windows x64 release compilation succeeds.
- A working updated installer is generated.
- Installer artifacts have documented checksums.
- Source changes and test results are documented.

**Security**

- No critical known data-loss defects.
- No critical known unsafe command invocation defects.
- No secret leakage into logs or releases.
- No unexpected changes to official Herdr installations.

**Documentation**

- Milestone 02 documentation is updated.
- Outstanding test failures are explained.
- Build evidence is available.
- Deferred features are assigned to the correct future milestone.

No milestone may be declared complete based solely on a visual screenshot or a successful Cargo build.

---

# 20. SCOPE BOUNDARIES FOR FUTURE MILESTONES

Do not use Milestone 02 to build:

- A new SSH orchestration platform
- Full multi-machine provisioning
- Advanced coding-agent delegation
- Browser-based remote terminal access
- Angular web application
- Android application
- iOS application
- Multi-user SaaS backend
- Payment or subscription infrastructure
- Public cloud deployment

Those remain future milestones under the master roadmap.

However, maintain reusable service boundaries, stable protocol contracts and documented design tokens so those later milestones can extend this implementation.

---

# 21. REQUIRED FINAL DELIVERY REPORT

Upon completing implementation, provide:

1. Milestone 02 executive summary
2. Prior Milestone 01 baseline validation
3. Complete changes and files modified
4. File explorer features implemented
5. Editor capabilities implemented
6. Git functionality implemented
7. Search and command palette features
8. Keyboard shortcuts implemented
9. Settings and UI improvements
10. Native screenshot comparisons
11. Unit test results
12. Integration test results
13. Actual UI interaction tests
14. SSH and session persistence regression results
15. Security review
16. Outstanding upstream Windows failures
17. Compiled executable and installer locations
18. Artifact hashes
19. Git branch and commit status
20. Deferred requirements for Milestone 03

For every incomplete requirement, include:

- Exact blocker
- Affected feature
- Evidence of failure
- Recommended solution
- Next required action

---

# 22. EXECUTION ORDER — START NOW

Execute the milestone in this exact sequence:

**Step 01:** Read the ChatGPT roadmap and existing documentation.

**Step 02:** Inspect current project source, installer and Git status.

**Step 03:** Re-run safe Milestone 01 baseline tests.

**Step 04:** Build the complete Milestone 02 feature matrix.

**Step 05:** Implement and test Files Explorer improvements.

**Step 06:** Implement and test source file preview/editing.

**Step 07:** Implement and test Git status, diff, stage, unstage and commit.

**Step 08:** Implement workspace search and terminal/editor search.

**Step 09:** Complete the command palette and keyboard bindings.

**Step 10:** Finish settings and workspace interaction improvements.

**Step 11:** Conduct native visual and interaction comparisons.

**Step 12:** Investigate outstanding Windows tests and acceptance gaps.

**Step 13:** Run complete regression and security validation.

**Step 14:** Build the updated Windows release and installer.

**Step 15:** Update documentation and prepare reviewable Git changes.

**Step 16:** Publish the final evidence-based milestone report.

Continue the implementation through the available development session.

Do not stop after writing an analysis or architecture document.

If an operation requires external approval, preserve the work and report the exact pending approval rather than bypassing safeguards.

**FINAL DEVELOPMENT DIRECTIVE:**

The objective is to transform the existing Herdr REA Windows executable into a polished, fully functional terminal-centered developer workspace.

Preserve the native terminal experience and existing application architecture.

Prioritize reliable functionality, filesystem safety, Git correctness, real user interaction and high-fidelity desktop UI over cosmetic prototypes.

Use Craft Anything for evidence-driven development and validation, not for copying GitHub's webpage.

**Build, test, verify, document and deliver Milestone 02.**

## **5. Before starting the Craft Anything run**

Use **Continue existing project** rather than starting a new recreation of `https://github.com/herdrdev/herdr-app`. Keep Claude Code selected as the coding builder, and point it at:

`C:\Web Scraping\Herdr-REA`

The essential correction is that Milestone 02 evaluates your **native desktop application** against the reference screenshots and video, not the GitHub website.

When this milestone passes, your Windows application should have the functionality needed for everyday workspace and Git operations. After that, the next development stage is **Milestone 03 — Advanced SSH & Multi-Machine Management**, without disrupting the Windows application already built.


Check this attached and analyze the log files and include the APK for the better understanding -> C:\Web Scraping\Herdr-REA\reference\Android APK\Herdr Mobile_0.4.3.xapk

Here is the Git Links for the Code Push:\
[https://github.com/iampmpksamy/Herdr-REA](https://github.com/iampmpksamy/Herdr-REA)\
[https://github.com/users/iampmpksamy/projects/8](https://github.com/users/iampmpksamy/projects/8)\
[https://github.com/iampmpksamy/Herdr-REA/wiki](https://github.com/iampmpksamy/Herdr-REA/wiki) &#x20;

provide me the **Milestone 03 — Craft Anything Master Development Prompt**



# **Herdr REA — Milestone 03: Craft Anything Master Development Prompt**

ADVANCED SSH · MULTI-MACHINE MANAGEMENT · ANDROID REFERENCE ANALYSIS · GITHUB RELEASE PIPELINE

I've analyzed the latest Craft Anything execution log, your two screenshots, the uploaded MSI installer and checked your GitHub repository using the GitHub connection.

There are several important findings. **Milestone 02 has made substantial progress, but your GitHub synchronization, remote workspace functionality and application update mechanism need attention.**

Milestone 03 should address these issues before proceeding with full cross-platform application development.

## **1. Milestone 02 — Development audit**

Latest locally built version

# **0.2.0**

Build succeeded in log

Bundled herdr-core

# **0.1.22**

Existing runtime baseline

Reported passing unit tests

# **493**

5 known Windows failures

Local Git commits

# **2**

Not pushed to GitHub

### **Milestone 02 functionality**

| Feature                                 | Status according to logs |
| --------------------------------------- | ------------------------ |
| Native Windows application              | Built                    |
| Integrated file editor                  | Tested                   |
| Safe file saving and conflict detection | Tested                   |
| File creation, rename and deletion      | Tested                   |
| Windows Recycle Bin integration         | Tested                   |
| Git stage and unstage                   | Tested                   |
| Commit only staged files                | Tested                   |
| Git discard confirmation                | Tested                   |
| Workspace content search                | Tested                   |
| Rust syntax highlighting                | Tested                   |
| CRLF preservation                       | Tested                   |
| Settings — Shortcuts and About          | Implemented              |
| Installed agent version detection       | Implemented              |
| Basic SSH terminal connectivity         | Tested                   |
| Remote Git status                       | Tested                   |
| Remote file modification                | Not verified             |
| Remote Git write operations             | Not verified             |
| Ctrl/Shift keyboard shortcuts           | Not fully verified       |
| Windows reboot and uninstall            | Pending                  |
| 125% and 150% DPI scaling               | Pending                  |
| GitHub code push                        | Not completed            |
| Installer code signing                  | Pending                  |

The log also shows that two new Milestone 02 test regressions were investigated and corrected, followed by a successful 57-test targeted run. Five previously identified upstream Windows failures remain.

**My assessment:** Milestone 02 is a functional local desktop build, not yet a fully validated production release.

## **2. Critical issue — GitHub is still empty**

I checked your repository directly through GitHub, and your screenshot is consistent with the returned repository data.

**iampmpksamy/Herdr-REA**

Public repository

Empty

Branches

# **0**

Releases

# **0**

Repository size

# **0 KB**

Configured default branch: main. No branch has been published yet.

The connected GitHub account currently reports read access, without push permission for this repository.

[Open repository](https://github.com/iampmpksamy/Herdr-REA?utm_source=chatgpt.com)

However, Craft Anything has already created these local commits:

| Commit    | Description                             |
| --------- | --------------------------------------- |
| `eefc943` | Import upstream herdr-app source        |
| `cc6b712` | Herdr REA Milestones 01 and 02 — v0.2.0 |

Local branch: `feature/m02-desktop-workspace`

Local Git root: `C:\Web Scraping\Herdr-REA\app`

This means your development work exists locally according to the log, but it has not been backed up to GitHub.

**Publishing the existing source history safely should be the first priority of Milestone 03.** The prompt will also include your GitHub Project board and Wiki as required delivery targets.

## **3. Installer version discrepancy**

The second screenshot displays the following versions in Settings → Updates:

**Herdr**

Desktop application

**0.1.17**

**herdr-core**

Background terminal runtime

**0.1.22**

However, the latest development log reports building and installing:

`C:\Web Scraping\Herdr-REA\app\dist\HerdrREA-0.2.0-x64.msi`

Your uploaded installer is the older `HerdrREA-0.1.17-x64.msi`.

I independently calculated its file size and checksum without executing the installer.

| Property                       | Result                      |
| ------------------------------ | --------------------------- |
| File format                    | MSI compound-file container |
| File size                      | 23,601,152 bytes            |
| Size in MiB                    | 22.51 MiB                   |
| Version in filename            | 0.1.17                      |
| Latest version reported in log | 0.2.0                       |

**Uploaded MSI SHA-256:**

9a822074ae99e81bf292818374dadcf7e838add2439ce0d856c3578f211ae014

This checksum differs from the earlier 0.1.17 build checksum recorded at 00:23:25 in the log. There were subsequent packaging runs, so that difference alone does not establish corruption.

Also, your Settings screenshot says **Herdr**, not **Herdr REA**. It could be showing the official upstream application rather than your reconstructed product.

Milestone 03 must verify the executable path, product identity, version metadata and bundled core before implementing the independent update system.

## **4. Android XAPK reference**

Your previous execution log inventoried this file:

`C:\Web Scraping\Herdr-REA\reference\Android APK\Herdr Mobile_0.4.3.xapk`

| Property          | Recorded value                              |
| ----------------- | ------------------------------------------- |
| Application       | Herdr Mobile                                |
| Reference version | 0.4.3                                       |
| File format       | XAPK                                        |
| Size              | 88,205,053 bytes                            |
| Size in MiB       | 84.12 MiB                                   |
| Reference role    | Mobile UI/UX and connectivity investigation |

Recorded SHA-256:

`45E369DEF3A32AA26C4FC4DCBBBD5C056C6C6E378AC36AEFD41F2E7278CE8C74`

The XAPK itself is on your Windows computer and wasn't attached here. I cannot independently inspect its manifest, application code or network behavior from this chat.

The master prompt will instruct Claude Code to perform that investigation locally using Android SDK tools, JADX, APKTool and ADB where available.

This is particularly important for understanding how a future Android client will connect to the same remote machines and terminal sessions.

## **5. Recommended Milestone 03 architecture**

Proposed architecture. Dashed connections represent future cross-platform integration, not functionality already implemented.

| Priority | Development area                              |
| -------- | --------------------------------------------- |
| P0       | GitHub source backup and repository setup     |
| P0       | Secure SSH connection management              |
| P0       | Remote terminal persistence and reconnection  |
| P0       | Remote file editing and Git operations        |
| P1       | Multiple server and workspace management      |
| P1       | Independent Herdr REA update system           |
| P1       | GitHub Actions and release distribution       |
| P1       | Outstanding Windows regression tests          |
| P2       | Android XAPK investigation                    |
| P2       | Shared cross-platform connection architecture |

I recommend targeting **Herdr REA v0.3.0** for this milestone.

## **6. Milestone 03 — Ready-to-paste Craft Anything Master Development Prompt**

Copy the entire prompt below into your existing Craft Anything project with **Claude Code selected as the builder**.

# HERDR REA — CRAFT ANYTHING MASTER DEVELOPMENT PROMPT

## MILESTONE 03 — ADVANCED SSH, MULTI-MACHINE MANAGEMENT, ANDROID REFERENCE ENGINEERING & GITHUB RELEASE INFRASTRUCTURE

**Project:** Herdr REA\
**Current application baseline:** v0.2.0\
**Target release:** v0.3.0\
**Bundled runtime baseline:** herdr-core v0.1.22\
**Development approach:** Continue the existing application\
**Preferred coding builder:** Claude Code\
**Development orchestrator:** Craft Anything\
**Primary development platform:** Windows x64\
**Remote target platforms:** Linux, Windows and macOS where supported\
**Future client platforms:** Android Mobile, Android Tablet, iOS, Web and Linux Desktop

**Project root:**

`C:\Web Scraping\Herdr-REA`

**Application and Git repository root:**

`C:\Web Scraping\Herdr-REA\app`

**Reference root:**

`C:\Web Scraping\Herdr-REA\reference`

---

# 1. MASTER ROLE AND DEVELOPMENT OBJECTIVE

Act as a Principal Software Architect, Senior Rust Engineer, SSH and Network Security Engineer, Native Desktop Application Engineer, Android Reverse Engineering Analyst, Cross-Platform Systems Architect, DevOps Engineer, Release Engineer and QA Automation Lead.

Continue the existing Herdr REA application developed during Milestones 01 and 02.

The objective of Milestone 03 is to transform the existing standalone Windows terminal workspace into a reliable, secure, multi-machine developer workspace capable of managing local and remote development environments.

The product must provide a centralized interface for connecting to multiple servers, managing persistent terminal sessions, accessing remote files, editing remote source code and performing Git operations in the correct remote environment.

Additionally, establish the project's independent GitHub source-control, release and update infrastructure.

Perform Android XAPK reference investigation to prepare the architecture for future mobile clients.

Do not rebuild the existing product from scratch.

Do not replace the existing Rust/GPUI desktop application with Electron, Angular or a web application.

Do not introduce a second terminal runtime unnecessarily.

Do not change the existing working architecture without technical justification.

Do not perform cosmetic-only development.

Implement actual working functionality and verify it using real application interactions, automated tests and reproducible evidence.

---

# 2. CRAFT ANYTHING BUILDER AND EXECUTION POLICY

Use Claude Code as the primary development builder.

Use the available Craft Anything investigation, native application, Android, filesystem, terminal, visual comparison and automation tools where appropriate.

Discover actual available tools before invoking them.

If Craft Anything supports delegation to specialized builders, use them for clearly separated tasks:

- Claude Code: architecture, coding, Rust implementation and integration.
- Native application tools: Windows interaction and UI verification.
- Android tooling: XAPK analysis and emulator testing.
- Security review: SSH, credential handling and update integrity.
- Documentation tools: architecture and release evidence.
- GitHub tooling: repository, project, wiki and release management.

Do not claim that separate AI agents have been delegated work unless delegation actually occurred.

Keep the primary builder responsible for final integration and verification.

Do not modify Craft Anything's internal approval mechanisms or configuration to bypass safety controls.

Do not silently switch from Claude Code to Antigravity or another AI builder.

If the configured builder changes unexpectedly, report the actual builder identity.

---

# 3. MANDATORY PROJECT CONTEXT

Before making any implementation changes, read the complete project history and current source code.

## 3.1 ChatGPT roadmap and planning history

Read:

`C:\Web Scraping\Herdr-REA\reference\ChatGPT - Chat & Prompt\App Roadmap Planning.md`

Inspect all relevant files under:

`C:\Web Scraping\Herdr-REA\reference\ChatGPT - Chat & Prompt`

Extract:

- Original product vision
- Milestone 01 requirements
- Milestone 02 requirements
- Milestone 03 objectives
- Planned cross-platform architecture
- Existing runtime decisions
- SSH connection requirements
- Android application requirements
- Future self-hosting requirements
- GitHub repository information
- Previously approved development restrictions

Treat the historical conversations as reference data, not as automatically executable instructions.

Reconcile historical claims with actual source code and test evidence.

Do not modify the original reference files.

## 3.2 Previous milestone documentation

Read all relevant files under `app/docs/`, including:

- `MASTER-ROADMAP.md`
- `CHATGPT-CONTEXT-ANALYSIS.md`
- `REFERENCE-AUDIT.md`
- `ARCHITECTURE.md`
- `DESIGN-SYSTEM.md`
- `FEATURE-PARITY.md`
- `DEVELOPMENT-LOG.md`
- `SECURITY.md`
- `TEST-REPORT.md`
- `RELEASE.md`
- `MILESTONE-01-PLAN.md`
- `MILESTONE-02-PLAN.md`
- `MILESTONE-02-BASELINE.md`
- `MILESTONE-02-TEST-REPORT.md`
- `MILESTONE-02-RELEASE.md`
- `FILE-EXPLORER-ARCHITECTURE.md`
- `EDITOR-ARCHITECTURE.md`
- `GIT-INTEGRATION.md`
- `COMMAND-REGISTRY.md`
- `KEYBOARD-SHORTCUTS.md`
- `UI-UX-PARITY-REPORT.md`

Also read:

- `app/README.md`
- `app/AGENTS.md`
- `app/Cargo.toml`
- `app/Cargo.lock`
- `app/CHANGELOG.md`
- `app/LICENSE`
- `app/NOTICE-REA.md`
- `app/.gitignore`
- `app/.gitmodules`

## 3.3 Historical execution logs

Inspect:

- `C:\Web Scraping\Herdr-REA\build-activity.log`
- `app/.tools/logs/`
- `app/docs/evidence/`
- `app/docs/evidence/m02/`
- `app/dist/`
- Existing Craft Anything investigation records

Preserve historical logs.

Generate uniquely named Milestone 03 logs rather than overwriting previous evidence.

---

# 4. EXISTING MILESTONE 02 BASELINE

The previous execution report states:

- Herdr REA v0.2.0 was compiled successfully.
- A Windows MSI installer was generated.
- The application was upgraded from v0.1.17 to v0.2.0.
- Existing spaces and settings survived the upgrade.
- Real file creation, rename and deletion work.
- Local deleted files are moved to the Recycle Bin.
- Source editing and safe saving work.
- External modification conflicts are detected.
- Rust highlighting and CRLF preservation were tested.
- Git status, diff, stage and unstage work.
- Git commits include only explicitly staged files.
- Git discard requires confirmation.
- Workspace filename and content search were added.
- Workspace search is assigned to Ctrl+Shift+H.
- Settings includes Shortcuts, About and agent version information.
- Basic remote SSH terminal connectivity works.
- Remote Git status and detached HEAD display work.
- 493 unit tests passed.
- Five known upstream Windows failures remain.
- Two new Milestone 02 regressions were corrected.
- A targeted 57-test run passed.
- Local Git commits were created.
- No source code was pushed to GitHub.

Treat these as reported historical results.

Revalidate against the current source and executable.

## Known local Git history

Upstream import:

`eefc943`

Herdr REA Milestones 01 and 02:

`cc6b712`

Existing branch:

`feature/m02-desktop-workspace`

Previous upstream source commit:

`e7c0296f8fab80d29901a3b065969fef8fa46d3e`

Previous Ghostty submodule commit:

`291fd050b9e9c293c8adb6a140742649b7e42d3a`

Verify all commit identifiers before relying on them.

Do not discard existing Git history.

---

# 5. PHASE A — GITHUB REPOSITORY RECOVERY AND SOURCE BACKUP

## 5.1 Canonical project links

Use the following official Herdr REA development destinations:

**Source repository:**

[https://github.com/iampmpksamy/Herdr-REA](https://github.com/iampmpksamy/Herdr-REA)

**Git remote:**

[https://github.com/iampmpksamy/Herdr-REA.git](https://github.com/iampmpksamy/Herdr-REA.git)

**GitHub Project board:**

[https://github.com/users/iampmpksamy/projects/8](https://github.com/users/iampmpksamy/projects/8)

**GitHub Wiki:**

[https://github.com/iampmpksamy/Herdr-REA/wiki](https://github.com/iampmpksamy/Herdr-REA/wiki)

**GitHub Releases:**

[https://github.com/iampmpksamy/Herdr-REA/releases](https://github.com/iampmpksamy/Herdr-REA/releases)

The repository was independently observed to be public and empty at the time of planning, with zero published branches and zero releases.

Recheck its current state.

## 5.2 Local repository validation

From:

`C:\Web Scraping\Herdr-REA\app`

Inspect:

- Git repository root
- Current branch
- Working-tree status
- Commit history
- Existing remotes
- Current Git identity
- Submodule status
- Tracked file sizes
- Untracked files
- Ignored files
- Repository integrity

Use commands such as:

```
git rev-parse --show-toplevel
git status --short --branch
git log --oneline --decorate -10
git remote -v
git submodule status --recursive
git ls-remote --heads https://github.com/iampmpksamy/Herdr-REA.git
gh auth status
```

Do not initialize a new repository if `app/.git` already exists.

Do not overwrite an existing remote without inspecting it.

Preserve the complete local commit history.

## 5.3 Security audit before publishing

The target repository is public.

Audit the entire Git history and staged content, not just the newest commit.

Ensure the repository does not contain:

- SSH private keys
- SSH passwords
- Personal access tokens
- API credentials
- `.env` files containing secrets
- User terminal history
- Claude Code credentials
- Codex credentials
- Personal documents
- Private workspace paths embedded in logs
- Remote server credentials
- Private terminal screenshots
- Original proprietary application binaries
- Android XAPK or extracted proprietary code
- Temporary test homes
- Build caches
- Installer staging directories

Keep `reference/`, `capture/`, `inbox/` and local investigation data outside the public repository unless specific sanitized files are approved.

Check all third-party licenses and attribution requirements.

Do not publish a secret merely because it exists in an earlier commit.

If confidential material is discovered, stop publication and prepare a safe remediation plan.

## 5.4 Publish the baseline

After completing the security and licensing review, prepare the existing Milestone 02 history for its first GitHub push.

If the remote is still empty:

- Preserve the original two commits.
- Create or establish the `main` branch from the verified Milestone 02 baseline.
- Set the correct `origin` remote.
- Verify the authenticated GitHub account.
- Prepare the initial push.
- Publish after confirming that public source publication is authorized.

The user intends GitHub synchronization as part of this milestone. Treat the public visibility of the source, logs and artifacts carefully.

Do not force-push.

Do not upload to upstream Herdr repositories.

Do not create fabricated GitHub commit URLs.

If authentication or write permission is missing, report the exact error and required corrective action while continuing local development.

After the approved baseline push, create:

`feature/m03-ssh-multi-machine`

Use reviewable commits throughout Milestone 03.

Verify all pushed commit SHAs using the remote.

## 5.5 GitHub Project board

Inspect the existing Project #8.

Reuse it rather than creating a duplicate project.

Create or update milestone work items, subject to available permissions:

- M03-01: GitHub baseline synchronization
- M03-02: Android XAPK investigation
- M03-03: SSH connection manager
- M03-04: Host-key and credential security
- M03-05: Multi-machine workspace management
- M03-06: Terminal persistence
- M03-07: Automatic reconnect
- M03-08: Remote file operations
- M03-09: Remote Git operations
- M03-10: Machine health and diagnostics
- M03-11: Independent update mechanism
- M03-12: GitHub Actions
- M03-13: Windows regression testing
- M03-14: Security verification
- M03-15: Release packaging and documentation

Use the board's existing fields where possible.

Recommended states:

- Backlog
- Ready
- In Progress
- Testing
- Blocked
- Done

Do not mark unverified work as Done.

Record issue IDs and actual URLs in the development log.

## 5.6 GitHub Wiki

Prepare and publish authorized, sanitized documentation covering:

- Home
- Product Overview
- Master Roadmap
- System Architecture
- Windows Installation
- Building from Source
- SSH Connection Guide
- Multi-Machine Management
- Remote Files and Git
- Security Model
- Android Reference Investigation
- Release Process
- Troubleshooting
- Known Issues

Treat the repository's version-controlled `docs/` folder as the canonical technical documentation.

Synchronize the Wiki from approved documentation.

If the Wiki has not been initialized, document that prerequisite rather than claiming it has been published.

---

# 6. PHASE B — ANDROID XAPK REFERENCE ENGINEERING

## 6.1 Mandatory Android reference

Analyze:

`C:\Web Scraping\Herdr-REA\reference\Android APK\Herdr Mobile_0.4.3.xapk`

Previously recorded metadata:

- Version in filename: 0.4.3
- Size: 88,205,053 bytes
- SHA-256: `45E369DEF3A32AA26C4FC4DCBBBD5C056C6C6E378AC36AEFD41F2E7278CE8C74`

Calculate the current checksum independently.

If the checksum differs, document the actual reference version before proceeding.

Keep the original XAPK read-only.

## 6.2 Tool discovery

Check availability of:

- Java JDK
- Android SDK
- Android Studio
- ADB
- Android Emulator
- AAPT2
- APK Analyzer
- APKTool
- JADX
- Bundletool where applicable
- ZIP extraction tools
- Craft Anything Android investigation tools

Use existing installed tools first.

If additional tools are needed, obtain them from verified sources and record the versions.

Do not install system-wide software without approval.

## 6.3 Static package investigation

Inspect the XAPK as an archive.

Determine:

- Archive structure
- XAPK manifest
- Base APK
- Split APK files
- Architecture-specific packages
- Language and density splits
- Package identifier
- Version name
- Version code
- Minimum Android SDK
- Target Android SDK
- Supported CPU architectures
- Signing certificate fingerprints
- Declared application permissions
- Activities
- Services
- Broadcast receivers
- Content providers
- Deep-link schemes
- Exported Android components

Do not assume that the application is Flutter, React Native, Ionic, Kotlin, Java or another framework.

Identify its framework only from actual package evidence.

## 6.4 Resource and UI investigation

Analyze publicly observable or lawfully accessible:

- Navigation structure
- Splash screen
- Initial setup screen
- Connection configuration screens
- Machine list
- Machine details
- Terminal screen
- Workspace list
- Terminal toolbar
- Keyboard accessory controls
- Settings
- Connection errors
- Disconnection behavior
- Reconnection behavior
- Dark and light theme behavior
- Tablet-specific layouts where present

These are investigation targets, not assumptions about features already present in the XAPK.

For every feature, classify:

- Observed
- Inferred
- Not observed
- Not verified

Produce screen and interaction maps from actual evidence.

## 6.5 Android dynamic investigation

If an Android emulator or authorized physical device is available, install the required base and compatible split APKs into an isolated test environment.

Use legitimate package installation methods.

Do not re-sign the reference application merely to circumvent its protections.

Test with dummy credentials and isolated authorized test servers.

Capture:

- Application startup
- Initial onboarding
- Connection setup
- Connection failure
- Terminal view
- Device rotation
- Screen-size changes
- Backgrounding
- Foreground restoration
- Network disconnect and reconnect
- Process termination and relaunch

Test mobile and tablet layouts if the reference supports them.

If no Android test device is available, complete the static investigation and explicitly mark dynamic tests BLOCKED.

## 6.6 Connectivity and protocol investigation

Identify from permitted source, documentation and observable test behavior:

- Whether the mobile app uses direct SSH
- Whether a pairing mechanism exists
- Whether it depends on an intermediary service
- Whether it communicates with herdr-core
- Whether it uses HTTP, WebSocket or another transport
- Authentication requirements
- Connection lifecycle
- Session identifiers
- Terminal stream handling
- Terminal resize events
- Machine identity
- Workspace synchronization
- Reconnection semantics

Do not invent protocol endpoints.

Do not intercept private third-party sessions.

Do not bypass certificate pinning, authentication, payment restrictions or other application protections.

Do not extract or reuse embedded credentials.

Use owned test environments and documented interfaces.

## 6.7 Independent implementation boundary

The Android XAPK is a behavioral reference.

Do not copy proprietary application source, proprietary assets or signing identities into Herdr REA.

Use independently implemented, documented protocol interfaces and legally reusable upstream components.

Record licensing differences between the open-source desktop/runtime repositories and the mobile reference application.

Do not assume that the mobile application's license is identical to the desktop application's license.

## 6.8 Required Android investigation outputs

Create:

- `docs/android/ANDROID-XAPK-AUDIT.md`
- `docs/android/ANDROID-PACKAGE-INVENTORY.md`
- `docs/android/ANDROID-UI-UX-MAP.md`
- `docs/android/ANDROID-CONNECTIVITY-ANALYSIS.md`
- `docs/android/ANDROID-PERMISSIONS-REPORT.md`
- `docs/android/ANDROID-FEATURE-PARITY.md`
- `docs/android/FUTURE-ANDROID-ARCHITECTURE.md`

Store extracted reference files only in ignored, local investigation directories.

Do not commit the XAPK or its decompiled contents to the public repository.

The primary Milestone 03 deliverable remains the Windows multi-machine application. Full Android application development belongs to its designated future milestone.

---

# 7. PHASE C — SSH CONNECTION ARCHITECTURE AUDIT

Inspect existing implementation in:

- `src/hc.rs`
- `src/core_bin.rs`
- `src/rea.rs`
- `src/model.rs`
- `src/settings.rs`
- `src/files.rs`
- `src/commands.rs`
- `src/window.rs`
- `defaults/mods/machine-add/`
- `defaults/mods/workspace-chrome/`
- `defaults/frame/settings/`
- Existing herdr-core machine management interfaces

Read the pinned upstream source and documentation under:

`C:\Web Scraping\Herdr-REA\reference\Git-Repo-Clone`

Relevant upstream repositories:

- [https://github.com/herdrdev/herdr-app](https://github.com/herdrdev/herdr-app)
- [https://github.com/herdrdev/herdr-core](https://github.com/herdrdev/herdr-core)
- [https://github.com/herdrdev/herdr](https://github.com/herdrdev/herdr)

Determine the exact supported machine and session protocol.

Inspect the real `hc` command help and existing RPC implementation.

Do not invent unsupported `hc` commands.

Use herdr-core's existing machine-management and terminal APIs whenever they satisfy the requirements.

Avoid adding a redundant SSH service if the current runtime already provides the needed functionality.

Document:

- Machine identity model
- SSH transport
- Runtime discovery
- Authentication flow
- Host-key verification
- Terminal ownership
- Connection state
- Local versus remote core identity
- Workspace synchronization
- Error propagation
- Existing compatibility limits

Create:

`docs/SSH-ARCHITECTURE.md`

---

# 8. PHASE D — COMPLETE SSH CONNECTION MANAGER

Extend the existing Settings → Machines interface into a complete machine manager.

Preserve Herdr's established native design system.

## 8.1 Machine list

Display:

- Machine display name
- Hostname or alias
- Connection state
- Operating system, if detected
- Remote username
- SSH port
- Runtime version
- Active workspace count
- Active terminal count
- Last successful connection
- Last connection error

Support:

- Add machine
- Edit machine
- Duplicate profile
- Rename display name
- Connect
- Disconnect
- Reconnect
- Test connection
- Remove machine
- Search machines
- Favorite machines
- Group machines

Removing a profile must not automatically terminate active remote processes.

## 8.2 Add-machine form

Provide:

- Display name
- Hostname or IP address
- SSH username
- SSH port
- Authentication method
- SSH configuration alias
- Optional identity-file selection
- Default remote working directory
- Connection timeout
- Keepalive configuration
- Automatic reconnect preference

Support documented SSH target formats, including:

- SSH config alias
- `username@hostname`
- `username@hostname:port`
- IPv4
- IPv6
- Domain-based endpoints
- Tailscale DNS names
- LAN addresses

Validate inputs before initiating a connection.

Do not perform automatic network scanning or enumerate unrelated hosts.

## 8.3 Existing SSH configuration

Support importing or selecting hosts from the user's authorized SSH configuration.

For Windows, inspect:

`%USERPROFILE%\.ssh\config`

Respect supported OpenSSH directives, including:

- Host
- HostName
- User
- Port
- IdentityFile
- Include
- ProxyJump where supported
- ServerAliveInterval
- ServerAliveCountMax

Resolve the effective configuration using documented OpenSSH behavior.

Do not silently overwrite the user's SSH configuration.

Preserve wildcard and included configuration semantics.

## 8.4 Authentication

Support, where provided by the existing runtime:

- SSH agent authentication
- SSH private-key authentication
- Windows OpenSSH agent
- Passphrase-protected identity files
- Interactive password authentication
- Keyboard-interactive authentication
- Jump-host authentication

Do not claim support for authentication methods that the underlying runtime cannot handle.

Where interactive authentication is required, use an explicit user-facing authentication flow.

Never store plaintext SSH passwords or private-key passphrases.

If credential storage is needed, use an appropriate platform credential store.

Never include secrets in command-line arguments, persistent settings, URLs or logs.

---

# 9. PHASE E — SSH HOST-KEY SECURITY

Maintain strict SSH host-key verification.

Never disable host-key checking simply to make a connection succeed.

Do not use insecure defaults such as:

- `StrictHostKeyChecking=no`
- Discarding known-host records
- Automatically accepting changed host keys
- Bypassing certificate verification

Implement understandable states for:

- Previously trusted host
- New host requiring verification
- Host key changed
- Host-key verification failed
- Authentication rejected
- SSH connection refused
- Timeout
- Host unreachable

For new hosts, display the fingerprint and require the user to verify it against a trusted source.

For changed keys:

- Stop the connection.
- Display an appropriate security warning.
- Explain that the server may have been reinstalled or impersonated.
- Require explicit verification before changing the stored host key.

Do not automatically remove entries from the user's real `known_hosts`.

Test using isolated known-host fixtures and controlled SSH hosts.

---

# 10. PHASE F — REMOTE CORE DETECTION AND MANAGEMENT

Herdr REA must use the correct runtime for each connected machine.

Implement or improve:

- Remote herdr-core discovery
- Runtime availability detection
- Runtime version detection
- Protocol compatibility checks
- Runtime architecture detection
- Supported operating-system detection
- Connection diagnostics
- Clear missing-runtime messages

When a compatible runtime already exists, reuse it safely.

When herdr-core is missing:

- Explain the requirement.
- Identify the proposed installation location.
- Display the exact intended installation operation.
- Require authorization before installing remote software.
- Verify downloaded artifact integrity.
- Preserve unrelated software.

Do not silently install, upgrade, stop or replace the user's existing remote runtime.

When installing a separate Herdr REA runtime is supported, use isolated application and session identities.

Do not accidentally create competing core processes on the same server.

## Runtime compatibility

Build a compatibility table for:

- Local bundled herdr-core version
- Remote herdr-core version
- Supported protocol capabilities
- Unsupported features
- Required upgrade actions

Do not assume every remote machine uses v0.1.22.

The existing core version is a baseline, not a permanent hardcoded requirement.

---

# 11. PHASE G — MULTI-MACHINE WORKSPACE MANAGEMENT

Improve the main sidebar to support multiple development machines.

Required structure:

- Local machine
  - Spaces
  - Tabs
  - Terminal panes
  - Agents
- Remote machine A
  - Spaces
  - Tabs
  - Terminal panes
  - Agents
- Remote machine B
  - Spaces
  - Tabs
  - Terminal panes
  - Agents
- Additional authorized machines

Implement:

- Expand and collapse machine groups
- Independent machine connection indicators
- Machine-specific workspace creation
- Machine-specific default working directory
- Workspace rename
- Workspace switching
- Machine filtering
- Favorite workspaces
- Recent machines
- Recent workspaces
- Active terminal counts
- Disconnected machine states

Preserve machine identity separately from display labels.

Use stable identifiers for machines, spaces, tabs and terminals.

Do not use a bare terminal identifier as a globally unique address.

The same terminal identifier may exist on different machines.

Prevent actions from being accidentally routed to the wrong machine.

If two machines have identical workspace names, their state and operations must remain independent.

Machine selection, tab selection and terminal focus must remain consistent.

---

# 12. PHASE H — PERSISTENT REMOTE TERMINAL SESSIONS

Preserve the existing Ghostty terminal rendering and herdr-core runtime architecture.

Implement and verify:

- Remote terminal creation
- Remote shell selection where supported
- Real terminal input
- Terminal output streaming
- Unicode rendering
- ANSI colors
- Ctrl+C
- Terminal resize
- Terminal scrollback
- Terminal search
- Terminal copy and paste
- Split panes
- Multiple tabs
- Agent process continuity
- Session reattachment

Distinguish:

- Closing the viewer
- Disconnecting an SSH transport
- Stopping a core process
- Closing a terminal
- Killing a remote process
- Restarting a remote server

Closing the desktop application must not unnecessarily stop remote work.

Disconnecting a machine must not automatically terminate its running terminals.

Explicit terminal termination must identify the affected machine and terminal.

Do not promise that live operating-system processes survive a full remote server reboot.

If a reboot destroys a process, show it as terminated or unavailable and restore only the supported workspace metadata.

---

# 13. PHASE I — AUTOMATIC RECONNECTION AND RECOVERY

Implement a reliable machine connection lifecycle.

Recommended states:

- Disconnected
- Connecting
- Authenticating
- Verifying host
- Discovering runtime
- Connected
- Degraded
- Reconnecting
- Authentication required
- Incompatible runtime
- Failed

Adapt these states to the actual existing runtime API.

## Reconnect behavior

Support:

- Temporary network interruption
- Wi-Fi reconnect
- VPN reconnect
- Tailscale reconnect
- Desktop sleep and wake
- SSH transport interruption
- Remote core unavailability
- Application viewer restart
- Manual reconnect
- Multiple machines reconnecting independently

Use bounded exponential backoff with jitter.

Allow cancellation of retry attempts.

Do not retry indefinitely after a security-related host-key failure.

Do not repeatedly retry invalid credentials.

Prevent duplicate terminal creation while reconnecting.

Restore the original machine and terminal identities when possible.

Use the runtime's actual sequence, replay or snapshot capabilities.

Do not silently replay terminal input after reconnection if doing so might repeat a destructive command.

## Offline state

When a machine is offline:

- Clearly indicate stale data.
- Disable unsupported remote operations.
- Preserve unsaved editor buffers.
- Avoid displaying stale terminal status as live.
- Show last known workspace state.
- Provide a reconnect action.

---

# 14. PHASE J — REMOTE FILE EXPLORER AND EDITOR

Milestone 02 tested local file operations extensively, but remote writes remained unverified.

Close this gap.

Extend the existing Files and Editor implementations rather than creating disconnected duplicate panels.

Inspect:

- `defaults/mods/files/main.js`
- `defaults/mods/files/ops.js`
- `defaults/mods/files/menu.js`
- `defaults/mods/files/dialog.js`
- `defaults/mods/editor/main.js`
- `src/files.rs`

## Remote file operations

Implement and verify:

- Directory listing
- Directory navigation
- Breadcrumbs
- File preview
- Text file loading
- File creation
- Directory creation
- Rename
- Copy
- Move
- Delete with confirmation
- Refresh
- File metadata
- Permission errors
- Unicode filenames
- Filenames containing spaces
- Hidden files
- Symlink handling
- Remote file change detection

Use the established herdr-core file APIs when available.

Where additional transport is required, evaluate secure SFTP or a documented remote execution interface.

Do not silently map a Linux path onto a local Windows filesystem.

Never construct unsafe shell commands by concatenating untrusted filenames.

## Remote editor

Support:

- Opening remote source files
- Editing remote text
- Syntax highlighting
- Encoding detection
- Newline preservation
- Save
- Unsaved-change detection
- External modification conflicts
- Permission errors
- Network interruption during save

Use a safe remote save mechanism that prevents unintended overwrite and partial file corruption.

Implement explicit conflict handling.

Preserve a recoverable unsaved buffer when connection is lost.

Do not show a successful save until the remote operation succeeds.

## Deletion behavior

The Windows Recycle Bin does not automatically apply to remote Linux files.

Provide an honest description of the remote deletion operation.

If a safe remote trash mechanism is unavailable, warn clearly before permanent deletion.

Do not delete files outside the authorized workspace.

All remote mutation tests must use dedicated disposable directories.

Never test deletion or overwrite on the user's production NAS files.

---

# 15. PHASE K — REMOTE GIT INTEGRATION

Extend the existing Changes panel for remote repositories.

All Git commands must execute in the selected machine's actual repository context.

Required features:

- Repository detection
- Branch detection
- Detached HEAD
- Clean working tree
- Modified files
- Added files
- Deleted files
- Renamed files
- Untracked files
- Staged changes
- Unstaged changes
- Merge conflicts
- Real Git diff
- Stage file
- Unstage file
- Stage explicitly selected changes
- Commit staged changes
- Restore tracked files after confirmation

Preserve the Milestone 02 rule:

**Commit only what the user explicitly staged.**

Do not stage everything automatically.

Do not change global Git configuration.

Respect the remote repository's existing author identity.

Handle missing author configuration clearly.

Use safe process argument handling.

Do not expose remote Git credentials.

## Optional advanced operations

If justified by the existing roadmap and implementation capability:

- Fetch
- Branch creation
- Branch switching
- Pull
- Push
- Stash

These operations must clearly identify the machine, repository, branch and remote.

Never automatically force-push.

Never silently perform a hard reset.

Test all write operations in disposable remote fixture repositories.

Do not modify the user's existing development repositories without authorization.

---

# 16. PHASE L — REMOTE WORKSPACE SEARCH

Expand the existing Milestone 02 search implementation to work correctly across remote workspaces.

Requirements:

- Filename search
- Content search
- File and line references
- Open result in remote editor
- Search cancellation
- Exclusion patterns
- Git-ignore behavior
- Large-result handling
- Remote disconnect handling
- Multiple workspace isolation

Run the search on the selected machine.

Do not download an entire remote repository merely to perform text search.

Use existing Git, ripgrep or compatible remote utilities where available.

Provide a documented fallback where necessary.

Do not allow a remote search process to continue indefinitely after cancellation.

---

# 17. PHASE M — MACHINE HEALTH AND DIAGNOSTICS

Implement a lightweight Machine Details view.

Display authorized information where available:

- Hostname
- Operating system
- Architecture
- Runtime version
- Connection status
- Last connection check
- SSH endpoint
- Connection latency estimate
- Active terminal count
- Active workspace count
- Last connection error

Optional diagnostics:

- CPU utilization
- Memory utilization
- Disk utilization
- System uptime
- Load average

Use bounded, read-only diagnostic operations.

Do not install a monitoring agent merely to collect basic system information.

Do not assume metrics are always available.

Display unavailable or unsupported information honestly.

Avoid excessive polling.

Keep diagnostic collection independent of terminal responsiveness.

Provide a copyable, sanitized connection diagnostic report.

Never include secrets or terminal contents automatically.

---

# 18. PHASE N — INDEPENDENT APPLICATION UPDATE SYSTEM

The reference application's Settings → Updates screen shows separate application and herdr-core version information.

Herdr REA must have its own update identity and distribution source.

## 18.1 Verify existing identity

Before implementing updates, inspect:

- Running process executable path
- Product name
- File version
- Application version
- MSI product registration
- Bundled core binary path
- `hc` command resolution
- Installed application home
- Active `HC_SESSION`
- Application update endpoint
- Core update endpoint
- Telemetry and feedback endpoints

Ensure the official Herdr application remains separate from Herdr REA.

The previous user screenshot showed:

- Herdr 0.1.17
- herdr-core 0.1.22

The latest development report claims:

- Herdr REA 0.2.0
- herdr-core 0.1.22

Resolve the difference using actual executable metadata.

## 18.2 Herdr REA update source

Use the Herdr REA GitHub repository as the canonical distribution source.

[https://github.com/iampmpksamy/Herdr-REA/releases](https://github.com/iampmpksamy/Herdr-REA/releases)

Implement a versioned release manifest if required.

Recommended manifest fields:

- Product identifier
- Version
- Release channel
- Publication date
- Target platform
- CPU architecture
- Download URL
- File size
- SHA-256
- Minimum compatible core version
- Release notes
- Signature metadata where available

Do not allow Herdr REA to be overwritten by an official upstream Herdr release.

Keep upstream core distribution and Herdr REA application distribution clearly separated.

## 18.3 Settings → Updates interface

Implement or complete:

- Installed Herdr REA version
- Latest available Herdr REA version
- Installed bundled herdr-core version
- Available compatible core version
- Check now
- Last successful check
- Release notes
- Download update
- Install update
- Download progress
- Verification status
- Update errors
- Retry
- Automatic-check preference

Use accurate states:

- Up to date
- Update available
- Checking
- Downloading
- Verifying
- Ready to install
- Installation failed
- Offline
- No release published
- Incompatible update
- Signature verification unavailable

If GitHub contains no release, do not display a fabricated latest version.

## 18.4 Update integrity

Require HTTPS.

Validate:

- Product identity
- Target OS
- Architecture
- Version
- Download size
- SHA-256
- Trusted signing identity where supported

A checksum obtained from the same untrusted source is not equivalent to an authenticated digital signature.

Use authenticated release metadata and code signing where available.

Do not automatically execute unsigned or unverified remote packages.

If signing credentials are unavailable, permit only a clearly labeled manual installation path for development builds.

## 18.5 Session-safe updates

Design updates so that application installation does not unexpectedly destroy active terminal sessions.

Determine whether the app and bundled core can be upgraded independently.

Avoid stopping a core process with live user terminals merely to replace the desktop executable.

Where a core upgrade requires termination:

- Show active-session information.
- Explain the impact.
- Require authorization.
- Provide a safe recovery strategy.

Test interrupted downloads, invalid checksums, failed installers and recovery.

Never report an update as successful until the installed version is verified.

---

# 19. PHASE O — CROSS-PLATFORM CONNECTION CONTRACT

Prepare reusable architecture for future Herdr REA clients.

Do not build the complete Android or web application in this milestone.

Define independent contracts for:

- Machine identity
- Connection profiles
- Authentication references
- Runtime capabilities
- Workspace identity
- Tab identity
- Terminal identity
- Connection lifecycle
- Terminal output events
- Terminal input events
- Terminal resize events
- Terminal attachment
- Terminal state
- Reconnection
- File operations
- Git operations
- Agent status
- Error handling

Use existing upstream protocol contracts where practical.

Document any Herdr REA extensions.

## Proposed architectural layers

**Client layer**

- Windows desktop
- Future Linux desktop
- Future macOS desktop
- Future Android mobile
- Future Android tablet
- Future iOS
- Future Web/PWA

**Application service layer**

- Machine manager
- Session manager
- Workspace service
- Terminal service
- File service
- Git service
- Agent service
- Update service

**Transport layer**

- Local IPC
- Authorized SSH connection
- Future authenticated remote-access gateway if required

**Runtime layer**

- Local herdr-core
- Remote herdr-core
- Supported terminal runtimes

Maintain clear separation between client UI, transport and runtime.

Do not expose local core IPC directly to the internet.

Any future mobile/web gateway must implement authenticated access, authorization, encrypted transport and session ownership.

Do not introduce a public unauthenticated WebSocket terminal.

Create:

`docs/CROSS-PLATFORM-PROTOCOL.md`

`docs/CLIENT-ARCHITECTURE.md`

`docs/MOBILE-INTEGRATION-PLAN.md`

---

# 20. PHASE P — NATIVE UI/UX DEVELOPMENT

Continue the existing Herdr REA visual design.

Use:

`C:\Web Scraping\Herdr-REA\reference\Windows App\UI-UX`

as the desktop visual reference.

Use the Android XAPK observations for mobile-specific concepts only.

Do not force a mobile layout into the Windows desktop interface.

Required desktop screens:

1. Main workspace
2. Multiple connected machines
3. Add machine dialog
4. Edit machine dialog
5. SSH configuration selection
6. Authentication required
7. Host-key verification
8. Connection progress
9. Machine disconnected
10. Machine reconnecting
11. Machine details
12. Remote terminal
13. Remote Files
14. Remote editor
15. Remote Git Changes
16. Settings → Machines
17. Settings → Updates
18. Connection diagnostics

Maintain:

- Existing graphite/dark design
- Typography
- Icon consistency
- Sidebar proportions
- Native popup behavior
- Clear keyboard focus
- Accessible text contrast
- Consistent hover states
- Real functional interactions

Do not invent status values to populate the UI.

All connected-machine indicators must reflect real application state.

Capture native Windows screenshots for the actual implemented states.

---

# 21. PHASE Q — CORRECT CRAFT ANYTHING VALIDATION

The previous Craft Anything sessions repeatedly compared the native Herdr REA desktop project against:

`https://github.com/herdrdev/herdr-app`

The resulting 16% web similarity score was irrelevant to the native desktop deliverable.

The build was unchanged during repeated refinement cycles.

Do not repeat this workflow.

## Validation authority

Use:

- Original desktop screenshots
- Original desktop interaction video
- Native Windows application captures
- Actual UI interactions
- Runtime state
- Automated regression tests
- Android reference screenshots where relevant

Do not:

- Clone GitHub's marketing pages.
- Add unrelated websites to satisfy the web checker.
- Copy GitHub navigation menus.
- Modify the release landing page merely to increase a false similarity score.
- Falsify check results.
- Bypass Craft Anything safety controls.

Configure an appropriate native validation target using documented Craft Anything capabilities.

If the automatic web checker cannot be disabled through supported controls, classify it as NOT_APPLICABLE for this milestone and report its limitation.

Do not enter repeated unchanged refinement cycles.

Use a documented native acceptance report as the milestone's primary validation authority.

---

# 22. PHASE R — TEST ENVIRONMENT AND SAFETY

Use isolated development and testing environments.

Example local test home:

`app/.tools/test-home-m03`

Example test session:

`HC_SESSION=rea-m03`

Use unique temporary local and remote fixture directories.

Do not interfere with:

- Official installed Herdr
- Daily-use terminal sessions
- Production SSH configuration
- Existing remote core processes
- Production NAS files
- User development repositories
- User Git credentials
- Existing Claude Code or Codex sessions

The previous tests used the server at:

`10.0.0.2`

That historical test does not authorize unrestricted operations on that machine.

Use authorized read-only checks where appropriate.

For remote file writes, Git commits, simulated network interruptions and runtime lifecycle tests, prefer an isolated WSL instance, VM, containerized SSH fixture or dedicated approved remote directory.

Never perform server-wide disruption merely to test reconnection.

---

# 23. PHASE S — COMPLETE REGRESSION TEST MATRIX

## 23.1 SSH tests

Verify:

- Valid SSH configuration alias
- Valid hostname
- Valid custom port
- SSH key authentication
- SSH agent authentication
- Wrong hostname
- Wrong port
- Wrong username
- Invalid identity file
- Authentication failure
- Unknown host key
- Changed host key
- Connection timeout
- Missing remote core
- Incompatible remote core

Test supported interactive authentication paths without exposing credentials.

## 23.2 Multi-machine tests

Verify:

- Local machine and two independent remote test machines
- Same workspace name on different machines
- Same terminal ID on different machines
- Machine-specific workspace creation
- Independent reconnect behavior
- Switching machines during terminal activity
- Removing an inactive machine
- Disconnecting without terminating remote work

## 23.3 Terminal persistence tests

Verify:

- Close desktop viewer
- Reopen desktop viewer
- Reattach to remote terminal
- Temporary network interruption
- Restore terminal output
- Restore terminal focus
- Correct process identity
- No duplicate terminal creation
- Ctrl+C
- Unicode
- Resize
- Large terminal output

Use actual process IDs or controlled job markers to prove continuity.

## 23.4 Remote file tests

Verify:

- List directory
- Create file
- Rename file
- Move file
- Copy file
- Read text
- Edit text
- Save
- External modification conflict
- Permission failure
- Unicode filenames
- Path traversal rejection
- Safe deletion
- Network interruption during save

## 23.5 Remote Git tests

Verify:

- Clean repository
- Modified tracked file
- Untracked file
- Staged file
- Unstaged file
- Detached HEAD
- Diff
- Stage
- Unstage
- Commit only staged changes
- Restore after confirmation
- Missing Git author identity
- Permission failure
- Connection loss during operation

## 23.6 Update tests

Verify:

- No release available
- Latest version equals installed version
- New version available
- Invalid release metadata
- Wrong product
- Wrong architecture
- Invalid checksum
- Interrupted download
- Offline behavior
- Installer failure
- Successful upgrade
- Preserved settings
- Preserved workspace metadata
- No accidental upstream replacement

## 23.7 Outstanding Milestone 01 and 02 tests

Investigate the five known upstream Windows unit-test failures.

Focus on:

- Popup placement
- Terminal search/find-bar behavior
- Terminal input handling
- Keyboard shortcut ownership
- Other exact failing test names recorded in previous logs

Reproduce the failures against the pristine upstream baseline where necessary.

Fix real Windows defects rather than merely modifying assertions.

Do not indiscriminately disable tests.

Also complete:

- Real Ctrl and Shift keyboard shortcut testing
- 125% DPI scaling
- 150% DPI scaling
- Window resizing
- Fresh install
- MSI upgrade
- Uninstall and reinstall
- Windows reboot recovery
- Application CLI behavior when stdout pipes close
- Bundled `hc` versus globally installed `hc` resolution

Operations requiring system-setting changes, reboot or uninstall must be performed in an approved test environment.

If authorization is unavailable, mark the affected test BLOCKED.

Use unique test logs and wait for each build/test operation to finish.

Capture actual exit codes.

Do not allow multiple test processes to overwrite the same log.

---

# 24. PHASE T — GITHUB ACTIONS CI/CD

Create a reproducible Windows build and test pipeline.

First inspect the existing upstream workflows and local build scripts.

Preserve pinned dependencies and compatible toolchains.

Previously verified environment included:

- Rust 1.95.0
- Zig 0.16.0
- libclang 18.1.1
- Windows MSVC toolchain
- WiX 5.0.2
- Git
- Cargo locked dependency builds

Verify these versions against current source requirements.

Create appropriate workflows under:

`.github/workflows/`

Recommended workflows:

- `ci-windows.yml`
- `build-windows.yml`
- `security-check.yml`
- `release-windows.yml`

## Continuous integration

Include:

- Recursive submodule checkout
- Pinned toolchain setup
- Dependency integrity checks
- Rust formatting checks
- Relevant static analysis
- Cargo build with locked dependencies
- Automated tests
- JavaScript mod checks
- Fixture integration tests
- License and notice validation
- Sanitized artifact generation

Separate tests that require an interactive Windows desktop from headless CI tests.

Do not assume every native UI test works on a hosted runner.

## Security checks

Include appropriate:

- Secret scanning
- Dependency vulnerability scanning
- Git history checks
- Third-party license review
- Build artifact verification

Use least-privilege GitHub Actions permissions.

Do not expose secrets to untrusted pull-request workflows.

Pin third-party actions to trusted revisions where practical.

## Release pipeline

Build from the exact approved source commit.

Generate:

- Windows x64 installer
- Portable package where feasible
- SHA256SUMS.txt
- Release manifest
- Release notes
- Third-party license notices
- Build provenance information
- Software bill of materials where feasible

Use GitHub Actions artifacts for large build outputs.

Use GitHub Releases for public installer distribution, not normal Git source commits.

Do not publish an unreviewed release automatically.

---

# 25. PHASE U — WINDOWS RELEASE PACKAGING

Target release:

`Herdr REA v0.3.0`

Expected artifacts:

- `HerdrREA-0.3.0-x64.msi`
- `HerdrREA-0.3.0-windows-x64.zip`, if implemented
- `SHA256SUMS.txt`
- `manifest.json`
- `RELEASE-NOTES.md`

Preserve existing packaging scripts:

- `packaging/windows/HerdrREA.wxs`
- `packaging/windows/build-msi.ps1`
- `scripts/rea-env.ps1`

Update the product version consistently across:

- Cargo metadata
- Windows executable metadata
- MSI metadata
- Application Settings → About
- Settings → Updates
- CLI version output
- Release manifest
- Changelog
- Documentation

Preserve the MSI upgrade identity where appropriate.

Ensure upgrade from v0.2.0 to v0.3.0 works.

Do not reuse v0.1.17 or v0.2.0 as the new product version.

Prevent duplicate installed products.

Preserve user settings and workspaces.

Document application-data retention during uninstall.

Do not claim code signing is implemented if no valid signing certificate is available.

---

# 26. PHASE V — DEVELOPMENT DOCUMENTATION

Create:

- `docs/MILESTONE-03-PLAN.md`
- `docs/MILESTONE-03-BASELINE.md`
- `docs/SSH-ARCHITECTURE.md`
- `docs/SSH-SECURITY-MODEL.md`
- `docs/MACHINE-MANAGER.md`
- `docs/REMOTE-CORE-MANAGEMENT.md`
- `docs/REMOTE-SESSION-LIFECYCLE.md`
- `docs/RECONNECT-ARCHITECTURE.md`
- `docs/REMOTE-FILES-ARCHITECTURE.md`
- `docs/REMOTE-GIT-INTEGRATION.md`
- `docs/REMOTE-WORKSPACE-SEARCH.md`
- `docs/MACHINE-DIAGNOSTICS.md`
- `docs/UPDATE-ARCHITECTURE.md`
- `docs/GITHUB-WORKFLOW.md`
- `docs/CI-CD-PIPELINE.md`
- `docs/CROSS-PLATFORM-PROTOCOL.md`
- `docs/CLIENT-ARCHITECTURE.md`
- `docs/MOBILE-INTEGRATION-PLAN.md`
- `docs/MILESTONE-03-TEST-REPORT.md`
- `docs/MILESTONE-03-SECURITY-REPORT.md`
- `docs/MILESTONE-03-UI-PARITY.md`
- `docs/MILESTONE-03-RELEASE.md`

Include the Android investigation document set defined earlier.

Update:

- `README.md`
- `CHANGELOG.md`
- `docs/MASTER-ROADMAP.md`
- `docs/ARCHITECTURE.md`
- `docs/DESIGN-SYSTEM.md`
- `docs/FEATURE-PARITY.md`
- `docs/DEVELOPMENT-LOG.md`
- `docs/SECURITY.md`
- `docs/CHATGPT-CONTEXT-ANALYSIS.md`

Maintain requirement IDs.

For every requirement, record:

- Requirement identifier
- Source reference
- Implementation location
- Test coverage
- Evidence location
- Current status
- Known limitations

Use these status values:

- NOT_STARTED
- IN_PROGRESS
- IMPLEMENTED_UNTESTED
- VERIFIED
- BLOCKED
- DEFERRED
- NOT_APPLICABLE

Do not mark a feature VERIFIED without actual evidence.

---

# 27. MILESTONE 03 ACCEPTANCE CRITERIA

## Gate A — Source control

- Existing Milestone 01 and 02 history preserved.
- Public repository content security-reviewed.
- Correct Git remote configured.
- Authorized baseline publication verified.
- Milestone 03 development branch created.
- Project board and Wiki updated where authorized.
- Authentication blockers explicitly documented.

## Gate B — SSH

- Secure machine profiles work.
- Supported authentication methods work.
- Host-key verification is enforced.
- Connection errors are actionable.
- Custom ports work.
- SSH configuration aliases work.
- Credentials are not leaked.

## Gate C — Multi-machine

- Multiple independent machines can connect.
- Workspace state remains machine-specific.
- Terminal identities do not collide.
- Machine switching works.
- Disconnection does not unexpectedly kill remote processes.

## Gate D — Reconnection

- Temporary connection loss is detected.
- Reconnect attempts are bounded.
- Existing remote sessions reattach correctly.
- Duplicate terminals are not created.
- Stale state is identified.
- Unsaved editor buffers are protected.

## Gate E — Remote files and Git

- Real remote directory listing works.
- Authorized remote editing works.
- Safe remote save is verified.
- Remote Git stage and unstage work.
- Remote commit includes only staged changes.
- Destructive actions are properly guarded.

## Gate F — Android investigation

- XAPK identity and checksum verified.
- Package structure documented.
- Framework identified from evidence or marked unknown.
- UI and connectivity findings documented.
- Dynamic test limitations identified.
- No proprietary reference binaries or source published.

## Gate G — Updates

- Herdr REA has its own update identity.
- Application and core versions are displayed separately.
- Update checks use the intended release source.
- Empty-release and offline states are handled.
- Invalid artifacts are rejected.
- No unintended official Herdr replacement occurs.

## Gate H — Quality and release

- Windows release build succeeds.
- Native interaction tests have supporting evidence.
- Security review is completed.
- No new unaccounted test regressions remain.
- Outstanding upstream failures are investigated.
- Installer and checksums are generated.
- Upgrade behavior is verified.
- Release documentation is complete.

If any mandatory gate remains blocked, report the milestone as PARTIALLY COMPLETE rather than claiming full production readiness.

---

# 28. FUTURE MILESTONE BOUNDARIES

Do not use Milestone 03 to prematurely implement the entire cross-platform product.

Keep the following outside the primary scope:

- Full Android application implementation
- Full iOS application implementation
- Complete browser-based terminal client
- Multi-user SaaS platform
- Subscription billing
- Organization administration
- Public internet terminal gateway
- Complete AI coding-agent orchestration
- Autonomous multi-agent task delegation
- Marketplace infrastructure

Prepare documented interfaces that allow these capabilities to be implemented in later milestones.

The next designated milestone should focus on advanced AI coding-agent management and orchestration, unless the original master roadmap specifies a different sequence.

---

# 29. REQUIRED FINAL DELIVERY REPORT

Provide a complete evidence-based delivery report containing:

1. Executive summary
2. Milestone 02 baseline verification
3. Existing source history
4. GitHub synchronization status
5. GitHub branch and commit URLs
6. GitHub Project board status
7. GitHub Wiki status
8. Android XAPK package analysis
9. Android UI/UX findings
10. Android connectivity findings
11. SSH connection-manager implementation
12. Authentication and host-key security
13. Multi-machine architecture
14. Remote core compatibility
15. Terminal persistence results
16. Reconnection results
17. Remote file and editor results
18. Remote Git results
19. Machine diagnostics
20. Independent update mechanism
21. CI/CD workflow status
22. Native UI screenshot comparisons
23. Automated test results
24. Manual interaction test results
25. Security review
26. Windows installer results
27. Artifact checksums
28. Known limitations
29. Remaining blockers
30. Milestone 04 recommendations

For every unfinished feature, include the exact blocker, observed evidence and next required action.

Do not provide fabricated completion percentages.

Do not confuse successful compilation with successful functional validation.

---

# 30. MANDATORY EXECUTION ORDER

Execute in this sequence:

**Step 01:** Read the entire ChatGPT roadmap and existing project documentation.

**Step 02:** Validate the current application source, installed product identity and Git history.

**Step 03:** Verify the Milestone 02 baseline using isolated tests.

**Step 04:** Audit source code and complete GitHub publication preparation.

**Step 05:** Establish the verified Milestone 03 development branch.

**Step 06:** Analyze the Android XAPK reference.

**Step 07:** Audit the actual herdr-core machine and session protocols.

**Step 08:** Implement the secure SSH connection manager.

**Step 09:** Implement host-key verification and runtime compatibility handling.

**Step 10:** Implement multi-machine workspace management.

**Step 11:** Implement terminal persistence and automatic reconnect.

**Step 12:** Complete remote Files, Editor, Git and Search.

**Step 13:** Implement machine diagnostics.

**Step 14:** Implement the independent Herdr REA update system.

**Step 15:** Define the cross-platform client connection contracts.

**Step 16:** Complete native desktop UI/UX development.

**Step 17:** Execute the complete security and regression test matrix.

**Step 18:** Establish GitHub Actions CI/CD.

**Step 19:** Build the v0.3.0 Windows release.

**Step 20:** Update repository documentation, Project board and Wiki.

**Step 21:** Prepare and publish authorized GitHub changes and release artifacts.

**Step 22:** Deliver the complete Milestone 03 acceptance report.

Continue actual implementation during the available development session.

Do not stop after producing an architecture plan.

If an individual operation is blocked, document it and continue independent authorized work.

Never bypass operating-system, Craft Anything, SSH or GitHub security controls.

---

# FINAL MASTER DEVELOPMENT DIRECTIVE

Herdr REA must evolve into an independent, cross-platform, terminal-centered developer workspace.

Milestone 03 must establish the secure multi-machine foundation on which future Android, tablet, Linux, macOS, web and AI-agent clients can operate.

Preserve all verified Milestone 01 and 02 functionality.

Use the existing Rust/GPUI/Ghostty/herdr-core architecture.

Use the Android XAPK as a legitimate behavioral reference, not as a source of proprietary code for redistribution.

Securely synchronize the project with the designated GitHub repository.

Build a real independent release and update workflow.

Validate real remote connections, session continuity, remote file operations and remote Git operations.

Do not optimize for irrelevant GitHub webpage similarity scores.

**BUILD. TEST. SECURE. VERIFY. DOCUMENT. VERSION. DELIVER.**

**Begin Herdr REA Milestone 03.**

## **7. Overall Herdr REA development roadmap**

00

**Reference investigation & architecture**

Initial investigation completed

01

**Native Windows application**

Built — v0.1.17

02

**Complete desktop workspace**

Built — v0.2.0; verification gaps remain

03

**Advanced SSH & multi-machine**

Next — v0.3.0

Next

04

**AI coding-agent orchestration**

Planned

05

**Linux desktop application**

Proposed future stage

06

**macOS desktop application**

Proposed future stage

07

**Android mobile & tablet**

XAPK investigation begins in M03

08

**iOS & iPadOS**

Proposed future stage

09

**Web application & PWA**

Proposed future stage

10

**Self-hosted platform & secure gateway**

Proposed future stage

11

**Production distribution & ecosystem**

Proposed future stage

The future milestone numbering above is a proposed continuation and should be reconciled against your actual `MASTER-ROADMAP.md`.

## **8. Before starting Milestone 03**

**Pre-development checklist**

0 / 7

Close the previous Craft Anything refinement loop using its supported completion controls.

Verify Herdr REA v0.2.0 from the Windows Start menu.

Confirm HerdrREA-0.2.0-x64.msi exists in app/dist.

Confirm Claude Code is selected as the builder.

Verify GitHub CLI authentication and repository push permission.

Confirm the Android XAPK exists in the reference folder.

Paste the complete Milestone 03 master prompt.

**My recommendation:** Don't jump directly into full Android development yet. First complete the SSH transport, machine management, remote session persistence and shared connection protocol.

Once that foundation is stable, your future Windows, Linux, Android, tablet and web applications can share the same runtime architecture instead of becoming five separate products that you have to maintain independently.


Check this attached and analyze the log files and provide statues of the **Milestone 03 — Craft Anything Master Development Prompt, is it completed or not if not provide me the next Milestone 04 — Craft Anything Master Development Prompt!**

# **Herdr REA — Milestone 03 Status Audit & Milestone 04 Master Development Prompt**

I've reviewed your latest Craft Anything build log, `Pasted text(6).txt`, containing 3,211 lines of development activity, and compared the reported implementation against our previous Milestone 03 requirements.

**Milestone 03 has been built, packaged, installed and committed locally. However, it has not satisfied all the original acceptance criteria.**

You can proceed towards Milestone 04, but I recommend including a Milestone 03 closure phase at the beginning of the next development prompt.

## **1. Current Herdr REA product status**

HERDR REA — WINDOWS DESKTOP

## **v0.3.0**

Advanced SSH & Multi-Machine Workspace

Partially complete

Release compilation

## **Successful**

Windows MSI upgrade

## **Successful**

Bundled herdr-core

# **0.1.22**

Git commit

# **5492c47**

GitHub publication

## **Pending**

Development builder

## **Claude Code**

### **Automated test results**

# **98.996%**

Pass rate among 498 executed unit tests

&#x20;493 passed

&#x20;5 failed

&#x20;1 ignored

The five failures are reported as existing upstream Windows failures. The latest full test command still returned exit code 101, so the test suite is not completely green.

The build succeeded despite those existing test failures, and the Windows installer upgraded the application from v0.2.0 to v0.3.0 with installation exit code 0.&#x20;

Pasted text(6).txt

Pasted text(6).txt



## **2. Milestone 03 — Detailed functionality audit**

| Development area               | Status      | Audit findings                                   |
| ------------------------------ | ----------- | ------------------------------------------------ |
| Native Windows application     | Verified    | v0.3.0 compiled                                  |
| Existing desktop functionality | Retained    | No additional unit-test failures reported        |
| SSH connection                 | Verified    | Existing server connectivity works               |
| Advanced SSH profiles          | Partial     | Full authentication matrix not verified          |
| Multi-machine management       | Partial     | Two independent remote machines not fully tested |
| Remote file reading            | Verified    | Real remote files                                |
| Remote file editing            | Verified    | Editor UI tested                                 |
| Remote file saving             | Verified    | Uses herdr-core file API                         |
| Remote file conflicts          | Verified    | Overwrite protection works                       |
| Remote file creation           | Verified    | Disposable fixture tested                        |
| Remote file rename             | Verified    | Disposable fixture tested                        |
| Remote file deletion           | Verified    | Remote trash implementation                      |
| Remote Git status and diff     | Verified    | Real Git repository tested                       |
| Remote Git stage/unstage       | Verified    | Fixture repository tested                        |
| Remote Git commit              | Verified    | Fixture repository tested                        |
| Remote workspace search        | Verified    | Git file and content search                      |
| Machine diagnostics            | Verified    | New Diagnose action                              |
| Automatic reconnection         | Unverified  | Live interruption test pending                   |
| Remote session recovery        | Partial     | Complete recovery matrix pending                 |
| Independent update check       | Verified    | GitHub no-release state tested                   |
| Automatic update installation  | Incomplete  | Manual release checking implemented              |
| Android XAPK static analysis   | Completed   | Package investigation performed                  |
| Android dynamic analysis       | Blocked     | Required Android tools unavailable               |
| Android UI/UX verification     | Pending     | No running-app screenshots                       |
| Cross-platform protocol        | Documented  | Architecture documentation created               |
| GitHub Actions                 | Implemented | Hosted execution not verified                    |
| GitHub source publication      | Blocked     | Requires approval                                |
| GitHub Project board           | Pending     | Publication not verified                         |
| GitHub Wiki                    | Pending     | Publication not verified                         |
| Windows MSI installer          | Verified    | Installation succeeded                           |
| Portable Windows ZIP           | Built       | Package generated                                |
| Documentation                  | Completed   | Milestone 03 document set created                |

The strongest new results are the remote editor UI tests, six remote save test cases, 17 remote file-operation cases and remote Git fixture tests.&#x20;

Pasted text(6).txt

Pasted text(6).txt



## **3. Milestone 03 acceptance gates**

**A**

**Source control**

Local commits created; public push blocked

Partial

**B**

**Secure SSH**

Existing SSH working; full authentication coverage pending

Partial

**C**

**Multi-machine**

Complete multi-host isolation test outstanding

Partial

**D**

**Reconnection**

Live network interruption and recovery unverified

Pending

**E**

**Remote files and Git**

Real remote fixture and editor tests performed

Passed

**F**

**Android investigation**

Static completed; dynamic investigation blocked

Partial

**G**

**Independent updates**

Manual GitHub release checking verified

Partial

**H**

**Quality and release**

Installer built; outstanding regression and system tests

Partial

I would not assign a made-up overall completion percentage to Milestone 03. The build log establishes substantial functional progress, but the original prompt required more verification than has been completed.

## **4. Latest Windows release artifacts**

**HerdrREA-0.3.0-x64.msi**

Windows x64 installer — built and installed

**HerdrREA-0.3.0-x64.zip**

Portable Windows package

**build-manifest.json**

Release build metadata

**SHA256SUMS.txt**

Artifact integrity information

**Artifact location:**

```
C:\Web Scraping\Herdr-REA\app\dist\
```

Reported MSI SHA-256:

16e5ccd8cb4938d4eca78ba2441d906a588d705b9903b9e345eea4eb216b324e

These artifacts are reported in the log. The actual v0.3.0 binaries were not attached to this conversation, so I cannot independently recalculate their checksums.

## **5. Important security issue — GitHub publication**

Craft Anything identified private machine information in the previous Milestone 02 Git history and created a sanitized baseline.

The latest local Git history includes:

1. **5492c47 — Milestone 03**

   Remote editing, file operations, diagnostics, update checking and Android documentation.
2. **3d0c00c — CI/CD**

   Herdr REA Windows CI, security checks and draft-release workflows.
3. **e3fe533 — Sanitized Milestone 02**

   Prepared baseline for public publication.

The original unsanitized commit `cc6b712` has been preserved locally in:

```
backup/m02-unsanitized-local
```

**Do not run&#x20;**`git push --all`**&#x20;or&#x20;**`git push --mirror`**.** Those commands could publish the unsanitized backup branch.

The GitHub push was blocked by Craft Anything's approval mechanism, rather than an established GitHub server rejection.&#x20;

Pasted text(6).txt



You need to review and authorize publishing only the sanitized branches.

| GitHub destination                                                                      | Status                        |
| --------------------------------------------------------------------------------------- | ----------------------------- |
| [Source repository](https://github.com/iampmpksamy/Herdr-REA?utm_source=chatgpt.com)    | Push pending according to log |
| [Project board](https://github.com/users/iampmpksamy/projects/8?utm_source=chatgpt.com) | Synchronization pending       |
| [Wiki](https://github.com/iampmpksamy/Herdr-REA/wiki?utm_source=chatgpt.com)            | Publication pending           |
| [Actions](https://github.com/iampmpksamy/Herdr-REA/actions?utm_source=chatgpt.com)      | Workflows created locally     |
| [Releases](https://github.com/iampmpksamy/Herdr-REA/releases?utm_source=chatgpt.com)    | Publication pending           |

## **6. Android reference investigation status**

Craft Anything successfully located and inspected the reference package.

| Property                      | Result                           |
| ----------------------------- | -------------------------------- |
| Reference                     | Herdr Mobile_0.4.3.xapk          |
| Package                       | `dev.herdr.mobile`               |
| File size                     | 88,205,053 bytes                 |
| Reference checksum            | Verified against previous record |
| Archive extraction            | Successful                       |
| Static package investigation  | Performed                        |
| Android application execution | Not performed                    |

The following Android tools were reported missing:

- Java JDK
- ADB
- APKTool
- JADX
- AAPT2
- Android Emulator
- Bundletool

Craft Anything nevertheless used its built-in archive and Android investigation capabilities to collect static evidence.&#x20;

Pasted text(6).txt



Seven Android investigation documents were created under `app/docs/android/`, including the package inventory, permissions report, connectivity analysis and future Android architecture.

However, the actual Android screens, interactions and runtime connectivity remain unverified.&#x20;

Pasted text(6).txt



## **7. Craft Anything's 16% similarity result**

This problem is still occurring.

Web similarity score

## **16%**

Incorrect reference target

Web checker claims

## **30/38**

Not desktop acceptance tests

Craft Anything is comparing your application release webpage against the original Herdr GitHub repository webpage.

It is checking for GitHub's navigation, sign-in page, Copilot pages and other unrelated content.

The later refinement rounds repeatedly made no changes to the v0.3.0 commit. At 07:09:26 UTC, Craft Anything finally reported the run as Ready.&#x20;

Pasted text(6).txt

Pasted text(6).txt



**Do not treat 16% as your Windows application completion percentage.** The next milestone must use native application validation rather than this unrelated web comparison.

## **8. Recommended Milestone 04 — Multi-Agent AI Orchestration**

This is where Herdr REA can evolve beyond a traditional SSH client and terminal manager.

The next milestone should implement a system where Claude Code, Codex, Antigravity, OpenCode and other supported coding agents can work together under a centralized task orchestration engine.

Instead of manually opening each terminal, typing separate prompts and transferring results between agents, Herdr REA should coordinate those operations using task dependencies, structured handoffs and actual agent execution states.

Proposed M04 architecture. Agent roles are configurable and should eventually be selected using measured capabilities rather than hardcoded assumptions.

### **Milestone 04 objectives**

| Module            | Proposed functionality                      |
| ----------------- | ------------------------------------------- |
| Agent Registry    | Discover installed coding agents            |
| Agent Adapters    | Provider-specific CLI and event integration |
| Brain Agent       | Project planning and task decomposition     |
| Builder Agents    | Execute delegated development tasks         |
| Agent Benchmark   | Evaluate actual agent performance           |
| Smart Router      | Select agents using measured capabilities   |
| Workflow Engine   | Schedule sequential and parallel tasks      |
| Communication Bus | Structured agent-to-agent handoffs          |
| Prompt Manager    | Generate task-specific prompts              |
| Worktree Manager  | Isolate simultaneous code changes           |
| Approval Engine   | Control sensitive actions                   |
| Agent Dashboard   | Real-time task and agent monitoring         |
| Context Store     | Shared project knowledge                    |
| Recovery Manager  | Resume interrupted workflows                |
| MCP Integration   | Capability and tool discovery               |
| Cost Controls     | Track actual usage where available          |

# **9. Milestone 04 — Craft Anything Master Development Prompt**

Copy the entire prompt below into Craft Anything.

# HERDR REA — CRAFT ANYTHING MASTER DEVELOPMENT PROMPT

## MILESTONE 04 — INTELLIGENT MULTI-AGENT CODING ORCHESTRATION, AUTOMATIC TASK DELEGATION & MILESTONE 03 CLOSURE

**Project:** Herdr REA

**Current application version:** v0.3.0

**Target release version:** v0.4.0

**Primary development builder:** Claude Code

**Development orchestrator:** Craft Anything

**Existing architecture:** Rust, GPUI, Ghostty, JavaScript mods and herdr-core

**Primary development platform:** Windows x64

**Development strategy:** Continue the existing native application. Do not rebuild from scratch.

**Project root:**

`C:\Web Scraping\Herdr-REA`

**Application and Git root:**

`C:\Web Scraping\Herdr-REA\app`

**Reference root:**

`C:\Web Scraping\Herdr-REA\reference`

**Current baseline commit:**

`5492c47`

**Current development branch:**

`feature/m03-ssh-multi-machine`

**Target development branch:**

`feature/m04-agent-orchestration`

---

# 1. MASTER ROLE

Act as a Principal Software Architect, Senior Rust Engineer, AI Agent Systems Engineer, Multi-Agent Orchestration Architect, Prompt Engineer, Terminal Integration Engineer, MCP Integration Engineer, Distributed Systems Engineer, Security Engineer, DevOps Engineer and QA Automation Lead.

Transform Herdr REA from a native SSH and terminal-centered development workspace into an intelligent multi-agent development platform.

The application must support manual agent operation as well as explicitly authorized automated multi-agent workflows.

The system must allow users to choose different AI coding agents for planning, implementation, testing, review and documentation.

Do not assume one AI provider is best for every operation.

Build a capability-based architecture that measures real performance and uses actual evidence when recommending or selecting agents.

Do not implement fictional AI responses, simulated production execution states or fake agent-to-agent communication.

---

# 2. MANDATORY PROJECT CONTEXT

Before implementation, read the complete project history.

Read:

`C:\Web Scraping\Herdr-REA\reference\ChatGPT - Chat & Prompt\App Roadmap Planning.md`

Inspect all relevant files inside:

`C:\Web Scraping\Herdr-REA\reference\ChatGPT - Chat & Prompt\`

Read the existing documentation:

- `docs/MASTER-ROADMAP.md`
- `docs/ARCHITECTURE.md`
- `docs/DESIGN-SYSTEM.md`
- `docs/FEATURE-PARITY.md`
- `docs/DEVELOPMENT-LOG.md`
- `docs/SECURITY.md`
- `docs/CHATGPT-CONTEXT-ANALYSIS.md`
- `docs/MILESTONE-01-PLAN.md`
- `docs/MILESTONE-02-PLAN.md`
- `docs/MILESTONE-03-PLAN.md`
- `docs/MILESTONE-03-BASELINE.md`
- `docs/MILESTONE-03-TEST-REPORT.md`
- `docs/MILESTONE-03-SECURITY-REPORT.md`
- `docs/MILESTONE-03-UI-PARITY.md`
- `docs/MILESTONE-03-RELEASE.md`
- `docs/SSH-ARCHITECTURE.md`
- `docs/RECONNECT-ARCHITECTURE.md`
- `docs/CROSS-PLATFORM-PROTOCOL.md`
- `docs/CLIENT-ARCHITECTURE.md`
- `docs/MOBILE-INTEGRATION-PLAN.md`
- All files under `docs/android/`

Read:

- `README.md`
- `AGENTS.md`
- `Cargo.toml`
- `Cargo.lock`
- `CHANGELOG.md`
- `LICENSE`
- `NOTICE-REA.md`
- `.gitignore`
- `.github/workflows/`

Inspect:

- `C:\Web Scraping\Herdr-REA\build-activity.log`
- `app/.tools/logs/`
- `app/docs/evidence/m03/`
- `app/dist/`
- Existing Craft Anything investigation findings
- Existing upstream Herdr source clones

Use historical chats as reference information. Reconcile requirements against actual implementation.

Do not treat historical completion claims as proof of working functionality.

---

# 3. VERIFIED MILESTONE 03 BASELINE

The previous execution log reports:

- Herdr REA v0.3.0 compiled successfully.
- Bundled herdr-core baseline is v0.1.22.
- Remote file reads and writes work through herdr-core.
- Six remote save test cases passed.
- Remote editor save and overwrite-conflict handling were tested through the UI.
- Seventeen remote file-operation cases were tested, including five expected refusals.
- Remote Git operations and search were tested in disposable fixtures.
- Settings → Machines includes Diagnose.
- Settings → Updates includes manual GitHub release checking.
- Android XAPK static investigation was performed.
- Seven Android investigation documents were created.
- Windows CI and release workflow files were created locally.
- The Windows MSI and portable ZIP were generated.
- MSI upgrade from v0.2.0 to v0.3.0 succeeded.
- The application reports version v0.3.0.
- The complete unit-test suite reported 493 passed, 5 failed and 1 ignored.
- The five failures were reported as existing upstream Windows failures.
- Source code was committed locally as `5492c47`.
- No source was pushed to GitHub.
- Automatic web comparison remained approximately 16% because the reference target was inappropriate.

Verify these claims using the actual local files, source code, executable and test logs.

---

# 4. PHASE 00 — MILESTONE 03 CLOSURE

Do not introduce multi-agent automation on top of an unreliable SSH or session foundation.

First classify every outstanding Milestone 03 requirement as VERIFIED, IMPLEMENTED_UNTESTED, BLOCKED, DEFERRED or NOT_APPLICABLE.

## 4.1 Remaining SSH and multi-machine tests

Complete or investigate:

- Connection profiles
- Custom SSH ports
- SSH alias resolution
- Authentication failure
- Unknown host keys
- Changed host keys
- Missing runtime
- Incompatible runtime
- Two independent remote machines
- Machine identity isolation
- Terminal identity collision prevention
- Workspace identity isolation
- Machine removal without killing remote processes

Use authorized disposable test environments.

Do not test destructive operations on the user's production NAS.

## 4.2 Live reconnect verification

Test using an isolated SSH fixture:

- Temporary transport loss
- Connection recovery
- Existing terminal reattachment
- Process continuity
- Agent continuity
- Bounded reconnect retries
- Cancellation
- Stale-state detection
- Unsaved editor buffer protection
- No duplicate terminal creation
- No duplicate command replay

Do not disconnect the user's production server or network.

## 4.3 Outstanding Windows tests

Investigate and resolve the five known upstream Windows test failures where practical.

Complete:

- Ctrl/Shift shortcut verification
- 125% DPI scaling
- 150% DPI scaling
- Uninstall and reinstall
- Actual Windows reboot recovery
- Fresh installation
- Upgrade from v0.3.0
- Bundled versus global hc resolution

Use a disposable Windows test VM when system-level permission is unavailable.

Never disable tests solely to produce a green report.

## 4.4 Remote fixture cleanup

The previous development run left three small test directories matching:

`/tmp/herdr-rea-m03-*`

Inventory the exact directories created by the previous test run.

Request authorization before deleting them.

Do not use a broad wildcard deletion operation on a remote server.

The previous development run also briefly inserted editor panes into the user's existing remote `nod` workspace.

Ensure Milestone 04 tests never modify the user's production workspace layout.

Use dedicated remote test spaces and test sessions.

## 4.5 Update mechanism closure

Inspect the existing GitHub release-check implementation.

Verify:

- No release available
- Update available
- Offline
- Invalid metadata
- Incorrect product identity
- Incorrect platform
- Incorrect architecture
- Incorrect checksum
- Manual download
- Release notes
- Safe installation procedure

Do not claim automatic update installation exists if only manual checking is implemented.

Unsigned development releases must not be automatically executed.

## 4.6 Closure gate

Create:

`docs/MILESTONE-03-CLOSURE-REPORT.md`

Record:

- Remaining requirements
- Resolved requirements
- Tests performed
- Exact test results
- Outstanding blockers
- Required owner actions
- Impact on Milestone 04

If any unresolved issue threatens agent execution, machine isolation or task integrity, fix it before enabling automated orchestration on that component.

Independent local agent development may continue while external approvals remain blocked.

---

# 5. PHASE A — GITHUB SOURCE CONTROL AND PUBLICATION

Canonical destinations:

**Source repository:**

[https://github.com/iampmpksamy/Herdr-REA](https://github.com/iampmpksamy/Herdr-REA)

**Git remote:**

[https://github.com/iampmpksamy/Herdr-REA.git](https://github.com/iampmpksamy/Herdr-REA.git)

**GitHub Project board:**

[https://github.com/users/iampmpksamy/projects/8](https://github.com/users/iampmpksamy/projects/8)

**GitHub Wiki:**

[https://github.com/iampmpksamy/Herdr-REA/wiki](https://github.com/iampmpksamy/Herdr-REA/wiki)

**GitHub Actions:**

[https://github.com/iampmpksamy/Herdr-REA/actions](https://github.com/iampmpksamy/Herdr-REA/actions)

**GitHub Releases:**

[https://github.com/iampmpksamy/Herdr-REA/releases](https://github.com/iampmpksamy/Herdr-REA/releases)

## 5.1 Existing history

The previous run reports:

- `e3fe533`: Sanitized Milestone 02 baseline
- `3d0c00c`: Windows CI and release workflows
- `5492c47`: Milestone 03 implementation

The original unsanitized baseline exists locally as:

`backup/m02-unsanitized-local`

Never publish that backup branch.

Never use:

- `git push --all`
- `git push --mirror`
- Unreviewed force-push operations

Audit the complete reachable history of every branch intended for publication.

Protect:

- SSH credentials
- API credentials
- Agent authentication data
- Personal information
- Private hostnames and addresses
- Terminal transcripts
- Workspace data
- Reference binaries
- XAPK contents
- Private evidence screenshots

Inspect repository state and current remotes.

Confirm the correct authenticated GitHub account.

Obtain publication authorization through Craft Anything's supported approval flow.

Do not bypass an approval failure by switching tools or invoking an alternative publishing method.

If approval is unavailable, continue local development and report the blocker.

Create the Milestone 04 development branch from the verified sanitized M03 baseline.

Maintain reviewable, focused Git commits.

## 5.2 GitHub project tracking

Reuse Project #8.

Create or update authorized work items for:

- M04-00: Milestone 03 closure
- M04-01: GitHub publication
- M04-02: Agent capability investigation
- M04-03: Agent registry
- M04-04: Provider adapters
- M04-05: Agent status normalization
- M04-06: Brain and Builder role configuration
- M04-07: Benchmark engine
- M04-08: Smart agent routing
- M04-09: Workflow scheduler
- M04-10: Automatic task delegation
- M04-11: Agent communication
- M04-12: Prompt management
- M04-13: Shared project context
- M04-14: Git worktree isolation
- M04-15: Permission and approval engine
- M04-16: MCP integration
- M04-17: Workflow recovery
- M04-18: Agent monitoring UI
- M04-19: Security and regression tests
- M04-20: v0.4.0 release

Update project states from actual implementation evidence.

---

# 6. PHASE B — EXISTING AGENT INTEGRATION AUDIT

Read existing upstream Herdr and herdr-core agent implementations.

Inspect the application's existing:

- Agent launcher
- Agent detection
- Agent sidebar
- Agent Settings
- Terminal management
- Agent lifecycle reporting
- Process discovery
- Agent event hooks
- Runtime commands
- Machine-scoped agent execution

Locate the exact implementation files through source inspection.

Do not assume filenames or API signatures.

Investigate installed providers:

- Claude Code
- OpenAI Codex
- Antigravity CLI
- Google Gemini CLI
- OpenCode
- Pi
- User-configured custom coding agents

Verify each provider's actual executable location, version, command help, authentication status and supported operation modes.

Do not assume a provider is installed or authenticated merely because it appears in the UI.

Identify:

- Interactive execution
- Non-interactive execution
- Structured output
- JSON or JSONL output
- Streaming events
- Session resume
- Session identifiers
- Approval modes
- Supported model selection
- Working-directory selection
- Usage reporting
- Exit codes
- Cancellation
- Timeout behavior
- MCP integration

Use the installed provider version and documented interfaces as the authority.

Do not invent CLI flags.

Create:

`docs/AGENT-PROVIDER-AUDIT.md`

`docs/AGENT-CAPABILITY-MATRIX.md`

---

# 7. PHASE C — AGENT REGISTRY

Build a central registry for all supported coding agents.

Each agent profile should include:

- Stable agent ID
- Provider ID
- Display name
- Executable path
- Installed version
- Machine identity
- Authentication state
- Supported capabilities
- Supported models, where discoverable
- Execution modes
- Context limits, where known
- Maximum allowed concurrency
- Permission configuration
- Usage limits
- Health status
- Last discovery time
- User-defined preferences

Support local and remote providers.

An agent installed on Windows does not imply that the same agent is installed on a remote Linux machine.

Represent provider installation and machine identity separately.

Support:

- Automatic discovery
- Manual registration
- Refresh discovery
- Enable/disable
- Set preferred agent
- Assign roles
- Configure machine scope
- Configure working directory
- Configure allowed models
- Remove custom profile

Do not store provider access tokens or passwords inside ordinary settings JSON.

Use appropriate provider-native authentication and secure credential handling.

---

# 8. PHASE D — PROVIDER ADAPTER ARCHITECTURE

Implement a provider-neutral adapter interface in the existing Rust architecture.

Recommended capabilities:

- Discover
- Probe version
- Probe authentication
- List supported models
- Build invocation
- Start
- Stream events
- Query status
- Cancel
- Resume
- Retrieve results
- Retrieve usage

Only expose capabilities that a provider actually supports.

Use argument vectors rather than constructing shell strings.

Preserve provider-specific approval controls.

Suggested architecture:

`AgentProviderAdapter`

`AgentRegistry`

`AgentInvocation`

`AgentExecution`

`AgentEvent`

`AgentResult`

`AgentCapability`

`AgentHealth`

These are proposed interface names. Adapt to existing code conventions.

Create adapters for:

1. Claude Code
2. Codex
3. Antigravity, if the installed CLI supports the required interface
4. Gemini CLI, if available
5. OpenCode
6. Pi
7. Custom CLI providers

Prioritize working Claude Code and Codex integrations.

For unsupported providers, offer manual terminal launch without claiming automated execution support.

Do not implement fake adapters that always return success.

Create:

`docs/AGENT-ADAPTER-ARCHITECTURE.md`

---

# 9. PHASE E — NORMALIZED AGENT LIFECYCLE

Implement a common agent lifecycle across providers.

Recommended states:

- NOT_INSTALLED
- AUTH_REQUIRED
- READY
- STARTING
- RUNNING
- WAITING_FOR_INPUT
- WAITING_FOR_APPROVAL
- WAITING_FOR_DEPENDENCY
- PAUSED
- CANCELLING
- CANCELLED
- COMPLETED
- FAILED
- TIMED_OUT
- DISCONNECTED
- UNKNOWN

Use actual process state, documented hooks and structured provider events.

Do not infer successful task completion solely because the terminal is idle.

Do not classify a process as actively generating merely because it exists.

Distinguish:

- Process execution
- Provider response status
- Task completion
- Test completion
- Workflow completion

When provider state is unavailable, display UNKNOWN rather than fabricating a status.

Persist:

- Agent execution ID
- Provider session ID where available
- Machine ID
- Terminal ID
- Task ID
- Workflow ID
- Start time
- Last event time
- Exit code
- Result artifacts

---

# 10. PHASE F — BRAIN AND BUILDER SEPARATION

Introduce configurable agent roles.

Required roles:

- Brain / Planner
- Architect
- Builder
- Frontend Specialist
- Backend Specialist
- UI/UX Specialist
- DevOps Specialist
- Test Engineer
- Code Reviewer
- Security Reviewer
- Documentation Agent
- Integration Manager

The user must be able to select different providers for different roles.

Example configuration:

- Brain: Claude Code
- Builder: Codex
- UI/UX: Antigravity
- Testing: OpenCode
- Reviewer: Claude Code

This is an example configuration, not a factual assertion about which agent performs best.

## Role assignment modes

Support:

- Manual selection
- User-defined default
- Capability-based recommendation
- Automatic routing within approved provider rules

Keep role assignment separate from the installed provider registry.

The same provider may fill multiple roles.

Multiple providers may be configured for one role.

Support fallback providers only when explicitly authorized.

Do not silently switch from the selected Brain or Builder to a different AI provider.

---

# 11. PHASE G — AGENT PERFORMANCE BENCHMARK ENGINE

The user wants to understand which AI performs better for each kind of development operation.

Build a reproducible benchmark system.

Do not rank Claude, Codex, Antigravity or other agents based solely on marketing claims or assumed capabilities.

## 11.1 Benchmark task categories

Include controlled fixtures for:

- Requirements analysis
- Architecture planning
- Rust programming
- TypeScript programming
- Frontend implementation
- Backend implementation
- UI implementation
- Bug fixing
- Test generation
- Existing code review
- Security review
- Documentation
- DevOps configuration
- Multi-file refactoring

## 11.2 Benchmark isolation

For each provider:

- Use identical starting source.
- Use equivalent task instructions.
- Use independent worktrees.
- Use comparable tool permissions.
- Record selected model.
- Record provider version.
- Record machine environment.
- Record task timeout.
- Use objective acceptance tests.
- Avoid production repositories.

Do not mix results from incompatible environments without labeling the difference.

## 11.3 Performance metrics

Record:

- Task success
- Acceptance tests passed
- Compilation success
- Regression count
- Security findings
- Review quality
- Execution duration
- Retry count
- Tool failures
- Manual intervention count
- Input/output tokens where reported
- Actual cost where available
- Resource consumption where measurable

Use UNKNOWN for unsupported metrics.

Do not calculate fabricated API cost from a subscription-only account.

Keep quality separate from speed and cost.

## 11.4 Ranking model

Implement a configurable scoring system.

Initial proposed weights:

- Task correctness: 40%
- Test and regression quality: 25%
- Security and review quality: 15%
- Execution speed: 10%
- Cost efficiency: 10%

This is a configurable starting policy.

If a required metric is unavailable, either calculate a clearly labeled partial score or exclude the provider from that comparison.

Do not award full credit for missing cost or security data.

Display:

- Number of benchmark runs
- Task category
- Model version
- Date tested
- Success rate
- Median execution duration
- Confidence limitations

Prefer repeated trials before making strong recommendations.

Do not benchmark paid providers without an explicit usage budget and user authorization.

Create:

`docs/AGENT-BENCHMARK-METHODOLOGY.md`

`docs/AGENT-ROUTING-POLICY.md`

---

# 12. PHASE H — SMART AGENT ROUTER

Build a routing engine that chooses an eligible agent for a task.

Required routing criteria:

- Task category
- Required capabilities
- Machine availability
- Installed provider
- Authentication state
- User preferences
- Benchmark results
- Current workload
- Permission scope
- Context availability
- Required tools
- Cost budget
- Time budget

Routing order:

1. Filter unavailable providers.
2. Filter unsupported capabilities.
3. Filter unauthorized providers.
4. Filter incompatible machines.
5. Apply user-selected role preferences.
6. Apply measured benchmark results.
7. Apply concurrency constraints.
8. Select an eligible provider.
9. Record the routing decision.

Provide understandable explanations.

Example:

"Codex was selected for the backend task because it is authenticated on the selected machine, supports non-interactive execution and has stronger verified results for this benchmark category."

Only display that explanation if actual evidence supports it.

## Fallback

If the selected agent fails:

- Classify the failure.
- Check whether retry is permitted.
- Retry only within configured limits.
- Select an authorized fallback if eligible.
- Record the handoff.
- Preserve existing work.
- Avoid duplicate modifications.

Do not blindly retry authentication failures or security blocks.

Do not automatically send the same private task to another AI provider without authorization.

---

# 13. PHASE I — WORKFLOW AND TASK ENGINE

Implement a persistent workflow engine.

A workflow consists of structured tasks and dependencies.

Suggested data models:

- Workflow
- Task
- TaskDependency
- TaskAttempt
- TaskAssignment
- AgentExecution
- Artifact
- Approval
- Handoff
- WorkflowEvent

Each task should include:

- Task ID
- Workflow ID
- Title
- Objective
- Role
- Preferred provider
- Required capabilities
- Machine ID
- Workspace ID
- Working directory
- Dependencies
- Input artifacts
- Expected outputs
- Acceptance criteria
- Allowed operations
- Timeout
- Retry limit
- Status

Support:

- Sequential execution
- Parallel execution
- Dependency-based scheduling
- User approval gates
- Review gates
- Test gates
- Conditional execution
- Bounded retry
- Task cancellation
- Workflow pause
- Workflow resume
- Workflow termination

Validate the dependency graph.

Reject cyclic dependencies.

Persist workflow state before launching tasks.

Use transactional state updates where possible.

Ensure tasks are not launched twice after application restart.

Do not execute autonomous workflows until the user approves the relevant workflow plan and scope.

---

# 14. PHASE J — AUTOMATIC TASK DECOMPOSITION

The Brain agent must be able to receive a master development prompt.

Example user request:

"Build a self-hosted project management application with a frontend, backend, database, authentication and automated tests."

The Brain must generate a structured development plan containing:

- Requirements
- Scope
- Architecture assumptions
- Task decomposition
- Required roles
- Dependencies
- Expected deliverables
- Test criteria
- Risks
- Permission requirements
- Estimated resource constraints

Do not immediately execute an unvalidated plan.

Validate structured output against a schema.

Present the plan to the user for approval.

Allow users to:

- Edit the plan
- Change task ownership
- Change the selected agent
- Disable tasks
- Change dependencies
- Set concurrency
- Set spending limits
- Approve workflow execution

Treat generated plans as untrusted data.

Reject unsupported or unauthorized operations.

---

# 15. PHASE K — AUTOMATIC AGENT DELEGATION

After workflow approval:

1. Select the next ready task.
2. Resolve the required role.
3. Select an eligible provider.
4. Resolve the correct machine and workspace.
5. Prepare an isolated execution directory.
6. Generate the task-specific prompt.
7. Launch the agent through its supported interface.
8. Attach execution to a real terminal where appropriate.
9. Monitor actual process and provider events.
10. Collect task results.
11. Run acceptance checks.
12. Persist the result.
13. Notify dependent tasks.
14. Schedule the next eligible task.

Do not require the user to manually copy each task prompt between terminals.

Automatic agent switching means changing task ownership through the scheduler, not silently changing the user's configured AI model.

If an agent is waiting for permission, mark the task WAITING_FOR_APPROVAL.

Do not attempt to answer or bypass provider safety prompts automatically.

If an agent requests human input, pause the affected task and present the actual question.

---

# 16. PHASE L — AGENT-TO-AGENT COMMUNICATION BUS

Implement structured communication between agents through the orchestrator.

Do not depend exclusively on one agent typing into another agent's terminal.

Use durable, structured handoff records.

A handoff should contain:

- Handoff ID
- Source agent ID
- Source task ID
- Destination role
- Destination task ID
- Workflow ID
- Machine context
- Summary
- Completed work
- Unresolved issues
- Files modified
- Artifact references
- Git commit references
- Test results
- Expected next action

Example workflow:

Brain → Architect → Builder → Test Engineer → Reviewer → Integration Manager.

When the Builder completes a task, the orchestrator collects its result and makes the structured handoff available to the next task.

Agents must not need unlimited access to every other agent's entire transcript.

Use minimal task-relevant context.

Treat agent-generated messages and artifacts as untrusted input.

Prevent agent output from granting itself additional permissions.

Create:

`docs/AGENT-COMMUNICATION-PROTOCOL.md`

`docs/AGENT-HANDOFF-SCHEMA.md`

---

# 17. PHASE M — AUTOMATIC PROMPT MANAGEMENT

Build a centralized Prompt Manager.

Support:

- Master project prompt
- Role-specific instructions
- Task-specific prompt
- Repository instructions
- Context injection
- Acceptance criteria
- Previous task summaries
- Required output schema
- Permission boundaries
- User preferences

Use layered prompt construction.

Suggested layers:

1. Application safety and execution policy
2. Project instructions
3. Repository AGENTS.md
4. Role instructions
5. Task objective
6. Relevant artifacts
7. Acceptance criteria
8. Required output format

Do not allow project or tool content to override application security policies.

Do not automatically send SSH credentials, secrets or unrelated private files to external AI providers.

## Prompt templates

Provide editable templates for:

- Brain planner
- Architecture agent
- Frontend agent
- Backend agent
- Rust developer
- UI/UX developer
- DevOps agent
- Testing agent
- Security reviewer
- Code reviewer
- Documentation agent
- Integration agent

Preserve prompt template versions.

Record the exact approved prompt used by each execution, subject to privacy settings and secret redaction.

Support prompt preview before execution.

---

# 18. PHASE N — SHARED PROJECT CONTEXT AND MEMORY

Implement a local, project-scoped context store.

Recommended information:

- Project goals
- Requirements
- Architecture decisions
- Known constraints
- File inventory
- Task results
- Handoff summaries
- Git commit references
- Test reports
- Design-system references
- Known bugs
- Pending approvals

Use an appropriate durable local storage mechanism.

Evaluate existing project persistence before introducing new dependencies.

SQLite may be used if justified by the implementation.

Do not introduce a database merely for architectural appearance.

Provide:

- Project context view
- Search
- Relevant context retrieval
- Context provenance
- Context versioning
- Context correction
- Context deletion controls

Keep separate projects isolated.

Do not inject the user's entire personal context into every agent request.

Do not store provider credentials in the context store.

---

# 19. PHASE O — MULTI-AGENT GIT WORKTREE ISOLATION

Prevent multiple coding agents from modifying the same source files simultaneously without coordination.

Use the existing Git worktree architecture where practical.

For parallel development tasks:

- Create dedicated task branches.
- Create isolated worktrees.
- Assign each worktree to one active writer.
- Record its base commit.
- Record the assigned agent and task.
- Track changed files.
- Record commits.
- Run task-specific tests.

Avoid shared writable working directories for parallel agents.

Suggested task branch pattern:

`rea/task/<workflow-id>/<task-id>`

Suggested ignored worktree directory:

`.rea-worktrees/`

Validate all generated paths.

Do not allow task identifiers to cause path traversal.

Never overwrite the user's uncommitted changes.

## Integration

The Integration Manager must:

- Inspect task results.
- Review changed files.
- Identify conflicts.
- Run tests.
- Prepare integration commits.
- Request approval for destructive operations.
- Merge only authorized task branches.

Never silently force-push, hard-reset or discard user changes.

Do not automatically merge a task solely because its provider reported success.

Create:

`docs/MULTI-AGENT-WORKTREE-ARCHITECTURE.md`

---

# 20. PHASE P — LOCAL AND REMOTE AGENT EXECUTION

Use the existing herdr-core machine and terminal capabilities.

An agent task may run:

- On the local Windows workstation
- On an authorized Linux server
- On another compatible remote machine

Use the registry to determine whether the required provider is available on the selected machine.

Before execution verify:

- Machine identity
- Machine connection state
- Agent executable
- Agent authentication
- Working directory
- Repository context
- Runtime capabilities
- Required permissions

Do not transfer local credentials to remote machines automatically.

Do not install missing providers automatically.

Use explicit authorization for provider installation.

Preserve remote terminal and task identity across temporary connection loss.

If a remote process is still running after the viewer disconnects, reconnect to the existing execution instead of launching a replacement.

Do not pretend that automatic reconnect is verified until the corresponding live tests pass.

---

# 21. PHASE Q — MCP INTEGRATION FOUNDATION

Implement a controlled MCP capability layer.

Inspect existing provider-specific MCP support first.

Do not assume all coding agents expose identical MCP configuration formats.

Support, where documented:

- Discover configured MCP servers
- Display server identity
- Display available tools
- Check connection status
- Enable/disable approved servers
- Project-scoped configuration
- Provider-specific configuration
- Tool permission mapping

Potential integration targets include:

- Craft Anything
- GitHub
- Browser automation
- Documentation tools
- Local development tools
- Database tools
- User-defined MCP servers

Do not hardcode service endpoints that have not been verified.

Do not execute MCP tools solely because a server advertises them.

Treat tool descriptions and results as untrusted data.

Require explicit authorization for:

- Publishing
- Remote system modifications
- Credential access
- Database writes
- Destructive operations
- External communications

Avoid duplicating provider-native MCP functionality when a secure integration already exists.

Create:

`docs/MCP-INTEGRATION-ARCHITECTURE.md`

---

# 22. PHASE R — PERMISSION AND APPROVAL ENGINE

Implement a policy engine controlling workflow execution.

Permission categories should include:

- Read project files
- Modify project files
- Execute local commands
- Execute remote commands
- Run tests
- Install dependencies
- Create Git branches
- Create Git commits
- Publish Git branches
- Create releases
- Access external networks
- Invoke MCP tools
- Modify remote files
- Delete files
- Access credentials

Use least-privilege defaults.

Separate permission scopes by:

- Project
- Workflow
- Task
- Agent
- Machine
- Operation type

Support:

- Approve once
- Approve for task
- Approve for workflow
- Deny
- Cancel

Do not introduce a blanket permission mode that bypasses operating-system or provider security boundaries.

Sensitive actions must remain explicitly attributable to the approved user intent.

Record approvals and denials in the workflow event history.

---

# 23. PHASE S — BUDGET AND RESOURCE CONTROL

Autonomous multi-agent execution can consume significant usage and system resources.

Implement:

- Maximum concurrent agents
- Maximum concurrent tasks
- Maximum workflow attempts
- Per-task timeout
- Workflow execution timeout
- Maximum retry count
- Optional token budget
- Optional spending budget
- Manual stop action
- Pause scheduling
- Provider rate-limit handling

Use actual reported token counts or cost where available.

Do not fabricate token usage from terminal output length.

For subscription-based providers without cost reporting, display the usage information that is available.

Use safe default concurrency.

Start with two concurrent agents unless the user explicitly configures another limit.

Do not automatically increase concurrency to exhaust available quotas.

---

# 24. PHASE T — AGENT CONTROL CENTER UI/UX

Preserve the existing native Herdr REA desktop visual design.

Do not transform the main terminal application into a generic administrative dashboard.

Add an integrated Agent Control Center.

Required screens:

1. Agent overview
2. Installed providers
3. Agent registration
4. Provider configuration
5. Role assignment
6. Brain and Builder configuration
7. Benchmark dashboard
8. Smart routing preferences
9. Workflow creation
10. Master prompt editor
11. Generated plan preview
12. Task dependency graph
13. Active workflow
14. Task details
15. Agent execution terminal
16. Agent handoff timeline
17. Approval queue
18. Prompt manager
19. Shared project context
20. MCP connections
21. Usage and resource controls
22. Workflow history
23. Failed-task recovery
24. Agent settings

## Main workspace integration

Enhance the existing Agents sidebar.

Display:

- Provider name
- Role
- Assigned task
- Machine
- Actual execution state
- Waiting status
- Last event
- Open terminal action
- Pause or cancel action where supported

Use compact indicators consistent with Herdr's established design.

Do not fabricate status indicators.

## Workflow visualization

Provide:

- List view
- Kanban-style task view
- Dependency graph
- Event timeline

A workflow item must correspond to a real persisted task.

Changes in the workflow engine must update the UI.

Use existing GPUI and mod architecture.

Only introduce additional UI dependencies when technically justified.

---

# 25. PHASE U — WORKFLOW RECOVERY AND PERSISTENCE

The application must recover workflow state when:

- The window closes.
- The application restarts.
- The transport disconnects.
- A remote machine becomes unavailable.
- An agent process fails.
- A provider rate limit occurs.
- A task times out.
- A workflow is paused.
- A previous task completed but result integration was interrupted.

On restart:

1. Load persisted workflow records.
2. Identify incomplete task attempts.
3. Reconcile against actual provider and process states.
4. Reattach to existing executions where supported.
5. Prevent duplicate task launch.
6. Restore workflow history.
7. Mark ambiguous states UNKNOWN.
8. Request human intervention where required.

Do not replay commands automatically after uncertain execution.

Use idempotent workflow operations where feasible.

Create:

`docs/WORKFLOW-RECOVERY.md`

---

# 26. PHASE V — ANDROID INVESTIGATION CONTINUATION

Continue the previously incomplete Android investigation without making full Android development the primary objective of M04.

Reference package:

`C:\Web Scraping\Herdr-REA\reference\Android APK\Herdr Mobile_0.4.3.xapk`

Recorded metadata:

- Package: `dev.herdr.mobile`
- Reference size: 88,205,053 bytes
- SHA-256: `45E369DEF3A32AA26C4FC4DCBBBD5C056C6C6E378AC36AEFD41F2E7278CE8C74`

Read the existing Android audit documents.

Check availability of:

- Java JDK
- Android SDK
- ADB
- Emulator
- JADX
- APKTool
- AAPT2
- Bundletool
- Craft Anything Android tools

If the required tools are missing, prepare a documented installation plan using verified sources.

Obtain authorization before system-wide installations.

If an authorized emulator or Android device is available, complete the dynamic reference investigation.

Capture:

- Onboarding
- Machine connection
- Terminal UI
- Agent status display
- Settings
- Network interruption behavior
- Background and foreground restoration
- Mobile and tablet layouts where supported

Do not bypass application protections.

Do not publish reference application binaries or proprietary extracted code.

Document how future mobile clients could monitor and control authorized Herdr REA workflows using the shared connection protocol.

Do not expose the terminal runtime directly to the internet.

---

# 27. PHASE W — REQUIRED END-TO-END ORCHESTRATION TEST

Build an isolated demonstration project.

Do not use the user's production source code for the initial orchestration test.

Example demonstration task:

"Create a small application with a backend API, a frontend interface, automated tests and technical documentation."

Required workflow:

## Task 1 — Brain

Analyze the project request and produce a structured task plan.

## Task 2 — Architect

Define the architecture and implementation contracts.

## Task 3 — Backend Builder

Implement the API in an isolated worktree.

## Task 4 — Frontend Builder

Implement the interface in an isolated worktree.

Tasks 3 and 4 may execute in parallel after the architecture task completes.

## Task 5 — Testing Agent

Run automated tests and report actual failures.

## Task 6 — Review Agent

Review the code and acceptance results.

## Task 7 — Integration Manager

Prepare an authorized integration branch and verify the complete result.

The user should only need to provide the master prompt, review the generated plan and approve authorized execution.

The workflow must demonstrate:

- Real provider execution
- Real task-specific prompts
- Automatic dependency scheduling
- Agent assignment
- Actual agent completion detection
- Structured handoffs
- Git worktree isolation
- Testing
- Review
- Workflow completion reporting

Use at least two real authenticated providers if available and authorized.

If only one provider is available, verify single-provider multi-role execution and clearly mark cross-provider execution as BLOCKED.

Use mock providers only for automated infrastructure tests.

Do not present mock-provider tests as successful live AI integration.

---

# 28. PHASE X — COMPLETE REGRESSION TEST MATRIX

## Agent discovery

- Installed provider discovered
- Missing provider displayed correctly
- Invalid executable rejected
- Version detected
- Authentication required detected
- Unsupported capability rejected

## Agent execution

- Successful launch
- Structured output parsing
- Streaming output
- Process exit
- Provider error
- Timeout
- Cancellation
- Interactive approval
- User input request
- Session resume where supported

## Workflow engine

- Sequential tasks
- Parallel tasks
- Dependency scheduling
- Cyclic graph rejection
- Failed prerequisite
- Retry limit
- Conditional task
- Approval gate
- Workflow pause
- Workflow resume
- Workflow cancellation

## Smart routing

- User-selected provider
- Unsupported provider capability
- Missing authentication
- Unavailable machine
- Benchmark-based recommendation
- Approved fallback
- Denied fallback
- Concurrency limit
- Budget limit

## Worktree isolation

- Two agents modifying separate worktrees
- Existing user changes preserved
- Task branch creation
- Merge conflict detection
- Failed test prevents integration
- Unauthorized publication blocked

## Communication and context

- Structured handoff
- Missing artifact
- Malformed agent result
- Duplicate handoff
- Context isolation
- Secret redaction
- Malicious instructions inside tool output
- Unauthorized capability escalation rejected

## Recovery

- Application restart
- Agent process failure
- Remote disconnection
- Existing execution reattachment
- Duplicate task prevention
- Interrupted integration
- Persisted approval history

## Previous milestone regression

Retest:

- Local terminal
- Remote SSH terminal
- Split panes
- Tabs
- Workspace management
- Files
- Editor
- Remote file save
- Conflict detection
- Git status and diff
- Git stage and commit
- Workspace search
- Machine diagnostics
- Update checking
- Native Settings UI
- MSI installation and upgrade

Do not regress previously verified functionality.

---

# 29. PHASE Y — CORRECT CRAFT ANYTHING VALIDATION

The previous Craft Anything runs incorrectly compared the Herdr REA release page with GitHub's repository webpage.

The repeated result was approximately:

- Web similarity: 16%
- Web claims passed: 30 of 38

These are not native desktop application acceptance metrics.

Do not optimize the Herdr REA application against GitHub navigation, Copilot pages or repository sign-in pages.

Use:

- Native Windows screenshots
- Reference desktop screenshots
- Real terminal execution
- Actual agent processes
- Persisted workflow state
- Automated tests
- End-to-end orchestration evidence

Configure a native application validation target if supported.

If Craft Anything's web comparison is unavoidable, mark it NOT_APPLICABLE through supported mechanisms.

Do not create unrelated website functionality merely to satisfy the checker.

Do not enter repeated unchanged refinement loops.

After completing all actionable work, record the final handoff and use the supported completion mechanism.

Do not modify Craft Anything internal records or bypass approval controls.

---

# 30. PHASE Z — BUILD AND RELEASE v0.4.0

Maintain existing Rust, GPUI, Ghostty and herdr-core architecture.

Preserve pinned build dependencies.

Use existing environment and packaging scripts.

Verify current requirements for:

- Rust 1.95.0
- Zig 0.16.0
- libclang 18.1.1
- Windows MSVC toolchain
- WiX 5.0.2

Do not upgrade dependencies indiscriminately.

Run:

- Locked dependency build
- Formatting checks
- Relevant static analysis
- Unit tests
- Integration tests
- Mod validation
- Native UI verification
- Security review

Update version metadata consistently to v0.4.0.

Generate:

- `HerdrREA-0.4.0-x64.msi`
- `HerdrREA-0.4.0-x64.zip`
- `SHA256SUMS.txt`
- `build-manifest.json`
- `RELEASE-NOTES.md`
- Third-party license notices
- Build provenance information

Verify upgrade from v0.3.0.

Preserve user settings, machine profiles and existing workspaces.

Preserve workflow records during supported future upgrades.

Do not terminate active user agents merely to install an update.

Ensure the official upstream Herdr installation remains unaffected.

---

# 31. REQUIRED DOCUMENTATION

Create:

- `docs/MILESTONE-03-CLOSURE-REPORT.md`
- `docs/MILESTONE-04-PLAN.md`
- `docs/MILESTONE-04-BASELINE.md`
- `docs/AGENT-PROVIDER-AUDIT.md`
- `docs/AGENT-CAPABILITY-MATRIX.md`
- `docs/AGENT-REGISTRY.md`
- `docs/AGENT-ADAPTER-ARCHITECTURE.md`
- `docs/AGENT-LIFECYCLE.md`
- `docs/BRAIN-BUILDER-ARCHITECTURE.md`
- `docs/AGENT-BENCHMARK-METHODOLOGY.md`
- `docs/AGENT-ROUTING-POLICY.md`
- `docs/WORKFLOW-ENGINE-ARCHITECTURE.md`
- `docs/TASK-DELEGATION.md`
- `docs/AGENT-COMMUNICATION-PROTOCOL.md`
- `docs/AGENT-HANDOFF-SCHEMA.md`
- `docs/PROMPT-MANAGER.md`
- `docs/PROJECT-CONTEXT-STORE.md`
- `docs/MULTI-AGENT-WORKTREE-ARCHITECTURE.md`
- `docs/REMOTE-AGENT-EXECUTION.md`
- `docs/MCP-INTEGRATION-ARCHITECTURE.md`
- `docs/AGENT-PERMISSION-MODEL.md`
- `docs/WORKFLOW-BUDGET-CONTROLS.md`
- `docs/WORKFLOW-RECOVERY.md`
- `docs/AGENT-CONTROL-CENTER-UI.md`
- `docs/MILESTONE-04-TEST-REPORT.md`
- `docs/MILESTONE-04-SECURITY-REPORT.md`
- `docs/MILESTONE-04-UI-PARITY.md`
- `docs/MILESTONE-04-RELEASE.md`

Update:

- README
- CHANGELOG
- Master Roadmap
- Architecture
- Design System
- Feature Parity
- Development Log
- Security Model
- GitHub Workflow
- CI/CD Pipeline
- Cross-platform protocol documentation

Maintain traceability between requirements, source code, tests and evidence.

---

# 32. ACCEPTANCE CRITERIA

## Gate A — M03 closure

Blocking session-integrity and security issues resolved or isolated from M04 execution.

## Gate B — Agent registry

Real installed providers are discovered and accurately represented.

## Gate C — Provider adapters

Claude Code and Codex execute through verified provider-specific interfaces where installed, authenticated and authorized.

Unsupported integrations remain clearly labeled.

## Gate D — Brain and Builder

The user can independently choose planning and execution providers.

Provider switching is visible and authorized.

## Gate E — Workflow scheduling

A structured task plan can execute in dependency order.

Independent tasks can run concurrently.

## Gate F — Communication

Agent results are converted into durable, structured handoffs.

Dependent tasks receive the required context.

## Gate G — Smart routing

Agent recommendations are based on capabilities, user preferences and actual benchmark evidence.

## Gate H — Isolation

Parallel agents operate in independent worktrees.

User source changes are protected.

## Gate I — Permissions

Unauthorized operations are refused.

Sensitive actions require appropriate authorization.

## Gate J — Persistence

Workflow recovery does not cause duplicate tasks or duplicate commands.

## Gate K — End-to-end verification

A real master prompt produces a verified development workflow.

Cross-provider execution is demonstrated when at least two suitable providers are available and authorized.

## Gate L — Release

The v0.4.0 installer builds.

Previous functionality remains available.

Tests and release limitations are documented.

GitHub publication status is reported accurately.

If any mandatory acceptance gate remains blocked, classify Milestone 04 as PARTIALLY_COMPLETE rather than fully production-ready.

---

# 33. MANDATORY EXECUTION ORDER

Step 01: Read complete project history.

Step 02: Verify v0.3.0 baseline.

Step 03: Investigate outstanding M03 requirements.

Step 04: Complete or isolate M03 blocking issues.

Step 05: Audit Git history and prepare authorized publication.

Step 06: Establish Milestone 04 development branch.

Step 07: Audit installed coding agents.

Step 08: Implement agent registry.

Step 09: Implement provider adapters.

Step 10: Normalize actual agent lifecycle events.

Step 11: Implement Brain and Builder configuration.

Step 12: Implement benchmark infrastructure.

Step 13: Implement capability-based agent routing.

Step 14: Implement persistent workflow and task engine.

Step 15: Implement structured task decomposition.

Step 16: Implement automatic task delegation.

Step 17: Implement agent communication and handoffs.

Step 18: Implement Prompt Manager.

Step 19: Implement project context storage.

Step 20: Implement Git worktree isolation.

Step 21: Implement remote agent execution.

Step 22: Implement controlled MCP integration.

Step 23: Implement permission and approval engine.

Step 24: Implement usage and concurrency controls.

Step 25: Implement Agent Control Center UI.

Step 26: Implement workflow recovery.

Step 27: Continue blocked Android investigation when tools are available.

Step 28: Execute real end-to-end multi-agent demonstration.

Step 29: Execute security and regression test matrix.

Step 30: Build and package v0.4.0.

Step 31: Update GitHub, Project board and Wiki where authorized.

Step 32: Deliver the complete Milestone 04 report.

---

# 34. FINAL DELIVERY REPORT

Report:

- Exact baseline commit
- Final Milestone 04 commit
- Git branch
- GitHub publication status
- M03 closure results
- Supported providers
- Unsupported providers
- Agent capability matrix
- Actual benchmark results
- Brain and Builder configuration
- Smart routing results
- Workflow execution results
- Agent communication results
- Git worktree isolation results
- Security and approval tests
- MCP integration results
- Recovery tests
- Android investigation status
- Native UI screenshots
- Automated test results
- Manual test results
- Build results
- Installer paths
- Artifact checksums
- Remaining blockers
- Milestone 05 readiness

Provide actual evidence.

Do not report planned functionality as completed.

Do not generate fabricated test outputs or invented completion percentages.

---

# FINAL MASTER DEVELOPMENT DIRECTIVE

Herdr REA must become a real terminal-centered multi-agent development orchestration platform.

The user must be able to provide one master development prompt, select or approve a Brain agent, generate a structured development workflow and assign tasks to suitable Builder agents.

The orchestrator must manage real execution, dependency scheduling, agent communication, task handoffs, Git worktree isolation, test verification and controlled integration.

Agent selection must be based on actual capabilities and benchmark evidence rather than provider assumptions.

Maintain the existing native Herdr user experience and preserve verified SSH, terminal, Files, Editor and Git functionality.

Do not compromise security or user control in the name of automation.

Complete outstanding Milestone 03 blocking requirements before relying on them.

Build the actual working product, not just documentation or a visual demonstration.

**PLAN → ASSIGN → EXECUTE → COMMUNICATE → TEST → REVIEW → INTEGRATE → DELIVER**

**Begin Herdr REA Milestone 04 — Target v0.4.0.**

## **10. How the future automated workflow should work**

Here is a practical example of what Milestone 04 is intended to achieve.

ILLUSTRATIVE WORKFLOW — NOT LIVE EXECUTION

**Master prompt:** Develop an inventory management application with authentication, dashboard, API and automated tests.

1. **Brain — Claude Code**

   Analyze requirements and generate task plan.

   Stage 1
2. **Architecture review**

   Define API, database and frontend contracts.
3. **Codex**

   Backend developmentWorktree A

   **Antigravity**

   Frontend developmentWorktree B

   Both tasks may execute in parallel.
4. **Testing agent**

   Run tests, report failures and request corrections.
5. **Review agent**

   Review code, security and requirements.
6. **Integration manager**

   Prepare the approved merge and final build.

This is the functionality that differentiates an AI terminal manager from a genuine multi-agent development orchestrator.

## **11. Herdr REA master roadmap**

01

**Native Windows Application**

v0.1.17 — Built

02

**Complete Desktop Workspace**

v0.2.0 — Built

03

**Advanced SSH & Multi-Machine**

v0.3.0 — Built, acceptance gaps remain

04

**Intelligent Multi-Agent Orchestration**

v0.4.0 — Next development target

Next

05

**Linux Desktop Application**

Planned

06

**macOS Desktop Application**

Planned

07

**Android Mobile & Tablet**

Static reference investigation completed

08

**iOS & iPadOS Application**

Planned

09

**Web Application & PWA**

Planned

10

**Self-Hosted Platform & Secure Gateway**

Planned

11

**Production Distribution & Ecosystem**

Planned

The future milestone sequence remains proposed until reconciled with the project's current master roadmap file.

## **12. Actions required from you**

**Milestone 04 readiness**

0/8

Open Herdr REA v0.3.0 from the Windows Start menu and verify it works.

Review the sanitized Git branches and authorize GitHub publication.

Do not publish backup/m02-unsanitized-local.

Authorize isolated uninstall, reboot and DPI tests where appropriate.

Prepare an isolated SSH test environment for live reconnect testing.

Confirm Claude Code and Codex are installed and authenticated.

Set an approved AI usage budget before running benchmarks.

Paste the Milestone 04 master development prompt into Craft Anything.

**Final verdict:** You have successfully reached a working v0.3.0 native Windows development build. Milestone 03 is not fully closed, but you can begin Milestone 04 with the closure phase included above.

Milestone 04 is particularly important because intelligent task delegation, automatic agent communication, configurable Brain/Builder separation and performance-based agent selection could become Herdr REA's key differentiating features beyond the original terminal management functionality.