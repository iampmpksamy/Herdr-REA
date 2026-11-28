#!/usr/bin/env bash
# HERDR REA: build and start the self-hosted gateway, then show where the setup token is.
#
#   install.sh              build herdr-rea-gateway:<REA_VERSION>-uid<REA_UID> from this tree, start it
#   install.sh --no-build   start the existing image named by .env (a rollback, or applying .env
#                           changes) without building anything
#
# It builds only when REA_VERSION is this tree's version (gateway/Cargo.toml; that version plus a
# -suffix is fine), and never over an existing tag it did not build from this version: the image
# an upgrade leaves behind (e.g. 0.7.0) is the rollback image and must keep its code.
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
target=$(docker compose config --images gateway | head -n1)
tag=${target##*:}
want=${tag%-uid*}
if (( build )); then
  # The tree's version decides what the code is; the tag must say the same.
  tree=$(sed -nE 's/^version *= *"([^"]+)".*/\1/p' ../../gateway/Cargo.toml 2>/dev/null | head -n1)
  [[ -n $tree ]] || die "cannot read this tree's version from gateway/Cargo.toml; nothing was changed"
  if [[ $want != "$tree" && $want != "$tree"-* ]]; then
    die "REA_VERSION is $want, but this tree is version $tree: building would put $tree's code under the tag $target. Set REA_VERSION=$tree in .env to build this tree, or run ./install.sh --no-build to start the existing $target image (a rollback). Nothing was changed."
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
else
  docker image inspect "$target" >/dev/null 2>&1 \
    || die "$target does not exist; --no-build only starts an image you have (docker images herdr-rea-gateway). Nothing was changed."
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
  docker compose up -d --build
else
  docker compose up -d --no-build
fi
for _ in $(seq 60); do
  [[ $(docker inspect -f '{{.State.Health.Status}}' "$(docker compose ps -q gateway)") == healthy ]] && break
  sleep 2
done
port=$( (grep -E '^REA_PORT=' .env || true) | cut -d= -f2); port=${port:-8787}
echo "Herdr REA gateway: http://127.0.0.1:${port} ($target)"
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
