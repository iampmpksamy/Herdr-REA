#!/usr/bin/env bash
# HERDR REA M06: no sudo, package installs, downloads of tools, or publication.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/rea-env.sh
mkdir -p docs/evidence/m06
{
  date -u +'%Y-%m-%dT%H:%M:%SZ'
  uname -srm
  rustc --version
  cargo --version
  "$ZIG" version
  clang --version | head -n 1
  git rev-parse HEAD
  git ls-tree HEAD vendor/ghostty
  sha256sum Cargo.lock
} > docs/evidence/m06/linux-build-inputs.log
# Do not mark this as an upstream self-updating release.
unset HERDR_APP_RELEASE
cargo build --locked --release --target x86_64-unknown-linux-gnu 2>&1 | tee docs/evidence/m06/linux-build.log
file "$CARGO_TARGET_DIR/x86_64-unknown-linux-gnu/release/herdr-app" | tee docs/evidence/m06/linux-binary.log
sha256sum "$CARGO_TARGET_DIR/x86_64-unknown-linux-gnu/release/herdr-app" >> docs/evidence/m06/linux-binary.log
