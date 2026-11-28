#!/usr/bin/env bash
# Follow-up after the official run: m08-connector.mjs again with the 4409 check's race fixed
# (started instead of running), and gateway_pairing.mjs's run folder destroyed after it.
set -u
. "$(dirname "$0")/lib.sh"
trap '$SBX destroy s7 >/dev/null 2>&1 || true' EXIT
step followup-snap-before bash -c "$SBX snapshot > $OUT/followup-snap-before.json"
step followup-m08-connector node gateway/tests/m08-connector.mjs 47961 "$OUT/followup-m08-connector.json"
step followup-left bash -c "ls $SB; pgrep -af 'rea-m08-s7-' | grep -v -e pgrep -e b2-connector.sh || true"
step followup-snap-after bash -c "$SBX snapshot > $OUT/followup-snap-after.json; cmp $OUT/followup-snap-before.json $OUT/followup-snap-after.json && echo SNAPSHOTS-MATCH"
echo "== follow-up done $(date -Is)" >> "$REG/done.txt"
