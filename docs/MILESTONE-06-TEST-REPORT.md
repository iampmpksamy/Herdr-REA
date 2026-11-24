# Milestone 06 test report (native Linux)

Date: 2026-11-24. Platform actually executed: **native Ubuntu 24.04.5 LTS x86-64** (kernel 7.0,
8 CPUs, 31 GiB), headless — Xvfb 21.1 for X11, Weston 13 (X11 backend in a private Xvfb) for
Wayland, rendering on llvmpipe. Disposable `rea-m06-*` Docker containers for SSH servers and clean
installs. Every app run used its own `HERDR_APP_HOME`, XDG folders and `HC_SESSION=rea-m06-*`.
Raw evidence (screenshots, logs, JSON) is local and gitignored under `docs/evidence/m06/` because
it shows the host name and user name. The earlier Windows-only report for this milestone is
retained in Git history (`ac9739a`).

Source: `feature/m06-linux-desktop`, final code commit `a1f58d8` (0.6.0). Toolchain: Rust 1.95.0,
Zig 0.16.0, clang 18.1.3, Cargo.lock unchanged except the root package version.

## Build (Phase C)

| Check | Result |
|---|---|
| `bash scripts/build-linux.sh` (clean, `--locked`, x86_64-unknown-linux-gnu) | PASS, exit 0, 11m28s, peak RSS 1.72 GB; 4 warnings, all in vendored crates |
| `file` | `ELF 64-bit LSB pie executable, x86-64, dynamically linked` — not a PE |
| `readelf -h` | ELF64, DYN (PIE), Machine x86-64 |
| `readelf -d` NEEDED | libxcb.so.1, libxkbcommon.so.0, libgcc_s.so.1, libm.so.6, libc.so.6, ld-linux-x86-64.so.2 |
| Newest glibc symbol | GLIBC_2.39 |
| Runtime dlopen (measured, /proc/pid/maps) | libvulkan + Mesa drivers, libwayland-client, libxkbcommon-x11, libEGL; never fontconfig/freetype |
| `--version` / `--help` | `herdr-app 0.6.0 (Herdr REA)`; help prints the Herdr REA usage |
| 0.6.0 binary | 99,407,560 bytes, SHA-256 `f485b158b2116c7b4f09abdc656d88688b65cd14f861b06aff160e67ac1b6622` |
| Windows-target `cargo check` (x86_64-pc-windows-msvc) | **BLOCKED**: `quickjs-jit-sys` needs MSVC `cl.exe`; no Windows host |

## Automated suites (Phase M), final source

| Suite | Result |
|---|---|
| `cargo test --locked --release` `herdr-app` bin | **567 pass, 5 fail, 2 ignored** — the 5 are the same headless GPUI layout tests that fail on Windows (`each_terminal_keeps_its_find_bar_inside_its_own_pane`, `find_bar_chevrons_step_older_up_and_newer_down`, `shipped_find_binding_opens_search_but_ctrl_f_reaches_the_program`, `fitted_popups_use_their_rendered_size_at_the_window_edge`, `popup_at_right_edge_snaps_inside`). Not allow-listed; the script exits 101 |
| Other Rust test targets | 26 + 1 + 2 + 1 pass, 1 ignored (native-desktop prerequisite) |
| First Linux run (before fixes) | 565 pass, 6 fail: the 6th, `core_bin::only_a_binary_that_says_hc_counts`, failed because the Windows import dropped the fixture's `+x` — fixed in `6a63125` |
| Node `delegate-plan.test.mjs` | 9/9 |
| Python `test_linux_files.py` | 9/9 (was 3 pass + 2 skip on Windows; 4 new tests) |
| Python `test_linux_packaging.py` | 3 pass, 1 Windows-only skip |
| `herdr-app check` on staged copies of every shipped mod and frame screen | 31/31 |
| `security-check.yml` secret / tracked-file / mod-helper checks, run locally | PASS |

## Launch and identity (Phases E, K)

| Check | Result |
|---|---|
| First launch X11 1920×1080 | window + welcome; control socket answered in 4.36 s (cold, includes starting the core); warm starts 0.4–1.1 s |
| X11 identity | `WM_CLASS "herdr-rea","herdr-rea"`, `WM_NAME "Herdr REA"` |
| Wayland launch | PASS on Weston with a seat. Weston's headless backend (no `wl_seat`) makes GPUI panic: noted in troubleshooting |
| Wayland identity | `set_app_id("herdr-rea")`, `set_title("Herdr REA")` |
| X11 sizes/scales | 1366×768, 1440×900, 1920×1080, 2560×1440 at 100 %; 1920×1080 at 125 % and 150 %; 2560×1440 at 200 % — all launched, 0 errors; frames scale correctly (1600×1025 at 125 %) |
| Wayland sizes/scales | same four sizes at 1×, 1280×720 at 2× — 0 errors |
| Small Wayland screen | **FAIL then FIXED**: 1366×768 showed the window's bottom (status bar, Settings) below the screen; after `d8b7d4e` the window is 1280×691 and fully visible |
| Idle CPU / memory | app 256 MB RSS, 73 threads; core 8 MB. Idle CPU 20.7 % — llvmpipe software rendering on Xvfb (no DRI3); not representative of a GPU desktop |

## Terminal engine (Phase F) — 19/19 + shells

`python3 scripts/m06_terminal_test.py` against a live terminal: cwd, stdout, stderr, environment,
`HC_SESSION`/`TERM=xterm-256color`/`COLORTERM=truecolor`, exit codes, piped stdin, Ctrl+C (130),
Ctrl+D (EOF), Unicode/Tamil/CJK/Hangul/emoji output, UTF-8 input bytes, 16/256/truecolor
sequences, bracketed-paste markers, 60,000 lines (0.4 s, responsive after), SIGWINCH on split
(120→57 columns), alternate screen for less, vim and top — **19 PASS**. Shells: bash, sh (dash),
zsh (`-f`) and fish each ran commands with correct exit codes (no rc file written to the home).

Rendering (screenshots): colours, bold/underline, CJK/Hangul correct. Tamil legible but long
clusters are compressed to the grid (PARTIAL); emoji monochrome (PARTIAL). History kept ~4.7k
lines of the 60k (earlier lines scrolled out).

## Clipboard

| Check | Result |
|---|---|
| Terminal select + copy → independent X11 client reads CLIPBOARD | PASS: `CLIP-OUT-தமிழ்-4711` |
| Independent X11 client owns CLIPBOARD → app paste into `cat` | PASS: `PASTE-IN-தமிழ்-9876` |
| Files "Copy full path / relative path / name" → X11 CLIPBOARD | PASS (name with `$(touch PWN) & 'q'`) |
| Wayland clipboard with an independent client | NOT RUN (no wl-clipboard on the host) |

## Files panel (Phase D) — real clicks

Fixture names: `notes $(touch PWN) & 'q'.txt`, Tamil names, `CON`, `aux.txt:colon`, a folder with
a space, a symlinked folder. New file, new folder (Unicode names), duplicate, rename (typed
Tamil), rename onto an existing name (refused: "aux.txt:colon already exists"), delete → GIO
trash with a correct `.trashinfo`, restore with `gio trash --restore` in a D-Bus session — all
PASS. No `PWN` file was ever created. "Open containing folder" not exercised (no desktop file
manager). NTFS probe: `renameat2(RENAME_NOREPLACE)` → EINVAL on ntfs-3g (fixed by fallback);
`gio trash` on NTFS worked (the probe file was restored and the probe folder removed).

Note: `xdotool type` at 30 ms/key dropped Tamil combining marks in two different input paths;
at 150 ms/key the same text arrived intact — a test-tool artifact, recorded with both results.

## Workspaces and Git (Phase G)

Spaces, tabs, split right/down, tab rename (Unicode), real mouse drag of a split divider
(427→553 px), Ctrl+Shift+P palette (real keystroke, Linux key labels), Settings, sidebar search,
welcome dismissed by a real click — PASS. Disposable repository: Changes shows status and diff
(Tamil file name), Stage all + typed message + Commit → commit `QA commit from Linux UI` in
`git log` — PASS. New worktree dialog → `git worktree list` shows the branch, new space opened —
PASS (worktree root configured inside the test folder, not `~/.herdr`).

## SSH (Phase H) — disposable sshd containers on 127.0.0.1

| Case | Result |
|---|---|
| Add machine A and B (OpenSSH alias, key auth, custom ports 2222/2223) | connected, remote core 0.1.22 |
| Unknown host key (machine C) | refused "Host key verification failed", not added |
| Wrong user | `needs_login`, nothing stored |
| Wrong port | `unreachable` (connection refused) |
| Unreachable address (TEST-NET) | `unreachable` after 10 s |
| Remote terminal | runs on the container (host, user, cwd checked); resize 120→57 |
| Remote Files | listing with git badges; duplicate; **symlink escape refused in the UI** ("refused: planted.txt is in a linked folder outside /home/rea/work"), nothing created |
| Remote Changes | status and diff |
| Remote agent detection | Claude Code, Codex "not installed" on the remote (correct) |
| Network cut 22 s (container detached from its network) | machine `unreachable` during, other machine stayed connected; reconnected 4 s after the network returned; remote ticker kept its pid with no gap; same remote shell pid; terminal live |
| Changed host key (machine B rekeyed) | every reconnect refused, `known_hosts` unchanged |
| Person's `~/.ssh` | not read or written (all files older than the session) |
| SSH agent forwarding / agent auth | NOT RUN (tests used `IdentityAgent none`) |

## Coding agents (Phase I)

Installed: Claude Code 2.1.331, Codex CLI 0.159.2, Antigravity (`agy`) 1.5.8. Not installed:
OpenCode, Pi, Gemini, Copilot — shown "not installed" in the + menu.

| Agent | Result |
|---|---|
| Claude Code | argv `claude "<task>"`; untrusted folder → status `blocked/permission "trust this folder"`; Esc → exited, shell returned, no trust written. In an **already-trusted** folder: `none → working (3.2 s) → done (4.3 s)`, replied "OK"; `/exit` |
| Codex | argv `codex --no-daemon "<task>"`; trust prompt (would apply to the repo root) → no status reported (shown as unreported); Esc → quit, nothing saved |
| Antigravity | argv `agy -i "<task>"` (M04 fix holds); `blocked/permission "Trust this folder?"`; "No, exit" chosen (its default is Yes); exited; it recorded the folder in its own resume cache only |
| Delegate dialog live | NOT RUN (plan tests 9/9) |

## Lifetime (Phase J) — 8/8, real pids

`python3 scripts/m06_lifetime_test.py`: window SIGKILL keeps programs (same pids); reopened window
shows them; normal close keeps them; core stopped with the window closed ends them (pids gone),
each terminal gets a fresh shell, nothing re-run, notice "2 programs ended … nothing was run
again" shown once and not again on the next start; core restarted with the window open → "sleep
ended" reported live, window kept. `ping` could not be used: Ubuntu's ping has `cap_net_raw`,
so herdr-core cannot see it in front (documented limitation). Actual OS reboot/logout: NOT RUN.

## Visual comparison with Windows (Phase K)

Same state (first-launch welcome), same window (1280×820), same zoom (120 %), Wayland frame vs
the Windows REA reference `shots/01-welcome.png` (`scripts/m06_ssim.py`):

| Measure | Value |
|---|---|
| Layout SSIM (quarter resolution) | **0.963** |
| Full-resolution SSIM | 0.915 |
| Top bar / sidebar / dialog / status bar | 0.983 / 0.960 / 0.867 / 0.885 |
| Pixels differing > 10 % | 4.97 % |

Layout, colours, spacing and controls match; the gap is **font weight**: GPUI's Linux text system
returns the regular face of the single-face variable Geist font for medium/semibold requests (its
own test asserts this), so headings render regular on Linux. Fix candidate: ship static Geist
weights. The GitHub-website comparison is NOT_APPLICABLE.

## Packages (Phase L)

`python3 scripts/package-linux.py --core-dir .tools/vendor-core-linux/0.1.22 --core-sha256 b8a6ed37…619f`
from clean commit `a1f58d8` (`source_dirty: false`). Unsigned.

| Artifact | Bytes | SHA-256 |
|---|---|---|
| `HerdrREA-0.6.0-linux-x86_64.deb` | 28,439,110 | `27381041c4b50a10b3175a66310d8539ba8911666c31e364c778343048173243` |
| `HerdrREA-0.6.0-linux-x86_64.tar.gz` | 42,019,468 | `9f07b7dd9a320c5dd25eb443e6efbc3ee0e03db0586391e7b4e60eedeba87c49` |
| `HerdrREA-0.6.0-linux-x86_64.manifest.json` | 3,584 | `f249f72d1caf86a7c7ccae78daee32facf7e82b810bebfa354027f253cba5578` |
| `SHA256SUMS.txt` | 307 | lists the three above |
| bundled `core/herdr-core` = `core/hc` (0.1.22) | 8,279,256 | `b8a6ed378e1c8be04452aa23cf12ddec87f1479627d6b4f9ed7ab65abe8f619f` |

Control: `Depends: libc6 (>= 2.39), libgcc-s1, libxcb1, libxkbcommon0, libxkbcommon-x11-0,
libwayland-client0, libvulkan1, python3, libglib2.0-bin, xdg-utils`, `Recommends:
mesa-vulkan-drivers, libegl1`, `Installed-Size: 115 MB`, no maintainer scripts.

Lifecycle in disposable `ubuntu:24.04` containers (`bash scripts/m06-package-test.sh`), as a
non-root user under Xvfb:

| Run | Result |
|---|---|
| 0.6.0 beside an official herdr-core 0.1.18 (default session, with a running job) | **29/29 PASS**: checksums; `apt install` resolves every dependency on a minimal image; launcher symlink; `desktop-file-validate`; hicolor icon; no maintainer scripts; no official Herdr paths; real ELFs; versions; all libraries resolve; app starts; bundled core with `HC_SESSION=herdr-rea`; home `~/.config/herdr-rea`; socket 0600; core runtime dir 0700; no `~/.config/herdr-app`; terminal ran `echo PKG_42`; official core same pid and job, separate sockets; reinstall; uninstall removes `/opt`, launcher and menu entry; settings kept; running core and terminals not ended; official core untouched after uninstall; portable archive extracts, starts and uses its own `core/` |
| Upgrade 0.5.0 pre-candidate → 0.6.0 | **28/28 PASS** (same checks plus upgrade and upgraded version) |
| First 0.5.0 pre-candidate run | 27 pass, 2 fail — both test-script bugs (root cannot read another user's `/proc/*/environ` in a container; `hc send` without `HC_SESSION` addressed the default session); fixed and re-run above |

Observation: with Appearance = System, a session without a desktop portal (the bare container)
opens in the light theme; host sessions whose desktop prefers dark open in graphite.

## Remote CI results (2026-11-24, PR #1 at `72ff8b9`)

| Workflow | Result |
|---|---|
| ci-windows | success: `herdr-app` 514 passed, 5 failed (the known five), 1 ignored; integration tests pass |
| ci-linux | failure by design: 567 passed, the same 5 failed, 2 ignored; other suites green; `.deb`/`.tar.gz` built, `SHA256SUMS: OK`, artifact `herdr-rea-linux-x86_64` (70 MB) uploaded |
| security-check | secrets/files pass; dependency audit did not scan (cargo-audit 0.21.2 cannot parse CVSS 4.0 advisories) |