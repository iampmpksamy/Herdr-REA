# S19 security review round: shared runner. step <name> <cmd...>: logs to $LOGS/<name>.log, one JSON
# line per step in $STEPS (start, end, rc). Sandbox root <repo>/.tools/m08/s19s (the s19-<part>
# naming does not fit the 107-byte core socket path with the suites' fixed run names).
R=$HOME/herdr-rea-linux/app
REG=$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)
LOGS=$REG/logs; OUT=$REG/out; STEPS=$REG/steps.jsonl
mkdir -p "$LOGS" "$OUT"
export RUSTUP_TOOLCHAIN=1.95.0 CARGO_INCREMENTAL=0
export M08_SANDBOX_ROOT=$R/.tools/m08/s19s
SB=$M08_SANDBOX_ROOT
SBX="bash $R/scripts/m08-sandbox.sh"
step() {
  local name=$1; shift
  local s; s=$(date -Is)
  local log="$LOGS/$name.log"; local n=1
  while [ -e "$log" ]; do n=$((n+1)); log="$LOGS/$name.$n.log"; done
  ( cd "$R" && "$@" ) > "$log" 2>&1
  local rc=$?
  printf '{"name":"%s","start":"%s","end":"%s","rc":%d,"log":"%s"}\n' "$name" "$s" "$(date -Is)" "$rc" "$(basename "$log")" >> "$STEPS"
  return $rc
}
histlines() { wc -l < "$HOME/.bash_history"; }  # a line count only, never the content
