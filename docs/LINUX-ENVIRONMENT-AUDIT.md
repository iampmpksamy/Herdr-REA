# Linux environment audit

Observed 2026-11-24 from the restricted Windows builder, not from an Ubuntu shell.

| Probe | Result |
|---|---|
| Host | Windows x86-64; PowerShell 7 available |
| `wsl --list --verbose` | BLOCKED: `Access is denied`, `Wsl/EnumerateDistros/Service/E_ACCESSDENIED` |
| `wsl --status` | BLOCKED: same error; cannot establish installed distributions or WSL2 status |
| WSLg, X11, Wayland, Linux GPU/software rendering | UNKNOWN: no accessible Linux session; never assumed |
| Docker and QEMU commands | Not found by command discovery; does not establish absence of every VM product |
| Authorized Ubuntu desktop VM/workstation | None available to this session |
| GitHub Ubuntu runner | Workflow prepared; remote access blocked and no approved push performed |
| Windows Rust | `rustc 1.95.0 (59807616e 2026-04-14)` |
| Windows Cargo | `cargo 1.95.0 (f2d3ce0bd 2026-03-21)` |
| Windows Zig | Project-local Zig `0.16.0` |
| Windows libclang | Existing project-local 18.1.1 wheel path used by the successful Windows compilation |
| Linux kernel, memory, disk, architecture, compilers and libraries | NOT MEASURED; Windows tool availability is not Linux availability |

No global packages, WSL distributions, system configuration, display settings, SSH server,
firewall rule or credential was changed. No production host was selected as a test environment.
The exact WSL failure prevents a Linux build, runtime acceptance, install/uninstall, ARM64 build,
and Linux visual parity measurement here. No Linux executable or installer has been produced.

Next environment: an authorized isolated Ubuntu 24.04 LTS x86-64 VM or runner. Keep a native Linux
checkout for build speed, with generated caches, logs and test homes inside that checkout.
Run `scripts/build-linux.sh` and `scripts/test-linux.sh`; record OS/kernel, memory/disk and rendering
capabilities before claiming acceptance. WSLg must be demonstrated separately if WSL is chosen.
