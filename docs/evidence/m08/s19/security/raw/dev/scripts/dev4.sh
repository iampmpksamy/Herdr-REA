#!/usr/bin/env bash
# Dev 4 (diagnosis, not the official run): the m08-connector 4409 check, twice, with logs.
set -u
. "$(dirname "$0")/lib.sh"
trap '$SBX destroy s7 >/dev/null 2>&1 || true' EXIT
step dev4-snap-before bash -c "$SBX snapshot > $OUT/dev4-snap-before.json"
for i in 1 2; do
  mkdir -p $OUT/dev4-logs-$i
  step dev4-conn-$i env S7_LOG_DIR=$OUT/dev4-logs-$i node gateway/tests/m08-connector-s19dbg.mjs 47961 "$OUT/dev4-conn-$i.json"
done
step dev4-left bash -c "ls $SB; pgrep -af 'rea-m08-s7-' | grep -v -e pgrep -e dev4.sh || true"
step dev4-snap-after bash -c "$SBX snapshot > $OUT/dev4-snap-after.json; cmp $OUT/dev4-snap-before.json $OUT/dev4-snap-after.json && echo SNAPSHOTS-MATCH"
