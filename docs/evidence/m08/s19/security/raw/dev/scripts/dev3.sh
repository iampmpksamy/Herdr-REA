#!/usr/bin/env bash
# Dev iteration 3 (not the official run): the new Playwright spec m08-security (Chrome).
set -u
. "$(dirname "$0")/lib.sh"
NEUTRAL=$R/scripts/m08/neutral-shell.sh
trap '$SBX hub-stop pw >/dev/null 2>&1; $SBX destroy pw >/dev/null 2>&1 || true' EXIT
step dev3-snap-before bash -c "$SBX snapshot > $OUT/dev3-snap-before.json"
step dev3-web-build bash -c 'cd web && npx ng build --configuration production'
step dev3-pw bash -c "$SBX destroy pw >/dev/null 2>&1; REA_GW_GIT_WRITE=@hub REA_GW_WEB=$R/web/dist/web/browser REA_HUB_CONNECTORS=1 SHELL=$NEUTRAL $SBX hub-start pw 47969 | tail -1 || exit 9; \
  REA_PW_JSON=$OUT/dev3-playwright.json REA_SHOTS=$OUT/dev3-shots bash web/e2e/run-m08.sh pw 47969 chrome m08-security; rc=\$?; $SBX hub-stop pw; $SBX destroy pw; exit \$rc"
step dev3-left bash -c "ls $SB; pgrep -af 'rea-m08-pw-' | grep -v -e pgrep -e dev3.sh || true"
step dev3-snap-after bash -c "$SBX snapshot > $OUT/dev3-snap-after.json; cmp $OUT/dev3-snap-before.json $OUT/dev3-snap-after.json && echo SNAPSHOTS-MATCH"
echo "== dev3 done $(date -Is)" >> "$REG/done.txt"
