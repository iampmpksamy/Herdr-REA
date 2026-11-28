#!/usr/bin/env bash
# Dev iteration 1 (not the official run): builds, the new connector test, the new security suite.
set -u
. "$(dirname "$0")/lib.sh"
mkdir -p "$B"
step dev-snap-before bash -c "$SBX snapshot > $OUT/dev-snap-before.json"
step dev-gateway-build bash -c 'cd gateway && cargo build --offline -j 2'
step dev-connector-build bash -c 'cd connector && cargo build --offline -j 2'
step dev-impostor bash -c 'cd connector && cargo test --offline -j 2 --test impostor_hub'
mkdir -p "$OUT/dev-seclogs"
step dev-security env SEC_LOG_DIR=$OUT/dev-seclogs node gateway/tests/m08-security.mjs 47991 "$OUT/dev-security.json"
step dev-left bash -c "ls $SB; pgrep -af 'rea-m08-sc-' | grep -v -e pgrep -e dev1.sh || true"
step dev-snap-after bash -c "$SBX snapshot > $OUT/dev-snap-after.json; cmp $OUT/dev-snap-before.json $OUT/dev-snap-after.json && echo SNAPSHOTS-MATCH"
echo "== dev1 done $(date -Is)" >> "$REG/done.txt"
