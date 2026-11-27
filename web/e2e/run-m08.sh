#!/usr/bin/env bash
# HERDR REA M08 (S16): run the web's browser tests against a sandbox Hub that is already up
# (scripts/m08-sandbox.sh hub-start <run> <port>, REA_GW_WEB=<repo>/web/dist/web/browser,
# REA_HUB_CONNECTORS=1). Run it through scripts/heavy.sh, alone, with one worker:
#   HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 3000 bash web/e2e/run-m08.sh <run> <port> [project] [spec...]
# Optional (each spec skips without it):
#   REA_PAIR_CONNECTOR=<connector binary>: m08-pair pairs it through scripts/m08/pair-cmd.sh
#     (or REA_PAIR_CMD=<script code name>);
#   REA_ANSWER_CONNECTOR=<connector built with --features test-adapters>: m08-answer pairs it and runs
#     the fake agent through scripts/m08/answer-cmd.sh (or REA_ANSWER_CMD=<script pair|agent|stop ...>);
#   REA_PREFS_CONNECTOR=<connector binary> (default: REA_PAIR_CONNECTOR): m08-prefs pairs a desktop
#     device through scripts/m08/prefs-cmd.sh and reads its settings.json (or REA_PREFS_CMD=<script>).
# Start the sandbox Hub with SHELL=<repo>/scripts/m08/neutral-shell.sh so no shell files of the person
# are read. Default specs: m08-sync m08-lease m08-inbox m08-answer m08-pair m08-prefs m08-mobile workspace.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$(cd .. && pwd)
run=${1:?run}; port=${2:?port}; project=${3:-chrome}; shift 3 || shift $#
SB=${M08_SANDBOX_ROOT:-$ROOT/.tools/m08/sb}
H=$SB/$run/hub/hub
[[ -f $H/data/setup-token || -f $H/data/gateway.db ]] || { echo "no sandbox Hub at $H" >&2; exit 2; }
export REA_BASE=http://127.0.0.1:$port
export REA_SETUP_TOKEN_FILE=$H/data/setup-token
export REA_WORKSPACE=$H/ws
export REA_SHOTS=${REA_SHOTS:-$ROOT/docs/evidence/m08/shots}
export REA_PW_JSON=${REA_PW_JSON:-$ROOT/.tools/m08/s16/playwright-$project.json}
export M08_SANDBOX_ROOT=$SB REA_RUN=$run REA_PORT=$port
[[ -n ${REA_PAIR_CMD:-} || -z ${REA_PAIR_CONNECTOR:-} ]] || export REA_PAIR_CMD=$ROOT/scripts/m08/pair-cmd.sh
[[ -n ${REA_ANSWER_CMD:-} || -z ${REA_ANSWER_CONNECTOR:-} ]] || export REA_ANSWER_CMD=$ROOT/scripts/m08/answer-cmd.sh
[[ -n ${REA_PREFS_CMD:-} || -z ${REA_PREFS_CONNECTOR:-${REA_PAIR_CONNECTOR:-}} ]] || export REA_PREFS_CMD=$ROOT/scripts/m08/prefs-cmd.sh
mkdir -p "$REA_SHOTS" "$(dirname "$REA_PW_JSON")"
specs=("$@")
[[ ${#specs[@]} -gt 0 ]] || specs=(m08-sync m08-lease m08-inbox m08-answer m08-pair m08-prefs m08-mobile workspace)
exec npx playwright test -c e2e --project="$project" --workers=1 "${specs[@]}"
