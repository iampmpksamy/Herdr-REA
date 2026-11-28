#!/usr/bin/env bash
# HERDR REA M08: heavy.sh <timeout-seconds> <command...>
# Runs ONE heavy job at a time on this homelab host (flock), only when the host is healthy,
# with low priority, 2 cargo jobs, a timeout and process-group cleanup.
# Exit 75 = could not start (host busy or lock wait timed out).
#
# Every cargo/rustc build or test, npm/npx/ng/node test runner, Playwright run and docker
# build goes through this script. Never run two heavy jobs side by side on this host.
#
# Environment overrides (defaults keep the behaviour of the M08 scratchpad heavy.sh):
#   HEAVY_LOCK          lock file            (default <repo>/.tools/m08/heavy.lock)
#   HEAVY_LOG           start/end/watchdog log (default <repo>/.tools/m08/heavy.log)
#   HEAVY_MAX_LOAD      start only below this 1-min load   (default 6)
#   HEAVY_MIN_MEM_MB    start only with this much MemAvailable (default 4096)
#   HEAVY_WAIT_LOCK     seconds to wait for the lock     (default 3600)
#   HEAVY_WD_MAX_LOAD   watchdog stops the job above this 1-min load (default 14)
#   HEAVY_WD_MIN_MEM_MB watchdog stops the job below this MemAvailable (default 1500)
#   HEAVY_MIN_DISK_MB   start only with this much free space on / (default 8192; the root disk
#                       is shared with production containers and filled up once on 2026-11-27)
#   HEAVY_WD_MIN_DISK_MB watchdog stops the job below this free space on / (default 3072)
#   HEAVY_WD_INTERVAL   watchdog poll interval in seconds (default 5)
# The HEAVY_WD_* overrides exist so the watchdog can be proven on a synthetic threshold.
set -u
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
mkdir -p "$ROOT/.tools/m08"
LOCK=${HEAVY_LOCK:-$ROOT/.tools/m08/heavy.lock}
LOG=${HEAVY_LOG:-$ROOT/.tools/m08/heavy.log}
MAX_LOAD=${HEAVY_MAX_LOAD:-6}
MIN_MEM_MB=${HEAVY_MIN_MEM_MB:-4096}
WAIT_LOCK=${HEAVY_WAIT_LOCK:-3600}
WD_MAX_LOAD=${HEAVY_WD_MAX_LOAD:-14}
WD_MIN_MEM_MB=${HEAVY_WD_MIN_MEM_MB:-1500}
MIN_DISK_MB=${HEAVY_MIN_DISK_MB:-8192}
WD_MIN_DISK_MB=${HEAVY_WD_MIN_DISK_MB:-3072}
disk_mb() { df --output=avail -B1M / | tail -1 | tr -d ' '; }
WD_INTERVAL=${HEAVY_WD_INTERVAL:-5}
[[ $# -ge 2 ]] || { echo "usage: heavy.sh <timeout-seconds> <command...>" >&2; exit 2; }
T=$1; shift
export CARGO_BUILD_JOBS=2 MAKEFLAGS=-j2 RAYON_NUM_THREADS=2 NODE_OPTIONS="${NODE_OPTIONS:-} --max-old-space-size=2048"
exec 9>"$LOCK"
if ! flock -w "$WAIT_LOCK" 9; then echo "heavy.sh: lock wait timed out" >&2; exit 75; fi
for i in $(seq 1 40); do
  load=$(cut -d' ' -f1 /proc/loadavg); mem=$(awk '/MemAvailable/{print int($2/1024)}' /proc/meminfo)
  if [ "$(disk_mb)" -lt "$MIN_DISK_MB" ]; then echo "heavy.sh: only $(disk_mb) MB free on / (need $MIN_DISK_MB); free space first, not starting" >&2; exit 75; fi
  if awk -v l="$load" -v m="$MAX_LOAD" 'BEGIN{exit !(l<m)}' && [ "$mem" -ge "$MIN_MEM_MB" ]; then break; fi
  echo "heavy.sh: waiting (load $load, mem ${mem}MB)" >&2; sleep 15
  [ "$i" = 40 ] && { echo "heavy.sh: host stayed busy, not starting" >&2; exit 75; }
done
echo "$(date -u +%FT%TZ) start pid=$$ load=$(cut -d' ' -f1 /proc/loadavg) :: $*" >> "$LOG"
# fd 9 (the lock) is not passed on: only this script holds the lock, so a daemon the job leaves
# behind, or the watchdog's last sleep, never keeps every later heavy job waiting.
setsid nice -n 10 timeout --kill-after=20 "$T" "$@" 9>&- &
child=$!
trap 'kill -TERM -- -$child 2>/dev/null; sleep 2; kill -KILL -- -$child 2>/dev/null' INT TERM
# watchdog: stop the job if the host gets into trouble
( while kill -0 $child 2>/dev/null; do
    l=$(cut -d' ' -f1 /proc/loadavg); m=$(awk '/MemAvailable/{print int($2/1024)}' /proc/meminfo); d=$(disk_mb)
    if awk -v l="$l" -v x="$WD_MAX_LOAD" 'BEGIN{exit !(l>x)}' || [ "$m" -lt "$WD_MIN_MEM_MB" ] || [ "$d" -lt "$WD_MIN_DISK_MB" ]; then
      echo "$(date -u +%FT%TZ) WATCHDOG stop pid=$child load=$l mem=${m}MB disk=${d}MB" >> "$LOG"
      echo "heavy.sh: WATCHDOG stopped the job (load $l, mem ${m}MB, free disk ${d}MB); wait for a healthy host before retrying" >&2
      kill -TERM -- -$child 2>/dev/null; sleep 5; kill -KILL -- -$child 2>/dev/null; break
    fi; sleep "$WD_INTERVAL"; done ) 9>&- &
wd=$!
wait $child; rc=$?
kill $wd 2>/dev/null
echo "$(date -u +%FT%TZ) end rc=$rc load=$(cut -d' ' -f1 /proc/loadavg) :: $*" >> "$LOG"
exit $rc
