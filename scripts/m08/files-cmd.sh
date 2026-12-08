#!/usr/bin/env bash
# HERDR REA M08 (S14): REA_FILES_CMD for web/e2e/m08-files.spec.ts. A sandbox desktop device
# (<run>/df: its own core and a default-feature connector, file key store) with one shared folder
# that is a git repository (<sandbox>/<run>/df-roots/work, its own identity, no hooks, no signing)
# and a folder outside it. The connector runs with a throwaway HOME and SHELL=/bin/bash.
#
#   files-cmd.sh pair <code> <name>     make the folders, start the device core and pair (prints
#                                       the connector's JSON)
#   files-cmd.sh policy <key=value>...  the connector's `policy set`
#   files-cmd.sh path                   the shared folder (JSON: {work, outside})
#   files-cmd.sh git <args>...          git in the shared folder (read: log, rev-list, status)
#   files-cmd.sh trash                  names in the device's trash (JSON list)
#   files-cmd.sh status                 the connector's status --json
#   files-cmd.sh stop                   stop the connector and the device core, remove the folders
#
# Environment: M08_SANDBOX_ROOT (required, inside <repo>/.tools/m08), REA_RUN (sandbox run of the
# Hub, default w1), REA_PORT (its loopback port, default 18931), REA_FILES_CONNECTOR (a connector
# binary; default REA_PAIR_CONNECTOR, else <repo>/connector/target/debug/optermix-connector).
# web/e2e/run-m08.sh sets REA_FILES_CMD to this script when REA_FILES_CONNECTOR or
# REA_PAIR_CONNECTOR is set.
set -euo pipefail
R=$(cd "$(dirname "$(realpath -e "${BASH_SOURCE[0]}")")/../.." && pwd -P)
: "${M08_SANDBOX_ROOT:?M08_SANDBOX_ROOT (inside $R/.tools/m08) is required}"
# M09: the M09 slices keep their sandboxes in .tools/m09/<slice>, as scripts/m08-sandbox.sh allows.
case "$(realpath -m "$M08_SANDBOX_ROOT")/" in "$R/.tools/m08/"*|"$R/.tools/m09/"*) ;; *) echo "files-cmd: M08_SANDBOX_ROOT must be inside $R/.tools/m08 or $R/.tools/m09" >&2; exit 2 ;; esac
export M08_SANDBOX_ROOT
RUN=${REA_RUN:-w1}
PORT=${REA_PORT:-18931}
BIN=${REA_FILES_CONNECTOR:-${REA_PAIR_CONNECTOR:-$R/connector/target/debug/optermix-connector}}
SB=$R/scripts/m08-sandbox.sh
D=$M08_SANDBOX_ROOT/$RUN/df
UH=$M08_SANDBOX_ROOT/$RUN/df-userhome
AH=$D/apphome
FR=$M08_SANDBOX_ROOT/$RUN/df-roots
WORK=$FR/work
OUTSIDE=$FR/outside
conn() {
  [[ -x $BIN ]] || { echo "files-cmd: no connector binary at '$BIN'" >&2; exit 2; }
  mkdir -p "$AH" "$UH"
  "$SB" exec "$RUN" df env HOME="$UH" SHELL=/bin/bash "$BIN" --home "$AH" --json "$@"
}
g() { GIT_CONFIG_NOSYSTEM=1 git -C "$WORK" "$@"; }
case "${1:-}" in
  pair)
    "$SB" core-status "$RUN" df > /dev/null 2>&1 || "$SB" core-start "$RUN" df > /dev/null
    rm -rf "$FR"; mkdir -p "$WORK" "$OUTSIDE"
    printf 'SECRET\n' > "$OUTSIDE/secret"
    g init -q -b main
    g config user.name S14; g config user.email s14@example.invalid; g config commit.gpgsign false; g config core.hooksPath /dev/null
    printf '# work\n' > "$WORK/readme.md"
    g add readme.md; g commit -q -m first
    printf 'notes\n' > "$WORK/notes.txt"
    ln -s "$OUTSIDE" "$WORK/out"
    conn pair --hub "http://127.0.0.1:$PORT" --code "$2" --name "$3" --key-store file --allow-insecure-loopback | tail -1
    ;;
  policy) shift; conn policy set "$@" | tail -1 ;;
  path) printf '{"work":"%s","outside":"%s"}\n' "$WORK" "$OUTSIDE" ;;
  git) shift; g "$@" ;;
  trash)
    T=$("$SB" env "$RUN" df --json | python3 -c 'import json,sys; print(json.load(sys.stdin)["env"]["XDG_DATA_HOME"])')/Trash/files
    python3 -c 'import json,os,sys; d=sys.argv[1]; print(json.dumps(sorted(os.listdir(d)) if os.path.isdir(d) else []))' "$T"
    ;;
  status) conn status | tail -1 ;;
  stop)
    [[ -x $BIN ]] && conn stop > /dev/null 2>&1 || true
    "$SB" core-stop "$RUN" df > /dev/null 2>&1 || true
    rm -rf "$FR"
    ;;
  *) sed -n 2,21p "$0"; exit 2 ;;
esac
