#!/usr/bin/env bash
# HERDR REA M08 post-S19 (gate 26): the M06 Linux sandbox suite on the M08 tree with NO connector:
# scripts/m06_terminal_test.py (Phase F) and scripts/m06_lifetime_test.py (Phase J), driving the real
# release desktop through scripts/m06-gui.sh, inside one M08 sandbox device so the core session is
# rea-m08-<run>-<dev> (the vendored 0.1.22 core, bundled beside the app as the packages do) and every
# socket stays in the device. No herdr-rea-connector is placed beside the app and the app home holds
# no pairing, so the desktop runs standalone (src/rea.rs looks for the connector beside the app).
#
#   M08_SANDBOX_ROOT=<repo>/.tools/m08/ps heavy.sh 1800 bash scripts/m08/m06-standalone.sh <app> <display> <out-dir>
#
# m06_lifetime_test.py saves two screenshots under docs/evidence/m06/shots (M06 evidence): they are
# moved to <out-dir>/shots and the committed M06 files are put back. Host snapshots before/after.
set -uo pipefail
ROOT=$(cd "$(dirname "$0")/../.." && pwd -P)
APP_SRC=${1:?app}; DISP=${2:?display}; OUT=${3:?out-dir}
SB=${M08_SANDBOX_ROOT:?M08_SANDBOX_ROOT}
[[ $(realpath -m "$SB") == "$ROOT/.tools/m08/ps" ]] || { echo "M08_SANDBOX_ROOT must be <repo>/.tools/m08/ps" >&2; exit 2; }
RUN=m6 DEV=d
SBX=$ROOT/scripts/m08-sandbox.sh
CORE=$ROOT/.tools/vendor-core-linux/0.1.22/herdr-core
# The tests' shells: neutral-shell.sh (no rc files) unless M06_PERSON_SHELL=1 keeps the login shell as
# M06 ran it (the suite then reads the person's rc files; HISTFILE stays empty either way).
[[ ${M06_PERSON_SHELL:-0} == 1 ]] || export SHELL=$ROOT/scripts/m08/neutral-shell.sh
export HISTFILE=
[[ -e /tmp/.X11-unix/X$DISP || -e /tmp/.X11-unix/X193 ]] && { echo "display :$DISP or :193 in use" >&2; exit 2; }
mkdir -p "$OUT/shots"
rec() { python3 -I -c 'import json,sys; print(json.dumps({"step":sys.argv[1],"start":sys.argv[2],"end":sys.argv[3],"exit_code":int(sys.argv[4])}))' "$@" >> "$OUT/steps.jsonl"; }
: > "$OUT/steps.jsonl"
bash "$SBX" destroy "$RUN" >/dev/null 2>&1 || true
rm -rf "$ROOT/.tools/gui/m6t" "$ROOT/.tools/gui/life"
bash "$SBX" snapshot > "$OUT/snapshot-before.json"
# The app as packaged: the release desktop with its bundled core in core/ beside it; no connector.
A=$SB/app6; mkdir -p "$A/core"
cp "$APP_SRC" "$A/herdr-app"; cp "$CORE" "$A/core/hc"; cp "$CORE" "$A/core/herdr-core"; chmod 755 "$A/herdr-app" "$A/core/hc" "$A/core/herdr-core"
sha256sum "$A/herdr-app" "$A/core/hc" | sed "s#$ROOT#<repo>#g" > "$OUT/programs.txt"
dev() { bash "$SBX" exec "$RUN" "$DEV" env APP="$A/herdr-app" SHELL="$SHELL" HISTFILE= "$@"; }
FAILED=0
# --- Phase F: the terminal engine (19 checks) ---
s=$(date -Is)
dev bash "$ROOT/scripts/m06-gui.sh" start m6t x11 1280x800 1 "$DISP" > "$OUT/terminal-gui-start.log" 2>&1; rc=$?
rec gui-start "$s" "$(date -Is)" $rc
T=$(dev bash "$ROOT/scripts/m06-gui.sh" do m6t do space.new --name m6-terminal 2>>"$OUT/terminal-gui-start.log" | python3 -I -c 'import json,sys; print(json.load(sys.stdin).get("terminal",""))')
echo "terminal $T" >> "$OUT/terminal-gui-start.log"
sleep 3
s=$(date -Is)
dev python3 -I "$ROOT/scripts/m06_terminal_test.py" m6t "$T" "$OUT/m06-terminal.json" > "$OUT/m06-terminal.log" 2>&1; rc=$?
rec m06_terminal_test "$s" "$(date -Is)" $rc; [[ $rc == 0 ]] || FAILED=1
# No connector ran: nothing named herdr-rea-connector in this device, no connector folder in the app home.
pgrep -af "herdr-rea-connector" | grep -F "$SB" > "$OUT/connector-processes.txt" || true
ls -A "$ROOT/.tools/gui/m6t/home" > "$OUT/terminal-app-home.txt" 2>&1
dev bash "$ROOT/scripts/m06-gui.sh" stop m6t >/dev/null 2>&1
bash "$SBX" core-stop "$RUN" "$DEV" > "$OUT/core-stop-1.json" 2>&1
# --- Phase J: window and core lifetime (8 checks) ---
s=$(date -Is)
dev python3 -I "$ROOT/scripts/m06_lifetime_test.py" "${OUT#$ROOT/}/m06-lifetime.json" > "$OUT/m06-lifetime.log" 2>&1; rc=$?
rec m06_lifetime_test "$s" "$(date -Is)" $rc; [[ $rc == 0 ]] || FAILED=1
pgrep -af "herdr-rea-connector" | grep -F "$SB" >> "$OUT/connector-processes.txt" || true
ls -A "$ROOT/.tools/gui/life/home" > "$OUT/lifetime-app-home.txt" 2>&1
dev bash "$ROOT/scripts/m06-gui.sh" stop life >/dev/null 2>&1
for f in x11-1920-40-lost-programs-notice.png x11-1920-41-core-restart-live-notice.png; do
  [[ -f $ROOT/docs/evidence/m06/shots/$f ]] && cp "$ROOT/docs/evidence/m06/shots/$f" "$OUT/shots/$f"
  git -C "$ROOT" checkout -q -- "docs/evidence/m06/shots/$f" 2>/dev/null || rm -f "$ROOT/docs/evidence/m06/shots/$f"
done
# --- teardown ---
bash "$SBX" core-stop "$RUN" "$DEV" > "$OUT/core-stop-2.json" 2>&1
bash "$SBX" destroy "$RUN" > /dev/null 2>&1
rm -rf "$A" "$ROOT/.tools/gui/m6t" "$ROOT/.tools/gui/life"
bash "$SBX" snapshot > "$OUT/snapshot-after.json"
cmp -s "$OUT/snapshot-before.json" "$OUT/snapshot-after.json" && echo "snapshot identical" || echo "snapshot DIFFERS"
pgrep -af "rea-m08-$RUN-|$SB|Xvfb :$DISP|Xvfb :193" | grep -v pgrep > "$OUT/leftovers.txt" || true
echo "leftover processes: $(wc -l < "$OUT/leftovers.txt"); connector processes seen: $(wc -l < "$OUT/connector-processes.txt")"
exit $FAILED
