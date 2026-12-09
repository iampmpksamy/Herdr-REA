#!/usr/bin/env bash
# OpTermix: restore a backup made by backup.sh. Checks SHA256SUMS, stops the gateway, puts
# gateway.db and hub.key back (and the workspace with --workspace), then starts it again.
# Programs running inside the container end with the stop; nothing is re-run.
#
#   restore.sh <backup-folder> [--workspace] [--no-start]
#
# <backup-folder> is taken from the folder you run it in. Make a backup of the current state
# first (./backup.sh) unless it is lost: the restore replaces it.
#
# The current files are never deleted: the new ones are copied into the data folder first, then
# the current gateway.db (with its -wal/-shm/-journal, which belong to it) is kept beside it as
# gateway.db.replaced-<UTC time>, 0600, and only then is the restored one moved into place. A
# failed copy leaves the current database as it was. Delete the .replaced-* files once you no
# longer need them (they hold the password hash and session ids).
#
# --no-start leaves the gateway stopped: a rollback restores the 0.7.0 database this way and
# then starts the 0.7.0 image (docs/MIGRATION-GUIDE.md).
#
# hub.key follows the backup:
# - the backup has hub.key: it becomes /data/hub.key (a different current key is kept beside
#   it as hub.key.replaced-<UTC time>, 0600);
# - the backup has none (0.7.0 data, schema 1): a current hub.key is moved aside the same way,
#   so the folder looks as it did then. 0.8.0 creates a new Hub identity when it migrates it.
# A schema-2 backup without hub.key is refused: the Hub would not start on it.
#
# Environment: COMPOSE_FILE and COMPOSE_PROJECT_NAME as for backup.sh (without them only a
# gateway created from this folder is restored into).
set -euo pipefail
script_dir=$(cd "$(dirname "$0")" && pwd -P)
usage() { echo "usage: restore.sh <backup-folder> [--workspace] [--no-start]" >&2; exit 2; }
die() { echo "restore: $*" >&2; exit 1; }
schema_of() { od -An -tu1 -j60 -N4 "$1" | awk '{print $1*16777216 + $2*65536 + $3*256 + $4}'; }
# On a host where another deployment uses the same Compose project name (the CasaOS app is
# "herdr-rea" too), `docker compose` here would reach that app's container. Without an explicit
# COMPOSE_FILE or COMPOSE_PROJECT_NAME, only a gateway created from this folder is touched.
own_container() {
  local id=$1 wd
  [[ -n ${COMPOSE_FILE:-}${COMPOSE_PROJECT_NAME:-} ]] && return 0
  wd=$(docker inspect -f '{{index .Config.Labels "com.docker.compose.project.working_dir"}}' "$id")
  [[ -n $wd && $(realpath -m "$wd") == "$(pwd -P)" ]] && return 0
  echo "restore: the gateway container of project $(docker inspect -f '{{index .Config.Labels "com.docker.compose.project"}}' "$id") was created from ${wd:-another folder}, not this one; nothing was changed. Give this deployment its own REA_PROJECT in .env, or set COMPOSE_FILE and COMPOSE_PROJECT_NAME to address that deployment on purpose." >&2
  return 1
}

dir=${1:-}
[[ -n $dir && -d $dir ]] || usage
shift
workspace=0 start=1
for a in "$@"; do
  case $a in
    --workspace) workspace=1 ;;
    --no-start) start=0 ;;
    *) usage ;;
  esac
done
# Resolved against the caller's folder, before the cd below.
dir=$(cd "$dir" && pwd -P)
cd "$script_dir"

# Every file that is restored must be listed in SHA256SUMS, and every listed file must match.
[[ -f $dir/SHA256SUMS ]] || die "$dir has no SHA256SUMS"
( cd "$dir" && sha256sum --quiet -c SHA256SUMS ) || die "checksums do not match; nothing was changed"
listed() { grep -Eq "^[0-9a-f]{64}  (\./)?$1\$" "$dir/SHA256SUMS"; }
[[ -f $dir/gateway.db ]] && listed gateway.db || die "$dir has no checksummed gateway.db"
[[ $(head -c 15 "$dir/gateway.db") == "SQLite format 3" ]] || die "gateway.db is not an SQLite database"
schema=$(schema_of "$dir/gateway.db")
key=0
if [[ -f $dir/hub.key ]]; then
  listed hub.key || die "hub.key is not in SHA256SUMS"
  [[ $(stat -c %s "$dir/hub.key") == 32 ]] || die "hub.key is not a 32-byte key"
  key=1
fi
if (( schema >= 2 && key == 0 )); then
  die "this schema-$schema backup has no hub.key; the Hub opens a schema-2 database only next to the key it was made with"
fi
if (( workspace )); then
  [[ -f $dir/workspace.tar.gz ]] && listed workspace.tar.gz || die "$dir has no checksummed workspace.tar.gz"
fi

id=$(docker compose ps -aq gateway)
[[ -n $id ]] || die "no gateway container; start the deployment once (./install.sh), then restore"
own_container "$id" || exit 1
docker compose stop gateway
stamp=$(date -u +%Y%m%dT%H%M%SZ)
# A throwaway container with the gateway's volumes (named or bind) and no network; files end up
# owned by the data folder's owner (the image's uid), mode 0600.
docker run --rm --network none --volumes-from "$id" -v "$dir:/in:ro" --user 0 \
  -e KEY="$key" -e STAMP="$stamp" debian:bookworm-slim sh -euc '
  uid=$(stat -c %u /data); gid=$(stat -c %g /data)
  trap "rm -f /data/.gateway.db.restoring /data/.hub.key.restoring" EXIT
  # A free name for a file kept aside: <name>.replaced-<UTC time>[-n].
  free() { n="$1.replaced-$STAMP"; i=0; while [ -e "/data/$n" ]; do i=$((i+1)); n="$1.replaced-$STAMP-$i"; done; echo "$n"; }
  stage() {
    cp "/in/$1" "/data/.$1.restoring"
    chown "$uid:$gid" "/data/.$1.restoring"; chmod 600 "/data/.$1.restoring"
  }
  aside_key() { k=$(free hub.key); mv /data/hub.key "/data/$k"; chmod 600 "/data/$k"; echo "restore: the current hub.key is kept as $k"; }
  # 1. Copy the new files in first: if that fails, the current ones are untouched.
  stage gateway.db
  if [ "$KEY" = 1 ]; then stage hub.key; fi
  # 2. Keep the current database aside together with its journal files (they belong to it and
  #    must not be applied to the restored one), then move the restored database into place.
  db=$(free gateway.db); kept=0
  for s in "" -wal -shm -journal; do
    if [ -e "/data/gateway.db$s" ]; then mv "/data/gateway.db$s" "/data/$db$s"; chmod 600 "/data/$db$s"; kept=1; fi
  done
  if [ "$kept" = 1 ]; then echo "restore: the current gateway.db is kept as $db"; fi
  mv -f /data/.gateway.db.restoring /data/gateway.db
  # 3. hub.key follows the backup.
  if [ "$KEY" = 1 ]; then
    if [ -f /data/hub.key ] && ! cmp -s /in/hub.key /data/hub.key; then aside_key; fi
    mv -f /data/.hub.key.restoring /data/hub.key
  elif [ -f /data/hub.key ]; then
    aside_key
  fi
  rm -f /data/setup-token' \
  || die "the restore stopped half-way (see above): the current gateway.db is still in place or kept as gateway.db.replaced-$stamp; the gateway stays stopped"
if (( workspace )); then
  docker run --rm --network none --volumes-from "$id" -v "$dir:/in:ro" --user 0 debian:bookworm-slim sh -euc \
    'uid=$(stat -c %u /workspace); find /workspace -mindepth 1 -delete; tar -C /workspace -xzf /in/workspace.tar.gz; chown -R "$uid:$uid" /workspace'
fi
if (( start )); then
  docker compose start gateway
  echo "restored from $dir (database schema $schema$( ((key)) && echo ', hub.key'))"
else
  echo "restored from $dir (database schema $schema$( ((key)) && echo ', hub.key')); the gateway stays stopped"
  echo "start it with a matching image: schema 1 runs on 0.7.x (0.8.x and later migrate it again), schema 2 runs on 0.8.x and 0.9.x (0.10.x and later migrate it again), schema 3 runs on 0.10.x and later (self-host: REA_VERSION, plus REA_IMAGE=herdr-rea-gateway for 0.8.x and older, in .env, then ./install.sh --no-build)"  # name-check: keep (0.8.0 image name, rollback)
fi
