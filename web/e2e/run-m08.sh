#!/usr/bin/env bash
# HERDR REA M08 (S16): run the web's browser tests against a sandbox Hub that is already up
# (scripts/m08-sandbox.sh hub-start <run> <port>, REA_GW_WEB=<repo>/web/dist/web/browser,
# REA_HUB_CONNECTORS=1). Run it through scripts/heavy.sh, alone, with one worker:
#   HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 3000 bash web/e2e/run-m08.sh <run> <port> [project] [spec...]
# Optional: REA_PAIR_CMD=<script code name> (a sandbox connector for m08-pair).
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
mkdir -p "$REA_SHOTS" "$(dirname "$REA_PW_JSON")"
specs=("$@")
[[ ${#specs[@]} -gt 0 ]] || specs=(m08-sync m08-lease m08-inbox m08-pair m08-mobile workspace)
exec npx playwright test -c e2e --project="$project" --workers=1 "${specs[@]}"
