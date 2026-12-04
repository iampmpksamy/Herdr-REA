#!/usr/bin/env bash
# OpTermix: build and start the self-hosted Hub (gateway), then show where the setup token is.
#
#   install.sh              build optermix-hub:<REA_VERSION>-uid<REA_UID> from this tree (with
#                           compose.build.yaml; compose.yaml alone never builds), start it
#   install.sh --no-build   start the existing image named by .env (a rollback, or applying .env
#                           changes) without building anything
#
# It builds only when REA_VERSION is this tree's version (gateway/Cargo.toml; that version plus a
# -suffix is fine), and never over an existing tag it did not build from this version: the image
# an upgrade leaves behind (e.g. 0.8.0) is the rollback image and must keep its code. It builds
# only under the repository optermix-hub (REA_IMAGE): the herdr-rea-gateway images are 0.8.0 and
# older and are only started (--no-build), never built.
# On an existing installation running another image (an upgrade, docs/MIGRATION-GUIDE.md) it
# first makes a backup with ./backup.sh, and afterwards shows the database migration line.
# Services: the gateway, plus Caddy when COMPOSE_PROFILES=https is set (in .env).
# Changes nothing outside Docker: no firewall, DNS, tunnel or host service is configured.
set -euo pipefail
cd "$(dirname "$0")"
die() { echo "install: $*" >&2; exit 1; }
build=1
for a in "$@"; do
  case $a in
    --no-build) build=0 ;;
    *) echo "usage: install.sh [--no-build]" >&2; exit 2 ;;
  esac
done
command -v docker >/dev/null || { echo "Docker is required" >&2; exit 1; }
docker compose version >/dev/null || { echo "Docker Compose v2 is required" >&2; exit 1; }
[[ -f .env ]] || { cp .env.example .env; echo "created .env from .env.example (review it)"; }
docker compose config --quiet
# On a host where another deployment uses the same Compose project name (the CasaOS app is
# "herdr-rea" too), `docker compose` here would reach that app's container. Without an explicit
# COMPOSE_FILE or COMPOSE_PROJECT_NAME, only a gateway created from this folder is touched.
own_container() {
  local id=$1 wd
  [[ -n ${COMPOSE_FILE:-}${COMPOSE_PROJECT_NAME:-} ]] && return 0
  wd=$(docker inspect -f '{{index .Config.Labels "com.docker.compose.project.working_dir"}}' "$id")
  [[ -n $wd && $(realpath -m "$wd") == "$(pwd -P)" ]] && return 0
  echo "install: the gateway container of project $(docker inspect -f '{{index .Config.Labels "com.docker.compose.project"}}' "$id") was created from ${wd:-another folder}, not this one; nothing was changed. Give this deployment its own REA_PROJECT in .env, or set COMPOSE_FILE and COMPOSE_PROJECT_NAME to address that deployment on purpose." >&2
  return 1
}
existing=$(docker compose ps -aq gateway | head -n1 || true)
if [[ -n $existing ]]; then own_container "$existing" || exit 1; fi
# The Compose files a plain `docker compose` here uses (0.8.0's install.sh ran it plainly): the
# shell's COMPOSE_FILE, else COMPOSE_FILE from .env, else compose.yaml plus the first override
# file Compose picks up on its own. The build appends compose.build.yaml to that same list, so
# setting COMPOSE_FILE for it never drops an override or a COMPOSE_FILE kept in .env.
env_value() {  # the last NAME=value of .env, unquoted ("" when absent)
  local v
  v=$( (grep -E "^[[:space:]]*(export[[:space:]]+)?$1=" .env || true) | tail -n1)
  v=${v#*=}; v=${v%$'\r'}
  if [[ $v == \"*\" || $v == \'*\' ]]; then v=${v:1:${#v}-2}; fi
  printf '%s' "$v"
}
compose_files() {
  local f sep=$1
  if [[ -n ${COMPOSE_FILE:-} ]]; then printf '%s' "$COMPOSE_FILE"; return; fi
  f=$(env_value COMPOSE_FILE)
  if [[ -n $f ]]; then printf '%s' "$f"; return; fi
  printf 'compose.yaml'
  for f in compose.override.yml compose.override.yaml docker-compose.override.yml docker-compose.override.yaml; do
    if [[ -f $f ]]; then printf '%s%s' "$sep" "$f"; return; fi
  done
}
if (( build )); then
  sep=${COMPOSE_PATH_SEPARATOR:-$(env_value COMPOSE_PATH_SEPARATOR)}; sep=${sep:-:}
  build_files="$(compose_files "$sep")${sep}compose.build.yaml"
  # Only the build commands get it (not exported: backup.sh keeps its own same-folder guard).
  dcb() { COMPOSE_FILE=$build_files COMPOSE_PATH_SEPARATOR=$sep docker compose "$@"; }
  dcb config --quiet
  target=$(dcb config --images gateway | head -n1)
else
  target=$(docker compose config --images gateway | head -n1)
fi
tag=${target##*:}
want=${tag%-uid*}
repo=${target%:*}
if (( build )); then
  [[ $repo == optermix-hub ]] \
    || die "REA_IMAGE is $repo: this tree builds only optermix-hub images. The $repo images are an older release (a rollback): start one with ./install.sh --no-build, or remove REA_IMAGE from .env to build optermix-hub. Nothing was changed."
  # The tree's version decides what the code is; the tag must say the same.
  tree=$(sed -nE 's/^version *= *"([^"]+)".*/\1/p' ../../gateway/Cargo.toml 2>/dev/null | head -n1)
  [[ -n $tree ]] || die "cannot read this tree's version from gateway/Cargo.toml; nothing was changed"
  if [[ $want != "$tree" && $want != "$tree"-* ]]; then
    # optermix-hub images start at 0.9.0: an older version kept in .env (e.g. 0.8.0 from before
    # the upgrade) lives in the herdr-rea-gateway repository.  # name-check: keep (0.8.0 image name, rollback)
    if [[ $want =~ ^0\.[0-8]([.-]|$) ]]; then
      rollback="to stay on $want, set REA_IMAGE=herdr-rea-gateway in .env, then ./install.sh --no-build (a rollback)"  # name-check: keep (0.8.0 image name, rollback)
    else
      rollback="or run ./install.sh --no-build to start the existing $target image (a rollback)"
    fi
    die "REA_VERSION is $want, but this tree is version $tree: building would put $tree's code under the tag $target. Set REA_VERSION=$tree in .env to build this tree (an upgrade); $rollback. Nothing was changed."
  fi
  if docker image inspect "$target" >/dev/null 2>&1; then
    have=$(docker image inspect -f '{{index .Config.Labels "org.opencontainers.image.version"}}' "$target")
    if [[ $have != "$tree" ]]; then
      die "$target exists and was not built by install.sh from version $tree (its version label: ${have:-none}); it may be your rollback image, so it is not rebuilt. Start it with ./install.sh --no-build, or choose another REA_VERSION. Nothing was changed."
    fi
  fi
  REA_TREE_VERSION=$tree
  REA_TREE_REVISION=unknown
  if [[ -e ../../.git ]]; then REA_TREE_REVISION=$(git -C ../.. rev-parse HEAD 2>/dev/null || echo unknown); fi
  export REA_TREE_VERSION REA_TREE_REVISION
  # The build part lives in compose.build.yaml (see compose_files above), so only this script builds.
else
  docker image inspect "$target" >/dev/null 2>&1 \
    || die "$target does not exist; --no-build only starts an image you have (docker images optermix-hub; 0.8.0 and older: docker images herdr-rea-gateway with REA_IMAGE=herdr-rea-gateway in .env). Nothing was changed."  # name-check: keep (0.8.0 image name, rollback)
fi
current_id=$(docker compose ps -q gateway || true)
if [[ -n $current_id ]]; then
  current=$(docker inspect -f '{{.Config.Image}}' "$current_id")
  if [[ $current != "$target" ]]; then
    echo "replacing $current with $target: backing up first"
    ./backup.sh
  fi
fi
if (( build )); then
  dcb up -d --build
else
  docker compose up -d --no-build
fi
for _ in $(seq 60); do
  [[ $(docker inspect -f '{{.State.Health.Status}}' "$(docker compose ps -q gateway)") == healthy ]] && break
  sleep 2
done
port=$( (grep -E '^REA_PORT=' .env || true) | cut -d= -f2); port=${port:-8787}
echo "OpTermix Hub: http://127.0.0.1:${port} ($target)"
origins=$(docker compose config --format json | python3 -c 'import json,sys; print(json.load(sys.stdin)["services"]["gateway"]["environment"]["REA_GW_ORIGINS"])' 2>/dev/null || true)
if [[ -n $origins && $origins != *"127.0.0.1:${port}"* && $origins != *"localhost:${port}"* && $origins != *https://* ]]; then
  echo "Warning: REA_GW_ORIGINS ($origins) does not include port ${port}; sign-in from http://127.0.0.1:${port} will be refused." >&2
fi
# This deployment's own network (never another project's): the values for REA_GW_TRUSTED_PROXIES.
gw_id=$(docker compose ps -q gateway)
read -r net_name net_id net_gw < <(docker inspect -f '{{range $k, $v := .NetworkSettings.Networks}}{{$k}} {{$v.NetworkID}} {{$v.Gateway}}{{"\n"}}{{end}}' "$gw_id" | head -n1) || true
if [[ -n ${net_id:-} ]]; then
  subnet=$(docker network inspect -f '{{range .IPAM.Config}}{{.Subnet}} {{end}}' "$net_id" | tr ' ' '\n' | grep -m1 '\.' || true)
  echo "Network $net_name: subnet ${subnet:-?}, gateway ${net_gw:-?}. REA_GW_TRUSTED_PROXIES: ${subnet:-<subnet>} behind the Caddy profile; ${net_gw:-<gateway>}/32 with REA_GW_CLIENT_IP_HEADER=cf-connecting-ip behind cloudflared on this host; empty otherwise."
fi
# A migrated database: where the automatic pre-migration copy is (and its SHA-256).
docker compose logs --no-color gateway 2>/dev/null | grep -m1 'gateway.db migrated' || true
if docker compose exec -T gateway test -f /data/setup-token; then
  echo "First run: open it and enter this setup token (works once):"
  docker compose exec -T gateway cat /data/setup-token
fi
