#!/usr/bin/env bash
# HERDR REA: restore a backup made by backup.sh. Stops the gateway, replaces gateway.db (and the
# workspace with --workspace), starts it again. Terminals' programs inside the container end
# with the restart; nothing is re-run.
set -euo pipefail
cd "$(dirname "$0")"
dir=${1:?usage: restore.sh backups/<timestamp> [--workspace]}
( cd "$dir" && sha256sum -c SHA256SUMS )
id=$(docker compose ps -aq gateway)
docker compose stop gateway
docker run --rm --volumes-from "$id" -v "$PWD/$dir:/in:ro" --user 0 debian:bookworm-slim sh -c \
  'uid=$(stat -c %u /data); rm -f /data/gateway.db /data/gateway.db-wal /data/gateway.db-shm /data/setup-token;
   cp /in/gateway.db /data/gateway.db; chown "$uid:$uid" /data/gateway.db; chmod 600 /data/gateway.db'
if [[ ${2:-} == --workspace ]]; then
  docker run --rm --volumes-from "$id" -v "$PWD/$dir:/in:ro" --user 0 debian:bookworm-slim sh -c \
    'uid=$(stat -c %u /workspace); find /workspace -mindepth 1 -delete; tar -C /workspace -xzf /in/workspace.tar.gz; chown -R "$uid:$uid" /workspace'
fi
docker compose start gateway
echo "restored from $dir"
