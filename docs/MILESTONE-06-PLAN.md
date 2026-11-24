# Milestone 06 plan and current outcome

Target v0.6.0, native Ubuntu 24.04 x86-64. Baseline v0.5.0 `bd9c4c1`.
Development branch `feature/m06-linux-desktop`; no tag, release or push in this session.
Overall **IN_PROGRESS**, native acceptance **BLOCKED** by unavailable Linux execution.

| Work | State | Actual outcome |
|---|---|---|
| Repository/history/reference/context verification | VERIFIED for local baseline | Clean main, full local history/refs, M04/M05 evidence and cumulative log reconciled; remote CI/publication blocked |
| M05 closure audit | VERIFIED as an audit, acceptance still open | Closure matrix, exact five failures, fresh artifact hashes; no workstation reboot/uninstall |
| Preserve original orchestration roadmap | VERIFIED as a source audit | 18 stable AO backlog IDs; GitHub Project sync BLOCKED |
| Linux environment | BLOCKED | WSL access denied; no accessible authorized Ubuntu host |
| Shared architecture/platform boundaries | IMPLEMENTED_UNTESTED on Linux | Existing GPUI, Ghostty, core protocol retained |
| Linux local Files operations | IMPLEMENTED_UNTESTED on Linux | Python backend; 3 portable filesystem tests PASS, 2 Linux-specific tests SKIP on Windows |
| Unix viewer IPC permissions | IMPLEMENTED_UNTESTED | 0600 helper and Unix-only regression; Linux execution required |
| Build/test scripts | IMPLEMENTED_UNTESTED on Linux | Locked GNU target, no host install, project-local outputs, isolated tests |
| Ubuntu CI | IMPLEMENTED_UNTESTED | Workflow prepared, not pushed/dispatched |
| Independent Linux package/portable output | IMPLEMENTED_UNTESTED | ELF/checksum/version/license validation, .deb+tar packager; no native inputs produced |
| Product identity / XDG directories (Phase E) | IMPLEMENTED_UNTESTED on Linux | One `$XDG_CONFIG_HOME/herdr-rea` home kept (upstream-compatible); no migration needed or run; see LINUX-PRODUCT-IDENTITY.md |
| Windows regression | VERIFIED only for recorded scope | Same 514/5/1 unit result; command, notice and skill integration PASS; live native-input pending |
| Linux desktop/terminal/SSH/agent/persistence tests | BLOCKED | Need isolated native display, reviewed core and disposable SSH host |
| Linux install/uninstall and clean-profile launch | BLOCKED | No Linux package built or installed |
| Linux visual/DPI comparisons | BLOCKED | No Linux rendered frame; GitHub website comparison is NOT_APPLICABLE |
| ARM64 | DEFERRED | No artifact or runtime test |

## Next execution sequence

1. Provide accessible isolated Ubuntu 24.04, verify kernel/CPU/memory/disk and X11/Wayland rendering.
2. Verify recursive checkout and toolchain, build with the unchanged Cargo.lock, repeat into a fresh target directory.
3. Obtain and verify pinned Linux core 0.1.22; run backend and full Rust/GPU tests, not the Windows allow-list.
4. Adapt the existing sandbox artifact root to this checkout. Exercise real terminal input, splits, Files,
   Git, installed-agent discovery, viewer close/reattach, core loss notices and owner-only IPC.
5. Test SSH reconnect/changed keys on a disposable authorized host. Do not use the person's production server.
6. Stage .deb/portable packages; inspect dependency closure; install/uninstall/reinstall in a clean profile.
7. Record visual/DPI results, resolve critical findings, then bump the release version and review publication.

The milestone is not complete. Completing scaffolding or passing Windows tests is not Linux acceptance.
