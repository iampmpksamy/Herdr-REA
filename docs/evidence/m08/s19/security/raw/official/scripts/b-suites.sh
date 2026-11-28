#!/usr/bin/env bash
# Job B: the node suites (sandbox Hubs and cores only, 127.0.0.1), the new security suite, the
# connector harness, the connector's sandbox-only tests, m08-files with its Hub-SSH leg and
# m08-machines (one sshd fixture container at a time, isolated ssh wrappers, never ~/.ssh), web
# unit and build, bun, Playwright (Chrome, one worker, the new m08-security spec included) and the
# SSH machine specs.
set -u
. "$(dirname "$0")/lib.sh"
NEUTRAL=$R/scripts/m08/neutral-shell.sh
trap 'bash $R/scripts/m08/s13-machines-e2e.sh down >/dev/null 2>&1 || true; for r in sc s7 p1 p2 sy fl mc m7 pw w3 q6 k; do $SBX hub-stop $r >/dev/null 2>&1; $SBX destroy $r >/dev/null 2>&1 || true; done' EXIT
sshtest_sha() { (cd "$R/.tools/ssh-test" && find . -type f -print0 | sort -z | xargs -0 sha256sum); }
step snap-before-b bash -c "$SBX snapshot > $OUT/snap-before-b.json"
homessh > "$OUT/home-ssh-before.txt"
sshtest_sha > "$OUT/sshtest-before.sha"
# ---- the new security suite first (S19), then the existing node suites ----
step m08-security env REA_SEC_CONNECTOR=$B/herdr-rea-connector-default node gateway/tests/m08-security.mjs 47971 "$OUT/m08-security.json"
step m08-connector node gateway/tests/m08-connector.mjs 47961 "$OUT/m08-connector.json"
step gateway-pairing node connector/tests/gateway_pairing.mjs 47962 "$OUT/gateway-pairing.json"
step m08-pairing node gateway/tests/m08-pairing.mjs 47963 47964 "$OUT/m08-pairing.json"
step m08-sync node gateway/tests/m08-sync.mjs 47965 "$OUT/m08-sync.json"
files_ssh() {
  local W rc kh f
  bash scripts/m08/s13-machines-e2e.sh up || return 9
  W=$(bash scripts/m08/s13-machines-e2e.sh wrapper s19s | tail -1)
  : > "$W/known_hosts"
  kh=$("$W/bin/ssh" -G -p 22313 rea@127.0.0.1 | sed -n 's/^userknownhostsfile //p')
  echo "wrapper $W known_hosts: $kh"
  for f in $kh; do [[ $(realpath -m "$f") == "$R/.tools/m08/"* ]] || { echo "REFUSED: $f outside .tools/m08"; bash scripts/m08/s13-machines-e2e.sh down; return 3; }; done
  PATH=$W/bin:$PATH REA_S14_CONNECTOR=$B/herdr-rea-connector-default REA_S14_SSH_DIR=$W REA_S14_SSH_TARGET=rea@127.0.0.1:22313 REA_S14_SSH_CONTAINER=rea-m06-s13 \
    node gateway/tests/m08-files.mjs 47966 "$OUT/m08-files.json"; rc=$?
  echo "known_hosts lines in the Hub wrapper after: $(wc -l < "$W/known_hosts")"
  bash scripts/m08/s13-machines-e2e.sh down
  return $rc
}
step m08-files-ssh files_ssh
homessh > "$OUT/home-ssh-mid.txt"
step m08-machines env REA_S13_CONNECTOR=$B/herdr-rea-connector-default bash scripts/m08/s13-machines-e2e.sh suite "$OUT/m08-machines.json"
step m08-migrate bash -c "rm -rf $SB/mig && mkdir -p $SB/mig && node gateway/tests/m08-migrate.mjs 47967 $R/.tools/m08/s4/bin/herdr-rea-gateway-0.7.0 $R/gateway/target/debug/herdr-rea-gateway $SB/mig $OUT/m08-migrate.json; rc=\$?; rm -rf $SB/mig; exit \$rc"
step m07-e2e bash -c "$SBX destroy m7 >/dev/null 2>&1; info=\$(REA_GW_GIT_WRITE=@hub SHELL=$NEUTRAL $SBX hub-start m7 47968 | tail -1) || exit 9; \
  hub=\$(printf '%s' \"\$info\" | python3 -c 'import json,sys; print(json.load(sys.stdin)[\"hub\"])'); \
  tok=\$(printf '%s' \"\$info\" | python3 -c 'import json,sys; print(json.load(sys.stdin)[\"setup_token_file\"])'); \
  ws=\$(printf '%s' \"\$info\" | python3 -c 'import json,sys; print(json.load(sys.stdin)[\"workspace\"])'); \
  node gateway/tests/e2e.mjs \"\$hub\" \"\$tok\" \"\$ws\" $OUT/m07-e2e.json; rc=\$?; $SBX hub-stop m7; $SBX destroy m7; exit \$rc"
step harness bash -c "SHELL=$NEUTRAL node scripts/ci/connector-harness.mjs --sandbox --run k --port 47972 --hub-bin $R/gateway/target/debug/herdr-rea-gateway --connector-bin $B/herdr-rea-connector-default --key-store file --phases flow,survival --environment 'homelab Linux host, m08-sandbox devices (S19)' --out $OUT/harness.json"
step cutproxy-test node --test scripts/m08/cutproxy.test.mjs
# ---- the connector's sandbox-only tests (ignored by default) ----
step sandbox_core bash -c "$SBX exec q6 c1 cargo test --offline -j 2 --manifest-path connector/Cargo.toml --test sandbox_core -- --ignored --test-threads=1; rc=\$?; $SBX core-stop q6 c1; exit \$rc"
step tls_hub bash -c "$SBX ca-init q6 > $OUT/ca.json && M08_CA_JSON=$OUT/ca.json cargo test --offline -j 2 --manifest-path connector/Cargo.toml --test tls_hub -- --ignored --nocapture; rc=\$?; rm -f $OUT/ca.json; exit \$rc"
step keystore $SBX keyring q6 k1 cargo test --offline -j 2 --manifest-path connector/Cargo.toml --test keystore -- --ignored --test-threads=1
step q6-destroy $SBX destroy q6
# ---- web ----
step web-unit bash -c 'cd web && npx ng test --watch=false'
step web-build bash -c 'cd web && npx ng build --configuration production'
step eco-unit bash -c "mkdir -p $SB/tmp && TMPDIR=$SB/tmp .tools/bun/bin/bun test scripts/ecosystem.test.ts; rc=\$?; rm -rf $SB/tmp; exit \$rc"
step bun-mods bash -c "mkdir -p $SB/tmp && TMPDIR=$SB/tmp .tools/bun/bin/bun test scripts/changes.test.ts scripts/files.test.ts; rc=\$?; rm -rf $SB/tmp; exit \$rc"
step web-playwright bash -c "$SBX destroy pw >/dev/null 2>&1; REA_GW_GIT_WRITE=@hub REA_GW_WEB=$R/web/dist/web/browser REA_HUB_CONNECTORS=1 SHELL=$NEUTRAL $SBX hub-start pw 47969 | tail -1 || exit 9; \
  REA_PW_JSON=$OUT/playwright-chrome.json REA_SHOTS=$OUT/shots REA_PAIR_CONNECTOR=$B/herdr-rea-connector-default REA_ANSWER_CONNECTOR=$B/herdr-rea-connector-test-adapters bash web/e2e/run-m08.sh pw 47969 chrome; rc=\$?; $SBX hub-stop pw; $SBX destroy pw; exit \$rc"
step web-machines env REA_SHOTS="$OUT/shots-machines" REA_PW_JSON="$OUT/playwright-machines.json" WEB_PORT=47982 REA_S13_CONNECTOR=$B/herdr-rea-connector-default bash scripts/m08/s13-machines-e2e.sh web
# ---- after ----
sshtest_sha > "$OUT/sshtest-after.sha"
step sshtest-diff diff "$OUT/sshtest-before.sha" "$OUT/sshtest-after.sha"
step fixture-left bash -c "docker ps -a --format '{{.Names}}' | grep -x rea-m06-s13 && exit 1; docker volume ls -q | grep -x rea-m06-s13-keys && exit 1; ls -d .tools/m08/s13/ssh .tools/m08/s13/ssh-test-config.before 2>/dev/null && exit 1; exit 0"
homessh > "$OUT/home-ssh-after.txt"
step home-ssh-diff diff "$OUT/home-ssh-before.txt" "$OUT/home-ssh-after.txt"
step sandbox-left bash -c "ls $SB; for r in sc s7 p1 p2 sy fl mc m7 pw w3 q6 k; do [ -e $SB/\$r ] && echo \"left: \$r\"; done; pgrep -af 'rea-m08-(sc|s7|p1|p2|sy|fl|mc|m7|pw|w3|q6|k)-' | grep -v -e pgrep -e b-suites.sh || true"
step snap-after-b bash -c "$SBX snapshot > $OUT/snap-after-b.json; cmp $OUT/snap-before-b.json $OUT/snap-after-b.json && echo SNAPSHOTS-MATCH"
echo "== job B done $(date -Is)" >> "$REG/done.txt"
