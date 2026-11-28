# S19 security pass, the OFFICIAL run: logs in run/logs, results in run/out, one JSON line per step
# in run/steps.jsonl. Sandbox root <repo>/.tools/m08/s19s.
. <scratchpad>/s19sec/lib.sh
REG=<scratchpad>/s19sec/run
LOGS=$REG/logs; OUT=$REG/out; STEPS=$REG/steps.jsonl
mkdir -p "$LOGS" "$OUT"
