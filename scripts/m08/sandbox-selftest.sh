#!/usr/bin/env bash
# HERDR REA M08 S0: self-test of scripts/m08-sandbox.sh (run it as `scripts/m08-sandbox.sh self-test [run]`).
# 1. The guards refuse: HC_SESSION ''/default/herdr-rea/herdr-rea-web/other, a sandbox root outside
#    .tools/m08, a core outside the checkout, names over the socket budget, a device (runtime) or
#    core socket folder symlinked away, a config.toml socket outside the device; inherited HC_SESSION,
#    HC_SOCKET and DBUS_SESSION_BUS_ADDRESS never reach a device command.
# 2. One sandbox core starts, runs a terminal (so the holder socket exists too), and every socket
#    it listens on is inside the device; then it stops and leaves no process behind.
# 3. /run/user/<uid>/herdr-core/default.sock, default.holder.*.sock and every other entry there
#    (inode, mtime, ctime) and the person's core state folder names are the same before and after.
# Evidence: <sandbox root>/<run>/selftest.json. Exit 0 only when every check passes.
set -uo pipefail
ROOT=$(cd "$(dirname "$(realpath -e "${BASH_SOURCE[0]}")")/../.." && pwd -P)
SBX=$ROOT/scripts/m08-sandbox.sh
run=${1:-st}
SB=$(realpath -m "${M08_SANDBOX_ROOT:-$ROOT/.tools/m08/sb}")
UID_RUN=/run/user/$(id -u)
results=()
pass=0; fail=0
ok()  { pass=$((pass + 1)); results+=("PASS $1"); echo "PASS  $1"; }
bad() { fail=$((fail + 1)); results+=("FAIL $1"); echo "FAIL  $1${2:+ :: $2}"; }
check() { local name=$1; shift; if "$@"; then ok "$name"; else bad "$name"; fi; }
refused() {
  local name=$1 out rc; shift
  out=$("$@" 2>&1); rc=$?
  if (( rc != 0 )) && [[ $out == *REFUSED* ]]; then ok "refuses: $name"; else bad "refuses: $name" "rc=$rc out=${out:0:200}"; fi
}

bash "$SBX" destroy "$run" >/dev/null 2>&1 || true
mkdir -p "$SB/$run"
E=$SB/$run/evidence; mkdir -p "$E"
bash "$SBX" snapshot > "$E/snapshot-before.json"

echo "== guards"
for s in '' default herdr-rea herdr-rea-web rea-m07-x; do refused "HC_SESSION='$s'" bash "$SBX" __guard-session "$s"; done
refused "sandbox root outside .tools/m08" env M08_SANDBOX_ROOT="$ROOT/.tools/m08-outside" bash "$SBX" env "$run" d1
[[ -e $ROOT/.tools/m08-outside ]] && bad "no folder created for a refused sandbox root" || ok "no folder created for a refused sandbox root"
refused "core outside the checkout (~/.local/bin/herdr-core)" env REA_CORE="$HOME/.local/bin/herdr-core" bash "$SBX" env "$run" d1
refused "names over the 107-byte socket budget" bash "$SBX" env abcdefghijkl abcdefgh
refused "bad device name" bash "$SBX" env "$run" ../x
bash "$SBX" env "$run" n1 >/dev/null && mkdir -p "$SB/$run/outside" && rm -rf "$SB/$run/n1" && ln -s "$SB/$run/outside" "$SB/$run/n1"
refused "device/runtime folder symlinked out of the sandbox" bash "$SBX" env "$run" n1
bash "$SBX" env "$run" n3 >/dev/null && mkdir -p "$SB/$run/outside/hc" && ln -s "$SB/$run/outside/hc" "$SB/$run/n3/herdr-core"
refused "core socket folder symlinked out of the device" bash "$SBX" env "$run" n3
bash "$SBX" env "$run" n2 >/dev/null && mkdir -p "$SB/$run/n2/config/herdr-core" \
  && printf 'socket = "%s/herdr-core/escape.sock"\n' "$UID_RUN" > "$SB/$run/n2/config/herdr-core/config.toml"
refused "config.toml socket outside the device" bash "$SBX" env "$run" n2
rm -rf "$SB/$run/n1" "$SB/$run/n2" "$SB/$run/n3" "$SB/$run/outside"
got=$(HC_SESSION=default HC_SOCKET="$UID_RUN/herdr-core/default.sock" HC_INSTALL_DIR="$HOME/.local/bin" \
  DBUS_SESSION_BUS_ADDRESS="unix:path=$UID_RUN/bus" CLAUDECODE=1 \
  bash "$SBX" exec "$run" d1 sh -c 'printf "%s|%s|%s|%s|%s|%s" "$HC_SESSION" "${HC_SOCKET-unset}" "${HC_INSTALL_DIR-unset}" "${DBUS_SESSION_BUS_ADDRESS-unset}" "${CLAUDECODE-unset}" "$(command -v hc)"')
check "inherited HC_SESSION/HC_SOCKET/HC_INSTALL_DIR/DBUS/CLAUDECODE replaced (got $got)" \
  test "$got" = "rea-m08-$run-d1|unset|unset|unset|unset|$SB/$run/d1/bin/hc"
json=$(bash "$SBX" env "$run" d1 --json)
check "env --json gives the device runtime folder" python3 -I -c 'import json,sys; e=json.loads(sys.argv[1])["env"]; sys.exit(0 if e["XDG_RUNTIME_DIR"]==sys.argv[2] and e["HC_SESSION"]==sys.argv[3] else 1)' "$json" "$SB/$run/d1" "rea-m08-$run-d1"

echo "== one sandbox core up"
if bash "$SBX" core-start "$run" d1 > "$E/core-start.json" 2> "$E/core-start.err"; then ok "core-start (sockets confined)"; else bad "core-start" "$(cat "$E/core-start.err")"; fi
bash "$SBX" hc "$run" d1 run --json --bg --no-parent --name selftest -- sleep 120 > "$E/run.json" 2>&1
check "a terminal runs in the sandbox core" grep -q '"state":"live"' "$E/run.json"
sleep 0.5
bash "$SBX" verify "$run" d1 > "$E/verify-up.json"; vrc=$?
check "verify: every listening socket inside the device" test "$vrc" = 0
check "main and holder sockets both listen inside the device" python3 -I -c '
import json, sys
v = json.load(open(sys.argv[1])); s = sys.argv[2]
paths = [u["path"] for u in v["unix_listen"] if u["inside"]]
main = [p for p in paths if p.endswith("/" + s + ".sock")]
hold = [p for p in paths if "/" + s + ".holder." in p]
sys.exit(0 if main and hold and all(u["inside"] for u in v["unix_listen"]) else 1)' "$E/verify-up.json" "rea-m08-$run-d1"
bash "$SBX" snapshot > "$E/snapshot-up.json"

# Informational: is core.id per state folder (two devices on one host differ) or per host?
bash "$SBX" core-start "$run" d2 > "$E/core-start-d2.json" 2>/dev/null
bash "$SBX" core-stop "$run" d2 > "$E/core-stop-d2.json" 2>&1 || bad "core-stop d2"

echo "== core down"
if bash "$SBX" core-stop "$run" d1 > "$E/core-stop.json" 2>&1; then ok "core-stop (no core process left)"; else bad "core-stop" "$(cat "$E/core-stop.json")"; fi
left=$(bash "$SBX" ps "$run" d1; bash "$SBX" ps "$run" d2)
check "no process of the run's devices left (terminal included)" test -z "$left"
check "no socket file left in the device runtime folder" test -z "$(find "$SB/$run/d1" "$SB/$run/d2" -type s 2>/dev/null)"
bash "$SBX" snapshot > "$E/snapshot-after.json"

echo "== the person's sockets"
python3 -I - "$E" "$run" > "$E/compare.json" <<'PY'
import json, sys
E, run = sys.argv[1], sys.argv[2]
b, u, a = (json.load(open(f"{E}/snapshot-{n}.json")) for n in ("before", "up", "after"))
keys = ("strict", "person_core_runtime", "person_core_state")
same = {k: b[k] == a[k] == u[k] for k in keys}
start = lambda n: json.loads(open(f"{E}/{n}").read().splitlines()[0])
ids = []
for n in ("core-start.json", "core-start-d2.json"):
    try: ids.append(start(n)["core"]["id"])
    except Exception: ids.append(None)
print(json.dumps({"same": same, "strict_before": b["strict"], "strict_after": a["strict"],
                  "info_changed": [x["path"] for x in a["info"] if x not in b["info"]],
                  "core_ids": ids, "core_id_distinct_per_device": len(set(ids)) == 2 and None not in ids}))
PY
for k in strict person_core_runtime person_core_state; do
  check "unchanged: $k" python3 -I -c 'import json,sys; sys.exit(0 if json.load(open(sys.argv[1]))["same"][sys.argv[2]] else 1)' "$E/compare.json" "$k"
done
check "default.sock present and compared" python3 -I -c 'import json,sys; s=json.load(open(sys.argv[1]))["strict_before"]; sys.exit(0 if any(x["path"].endswith("/default.sock") for x in s) else 1)' "$E/compare.json"

python3 -I - "$E" "$pass" "$fail" "${results[@]}" > "$SB/$run/selftest.json" <<'PY'
import json, sys
E, p, f, res = sys.argv[1], int(sys.argv[2]), int(sys.argv[3]), sys.argv[4:]
cmp = json.load(open(E + "/compare.json"))
print(json.dumps({"pass": p, "fail": f, "results": res, "compare": cmp,
                  "verify_up": json.load(open(E + "/verify-up.json"))}, indent=1))
PY
echo "self-test: $pass passed, $fail failed; evidence $SB/$run/selftest.json"
(( fail == 0 ))
