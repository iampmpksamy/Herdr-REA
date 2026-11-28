#!/usr/bin/env bash
# Job C: the GUI suites (the release desktop on Xvfb, the connector copies from job A, a sandbox
# Hub), one GUI at a time. Each suite refuses any sandbox root but its own (<repo>/.tools/m08/s8,
# s10, s11, s12), so those roots are used here.
set -u
. "$(dirname "$0")/lib.sh"
D=$B/herdr-rea-connector-default
T=$B/herdr-rea-connector-test-adapters
step snap-before-c bash -c "$SBX snapshot > $OUT/snap-before-c.json"
step s8-e2e env M08_SANDBOX_ROOT=$R/.tools/m08/s8 GUI_CONNECTOR=$D node scripts/m08/s8-workspace-e2e.mjs 47921 212 $OUT/s8-e2e.json $OUT/s8-shot.png
step s10-e2e env M08_SANDBOX_ROOT=$R/.tools/m08/s10 GUI_CONNECTOR=$D node scripts/m08/s10-control-e2e.mjs 47931 213 $OUT/s10-e2e.json
step s11-e2e env M08_SANDBOX_ROOT=$R/.tools/m08/s11 GUI_CONNECTOR=$T node scripts/m08/s11-agents-e2e.mjs 47941 211 $OUT/s11-e2e.json
step s12-e2e env M08_SANDBOX_ROOT=$R/.tools/m08/s12 GUI_CONNECTOR=$D node scripts/m08/s12-prefs-e2e.mjs 47951 214 $OUT/s12-e2e.json $OUT/shots-s12
step gui-leftovers bash -c "pgrep -af 'rea-m08-(s8|ga|ag|pf)-|Xvfb :21[1234]' | grep -v -e pgrep -e c-gui.sh || true"
step snap-after-c bash -c "$SBX snapshot > $OUT/snap-after-c.json; cmp $OUT/snap-before-c.json $OUT/snap-after-c.json && echo SNAPSHOTS-MATCH"
echo "== job C done $(date -Is)" >> "$REG/done.txt"
