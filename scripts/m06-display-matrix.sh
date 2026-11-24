#!/usr/bin/env bash
# HERDR REA M06 Phase K: launch the real app at each size/scale on X11 (Xvfb) and Wayland
# (Weston headless), each in its own isolated run and core session, capture the window,
# record what the app reports, then close the window and that run's core session.
#   bash scripts/m06-display-matrix.sh x11|wayland "<W>x<H>@<scale> ..."
set -euo pipefail
cd "$(dirname "$0")/.."
kind=$1; shift
out=docs/evidence/m06/shots/matrix
mkdir -p "$out"
n=200
for spec in $1; do
  size=${spec%@*}; scale=${spec#*@}
  run="mx-$kind-${size}-${scale/./}"
  bash scripts/m06-gui.sh start "$run" "$kind" "$size" "$scale" "$n" > /dev/null
  n=$((n + 1))
  sleep 2
  status=$(bash scripts/m06-gui.sh do "$run" status 2>&1 || true)
  shot="$PWD/$out/$kind-$size-at-$scale.png"
  bash scripts/m06-gui.sh do "$run" shot "$shot" > /dev/null 2>&1 || echo "shot failed: $run"
  dims=$(identify -format '%wx%h' "$shot" 2>/dev/null || echo none)
  startup=$(cut -d= -f2 ".tools/gui/$run/startup.txt")
  errs=$(printf '%s' "$status" | python3 -c 'import json,sys
try: d=json.load(sys.stdin); print(len(d.get("errors",[])), d.get("zoom"))
except Exception as e: print("status-unavailable", e)')
  printf '%s %s scale=%s frame=%s startup_s=%s errors/zoom=%s\n' "$kind" "$size" "$scale" "$dims" "$startup" "$errs"
  bash scripts/m06-gui.sh stop "$run"
  HC_SESSION="rea-m06-$run" .tools/run/herdr-rea/core/hc server stop > /dev/null 2>&1 || true
done
