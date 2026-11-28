#!/usr/bin/env bash
# HERDR REA M08 (S16, committed in the S11 review): REA_PAIR_CMD for web/e2e/m08-pair.spec.ts. A
# connector in sandbox device <run>/dv enters a pairing code; it runs with a throwaway HOME and
# SHELL=/bin/bash (its login-shell agent check never reads the person's shell files).
#
#   pair-cmd.sh <code> <device name>   pair; prints the connector's JSON (last line)
#   pair-cmd.sh stop                   stop that connector
#
# Environment: M08_SANDBOX_ROOT (required, inside <repo>/.tools/m08), REA_RUN (default w1),
# REA_PORT (default 18931), REA_PAIR_CONNECTOR (a connector binary; default
# <repo>/connector/target/debug/herdr-rea-connector). The device core is not needed for pairing
# (start it with `scripts/m08-sandbox.sh core-start <run> dv` for the connector to go online).
# web/e2e/run-m08.sh sets REA_PAIR_CMD to this script when REA_PAIR_CONNECTOR is set.
set -euo pipefail
R=$(cd "$(dirname "$(realpath -e "${BASH_SOURCE[0]}")")/../.." && pwd -P)
: "${M08_SANDBOX_ROOT:?M08_SANDBOX_ROOT (inside $R/.tools/m08) is required}"
export M08_SANDBOX_ROOT
RUN=${REA_RUN:-w1}
PORT=${REA_PORT:-18931}
BIN=${REA_PAIR_CONNECTOR:-$R/connector/target/debug/herdr-rea-connector}
UH=$M08_SANDBOX_ROOT/$RUN/dv-userhome
[[ -x $BIN ]] || { echo "pair-cmd: no connector binary at '$BIN'" >&2; exit 2; }
mkdir -p "$UH"
conn() { "$R/scripts/m08-sandbox.sh" exec "$RUN" dv env HOME="$UH" SHELL=/bin/bash "$BIN" --json "$@"; }
case "${1:-}" in
  stop) conn stop > /dev/null 2>&1 || true ;;
  ''|-h|--help) sed -n 2,15p "$0"; exit 2 ;;
  *) conn pair --hub "http://127.0.0.1:$PORT" --code "$1" --name "$2" --key-store file --allow-insecure-loopback ;;
esac
