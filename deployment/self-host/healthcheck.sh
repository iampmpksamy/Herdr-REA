#!/usr/bin/env bash
# OpTermix: is the Hub (gateway) up, and can it reach its herdr-core?
set -euo pipefail
cd "$(dirname "$0")"
port=$( (grep -E '^REA_PORT=' .env 2>/dev/null || true) | cut -d= -f2); port=${port:-8787}
curl -fsS "http://127.0.0.1:${port}/api/v1/health" && echo
curl -sS "http://127.0.0.1:${port}/api/v1/ready" && echo
