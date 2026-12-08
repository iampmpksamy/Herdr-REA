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
# The same 5 upstream headless GPUI layout tests that ci-windows allow-lists also fail here
# (find bar x3, popup edge x2; docs/MILESTONE-03-TEST-REPORT.md). They are reported, not hidden:
# the job fails on any OTHER failure, on a build failure, and if the summary is missing.
# `cargo test --release` re-links $CARGO_TARGET_DIR/x86_64-unknown-linux-gnu/release/herdr-app with
# the dev-dependency features (gpui test-support, gpui-shell render-test-support): package with
# scripts/package-linux.py BEFORE this script (as the desktop-linux job of ci.yml does), or pass --app a copy taken
# right after build-linux.sh (M08 S19 review).
log=docs/evidence/m06/linux-rust-tests.log
set +e
cargo test --locked --release --target x86_64-unknown-linux-gnu --no-fail-fast 2>&1 | tee "$log"
rc=${PIPESTATUS[0]}
set -e
grep -E '^test result' "$log" || { echo "No test summary: the build or the test run failed (exit $rc)."; exit 1; }
failed=$(grep -E ' \.\.\. FAILED$' "$log" | sed 's/^test //; s/ \.\.\. FAILED$//' | sort || true)
known=$(printf '%s\n' \
  terminal::tests::each_terminal_keeps_its_find_bar_inside_its_own_pane \
  terminal::tests::find_bar_chevrons_step_older_up_and_newer_down \
  terminal::tests::shipped_find_binding_opens_search_but_ctrl_f_reaches_the_program \
  window::tests::fitted_popups_use_their_rendered_size_at_the_window_edge \
  window::tests::popup_at_right_edge_snaps_inside | sort)
new=$(comm -23 <(echo "$failed") <(echo "$known") | sed '/^$/d')
if [ -n "$new" ]; then echo "New failures:"; echo "$new"; exit 1; fi
if [ "$rc" -ne 0 ] && [ -z "$failed" ]; then echo "cargo test failed (exit $rc) without a known test failure."; exit 1; fi
echo "Known upstream headless failures (if any): $(echo "$failed" | sed '/^$/d' | wc -l) of 5 allow-listed."
