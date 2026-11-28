#!/usr/bin/env bash
# HERDR REA: build and start the self-hosted gateway, then show where the setup token is.
# Changes nothing outside Docker: no firewall, DNS, tunnel or host service is configured.
set -euo pipefail
cd "$(dirname "$0")"
command -v docker >/dev/null || { echo "Docker is required" >&2; exit 1; }
docker compose version >/dev/null || { echo "Docker Compose v2 is required" >&2; exit 1; }
[[ -f .env ]] || { cp .env.example .env; echo "created .env from .env.example (review it)"; }
docker compose config --quiet
docker compose up -d --build gateway
for _ in $(seq 60); do
  [[ $(docker inspect -f '{{.State.Health.Status}}' "$(docker compose ps -q gateway)") == healthy ]] && break
  sleep 2
done
port=$(grep -E '^REA_PORT=' .env | cut -d= -f2); port=${port:-8787}
echo "Herdr REA gateway: http://127.0.0.1:${port}"
origins=$(docker compose config --format json | python3 -c 'import json,sys; print(json.load(sys.stdin)["services"]["gateway"]["environment"]["REA_GW_ORIGINS"])' 2>/dev/null || true)
if [[ -n $origins && $origins != *"127.0.0.1:${port}"* && $origins != *"localhost:${port}"* && $origins != *https://* ]]; then
  echo "Warning: REA_GW_ORIGINS ($origins) does not include port ${port}; sign-in from http://127.0.0.1:${port} will be refused." >&2
fi
if docker compose exec -T gateway test -f /data/setup-token; then
  echo "First run: open it and enter this setup token (works once):"
  docker compose exec -T gateway cat /data/setup-token
fi
