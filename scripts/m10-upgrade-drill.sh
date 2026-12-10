#!/usr/bin/env bash
# OpTermix M10 S12: the Hub container upgrade drill 0.9.0 -> 0.10.0 (gate 15), with the CasaOS
# tile's container settings, on throwaway data. It also drills the later upgrades, which do not
# change the database (set REA_DRILL_OLD_IMAGE and REA_DRILL_NEW_IMAGE; see below).
#
#   scripts/m10-upgrade-drill.sh build   build optermix-hub:0.10.0-dev-uid1000 from this checkout
#                                        (HEAD plus the tracked working-tree changes, via
#                                        `git stash create`; refs untouched) with the capped
#                                        builder rea-capped (2 CPU, 4 GB)
#   scripts/m10-upgrade-drill.sh run     the drill; PASS/FAIL records into $EVID/drill.json
#   scripts/m10-upgrade-drill.sh clean   remove the drill's containers and work folder
#
# Run `build` and `run` through scripts/heavy.sh (one heavy job at a time on this host):
#   HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 3600 scripts/m10-upgrade-drill.sh build
#   HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 1200 scripts/m10-upgrade-drill.sh run
#
# Steps of `run`: a fixture made by the real 0.9.0 image (owner, a session, the Hub identity) ->
# the fixture COPIED (cp -a) to the folder the drill runs on; the original is never started again
# and is compared at the end -> the new image on the copy with REA_HUB_MOBILE=1: the same hub_id
# and Hub key fingerprint, hub.key byte-identical, the old session still valid, sign-in, schema 3,
# the pre-upgrade copy gateway-v2-<UTC>.db (0600, schema 2), phones allowed by the environment but
# off until the owner turns them on -> the 0.9.0 image refuses the migrated database -> rollback:
# the pre-upgrade copy with hub.key in a fresh folder runs under 0.9.0 with the same identity and
# session -> upgrade again.
#
# Isolation: containers named rea-m10-drill only, 127.0.0.1:18896 only, Docker's default bridge,
# data under .tools/m10/drill, core session rea-m10-drill inside the containers. It never uses the
# live app (project herdr-rea, container herdr-rea-gateway, 127.0.0.1:8792, /DATA/AppData/herdr-rea),
# CasaOS, 6dainas-cli or cloudflared: the live container is only inspected (image and start time,
# before and after). The 0.9.0 image is only run, never built or re-tagged.
set -euo pipefail
SELF=$(realpath -e "${BASH_SOURCE[0]}")
ROOT=$(cd "$(dirname "$SELF")/.." && pwd -P)
NAME=rea-m10-drill
PORT=${REA_DRILL_PORT:-18896}
OLD_IMAGE=${REA_DRILL_OLD_IMAGE:-optermix-hub:0.9.0-uid1000}
NEW_IMAGE=${REA_DRILL_NEW_IMAGE:-optermix-hub:0.10.0-dev-uid1000}
WORK=$ROOT/.tools/m10/drill
EVID=${REA_DRILL_EVID:-$ROOT/docs/evidence/m10/s12}
LIVE_CONTAINER=herdr-rea-gateway  # name-check: keep (the live CasaOS container, only inspected)
PASSWORD='m10 drill owner passphrase'
BASE=http://127.0.0.1:$PORT

die() { echo "m10-upgrade-drill: $*" >&2; exit 3; }
[[ $PORT =~ ^1889[0-9]$ ]] || die "REA_DRILL_PORT must be in 18890-18899"
# The upgrades this drill knows: 0.9.x -> 0.10.x (the database moves from schema 2 to 3), and
# from a 0.10.x or later to a later one, none of which changed the database so far (schema 3):
# for 0.11.0 -> 0.12.0, REA_DRILL_OLD_IMAGE=optermix-hub:0.11.0-uid1000
# REA_DRILL_NEW_IMAGE=optermix-hub:0.12.0-uid1000. A release that changes the schema gets a line
# of its own below; until it has one the drill fails on it, since it checks the schema it finds.
series() { local v=${1#optermix-hub:}; v=${v%-uid1000}; echo "${v%.*}" | cut -d. -f1,2; }
OLD_SERIES=$(series "$OLD_IMAGE"); NEW_SERIES=$(series "$NEW_IMAGE")
case "$OLD_SERIES>$NEW_SERIES" in
  "0.9>0.10") OLD_SCHEMA=2; NEW_SCHEMA=3 ;;
  0.1[0-9]'>'0.1[0-9])
    [[ ${OLD_SERIES#0.} -lt ${NEW_SERIES#0.} ]] || die "the new image must be a later release than the old one ($OLD_IMAGE -> $NEW_IMAGE)"
    OLD_SCHEMA=3; NEW_SCHEMA=3 ;;
  *) die "this drill knows 0.9.x -> 0.10.x and upgrades between 0.10.x and later releases (optermix-hub:<version>-uid1000), not $OLD_IMAGE -> $NEW_IMAGE" ;;
esac
case $NEW_IMAGE in optermix-hub:0.1[0-9].*-uid1000) ;; *) die "REA_DRILL_NEW_IMAGE must be optermix-hub:<version>-uid1000" ;; esac
case $OLD_IMAGE in optermix-hub:0.9.*-uid1000|optermix-hub:0.1[0-9].*-uid1000) ;; *) die "REA_DRILL_OLD_IMAGE must be optermix-hub:<version>-uid1000" ;; esac
[[ $(realpath -m "$EVID") =~ ^"$ROOT"/docs/evidence/m10/[a-z0-9-]+$ ]] || die "REA_DRILL_EVID must be a folder in docs/evidence/m10"
redact() { sed -e "s#$ROOT#<repo>#g" -e "s#$HOME#~#g"; }

cmd_build() {
  local rev head rc=0 ctx=$ROOT/.tools/m10/drill-ctx
  mkdir -p "$EVID" "$ROOT/.tools/m10"
  head=$(git -C "$ROOT" rev-parse HEAD)
  # The tracked working tree as a commit object (no ref, stash list or index change); HEAD when clean.
  rev=$(git -C "$ROOT" stash create 2>/dev/null || true); rev=${rev:-$head}
  rm -rf "$ctx"; mkdir -p "$ctx"
  git -C "$ROOT" archive "$rev" web gateway protocol/rea-protocol defaults/programs.json defaults/mods/files/ops.js \
    distribution/core-version LICENSE NOTICE.md deployment/self-host | tar -x -C "$ctx"
  trap 'docker buildx stop rea-capped >/dev/null 2>&1 || true; rm -rf "'"$ctx"'"' EXIT
  echo "build $NEW_IMAGE from $rev (HEAD $head; builder rea-capped: 2 CPU, 4 GB)"
  local started; started=$(date -Is)
  docker buildx build --builder rea-capped --load --progress plain \
    -f "$ctx/deployment/self-host/Dockerfile" --build-arg REA_UID=1000 \
    --label "org.opencontainers.image.revision=$rev" --label "org.opencontainers.image.version=${NEW_IMAGE#*:}" \
    -t "$NEW_IMAGE" "$ctx" 2>&1 | tee "$ROOT/.tools/m10/drill-build.log" | tail -n 25 || rc=$?
  python3 -I -c 'import json,sys; print(json.dumps({"label":"newly executed","command":"scripts/heavy.sh 3600 scripts/m10-upgrade-drill.sh build","started":sys.argv[1],"ended":sys.argv[2],"exit":int(sys.argv[3]),"image":sys.argv[4],"image_id":sys.argv[5],"head":sys.argv[6],"tree":sys.argv[7]},indent=1))' \
    "$started" "$(date -Is)" "$rc" "$NEW_IMAGE" "$(docker image inspect -f '{{.Id}}' "$NEW_IMAGE" 2>/dev/null || echo none)" "$head" "$rev" > "$EVID/drill-build.json"
  return "$rc"
}

cmd_clean() {
  docker rm -f "$NAME" >/dev/null 2>&1 || true
  rm -rf "$WORK"
  [[ -z $(docker ps -aq --filter "name=^${NAME}$") && ! -e $WORK ]] && echo "clean: nothing of the drill is left"
}

# ---- records -----------------------------------------------------------------------------------
REC=; FAILS=0; PASSES=0
rec() { # rec <step> <PASS|FAIL|NOTE> <detail>
  python3 -I -c 'import json,sys; print(json.dumps({"step":sys.argv[1],"result":sys.argv[2],"detail":sys.argv[3]}))' "$1" "$2" "$(printf '%s' "$3" | redact)" >> "$REC"
  printf '%s  %s: %s\n' "$2" "$1" "$(printf '%s' "$3" | redact)"
  case $2 in PASS) PASSES=$((PASSES+1)) ;; NOTE) ;; *) FAILS=$((FAILS+1)) ;; esac
}
check() { # check <step> <detail> <test command...>
  local step=$1 detail=$2; shift 2
  if "$@"; then rec "$step" PASS "$detail"; else rec "$step" FAIL "$detail"; fi
}
# The schema version SQLite keeps in the file header (user_version, 4 bytes big-endian at 60).
schema_of() { od -An -tu1 -j60 -N4 "$1" | awk '{print $1*16777216 + $2*65536 + $3*256 + $4}'; }
hub_field() { curl -fsS -m 5 "$BASE/api/v2/hub" | python3 -I -c 'import json,sys; print(json.load(sys.stdin).get(sys.argv[1],""))' "$1"; }

start() { # start <image> <folder> [KEY=value ...]: the tile's container settings on a drill folder
  local image=$1 dir=$2; shift 2
  local env=(); local kv; for kv in "$@"; do env+=(-e "$kv"); done
  docker rm -f "$NAME" >/dev/null 2>&1 || true
  docker run -d --name "$NAME" -p "127.0.0.1:$PORT:8787" --read-only --cap-drop ALL \
    --security-opt no-new-privileges:true --pids-limit 512 --memory 2g --cpus 2 --stop-timeout 20 \
    --tmpfs /tmp:size=256m,mode=1777 --tmpfs /run/rea:size=16m,mode=0700,uid=1000,gid=1000 \
    -v "$dir/data:/data" -v "$dir/home:/home/rea" -v "$dir/workspace:/workspace" \
    -e REA_GW_ORIGINS="$BASE" -e REA_GW_COOKIE_SECURE=0 -e REA_GW_SESSION_HOURS=12 -e REA_GW_IDLE_MINUTES=120 \
    -e REA_GW_CORE_SESSION=rea-m10-drill -e REA_GW_LOG_SETUP_TOKEN=1 -e REA_HUB_CONNECTORS=0 \
    -e REA_HUB_NAME="OpTermix Hub" "${env[@]}" "$image" >/dev/null
}
up() { # up <seconds>: the Hub answers its public identity
  local i; for ((i = 0; i < $1 * 2; i++)); do curl -fsS -m 2 "$BASE/api/v2/hub" >/dev/null 2>&1 && return 0; sleep 0.5; done; return 1
}
stop() { docker stop -t 20 "$NAME" >/dev/null 2>&1 || true; }
login() { # login <cookie jar>: 200 when the owner's password is taken
  curl -sS -m 10 -o /dev/null -w '%{http_code}' -c "$1" -X POST "$BASE/api/v1/auth/login" -H "origin: $BASE" \
    -H 'content-type: application/json' -d "{\"username\":\"owner\",\"password\":\"$PASSWORD\"}"
}
authed() { # authed <cookie jar> <path>: the HTTP status of a request with that session
  curl -sS -m 10 -o "$WORK/last.json" -w '%{http_code}' -b "$1" -H "origin: $BASE" "$BASE$2"
}
live_state() { docker inspect -f '{{.Image}} {{.State.StartedAt}}' "$LIVE_CONTAINER" 2>/dev/null || echo "not present"; }

cmd_run() {
  docker image inspect "$OLD_IMAGE" >/dev/null 2>&1 || die "$OLD_IMAGE is not on this host"
  docker image inspect "$NEW_IMAGE" >/dev/null 2>&1 || die "$NEW_IMAGE is not on this host: run build first"
  [[ ! -e $WORK ]] || die "${WORK#"$ROOT"/} exists: run clean first"
  ss -ltn 2>/dev/null | grep -q "127.0.0.1:$PORT " && die "127.0.0.1:$PORT is in use"
  mkdir -p "$EVID" "$WORK"; REC=$WORK/records.jsonl; : > "$REC"
  local started live_before; started=$(date -Is); live_before=$(live_state)
  trap 'docker rm -f "$NAME" >/dev/null 2>&1 || true' EXIT
  local F=$WORK/fixture C=$WORK/copy R=$WORK/rollback d
  for d in "$F" "$C" "$R"; do mkdir -p "$d"/{data,home,workspace}; done

  # 1. The fixture: the real old image, an owner, a session.
  start "$OLD_IMAGE" "$F"
  check fixture-up "the $OLD_SERIES image answers on 127.0.0.1:$PORT" up 60
  local token code
  token=$(cat "$F/data/setup-token" 2>/dev/null || true)
  code=$(curl -sS -m 10 -o /dev/null -w '%{http_code}' -X POST "$BASE/api/v1/setup" -H "origin: $BASE" -H 'content-type: application/json' \
    -d "{\"token\":\"$token\",\"username\":\"owner\",\"password\":\"$PASSWORD\"}")
  check fixture-owner "the owner account is created with the setup token ($code)" test "$code" = 200
  code=$(login "$WORK/old.jar"); check fixture-session "the owner signs in on $OLD_SERIES ($code)" test "$code" = 200
  local id fpr ver
  id=$(hub_field hub_id); fpr=$(hub_field hub_fpr); ver=$(hub_field version)
  check fixture-version "the fixture Hub is $OLD_SERIES.x (version $ver, $id, key $fpr)" test "${ver#"$OLD_SERIES".}" != "$ver"
  stop
  check fixture-schema "the fixture database is schema $OLD_SCHEMA ($(schema_of "$F/data/gateway.db"))" test "$(schema_of "$F/data/gateway.db")" = "$OLD_SCHEMA"
  local fixture_sum; fixture_sum=$(cd "$F" && find data -type f ! -name '*-wal' ! -name '*-shm' -exec sha256sum {} + | sort -k2 | sha256sum | cut -d' ' -f1)

  # 2. The copy the drill runs on.
  rm -rf "$C"; cp -a "$F" "$C"

  # 3. Upgrade: the new image on the copy, phones allowed by the environment.
  start "$NEW_IMAGE" "$C" REA_HUB_MOBILE=1
  check upgrade-up "the new image answers on the $OLD_SERIES data" up 90
  ver=$(hub_field version)
  check upgrade-version "it reports version $NEW_SERIES.x ($ver)" test "${ver#"$NEW_SERIES".}" != "$ver"
  check upgrade-identity "the same hub_id and Hub key fingerprint ($(hub_field hub_id), $(hub_field hub_fpr))" test "$(hub_field hub_id) $(hub_field hub_fpr)" = "$id $fpr"
  check upgrade-key "hub.key is byte-identical" cmp -s "$F/data/hub.key" "$C/data/hub.key"
  local copy; copy=$(find "$C/data" -name "gateway-v$OLD_SCHEMA-*.db" | head -1)
  if [[ $OLD_SCHEMA != "$NEW_SCHEMA" ]]; then
    check upgrade-backup "a pre-upgrade copy was written (${copy#"$C"/})" test -n "$copy"
    if [[ -n $copy ]]; then
      check upgrade-backup-mode "the copy is readable by the Hub's account only ($(stat -c %a "$copy"))" test "$(stat -c %a "$copy")" = 600
      check upgrade-backup-schema "the copy is a schema-$OLD_SCHEMA database ($(schema_of "$copy"))" test "$(schema_of "$copy")" = "$OLD_SCHEMA"
    fi
  else
    check upgrade-no-migration "the database is not migrated: no pre-upgrade copy is written" test -z "$copy"
  fi
  code=$(authed "$WORK/old.jar" /api/v2/settings/ecosystem)
  check upgrade-session "the session made on $OLD_SERIES is still valid ($code)" test "$code" = 200
  local mobile; mobile=$(python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); print(d.get("mobile_env"), d.get("mobile_enabled"))' "$WORK/last.json" 2>/dev/null || echo "? ?")
  check upgrade-mobile-off "phones are allowed by the environment and off until the owner turns them on (mobile_env, mobile_enabled: $mobile)" test "$mobile" = "True False"
  code=$(login "$WORK/new.jar"); check upgrade-login "the owner signs in on $NEW_SERIES with the same password ($code)" test "$code" = 200
  local health; health=$(docker inspect -f '{{if .State.Health}}{{.State.Health.Status}}{{else}}no health check{{end}}' "$NAME")
  rec upgrade-health NOTE "container state $(docker inspect -f '{{.State.Status}}' "$NAME"), health: $health"
  stop
  # Read after the stop: while the Hub runs, the new header may still be in the write-ahead log.
  check upgrade-schema "the database is schema $NEW_SCHEMA once the Hub stopped ($(schema_of "$C/data/gateway.db"))" test "$(schema_of "$C/data/gateway.db")" = "$NEW_SCHEMA"

  if [[ $OLD_SCHEMA == "$NEW_SCHEMA" ]]; then
    # 4. No migration: going back is starting the old image on the same data, with nothing restored.
    start "$OLD_IMAGE" "$C"
    check rollback-up "the $OLD_SERIES image answers on the data the new image ran on" up 60
    check rollback-identity "the same hub_id and Hub key fingerprint" test "$(hub_field hub_id) $(hub_field hub_fpr)" = "$id $fpr"
    code=$(authed "$WORK/old.jar" /api/v2/settings/ecosystem); check rollback-session "the first session is still valid under $OLD_SERIES ($code)" test "$code" = 200
    code=$(authed "$WORK/new.jar" /api/v2/settings/ecosystem); check rollback-new-session "a session made on $NEW_SERIES is valid under $OLD_SERIES too ($code)" test "$code" = 200
    stop
    # 5. And forward again.
    start "$NEW_IMAGE" "$C" REA_HUB_MOBILE=1
    check again-up "the new image answers again" up 90
    check again-identity "the same hub_id and Hub key fingerprint" test "$(hub_field hub_id) $(hub_field hub_fpr)" = "$id $fpr"
    stop
    check again-schema "schema $NEW_SCHEMA once the Hub stopped ($(schema_of "$C/data/gateway.db"))" test "$(schema_of "$C/data/gateway.db")" = "$NEW_SCHEMA"
    copy=
  else
  # 4. The old image does not open the migrated database.
  start "$OLD_IMAGE" "$C"
  if up 15; then rec rollback-refused FAIL "the $OLD_SERIES image served the schema-$NEW_SCHEMA database"; else
    rec rollback-refused PASS "the $OLD_SERIES image does not serve the schema-$NEW_SCHEMA database: $(docker logs "$NAME" 2>&1 | grep -iE 'schema|newer|version' | tail -1 | cut -c1-200)"
  fi
  stop
  fi

  # 5. Rollback (a migrated database): the pre-upgrade copy and hub.key in a fresh folder, under the old image.
  if [[ -n $copy ]]; then
    cp -a "$copy" "$R/data/gateway.db"; cp -a "$C/data/hub.key" "$R/data/hub.key"
    start "$OLD_IMAGE" "$R"
    check rollback-up "the $OLD_SERIES image answers on the restored copy" up 60
    check rollback-identity "the same hub_id and Hub key fingerprint" test "$(hub_field hub_id) $(hub_field hub_fpr)" = "$id $fpr"
    code=$(authed "$WORK/old.jar" /api/v2/settings/ecosystem); check rollback-session "the $OLD_SERIES session is valid again ($code)" test "$code" = 200
    stop
    # 6. Upgrade again from the restored data.
    start "$NEW_IMAGE" "$R" REA_HUB_MOBILE=1
    check again-up "the new image answers on the restored data" up 90
    stop
    check again-schema "schema $NEW_SCHEMA again once the Hub stopped ($(schema_of "$R/data/gateway.db"))" test "$(schema_of "$R/data/gateway.db")" = "$NEW_SCHEMA"
  fi

  # 7. The fixture was never started again, and the live app was not touched.
  local now_sum; now_sum=$(cd "$F" && find data -type f ! -name '*-wal' ! -name '*-shm' -exec sha256sum {} + | sort -k2 | sha256sum | cut -d' ' -f1)
  check fixture-untouched "the fixture's files are as they were" test "$now_sum" = "$fixture_sum"
  check live-untouched "the live container is as it was ($(live_state | cut -c1-60))" test "$(live_state)" = "$live_before"
  docker rm -f "$NAME" >/dev/null 2>&1 || true

  python3 -I - "$REC" "$EVID/drill.json" "$started" "$(date -Is)" "$OLD_IMAGE" "$NEW_IMAGE" "$(docker image inspect -f '{{.Id}}' "$NEW_IMAGE")" <<'PY'
import json, sys
rec, out, started, ended, old, new, new_id = sys.argv[1:8]
steps = [json.loads(l) for l in open(rec)]
json.dump({"label": "newly executed", "command": "scripts/heavy.sh 1200 scripts/m10-upgrade-drill.sh run", "started": started, "ended": ended,
           "old_image": old, "new_image": new, "new_image_id": new_id,
           "pass": sum(s["result"] == "PASS" for s in steps), "fail": sum(s["result"] == "FAIL" for s in steps), "steps": steps}, open(out, "w"), indent=1)
PY
  echo "drill: $PASSES pass, $FAILS fail -> ${EVID#"$ROOT"/}/drill.json"
  rm -rf "$WORK"
  return $((FAILS > 0))
}

case ${1:-} in
  build) cmd_build ;;
  run) cmd_run ;;
  clean) cmd_clean ;;
  *) sed -n '2,12p' "$SELF"; exit 2 ;;
esac
