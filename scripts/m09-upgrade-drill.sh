#!/usr/bin/env bash
# OpTermix M09 S7: the Hub upgrade drill 0.8.0 -> 0.9.0 (gate 13), on a copied fixture with the
# CasaOS tile's layout, in a throwaway compose project.
#
#   scripts/m09-upgrade-drill.sh build          build optermix-hub:0.9.0-dev-uid1000 from this
#                                               checkout (HEAD plus the tracked working-tree
#                                               changes, via `git stash create`; refs untouched)
#                                               with the capped builder rea-capped (2 CPU, 4 GB)
#   scripts/m09-upgrade-drill.sh run            the drill; PASS/FAIL records into
#                                               $REA_DRILL_EVID/drill-casaos.json
#   scripts/m09-upgrade-drill.sh clean          remove the drill project, network and work folder
#   scripts/m09-upgrade-drill.sh scripts-test   offline checks of install.sh/backup.sh/restore.sh
#                                               and compose.yaml (fake docker; no Docker call)
#
# Run `build` and `run` through scripts/heavy.sh (one heavy job at a time on this host):
#   HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 3600 scripts/m09-upgrade-drill.sh build
#   HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 1800 scripts/m09-upgrade-drill.sh run
#
# Steps of `run`: compose files generated from the real CasaOS file of v0.8.0 (git tag) and of
# this tree (same app id, container name, data folders, port, network; only image, Hub name and
# tile texts differ) -> a fixture made by the real 0.8.0 image (owner, a session, Hub identity,
# a workspace file) -> the fixture COPIED (cp -a) to the folder the drill runs on; the original is
# never started again and is compared at the end -> 0.8.0 on the copy, backup.sh -> upgrade to
# the new image: owner session cookie still valid, owner sign-in, the same hub_id and Hub key
# fingerprint, hub.key byte-identical, no database migration, the same core id, health check
# healthy, the new paths and the 0.8.0 compat links in the image -> backup.sh on 0.9.0 ->
# rollback to the 0.8.0 image (old file) and in place (new file, image line set back) -> restore.sh
# of the 0.9.0 backup on 0.8.0 -> upgrade again -> database at rest.
#
# Isolation: project rea-m09-drill only, 127.0.0.1:18890-18899 only, network 172.31.197.0/24
# (this host's default address pools are used up), data under .tools/m09/<folder>/drill, core
# session rea-m09-drill inside the containers. It refuses and never uses the live app (project
# herdr-rea, container herdr-rea-gateway, 127.0.0.1:8792, /DATA/AppData/herdr-rea), CasaOS,
# 6dainas-cli or cloudflared. The 0.8.0 image is only run, never built or re-tagged.
set -euo pipefail
SELF=$(realpath -e "${BASH_SOURCE[0]}")
ROOT=$(cd "$(dirname "$SELF")/.." && pwd -P)
PROJECT=rea-m09-drill
PORT=${REA_DRILL_PORT:-18892}
SLICE=${REA_DRILL_SLICE:-s7}
BASE_DIR=${REA_DRILL_BASE:-$ROOT/.tools/m09/s7}
EVID=${REA_DRILL_EVID:-$ROOT/docs/evidence/m09/s7}
EXPECT_VERSION=${REA_DRILL_EXPECT_VERSION:-}
# The rollback image: the 0.8.0 release image (the same image id as the GHCR copy
# ghcr.io/iampmpksamy/herdr-rea-gateway:0.8.0-uid1000).
OLD_IMAGE=${REA_DRILL_OLD_IMAGE:-herdr-rea-gateway:0.8.0-uid1000}  # name-check: keep (0.8.0 image)
NEW_IMAGE=${REA_DRILL_NEW_IMAGE:-optermix-hub:0.9.0-dev-uid1000}
OLD_REF=${REA_DRILL_OLD_REF:-v0.8.0}
SUBNET=172.31.197.0/24
NET_GW=172.31.197.1
CORE_SESSION=rea-m09-drill
LIVE_CONTAINER=herdr-rea-gateway  # name-check: keep (the live CasaOS container, only inspected)

die() { echo "m09-upgrade-drill: $*" >&2; exit 3; }
[[ $PORT =~ ^1889[0-9]$ ]] || die "REA_DRILL_PORT must be in 18890-18899"
[[ $SLICE =~ ^(s[0-9]{1,2}|release|integration)$ ]] || die "REA_DRILL_SLICE must look like s7 (or be release or integration)"
[[ ${REA_DRILL_OVERWRITE:-0} =~ ^[01]$ ]] || die "REA_DRILL_OVERWRITE must be 0 or 1"
[[ -z $EXPECT_VERSION || $EXPECT_VERSION =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "REA_DRILL_EXPECT_VERSION must be x.y.z"
case $NEW_IMAGE in optermix-hub:*-uid1000) ;; *) die "REA_DRILL_NEW_IMAGE must be optermix-hub:<version>-uid1000" ;; esac
case $OLD_IMAGE in *:latest|optermix-hub:*) die "refusing rollback image $OLD_IMAGE" ;; esac
[[ $(realpath -m "$BASE_DIR") =~ ^"$ROOT"/\.tools/m09/[a-z0-9-]+$ ]] || die "REA_DRILL_BASE must be a folder directly in .tools/m09"
[[ $(realpath -m "$EVID") =~ ^"$ROOT"/docs/evidence/m09/[a-z0-9-]+(/[a-z0-9-]+){0,2}$ ]] || die "REA_DRILL_EVID must be inside docs/evidence/m09"
BASE_DIR=$(realpath -m "$BASE_DIR"); WORK=$BASE_DIR/drill; EVID=$(realpath -m "$EVID")

dc() { local f=$1; shift; docker compose -p "$PROJECT" -f "$f" "$@"; }
never_overwrite() {
  [[ ! -e $1 || ${REA_DRILL_OVERWRITE:-0} == 1 ]] || die "${1#"$ROOT"/} exists: set REA_DRILL_SLICE, REA_DRILL_BASE and REA_DRILL_EVID to folders of this run, or REA_DRILL_OVERWRITE=1 to replace it"
}
drill_env() { compgen -e | grep -E '^REA_DRILL_' | while read -r v; do printf '%s=%s ' "$v" "${!v}"; done; }
redact() { sed -e "s#$ROOT#<repo>#g" -e "s#$HOME#~#g"; }

cmd_build() {
  never_overwrite "$EVID/build.json"
  local rev head started rc=0
  CTX=$BASE_DIR/ctx  # global: the EXIT trap runs after this function returned
  started=$(date -Is)
  head=$(git -C "$ROOT" rev-parse HEAD)
  # The tracked working tree as a commit object (no ref, stash list or index change); HEAD when clean.
  rev=$(git -C "$ROOT" stash create 2>/dev/null || true); rev=${rev:-$head}
  rm -rf "$CTX"; mkdir -p "$CTX" "$EVID"
  git -C "$ROOT" archive "$rev" web gateway protocol/rea-protocol defaults/programs.json defaults/mods/files/ops.js \
    distribution/core-version LICENSE NOTICE.md deployment/self-host | tar -x -C "$CTX"
  trap 'docker buildx stop rea-capped >/dev/null 2>&1 || true; rm -rf "$CTX"' EXIT
  echo "build $NEW_IMAGE from $rev (HEAD $head; builder rea-capped: 2 CPU, 4 GB)"
  docker buildx build --builder rea-capped --load --progress plain \
    -f "$CTX/deployment/self-host/Dockerfile" --build-arg REA_UID=1000 \
    --label "org.opencontainers.image.revision=$rev" --label "org.opencontainers.image.version=${NEW_IMAGE#*:}" \
    -t "$NEW_IMAGE" "$CTX" 2>&1 | tee "$BASE_DIR/build.log" | tail -n 40 || rc=$?  # pipefail: buildx's own status
  local id size
  id=$(docker image inspect -f '{{.Id}}' "$NEW_IMAGE" 2>/dev/null || echo none)
  size=$(docker image inspect -f '{{.Size}}' "$NEW_IMAGE" 2>/dev/null || echo 0)
  python3 -I -c 'import json,sys; print(json.dumps({"label": "newly executed", "slice": sys.argv[1], "command": "HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 3600 scripts/m09-upgrade-drill.sh build", "started": sys.argv[2], "ended": sys.argv[3], "exit": int(sys.argv[4]), "image": sys.argv[5], "image_id": sys.argv[6], "image_size_bytes": int(sys.argv[7]), "head": sys.argv[8], "context_revision": sys.argv[9], "context_revision_is": "HEAD" if sys.argv[8] == sys.argv[9] else "git stash create: HEAD plus the tracked working-tree changes (S7, not yet committed)", "builder": "rea-capped (docker-container, cpu-quota 200000/100000 = 2 CPU, memory 4g)", "build_arg": "REA_UID=1000"}, indent=1))' \
    "$SLICE" "$started" "$(date -Is)" "$rc" "$NEW_IMAGE" "$id" "$size" "$head" "$rev" > "$EVID/build.json"
  return "$rc"
}

cmd_clean() {
  local f
  for f in "$WORK"/compose-*.json; do
    [[ -f $f ]] && dc "$f" down -v --remove-orphans >/dev/null 2>&1 || true
  done
  docker ps -aq --filter "label=com.docker.compose.project=$PROJECT" | xargs -r docker rm -f >/dev/null
  docker volume ls -q --filter "label=com.docker.compose.project=$PROJECT" | xargs -r docker volume rm >/dev/null
  docker network rm "${PROJECT}_hub" >/dev/null 2>&1 || true
  if [[ -e $WORK ]]; then
    # Files the containers made belong to uid 1000 (this account on this host); anything else
    # is removed with a throwaway container that owns nothing outside the folder.
    rm -rf "$WORK" 2>/dev/null || docker run --rm --network none -v "$WORK:/w" debian:bookworm-slim sh -c 'rm -rf /w/* /w/.[!.]*' && rm -rf "$WORK"
  fi
  local left
  left=$( { docker ps -aq --filter "label=com.docker.compose.project=$PROJECT"; docker volume ls -q --filter "label=com.docker.compose.project=$PROJECT"; docker network ls -q --filter "name=^${PROJECT}_"; } | wc -l)
  echo "clean: $left drill containers/volumes/networks left; folder $([[ -e $WORK ]] && echo kept || echo removed)"
  [[ $left == 0 && ! -e $WORK ]]
}

# ---- records -----------------------------------------------------------------------------------
REC=
FAILS=0
PASSES=0
rec() { # rec <step> <PASS|FAIL|NOTE> <detail> [extra json object]
  python3 -I -c 'import json,sys; e=json.loads(sys.argv[4]) if len(sys.argv)>4 and sys.argv[4] else {}; print(json.dumps({"step":sys.argv[1],"result":sys.argv[2],"detail":sys.argv[3],**e}))' "$@" >> "$REC"
  printf '%s  %s: %s\n' "$2" "$1" "$3"
  case $2 in PASS) PASSES=$((PASSES+1)) ;; NOTE) ;; *) FAILS=$((FAILS+1)) ;; esac
}
is() { if "$@"; then echo PASS; else echo FAIL; fi; }
yn() { if "$@"; then echo yes; else echo no; fi; }

# ---- http --------------------------------------------------------------------------------------
URL=
ORIGIN=
ST=
req() { # req <method> <path> <json body or ""> <cookie or ""> <csrf or ""> [curl args...]
  local m=$1 p=$2 b=$3 ck=$4 cs=$5
  shift 5
  local a=(-sS -o "$WORK/body" -D "$WORK/hdr" -w '%{http_code}' -X "$m" --max-time 30)
  if [[ -n $ORIGIN ]]; then a+=(-H "Origin: $ORIGIN"); fi
  if [[ -n $ck ]]; then a+=(-H "Cookie: $ck"); fi
  if [[ -n $cs ]]; then a+=(-H "X-CSRF-Token: $cs"); fi
  if [[ -n $b ]]; then a+=(-H 'Content-Type: application/json' --data-binary "$b"); fi
  ST=$(curl "${a[@]}" "$@" "$URL$p" 2>/dev/null) || ST=000
}
jb() { jq -r "$1" "$WORK/body" 2>/dev/null || true; }
LCOOKIE=
login() { # login <password>: sets ST, LCOOKIE
  req POST /api/v1/auth/login "$(jq -cn --arg p "$1" '{username:"owner",password:$p}')" "" ""
  LCOOKIE=$(grep -i '^set-cookie:' "$WORK/hdr" | head -n1 | sed -E 's/^[Ss]et-[Cc]ookie: *([^;]*).*/\1/' | tr -d '\r' || true)
}
wait_up() { # wait_up <compose file>: the gateway answers /api/v1/health
  local i
  for i in $(seq 120); do
    if [[ -n $(dc "$1" ps -q gateway) ]] && curl -fsS --max-time 2 "$URL/api/v1/health" >/dev/null 2>&1; then return 0; fi
    sleep 1
  done
  return 1
}
wait_healthy() { # wait_healthy <container id>: Docker's HEALTHCHECK (the image's own command) says healthy
  local i s
  for i in $(seq 75); do
    s=$(docker inspect -f '{{if .State.Health}}{{.State.Health.Status}}{{else}}none{{end}}' "$1" 2>/dev/null || echo gone)
    [[ $s == healthy ]] && { echo healthy; return 0; }
    [[ $s == unhealthy || $s == none || $s == gone ]] && { echo "$s"; return 1; }
    sleep 2
  done
  echo "$s"; return 1
}
hub_facts() { # "<hub_id> <hub_fpr> <version> <name>" from GET /api/v2/hub
  req GET /api/v2/hub "" "" ""
  [[ $ST == 200 ]] || { echo "- - - -"; return; }
  printf '%s %s %s %s\n' "$(jb .hub_id)" "$(jb .hub_fpr)" "$(jb .version)" "$(jb .name)"
}

# ---- data facts --------------------------------------------------------------------------------
data_ls() { # data_ls <folder>: JSON {name: {sha256, mode, size}} of the data folder's files
  python3 -I - "$1" <<'PY'
import hashlib, json, os, sys
d = sys.argv[1]
out = {}
for n in sorted(os.listdir(d)):
    p = os.path.join(d, n)
    st = os.lstat(p)
    if os.path.isfile(p):
        out[n] = {"sha256": hashlib.sha256(open(p, "rb").read()).hexdigest(), "mode": oct(st.st_mode & 0o777)[2:], "size": st.st_size}
    else:
        out[n] = {"sha256": "dir", "mode": oct(st.st_mode & 0o777)[2:], "size": 0}
print(json.dumps(out))
PY
}
DIGEST_PY='
import hashlib, json, sqlite3, sys, shutil, tempfile, os
src, keyfile = sys.argv[1], sys.argv[2]
t = tempfile.mkdtemp()
for s in ("", "-wal"):
    if os.path.exists(src + s): shutil.copy(src + s, os.path.join(t, "g.db" + s))
c = sqlite3.connect(os.path.join(t, "g.db"))
h = lambda rows: hashlib.sha256(json.dumps(rows, sort_keys=True).encode()).hexdigest()
out = {"user_version": c.execute("PRAGMA user_version").fetchone()[0],
       "integrity": c.execute("PRAGMA integrity_check").fetchone()[0]}
try:
    key = json.load(open(keyfile))
except FileNotFoundError:
    key = {"sessions": [r[0] for r in c.execute("SELECT id FROM sessions ORDER BY id")]}
    json.dump(key, open(keyfile, "w"))
out["owner_digest"] = h(c.execute("SELECT id, username, hash, created FROM owner ORDER BY id").fetchall())
q = "SELECT id, csrf, created, expires, user_agent, address, revoked FROM sessions WHERE id IN (%s) ORDER BY id" % ",".join("?" * len(key["sessions"]))
rows = c.execute(q, key["sessions"]).fetchall() if key["sessions"] else []
out["fixture_sessions_found"] = len(rows)
out["fixture_sessions_digest"] = h(rows)
r = c.execute("SELECT hub_id, name, connectors_enabled FROM hub").fetchone()
out["hub_row"] = {"hub_id": r[0], "name": r[1], "connectors_enabled": r[2]}
out["db_migrated_audit_rows"] = c.execute("SELECT COUNT(*) FROM audit WHERE event = \"db_migrated\"").fetchone()[0]
print(json.dumps(out))
shutil.rmtree(t)
'
digest() { python3 -I -c "$DIGEST_PY" "$1/gateway.db" "$WORK/fixture-key.json"; }
core_id() { # the Hub core's CoreInfo.id, from `hello` inside the running container
  dc "$1" exec -T gateway sh -c 'printf "%s\n" "{\"jsonrpc\":\"2.0\",\"id\":0,\"method\":\"hello\",\"params\":{}}" | HC_SESSION="$REA_GW_CORE_SESSION" timeout 15 hc connect 2>/dev/null | head -n1' \
    | jq -r '.result.core.id // empty' 2>/dev/null || true
}
short() { if [[ -n ${1-} ]]; then printf '%s' "$1" | sha256sum | cut -c1-12; fi; }
# m08-sandbox.sh snapshot as three digests: "<core> <info> <history>". core = the person's
# herdr-core sockets and state names (must not change); info = their desktop config and keyring
# files (their own desktop may write them); history = ~/.bash_history size and mtime.
core_snap() {
  M08_SANDBOX_ROOT=$BASE_DIR/sb "$ROOT/scripts/m08-sandbox.sh" snapshot 2>/dev/null | python3 -I -c 'import hashlib, json, sys
d = json.load(sys.stdin)
h = lambda x: hashlib.sha256(json.dumps(x, sort_keys=True).encode()).hexdigest()
hist = d.get("shell_history", [{}])[0]
print(h({k: d[k] for k in ("strict", "person_core_runtime", "person_core_state")}), h(d["info"]), h(d.get("shell_history")), len(d["strict"]), hist.get("size", "-"), hist.get("mtime_ns", "-"))' 2>/dev/null || echo "none none none 0 - -"
}

# ---- compose files ----------------------------------------------------------------------------
TRANSFORM_PY='
import json, sys
stage, raw, out, binds, port, image, session, subnet, gw = sys.argv[1:10]
c = json.load(open(raw))
def fail(m): sys.exit("transform: " + m)
c = {k: v for k, v in c.items() if not k.startswith("x-")}
c["name"] = "rea-m09-drill"
if list(c["services"]) != ["gateway"]: fail("unexpected services %s" % list(c["services"]))
g = {k: v for k, v in c["services"]["gateway"].items() if not k.startswith("x-") and k not in ("container_name", "build", "labels")}
c["services"]["gateway"] = g
env = g["environment"]
cfg = c["networks"]["hub"]["ipam"]["config"][0]
cfg["subnet"], cfg["gateway"] = subnet, gw
c["networks"]["hub"].pop("name", None)
env["REA_GW_TRUSTED_PROXIES"] = gw + "/32"
env["REA_GW_CORE_SESSION"] = session
g["image"], g["pull_policy"] = image, "never"
for p in g["ports"]:
    if p["target"] != 8787: fail("unexpected port")
    p["published"], p["host_ip"] = port, "127.0.0.1"
for v in g["volumes"]:
    if v["type"] != "bind" or not v["source"].startswith("/DATA/AppData/herdr-rea/"): fail("unexpected volume %s" % v)
    v["source"] = binds + "/" + v["source"].rsplit("/", 1)[1]
text = json.dumps(c)
for bad in ("/DATA/", "herdr-rea_", "container_name", "6dainas-os", "\"8792\"", "herdr-rea-web", "172.31.92."):
    if bad in text: fail("the drill file still contains " + bad)
json.dump(c, open(out, "w"), indent=1)
'
# Facts of the real files: the 0.9.0 tile keeps every 0.8.0 setting but image, Hub name and texts.
# Their JSON comes from `docker compose config` WITHOUT -p (read-only, no daemon call), so `name`
# is the files' own app id; with -p it would be the drill project's name (integration review).
FACTS_PY='
import json, sys
old, new = json.load(open(sys.argv[1])), json.load(open(sys.argv[2]))
go, gn = old["services"]["gateway"], new["services"]["gateway"]
eo, en = go["environment"], gn["environment"]
strip = lambda g: {k: v for k, v in g.items() if k not in ("image", "environment", "labels")}
ck = {}
ck["app id (name) herdr-rea, as in 0.8.0"] = new["name"] == old["name"] == "herdr-rea"
ck["x-casaos store_app_id herdr-rea, as in 0.8.0"] = new["x-casaos"]["store_app_id"] == old["x-casaos"]["store_app_id"] == "herdr-rea"
ck["container_name herdr-rea-gateway, as in 0.8.0"] = gn.get("container_name") == go.get("container_name") == "herdr-rea-gateway"
ck["the three data binds under /DATA/AppData/herdr-rea, as in 0.8.0"] = gn["volumes"] == go["volumes"] and sorted(v["source"] for v in gn["volumes"]) == ["/DATA/AppData/herdr-rea/" + x for x in ("data", "home", "workspace")]
ck["published on 127.0.0.1:8792 -> 8787, as in 0.8.0"] = gn["ports"] == go["ports"] and [(p.get("host_ip"), str(p.get("published")), p.get("target")) for p in gn["ports"]] == [("127.0.0.1", "8792", 8787)]
ck["network hub 172.31.92.0/24 gw .1, as in 0.8.0"] = new["networks"] == old["networks"] and new["networks"]["hub"]["ipam"]["config"][0] == {"subnet": "172.31.92.0/24", "gateway": "172.31.92.1"}
ck["core session herdr-rea-web, as in 0.8.0"] = en.get("REA_GW_CORE_SESSION") == eo.get("REA_GW_CORE_SESSION") == "herdr-rea-web"
ck["every other service setting unchanged (limits, tmpfs, read-only, caps, restart, user)"] = strip(gn) == strip(go)
ck["environment unchanged except REA_HUB_NAME"] = {k: v for k, v in en.items() if k != "REA_HUB_NAME"} == {k: v for k, v in eo.items() if k != "REA_HUB_NAME"}
ck["REA_HUB_NAME is OpTermix Hub (was " + str(eo.get("REA_HUB_NAME")) + ")"] = en.get("REA_HUB_NAME") == "OpTermix Hub"
ck["image optermix-hub:0.9.0-uid1000 (was " + go["image"] + ")"] = gn["image"] == "optermix-hub:0.9.0-uid1000"
ck["pull_policy never"] = gn.get("pull_policy") == "never"
xo, xn = old["x-casaos"], new["x-casaos"]
ck["title OpTermix"] = xn["title"] == {"en_us": "OpTermix"}
ck["developer and description name OpTermix"] = "OpTermix" in xn["developer"] and xn["description"]["en_us"].startswith("OpTermix ")
ck["tile icon and thumbnail are new (the OpTermix mark, S6)"] = xn["icon"].startswith("data:image/svg+xml") and xn["thumbnail"].startswith("data:image/svg+xml") and xn["icon"] != xo["icon"]
ck["hostname, scheme, port_map, index, main unchanged"] = all(xn[k] == xo[k] for k in ("hostname", "scheme", "port_map", "index", "main"))
ck["no Herdr REA in the tile texts"] = not any(s in json.dumps({k: xn[k] for k in ("title", "tagline", "description", "developer")}) for s in ("Herdr", "herdr-rea"))
print(json.dumps({"checks": ck, "old_image": go["image"], "new_image": gn["image"], "old_hub_name": eo.get("REA_HUB_NAME"), "new_hub_name": en.get("REA_HUB_NAME")}))
'
CLEANENV=(env)
gen() { # gen <src file> <out file> <binds folder> <image>
  local raw=$2.raw
  "${CLEANENV[@]}" docker compose -p "$PROJECT" -f "$1" config --format json > "$raw"
  python3 -I -c "$TRANSFORM_PY" x "$raw" "$2" "$3" "$PORT" "$4" "$CORE_SESSION" "$SUBNET" "$NET_GW"
  dc "$2" config --quiet
}

# ---- the drill ---------------------------------------------------------------------------------
cmd_run() {
  never_overwrite "$EVID/drill-casaos.json"
  STARTED=$(date -Is)
  [[ ! -e $WORK ]] || die "$WORK exists: run 'clean' first"
  [[ -z $(docker ps -aq --filter "label=com.docker.compose.project=$PROJECT") ]] || die "drill containers exist: run 'clean' first"
  [[ -z $(docker network ls -q --filter "name=^${PROJECT}_") ]] || die "drill networks exist: run 'clean' first"
  if ss -ltnH | awk '{print $4}' | grep -Eq ":$PORT\$"; then die "port $PORT is in use"; fi
  if docker network inspect $(docker network ls -q) -f '{{range .IPAM.Config}}{{.Subnet}} {{end}}' | tr ' ' '\n' | grep -Fxq "$SUBNET"; then die "subnet $SUBNET is in use"; fi
  docker image inspect "$OLD_IMAGE" "$NEW_IMAGE" >/dev/null || die "images missing (run build first)"
  local v
  for v in $(compgen -e | grep -E '^(REA_|COMPOSE_)' || true); do CLEANENV+=(-u "$v"); done
  mkdir -p "$EVID" "$WORK/src" "$WORK/backups" "$WORK/fixture/data" "$WORK/fixture/home" "$WORK/fixture/workspace"
  chmod 700 "$WORK" "$WORK/backups" "$WORK/fixture/data"
  REC=$WORK/records.jsonl
  : > "$REC"
  trap 'finish' EXIT
  ORIGIN=https://chatagent.6dainas.cloud
  URL=http://127.0.0.1:$PORT
  docker inspect -f '{{.Id}} {{.State.StartedAt}} {{.Image}}' "$LIVE_CONTAINER" > "$WORK/live-before" 2>/dev/null || echo none > "$WORK/live-before"
  core_snap > "$WORK/snap-before"
  local old_id new_id
  old_id=$(docker image inspect -f '{{.Id}}' "$OLD_IMAGE"); new_id=$(docker image inspect -f '{{.Id}}' "$NEW_IMAGE")
  jq -n --arg oi "$OLD_IMAGE" --arg oid "$old_id" --arg ni "$NEW_IMAGE" --arg nid "$new_id" \
    --arg nrev "$(docker image inspect -f '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$NEW_IMAGE")" \
    --arg oref "$OLD_REF ($(git -C "$ROOT" rev-parse --short "$OLD_REF"))" --arg s "$STARTED" \
    '{old_image:$oi, old_image_id:$oid, new_image:$ni, new_image_id:$nid, new_image_revision:$nrev, old_deployment_file:$oref, started:$s, shape:"casaos"}' > "$WORK/meta.json"

  # 1. The deployment files.
  local SRC_OLD=$WORK/src/casaos-0.8.0.yml SRC_NEW=$ROOT/deployment/casaos/docker-compose.yml
  git -C "$ROOT" show "$OLD_REF:deployment/casaos/docker-compose.yml" > "$SRC_OLD"
  "${CLEANENV[@]}" docker compose -f "$SRC_OLD" config --format json > "$WORK/src/old.json"
  "${CLEANENV[@]}" docker compose -f "$SRC_NEW" config --format json > "$WORK/src/new.json"
  local facts; facts=$(python3 -I -c "$FACTS_PY" "$WORK/src/old.json" "$WORK/src/new.json")
  rec "casaos file 0.9.0 vs 0.8.0: same app id, container, data, port, network and settings" "$(is test "$(jq '[.checks[]] | all' <<<"$facts")" = true)" \
    "$(jq -r '.checks | to_entries | map((if .value then "ok " else "BAD " end) + .key) | join("; ")' <<<"$facts")" "{\"facts\":$facts}"
  local FIX=$WORK/compose-fixture.json OLD=$WORK/compose-old.json NEW=$WORK/compose-new.json RBNEW=$WORK/compose-rollback-in-place.json
  local g
  for g in "$SRC_OLD $FIX $WORK/fixture $OLD_IMAGE" "$SRC_OLD $OLD $WORK/appdata $OLD_IMAGE" "$SRC_NEW $NEW $WORK/appdata $NEW_IMAGE" "$SRC_NEW $RBNEW $WORK/appdata $OLD_IMAGE"; do
    # shellcheck disable=SC2086
    if ! gen $g 2>"$WORK/gen.err"; then rec "drill compose files" FAIL "$(tail -c 300 "$WORK/gen.err")"; return 1; fi
  done
  rec "drill compose files" PASS "from deployment/casaos/docker-compose.yml at $OLD_REF and in this tree: project $PROJECT, 127.0.0.1:$PORT, network $SUBNET, binds under the drill folder, core session $CORE_SESSION; no live path, name, port or subnet; compose config ok"

  # 2. The fixture, made by the real 0.8.0 image with the 0.8.0 tile file.
  dc "$FIX" up -d --no-build >/dev/null 2>"$WORK/up-fixture.err" || true
  local cid; cid=$(dc "$FIX" ps -q gateway)
  if ! wait_up "$FIX"; then rec "fixture: 0.8.0 starts" FAIL "$(tail -c 400 "$WORK/up-fixture.err")"; return 1; fi
  rec "fixture: 0.8.0 starts on an empty data folder" "$(is test "$(docker inspect -f '{{.Image}}' "$cid")" = "$old_id")" "container image $(docker inspect -f '{{.Image}}' "$cid" | cut -c1-19)"
  local token pw
  token=$(dc "$FIX" exec -T gateway cat /data/setup-token | tr -d '\r\n')
  pw=$(head -c 18 /dev/urandom | base64 | tr '+/' 'xy')
  req POST /api/v1/setup "$(jq -cn --arg t "$token" --arg p "$pw" '{token:$t,username:"owner",password:$p}')" "" ""
  rec "fixture: owner created with the setup token" "$(is test "$ST" = 200)" "POST /api/v1/setup -> $ST"
  login "$pw"; local C1=$LCOOKIE
  rec "fixture: owner signs in (the session kept across the upgrade)" "$(is test "$ST" = 200 -a -n "$C1")" "-> $ST, cookie $(cut -d= -f1 <<<"$C1")"
  local hub0 hubid fpr ver0 name0
  read -r hubid fpr ver0 name0 <<<"$(hub_facts)"; hub0=$(cat "$WORK/body")
  rec "fixture: GET /api/v2/hub on 0.8.0" "$(is test "$ST" = 200 -a "${hubid:0:3}" = hb_ -a "$ver0" = 0.8.0)" "hub_id prefix ${hubid:0:3}, fingerprint ${fpr:0:16}..., version $ver0, name \"$(jq -r .name <<<"$hub0")\""
  local core1; core1=$(core_id "$FIX")
  rec "fixture: the container's core answers hello" "$(is test -n "$core1")" "core id sha256 prefix $(short "$core1")"
  dc "$FIX" exec -T gateway sh -c 'printf "fixture-0.8.0\n" > /workspace/fixture.txt'
  dc "$FIX" stop gateway >/dev/null
  dc "$FIX" rm -f gateway >/dev/null
  local fx_ls; fx_ls=$(data_ls "$WORK/fixture/data")
  local fxd; fxd=$(digest "$WORK/fixture/data")
  local keysha; keysha=$(jq -r '."hub.key".sha256' <<<"$fx_ls")
  rec "fixture at rest" "$(is test "$(jq -r .user_version <<<"$fxd")" = 2 -a "$(jq -r .integrity <<<"$fxd")" = ok -a "$(jq -r '."hub.key".size' <<<"$fx_ls")" = 32 -a "$(jq -r '."hub.key".mode' <<<"$fx_ls")" = 600 -a "$(jq -r .hub_row.hub_id <<<"$fxd")" = "$hubid")" \
    "schema $(jq -r .user_version <<<"$fxd"), integrity $(jq -r .integrity <<<"$fxd"), hub row name \"$(jq -r .hub_row.name <<<"$fxd")\", hub.key 32 bytes 0600; files $(jq -r 'keys|join(" ")' <<<"$fx_ls")" "{\"files\":$fx_ls}"

  # 3. The copy the drill runs on (the CasaOS layout: data, home, workspace).
  cp -a "$WORK/fixture" "$WORK/appdata"
  local cp_ls; cp_ls=$(data_ls "$WORK/appdata/data")
  rec "copied fixture: data, home and workspace copied (cp -a), the drill runs on the copy only" "$(is test "$cp_ls" = "$fx_ls" -a "$(cat "$WORK/appdata/workspace/fixture.txt")" = fixture-0.8.0)" "data files identical (sha256, mode, size): $(yn test "$cp_ls" = "$fx_ls"); home entries $(find "$WORK/appdata/home" -mindepth 1 | wc -l) (original $(find "$WORK/fixture/home" -mindepth 1 | wc -l))"

  # 4. 0.8.0 on the copy, as the live tile is before the upgrade.
  dc "$OLD" up -d --no-build >/dev/null 2>"$WORK/up-old.err" || true
  cid=$(dc "$OLD" ps -q gateway)
  if ! wait_up "$OLD"; then rec "0.8.0 on the copy" FAIL "$(tail -c 400 "$WORK/up-old.err")"; return 1; fi
  req GET /api/v1/auth/me "" "$C1" ""
  rec "0.8.0 on the copy: the fixture session works" "$(is test "$ST" = 200 -a "$(jb .username)" = owner)" "GET /api/v1/auth/me -> $ST"
  local b1out b1
  b1out=$(COMPOSE_FILE=$OLD COMPOSE_PROJECT_NAME=$PROJECT REA_BACKUP_DIR=$WORK/backups "$ROOT/deployment/self-host/backup.sh" 2>&1) || true
  b1=$(sed -nE 's/^backup: ([^ ]+) \(.*/\1/p' <<<"$b1out" | head -n1)
  rec "backup.sh (0.9.0 script) on the 0.8.0 image: uses the 0.8.0 program path, database and hub.key" "$(is test -n "$b1" -a -f "$b1/hub.key" -a "$(sha256sum < "$b1/hub.key" 2>/dev/null | cut -c1-64)" = "$keysha" -a "$(grep -c 'schema=2' "$b1/INFO" 2>/dev/null)" = 1)" \
    "$(tr '\n' ' ' <<<"$b1out" | redact | cut -c1-220); hub.key = the fixture's: $(yn test "$(sha256sum < "$b1/hub.key" 2>/dev/null | cut -c1-64)" = "$keysha")"

  # 5. The upgrade: the new image (0.9.0 tile file) on the same data.
  dc "$NEW" up -d --no-build >/dev/null 2>"$WORK/up-new.err" || true
  cid=$(dc "$NEW" ps -q gateway)
  if ! wait_up "$NEW"; then rec "upgrade: the new image starts" FAIL "$(tail -c 400 "$WORK/up-new.err") $(docker logs --tail 5 "$cid" 2>&1 | tail -c 400)"; return 1; fi
  rec "upgrade: the new image starts on the copied 0.8.0 data" "$(is test "$(docker inspect -f '{{.Image}}' "$cid")" = "$new_id")" "container image $(docker inspect -f '{{.Image}}' "$cid" | cut -c1-19); entrypoint $(docker inspect -f '{{json .Config.Entrypoint}}' "$cid"); user $(docker inspect -f '{{.Config.User}}' "$cid"); read-only $(docker inspect -f '{{.HostConfig.ReadonlyRootfs}}' "$cid")"
  req GET /api/v1/auth/me "" "$C1" ""
  rec "upgrade: the owner's 0.8.0 session cookie is still valid" "$(is test "$ST" = 200 -a "$(jb .username)" = owner)" "GET /api/v1/auth/me with the 0.8.0 cookie -> $ST $(jb .username)"
  login "$pw"; local C2=$LCOOKIE
  rec "upgrade: the owner signs in with the same password" "$(is test "$ST" = 200 -a -n "$C2")" "-> $ST"
  local hubid2 fpr2 ver2 name2
  read -r hubid2 fpr2 ver2 name2 <<<"$(hub_facts)"; name2=$(jb .name)
  rec "upgrade: the same hub_id and Hub key fingerprint" "$(is test "$hubid2" = "$hubid" -a "$fpr2" = "$fpr")" "hub_id unchanged: $(yn test "$hubid2" = "$hubid"); fingerprint ${fpr2:0:16}... unchanged: $(yn test "$fpr2" = "$fpr")"
  rec "upgrade: the Hub name is OpTermix Hub (REA_HUB_NAME of the 0.9.0 file)" "$(is test "$name2" = "OpTermix Hub")" "name \"$name2\" (0.8.0: \"$(jq -r .name <<<"$hub0")\")"
  local binver linkver
  binver=$(docker run --rm --network none --entrypoint /opt/optermix/optermix-hub "$NEW_IMAGE" --version 2>&1 | head -n1)
  linkver=$(docker run --rm --network none --entrypoint /opt/herdr-rea/herdr-rea-gateway "$NEW_IMAGE" --version 2>&1 | head -n1)  # name-check: keep (0.8.0 compat link in the image)
  if [[ -n $EXPECT_VERSION ]]; then
    rec "upgrade: the new image reports version $EXPECT_VERSION" "$(is test "$ver2" = "$EXPECT_VERSION" -a "$binver" = "optermix-hub $EXPECT_VERSION")" "/api/v2/hub version $ver2; optermix-hub --version: $binver"
  else
    rec "upgrade: the version the new image reports" NOTE "/api/v2/hub version $ver2; --version: $binver (gateway/Cargo.toml decides it; the 0.9.0 release commit bumps it)"
  fi
  rec "upgrade: the program is /opt/optermix/optermix-hub; the 0.8.0 path is a working link to it" "$(is test "${binver%% *}" = optermix-hub -a "$linkver" = "$binver")" "--version: \"$binver\"; via the 0.8.0 path: \"$linkver\""
  local inimg
  inimg=$(docker run --rm --network none --entrypoint sh "$NEW_IMAGE" -c 'printf "%s|%s|%s|%s|%s|%s" "$REA_GW_HC" "$REA_GW_WEB" "$(hc --version 2>&1)" "$(test -f /opt/optermix/web/index.html && grep -o "<title>[^<]*</title>" /opt/optermix/web/index.html)" "$(readlink /opt/herdr-rea/core/hc)" "$(ls /opt/optermix | tr "\n" " ")"' 2>&1)
  IFS='|' read -r i_hc i_web i_hcv i_title i_link i_ls <<<"$inimg"
  rec "upgrade: the image's paths and web app" "$(is test "$i_hc" = /opt/optermix/core/hc -a "$i_web" = /opt/optermix/web -a "$i_hcv" = "hc 0.1.22" -a "$i_title" = "<title>OpTermix</title>" -a "$i_link" = /opt/optermix/core/hc)" "REA_GW_HC $i_hc, REA_GW_WEB $i_web, core \"$i_hcv\", web $i_title, 0.8.0 core path -> $i_link; /opt/optermix: $i_ls"
  local health; health=$(wait_healthy "$cid" || true)
  rec "upgrade: Docker's health check (the image's own command) reports healthy" "$(is test "$health" = healthy)" "$health; check $(docker inspect -f '{{json .Config.Healthcheck.Test}}' "$cid")"
  local mlog; mlog=$(docker logs "$cid" 2>&1 | grep -c 'gateway.db migrated' || true)
  local core2; core2=$(core_id "$NEW")
  rec "upgrade: the Hub core keeps its id (same home folder)" "$(is test -n "$core1" -a "$core2" = "$core1")" "hello id $(short "$core2") (fixture $(short "$core1"))"
  ORIGIN_SAVE=$ORIGIN; ORIGIN=""
  req GET /api/v2/connector "" "" ""; local s404=$ST
  ORIGIN=$ORIGIN_SAVE
  rec "upgrade: connector routes still off (REA_HUB_CONNECTORS 0 in the tile file)" "$(is test "$s404" = 404)" "GET /api/v2/connector -> $s404"
  local b2out b2
  b2out=$(COMPOSE_FILE=$NEW COMPOSE_PROJECT_NAME=$PROJECT REA_BACKUP_DIR=$WORK/backups "$ROOT/deployment/self-host/backup.sh" 2>&1) || true
  b2=$(sed -nE 's/^backup: ([^ ]+) \(.*/\1/p' <<<"$b2out" | head -n1)
  rec "backup.sh on 0.9.0: database and the same hub.key" "$(is test -n "$b2" -a "$(sha256sum < "$b2/hub.key" 2>/dev/null | cut -c1-64)" = "$keysha" -a "$(grep -c 'schema=2' "$b2/INFO" 2>/dev/null)" = 1 -a "$(grep -c "image=$NEW_IMAGE" "$b2/INFO" 2>/dev/null)" = 1)" \
    "$(tr '\n' ' ' <<<"$b2out" | redact | cut -c1-220)"
  dc "$NEW" exec -T gateway sh -c 'printf "fixture-0.9.0\n" > /workspace/fixture.txt'
  dc "$NEW" stop gateway >/dev/null
  local up_ls; up_ls=$(data_ls "$WORK/appdata/data")
  local upd; upd=$(digest "$WORK/appdata/data")
  rec "upgrade: database at rest: no migration, the same owner, session and Hub row; hub.key byte-identical" "$(is test "$mlog" = 0 -a "$(jq -r .user_version <<<"$upd")" = 2 -a "$(jq -r .integrity <<<"$upd")" = ok \
      -a "$(jq -r .owner_digest <<<"$upd")" = "$(jq -r .owner_digest <<<"$fxd")" -a "$(jq -r .fixture_sessions_digest <<<"$upd")" = "$(jq -r .fixture_sessions_digest <<<"$fxd")" \
      -a "$(jq -r .hub_row.hub_id <<<"$upd")" = "$hubid" -a "$(jq -r .db_migrated_audit_rows <<<"$upd")" = "$(jq -r .db_migrated_audit_rows <<<"$fxd")" \
      -a "$(jq -r '."hub.key".sha256' <<<"$up_ls")" = "$keysha" -a "$(jq -r '."hub.key".mode' <<<"$up_ls")" = 600 -a -z "$(jq -r 'keys[] | select(test("replaced|^backups$"))' <<<"$up_ls")")" \
    "'gateway.db migrated' log lines $mlog; schema $(jq -r .user_version <<<"$upd"), integrity $(jq -r .integrity <<<"$upd"); owner and fixture session digests equal; hub row hub_id equal, name \"$(jq -r .hub_row.name <<<"$upd")\"; hub.key sha256 equal and 0600; no backups/ or *.replaced-* files" "{\"files\":$up_ls}"

  # 6. Rollback: the 0.8.0 image with the 0.8.0 file, on the data 0.9.0 wrote.
  dc "$OLD" up -d --no-build >/dev/null 2>"$WORK/up-rb.err" || true
  cid=$(dc "$OLD" ps -q gateway)
  if ! wait_up "$OLD"; then rec "rollback: 0.8.0 starts on the data 0.9.0 used" FAIL "$(tail -c 400 "$WORK/up-rb.err") $(docker logs --tail 5 "$cid" 2>&1 | tail -c 300)"; return 1; fi
  local rb_hub rb_fpr rb_ver rb_name
  req GET /api/v1/auth/me "" "$C1" ""; local s_c1=$ST
  req GET /api/v1/auth/me "" "$C2" ""; local s_c2=$ST
  login "$pw"; local s_pw=$ST
  read -r rb_hub rb_fpr rb_ver rb_name <<<"$(hub_facts)"; rb_name=$(jb .name)
  rec "rollback to the 0.8.0 image (0.8.0 file): sessions from 0.8.0 and 0.9.0, sign-in, the same Hub" "$(is test "$(docker inspect -f '{{.Image}}' "$cid")" = "$old_id" -a "$s_c1" = 200 -a "$s_c2" = 200 -a "$s_pw" = 200 -a "$rb_hub" = "$hubid" -a "$rb_fpr" = "$fpr" -a "$rb_ver" = 0.8.0)" \
    "image $(docker inspect -f '{{.Image}}' "$cid" | cut -c1-19); fixture session -> $s_c1, session made on 0.9.0 -> $s_c2, sign-in -> $s_pw; hub_id and fingerprint unchanged: $(yn test "$rb_hub" = "$hubid" -a "$rb_fpr" = "$fpr"); version $rb_ver; name \"$rb_name\""
  health=$(wait_healthy "$cid" || true)
  rec "rollback: the 0.8.0 image's health check reports healthy" "$(is test "$health" = healthy)" "$health"
  # restore.sh of the backup made on 0.9.0, into the 0.8.0 deployment.
  local r2out r2rc=0
  r2out=$(COMPOSE_FILE=$OLD COMPOSE_PROJECT_NAME=$PROJECT "$ROOT/deployment/self-host/restore.sh" "$b2" 2>&1) || r2rc=$?
  wait_up "$OLD" || true
  read -r rb_hub rb_fpr rb_ver rb_name <<<"$(hub_facts)"
  login "$pw"; s_pw=$ST
  req GET /api/v1/auth/me "" "$C1" ""
  rec "rollback: restore.sh of the 0.9.0 backup on 0.8.0" "$(is test "$r2rc" = 0 -a "$rb_hub" = "$hubid" -a "$rb_fpr" = "$fpr" -a "$s_pw" = 200 -a "$ST" = 200 -a "$(sha256sum < "$WORK/appdata/data/hub.key" | cut -c1-64)" = "$keysha")" \
    "restore exit $r2rc; the same Hub: $(yn test "$rb_hub" = "$hubid" -a "$rb_fpr" = "$fpr"); sign-in -> $s_pw; fixture session -> $ST; $(tr '\n' ' ' <<<"$r2out" | redact | cut -c1-200)"
  dc "$OLD" stop gateway >/dev/null

  # 7. Rollback in place: the 0.9.0 file with only the image line set back to 0.8.0.
  dc "$RBNEW" up -d --no-build >/dev/null 2>"$WORK/up-rbnew.err" || true
  cid=$(dc "$RBNEW" ps -q gateway)
  if wait_up "$RBNEW"; then
    login "$pw"; s_pw=$ST
    req GET /api/v1/auth/me "" "$C1" ""; s_c1=$ST
    read -r rb_hub rb_fpr rb_ver rb_name <<<"$(hub_facts)"; rb_name=$(jb .name)
    rec "rollback in place: 0.8.0 image under the 0.9.0 file" "$(is test "$(docker inspect -f '{{.Image}}' "$cid")" = "$old_id" -a "$s_pw" = 200 -a "$s_c1" = 200 -a "$rb_hub" = "$hubid" -a "$rb_fpr" = "$fpr" -a "$rb_name" = "OpTermix Hub")" \
      "image $(docker inspect -f '{{.Image}}' "$cid" | cut -c1-19); sign-in -> $s_pw; fixture session -> $s_c1; same Hub: $(yn test "$rb_hub" = "$hubid" -a "$rb_fpr" = "$fpr"); name \"$rb_name\" (0.8.0 reads REA_HUB_NAME too)"
  else
    rec "rollback in place: 0.8.0 image under the 0.9.0 file" FAIL "$(tail -c 300 "$WORK/up-rbnew.err")"
  fi
  dc "$RBNEW" stop gateway >/dev/null

  # 8. Upgrade again (after a rollback) and the data at rest.
  dc "$NEW" up -d --no-build >/dev/null 2>"$WORK/up-new2.err" || true
  cid=$(dc "$NEW" ps -q gateway)
  if wait_up "$NEW"; then
    login "$pw"; s_pw=$ST
    req GET /api/v1/auth/me "" "$C1" ""; s_c1=$ST
    read -r rb_hub rb_fpr rb_ver rb_name <<<"$(hub_facts)"
    local ws; ws=$(dc "$NEW" exec -T gateway cat /workspace/fixture.txt 2>/dev/null | tr -d '\r')
    rec "upgrade again after the rollback" "$(is test "$(docker inspect -f '{{.Image}}' "$cid")" = "$new_id" -a "$s_pw" = 200 -a "$s_c1" = 200 -a "$rb_hub" = "$hubid" -a "$rb_fpr" = "$fpr" -a "$ws" = fixture-0.9.0)" \
      "sign-in -> $s_pw; fixture session -> $s_c1; same Hub: $(yn test "$rb_hub" = "$hubid" -a "$rb_fpr" = "$fpr"); workspace file \"$ws\" (written on 0.9.0, kept through both rollbacks)"
  else
    rec "upgrade again after the rollback" FAIL "$(tail -c 300 "$WORK/up-new2.err")"
  fi
  dc "$NEW" stop gateway >/dev/null
  local end_ls; end_ls=$(data_ls "$WORK/appdata/data")
  local endd; endd=$(digest "$WORK/appdata/data")
  rec "end: database at rest" "$(is test "$(jq -r .user_version <<<"$endd")" = 2 -a "$(jq -r .integrity <<<"$endd")" = ok -a "$(jq -r .owner_digest <<<"$endd")" = "$(jq -r .owner_digest <<<"$fxd")" -a "$(jq -r .hub_row.hub_id <<<"$endd")" = "$hubid" -a "$(jq -r '."hub.key".sha256' <<<"$end_ls")" = "$keysha")" \
    "schema $(jq -r .user_version <<<"$endd"), integrity $(jq -r .integrity <<<"$endd"), owner digest equal, hub_id equal, hub.key equal; files $(jq -r 'keys|join(" ")' <<<"$end_ls")" "{\"files\":$end_ls}"
  local fx_end; fx_end=$(data_ls "$WORK/fixture/data")
  rec "the original fixture was never used after the copy" "$(is test "$fx_end" = "$fx_ls" -a "$(cat "$WORK/fixture/workspace/fixture.txt")" = fixture-0.8.0)" "fixture data identical: $(yn test "$fx_end" = "$fx_ls"); workspace file \"$(cat "$WORK/fixture/workspace/fixture.txt")\""
}

finish() {
  local rc=$?
  set +e
  trap - EXIT
  local ended; ended=$(date -Is)
  local live_after snap_after
  live_after=$(docker inspect -f '{{.Id}} {{.State.StartedAt}} {{.Image}}' "$LIVE_CONTAINER" 2>/dev/null || echo none)
  snap_after=$(core_snap)
  if [[ $rc != 0 ]]; then
    rec "the drill ran to its end" FAIL "stopped early with exit $rc (see the console output)"
  fi
  local sb_core sb_info sb_hist sb_n sb_hs sb_hm sa_core sa_info sa_hist sa_n sa_hs sa_hm
  read -r sb_core sb_info sb_hist sb_n sb_hs sb_hm < "$WORK/snap-before"
  read -r sa_core sa_info sa_hist sa_n sa_hs sa_hm <<<"$snap_after"
  rec "the live app is unchanged" "$(is test "$live_after" = "$(cat "$WORK/live-before")")" "container $LIVE_CONTAINER id, start time and image identical: $(yn test "$live_after" = "$(cat "$WORK/live-before")")"
  rec "the person's core sockets and state are unchanged" "$(is test "$sb_core" != none -a "$sa_core" = "$sb_core")" "m08-sandbox snapshot ($sb_n socket(s) before, $sa_n after; inode, times, mode, runtime and state names) identical: $(yn test "$sb_core" != none -a "$sa_core" = "$sb_core")"
  rec "~/.bash_history size and mtime unchanged" "$(is test "$sb_hist" != none -a "$sa_hist" = "$sb_hist")" "size $sb_hs -> $sa_hs, mtime_ns $sb_hm -> $sa_hm"
  rec "desktop config and keyring files (not touched by the drill)" NOTE "times identical: $(yn test "$sa_info" = "$sb_info") (the person's own desktop session may write them; the drill only runs containers)"
  local out=$EVID/drill-casaos.json
  cp "$REC" "$WORK/records.final.jsonl"
  DRILL_SLICE=$SLICE DRILL_ENV="$(drill_env)" \
  python3 -I - "$WORK/records.final.jsonl" "$WORK/meta.json" "$out" "$ended" "$rc" "$ROOT" "$HOME" <<'PY'
import json, os, sys
recs = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
meta = json.load(open(sys.argv[2]))
def redact(x):
    # Key file hashes are compared during the drill but not kept (key material).
    if isinstance(x, dict):
        return {k: ({**v, "sha256": "not recorded (key file)"} if k.startswith("hub.key") and isinstance(v, dict) and "sha256" in v else redact(v)) for k, v in x.items()}
    if isinstance(x, list):
        return [redact(v) for v in x]
    return x
out = {"label": "newly executed", "slice": os.environ["DRILL_SLICE"],
       "command": os.environ["DRILL_ENV"] + "HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 1800 scripts/m09-upgrade-drill.sh run",
       **meta, "ended": sys.argv[4], "exit": int(sys.argv[5]),
       "summary": {"pass": sum(r["result"] == "PASS" for r in recs), "fail": sum(r["result"] not in ("PASS", "NOTE") for r in recs),
                   "note": sum(r["result"] == "NOTE" for r in recs), "checks": sum(r["result"] != "NOTE" for r in recs)},
       "steps": redact(recs)}
text = json.dumps(out, indent=1).replace(sys.argv[6], "<repo>").replace(sys.argv[7], "~")
open(sys.argv[3], "w").write(text + "\n")
PY
  local cleaned=false
  if [[ ${REA_DRILL_KEEP:-0} != 1 ]]; then
    cmd_clean && cleaned=true
  else
    echo "REA_DRILL_KEEP=1: the drill project and $WORK are kept; run 'clean' later"
  fi
  python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); d["cleanup"]={"project_containers_network_folder_removed": sys.argv[2]=="true", "kept_images": [sys.argv[3], sys.argv[4]]}; json.dump(d, open(sys.argv[1],"w"), indent=1)' "$out" "$cleaned" "$NEW_IMAGE" "$OLD_IMAGE"
  local p f
  p=$(jq .summary.pass "$out"); f=$(jq .summary.fail "$out")
  echo "drill: $p PASS, $f FAIL ($(redact <<<"$out"))"
  [[ $f == 0 && $rc == 0 ]] && exit 0
  exit 1
}

# scripts-test: offline checks of install.sh / backup.sh / restore.sh / compose.yaml for 0.9.0
# (image repository, REA_IMAGE rollback, the Hub program path in old and new images, the
# same-project-name guard) with a fake `docker` on PATH. `docker compose config` of compose.yaml
# runs for real first (it reads files only and never contacts the daemon).
cmd_scripts_test() (
  set +e -uo pipefail
  never_overwrite "$EVID/scripts-test.json"
  local W=$BASE_DIR/scripts-test
  [[ ! -e $W ]] || die "$W exists; remove it first"
  local started; started=$(date -Is)
  trap 'rm -rf "$BASE_DIR/scripts-test"' EXIT
  mkdir -p "$W/bin" "$W/tree/deployment/self-host" "$W/tree/gateway" "$W/caller" "$EVID"
  cp "$ROOT"/deployment/self-host/{backup.sh,restore.sh,install.sh,compose.yaml,compose.build.yaml,.env.example,Caddyfile} "$W/tree/deployment/self-host/"
  SH=$(cd "$W/tree/deployment/self-host" && pwd -P)
  tree_version() { printf '[package]\nname = "optermix-hub"\nversion = "%s"\n' "$1" > "$W/tree/gateway/Cargo.toml"; }
  tree_version 0.9.0
  results=()
  note() { printf '%s  %s\n' "$1" "$2" | tee -a "$W/out.txt"; results+=("$1"); }
  # compose.yaml image names (real docker compose config, no daemon).
  img() { (cd "$SH" && env -i PATH="$PATH" HOME="$HOME" REA_PROJECT=rea-m09-st "$@" docker compose config --images gateway 2>&1 | head -n1); }
  local i1 i2 i3
  i1=$(img); i2=$(img REA_IMAGE=herdr-rea-gateway REA_VERSION=0.8.0 REA_UID=1000); i3=$(img REA_UID=1000)  # name-check: keep (0.8.0 rollback image)
  [[ $i1 == optermix-hub:0.9.0-uid10001 ]] && note PASS "compose.yaml default image: $i1" || note FAIL "compose.yaml default image: $i1"
  [[ $i2 == herdr-rea-gateway:0.8.0-uid1000 ]] && note PASS "compose.yaml with REA_IMAGE=herdr-rea-gateway REA_VERSION=0.8.0 (rollback): $i2" || note FAIL "compose.yaml rollback image: $i2"  # name-check: keep (0.8.0 rollback image)
  [[ $i3 == optermix-hub:0.9.0-uid1000 ]] && note PASS "compose.yaml REA_UID=1000: $i3" || note FAIL "compose.yaml REA_UID=1000: $i3"
  # Plain `docker compose` never builds (S7 review): a kept 0.8.0 .env on this tree names an image
  # that does not exist, and compose.yaml alone has no build section and never pulls; only
  # install.sh adds compose.build.yaml.
  cfg() { (cd "$SH" && env -i PATH="$PATH" HOME="$HOME" REA_PROJECT=rea-m09-st "$@" docker compose config --format json 2>&1); }
  local c1 c2
  c1=$(cfg REA_VERSION=0.8.0 | python3 -I -c 'import json,sys; g=json.load(sys.stdin)["services"]["gateway"]; print(g["image"], "build" in g, g.get("pull_policy"))' 2>&1)
  [[ $c1 == "optermix-hub:0.8.0-uid10001 False never" ]] && note PASS "compose.yaml alone with a kept 0.8.0 .env (REA_VERSION=0.8.0): no build section, pull_policy never: $c1" || note FAIL "compose.yaml alone with a kept 0.8.0 .env: $c1"
  c2=$(cfg COMPOSE_FILE=compose.yaml:compose.build.yaml REA_TREE_VERSION=0.9.0 | python3 -I -c 'import json,sys; g=json.load(sys.stdin)["services"]["gateway"]; b=g["build"]; print(g["image"], g.get("pull_policy"), b["dockerfile"], b["args"]["REA_UID"], b["labels"]["org.opencontainers.image.version"])' 2>&1)
  [[ $c2 == "optermix-hub:0.9.0-uid10001 build deployment/self-host/Dockerfile 10001 0.9.0" ]] && note PASS "compose.yaml + compose.build.yaml (install.sh only): $c2" || note FAIL "compose.yaml + compose.build.yaml: $c2"
  # An override file that changes a volume (integration review): the list install.sh builds with
  # (compose.yaml:compose.override.yaml:compose.build.yaml, checked against the fake docker below)
  # keeps the override's bind; compose.yaml:compose.build.yaml alone (the old install.sh) drops it.
  printf 'services:\n  gateway:\n    volumes:\n      - /srv/rea-m09-st-override:/workspace\n' > "$SH/compose.override.yaml"
  ovr() { cfg COMPOSE_FILE="$1" REA_TREE_VERSION=0.9.0 | python3 -I -c 'import json,sys; g=json.load(sys.stdin)["services"]["gateway"]; print(sorted(v.get("source","")+":"+v["target"] for v in g["volumes"] if v["target"]=="/workspace"), "build" in g)' 2>&1; }
  local o1 o2
  o1=$(ovr compose.yaml:compose.override.yaml:compose.build.yaml); o2=$(ovr compose.yaml:compose.build.yaml)
  [[ $o1 == "['/srv/rea-m09-st-override:/workspace'] True" ]] && note PASS "override volume kept by compose.yaml:compose.override.yaml:compose.build.yaml: $o1" || note FAIL "override volume with the install.sh list: $o1"
  [[ $o2 != "$o1" ]] && note PASS "control: compose.yaml:compose.build.yaml alone drops the override ($o2)" || note FAIL "control: the override survived without it in the list: $o2"
  rm -f "$SH/compose.override.yaml"
  local envimg; envimg=$(grep -E '^REA_VERSION=|^#?REA_IMAGE=' "$SH/.env.example" | tr '\n' ' ')
  [[ $envimg == "REA_VERSION=0.9.0 #REA_IMAGE= " ]] && note PASS ".env.example: $envimg" || note FAIL ".env.example: $envimg"

  LOG=$W/docker-calls.log
  cat > "$W/bin/docker" <<EOF
#!/usr/bin/env bash
# fake docker: answers read-only questions, records and refuses everything else
echo "\$*" >> "$LOG"
if [[ -n \${COMPOSE_FILE-} ]]; then echo "ENV COMPOSE_FILE=\$COMPOSE_FILE for \$*" >> "$LOG"; fi
case "\$*" in
  "compose version"*) echo "Docker Compose version fake"; exit 0 ;;
  "compose config --quiet"*) exit 0 ;;
  "compose config --images"*) echo "\${FAKE_TARGET:-optermix-hub:0.9.0-uid10001}"; exit 0 ;;
  "compose ps -q gateway"*) if [[ -n \${FAKE_RUNNING-fakeid123} ]]; then echo "\${FAKE_RUNNING-fakeid123}"; fi; exit 0 ;;
  "compose ps -aq gateway"*) echo fakeid123; exit 0 ;;
  "compose exec -T gateway sh -c"*) if [[ -n \${FAKE_HUBBIN-} ]]; then echo "\$FAKE_HUBBIN"; exit 0; fi; exit 1 ;;
  "image inspect -f"*) echo "\${FAKE_LABEL-}"; exit 0 ;;
  "image inspect"*) [[ \${FAKE_IMAGE:-0} == 1 ]]; exit \$? ;;
  inspect*working_dir*) echo "\${FAKE_WD:-/var/lib/6dainas-os/apps/herdr-rea}"; exit 0 ;;
  inspect*project*) echo herdr-rea; exit 0 ;;
  inspect*Config.Image*) echo "\${FAKE_CURRENT:-herdr-rea-gateway:0.8.0-uid10001}"; exit 0 ;;
esac
echo "FORBIDDEN \$*" >> "$LOG"
exit 99
EOF
  chmod +x "$W/bin/docker"
  export PATH=$W/bin:$PATH
  unset COMPOSE_FILE COMPOSE_PROJECT_NAME REA_BACKUP_DIR
  # t <name> <expected rc> <expected text or ""> <forbidden calls allowed: yes|no> -- cmd...
  # FF=<prefix>: the first refused docker call must start with it (how far the script got).
  t() {
    local name=$1 want=$2 text=$3 allow=$4; shift 5
    : > "$LOG"
    local out rc
    out=$("$@" 2>&1); rc=$?
    local forb; forb=$(grep -c '^FORBIDDEN' "$LOG")
    local first; first=$(grep -m1 '^FORBIDDEN' "$LOG" | cut -c11-)
    local ok=PASS
    [[ $rc == "$want" ]] || ok=FAIL
    [[ -z $text || $out == *"$text"* ]] || ok=FAIL
    [[ $allow == yes || $forb == 0 ]] || ok=FAIL
    [[ -z ${FF:-} || $first == "$FF"* ]] || ok=FAIL
    note "$ok" "$name (rc $rc, forbidden docker calls $forb${FF:+, first refused call: ${first:0:70}})"
    [[ $ok == PASS ]] || echo "    output: ${out:0:400}"
  }
  # The evidence guard, on a probe folder of its own (removed again): refused before any Docker call.
  local probe=$EVID/st-probe
  mkdir -p "$probe" && echo '{}' > "$probe/drill-casaos.json"
  t "drill run: an existing drill-casaos.json is never overwritten (no docker call)" 3 "drill-casaos.json exists" no -- \
    env -u REA_DRILL_OVERWRITE REA_DRILL_BASE="$BASE_DIR" REA_DRILL_EVID="$probe" "$SELF" run
  [[ ! -s $LOG ]] && note PASS "drill run refusal: no docker call at all" || note FAIL "drill run refusal: docker was called: $(head -c 200 "$LOG")"
  rm -rf "$probe"
  t "drill: a live-looking new image name is refused" 3 "must be optermix-hub" no -- env REA_DRILL_NEW_IMAGE=herdr-rea-gateway:0.8.0-uid1000 REA_DRILL_BASE="$BASE_DIR" "$SELF" run  # name-check: keep (0.8.0 image)
  t "drill: a base folder outside .tools/m09 is refused" 3 "REA_DRILL_BASE must be" no -- env REA_DRILL_BASE=/tmp/x "$SELF" run
  # The same-project-name guard (the CasaOS app is project herdr-rea too).
  t "backup.sh: another folder's container (the CasaOS app) is not touched" 1 "nothing was changed" no -- "$SH/backup.sh"
  t "install.sh: another folder's container is not touched (no build, no up)" 1 "nothing was changed" no -- "$SH/install.sh"
  mkdir -p "$W/b2"
  python3 -I -c 'import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); c.execute("CREATE TABLE owner (id INTEGER)"); c.execute("PRAGMA user_version=2"); c.commit()' "$W/b2/gateway.db"
  head -c 32 /dev/urandom > "$W/b2/hub.key"; (cd "$W/b2" && sha256sum gateway.db hub.key > SHA256SUMS)
  t "restore.sh: another folder's container is not touched" 1 "nothing was changed" no -- "$SH/restore.sh" "$W/b2"
  FF="compose stop gateway" \
    t "restore.sh: explicit COMPOSE_PROJECT_NAME passes the guard (next call: stop)" 99 "" yes -- env COMPOSE_PROJECT_NAME=herdr-rea "$SH/restore.sh" "$W/b2"
  # backup.sh finds the Hub program in either image.
  FF="compose exec -T gateway /opt/optermix/optermix-hub backup /data/backup-" \
    t "backup.sh on a 0.9.0 image runs /opt/optermix/optermix-hub backup" 99 "" yes -- env FAKE_WD="$SH" FAKE_HUBBIN=/opt/optermix/optermix-hub "$SH/backup.sh"
  FF="compose exec -T gateway /opt/herdr-rea/herdr-rea-gateway backup /data/backup-" \
    t "backup.sh on a 0.8.0 image (rollback) runs the 0.8.0 path" 99 "" yes -- env FAKE_WD="$SH" FAKE_HUBBIN=/opt/herdr-rea/herdr-rea-gateway "$SH/backup.sh"  # name-check: keep (0.8.0 program path)
  t "backup.sh: no Hub program in the container: a clear refusal" 1 "no Hub program in the gateway container" yes -- env FAKE_WD="$SH" "$SH/backup.sh"
  # install.sh: repository, version and rollback rules.
  t "install.sh: REA_IMAGE=herdr-rea-gateway is never built" 1 "this tree builds only optermix-hub images" no -- \
    env FAKE_WD="$SH" FAKE_TARGET=herdr-rea-gateway:0.9.0-uid10001 "$SH/install.sh"  # name-check: keep (0.8.0 image name)
  t "install.sh: REA_VERSION 0.8.0 kept in .env on a 0.9.0 tree: nothing is built" 1 "but this tree is version 0.9.0" no -- \
    env FAKE_WD="$SH" FAKE_TARGET=optermix-hub:0.8.0-uid10001 "$SH/install.sh"
  t "install.sh: REA_VERSION 0.8.0 kept in .env on a 0.9.0 tree: the upgrade hint" 1 "Set REA_VERSION=0.9.0 in .env to build this tree (an upgrade)" no -- \
    env FAKE_WD="$SH" FAKE_TARGET=optermix-hub:0.8.0-uid10001 "$SH/install.sh"
  t "install.sh: REA_VERSION 0.8.0 kept in .env on a 0.9.0 tree: the 0.8.0 rollback hint names REA_IMAGE" 1 "to stay on 0.8.0, set REA_IMAGE=herdr-rea-gateway in .env, then ./install.sh --no-build" no -- \
    env FAKE_WD="$SH" FAKE_TARGET=optermix-hub:0.8.0-uid10001 "$SH/install.sh"  # name-check: keep (0.8.0 image name)
  t "install.sh: REA_VERSION 1.0.0 (an optermix-hub version) on a 0.9.0 tree: the plain --no-build hint" 1 "run ./install.sh --no-build to start the existing optermix-hub:1.0.0-uid10001 image" no -- \
    env FAKE_WD="$SH" FAKE_TARGET=optermix-hub:1.0.0-uid10001 "$SH/install.sh"
  t "install.sh: an existing 0.9.0 tag labelled for another version is not rebuilt" 1 "its version label: 0.9.0-dev" no -- \
    env FAKE_WD="$SH" FAKE_IMAGE=1 FAKE_LABEL=0.9.0-dev "$SH/install.sh"
  FF="compose exec -T gateway /opt/herdr-rea/herdr-rea-gateway backup" \
    t "install.sh: upgrade from a running 0.8.0 image backs up first (with the 0.8.0 path)" 99 "backing up first" yes -- \
    env FAKE_WD="$SH" FAKE_HUBBIN=/opt/herdr-rea/herdr-rea-gateway "$SH/install.sh"  # name-check: keep (0.8.0 program path)
  ! grep -q '^ENV COMPOSE_FILE=.* for compose \(ps\|exec\)' "$LOG" \
    && note PASS "install.sh upgrade: backup.sh runs without COMPOSE_FILE (its same-folder guard stays on)" \
    || note FAIL "install.sh upgrade: backup.sh got COMPOSE_FILE: $(grep -m2 '^ENV' "$LOG" | tr '\n' '|')"
  FF="compose up -d --build" \
    t "install.sh: a fresh 0.9.0 install builds optermix-hub (next call: up --build)" 99 "" yes -- \
    env FAKE_WD="$SH" FAKE_RUNNING= "$SH/install.sh"
  grep -qx 'ENV COMPOSE_FILE=compose.yaml:compose.build.yaml for compose up -d --build' "$LOG" \
    && note PASS "install.sh build: up --build runs with COMPOSE_FILE=compose.yaml:compose.build.yaml" \
    || note FAIL "install.sh build: up --build without compose.build.yaml: $(grep -m3 'ENV\|compose up' "$LOG" | tr '\n' '|')"
  # The build keeps the files a plain `docker compose` uses here (integration review): an override
  # file, or COMPOSE_FILE from .env, plus compose.build.yaml, for both the image check and up.
  printf 'services:\n  gateway:\n    volumes:\n      - /srv/rea-m09-st-override:/workspace\n' > "$SH/compose.override.yaml"
  FF="compose up -d --build" \
    t "install.sh with compose.override.yaml: builds (next call: up --build)" 99 "" yes -- \
    env FAKE_WD="$SH" FAKE_RUNNING= "$SH/install.sh"
  grep -qx 'ENV COMPOSE_FILE=compose.yaml:compose.override.yaml:compose.build.yaml for compose up -d --build' "$LOG" \
    && grep -qx 'ENV COMPOSE_FILE=compose.yaml:compose.override.yaml:compose.build.yaml for compose config --images gateway' "$LOG" \
    && note PASS "install.sh build with an override: config --images and up --build use compose.yaml:compose.override.yaml:compose.build.yaml" \
    || note FAIL "install.sh build with an override: $(grep -m4 '^ENV' "$LOG" | tr '\n' '|')"
  rm -f "$SH/compose.override.yaml"
  cp "$SH/.env" "$W/env.saved" 2>/dev/null || : > "$W/env.saved"
  printf 'COMPOSE_FILE="compose.yaml:compose.extra.yaml"\n' >> "$SH/.env"
  FF="compose up -d --build" \
    t "install.sh with COMPOSE_FILE in .env: builds (next call: up --build)" 99 "" yes -- \
    env FAKE_WD="$SH" FAKE_RUNNING= "$SH/install.sh"
  grep -qx 'ENV COMPOSE_FILE=compose.yaml:compose.extra.yaml:compose.build.yaml for compose up -d --build' "$LOG" \
    && note PASS "install.sh build with COMPOSE_FILE in .env: up --build uses compose.yaml:compose.extra.yaml:compose.build.yaml" \
    || note FAIL "install.sh build with COMPOSE_FILE in .env: $(grep -m4 '^ENV' "$LOG" | tr '\n' '|')"
  cp "$W/env.saved" "$SH/.env"
  t "install.sh --no-build: a missing image names both repositories" 1 "REA_IMAGE=herdr-rea-gateway" no -- \
    env FAKE_WD="$SH" FAKE_TARGET=optermix-hub:0.8.0-uid10001 FAKE_IMAGE=0 "$SH/install.sh" --no-build
  FF="compose up -d --no-build" \
    t "install.sh --no-build: starts the existing herdr-rea-gateway 0.8.0 image (rollback), no build" 99 "" yes -- \
    env FAKE_WD="$SH" FAKE_TARGET=herdr-rea-gateway:0.8.0-uid10001 FAKE_IMAGE=1 FAKE_RUNNING= "$SH/install.sh" --no-build  # name-check: keep (0.8.0 rollback image)
  ! grep -q '^ENV COMPOSE_FILE' "$LOG" && note PASS "install.sh --no-build: no compose.build.yaml" || note FAIL "install.sh --no-build: $(grep -m2 '^ENV' "$LOG" | tr '\n' '|')"
  # restore.sh --no-start's hint (static: a full restore needs Docker).
  grep -Fq 'schema 2 runs on 0.8.x and later (self-host: REA_VERSION, plus REA_IMAGE=herdr-rea-gateway for 0.8.x and older, in .env, then ./install.sh --no-build)' "$SH/restore.sh" \
    && note PASS "restore.sh --no-start hint: schema 2 on 0.8.x and later, REA_IMAGE for 0.8.x" || note FAIL "restore.sh --no-start hint is stale"  # name-check: keep (0.8.0 image name)
  FF="compose exec -T gateway /opt/optermix/optermix-hub backup" \
    t "install.sh --no-build: rollback from a running 0.9.0 backs up first (0.9.0 path)" 99 "backing up first" yes -- \
    env FAKE_WD="$SH" FAKE_TARGET=herdr-rea-gateway:0.8.0-uid10001 FAKE_IMAGE=1 FAKE_CURRENT=optermix-hub:0.9.0-uid10001 FAKE_HUBBIN=/opt/optermix/optermix-hub "$SH/install.sh" --no-build  # name-check: keep (0.8.0 rollback image)

  local p=0 f=0 r; for r in "${results[@]}"; do [[ $r == PASS ]] && p=$((p+1)) || f=$((f+1)); done
  echo "scripts tests: $p PASS, $f FAIL" | tee -a "$W/out.txt"
  DRILL_SLICE=$SLICE DRILL_ENV="$(drill_env)" python3 -I -c 'import json,os,sys; print(json.dumps({"slice": os.environ["DRILL_SLICE"], "label": "newly executed", "command": os.environ["DRILL_ENV"] + "scripts/m09-upgrade-drill.sh scripts-test", "started": sys.argv[1], "ended": sys.argv[2], "summary": {"pass": int(sys.argv[3]), "fail": int(sys.argv[4])}, "what": "0.9.0 compose.yaml image names and no build without compose.build.yaml (real docker compose config), .env.example, backup.sh Hub program path in 0.9.0 and 0.8.0 images, install.sh repository/version/rollback rules and the same-project-name guard, the drill guards; fake docker, no Docker daemon call", "lines": sys.argv[5].splitlines()}, indent=1).replace(sys.argv[6], "<repo>").replace(sys.argv[7], "~"))' \
    "$started" "$(date -Is)" "$p" "$f" "$(cat "$W/out.txt")" "$ROOT" "$HOME" > "$EVID/scripts-test.json"
  [[ $f == 0 ]]
)

case ${1-} in
  build) cmd_build ;;
  run) cmd_run ;;
  clean) cmd_clean ;;
  scripts-test) cmd_scripts_test ;;
  *) echo "usage: $0 build|run|clean|scripts-test" >&2; exit 2 ;;
esac
