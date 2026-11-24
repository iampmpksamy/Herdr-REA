#!/usr/bin/env bash
# HERDR REA M06: validate, never install or modify the host. Source this file.
rea_environment() {
  local root
  root=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd) || return 1
  [[ $(uname -s) == Linux && $(uname -m) == x86_64 ]] || {
    echo 'BLOCKED: this build requires native Linux x86-64.' >&2; return 1;
  }
  export RUSTUP_TOOLCHAIN=1.95.0
  export ZIG=${ZIG:-zig}
  [[ $(rustc --version) == 'rustc 1.95.0 '* ]] || { echo 'BLOCKED: Rust 1.95.0 required.' >&2; return 1; }
  [[ $("$ZIG" version) == 0.16.0 ]] || { echo 'BLOCKED: Zig 0.16.0 required.' >&2; return 1; }
  local tool
  for tool in cc c++ clang pkg-config git python3; do
    command -v "$tool" >/dev/null || { echo "BLOCKED: missing $tool" >&2; return 1; }
  done
  pkg-config --exists xcb xkbcommon xkbcommon-x11 wayland-client fontconfig freetype2 vulkan || {
    echo 'BLOCKED: missing Linux development libraries; see docs/LINUX-BUILD-REQUIREMENTS.md.' >&2; return 1;
  }
  [[ -s $root/vendor/ghostty/build.zig ]] || { echo 'BLOCKED: initialize pinned Ghostty submodule.' >&2; return 1; }
  # All caches, logs and temporary build files are kept inside the checkout.
  export CARGO_TARGET_DIR=${CARGO_TARGET_DIR:-$root/target/linux}
  export CARGO_HOME="$root/.tools/cargo-linux"
  export ZIG_GLOBAL_CACHE_DIR="$root/.tools/zig-cache-linux"
  export TMPDIR="$root/.tools/tmp-linux"
  python3 - "$root" "$CARGO_TARGET_DIR" "$CARGO_HOME" "$ZIG_GLOBAL_CACHE_DIR" "$TMPDIR" <<'PY'
from pathlib import Path
import sys
root = Path(sys.argv[1]).resolve()
for path in sys.argv[2:]:
    Path(path).resolve().relative_to(root)
PY
  [[ $? == 0 ]] || { echo 'BLOCKED: generated directories must stay inside the checkout.' >&2; return 1; }
  mkdir -p "$CARGO_TARGET_DIR" "$CARGO_HOME" "$ZIG_GLOBAL_CACHE_DIR" "$TMPDIR"
}
rea_environment
