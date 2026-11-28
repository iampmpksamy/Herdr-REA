#!/usr/bin/env bash
# S19 security review round (newly executed, after the review findings were fixed):
#  1. builds (no-op expected) and a check that connector/target/debug is the default build;
#  2. gateway/tests/m08-security.mjs (TM-02 pattern + self-test, TM-13 all Origin forms, TM-30 predicate);
#  3. gateway/tests/m08-connector.mjs five times (TM-08: the 4409 check now prints every condition);
#  4. Playwright (Chrome) m08-security, m08-sync and m08-inbox on a sandbox Hub started with
#     SHELL=scripts/m08/neutral-shell.sh (now HISTFILE=): the specs that typed into ~/.bash_history;
#  5. the neutral shell's history check in a throwaway HOME; snapshots (now with ~/.bash_history size
#     and mtime) before and after, plus its line count.
set -u
. "$(dirname "$0")/lib.sh"
NEUTRAL=$R/scripts/m08/neutral-shell.sh
trap 'for r in sc s7 pw; do $SBX hub-stop $r >/dev/null 2>&1; $SBX destroy $r >/dev/null 2>&1 || true; done' EXIT
step rv-snap-before bash -c "$SBX snapshot > $OUT/snap-before.json"
histlines > "$OUT/histlines-before.txt"
step rv-builds bash -c "cd gateway && cargo build --offline -j 2 && cd ../connector && cargo build --offline -j 2 && d=\$(grep -c -a rea-fake-agentpermission target/debug/herdr-rea-connector); echo default-build-marker-count=\$d; [ \"\$d\" = 0 ]"
step rv-m08-security node gateway/tests/m08-security.mjs 47971 "$OUT/m08-security.json"
for i in 1 2 3 4 5; do
  step rv-m08-connector-$i node gateway/tests/m08-connector.mjs 47961 "$OUT/m08-connector-$i.json"
done
step rv-playwright bash -c "$SBX destroy pw >/dev/null 2>&1; REA_GW_GIT_WRITE=@hub REA_GW_WEB=$R/web/dist/web/browser REA_HUB_CONNECTORS=1 SHELL=$NEUTRAL $SBX hub-start pw 47969 | tail -1 || exit 9; \
  REA_PW_JSON=$OUT/playwright-chrome.json REA_SHOTS=$OUT/shots bash web/e2e/run-m08.sh pw 47969 chrome m08-security m08-sync m08-inbox; rc=\$?; $SBX hub-stop pw; $SBX destroy pw; exit \$rc"
step rv-neutral-history bash -c "T=$REG/histtest; rm -rf \$T; mkdir -p \$T/plain \$T/neutral; \
  printf 'echo S19RV_PLAIN\nexit\n' | env -i PATH=/usr/bin:/bin HOME=\$T/plain TERM=dumb /bin/bash --norc --noprofile -i >/dev/null 2>&1; \
  printf 'echo S19RV_NEUTRAL\nexit\n' | env -i PATH=/usr/bin:/bin HOME=\$T/neutral TERM=dumb $NEUTRAL -i >/dev/null 2>&1; \
  p=\$([ -s \$T/plain/.bash_history ] && echo written || echo none); n=\$([ -e \$T/neutral/.bash_history ] && echo written || echo none); \
  echo \"control (bash --norc --noprofile -i): history \$p; neutral-shell.sh -i: history \$n\"; rm -rf \$T; [ \$p = written ] && [ \$n = none ]"
step rv-left bash -c "ls $SB 2>/dev/null; for r in sc s7 pw; do [ -e $SB/\$r ] && echo \"left: \$r\"; done; pgrep -af 'rea-m08-(sc|s7|pw)-' | grep -v -e pgrep -e rv.sh || true"
histlines > "$OUT/histlines-after.txt"
step rv-snap-after bash -c "$SBX snapshot > $OUT/snap-after.json; cmp $OUT/snap-before.json $OUT/snap-after.json && echo SNAPSHOTS-MATCH; echo bash_history lines before \$(cat $OUT/histlines-before.txt) after \$(cat $OUT/histlines-after.txt)"
echo "== review round done $(date -Is)" >> "$REG/done.txt"
