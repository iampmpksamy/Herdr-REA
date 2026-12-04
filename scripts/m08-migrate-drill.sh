#!/usr/bin/env bash
# HERDR REA M08 S18: the v0.7.0 -> v0.8.0 upgrade drill, in a throwaway compose project.
#
#   scripts/m08-migrate-drill.sh build                    build herdr-rea-gateway:0.8.0-dev-uid1000
#                                                         from HEAD with the capped builder rea-capped
#   scripts/m08-migrate-drill.sh run [casaos|selfhost]    the drill; PASS/FAIL records with database
#                                                         checksums into $REA_DRILL_EVID/drill-<shape>.json
#                                                         (default docs/evidence/m08/s18, S18's own)
#   scripts/m08-migrate-drill.sh clean                    remove the drill project, volumes, networks, folder
#   scripts/m08-migrate-drill.sh scripts-test             offline checks of backup.sh/restore.sh/install.sh
#                                                         (refusals, same-project-name guard; fake docker)
#
# Run `build` and `run` through scripts/heavy.sh (one heavy job at a time on this host):
#   HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 3600 scripts/m08-migrate-drill.sh build
#   HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 1800 scripts/m08-migrate-drill.sh run casaos
#
# Shapes:
#   casaos    the CasaOS app file (deployment/casaos/docker-compose.yml): bind mounts, uid 1000,
#             Cloudflare settings. The 0.7.0 stage uses the file as it was at REA_DRILL_OLD_REF.
#   selfhost  deployment/self-host/compose.yaml with named volumes and the Caddy https profile.
# Steps: a fresh v1 fixture from the real 0.7.0 image (owner, a session, a failed sign-in, a
# workspace file) -> backup.sh --workspace (streamed) -> upgrade to the new image (migration
# v1 -> v2 with its automatic backup) -> checks (owner login, old session, /api/v2/hub, connector
# routes 404, client address) -> backup.sh (with hub.key) -> 0.7.0 refuses the migrated database
# -> loss of gateway.db and hub.key, the gateway restarts on the empty folder (a new Hub
# identity) -> restore.sh of the v2 backup over it (original Hub back; the new database and key
# kept aside) -> rollback: restore.sh --no-start --workspace of the v1 backup, start the 0.7.0
# image -> owner login and the v1 workspace file again -> the older 0.7.0-uid1000-prev image on
# the same data -> owner login -> the 0.7.0 image under the NEW deployment file (rollback
# without going back to the old network) -> owner login.
#
# Isolation: project rea-m08-drill only, 127.0.0.1:18790-18799 only, data under
# .tools/m08/s18/drill, core session rea-m08-drill inside the containers. It refuses and never
# uses the live app (project herdr-rea, container herdr-rea-gateway, 127.0.0.1:8792,
# /DATA/AppData/herdr-rea), CasaOS or 6dainas-cli. The 0.7.0 image tags are only run, never
# built or re-tagged. This host's default Docker address pools are used up, so the drill's
# networks get fixed subnets (172.31.193.0/24 hub, 172.31.194.0/24 default).
set -euo pipefail
SELF=$(realpath -e "${BASH_SOURCE[0]}")
ROOT=$(cd "$(dirname "$SELF")/.." && pwd -P)
PROJECT=rea-m08-drill
PORT=${REA_DRILL_PORT:-18792}
HTTPS_PORT=${REA_DRILL_HTTPS_PORT:-18793}
# Where a run writes (defaults: S18's folders). A later run uses folders of its own:
#   REA_DRILL_SLICE=s19 (or release)   the "slice" label in the evidence
#   REA_DRILL_BASE=.tools/m08/<folder>   work data (the drill folder, scripts-test's folder)
#   REA_DRILL_EVID=docs/evidence/m08/<folder>[/<sub>[/<sub>]]   evidence (drill-<shape>.json, scripts-test.json)
#   REA_DRILL_EXPECT_VERSION=0.8.0   turns the NOTE on the version the new image reports into a check
# A run refuses (exit 3, before any Docker call) when its evidence file exists already, so the
# defaults never replace S18's committed evidence; REA_DRILL_OVERWRITE=1 replaces it on purpose.
SLICE=${REA_DRILL_SLICE:-s18}
BASE_DIR=${REA_DRILL_BASE:-$ROOT/.tools/m08/s18}
WORK=$BASE_DIR/drill
EVID=${REA_DRILL_EVID:-$ROOT/docs/evidence/m08/s18}
EXPECT_VERSION=${REA_DRILL_EXPECT_VERSION:-}
OLD_IMAGE=herdr-rea-gateway:0.7.0-uid1000
# The 0.7.0 image before its last rebuild (the contract's "-prev" rollback image): run once more
# on the restored v1 data at the end.
PREV_IMAGE=herdr-rea-gateway:0.7.0-uid1000-prev
NEW_IMAGE=${REA_DRILL_NEW_IMAGE:-herdr-rea-gateway:0.8.0-dev-uid1000}
# The deployment files of v0.7.0 (M07 tip, merged into M08 before any M08 change).
OLD_REF=${REA_DRILL_OLD_REF:-0918a49}
HUB_SUBNET=172.31.193.0/24
HUB_GW=172.31.193.1
OLD_SUBNET=172.31.194.0/24
OLD_GW=172.31.194.1
CORE_SESSION=rea-m08-drill

die() { echo "m08-migrate-drill: $*" >&2; exit 3; }
[[ $PORT =~ ^1879[0-9]$ && $HTTPS_PORT =~ ^1879[0-9]$ && $PORT != "$HTTPS_PORT" ]] || die "ports must be two different ports in 18790-18799"
case $NEW_IMAGE in herdr-rea-gateway:0.7.0*|*:latest) die "refusing image $NEW_IMAGE" ;; esac
[[ $SLICE =~ ^(s[0-9]{1,2}|release)$ ]] || die "REA_DRILL_SLICE must look like s19 (or be release)"
[[ ${REA_DRILL_OVERWRITE:-0} =~ ^[01]$ ]] || die "REA_DRILL_OVERWRITE must be 0 or 1"
[[ -z $EXPECT_VERSION || $EXPECT_VERSION =~ ^[0-9]+\.[0-9]+\.[0-9]+$ ]] || die "REA_DRILL_EXPECT_VERSION must be x.y.z"
# Work data only under .tools/m08/<folder>, evidence only under docs/evidence/m08/<folder>.
[[ $(realpath -m "$BASE_DIR") =~ ^"$ROOT"/\.tools/m08/[a-z0-9-]+$ ]] || die "REA_DRILL_BASE must be a folder directly in .tools/m08"
[[ $(realpath -m "$EVID") =~ ^"$ROOT"/docs/evidence/m08/[a-z0-9-]+(/[a-z0-9-]+){0,2}$ ]] || die "REA_DRILL_EVID must be inside docs/evidence/m08"
BASE_DIR=$(realpath -m "$BASE_DIR"); WORK=$BASE_DIR/drill; EVID=$(realpath -m "$EVID")

dc() { local f=$1; shift; docker compose -p "$PROJECT" -f "$f" "$@"; }
# never_overwrite <evidence file>: refuse before anything runs (S19 review finding 3).
never_overwrite() {
  [[ ! -e $1 || ${REA_DRILL_OVERWRITE:-0} == 1 ]] || die "${1#"$ROOT"/} exists: set REA_DRILL_SLICE, REA_DRILL_BASE and REA_DRILL_EVID to folders of this run (docs/MIGRATION-GUIDE.md), or REA_DRILL_OVERWRITE=1 to replace it"
}
# The REA_DRILL_* settings of this run, for the evidence's "command".
drill_env() { compgen -e | grep -E '^REA_DRILL_' | while read -r v; do printf '%s=%s ' "$v" "${!v}"; done; }

cmd_build() {
  local ctx=$BASE_DIR/ctx rev notice=NOTICE.md
  rev=$(git -C "$ROOT" rev-parse HEAD)
  # The notice file is NOTICE.md from 0.9.0 (M09 S10) and NOTICE-REA.md in 0.8.0 commits.
  git -C "$ROOT" cat-file -e "$rev:$notice" 2>/dev/null || notice=NOTICE-REA.md
  rm -rf "$ctx"; mkdir -p "$ctx"
  # Only committed files: other work in progress in this checkout never reaches the image.
  git -C "$ROOT" archive "$rev" web gateway protocol/rea-protocol defaults/programs.json defaults/mods/files/ops.js \
    distribution/core-version LICENSE "$notice" deployment/self-host | tar -x -C "$ctx"
  trap 'docker buildx stop rea-capped >/dev/null 2>&1 || true; rm -rf "$ctx"' EXIT
  echo "build $NEW_IMAGE from $rev (builder rea-capped: 2 CPU, 4 GB)"
  docker buildx build --builder rea-capped --load --progress plain \
    -f "$ctx/deployment/self-host/Dockerfile" --build-arg REA_UID=1000 \
    --label "org.opencontainers.image.revision=$rev" --label org.opencontainers.image.version=0.8.0-dev \
    -t "$NEW_IMAGE" "$ctx"
}

cmd_clean() {
  local f
  for f in "$WORK"/compose-*.json; do
    [[ -f $f ]] && dc "$f" down -v --remove-orphans >/dev/null 2>&1 || true
  done
  # Anything left by name (a run that stopped half-way).
  docker ps -aq --filter "label=com.docker.compose.project=$PROJECT" | xargs -r docker rm -f >/dev/null
  docker volume ls -q --filter "label=com.docker.compose.project=$PROJECT" | xargs -r docker volume rm >/dev/null
  docker network rm "${PROJECT}_hub" "${PROJECT}_default" >/dev/null 2>&1 || true
  rm -rf "$WORK"
  local left
  left=$( { docker ps -aq --filter "label=com.docker.compose.project=$PROJECT"; docker volume ls -q --filter "label=com.docker.compose.project=$PROJECT"; docker network ls -q --filter "name=^${PROJECT}_"; } | wc -l)
  echo "clean: $left drill containers/volumes/networks left; folder $([[ -e $WORK ]] && echo kept || echo removed)"
  [[ $left == 0 && ! -e $WORK ]]
}

# ---- records -----------------------------------------------------------------------------------
REC=
FAILS=0
PASSES=0
rec() { # rec <step> <PASS|FAIL|NOTE> <detail> [extra json object]; NOTE is an observation, not a check
  python3 -I -c 'import json,sys; e=json.loads(sys.argv[4]) if len(sys.argv)>4 and sys.argv[4] else {}; print(json.dumps({"step":sys.argv[1],"result":sys.argv[2],"detail":sys.argv[3],**e}))' "$@" >> "$REC"
  printf '%s  %s: %s\n' "$2" "$1" "$3"
  case $2 in PASS) PASSES=$((PASSES+1)) ;; NOTE) ;; *) FAILS=$((FAILS+1)) ;; esac
}
is() { if "$@"; then echo PASS; else echo FAIL; fi; }
ck() { # ck <point> <sha256 of gateway.db there>: the database checksums before and after each step
  python3 -I -c 'import json,sys; print(json.dumps({"point": sys.argv[1], "gateway_db_sha256": sys.argv[2]}))' "$1" "${2:-missing}" >> "$WORK/checksums.jsonl"
}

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
LCSRF=
login() { # login <password> [curl args...]: sets ST, LCOOKIE, LCSRF
  local pw=$1
  shift
  req POST /api/v1/auth/login "$(jq -cn --arg p "$pw" '{username:"owner",password:$p}')" "" "" "$@"
  LCOOKIE=$(grep -i '^set-cookie:' "$WORK/hdr" | head -n1 | sed -E 's/^[Ss]et-[Cc]ookie: *([^;]*).*/\1/' | tr -d '\r' || true)
  LCSRF=$(jb '.csrf // empty')
}
address_of() { # the address the Hub recorded for the session in <cookie>
  req GET /api/v1/sessions "" "$1" ""
  jb '.sessions[] | select(.current) | .address'
}
wait_up() { # wait_up <compose file>: the gateway answers /api/v1/health
  local i cid
  for i in $(seq 120); do
    cid=$(dc "$1" ps -q gateway)
    if [[ -n $cid ]] && curl -fsS --max-time 2 "http://127.0.0.1:$PORT/api/v1/health" >/dev/null 2>&1; then return 0; fi
    sleep 1
  done
  return 1
}

# ---- data facts --------------------------------------------------------------------------------
# A stopped gateway's /data as files: sha256 and mode of gateway.db (+ -wal), hub.key, backups/.
data_ls() { # data_ls <container id>: JSON
  docker run --rm --network none --volumes-from "$1:ro" debian:bookworm-slim sh -c '
    cd /data
    for f in gateway.db gateway.db-wal gateway.db-shm hub.key setup-token hub.key.replaced-* gateway.db.replaced-* backups backups/*; do
      [ -e "$f" ] || continue
      if [ -f "$f" ]; then echo "$f|$(sha256sum < "$f" | cut -c1-64)|$(stat -c %a "$f")|$(stat -c %s "$f")"; else echo "$f|dir|$(stat -c %a "$f")|0"; fi
    done' | python3 -I -c 'import json,sys
print(json.dumps({l.split("|")[0]: {"sha256": l.split("|")[1], "mode": l.split("|")[2], "size": int(l.split("|")[3])} for l in sys.stdin.read().split("\n") if l}))'
}
# A copy of the stopped gateway's database (with its -wal, when one is left) for the digests.
snap_db() { # snap_db <container id> <name>: path of the copy
  local d=$WORK/snap/$2
  rm -rf "$d"; mkdir -p "$d"
  docker cp "$1:/data/gateway.db" "$d/gateway.db" >/dev/null
  docker cp "$1:/data/gateway.db-wal" "$d/gateway.db-wal" >/dev/null 2>&1 || true
  echo "$d/gateway.db"
}
# Schema, integrity and digests of the v1 data (owner, the fixture's sessions without last_seen,
# the first N audit rows): the same digests before and after a migration mean nothing was lost.
DIGEST_PY='
import hashlib, json, sqlite3, sys
db, keyfile = sys.argv[1], sys.argv[2]
c = sqlite3.connect(db)
h = lambda rows: hashlib.sha256(json.dumps(rows, sort_keys=True).encode()).hexdigest()
out = {"user_version": c.execute("PRAGMA user_version").fetchone()[0],
       "integrity": c.execute("PRAGMA integrity_check").fetchone()[0],
       "tables": sorted(r[0] for r in c.execute("SELECT name FROM sqlite_master WHERE type = \"table\""))}
try:
    key = json.load(open(keyfile))
except FileNotFoundError:
    key = {"sessions": [r[0] for r in c.execute("SELECT id FROM sessions ORDER BY id")],
           "audit_rows": c.execute("SELECT COUNT(*) FROM audit").fetchone()[0]}
    json.dump(key, open(keyfile, "w"))
out["owner_digest"] = h(c.execute("SELECT id, username, hash, created FROM owner ORDER BY id").fetchall())
q = "SELECT id, csrf, created, expires, user_agent, address, revoked FROM sessions WHERE id IN (%s) ORDER BY id" % ",".join("?" * len(key["sessions"]))
rows = c.execute(q, key["sessions"]).fetchall() if key["sessions"] else []
out["fixture_sessions_found"] = len(rows)
out["fixture_sessions_digest"] = h(rows)
out["audit_rows"] = c.execute("SELECT COUNT(*) FROM audit").fetchone()[0]
out["fixture_audit_digest"] = h(c.execute("SELECT ts, event, detail FROM audit ORDER BY rowid LIMIT ?", (key["audit_rows"],)).fetchall())
out["fixture_audit_events"] = [r[0] for r in c.execute("SELECT event FROM audit ORDER BY rowid LIMIT ?", (key["audit_rows"],))]
out["owners"] = c.execute("SELECT COUNT(*) FROM owner").fetchone()[0]
if "hub" in out["tables"]:
    r = c.execute("SELECT hub_id, name, connectors_enabled FROM hub").fetchone()
    out["hub_row"] = {"hub_id_prefix": r[0][:3], "name": r[1], "connectors_enabled": r[2]}
    out["db_migrated_audit"] = [r[0] for r in c.execute("SELECT detail FROM audit WHERE event = \"db_migrated\"")]
print(json.dumps(out))
'
digest() { python3 -I -c "$DIGEST_PY" "$1" "$WORK/fixture-key.json"; }
# "<user_version> <hub_id>" of a database restore.sh kept aside in a container's /data (with its -wal).
kept_db() { # kept_db <container id> <file name in /data>
  local d; d=$(mktemp -d "$WORK/snap/kept-XXXXXX")
  docker cp "$1:/data/$2" "$d/k.db" >/dev/null 2>&1 || return 0
  docker cp "$1:/data/$2-wal" "$d/k.db-wal" >/dev/null 2>&1 || true
  python3 -I -c 'import sqlite3, sys
c = sqlite3.connect(sys.argv[1])
print(c.execute("PRAGMA user_version").fetchone()[0], c.execute("SELECT hub_id FROM hub").fetchone()[0])' "$d/k.db" 2>/dev/null || true
}
# The names in <after> (data_ls JSON) matching <regex> that <before> does not have.
new_keys() { # new_keys <before json> <after json> <regex>
  jq -rn --argjson a "$1" --argjson b "$2" --arg r "$3" '$b | keys[] | select(test($r)) | . as $k | select(($a | has($k)) | not)'
}
sha() { sha256sum "$1" | cut -c1-64; }
core_id() { # the Hub core's CoreInfo.id, from `hello` inside the running container
  dc "$1" exec -T gateway sh -c 'printf "%s\n" "{\"jsonrpc\":\"2.0\",\"id\":0,\"method\":\"hello\",\"params\":{}}" | HC_SESSION="$REA_GW_CORE_SESSION" timeout 15 hc connect 2>/dev/null | head -n1' \
    | jq -r '.result.core.id // empty' 2>/dev/null || true
}
short() { if [[ -n ${1-} ]]; then printf '%s' "$1" | sha256sum | cut -c1-12; fi; }
# m08-sandbox.sh snapshot as two digests: "<core> <info>". core = the person's herdr-core sockets
# (inode, times, mode) and the names in its runtime and state folders, which must not change;
# info = ~/.config/herdr-rea and the keyring files, which the person's own desktop may touch.
# Only digests are kept (the snapshot names personal paths).
core_snap() {
  M08_SANDBOX_ROOT=$BASE_DIR/sb "$ROOT/scripts/m08-sandbox.sh" snapshot 2>/dev/null | python3 -I -c 'import hashlib, json, sys
d = json.load(sys.stdin)
h = lambda x: hashlib.sha256(json.dumps(x, sort_keys=True).encode()).hexdigest()
print(h({k: d[k] for k in ("strict", "person_core_runtime", "person_core_state")}), h(d["info"]), len(d["strict"]))' 2>/dev/null || echo "none none 0"
}

# ---- compose files for the drill ----------------------------------------------------------------
TRANSFORM_PY='
import ipaddress, json, sys
stage, shape, raw, out, work, port, https_port, image, session, hub_subnet, hub_gw = sys.argv[1:12]
c = json.load(open(raw))
def fail(m):
    sys.exit("transform: " + m)
facts = {"stage": stage, "shape": shape, "checks": {}}
c = {k: v for k, v in c.items() if not k.startswith("x-")}
c["name"] = "rea-m08-drill"
svcs = c["services"]
keep = ["gateway", "https"] if (shape == "selfhost" and stage not in ("old", "prev")) else ["gateway"]
for name in list(svcs):
    if name not in ("gateway", "https"):
        fail("unexpected service " + name)
    if name not in keep:
        del svcs[name]
    else:
        # The profile was chosen at generation time; the drill file starts what it holds.
        svcs[name].pop("profiles", None)
g = {k: v for k, v in svcs["gateway"].items() if not k.startswith("x-") and k not in ("container_name", "build", "labels")}
svcs["gateway"] = g
env = g["environment"]
if shape == "casaos" and stage == "new":
    ck = facts["checks"]
    hub = c["networks"]["hub"]
    cfg = hub["ipam"]["config"][0]
    net = ipaddress.ip_network(cfg["subnet"])
    gw = ipaddress.ip_address(cfg["gateway"])
    facts["production"] = {"subnet": str(net), "gateway": str(gw), "trusted_proxies": env.get("REA_GW_TRUSTED_PROXIES"),
                           "client_ip_header": env.get("REA_GW_CLIENT_IP_HEADER"), "image": g["image"]}
    ck["gateway address is the first host of the pinned subnet"] = gw == net.network_address + 1
    ck["REA_GW_TRUSTED_PROXIES is exactly that gateway /32"] = env.get("REA_GW_TRUSTED_PROXIES") == f"{gw}/32"
    ck["REA_GW_CLIENT_IP_HEADER is cf-connecting-ip"] = env.get("REA_GW_CLIENT_IP_HEADER") == "cf-connecting-ip"
    ck["REA_HUB_CONNECTORS is 0"] = env.get("REA_HUB_CONNECTORS") == "0"
    ck["REA_GW_LOG_SETUP_TOKEN is 0"] = env.get("REA_GW_LOG_SETUP_TOKEN") == "0"
    ck["the gateway is only on the hub network"] = list((g.get("networks") or {}).keys()) == ["hub"]
    ck["published on 127.0.0.1:8792 only"] = [(p.get("host_ip"), str(p.get("published")), p.get("target")) for p in g["ports"]] == [("127.0.0.1", "8792", 8787)]
    ck["image herdr-rea-gateway:0.8.0-uid1000"] = g["image"] == "herdr-rea-gateway:0.8.0-uid1000"
    ck["binds under /DATA/AppData/herdr-rea"] = all(v["source"].startswith("/DATA/AppData/herdr-rea/") for v in g["volumes"] if v["type"] == "bind")
    ck["read-only, no capabilities, no-new-privileges"] = g.get("read_only") is True and g.get("cap_drop") == ["ALL"] and "no-new-privileges:true" in g.get("security_opt", [])
    ck["core session herdr-rea-web"] = env.get("REA_GW_CORE_SESSION") == "herdr-rea-web"
    cfg["subnet"], cfg["gateway"] = hub_subnet, hub_gw
    env["REA_GW_TRUSTED_PROXIES"] = hub_gw + "/32"
g["image"] = image
g["pull_policy"] = "never"
env["REA_GW_CORE_SESSION"] = session
for p in g["ports"]:
    if p["target"] != 8787:
        fail("unexpected port")
    p["published"], p["host_ip"] = port, "127.0.0.1"
for v in g["volumes"]:
    if v["type"] == "bind":
        if shape != "casaos" or not v["source"].startswith("/DATA/AppData/herdr-rea/"):
            fail("unexpected bind " + v["source"])
        v["source"] = work + "/appdata/" + v["source"].rsplit("/", 1)[1]
    elif v["type"] != "volume":
        fail("unexpected volume type")
if "https" in svcs:
    h = svcs["https"]
    for p in h["ports"]:
        p["published"], p["host_ip"] = https_port, "127.0.0.1"
    h["pull_policy"] = "never"
for kind in ("networks", "volumes"):
    for n, d in (c.get(kind) or {}).items():
        if d and "name" in d:
            if d["name"] != "rea-m08-drill_" + n:
                fail("%s %s is named %s" % (kind, n, d["name"]))
            del d["name"]
text = json.dumps(c)
for bad in ("/DATA/", "herdr-rea_", "container_name", "6dainas-os", "\"8792\"", "herdr-rea-web"):
    if bad in text:
        fail("the drill file still contains " + bad)
json.dump(c, open(out, "w"), indent=1)
json.dump(facts, open(out + ".facts", "w"), indent=1)
'
# gen <old|prev|new|new-cf> <out file>: a compose file for the drill, from the real deployment file.
gen() {
  local stage=$1 out=$2 src raw=$WORK/raw-$1.json img=$NEW_IMAGE
  [[ $stage == old ]] && img=$OLD_IMAGE
  [[ $stage == prev ]] && img=$PREV_IMAGE
  # No REA_* or COMPOSE_* from the caller's shell reaches the interpolation.
  local clean=(env)
  local v
  for v in $(compgen -e | grep -E '^(REA_|COMPOSE_)' || true); do clean+=(-u "$v"); done
  if [[ $SHAPE == casaos ]]; then
    if [[ $stage == old || $stage == prev ]]; then
      src=$WORK/src/casaos-old.yml
      git -C "$ROOT" show "$OLD_REF:deployment/casaos/docker-compose.yml" > "$src"
    else
      src=$ROOT/deployment/casaos/docker-compose.yml
    fi
    "${clean[@]}" docker compose -p "$PROJECT" -f "$src" config --format json > "$raw"
  else
    local version=0.8.0-dev header=x-forwarded-for
    [[ $stage == new-cf ]] && header=cf-connecting-ip
    if [[ $stage == old || $stage == prev ]]; then
      mkdir -p "$WORK/src/selfhost-old"
      src=$WORK/src/selfhost-old/compose.yaml
      git -C "$ROOT" show "$OLD_REF:deployment/self-host/compose.yaml" > "$src"
      version=0.7.0
    else
      src=$ROOT/deployment/self-host/compose.yaml
    fi
    "${clean[@]}" REA_PROJECT="$PROJECT" REA_PORT="$PORT" REA_UID=1000 REA_VERSION="$version" \
      REA_HTTPS_PORT="$HTTPS_PORT" REA_HOSTNAME=rea.lan REA_GW_ORIGINS="http://127.0.0.1:$PORT,https://rea.lan:$HTTPS_PORT" \
      REA_GW_TRUSTED_PROXIES="$OLD_SUBNET" REA_GW_CLIENT_IP_HEADER="$header" \
      docker compose -p "$PROJECT" -f "$src" --profile https config --format json > "$raw"
  fi
  python3 -I -c "$TRANSFORM_PY" "$stage" "$SHAPE" "$raw" "$out" "$WORK" "$PORT" "$HTTPS_PORT" "$img" "$CORE_SESSION" "$HUB_SUBNET" "$HUB_GW"
  dc "$out" config --quiet
}

# ---- the drill ---------------------------------------------------------------------------------
cmd_run() {
  SHAPE=${1:-casaos}
  [[ $SHAPE == casaos || $SHAPE == selfhost ]] || die "shape is casaos or selfhost"
  never_overwrite "$EVID/drill-$SHAPE.json"
  local started; started=$(date -Is)
  mkdir -p "$EVID"
  [[ ! -e $WORK ]] || die "$WORK exists: run 'clean' first"
  # Nothing of an earlier drill, and the ports and subnets are free.
  [[ -z $(docker ps -aq --filter "label=com.docker.compose.project=$PROJECT") ]] || die "drill containers exist: run 'clean' first"
  [[ -z $(docker network ls -q --filter "name=^${PROJECT}_") ]] || die "drill networks exist: run 'clean' first"
  if ss -ltnH | awk '{print $4}' | grep -Eq ":($PORT|$HTTPS_PORT)\$"; then die "port $PORT or $HTTPS_PORT is in use"; fi
  if docker network inspect $(docker network ls -q) -f '{{range .IPAM.Config}}{{.Subnet}} {{end}}' | tr ' ' '\n' | grep -Fxq -e "$HUB_SUBNET" -e "$OLD_SUBNET"; then die "a drill subnet is in use"; fi
  docker image inspect "$OLD_IMAGE" "$PREV_IMAGE" "$NEW_IMAGE" >/dev/null || die "images missing (run build first)"
  mkdir -p "$WORK/src" "$WORK/snap" "$WORK/backups" "$WORK/appdata/data" "$WORK/appdata/home" "$WORK/appdata/workspace"
  chmod 700 "$WORK" "$WORK/appdata/data"
  REC=$WORK/records.jsonl
  : > "$REC"
  trap 'finish' EXIT
  ORIGIN=$([[ $SHAPE == casaos ]] && echo https://chatagent.6dainas.cloud || echo "http://127.0.0.1:$PORT")
  URL=http://127.0.0.1:$PORT
  local live_before snap_before
  live_before=$(docker inspect -f '{{.Id}} {{.State.StartedAt}} {{.Image}}' herdr-rea-gateway 2>/dev/null || echo none)
  snap_before=$(core_snap)
  echo "$live_before" > "$WORK/live-before"
  echo "$snap_before" > "$WORK/snap-before"
  local old_id new_id prev_id
  old_id=$(docker image inspect -f '{{.Id}}' "$OLD_IMAGE"); new_id=$(docker image inspect -f '{{.Id}}' "$NEW_IMAGE"); prev_id=$(docker image inspect -f '{{.Id}}' "$PREV_IMAGE")
  echo "{\"old_image\":\"$OLD_IMAGE\",\"old_image_id\":\"$old_id\",\"prev_image\":\"$PREV_IMAGE\",\"prev_image_id\":\"$prev_id\",\"new_image\":\"$NEW_IMAGE\",\"new_image_id\":\"$new_id\",\"new_image_revision\":\"$(docker image inspect -f '{{index .Config.Labels "org.opencontainers.image.revision"}}' "$NEW_IMAGE")\",\"old_ref\":\"$(git -C "$ROOT" rev-parse --short "$OLD_REF")\",\"started\":\"$started\",\"shape\":\"$SHAPE\"}" > "$WORK/meta.json"

  # 1. Compose files.
  local OLD=$WORK/compose-old.json PREV=$WORK/compose-prev.json NEW=$WORK/compose-new.json NEWCF=$WORK/compose-new-cf.json
  local g
  for g in old prev new $([[ $SHAPE == selfhost ]] && echo new-cf); do
    if ! gen "$g" "$WORK/compose-$g.json" 2>"$WORK/gen.err"; then
      rec "drill compose files" FAIL "stage $g: $(tail -c 300 "$WORK/gen.err")"; return 1
    fi
  done
  if [[ $SHAPE == casaos ]]; then
    local cks; cks=$(jq -c '.checks' "$NEW.facts")
    rec "casaos file: production settings" "$(is test "$(jq '[.checks[]] | all' "$NEW.facts")" = true)" "$(jq -r '.checks | to_entries | map((if .value then "ok " else "BAD " end) + .key) | join("; ")' "$NEW.facts")" "{\"production\":$(jq -c .production "$NEW.facts"),\"checks\":$cks}"
  fi
  rec "drill compose files" PASS "generated from $([[ $SHAPE == casaos ]] && echo deployment/casaos/docker-compose.yml || echo deployment/self-host/compose.yaml) (0.7.0 stage: git $OLD_REF); compose config ok; no live path, name or port"
  # The pre-existing default network, made the way the live app's network was (no config hash).
  docker network create --label com.docker.compose.network=default --label "com.docker.compose.project=$PROJECT" \
    --label com.docker.compose.version= --subnet "$OLD_SUBNET" --gateway "$OLD_GW" "${PROJECT}_default" >/dev/null

  # 2. v1 fixture with the real 0.7.0 image.
  dc "$OLD" up -d --no-build >/dev/null 2>"$WORK/up-old.err" || true
  local cid; cid=$(dc "$OLD" ps -q gateway)
  if ! wait_up "$OLD"; then rec "0.7.0 starts" FAIL "$(tail -c 400 "$WORK/up-old.err")"; return 1; fi
  rec "0.7.0 starts" "$(is test "$(docker inspect -f '{{.Image}}' "$cid")" = "$old_id")" "container image $(docker inspect -f '{{.Image}}' "$cid" | cut -c1-19)"
  local token pw
  token=$(dc "$OLD" exec -T gateway cat /data/setup-token | tr -d '\r\n')
  pw=$(head -c 18 /dev/urandom | base64 | tr '+/' 'xy')
  req POST /api/v1/setup "$(jq -cn --arg t "$token" --arg p "$pw" '{token:$t,username:"owner",password:$p}')" "" ""
  rec "v1: owner created with the setup token" "$(is test "$ST" = 200)" "POST /api/v1/setup -> $ST"
  login "wrong password, not this one"
  rec "v1: a failed sign-in is refused" "$(is test "$ST" = 401)" "-> $ST"
  login "$pw"
  local C1=$LCOOKIE
  rec "v1: owner signs in (the fixture session)" "$(is test "$ST" = 200 -a -n "$C1")" "-> $ST, cookie $(cut -d= -f1 <<<"$C1")"
  local a1; a1=$(address_of "$C1")
  rec "v1: the Hub's TCP peer is the docker network gateway" "$(is test "$a1" = "$OLD_GW")" "0.7.0 recorded $a1 for a request to 127.0.0.1:$PORT (expected $OLD_GW)"
  local core1; core1=$(core_id "$OLD")
  rec "v1: the container's core answers hello" "$(is test -n "$core1")" "core id sha256 prefix $(short "$core1")"
  local core_file=""
  if [[ -n $core1 ]]; then
    core_file=$(dc "$OLD" exec -T gateway sh -c "grep -rlsF '$core1' /home/rea /run/rea 2>/dev/null | head -n3 | tr '\n' ' '" || true)
  fi
  # A workspace file for backup.sh --workspace and the rollback's restore --workspace.
  dc "$OLD" exec -T gateway sh -c 'printf "fixture-v1\n" > /workspace/fixture.txt'
  dc "$OLD" stop gateway >/dev/null
  local v1_ls; v1_ls=$(data_ls "$cid")
  local v1db; v1db=$(snap_db "$cid" v1)
  local v1d; v1d=$(digest "$v1db")
  ck "1 v1 fixture at rest (0.7.0 stopped)" "$(jq -r '."gateway.db".sha256' <<<"$v1_ls")"
  rec "v1: database at rest" "$(is test "$(jq -r '.user_version' <<<"$v1d")" = 1 -a "$(jq -r '.integrity' <<<"$v1d")" = ok)" "schema $(jq -r .user_version <<<"$v1d"), integrity $(jq -r .integrity <<<"$v1d"), $(jq -r .owners <<<"$v1d") owner, audit $(jq -c .fixture_audit_events <<<"$v1d"); gateway.db sha256 $(jq -r '."gateway.db".sha256' <<<"$v1_ls")" "{\"files\":$v1_ls,\"digest\":$v1d,\"core_state_files\":\"$core_file\"}"

  # 3. backup.sh against the running 0.7.0 gateway.
  dc "$OLD" start gateway >/dev/null; wait_up "$OLD" || true
  local b1out b1 rootmode1 rootmode2
  rootmode1=$(stat -c %a "$WORK/backups")
  b1out=$(COMPOSE_FILE=$OLD COMPOSE_PROJECT_NAME=$PROJECT REA_BACKUP_DIR=$WORK/backups "$ROOT/deployment/self-host/backup.sh" --workspace 2>&1) || true
  rootmode2=$(stat -c %a "$WORK/backups")
  b1=$(sed -nE 's/^backup: ([^ ]+) \(.*/\1/p' <<<"$b1out" | head -n1)
  local b1ok=FAIL
  if [[ -n $b1 && -f $b1/gateway.db && ! -e $b1/hub.key ]] && (cd "$b1" && sha256sum --quiet -c SHA256SUMS) && grep -qx 'schema=1' "$b1/INFO" \
     && [[ $(stat -c %a "$b1") == 700 && $(stat -c %a "$b1/gateway.db") == 600 ]]; then b1ok=PASS; fi
  local b1d; b1d=$(digest "$b1/gateway.db" 2>/dev/null || echo '{}')
  [[ $(jq -r .owner_digest <<<"$b1d") == $(jq -r .owner_digest <<<"$v1d") && $(jq -r .fixture_sessions_digest <<<"$b1d") == $(jq -r .fixture_sessions_digest <<<"$v1d") ]] || b1ok=FAIL
  rec "backup.sh on 0.7.0 (schema 1, no hub.key yet)" "$b1ok" "$(tr '\n' ' ' <<<"$b1out" | cut -c1-200); files $(ls "$b1" 2>/dev/null | tr '\n' ' ')" "{\"gateway_db_sha256\":\"$(sha "$b1/gateway.db" 2>/dev/null)\",\"digest\":$b1d}"
  local b1sha; b1sha=$(sha "$b1/gateway.db")
  ck "2 backup.sh copy of the running 0.7.0 database (v1 backup)" "$b1sha"
  local wsfile staged
  wsfile=$(tar -xzOf "$b1/workspace.tar.gz" ./fixture.txt 2>/dev/null || true)
  staged=$(dc "$OLD" exec -T gateway sh -c 'ls -A /data | grep -c -e "^workspace-" -e "^backup-" || true' | tr -d '\r')
  rec "backup.sh --workspace: streamed out of the container, nothing left in /data" "$(is test "$wsfile" = fixture-v1 -a "$staged" = 0 -a -n "$(grep -E '^[0-9a-f]{64}  workspace\.tar\.gz$' "$b1/SHA256SUMS" 2>/dev/null)" -a "$(grep -x 'workspace=yes' "$b1/INFO" 2>/dev/null)" = workspace=yes)" "workspace.tar.gz in SHA256SUMS and INFO; fixture.txt in it: ${wsfile:-missing}; backup-*/workspace-* files left in /data: $staged"
  rec "backup.sh leaves an existing REA_BACKUP_DIR's mode as it is" "$(is test "$rootmode1" = "$rootmode2" -a "$(stat -c %a "$b1" 2>/dev/null)" = 700)" "backup root mode before $rootmode1, after $rootmode2; new backup folder $(stat -c %a "$b1" 2>/dev/null)"

  # 4. Upgrade: the new image on the same data (migration v1 -> v2 with its automatic backup).
  dc "$NEW" up -d --no-build >/dev/null 2>"$WORK/up-new.err" || true
  cid=$(dc "$NEW" ps -q gateway)
  if ! wait_up "$NEW"; then rec "upgrade: the new image starts" FAIL "$(tail -c 400 "$WORK/up-new.err") $(docker logs --tail 5 "$cid" 2>&1 | tail -c 400)"; return 1; fi
  local netinfo; netinfo=$(docker inspect -f '{{range $k,$v := .NetworkSettings.Networks}}{{$k}}={{$v.IPAddress}} gw={{$v.Gateway}} {{end}}' "$cid")
  rec "upgrade: the new image starts" "$(is test "$(docker inspect -f '{{.Image}}' "$cid")" = "$new_id")" "container image $(docker inspect -f '{{.Image}}' "$cid" | cut -c1-19); networks $netinfo"
  if [[ $SHAPE == casaos ]]; then
    rec "upgrade: compose moved the container to the pinned hub network" "$(is test "$netinfo" = "${PROJECT}_hub=172.31.193.2 gw=$HUB_GW ")" "$netinfo"
  fi
  local mlog; mlog=$(docker logs "$cid" 2>&1 | grep -m1 'gateway.db migrated' || true)
  local logsha; logsha=$(sed -nE 's/.*sha256 ([0-9a-f]{64}).*/\1/p' <<<"$mlog")
  rec "upgrade: the log names the automatic backup and its sha256" "$(is test -n "$logsha")" "$(sed -E 's/^.*(gateway.db migrated)/\1/' <<<"$mlog" | cut -c1-220)"
  local C2; login "$pw"; C2=$LCOOKIE
  rec "v2: owner signs in with the same password" "$(is test "$ST" = 200 -a -n "$C2")" "-> $ST"
  req GET /api/v1/auth/me "" "$C1" ""
  rec "v2: the v1 fixture session still works" "$(is test "$ST" = 200 -a "$(jb .username)" = owner)" "GET /api/v1/auth/me with the 0.7.0 cookie -> $ST $(jb .username)"
  req GET /api/v2/hub "" "" ""
  local hub1; hub1=$(cat "$WORK/body")
  rec "v2: GET /api/v2/hub" "$(is test "$ST" = 200 -a "$(jb '.hub_id | startswith("hb_")')" = true -a "$(jb .connectors_enabled)" = false -a "$(jb .pairing_open)" = false)" "-> $ST name \"$(jb .name)\", version $(jb .version), fingerprint $(jb .hub_fpr | cut -c1-16)..., connectors_enabled $(jb .connectors_enabled), pairing_open $(jb .pairing_open), protocols $(jb '.protocols|join(",")')"
  local fpr1 hubid1; fpr1=$(jq -r .hub_fpr <<<"$hub1"); hubid1=$(jq -r .hub_id <<<"$hub1")
  local hubver binver; hubver=$(jq -r .version <<<"$hub1")
  binver=$(docker run --rm --network none --entrypoint /opt/herdr-rea/herdr-rea-gateway "$NEW_IMAGE" --version 2>&1 | head -n1)
  if [[ -n $EXPECT_VERSION ]]; then
    rec "v2: the new image reports version $EXPECT_VERSION" "$(is test "$hubver" = "$EXPECT_VERSION" -a "$binver" = "herdr-rea-gateway $EXPECT_VERSION")" "/api/v2/hub version $hubver, herdr-rea-gateway --version: $binver"
  else
    rec "v2: the version the new image reports" NOTE "/api/v2/hub version $hubver, herdr-rea-gateway --version: $binver (gateway/Cargo.toml decides it; a 0.8.0 release needs it bumped)"
  fi
  local s404a s404b
  ORIGIN_SAVE=$ORIGIN; ORIGIN=""
  req GET /api/v2/connector "" "" ""; s404a=$ST
  req POST /api/v2/pairing/requests '{}' "" ""; s404b=$ST
  ORIGIN=$ORIGIN_SAVE
  rec "v2: connector and pairing routes are off (TM-29)" "$(is test "$s404a" = 404 -a "$s404b" = 404)" "GET /api/v2/connector -> $s404a, POST /api/v2/pairing/requests -> $s404b"
  if [[ $SHAPE == casaos ]]; then
    local a2 a3 a4 Cx
    a2=$(address_of "$C2")
    login "$pw" -H "CF-Connecting-IP: 203.0.113.7"; Cx=$LCOOKIE; a3=$(address_of "$Cx")
    login "$pw" -H "CF-Connecting-IP: 203.0.113.7" -H "CF-Connecting-IP: 198.51.100.4"; Cx=$LCOOKIE; a4=$(address_of "$Cx")
    rec "v2 client address: the peer through docker-proxy is the hub gateway $HUB_GW" "$(is test "$a2" = "$HUB_GW")" "no header -> $a2"
    rec "v2 client address: CF-Connecting-IP from the trusted peer is the client" "$(is test "$a3" = 203.0.113.7)" "CF-Connecting-IP 203.0.113.7 -> $a3"
    rec "v2 client address: two CF-Connecting-IP values are ignored" "$(is test "$a4" = "$HUB_GW")" "two values -> $a4"
  else
    local a2; a2=$(address_of "$C2")
    rec "v2 client address: the published port's peer is the network gateway" "$(is test "$a2" = "$OLD_GW")" "no header -> $a2 (trusted list $OLD_SUBNET, header x-forwarded-for)"
  fi
  req GET /api/v2/machines "" "$C2" ""
  local core2m; core2m=$(jb '[.[] | select(.role == "hub-container")][0].core_id // empty')
  local core2; core2=$(core_id "$NEW")
  rec "v2: the Hub core keeps its id across the image upgrade" "$(is test -n "$core1" -a "$core2" = "$core1" -a "$core2m" = "$core1")" "hello id $(short "$core2") (v1 $(short "$core1")); registry hub-container core_id $(short "$core2m"); state file(s): ${core_file:-unknown}"
  local ws; ws=$(dc "$NEW" exec -T gateway sh -c 'cd /data && stat -c "%n %a" hub.key backups backups/* 2>/dev/null' | tr '\n' ';')
  # Work done on 0.8.0 that the rollback's restore --workspace takes back.
  dc "$NEW" exec -T gateway sh -c 'printf "fixture-v2\n" > /workspace/fixture.txt'
  dc "$NEW" stop gateway >/dev/null
  local v2_ls; v2_ls=$(data_ls "$cid")
  local v2db; v2db=$(snap_db "$cid" v2)
  local v2d; v2d=$(digest "$v2db")
  ck "3 v2 at rest after the upgrade (new image stopped)" "$(jq -r '."gateway.db".sha256' <<<"$v2_ls")"
  # The automatic pre-migration backup.
  local auto; auto=$(jq -r 'keys[] | select(test("^backups/gateway-v1-.*Z\\.db$"))' <<<"$v2_ls" | head -n1)
  local autosha; autosha=$(jq -r --arg k "$auto" '.[$k].sha256 // empty' <<<"$v2_ls")
  local autod='{}'
  if [[ -n $auto ]]; then
    mkdir -p "$WORK/snap/auto"; docker cp "$cid:/data/$auto" "$WORK/snap/auto/gateway.db" >/dev/null
    autod=$(digest "$WORK/snap/auto/gateway.db")
  fi
  local sidecar; sidecar=$(docker run --rm --network none --volumes-from "$cid:ro" debian:bookworm-slim sh -c "cat '/data/$auto.sha256' 2>/dev/null" | cut -c1-64)
  ck "4 automatic pre-migration backup (backups/gateway-v1-*.db)" "$autosha"
  rec "v2: automatic pre-migration backup" "$(is test -n "$auto" -a "$autosha" = "$logsha" -a "$sidecar" = "$autosha" -a "$(jq -r --arg k "$auto" '.[$k].mode' <<<"$v2_ls")" = 600 -a "$(jq -r '."backups".mode' <<<"$v2_ls")" = 700 -a "$(jq -r .user_version <<<"$autod")" = 1 -a "$(jq -r .owner_digest <<<"$autod")" = "$(jq -r .owner_digest <<<"$v1d")" -a "$(jq -r .fixture_sessions_digest <<<"$autod")" = "$(jq -r .fixture_sessions_digest <<<"$v1d")" -a "$(jq -r .fixture_audit_digest <<<"$autod")" = "$(jq -r .fixture_audit_digest <<<"$v1d")")" "$auto: 0600 in a 0700 folder, sha256 = log = .sha256 file: $([[ $autosha == "$logsha" && $sidecar == "$autosha" ]] && echo yes || echo no); schema 1 with the v1 owner, sessions and audit digests" "{\"auto_backup_sha256\":\"$autosha\",\"digest\":$autod}"
  rec "v2: database at rest" "$(is test "$(jq -r .user_version <<<"$v2d")" = 2 -a "$(jq -r .integrity <<<"$v2d")" = ok -a "$(jq -r .owner_digest <<<"$v2d")" = "$(jq -r .owner_digest <<<"$v1d")" -a "$(jq -r .fixture_sessions_digest <<<"$v2d")" = "$(jq -r .fixture_sessions_digest <<<"$v1d")" -a "$(jq -r .fixture_audit_digest <<<"$v2d")" = "$(jq -r .fixture_audit_digest <<<"$v1d")" -a "$(jq -r '."hub.key".mode' <<<"$v2_ls")" = 600)" "schema $(jq -r .user_version <<<"$v2d"), integrity $(jq -r .integrity <<<"$v2d"); owner, fixture sessions and fixture audit rows unchanged; hub row $(jq -c .hub_row <<<"$v2d"); hub.key 0$(jq -r '."hub.key".mode' <<<"$v2_ls"); gateway.db sha256 $(jq -r '."gateway.db".sha256' <<<"$v2_ls")" "{\"files\":$v2_ls,\"digest\":$v2d}"

  # 5. backup.sh on 0.8.0: the database and hub.key.
  dc "$NEW" start gateway >/dev/null; wait_up "$NEW" || true
  if [[ $SHAPE == selfhost ]]; then
    cmd_caddy_checks "$NEW" "$NEWCF" "$pw"
    # The checks re-created the gateway container (other settings, same volumes).
    cid=$(dc "$NEW" ps -aq gateway)
  fi
  local b2out b2
  b2out=$(COMPOSE_FILE=$NEW COMPOSE_PROJECT_NAME=$PROJECT REA_BACKUP_DIR=$WORK/backups "$ROOT/deployment/self-host/backup.sh" 2>&1) || true
  b2=$(sed -nE 's/^backup: ([^ ]+) \(.*/\1/p' <<<"$b2out" | head -n1)
  local keysha; keysha=$(jq -r '."hub.key".sha256' <<<"$v2_ls")
  local leftover; leftover=$(dc "$NEW" exec -T gateway sh -c 'ls /data | grep -c "^backup-" || true' | tr -d '\r')
  local b2ok=FAIL
  ck "5 backup.sh copy of the running 0.8.0 database (v2 backup, with hub.key)" "$(sha "$b2/gateway.db" 2>/dev/null)"
  if [[ -n $b2 && -f $b2/gateway.db && -f $b2/hub.key ]] && (cd "$b2" && sha256sum --quiet -c SHA256SUMS) && grep -qx 'schema=2' "$b2/INFO" \
     && grep -q ' hub.key$' "$b2/SHA256SUMS" && [[ $(sha "$b2/hub.key") == "$keysha" && $(stat -c %a "$b2/hub.key") == 600 && $leftover == 0 ]]; then b2ok=PASS; fi
  rec "backup.sh on 0.8.0 (schema 2 with hub.key)" "$b2ok" "$(tr '\n' ' ' <<<"$b2out" | cut -c1-200); files $(ls "$b2" 2>/dev/null | tr '\n' ' '); hub.key = /data/hub.key: $([[ $(sha "$b2/hub.key" 2>/dev/null) == "$keysha" ]] && echo yes || echo no); temporary copies left in /data: $leftover" "{\"gateway_db_sha256\":\"$(sha "$b2/gateway.db" 2>/dev/null)\",\"hub_key_matches\":$([[ $(sha "$b2/hub.key" 2>/dev/null) == "$keysha" ]] && echo true || echo false)}"

  # 6. 0.7.0 refuses the migrated database (it can never run on schema 2).
  dc "$NEW" stop gateway >/dev/null
  local pre; pre=$(jq -r '."gateway.db".sha256' <<<"$(data_ls "$cid")")
  local refuse rrc=0
  refuse=$(timeout 90 docker compose -p "$PROJECT" -f "$OLD" run --rm --no-deps -T gateway 2>&1) || rrc=$?
  local post; post=$(jq -r '."gateway.db".sha256' <<<"$(data_ls "$cid")")
  ck "6a before 0.7.0 is started on the schema-2 database" "$pre"
  ck "6b after 0.7.0 refused it" "$post"
  rec "0.7.0 refuses the schema-2 database and leaves it unchanged" "$(is test "$rrc" != 0 -a "$rrc" != 124 -a "${#pre}" = 64 -a "$pre" = "$post" -a -n "$(grep -o 'newer gateway (schema 2)' <<<"$refuse")")" "exit $rrc: $(grep -o 'newer gateway[^"]*' <<<"$refuse" | head -n1 | cut -c1-120); gateway.db sha256 before $pre after $post"

  # 7. Data loss: gateway.db and hub.key are gone. The gateway comes back on the empty folder
  # (as `restart: unless-stopped` would): a new database and a new Hub identity. Only then does
  # the owner restore the v2 backup: the original Hub comes back, the new files are kept aside.
  docker run --rm --network none --volumes-from "$cid" --user 0 debian:bookworm-slim sh -c 'rm -f /data/gateway.db /data/gateway.db-wal /data/gateway.db-shm /data/hub.key'
  dc "$NEW" start gateway >/dev/null
  local fresh_st=000 fresh_id="" fresh_fpr=""
  if wait_up "$NEW"; then
    req GET /api/v2/hub "" "" ""
    fresh_st=$ST; fresh_id=$(jb .hub_id); fresh_fpr=$(jb .hub_fpr)
  fi
  rec "loss: the gateway restarts on the empty data folder with a new Hub identity" "$(is test "$fresh_st" = 200 -a -n "$fresh_id" -a "$fresh_id" != "$hubid1" -a -n "$fresh_fpr" -a "$fresh_fpr" != "$fpr1")" "GET /api/v2/hub -> $fresh_st; a new hub id: $([[ -n $fresh_id && $fresh_id != "$hubid1" ]] && echo yes || echo no); a new key fingerprint: $([[ -n $fresh_fpr && $fresh_fpr != "$fpr1" ]] && echo yes || echo no)"
  local pre7_ls; pre7_ls=$(data_ls "$cid")
  local r2out r2rc=0
  r2out=$(COMPOSE_FILE=$NEW COMPOSE_PROJECT_NAME=$PROJECT "$ROOT/deployment/self-host/restore.sh" "$b2" 2>&1) || r2rc=$?
  wait_up "$NEW" || true
  req GET /api/v2/hub "" "" ""
  local fpr2 hubid2; fpr2=$(jb .hub_fpr); hubid2=$(jb .hub_id)
  login "$pw"
  local lst=$ST
  req GET /api/v1/auth/me "" "$C1" ""
  rec "restore.sh of the v2 backup over the new Hub" "$(is test "$r2rc" = 0 -a "$fpr2" = "$fpr1" -a "$hubid2" = "$hubid1" -a "$lst" = 200 -a "$ST" = 200)" "restore exit $r2rc; original Hub id and fingerprint back: $([[ $fpr2 == "$fpr1" && $hubid2 == "$hubid1" ]] && echo yes || echo no); owner login -> $lst; fixture session -> $ST; $(tr '\n' ' ' <<<"$r2out" | cut -c1-240)"
  local post7_ls; post7_ls=$(data_ls "$cid")
  local k7 d7 kd7
  k7=$(new_keys "$pre7_ls" "$post7_ls" '^hub\.key\.replaced-[0-9TZ-]+$' | head -n1)
  d7=$(new_keys "$pre7_ls" "$post7_ls" '^gateway\.db\.replaced-[0-9TZ]+(-[0-9]+)?$' | head -n1)
  kd7=$(kept_db "$cid" "$d7")
  rec "restore.sh keeps the new Hub's hub.key and gateway.db aside (0600), not deleted" "$(is test -n "$k7" -a -n "$d7" \
      -a "$(jq -r --arg k "$k7" '.[$k].mode' <<<"$post7_ls")" = 600 -a "$(jq -r --arg k "$k7" '.[$k].size' <<<"$post7_ls")" = 32 \
      -a "$(jq -r --arg k "$k7" '.[$k].sha256' <<<"$post7_ls")" = "$(jq -r '."hub.key".sha256' <<<"$pre7_ls")" \
      -a "$(jq -r '."hub.key".sha256' <<<"$post7_ls")" = "$keysha" \
      -a "$(jq -r --arg k "$d7" '.[$k].mode' <<<"$post7_ls")" = 600 -a "$kd7" = "2 $fresh_id" \
      -a -n "$(grep -o 'current hub.key is kept as' <<<"$r2out")" -a -n "$(grep -o 'current gateway.db is kept as' <<<"$r2out")")" \
    "kept key ${k7:-none} (mode $(jq -r --arg k "$k7" '.[$k].mode // "-"' <<<"$post7_ls"), $(jq -r --arg k "$k7" '.[$k].size // "-"' <<<"$post7_ls") bytes, the new Hub's key: $([[ -n $k7 && $(jq -r --arg k "$k7" '.[$k].sha256' <<<"$post7_ls") == "$(jq -r '."hub.key".sha256' <<<"$pre7_ls")" ]] && echo yes || echo no)); hub.key now the backup's: $([[ $(jq -r '."hub.key".sha256' <<<"$post7_ls") == "$keysha" ]] && echo yes || echo no); kept database ${d7:-none} (mode $(jq -r --arg k "$d7" '.[$k].mode // "-"' <<<"$post7_ls"), schema and hub: $([[ $kd7 == "2 $fresh_id" ]] && echo "2, the new Hub" || echo "${kd7:-unreadable}" | cut -c1-12))"

  # 8. Rollback: restore the v1 backup (gateway stopped), then start the 0.7.0 image.
  local pre8_ls; pre8_ls=$(data_ls "$cid")
  local r1out r1rc=0
  r1out=$(COMPOSE_FILE=$NEW COMPOSE_PROJECT_NAME=$PROJECT "$ROOT/deployment/self-host/restore.sh" "$b1" --no-start --workspace 2>&1) || r1rc=$?
  local rb_ls; rb_ls=$(data_ls "$cid")
  local replaced d8 kd8
  replaced=$(new_keys "$pre8_ls" "$rb_ls" '^hub\.key\.replaced-[0-9TZ-]+$' | head -n1)
  d8=$(new_keys "$pre8_ls" "$rb_ls" '^gateway\.db\.replaced-[0-9TZ]+(-[0-9]+)?$' | head -n1)
  kd8=$(kept_db "$cid" "$d8")
  ck "7 rollback: restored v1 database (restore.sh --no-start), must equal 2" "$(jq -r '."gateway.db".sha256' <<<"$rb_ls")"
  rec "rollback: restore.sh --no-start puts the v1 database back byte for byte" "$(is test "$r1rc" = 0 -a "$(jq -r '."gateway.db".sha256' <<<"$rb_ls")" = "$b1sha" -a "$(jq -r '."hub.key" // empty' <<<"$rb_ls")" = "" -a -n "$replaced" -a "$(jq -r --arg k "$replaced" '.[$k].mode // empty' <<<"$rb_ls")" = 600 -a "$(jq -r --arg k "$replaced" '.[$k].sha256 // empty' <<<"$rb_ls")" = "$keysha" -a "$(docker inspect -f '{{.State.Running}}' "$cid")" = false)" "restore exit $r1rc; gateway.db sha256 $(jq -r '."gateway.db".sha256' <<<"$rb_ls") (v1 backup $b1sha); the Hub's hub.key moved aside as ${replaced:-none}; gateway stopped: $(docker inspect -f '{{.State.Running}}' "$cid" | sed 's/false/yes/;s/true/no/')" "{\"files\":$rb_ls}"
  rec "rollback: the schema-2 database is kept aside, not deleted" "$(is test -n "$d8" -a "$(jq -r --arg k "$d8" '.[$k].mode // empty' <<<"$rb_ls")" = 600 -a "$kd8" = "2 $hubid1")" "kept as ${d8:-none} (mode $(jq -r --arg k "$d8" '.[$k].mode // "-"' <<<"$rb_ls")); schema 2 of the original Hub: $([[ $kd8 == "2 $hubid1" ]] && echo yes || echo no)"
  dc "$OLD" up -d --no-build >/dev/null 2>"$WORK/up-rollback.err" || true
  cid=$(dc "$OLD" ps -q gateway)
  if ! wait_up "$OLD"; then rec "rollback: 0.7.0 starts on the restored v1 database" FAIL "$(tail -c 400 "$WORK/up-rollback.err") $(docker logs --tail 5 "$cid" 2>&1 | tail -c 300)"; return 1; fi
  rec "rollback: 0.7.0 starts on the restored v1 database" "$(is test "$(docker inspect -f '{{.Image}}' "$cid")" = "$old_id")" "container image $(docker inspect -f '{{.Image}}' "$cid" | cut -c1-19); networks $(docker inspect -f '{{range $k,$v := .NetworkSettings.Networks}}{{$k}}={{$v.IPAddress}} {{end}}' "$cid")"
  login "$pw"; local C3=$LCOOKIE
  rec "rollback: owner signs in on 0.7.0" "$(is test "$ST" = 200 -a -n "$C3")" "-> $ST"
  req GET /api/v1/auth/me "" "$C1" ""
  rec "rollback: the v1 fixture session still works" "$(is test "$ST" = 200)" "-> $ST"
  req GET /api/v2/hub "" "" ""
  rec "rollback: no /api/v2 (0.7.0 serves the web app's index there)" "$(is test "$(jb '.hub_id // empty' 2>/dev/null)" = "")" "-> $ST $(head -c 15 "$WORK/body" | tr -d '\n')"
  local core3; core3=$(core_id "$OLD")
  rec "rollback: the core id is the v1 one" "$(is test -n "$core1" -a "$core3" = "$core1")" "hello id $(short "$core3")"
  local wsback; wsback=$(dc "$OLD" exec -T gateway cat /workspace/fixture.txt 2>/dev/null | tr -d '\r')
  rec "rollback: restore.sh --workspace brings the v1 workspace back" "$(is test "$wsback" = fixture-v1)" "fixture.txt after the rollback: ${wsback:-missing} (changed to fixture-v2 on 0.8.0)"
  dc "$OLD" stop gateway >/dev/null
  local rb2_ls; rb2_ls=$(data_ls "$cid")
  local rbdb; rbdb=$(snap_db "$cid" rollback)
  local rbd; rbd=$(digest "$rbdb")
  ck "8 after the 0.7.0 rollback run (sign-ins changed it)" "$(jq -r '."gateway.db".sha256' <<<"$rb2_ls")"
  rec "rollback: database at rest" "$(is test "$(jq -r .user_version <<<"$rbd")" = 1 -a "$(jq -r .integrity <<<"$rbd")" = ok -a "$(jq -r .owner_digest <<<"$rbd")" = "$(jq -r .owner_digest <<<"$v1d")" -a "$(jq -r .fixture_sessions_digest <<<"$rbd")" = "$(jq -r .fixture_sessions_digest <<<"$v1d")" -a "$(jq -r .fixture_audit_digest <<<"$rbd")" = "$(jq -r .fixture_audit_digest <<<"$v1d")")" "schema $(jq -r .user_version <<<"$rbd"), integrity $(jq -r .integrity <<<"$rbd"), v1 owner, sessions and audit digests equal; gateway.db sha256 $(jq -r '."gateway.db".sha256' <<<"$rb2_ls") (changed by the sign-ins since)" "{\"files\":$rb2_ls,\"digest\":$rbd}"

  # 9. The contract names the -prev 0.7.0 image as the rollback image: it serves the same data.
  dc "$PREV" up -d --no-build >/dev/null 2>"$WORK/up-prev.err" || true
  cid=$(dc "$PREV" ps -q gateway)
  if ! wait_up "$PREV"; then rec "rollback: the -prev 0.7.0 image starts on the v1 data" FAIL "$(tail -c 400 "$WORK/up-prev.err") $(docker logs --tail 5 "$cid" 2>&1 | tail -c 300)"; return 1; fi
  login "$pw"
  local pst=$ST
  req GET /api/v1/auth/me "" "$C1" ""
  rec "rollback: the -prev 0.7.0 image starts on the v1 data, owner signs in" "$(is test "$(docker inspect -f '{{.Image}}' "$cid")" = "$prev_id" -a "$pst" = 200 -a "$ST" = 200)" "container image $(docker inspect -f '{{.Image}}' "$cid" | cut -c1-19); owner login -> $pst; v1 fixture session -> $ST"
  dc "$PREV" stop gateway >/dev/null
  local pv_ls; pv_ls=$(data_ls "$cid")
  local pvd; pvd=$(digest "$(snap_db "$cid" prev)")
  ck "9 after the -prev 0.7.0 run" "$(jq -r '."gateway.db".sha256' <<<"$pv_ls")"
  rec "rollback (-prev): database at rest" "$(is test "$(jq -r .user_version <<<"$pvd")" = 1 -a "$(jq -r .integrity <<<"$pvd")" = ok -a "$(jq -r .owner_digest <<<"$pvd")" = "$(jq -r .owner_digest <<<"$v1d")" -a "$(jq -r .fixture_audit_digest <<<"$pvd")" = "$(jq -r .fixture_audit_digest <<<"$v1d")")" "schema $(jq -r .user_version <<<"$pvd"), integrity $(jq -r .integrity <<<"$pvd"); gateway.db sha256 $(jq -r '."gateway.db".sha256' <<<"$pv_ls")" "{\"files\":$pv_ls,\"digest\":$pvd}"
  # 10. Rollback in place: the new deployment file with only the image set back to 0.7.0 (same
  # network and settings; 0.7.0 ignores the M08 variables). The CasaOS runbook's fallback when the
  # old network cannot be used.
  local RBNEW=$WORK/compose-rollback-newfile.json
  jq --arg i "$OLD_IMAGE" '.services.gateway.image = $i' "$NEW" > "$RBNEW"
  dc "$RBNEW" up -d --no-build gateway >/dev/null 2>"$WORK/up-rbnew.err" || true
  local cid10; cid10=$(dc "$RBNEW" ps -q gateway)
  if wait_up "$RBNEW"; then
    login "$pw"
    local rst=$ST
    req GET /api/v1/auth/me "" "$C1" ""
    local rnet; rnet=$(docker inspect -f '{{range $k,$v := .NetworkSettings.Networks}}{{$k}}={{$v.IPAddress}} {{end}}' "$cid10")
    rec "rollback in place: 0.7.0 image under the new deployment file, owner signs in" "$(is test "$(docker inspect -f '{{.Image}}' "$cid10")" = "$old_id" -a "$rst" = 200 -a "$ST" = 200)" "container image $(docker inspect -f '{{.Image}}' "$cid10" | cut -c1-19); networks $rnet; owner login -> $rst; v1 fixture session -> $ST"
  else
    rec "rollback in place: 0.7.0 image under the new deployment file, owner signs in" FAIL "$(tail -c 300 "$WORK/up-rbnew.err") $(docker logs --tail 5 "$cid10" 2>&1 | tail -c 300)"
  fi
  dc "$RBNEW" stop gateway >/dev/null
}

# selfhost only: Caddy (https profile) in front of the upgraded gateway.
cmd_caddy_checks() {
  local NEW=$1 NEWCF=$2 pw=$3 a
  local save_url=$URL save_origin=$ORIGIN
  local tls=(-k --resolve "rea.lan:$HTTPS_PORT:127.0.0.1")
  local forged=(-H "X-Forwarded-For: 198.51.100.9" -H "CF-Connecting-IP: 203.0.113.7" -H "True-Client-IP: 203.0.113.8")
  local i
  for i in $(seq 30); do curl -sk --max-time 2 "${tls[@]}" -o /dev/null "https://rea.lan:$HTTPS_PORT/api/v1/health" && break; sleep 1; done
  URL=https://rea.lan:$HTTPS_PORT; ORIGIN=https://rea.lan:$HTTPS_PORT
  login "$pw" "${tls[@]}" "${forged[@]}"
  local st1=$ST c1=$LCOOKIE
  # The address the Hub recorded for that session, read straight from the gateway.
  URL=$save_url; ORIGIN=$save_origin
  a=$(address_of "$c1")
  rec "caddy: forged X-Forwarded-For/CF-Connecting-IP/True-Client-IP do not become the client" "$(is test "$st1" = 200 -a "$a" = "$OLD_GW")" "login via Caddy -> $st1, recorded $a (Caddy's view of the client, expected $OLD_GW)"
  # The gateway deliberately in cf-connecting-ip mode: only Caddy's header_up removal keeps the forged value out.
  dc "$NEWCF" up -d --no-build gateway >/dev/null 2>&1 || true
  URL=$save_url; ORIGIN=$save_origin; wait_up "$NEWCF" || true
  for i in $(seq 30); do curl -sk --max-time 2 "${tls[@]}" -o /dev/null "https://rea.lan:$HTTPS_PORT/api/v1/health" && break; sleep 1; done
  URL=https://rea.lan:$HTTPS_PORT; ORIGIN=https://rea.lan:$HTTPS_PORT
  login "$pw" "${tls[@]}" "${forged[@]}"
  local st2=$ST c2=$LCOOKIE a2
  URL=$save_url; ORIGIN=$save_origin
  a2=$(address_of "$c2")
  login "$pw" -H "CF-Connecting-IP: 203.0.113.7"
  local a3; a3=$(address_of "$LCOOKIE")
  rec "caddy: header_up strips CF-Connecting-IP (gateway in cf-connecting-ip mode)" "$(is test "$st2" = 200 -a "$a2" = "$OLD_GW" -a "$a3" = 203.0.113.7)" "via Caddy -> $a2; control, same header straight to the gateway from the trusted peer -> $a3"
  dc "$NEW" up -d --no-build gateway >/dev/null 2>&1 || true
  wait_up "$NEW" || true
}

# scripts-test: offline checks of backup.sh / restore.sh / install.sh (argument and checksum
# refusals, the same-project-name guard, install.sh's version and rollback-image checks, the
# backup folder and caller-relative paths) with a fake `docker` on PATH: no Docker call is made.
cmd_scripts_test() (
  set +e -uo pipefail
  never_overwrite "$EVID/scripts-test.json"
  local W=$BASE_DIR/scripts-test
  [[ ! -e $W ]] || die "$W exists; remove it first"
  local started; started=$(date -Is)
  trap 'rm -rf "$BASE_DIR/scripts-test"' EXIT
  # A tree like the release: deployment/self-host/ beside gateway/Cargo.toml (install.sh reads it).
  mkdir -p "$W/bin" "$W/tree/deployment/self-host" "$W/tree/gateway" "$W/caller"
  cp "$ROOT"/deployment/self-host/{backup.sh,restore.sh,install.sh,compose.yaml,.env.example} "$W/tree/deployment/self-host/"
  SH=$(cd "$W/tree/deployment/self-host" && pwd -P)
  tree_version() { printf '[package]\nname = "herdr-rea-gateway"\nversion = "%s"\n' "$1" > "$W/tree/gateway/Cargo.toml"; }
  tree_version 0.8.0
  LOG=$W/docker-calls.log
  cat > "$W/bin/docker" <<EOF
#!/usr/bin/env bash
# fake docker: answers read-only questions, records and refuses everything else
echo "\$*" >> "$LOG"
case "\$*" in
  "compose version"*) echo "Docker Compose version fake"; exit 0 ;;
  "compose config --quiet"*) exit 0 ;;
  "compose config --images"*) echo "\${FAKE_TARGET:-herdr-rea-gateway:0.8.0-uid10001}"; exit 0 ;;
  "compose ps -q gateway"*) if [[ -n \${FAKE_RUNNING-fakeid123} ]]; then echo "\${FAKE_RUNNING-fakeid123}"; fi; exit 0 ;;
  "compose ps -aq gateway"*) echo fakeid123; exit 0 ;;
  "image inspect -f"*) echo "\${FAKE_LABEL-}"; exit 0 ;;
  "image inspect"*) [[ \${FAKE_IMAGE:-0} == 1 ]]; exit \$? ;;
  inspect*working_dir*) echo "\${FAKE_WD:-/var/lib/6dainas-os/apps/herdr-rea}"; exit 0 ;;
  inspect*project*) echo herdr-rea; exit 0 ;;
  inspect*Config.Image*) echo herdr-rea-gateway:0.7.0-uid10001; exit 0 ;;
esac
echo "FORBIDDEN \$*" >> "$LOG"
exit 99
EOF
  chmod +x "$W/bin/docker"
  export PATH=$W/bin:$PATH
  unset COMPOSE_FILE COMPOSE_PROJECT_NAME REA_BACKUP_DIR
  mk_backup() { # mk_backup <dir> <schema> [key-size|none] [listkey yes|no]
    local d=$1; mkdir -p "$d"
    python3 -I -c 'import sqlite3,sys; c=sqlite3.connect(sys.argv[1]); c.execute("CREATE TABLE owner (id INTEGER)"); c.execute("PRAGMA user_version=%d" % int(sys.argv[2])); c.commit()' "$d/gateway.db" "$2"
    local files=(gateway.db)
    if [[ ${3:-none} != none ]]; then head -c "$3" /dev/urandom > "$d/hub.key"; [[ ${4:-yes} == yes ]] && files+=(hub.key); fi
    (cd "$d" && sha256sum "${files[@]}" > SHA256SUMS)
  }
  results=()
  note() { # note <PASS|FAIL> <line>
    printf '%s  %s\n' "$1" "$2" | tee -a "$W/out.txt"
    results+=("$1")
  }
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
    note "$ok" "$name (rc $rc, forbidden docker calls $forb${FF:+, first refused call: ${first:0:60}})"
    [[ $ok == PASS ]] || { echo "    output: ${out:0:400}"; }
  }
  incaller() { (cd "$W/caller" && "$@"); }
  # The drill's own evidence guard, against S18's committed evidence. Safe even if the guard broke:
  # the fake docker has no images (run dies at "images missing" before writing anything), and the
  # nested scripts-test shares this run's work folder, which exists (it dies there).
  t "drill run: existing drill evidence (S18's, the defaults) is never overwritten; refused before any docker call" 3 "drill-casaos.json exists: set REA_DRILL_SLICE" no -- \
    env -u REA_DRILL_OVERWRITE -u REA_DRILL_SLICE REA_DRILL_BASE="$BASE_DIR" REA_DRILL_EVID="$ROOT/docs/evidence/m08/s18" "$SELF" run casaos
  if [[ ! -s $LOG ]]; then note PASS "drill run refusal: no docker call at all"; else note FAIL "drill run refusal: docker was called: $(head -c 200 "$LOG")"; fi
  t "drill scripts-test: existing scripts-test.json (S18's) is never overwritten" 3 "scripts-test.json exists: set REA_DRILL_SLICE" no -- \
    env -u REA_DRILL_OVERWRITE -u REA_DRILL_SLICE REA_DRILL_BASE="$BASE_DIR" REA_DRILL_EVID="$ROOT/docs/evidence/m08/s18" "$SELF" scripts-test
  t "drill: REA_DRILL_OVERWRITE other than 0/1 refused" 3 "REA_DRILL_OVERWRITE must be 0 or 1" no -- \
    env REA_DRILL_OVERWRITE=yes REA_DRILL_BASE="$BASE_DIR" REA_DRILL_EVID="$ROOT/docs/evidence/m08/s18" "$SELF" run casaos
  B=$W/backups
  mk_backup "$B/v1" 1 none
  mk_backup "$B/v2nokey" 2 none
  mk_backup "$B/v2" 2 32
  mk_backup "$B/v2badkey" 2 31
  mk_backup "$B/v2unlisted" 2 32 no
  mk_backup "$B/tampered" 1 none; echo x >> "$B/tampered/gateway.db"
  mkdir -p "$B/nosums"; cp "$B/v1/gateway.db" "$B/nosums/"

  t "restore.sh without arguments: usage" 2 "usage: restore.sh" no -- "$SH/restore.sh"
  t "restore.sh: unknown option refused" 2 "usage" no -- "$SH/restore.sh" "$B/v1" --bogus
  t "restore.sh: folder without SHA256SUMS refused" 1 "has no SHA256SUMS" no -- "$SH/restore.sh" "$B/nosums"
  t "restore.sh: tampered gateway.db refused before any docker call" 1 "checksums do not match" no -- "$SH/restore.sh" "$B/tampered"
  t "restore.sh: schema-2 backup without hub.key refused" 1 "has no hub.key" no -- "$SH/restore.sh" "$B/v2nokey"
  t "restore.sh: hub.key of the wrong size refused" 1 "not a 32-byte key" no -- "$SH/restore.sh" "$B/v2badkey"
  t "restore.sh: hub.key missing from SHA256SUMS refused" 1 "not in SHA256SUMS" no -- "$SH/restore.sh" "$B/v2unlisted"
  t "restore.sh --workspace without workspace.tar.gz refused" 1 "no checksummed workspace.tar.gz" no -- "$SH/restore.sh" "$B/v2" --workspace
  t "restore.sh: another folder's container (CasaOS app, same project name) is not touched" 1 "nothing was changed" no -- "$SH/restore.sh" "$B/v2"
  t "backup.sh: another folder's container is not touched" 1 "nothing was changed" no -- "$SH/backup.sh"
  t "backup.sh: unknown option refused" 2 "usage" no -- "$SH/backup.sh" --bogus
  t "install.sh: another folder's container is not touched (no build, no up)" 1 "nothing was changed" no -- "$SH/install.sh"
  t "install.sh: unknown option refused" 2 "usage: install.sh" no -- "$SH/install.sh" --bogus
  FF="compose exec -T gateway /opt/herdr-rea/herdr-rea-gateway backup" \
    t "backup.sh: this folder's own container passes the guard (next call: exec)" 99 "" yes -- env FAKE_WD="$SH" "$SH/backup.sh"
  FF="compose stop gateway" \
    t "restore.sh: explicit COMPOSE_PROJECT_NAME passes the guard (next call: stop)" 99 "" yes -- env COMPOSE_PROJECT_NAME=herdr-rea "$SH/restore.sh" "$B/v2"

  # install.sh: the version the tag names must be the tree's; an existing tag it did not build
  # (the 0.7.0 rollback image has no version label) is never rebuilt; --no-build only starts.
  tree_version 0.7.0
  t "install.sh: REA_VERSION 0.8.0 on a 0.7.0 tree: nothing is built" 1 "but this tree is version 0.7.0" no -- env FAKE_WD="$SH" "$SH/install.sh"
  t "install.sh: REA_VERSION 0.7.0 on that tree, the unlabelled 0.7.0 rollback image exists: not rebuilt" 1 "it may be your rollback image" no -- \
    env FAKE_WD="$SH" FAKE_TARGET=herdr-rea-gateway:0.7.0-uid10001 FAKE_IMAGE=1 FAKE_LABEL= "$SH/install.sh"
  tree_version 0.8.0
  t "install.sh: REA_VERSION 0.7.0 on a 0.8.0 tree (rollback setting kept in .env): nothing is built" 1 "but this tree is version 0.8.0" no -- \
    env FAKE_WD="$SH" FAKE_TARGET=herdr-rea-gateway:0.7.0-uid10001 FAKE_IMAGE=1 "$SH/install.sh"
  t "install.sh: an existing 0.8.0 tag labelled for another version is not rebuilt" 1 "its version label: 0.8.0-dev" no -- \
    env FAKE_WD="$SH" FAKE_IMAGE=1 FAKE_LABEL=0.8.0-dev "$SH/install.sh"
  FF="compose exec -T gateway /opt/herdr-rea/herdr-rea-gateway backup" \
    t "install.sh: the tree's version passes (next: backup.sh, since 0.7.0 runs)" 99 "backing up first" yes -- env FAKE_WD="$SH" "$SH/install.sh"
  FF="compose up -d --build" \
    t "install.sh: rebuilding its own 0.8.0 tag is allowed (gateway stopped: next call is up --build)" 99 "" yes -- \
    env FAKE_WD="$SH" FAKE_IMAGE=1 FAKE_LABEL=0.8.0 FAKE_RUNNING= "$SH/install.sh"
  t "install.sh --no-build: a missing image is refused" 1 "does not exist" no -- \
    env FAKE_WD="$SH" FAKE_TARGET=herdr-rea-gateway:0.7.0-uid10001 FAKE_IMAGE=0 "$SH/install.sh" --no-build
  FF="compose up -d --no-build" \
    t "install.sh --no-build: starts the existing 0.7.0 image without building (rollback)" 99 "" yes -- \
    env FAKE_WD="$SH" FAKE_TARGET=herdr-rea-gateway:0.7.0-uid10001 FAKE_IMAGE=1 FAKE_RUNNING= "$SH/install.sh" --no-build

  # backup.sh: REA_BACKUP_DIR from the caller's folder; an existing root keeps its mode; a new
  # one is 0700; the empty <UTC time> folder of a failed run is removed.
  mkdir -m 755 "$W/caller/shared"
  FF="compose exec -T gateway /opt/herdr-rea/herdr-rea-gateway backup" \
    t "backup.sh: relative REA_BACKUP_DIR (existing, 0755) from the caller's folder" 99 "" yes -- incaller env FAKE_WD="$SH" REA_BACKUP_DIR=shared "$SH/backup.sh"
  if [[ $(stat -c %a "$W/caller/shared") == 755 && ! -e $SH/shared && -z $(ls -A "$W/caller/shared") ]]; then
    note PASS "backup.sh: the existing backup root keeps mode 0755, nothing created beside the script, no empty <UTC time> folder left"
  else
    note FAIL "backup.sh: backup root mode $(stat -c %a "$W/caller/shared"), beside the script: $([[ -e $SH/shared ]] && echo yes || echo no), left: $(ls -A "$W/caller/shared" | tr '\n' ' ')"
  fi
  FF="compose exec -T gateway /opt/herdr-rea/herdr-rea-gateway backup" \
    t "backup.sh: a new relative REA_BACKUP_DIR" 99 "" yes -- incaller env FAKE_WD="$SH" REA_BACKUP_DIR=new/root "$SH/backup.sh"
  if [[ $(stat -c %a "$W/caller/new/root" 2>/dev/null) == 700 && ! -e $SH/new ]]; then
    note PASS "backup.sh: a missing backup root is created 0700 in the caller's folder"
  else
    note FAIL "backup.sh: new root mode $(stat -c %a "$W/caller/new/root" 2>/dev/null || echo missing), beside the script: $([[ -e $SH/new ]] && echo yes || echo no)"
  fi
  # restore.sh: the folder argument is taken from the caller's folder (it was resolved beside the script).
  cp -r "$B/v2" "$W/caller/relv2"
  FF="compose stop gateway" \
    t "restore.sh: a relative backup folder is taken from the caller's folder" 99 "" yes -- incaller env COMPOSE_PROJECT_NAME=herdr-rea "$SH/restore.sh" relv2

  p=0 f=0; for r in "${results[@]}"; do [[ $r == PASS ]] && p=$((p+1)) || f=$((f+1)); done
  echo "scripts tests: $p PASS, $f FAIL" | tee -a "$W/out.txt"
  mkdir -p "$EVID"
  DRILL_SLICE=$SLICE DRILL_ENV="$(drill_env)" python3 -I -c 'import json,os,sys; print(json.dumps({"slice": os.environ["DRILL_SLICE"], "label": "newly executed", "command": os.environ["DRILL_ENV"] + "scripts/m08-migrate-drill.sh scripts-test", "started": sys.argv[1], "ended": sys.argv[2], "summary": {"pass": int(sys.argv[3]), "fail": int(sys.argv[4])}, "what": "backup.sh/restore.sh/install.sh refusals, the same-project-name guard, install.sh version and rollback-image checks, --no-build, backup root mode and caller-relative paths, and the drill evidence overwrite guard, against a fake docker (no Docker call made)", "lines": sys.argv[5].splitlines()}, indent=1).replace(sys.argv[6], "<repo>").replace(sys.argv[7], "~"))' \
    "$started" "$(date -Is)" "$p" "$f" "$(cat "$W/out.txt")" "$ROOT" "$HOME" > "$EVID/scripts-test.json"
  [[ $f == 0 ]]
)

finish() {
  local rc=$?
  set +e
  trap - EXIT
  local ended; ended=$(date -Is)
  local live_after snap_after
  live_after=$(docker inspect -f '{{.Id}} {{.State.StartedAt}} {{.Image}}' herdr-rea-gateway 2>/dev/null || echo none)
  snap_after=$(core_snap)
  if [[ -n $REC && $rc != 0 ]]; then
    rec "the drill ran to its end" FAIL "stopped early with exit $rc (a command outside the checks failed; see the console output)"
  fi
  if [[ -n $REC ]]; then
    local sb_core sb_info sb_n sa_core sa_info sa_n
    read -r sb_core sb_info sb_n < "$WORK/snap-before"
    read -r sa_core sa_info sa_n <<<"$snap_after"
    rec "the live app and the person's core sockets are unchanged" "$(is test "$live_after" = "$(cat "$WORK/live-before")" -a "$sb_core" != none -a "$sa_core" = "$sb_core")" "container herdr-rea-gateway id/start time/image identical: $([[ $live_after == "$(cat "$WORK/live-before")" ]] && echo yes || echo no); m08-sandbox snapshot of the person's core ($sb_n socket(s) before, $sa_n after; inode, times, mode, runtime and state names) identical: $([[ $sb_core != none && $sa_core == "$sb_core" ]] && echo yes || echo no)"
    rec "desktop config and keyring files (not touched by the drill)" NOTE "~/.config/herdr-rea and keyring file times identical: $([[ $sa_info == "$sb_info" ]] && echo yes || echo "no (the person's own desktop session may write them; the drill only runs containers)")"
  fi
  local out=$EVID/drill-$SHAPE.json
  cp "$REC" "$WORK/records.final.jsonl"
  local cleaned=false
  if [[ ${REA_DRILL_KEEP:-0} != 1 ]]; then
    # The evidence first (the work folder goes with clean).
    DRILL_SLICE=$SLICE DRILL_ENV="$(drill_env)" \
    python3 -I - "$WORK/records.final.jsonl" "$WORK/meta.json" "$out" "$ended" "$rc" "$WORK/checksums.jsonl" "$ROOT" "$HOME" <<'PY'
import json, os, sys
recs = [json.loads(l) for l in open(sys.argv[1]) if l.strip()]
meta = json.load(open(sys.argv[2]))
cks = [json.loads(l) for l in open(sys.argv[6]) if l.strip()] if os.path.exists(sys.argv[6]) else []
def redact(x):
    # Hashes of key files are compared during the drill but not kept (key material, TM-26).
    if isinstance(x, dict):
        return {k: ({**v, "sha256": "not recorded (key file)"} if k.startswith("hub.key") and isinstance(v, dict) and "sha256" in v else redact(v)) for k, v in x.items()}
    if isinstance(x, list):
        return [redact(v) for v in x]
    return x
out = {"label": "newly executed", "slice": os.environ["DRILL_SLICE"],
       "command": os.environ["DRILL_ENV"] + "HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 1800 scripts/m08-migrate-drill.sh run " + meta["shape"],
       **meta, "ended": sys.argv[4], "exit": int(sys.argv[5]),
       "summary": {"pass": sum(r["result"] == "PASS" for r in recs), "fail": sum(r["result"] not in ("PASS", "NOTE") for r in recs),
                   "note": sum(r["result"] == "NOTE" for r in recs), "checks": sum(r["result"] != "NOTE" for r in recs)},
       "db_checksums": cks,
       "steps": redact(recs)}
text = json.dumps(out, indent=1).replace(sys.argv[7], "<repo>").replace(sys.argv[8], "~")
open(sys.argv[3], "w").write(text + "\n")
PY
    cmd_clean && cleaned=true
    python3 -I -c 'import json,sys; d=json.load(open(sys.argv[1])); d["cleanup"]={"project_volumes_networks_folder_removed": sys.argv[2]=="true", "kept_image": sys.argv[3]}; json.dump(d, open(sys.argv[1],"w"), indent=1)' "$out" "$cleaned" "$NEW_IMAGE"
  else
    echo "REA_DRILL_KEEP=1: the drill project and $WORK are kept; run 'clean' later"
  fi
  echo "drill $SHAPE: $PASSES PASS, $FAILS FAIL; evidence ${out#"$ROOT"/}"
  if [[ $rc != 0 || $FAILS != 0 ]]; then exit 1; fi
  exit 0
}

case ${1:-} in
  build) cmd_build ;;
  run) shift; cmd_run "${1:-casaos}" ;;
  clean) cmd_clean ;;
  scripts-test) cmd_scripts_test ;;
  *) sed -n '2,10p' "$SELF" >&2; exit 2 ;;
esac
