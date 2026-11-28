#!/usr/bin/env bash
# HERDR REA M08 (S13): machine import, duplicates and the migration review against the sshd fixture.
#
#   scripts/m08/s13-machines-e2e.sh suite <out.json>   fixture up (fresh container), the isolated ssh
#                                                       wrappers, then gateway/tests/m08-machines.mjs
#   scripts/m08/s13-machines-e2e.sh web [spec...]      the browser spec (default m08-machines) against a
#                                                       fresh sandbox Hub that reaches the fixture
#   scripts/m08/s13-machines-e2e.sh up                 only the fixture (fresh container), kept until `down`
#   scripts/m08/s13-machines-e2e.sh wrapper <name>     only an isolated ssh wrapper (.tools/m08/s13/ssh/<name>,
#                                                       known_hosts kept); prints its folder (for a Hub's PATH)
#   scripts/m08/s13-machines-e2e.sh down               the fixture container and its volume removed, the
#                                                       wrappers removed, the shared fixture config restored
#
# Run it through scripts/heavy.sh (it builds the fixture image when missing, starts a Hub and cores).
# S13 review round 2: `suite` and `web` take the fixture down again however they end (an EXIT, INT
# or TERM trap runs `down`, also when heavy.sh's timeout or watchdog stops them; a Docker container
# is outside heavy.sh's process group). REA_S13_KEEP_FIXTURE=1 keeps it up for a following step.
# One fixture container at a time (FIXTURE, default rea-m06-s13, on 127.0.0.1:$FIXTURE_PORT, default
# 22313). The ssh wrappers live in .tools/m08/s13/ssh/{hub,desk,web}: each `ssh -F <its config>` with
# StrictHostKeyChecking yes, the fixture's test key (.tools/ssh-test/id_ed25519) and a known_hosts of
# its own; never ~/.ssh. The Hub's and the browser Hub's start empty (the Hub trusts a key only
# through the owner's confirmation), the desktop's holds the fixture's key. The fixture script's
# `up` adds its Host entry to .tools/ssh-test/config: that file is copied first and put back by `down`.
# Needs gateway/target/debug/herdr-rea-gateway, a connector binary (REA_S13_CONNECTOR, default
# connector/target/debug/herdr-rea-connector) and, for `web`, the web build (web/dist/web/browser).
set -euo pipefail
SELF=$(realpath -e "${BASH_SOURCE[0]}")
R=$(cd "$(dirname "$SELF")/../.." && pwd -P)
cd "$R"
FIXTURE=${FIXTURE:-rea-m06-s13}
FIXTURE_PORT=${FIXTURE_PORT:-22313}
HUB_PORT=${HUB_PORT:-47913}
WEB_PORT=${WEB_PORT:-18933}
export M08_SANDBOX_ROOT=${M08_SANDBOX_ROOT:-$R/.tools/m08/s13}
W=$R/.tools/m08/s13/ssh
BACKUP=$R/.tools/m08/s13/ssh-test-config.before
# Written when .tools/ssh-test/config did not exist before `up`: `down` then removes the generated one.
CREATED=$R/.tools/m08/s13/ssh-test-config.created
[[ $FIXTURE =~ ^rea-m06-[a-z0-9-]+$ ]] || { echo "FIXTURE must be rea-m06-*" >&2; exit 2; }

wrapper() {  # wrapper <dir> [alias] [refused-alias] : an isolated ssh with its own config and known_hosts
  local d=$1 alias=${2:-} refused=${3:-}
  mkdir -p "$d/bin"; chmod 700 "$W" "$d"
  [[ -f $d/known_hosts ]] || : > "$d/known_hosts"; chmod 600 "$d/known_hosts"
  {
    echo "# S13 isolated ssh config (never ~/.ssh). Unknown or changed host keys are refused."
    # A second spelling of the fixture's target (S13 review: the same server added again under
    # another target is undone, 409 already_known); its key is looked up as the fixture's.
    if [[ -n $alias ]]; then
      printf 'Host %s\n  HostName 127.0.0.1\n  Port %s\n  User rea\n  HostKeyAlias [127.0.0.1]:%s\n' "$alias" "$FIXTURE_PORT" "$FIXTURE_PORT"
    fi
    # S13 review round 2: a user the fixture refuses, its key looked up under a name of its own (new
    # to known_hosts): an add confirms (appends) that key, then fails, and must take it back.
    if [[ -n $refused ]]; then
      printf 'Host %s\n  HostName 127.0.0.1\n  Port %s\n  User nouser\n  HostKeyAlias %s-key\n' "$refused" "$FIXTURE_PORT" "$refused"
    fi
  } > "$d/config"
  cat >> "$d/config" <<EOF
Host *
  UserKnownHostsFile $d/known_hosts
  GlobalKnownHostsFile /dev/null
  StrictHostKeyChecking yes
  IdentityFile $R/.tools/ssh-test/id_ed25519
  IdentitiesOnly yes
  IdentityAgent none
  BatchMode yes
  ConnectTimeout 5
EOF
  printf '#!/bin/sh\nexec /usr/bin/ssh -F "%s" "$@"\n' "$d/config" > "$d/bin/ssh"; chmod 755 "$d/bin/ssh"
}

fixture_up() {
  mkdir -p "$(dirname "$BACKUP")"
  if [[ ! -f $BACKUP && ! -f $CREATED ]]; then
    if [[ -f .tools/ssh-test/config ]]; then cp -p .tools/ssh-test/config "$BACKUP"; else : > "$CREATED"; fi
  fi
  bash scripts/m06-ssh-fixture.sh up "$FIXTURE" "$FIXTURE_PORT" > /dev/null
  for _ in $(seq 50); do ssh-keyscan -p "$FIXTURE_PORT" -t ed25519 127.0.0.1 2>/dev/null | grep -q ed25519 && return 0; sleep 0.2; done
  echo "the fixture does not answer on 127.0.0.1:$FIXTURE_PORT" >&2; return 1
}

# `down` when this run ends, however it ends (unless REA_S13_KEEP_FIXTURE=1).
cleanup_on_exit() {
  [[ ${REA_S13_KEEP_FIXTURE:-} == 1 ]] && return 0
  trap 'bash "$SELF" down >/dev/null 2>&1 || true' EXIT
  trap 'exit 130' INT
  trap 'exit 143' TERM
}

case "${1:-}" in
  suite)
    out=${2:?out.json}
    cleanup_on_exit
    fixture_up
    wrapper "$W/hub" fxalias fxnouser; wrapper "$W/desk"
    : > "$W/hub/known_hosts"
    ssh-keyscan -p "$FIXTURE_PORT" -t ed25519 127.0.0.1 2>/dev/null > "$W/desk/known_hosts"
    node gateway/tests/m08-machines.mjs "$HUB_PORT" "$FIXTURE" "$FIXTURE_PORT" "$W/hub" "$W/desk" "$out"
    ;;
  web)
    shift
    cleanup_on_exit
    docker inspect "$FIXTURE" > /dev/null 2>&1 || fixture_up
    wrapper "$W/web"; : > "$W/web/known_hosts"
    bash scripts/m08-sandbox.sh destroy w3 > /dev/null 2>&1 || true
    PATH=$W/web/bin:$PATH REA_GW_WEB=$R/web/dist/web/browser REA_HUB_CONNECTORS=1 SHELL=$R/scripts/m08/neutral-shell.sh \
      bash scripts/m08-sandbox.sh hub-start w3 "$WEB_PORT" > /dev/null
    export REA_SSH_TARGET=rea@127.0.0.1:$FIXTURE_PORT
    REA_SSH_FPR=$(docker exec "$FIXTURE" ssh-keygen -lf /keys/ssh_host_ed25519_key.pub | awk '{print $2}'); export REA_SSH_FPR
    export REA_PW_JSON=${REA_PW_JSON:-$R/.tools/m08/s13/playwright-machines.json}
    specs=("$@"); [[ ${#specs[@]} -gt 0 ]] || specs=(m08-machines)
    set +e; bash web/e2e/run-m08.sh w3 "$WEB_PORT" chrome "${specs[@]}"; rc=$?; set -e
    bash scripts/m08-sandbox.sh hub-stop w3 > /dev/null 2>&1 || true
    bash scripts/m08-sandbox.sh destroy w3 > /dev/null 2>&1 || true
    exit $rc
    ;;
  up)
    fixture_up
    echo "fixture $FIXTURE on 127.0.0.1:$FIXTURE_PORT (take it down with: $0 down)"
    ;;
  wrapper)
    [[ ${2:-} =~ ^[a-z0-9]{1,12}$ ]] || { echo "wrapper <name>: 1-12 of a-z 0-9" >&2; exit 2; }
    wrapper "$W/$2"; echo "$W/$2"
    ;;
  down)
    bash scripts/m06-ssh-fixture.sh down "$FIXTURE" > /dev/null
    rm -rf "$W"
    if [[ -f $BACKUP ]]; then cp -p "$BACKUP" .tools/ssh-test/config && rm -f "$BACKUP"
    elif [[ -f $CREATED ]]; then rm -f .tools/ssh-test/config "$CREATED"; fi
    echo "fixture $FIXTURE removed; wrappers removed; .tools/ssh-test/config restored"
    ;;
  *) sed -n 2,27p "$0"; exit 2 ;;
esac
