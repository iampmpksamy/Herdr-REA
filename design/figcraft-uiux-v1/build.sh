#!/usr/bin/env bash
# Full rebuild: extract (capped Chromium) -> emit -> figcraft run -> export every page -> score.
set -euo pipefail
cd "$(dirname "$0")"  # work folder: ex/ (browser renders), fx/ (FigCraft exports)
P=$(cd ../uiux-v1/project && pwd)
rm -rf ex fx
timeout 900 taskset -c 6,7 nice -n 10 node extract.mjs $P ex | tail -1 > extract-result.json
python3 emit.py $P ex full.json
timeout 900 nice -n 10 figcraft-cli run full.json --out ../herdr-rea-uiux-v1.figcraft | grep -v '"ok":true' || true
mkdir fx
for p in "Ecosystem" "Windows desktop" "Linux app" "Web Hub" "Tablet" "Mobile" "Admin & users"; do
  timeout 600 nice -n 10 figcraft-cli export ../herdr-rea-uiux-v1.figcraft --page "$p" --out "fx/$p/" --format png --scale 1 >/dev/null
done
python3 score.py
