#!/usr/bin/env bash
# HERDR REA M08 S0: cutproxy in front of a real sandbox Hub (network-interruption demo).
#   scripts/heavy.sh 300 bash scripts/m08/cutproxy-demo.sh [run]     (the Hub runs only through heavy.sh)
# 1. hub-start <run> on a free loopback port (device 'hub', own core session rea-m08-<run>-hub);
# 2. cutproxy (CLI mode, control API) in front of it;
# 3. GET /api/v1/health through the proxy: passes; pause: a request is accepted but hangs;
#    resume: the same request completes with 200; cut while paused: the hanging request fails;
#    down: connection refused; up: 200 again on the same port;
# 4. cutproxy and the Hub stop, no process of the run is left, and the person's
#    /run/user/<uid>/herdr-core entries (inode, mtime, ctime) are unchanged.
# REA_GW_BIN picks the Hub binary (default gateway/target/debug/herdr-rea-gateway).
set -uo pipefail
ROOT=$(cd "$(dirname "$(realpath -e "${BASH_SOURCE[0]}")")/../.." && pwd -P)
SBX=$ROOT/scripts/m08-sandbox.sh
run=${1:-cpd}
SB=$(realpath -m "${M08_SANDBOX_ROOT:-$ROOT/.tools/m08/sb}")
pass=0; fail=0
check() { local name=$1; shift; if "$@"; then pass=$((pass + 1)); echo "PASS  $name"; else fail=$((fail + 1)); echo "FAIL  $name"; fi; }
BIN=${REA_GW_BIN:-$ROOT/gateway/target/debug/herdr-rea-gateway}
[[ -x $BIN ]] || { echo "SKIP: no Hub binary at $BIN (set REA_GW_BIN)"; exit 0; }

bash "$SBX" destroy "$run" >/dev/null 2>&1 || true
W=$SB/$run/demo; mkdir -p "$W"
before=$(stat -c '%n %i %.9Y %.9Z' /run/user/"$(id -u)"/herdr-core/* 2>/dev/null)
port=$(python3 -I -c 'import socket; s=socket.socket(); s.bind(("127.0.0.1", 0)); print(s.getsockname()[1])')

cp_pid=
cleanup() {
  [[ -n $cp_pid ]] && kill "$cp_pid" 2>/dev/null
  bash "$SBX" hub-stop "$run" >/dev/null 2>&1 || true
}
trap cleanup EXIT

if bash "$SBX" hub-start "$run" "$port" > "$W/hub-start.json" 2> "$W/hub-start.err"; then
  check "hub-start: Hub answers /api/v1/health on 127.0.0.1:$port" true
else
  check "hub-start" false; cat "$W/hub-start.err" >&2; exit 1
fi
bash "$SBX" verify "$run" hub > "$W/verify-hub.json"; vrc=$?
check "verify: Hub and core listen only inside the device or on loopback" test "$vrc" = 0
check "the Hub's TCP listener is 127.0.0.1:$port" python3 -I -c '
import json, sys
v = json.load(open(sys.argv[1]))
sys.exit(0 if any(t["addr"] == "127.0.0.1:" + sys.argv[2] for t in v["tcp_listen"]) and all(t["loopback"] for t in v["tcp_listen"]) else 1)' "$W/verify-hub.json" "$port"

# cutproxy in CLI mode; its ready line (with the control token) goes to a 0600 state file.
node "$ROOT/scripts/m08/cutproxy.mjs" --target "127.0.0.1:$port" --state-file "$W/cutproxy.json" < /dev/null > "$W/cutproxy.out" 2>&1 &
cp_pid=$!
for _ in $(seq 50); do [[ -s $W/cutproxy.json ]] && break; sleep 0.1; done
read -r lport cport tok < <(python3 -I -c 'import json,sys; j=json.load(open(sys.argv[1])); print(j["listen"]["port"], j["control"]["port"], j["token"])' "$W/cutproxy.json")
check "cutproxy state file is 0600" test "$(stat -c %a "$W/cutproxy.json")" = 600
ctl() { curl -fsS -X "$1" -H "x-cutproxy-token: $tok" "http://127.0.0.1:$cport$2"; }
health() { curl -sS -o /dev/null -w '%{http_code}' --max-time "${1:-10}" "http://127.0.0.1:$lport/api/v1/health"; }

check "through the proxy: 200" test "$(health)" = 200

ctl POST /pause > /dev/null
t0=$(date +%s%N)
health 15 > "$W/paused.code" 2> /dev/null & hp=$!
sleep 1.5
check "paused: the request is accepted and hangs (still waiting after 1.5 s)" kill -0 "$hp"
open=$(ctl GET /status | python3 -I -c 'import json,sys; s=json.load(sys.stdin); print(len(s["connections"]), s["paused"])')
check "paused: cutproxy holds 1 connection (got: $open)" test "$open" = "1 True"
ctl POST /resume > /dev/null
wait "$hp"; ms=$(( ($(date +%s%N) - t0) / 1000000 ))
check "resume: the same request completes with 200 (after ${ms} ms)" test "$(cat "$W/paused.code")" = 200 -a "$ms" -ge 1500

ctl POST /pause > /dev/null
health 15 > "$W/cut.code" 2> /dev/null & hp=$!
sleep 0.5
ctl POST '/cut?mode=rst' > /dev/null
wait "$hp"; rc=$?
check "cut while paused: the hanging request fails (curl rc $rc, code $(cat "$W/cut.code"))" test "$rc" -ne 0
ctl POST /resume > /dev/null

ctl POST /down > /dev/null
curl -sS -o /dev/null --max-time 5 "http://127.0.0.1:$lport/api/v1/health" 2> /dev/null; rc=$?
check "down: connection refused (curl rc 7, got $rc)" test "$rc" = 7
ctl POST /up > /dev/null
check "up: 200 again on the same port" test "$(health)" = 200

ev=$(ctl GET '/events?since=0' | python3 -I -c 'import json,sys; print(" ".join(e["kind"] for e in json.load(sys.stdin)["events"] if e["kind"] in ("pause","resume","cut","down","up")))')
check "events in order (got: $ev)" test "$ev" = "pause resume pause cut resume down up"
ctl GET /status > "$W/cutproxy-status.json"

kill -TERM "$cp_pid"; wait "$cp_pid"; rc=$?; cp_pid=
check "cutproxy stops on SIGTERM (exit 0, got $rc)" test "$rc" = 0
bash "$SBX" hub-stop "$run" > "$W/hub-stop.json" 2>&1; rc=$?
check "hub-stop: Hub and its core session stopped" test "$rc" = 0
sleep 0.3
left=$(bash "$SBX" ps "$run" hub)
check "no process of the Hub device left" test -z "$left"
[[ -n $left ]] && echo "$left"
check "no socket file left in the Hub device" test -z "$(find "$SB/$run/hub" -type s 2>/dev/null)"
after=$(stat -c '%n %i %.9Y %.9Z' /run/user/"$(id -u)"/herdr-core/* 2>/dev/null)
check "the person's /run/user/<uid>/herdr-core entries unchanged" test "$before" = "$after"
trap - EXIT
echo "cutproxy demo: $pass passed, $fail failed; evidence $W"
(( fail == 0 ))
