#!/usr/bin/env bash
# HERDR REA M08 S0: the sandbox keyring wrapper (scripts/m08-sandbox.sh keyring) stores and reads back
# a secret with secret-tool inside a private dbus-run-session, keeps it across two sessions (the
# throwaway keyring is re-unlocked with the same password), leaves no process behind, and never
# touches the person's keyring files (~/.local/share/keyrings: inode, mtime, ctime before/after).
#   scripts/m08-sandbox.sh keyring-test [run]
set -uo pipefail
ROOT=$(cd "$(dirname "$(realpath -e "${BASH_SOURCE[0]}")")/../.." && pwd -P)
SBX=$ROOT/scripts/m08-sandbox.sh
run=${1:-kr}
SB=$(realpath -m "${M08_SANDBOX_ROOT:-$ROOT/.tools/m08/sb}")
pass=0; fail=0
check() { local name=$1; shift; if "$@"; then pass=$((pass + 1)); echo "PASS  $name"; else fail=$((fail + 1)); echo "FAIL  $name"; fi; }
command -v secret-tool >/dev/null || { echo "SKIP: secret-tool is not installed"; exit 0; }

bash "$SBX" destroy "$run" >/dev/null 2>&1 || true
person() { stat -c '%n %i %Y %Z' "$HOME"/.local/share/keyrings/* 2>/dev/null; }
before=$(person)
secret="m08-$(od -An -N8 -tx1 /dev/urandom | tr -d ' \n')"

out=$(printf '%s' "$secret" | bash "$SBX" keyring "$run" d1 bash -c '
  printf "bus=%s\n" "$DBUS_SESSION_BUS_ADDRESS"
  secret-tool store --label="rea-m08 keyring self-test" service rea-m08-selftest account "$M08_DEV" && echo stored
  printf "lookup=%s\n" "$(secret-tool lookup service rea-m08-selftest account "$M08_DEV")"' 2>&1)
echo "$out" | sed 's/^lookup=.*/lookup=<redacted>/'
check "private bus socket is in the device runtime folder" grep -q "^bus=unix:path=$SB/$run/d1/dbus-" <<<"$out"
check "secret-tool store succeeds" grep -qx stored <<<"$out"
check "secret-tool lookup returns the stored secret" grep -qx "lookup=$secret" <<<"$out"
check "keyring file written in the device data folder" test -s "$SB/$run/d1/data/keyrings/login.keyring"

out2=$(bash "$SBX" keyring "$run" d1 bash -c 'printf "lookup=%s\n" "$(secret-tool lookup service rea-m08-selftest account "$M08_DEV")"' 2>&1)
check "a second private session reads the same secret (persisted, re-unlocked)" grep -qx "lookup=$secret" <<<"$out2"
out3=$(bash "$SBX" keyring "$run" d2 bash -c 'printf "lookup=%s\n" "$(secret-tool lookup service rea-m08-selftest account d1)"' 2>&1)
check "another device's keyring does not have it" grep -qx "lookup=" <<<"$out3"

sleep 0.5
left=$(bash "$SBX" ps "$run" d1; bash "$SBX" ps "$run" d2)
check "no gnome-keyring-daemon or dbus-daemon left for the devices" test -z "$left"
[[ -n $left ]] && echo "$left"
after=$(person)
check "the person's ~/.local/share/keyrings files unchanged (inode, mtime, ctime)" test "$before" = "$after"
bash "$SBX" destroy "$run" >/dev/null
echo "keyring self-test: $pass passed, $fail failed"
(( fail == 0 ))
