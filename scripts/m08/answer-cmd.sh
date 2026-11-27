#!/usr/bin/env bash
# HERDR REA M08 (S11): REA_ANSWER_CMD for web/e2e/m08-answer.spec.ts. A sandbox desktop device
# (<run>/da: its own core and a connector built with the cargo feature `test-adapters`, which holds
# only the fake agent's verified adapter; release builds hold none) and the fake agent
# (scripts/m08/fake-agent.mjs). The connector runs with a throwaway HOME and SHELL=/bin/bash, so its
# login-shell agent check never reads the person's shell files.
#
#   answer-cmd.sh pair <code> <name>   start the device core, pair (file key store), allow control and answers
#   answer-cmd.sh agent <log> <ctl>    start the fake agent in that core; prints {address, core_id}
#   answer-cmd.sh stop                 stop the connector and the device core
#
# Environment: M08_SANDBOX_ROOT (required, inside <repo>/.tools/m08), REA_RUN (sandbox run of the
# Hub, default w1), REA_PORT (its loopback port, default 18931), REA_ANSWER_CONNECTOR (the
# test-adapters connector binary; build it with
#   cd connector && cargo build --features test-adapters
# and copy target/debug/herdr-rea-connector somewhere outside target/, since the next default build
# replaces it). web/e2e/run-m08.sh sets REA_ANSWER_CMD to this script when REA_ANSWER_CONNECTOR is set.
set -euo pipefail
R=$(cd "$(dirname "$(realpath -e "${BASH_SOURCE[0]}")")/../.." && pwd -P)
: "${M08_SANDBOX_ROOT:?M08_SANDBOX_ROOT (inside $R/.tools/m08) is required}"
export M08_SANDBOX_ROOT
RUN=${REA_RUN:-w1}
PORT=${REA_PORT:-18931}
BIN=${REA_ANSWER_CONNECTOR:-}
SB=$R/scripts/m08-sandbox.sh
D=$M08_SANDBOX_ROOT/$RUN/da
UH=$M08_SANDBOX_ROOT/$RUN/da-userhome
conn() {
  [[ -x $BIN ]] || { echo "answer-cmd: REA_ANSWER_CONNECTOR is not an executable test-adapters connector: '$BIN'" >&2; exit 2; }
  mkdir -p "$D/apphome" "$UH"
  "$SB" exec "$RUN" da env HOME="$UH" SHELL=/bin/bash "$BIN" --home "$D/apphome" --json "$@"
}
case "${1:-}" in
  pair)
    "$SB" core-status "$RUN" da > /dev/null 2>&1 || "$SB" core-start "$RUN" da > /dev/null
    conn pair --hub "http://127.0.0.1:$PORT" --code "$2" --name "$3" --key-store file --allow-insecure-loopback | tail -1
    conn policy set capabilities.control=true capabilities.agent_answer=true > /dev/null
    ;;
  agent)
    "$SB" hc "$RUN" da run --bg --json --name "ans$RANDOM" -- "$(command -v node)" "$R/scripts/m08/fake-agent.mjs" --app rea-fake-agent --log "$2" --ctl "$3" | tail -1 > "$D/agent.json"
    core=$("$SB" hc "$RUN" da server status --json | tail -1 | python3 -c 'import json,sys; print(json.load(sys.stdin)["core"]["id"])')
    python3 -c 'import json,sys; a=json.load(open(sys.argv[1])); print(json.dumps({"address": a["address"], "core_id": sys.argv[2]}))' "$D/agent.json" "$core"
    ;;
  stop)
    [[ -x $BIN ]] && conn stop > /dev/null 2>&1 || true
    "$SB" core-stop "$RUN" da > /dev/null 2>&1 || true
    ;;
  *) sed -n 2,19p "$0"; exit 2 ;;
esac
