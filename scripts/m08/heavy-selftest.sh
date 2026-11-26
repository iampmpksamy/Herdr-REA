#!/usr/bin/env bash
# HERDR REA M08 S0: scripts/heavy.sh behaves as specified, using only sleep jobs.
#  1. a healthy short job runs and keeps its exit code;
#  2. the timeout ends a job (exit 124);
#  3. the load watchdog, on a synthetic threshold (HEAVY_WD_MAX_LOAD=0.01), stops a long job and
#     its whole process group (a background grandchild included) within seconds, and logs WATCHDOG;
#  4. the memory watchdog does the same on HEAVY_WD_MIN_MEM_MB far above MemAvailable;
#  5. a second heavy.sh waits for the lock held by the first (one heavy job at a time).
# Uses its own lock and log under .tools/m08/heavy-selftest so it never queues behind real jobs.
set -uo pipefail
ROOT=$(cd "$(dirname "$(realpath -e "${BASH_SOURCE[0]}")")/../.." && pwd -P)
H=$ROOT/scripts/heavy.sh
W=$ROOT/.tools/m08/heavy-selftest; mkdir -p "$W"
export HEAVY_LOCK=$W/heavy.lock HEAVY_LOG=$W/heavy.log
: > "$HEAVY_LOG"
pass=0; fail=0
check() { local name=$1; shift; if "$@"; then pass=$((pass + 1)); echo "PASS  $name"; else fail=$((fail + 1)); echo "FAIL  $name"; fi; }
mark=$((RANDOM + 40000))   # a unique sleep length marks this run's processes

bash "$H" 30 bash -c 'exit 7'; rc=$?
check "healthy job runs and keeps its exit code (7, got $rc)" test "$rc" = 7

t0=$(date +%s); bash "$H" 2 sleep 30; rc=$?; dt=$(( $(date +%s) - t0 ))
check "timeout ends the job (124, got $rc, ${dt}s)" test "$rc" = 124 -a "$dt" -lt 10

t0=$(date +%s)
HEAVY_WD_MAX_LOAD=0.01 HEAVY_WD_INTERVAL=1 bash "$H" 120 bash -c "sleep $mark & sleep $mark; wait" 2> "$W/wd-load.err"; rc=$?
dt=$(( $(date +%s) - t0 ))
check "load watchdog stops the job (rc $rc != 0, ${dt}s < 20s)" test "$rc" -ne 0 -a "$dt" -lt 20
check "load watchdog logged WATCHDOG" test "$(grep -c "WATCHDOG stop" "$HEAVY_LOG")" = 1
check "load watchdog told the caller on stderr" grep -q "WATCHDOG stopped the job" "$W/wd-load.err"
sleep 1
check "no process of the stopped job is left (grandchild included)" test -z "$(pgrep -f "sleep $mark" || true)"

t0=$(date +%s)
HEAVY_WD_MIN_MEM_MB=99999999 HEAVY_WD_INTERVAL=1 HEAVY_MIN_MEM_MB=0 bash "$H" 120 sleep "$mark"; rc=$?
dt=$(( $(date +%s) - t0 ))
check "memory watchdog stops the job (rc $rc != 0, ${dt}s < 20s)" test "$rc" -ne 0 -a "$dt" -lt 20
check "memory watchdog logged WATCHDOG (second entry)" test "$(grep -c "WATCHDOG stop" "$HEAVY_LOG")" = 2
sleep 1
check "no process of the memory-stopped job is left" test -z "$(pgrep -f "sleep $mark" || true)"

# One heavy job at a time: the second waits for the lock; with HEAVY_WAIT_LOCK=1 it gives up with 75.
bash "$H" 30 sleep 4 & first=$!
sleep 1
t0=$(date +%s); HEAVY_WAIT_LOCK=1 bash "$H" 30 true 2> "$W/lock.err"; rc=$?
check "a second job cannot start while the lock is held (75, got $rc)" test "$rc" = 75
wait "$first"
bash "$H" 30 true; rc=$?
check "the lock is free again after the first job (0, got $rc)" test "$rc" = 0

# The lock belongs to heavy.sh alone: a daemon left behind by a job, or the watchdog's sleep,
# must not keep the next job waiting.
bash "$H" 30 bash -c "setsid sleep $((mark + 1)) >/dev/null 2>&1 < /dev/null &"
t0=$(date +%s%N); HEAVY_WAIT_LOCK=2 bash "$H" 30 true; rc=$?; ms=$(( ($(date +%s%N) - t0) / 1000000 ))
check "a daemon left by a job does not hold the lock (0 in ${ms} ms)" test "$rc" = 0 -a "$ms" -lt 1500
pkill -f "^sleep $((mark + 1))\$" || true
slow=0
for i in 1 2 3 4 5; do
  bash "$H" 30 sleep 0.3
  t0=$(date +%s%N); bash "$H" 30 true; ms=$(( ($(date +%s%N) - t0) / 1000000 )); (( ms > 1500 )) && slow=$((slow + 1))
done
check "back-to-back jobs start at once (slow starts: $slow of 5)" test "$slow" = 0

echo "--- heavy.log"; cat "$HEAVY_LOG"
echo "heavy self-test: $pass passed, $fail failed"
(( fail == 0 ))
