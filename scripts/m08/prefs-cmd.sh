#!/usr/bin/env bash
# HERDR REA M08 (S12): REA_PREFS_CMD for web/e2e/m08-prefs.spec.ts. A sandbox desktop device
# (<run>/dp: its own core and a default-feature connector, file key store) whose app home holds the
# settings.json the shared preferences are applied to. The connector runs with a throwaway HOME and
# SHELL=/bin/bash (its login-shell agent check never reads the person's shell files).
#
#   prefs-cmd.sh pair <code> <name>     start the device core and pair (prints the connector's JSON);
#                                       a settings.json with the desktop's defaults is written first
#                                       when there is none (what the desktop writes at its first
#                                       start: the connector never creates it, S12 review round 3)
#   prefs-cmd.sh policy <key=value>...  the connector's `policy set` (sync.prefs=true sync.theme=true ...)
#   prefs-cmd.sh settings               settings.json as one JSON line ({} when there is none)
#   prefs-cmd.sh write <json>           replace settings.json (an edit made on this desktop)
#   prefs-cmd.sh status                 the connector's status --json
#   prefs-cmd.sh stop                   stop the connector and the device core
#
# Environment: M08_SANDBOX_ROOT (required, inside <repo>/.tools/m08), REA_RUN (sandbox run of the
# Hub, default w1), REA_PORT (its loopback port, default 18931), REA_PREFS_CONNECTOR (a connector
# binary; default REA_PAIR_CONNECTOR, else <repo>/connector/target/debug/herdr-rea-connector).
# web/e2e/run-m08.sh sets REA_PREFS_CMD to this script when REA_PREFS_CONNECTOR or
# REA_PAIR_CONNECTOR is set.
set -euo pipefail
R=$(cd "$(dirname "$(realpath -e "${BASH_SOURCE[0]}")")/../.." && pwd -P)
: "${M08_SANDBOX_ROOT:?M08_SANDBOX_ROOT (inside $R/.tools/m08) is required}"
export M08_SANDBOX_ROOT
RUN=${REA_RUN:-w1}
PORT=${REA_PORT:-18931}
BIN=${REA_PREFS_CONNECTOR:-${REA_PAIR_CONNECTOR:-$R/connector/target/debug/herdr-rea-connector}}
SB=$R/scripts/m08-sandbox.sh
D=$M08_SANDBOX_ROOT/$RUN/dp
UH=$M08_SANDBOX_ROOT/$RUN/dp-userhome
AH=$D/apphome
conn() {
  [[ -x $BIN ]] || { echo "prefs-cmd: no connector binary at '$BIN'" >&2; exit 2; }
  mkdir -p "$AH" "$UH"
  "$SB" exec "$RUN" dp env HOME="$UH" SHELL=/bin/bash "$BIN" --home "$AH" --json "$@"
}
case "${1:-}" in
  pair)
    "$SB" core-status "$RUN" dp > /dev/null 2>&1 || "$SB" core-start "$RUN" dp > /dev/null
    mkdir -p "$AH"
    # The desktop's Person::default() as src/settings.rs load_person writes it.
    [[ -f $AH/settings.json ]] || printf '{\n  "zoom": 1.0,\n  "sounds": {\n    "enabled": true\n  },\n  "font_ligatures": false,\n  "terminal_line_height": 1.0,\n  "terminal_cell_width": 1.0,\n  "terminal_scroll_speed": 1.0,\n  "minimum_contrast": 1.0\n}\n' > "$AH/settings.json"
    conn pair --hub "http://127.0.0.1:$PORT" --code "$2" --name "$3" --key-store file --allow-insecure-loopback | tail -1
    ;;
  policy) shift; conn policy set "$@" | tail -1 ;;
  settings)
    if [[ -f $AH/settings.json ]]; then python3 -c 'import json,sys; print(json.dumps(json.load(open(sys.argv[1]))))' "$AH/settings.json"; else echo '{}'; fi
    ;;
  write) mkdir -p "$AH"; printf '%s\n' "$2" > "$AH/settings.json.tmp" && mv "$AH/settings.json.tmp" "$AH/settings.json" ;;
  status) conn status | tail -1 ;;
  stop)
    [[ -x $BIN ]] && conn stop > /dev/null 2>&1 || true
    "$SB" core-stop "$RUN" dp > /dev/null 2>&1 || true
    ;;
  *) sed -n 2,21p "$0"; exit 2 ;;
esac
