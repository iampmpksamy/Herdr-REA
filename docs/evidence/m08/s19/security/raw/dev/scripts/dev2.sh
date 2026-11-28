#!/usr/bin/env bash
# Dev iteration 2 (not the official run): the TM-31 fix, the CRLF test fix, the suite with TM-21/22.
set -u
. "$(dirname "$0")/lib.sh"
step dev2-snap-before bash -c "$SBX snapshot > $OUT/dev2-snap-before.json"
step dev2-gateway-unit bash -c 'cd gateway && cargo test --offline -j 2 -- machines::tests::a_desktop_without_lease_support api_v2::tests::every_declared_mutation machines::tests::machine_list_lines'
step dev2-gateway-build bash -c 'cd gateway && cargo build --offline -j 2'
step dev2-security env SEC_LOG_DIR=$OUT/dev-seclogs node gateway/tests/m08-security.mjs 47991 "$OUT/dev2-security.json"
step dev2-left bash -c "ls $SB; pgrep -af 'rea-m08-sc-' | grep -v -e pgrep -e dev2.sh || true"
step dev2-snap-after bash -c "$SBX snapshot > $OUT/dev2-snap-after.json; cmp $OUT/dev2-snap-before.json $OUT/dev2-snap-after.json && echo SNAPSHOTS-MATCH"
echo "== dev2 done $(date -Is)" >> "$REG/done.txt"
