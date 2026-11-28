#!/usr/bin/env bash
# HERDR REA: back up the gateway database (consistent online copy) and, with --workspace,
# the workspace volume. Output: a private folder under ./backups/<timestamp>/.
set -euo pipefail
cd "$(dirname "$0")"
stamp=$(date -u +%Y%m%dT%H%M%SZ)
out=backups/$stamp; mkdir -p "$out"; chmod 700 backups "$out"
id=$(docker compose ps -q gateway)
# Written into the data volume (docker cp cannot read the container's tmpfs /tmp).
docker compose exec -T gateway /opt/herdr-rea/herdr-rea-gateway backup "/data/backup-$stamp.db"
docker cp "$id:/data/backup-$stamp.db" "$out/gateway.db"
docker compose exec -T gateway rm -f "/data/backup-$stamp.db"
chmod 600 "$out/gateway.db"
if [[ ${1:-} == --workspace ]]; then
  # Made inside the gateway container as its own user, then copied out (owned by you).
  docker compose exec -T gateway tar -C /workspace -czf "/data/workspace-$stamp.tar.gz" .
  docker cp "$id:/data/workspace-$stamp.tar.gz" "$out/workspace.tar.gz"
  docker compose exec -T gateway rm -f "/data/workspace-$stamp.tar.gz"
  chmod 600 "$out/workspace.tar.gz"
fi
( cd "$out" && sha256sum ./* > SHA256SUMS )
echo "backup: $out"
