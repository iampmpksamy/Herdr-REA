# Linux build requirements

Target: Ubuntu 24.04 LTS x86-64, Rust `x86_64-unknown-linux-gnu`. **Not yet built on Linux.**
Requirements are derived from the pinned source and upstream Linux CI, not a tested Ubuntu install.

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

The Ghostty directory contains source but has no independent Git metadata in this working copy;
running git inside it walks to the parent REA repository. The gitlink is the recorded pin, not
independent proof that every copied submodule file is pristine. A fresh recursive checkout and
clean Linux build must verify it; no submodule directory was replaced or rewritten here.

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
and xdg-utils for opening the containing folder. Clipboard requires wl-clipboard on Wayland or
xclip on X11; missing tools produce an error without a destructive fallback. GPUI needs the
font/X11/Wayland/Vulkan shared libraries listed in the packaging script; verify the complete
dynamic dependency closure against a real executable before release.

Linux herdr-core 0.1.22 must be sourced and checksum-reviewed separately. No Linux core hash is
invented from the Windows binary. Given a reviewed executable and its LICENSE/THIRD-PARTY-NOTICES
inside `.tools/vendor-core-linux/0.1.22`, stage packages with:

```sh
python3 scripts/package-linux.py --core-dir .tools/vendor-core-linux/0.1.22 --core-sha256 REVIEWED_EXECUTABLE_SHA256
```

The supplied checksum must be independently reviewed; matching a caller-supplied hash alone
does not establish upstream authenticity. The packager checks ELF x86-64 headers, refuses existing
output artifacts, and creates a genuine .deb through dpkg-deb plus a portable tar.gz, manifest and
SHA256SUMS. It never installs or publishes. Install/uninstall in a clean disposable Ubuntu profile
is still required, as are signed-release policy and native DPI/input tests. ARM64 remains unbuilt.
