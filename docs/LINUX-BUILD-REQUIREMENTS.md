# Linux build requirements

Target: Ubuntu 24.04 LTS x86-64, Rust `x86_64-unknown-linux-gnu`. **Built and tested natively on
Ubuntu 24.04.5 in M06** (clean locked build 11m28s on 8 CPUs, peak RSS 1.7 GB).

## Pinned source inputs

| Component | Verified local pin |
|---|---|
| REA baseline | `bd9c4c1599c70abea93d9beb5a2cb06754eef4cf` |
| Integrated herdr-app | `2d1464e02ddad5484eaaf9a5b59b594e3930aeba` |
| Reference herdr-app clone | `e7c0296f8fab80d29901a3b065969fef8fa46d3e` (older than integrated source) |
| Ghostty gitlink | `291fd050b9e9c293c8adb6a140742649b7e42d3a` |
| herdr-core reference | `300a455b8cfa91f8f068b49bb9d78b94d3bd4f0e`; bundled release version 0.1.22 |
| Supplementary herdr TUI | `e8d7d9705a7a2c89cef4dd42079379f05685af87` |
| GPUI | `gpui-pre`/platform `=0.3.8`, existing vendored patches |
| Rust / Zig | 1.95.0 / 0.16.0 |
| Rust dependencies | Existing Cargo.lock, unchanged, `--locked` mandatory |

Verified in M06: a fresh recursive checkout of Ghostty at `291fd050…` is file-for-file identical
to the copy in the Windows working tree (ignoring CRLF), except that copy's `zig-pkg/` build cache.

## Development dependencies

From upstream `.github/workflows/ci.yml`: build-essential/C and C++, pkg-config, Clang/libclang,
libxcb1-dev, libxkbcommon-dev, libxkbcommon-x11-dev, libwayland-dev, libvulkan-dev,
mesa-vulkan-drivers, libfontconfig-dev and libfreetype-dev. Prepared Ubuntu CI requests Clang 18
and libclang-18-dev (`LIBCLANG_PATH=/usr/lib/llvm-18/lib`). Windows's libclang 18.1.1 wheel cannot
be used as a Linux shared library. Check actual Ubuntu package versions in the authorized runner.
Node 22+ runs the existing delegation assertions; Python 3.11+ is used for packaging/tests
(Ubuntu 24.04 normally provides Python 3.12). No shell script installs dependencies locally.

The existing Weston/Xwayland sandbox additionally requires Weston, Xwayland and its input helpers.
It currently uses `/var/tmp`; adapt its root to the project before using it under this task's
artifact-location rule. Do not inject input into a real desktop. X11 and Wayland both need live tests.

Ubuntu's `clang-18` package installs `clang-18` but no plain `clang`, which `rea-env.sh` checks
for: put a project-local link first on PATH (`.tools/bin/clang -> /usr/bin/clang-18`) and set
`LIBCLANG_PATH=/usr/lib/llvm-18/lib`. GitHub's ubuntu-24.04 image already has `clang`.

## Commands after environment provisioning

```sh
git submodule update --init --recursive
bash scripts/build-linux.sh
bash scripts/test-linux.sh
```

Build scripts check platform, versions and pkg-config requirements, preserve Cargo.lock, disable
upstream release self-update, and confine caches/temp/target outputs to the checkout. They do not
run a watcher or development server. A clean-build test uses a new project-local target directory,
for example `CARGO_TARGET_DIR="$PWD/target/linux-clean" bash scripts/build-linux.sh`; no recursive
deletion is needed. Native runtime and package acceptance are additional gates, not implied by Cargo.

## Runtime and packaging

The local Linux Files backend explicitly depends on Python 3, GIO (`libglib2.0-bin`) for trash,
and xdg-utils for opening the containing folder. Copying a path uses GPUI's own X11/Wayland
clipboard, so wl-clipboard/xclip are not dependencies. GPUI needs the
font/X11/Wayland/Vulkan shared libraries listed in the packaging script; verify the complete
dynamic dependency closure against a real executable before release.

Linux herdr-core 0.1.22: `https://releases.herdr.dev/core/0.1.22/herdr-core-linux-x86_64.tar.gz`,
SHA-256 `3054ec3992ce80c5715d721caa9dcefa6056721d15dc113f4750afce763ba5df` (listed in that
release's `manifest.json`); the extracted static-PIE `herdr-core` is
`b8a6ed378e1c8be04452aa23cf12ddec87f1479627d6b4f9ed7ab65abe8f619f` and reports `hc 0.1.22`.
It ships one executable; the packager installs it as both `herdr-core` and `hc`.

**Tests must never find a herdr-core the person installed.** Anything that can start a core
(`cargo test`, `herdr-app check`, a test window) needs `HERDR_CORE_DIRS` pointing at the vendored
core and its own `XDG_STATE_HOME`; otherwise it falls back to `~/.local/bin` and writes state
under `~/.local/state/herdr-core/<session>` (both happened once in M06 and were cleaned up).

Given a reviewed executable and its LICENSE/THIRD-PARTY-NOTICES
inside `.tools/vendor-core-linux/0.1.22`, stage packages with:

```sh
python3 scripts/package-linux.py --core-dir .tools/vendor-core-linux/0.1.22 --core-sha256 REVIEWED_EXECUTABLE_SHA256
```

Package right after `build-linux.sh`, before `test-linux.sh` (as ci-linux.yml does): `cargo test
--release` re-links `target/linux/x86_64-unknown-linux-gnu/release/herdr-app` with the
dev-dependency features (gpui `test-support`), and the packager's default `--app` is that path.
The manifest's `files["herdr-rea"]` must equal the sha256 `build-linux.sh` wrote to
`docs/evidence/m06/linux-binary.log`.

The supplied checksum must be independently reviewed; matching a caller-supplied hash alone
does not establish upstream authenticity. The packager checks ELF x86-64 headers, refuses existing
output artifacts, and creates a genuine .deb through dpkg-deb plus a portable tar.gz, manifest and
SHA256SUMS. It never installs or publishes. Install/uninstall in a clean disposable Ubuntu profile
is still required, as are signed-release policy and native DPI/input tests. ARM64 remains unbuilt.
