#!/usr/bin/env bash
# HERDR REA M08 S19 (performance): second-browser pane timing (web/e2e/s19-pane-timing.spec.ts)
# against a loopback sandbox Hub on run "w" of M08_SANDBOX_ROOT. One variant per call.
#
#   HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 1800 scripts/m08/s19-pane-run.sh \
#     <port> <out-dir> [sw: allow|block] [rounds] [project: chrome|firefox]
#
# Environment:
#   PANE_GW     the Hub binary (a release herdr-rea-gateway; S19 used one built from f6b4de8 at
#               <repo>/.tools/m08/s19-perf/bin/herdr-rea-gateway, the default)
#   PANE_WEB    the web build the Hub serves (default <repo>/web/dist/web/browser; S19's fixed build
#               was <repo>/.tools/m08/s19-perf/web-dist/browser)
#   M08_SANDBOX_ROOT  default <repo>/.tools/m08/s19-pf
# Resource limits (as measured in S19; part of the evidence): the Hub runs in the sandbox's
# default systemd scope (CPUQuota=200%, MemoryMax=2G: scripts/m08-sandbox.sh hub-start), and
# Playwright with BOTH browsers A and B runs in one scope of PANE_SCOPE_CPU / PANE_SCOPE_MEM
# (default 200% / 3G: scripts/m08-sandbox.sh scope).
# Outputs in <out-dir>: samples.json (the spec's raw rounds), playwright.json/.log, hub.json,
# gateway.log, host snapshots before/after. Exit: Playwright's.
#
# The S19 variants (pane-timing/summary.json), all with port 18961 and a variant's own out-dir:
#   before the fix (web/dist):  <out> allow 20 chrome; <out> block 20 chrome; <out> allow 20 firefox;
#                               <out> allow 30 firefox; <out> allow 60 firefox
#   fixed web (PANE_WEB=<repo>/.tools/m08/s19-perf/web-dist/browser): <out> allow 60 firefox; <out> allow 20 chrome
#   final spec: web/dist <out> allow 10 firefox (expected to fail its flash check), then the fixed
#               web <out> allow 20 firefox
# Percentiles and the summary: node scripts/m08/s19-pane-summary.mjs.
set -uo pipefail
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/../.." && pwd)
cd "$ROOT"
port=${1:?port}; OUT=${2:?out-dir}; sw=${3:-allow}; rounds=${4:-20}; project=${5:-chrome}
[[ $sw == allow || $sw == block ]] || { echo "sw must be allow or block" >&2; exit 2; }
[[ $project == chrome || $project == firefox ]] || { echo "project must be chrome or firefox" >&2; exit 2; }
[[ $rounds =~ ^[0-9]+$ && $port =~ ^[0-9]+$ ]] || { echo "port and rounds are numbers" >&2; exit 2; }
export M08_SANDBOX_ROOT=${M08_SANDBOX_ROOT:-$ROOT/.tools/m08/s19-pf}
GW=${PANE_GW:-$ROOT/.tools/m08/s19-perf/bin/herdr-rea-gateway}
WEB=${PANE_WEB:-$ROOT/web/dist/web/browser}
CPU=${PANE_SCOPE_CPU:-200%}; MEM=${PANE_SCOPE_MEM:-3G}
[[ -x $GW ]] || { echo "no Hub binary at $GW (set PANE_GW)" >&2; exit 2; }
[[ -f $WEB/index.html ]] || { echo "no web build at $WEB (set PANE_WEB)" >&2; exit 2; }
mkdir -p "$OUT"; OUT=$(cd "$OUT" && pwd)
SBX=scripts/m08-sandbox.sh
echo "start $(date -Is) port=$port sw=$sw rounds=$rounds project=$project browsers-scope=$CPU/$MEM hub-scope=200%/2G"
bash $SBX snapshot > "$OUT/snapshot-before.json"
bash $SBX destroy w >/dev/null 2>&1 || true
REA_GW_BIN=$GW REA_GW_WEB=$WEB REA_HUB_CONNECTORS=1 REA_HUB_NAME="S19 pane timing Hub" \
  SHELL=$ROOT/scripts/m08/neutral-shell.sh bash $SBX hub-start w "$port" > "$OUT/hub.json" || { echo "hub-start failed"; bash $SBX destroy w >/dev/null 2>&1; exit 1; }
echo "hub up $(date -Is)"
REA_PANE_TIMING=$OUT/samples.json REA_PANE_ROUNDS=$rounds REA_PANE_SW=$sw REA_PW_JSON=$OUT/playwright.json REA_SHOTS=$OUT/shots \
  bash $SBX scope "$CPU" "$MEM" bash web/e2e/run-m08.sh w "$port" "$project" s19-pane-timing > "$OUT/playwright.log" 2>&1
rc=$?
echo "playwright rc=$rc $(date -Is)"
cp "$M08_SANDBOX_ROOT/w/hub/hub/gateway.log" "$OUT/gateway.log" 2>/dev/null || true
bash $SBX hub-stop w >/dev/null 2>&1; echo "hub-stop rc=$?"
bash $SBX destroy w >/dev/null 2>&1; echo "destroy rc=$?"
bash $SBX snapshot > "$OUT/snapshot-after.json"
if cmp -s "$OUT/snapshot-before.json" "$OUT/snapshot-after.json"; then echo "host snapshot identical"; else echo "host snapshot DIFFERS"; fi
left=$(pgrep -af "rea-m08-w-|$M08_SANDBOX_ROOT/w/" | grep -v pgrep || true); echo "leftover: ${left:-none}"
echo "end $(date -Is)"
exit $rc
