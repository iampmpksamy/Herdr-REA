# S19 security pass: shared runner. step <name> <cmd...>: logs to $LOGS/<name>.log, one JSON line per
# step in $STEPS (start, end, rc). Sandbox root <repo>/.tools/m08/s19s (see the report: the
# s19-<part> naming does not fit the 107-byte core socket path with the suites' fixed run names).
R=$HOME/herdr-rea-linux/app
REG=<scratchpad>/s19sec
LOGS=${LOGS:-$REG/logs}; OUT=${OUT:-$REG/out}
mkdir -p "$LOGS" "$OUT"
export RUSTUP_TOOLCHAIN=1.95.0 CARGO_INCREMENTAL=0
export M08_SANDBOX_ROOT=$R/.tools/m08/s19s
SB=$M08_SANDBOX_ROOT
B=$SB/bin
STEPS=${STEPS:-$REG/steps.jsonl}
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
homessh() { stat -c '%n inode=%i size=%s mtime=%Y' "$HOME/.ssh" "$HOME/.ssh/known_hosts" "$HOME/.ssh/config" 2>&1; }
