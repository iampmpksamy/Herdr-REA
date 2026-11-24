#!/usr/bin/env bash
# HERDR REA M06: headless tests only; desktop tests require the isolated sandbox.
set -euo pipefail
cd "$(dirname "$0")/.."
source scripts/rea-env.sh
mkdir -p docs/evidence/m06 .tools/m06-test-home
export HERDR_APP_HOME="$PWD/.tools/m06-test-home"
export HC_SESSION=rea-m06-tests
export HERDR_TEST_TMPDIR="$PWD/.tools/test-tmp/m06"
export XDG_CONFIG_HOME="$PWD/.tools/m06-xdg/config"
export XDG_STATE_HOME="$PWD/.tools/m06-xdg/state"
export XDG_DATA_HOME="$PWD/.tools/m06-xdg/data"
export XDG_CACHE_HOME="$PWD/.tools/m06-xdg/cache"
export PYTHONDONTWRITEBYTECODE=1
# Tests that start a core use only the reviewed vendored Linux core (or none), never a
# herdr-core the person installed (~/.local/bin, /usr/local/bin): measured on a host with
# official Herdr, where a test otherwise started the person's core for its test session.
export HERDR_CORE_DIRS="${HERDR_CORE_DIRS:-$PWD/.tools/vendor-core-linux/0.1.22}"
# Code that runs `hc` by name (core_bin::path() falls back to plain "hc") resolves it through
# PATH, where ~/.local/bin may hold the person's official core: put the vendored one first.
if [[ -x $PWD/.tools/vendor-core-linux/0.1.22/herdr-core ]]; then
  mkdir -p .tools/test-core-bin
  ln -sf "$PWD/.tools/vendor-core-linux/0.1.22/herdr-core" .tools/test-core-bin/herdr-core
  ln -sf "$PWD/.tools/vendor-core-linux/0.1.22/herdr-core" .tools/test-core-bin/hc
  export PATH="$PWD/.tools/test-core-bin:$PATH"
fi
node --test scripts/delegate-plan.test.mjs 2>&1 | tee docs/evidence/m06/linux-mod-tests.log
python3 -m unittest discover -s scripts -p 'test_linux_files.py' -v 2>&1 | tee docs/evidence/m06/linux-files-tests.log
python3 -m unittest discover -s scripts -p 'test_linux_packaging.py' -v 2>&1 | tee docs/evidence/m06/linux-packaging-tests.log
# Unlike the earlier Windows CI, no known-failure allow-list applies on Linux.
cargo test --locked --release --target x86_64-unknown-linux-gnu --no-fail-fast 2>&1 | tee docs/evidence/m06/linux-rust-tests.log
