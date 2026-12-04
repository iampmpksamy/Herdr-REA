#!/usr/bin/env bash
# OpTermix: back up the Hub (gateway) while it runs. Output: a private folder
# <backups>/<UTC time>/ (0700, files 0600) holding
#   gateway.db         a consistent online copy of the database (SQLite backup API)
#   hub.key            the Hub identity key (0.8.0 and later). Sensitive: whoever holds it can
#                      pose as this Hub to paired desktops. A schema-2 database is restored only
#                      together with it.
#   workspace.tar.gz   the workspace volume, with --workspace (streamed out of the container)
#   INFO               schema version, image, time
#   SHA256SUMS         every file above; restore.sh checks it
#
#   backup.sh [--workspace]
#
# Environment: REA_BACKUP_DIR (default: backups/ beside this script; a relative path is taken
# from the folder you run it in). It is created 0700 when missing and otherwise left as it is;
# only the new <UTC time> folder inside it is made 0700. Docker Compose's own COMPOSE_FILE and
# COMPOSE_PROJECT_NAME select another deployment with the same service name `gateway` (the
# CasaOS app, a drill project); see docs/MIGRATION-GUIDE.md. Without them it only backs up a
# gateway created from this folder.
# While it runs it writes a temporary copy of the database (and of hub.key) into the gateway's
# data folder (docker cp cannot read the container's tmpfs) and removes it again, also on failure.
set -euo pipefail
umask 077
script_dir=$(cd "$(dirname "$0")" && pwd -P)
# Resolved against the caller's folder, before the cd below.
root=$(realpath -m -- "${REA_BACKUP_DIR:-$script_dir/backups}")
cd "$script_dir"
die() { echo "backup: $*" >&2; exit 1; }
workspace=0
for a in "$@"; do
  case $a in
    --workspace) workspace=1 ;;
    *) echo "usage: backup.sh [--workspace]" >&2; exit 2 ;;
  esac
done
# The schema version SQLite keeps in the file header (user_version, 4 bytes big-endian at 60).
schema_of() { od -An -tu1 -j60 -N4 "$1" | awk '{print $1*16777216 + $2*65536 + $3*256 + $4}'; }
# On a host where another deployment uses the same Compose project name (the CasaOS app is
# "herdr-rea" too), `docker compose` here would reach that app's container. Without an explicit
# COMPOSE_FILE or COMPOSE_PROJECT_NAME, only a gateway created from this folder is touched.
own_container() {
  local id=$1 wd
  [[ -n ${COMPOSE_FILE:-}${COMPOSE_PROJECT_NAME:-} ]] && return 0
  wd=$(docker inspect -f '{{index .Config.Labels "com.docker.compose.project.working_dir"}}' "$id")
  [[ -n $wd && $(realpath -m "$wd") == "$(pwd -P)" ]] && return 0
  echo "backup: the gateway container of project $(docker inspect -f '{{index .Config.Labels "com.docker.compose.project"}}' "$id") was created from ${wd:-another folder}, not this one; nothing was changed. Give this deployment its own REA_PROJECT in .env, or set COMPOSE_FILE and COMPOSE_PROJECT_NAME to address that deployment on purpose." >&2
  return 1
}

id=$(docker compose ps -q gateway)
[[ -n $id ]] || die "the gateway is not running; start it first (self-host: ./install.sh --no-build)"
own_container "$id" || exit 1
image=$(docker inspect -f '{{.Config.Image}}' "$id")
stamp=$(date -u +%Y%m%dT%H%M%SZ)
out=$root/$stamp
[[ ! -e $out ]] || die "$out exists; try again in a second"
# The backup root keeps its mode when it exists (it may be a shared or home folder).
[[ -d $root ]] || install -d -m 700 "$root"
mkdir -m 700 "$out"

# Written into the data volume (docker cp cannot read the container's tmpfs /tmp), copied out,
# then removed from the volume again, also when a step fails. An empty $out is removed too.
tmp=/data/backup-$stamp.db
cleanup() {
  docker compose exec -T gateway rm -f "$tmp" "$tmp.hub.key" >/dev/null 2>&1 || true
  rmdir "$out" 2>/dev/null || true
}
trap cleanup EXIT
# 0.8.0 and later also write "$tmp.hub.key", a copy of hub.key (0600). 0.7.0 writes the database only.
# The Hub program: /opt/optermix/optermix-hub from 0.9.0; the 0.8.0 and 0.7.0 images (a rollback)
# have only the old path, which 0.9.0 keeps as a link.
hub_bin=$(docker compose exec -T gateway sh -c 'for p in /opt/optermix/optermix-hub /opt/herdr-rea/herdr-rea-gateway; do if [ -x "$p" ]; then echo "$p"; exit 0; fi; done; exit 1' | tr -d '\r') \
  || die "no Hub program in the gateway container (/opt/optermix/optermix-hub or the 0.8.0 path)"
docker compose exec -T gateway "$hub_bin" backup "$tmp"
docker cp "$id:$tmp" "$out/gateway.db"
if docker compose exec -T gateway test -f "$tmp.hub.key"; then
  docker cp "$id:$tmp.hub.key" "$out/hub.key"
fi
[[ $(head -c 15 "$out/gateway.db") == "SQLite format 3" ]] || die "$out/gateway.db is not an SQLite database"
schema=$(schema_of "$out/gateway.db")
if (( schema >= 2 )) && [[ ! -f $out/hub.key ]]; then
  die "the schema-$schema database came without hub.key; this backup could not be restored (folder $out kept for inspection)"
fi
if [[ -f $out/hub.key ]] && [[ $(stat -c %s "$out/hub.key") != 32 ]]; then
  die "$out/hub.key is not a 32-byte key"
fi

if (( workspace )); then
  # Made inside the gateway container as its own user and streamed out (owned by you): nothing
  # is staged in the live data folder.
  docker compose exec -T gateway tar -C /workspace -czf - . > "$out/workspace.tar.gz" \
    || die "the workspace archive failed (folder $out has no SHA256SUMS: it cannot be restored)"
  gzip -t "$out/workspace.tar.gz" || die "$out/workspace.tar.gz is damaged (no SHA256SUMS written)"
fi

printf 'schema=%s\nimage=%s\ncreated=%s\nhub_key=%s\nworkspace=%s\n' \
  "$schema" "$image" "$stamp" "$([[ -f $out/hub.key ]] && echo yes || echo no)" "$([[ -f $out/workspace.tar.gz ]] && echo yes || echo no)" > "$out/INFO"
files=(gateway.db INFO)
[[ -f $out/hub.key ]] && files+=(hub.key)
[[ -f $out/workspace.tar.gz ]] && files+=(workspace.tar.gz)
chmod 600 "$out"/*
( cd "$out" && sha256sum "${files[@]}" > SHA256SUMS && chmod 600 SHA256SUMS )
echo "backup: $out (database schema $schema$([[ -f $out/hub.key ]] && echo ', with hub.key'))"
if [[ -f $out/hub.key ]]; then
  echo "backup: hub.key is the Hub's identity: keep this folder private and off shared drives"
fi
