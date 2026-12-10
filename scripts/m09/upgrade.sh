#!/usr/bin/env bash
# OpTermix M09 S8: the Linux upgrade harness 0.8.0 -> 0.9.0 (gates 5, 9, 10, 11, 13 desktop part,
# 14), in a throwaway sandbox under .tools/m09/s8. Nothing is installed on this computer and
# nothing needs root.
#
#   scripts/m09/upgrade.sh build    0.9.0 test build: the manifests are bumped to $S8_VERSION
#                                   (default 0.9.0-dev) in the working tree, the connector, Hub
#                                   and desktop are built (release, --locked, -j 2), the deb and
#                                   tar.gz are packaged into .tools/m09/s8/new, and the manifests
#                                   are put back (git checkout of exactly those files)
#   scripts/m09/upgrade.sh run      the upgrade run; PASS/FAIL records into $S8_EVID/upgrade.json
#   scripts/m09/upgrade.sh clean    stop every sandbox process and remove the sandbox folder
#
# Run `build` and `run` through scripts/heavy.sh (one heavy job at a time on this host):
#   HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 5400 scripts/m09/upgrade.sh build
#   HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 2400 scripts/m09/upgrade.sh run
#
# Inputs of `run`: the published v0.8.0 Linux deb and tar.gz in .tools/m09/s8/rel (checked against
# the release's SHA256SUMS.txt), the 0.8.0 Hub program and web app copied out of the image
# herdr-rea-gateway:0.8.0-uid1000 into .tools/m09/s8/hub080 (`docker create` + `docker cp` of a
# container that never starts), and the 0.9.0 build of `build`.
#
# The sandbox (.tools/m09/s8/sb, removed by `clean` and at the end of `run`): per device a
# throwaway HOME, XDG_CONFIG/DATA/STATE/CACHE folders and runtime folder (0700), the core session
# HC_SESSION=rea-m09-s8-<dev>, HISTFILE= exported, no HERDR_APP_HOME (the default home is what
# moves), a stub systemctl that only records its arguments, and one private session bus
# (dbus-run-session with a config whose socket is inside the sandbox) running a throwaway
# gnome-keyring as the Secret Service. Package installs are replayed without root: `dpkg-deb -x`
# into the device's own root folder, and the 0.8.0 file list removed before the new package is
# extracted (what dpkg does for Conflicts/Replaces; the dpkg database side is
# scripts/m09-s4-deb-upgrade.sh). Programs of a device root run in bwrap with that root's /opt
# shown as /opt (refused unless the sandbox marker is there), so units and links name the real
# /opt/herdr-rea and /opt/optermix paths. The Hubs run as plain processes on 127.0.0.1.
#
# Devices: u (0.8.0 deb, paired, autostart, a terminal and a blocked agent; package upgrade under a
# running 0.8.0 daemon, then the connector start the window runs (gate 5); later the Hub upgrade
# and the documented rollback (gate 9)); w (the same, opened with the real 0.9.0 window on a
# private Xvfb); t (the 0.8.0 tar.gz with XDG autostart, systemd hidden; the 0.9.0 tar.gz beside
# it); g (reboot gap, gate 10: every process ended, then the old unit's ExecStart started as the
# user manager would); n (a fresh 0.9.0 connector paired with the 0.8.0 Hub) and e (a fresh 0.8.0
# connector paired with the 0.9.0 Hub) for gate 11; a Chrome tab across the Hub upgrade (gate 14).
# Options: S8_KEEP=1 keeps the sandbox for inspection (then `clean`), S8_PORT (47980-47999),
# S8_DISPLAY (Xvfb number, default 197), S8_EVID, S8_MIN_FREE_MB (default 10240).
#
# Never touched: ~/.bash_history (size and mtime compared), ~/.config/herdr-rea, ~/.config/optermix,
# ~/.ssh, the person's keyring, ~/.local/bin, /run/user/<uid>/herdr-core, /opt/herdr-rea, the live
# container herdr-rea-gateway and its data, the person's systemd user manager.
set -euo pipefail
export HISTFILE=
SELF=$(realpath -e "${BASH_SOURCE[0]}")
ROOT=$(cd "$(dirname "$SELF")/../.." && pwd -P)
BASE=$ROOT/.tools/m09/s8
S8_VERSION=${S8_VERSION:-0.9.0-dev}
LEGACY=herdr-rea            # name-check: keep (0.8.0 package, folder and program names)
LEGACY_CONN=herdr-rea-connector  # name-check: keep (0.8.0 connector program)
CORE_SHA=b8a6ed378e1c8be04452aa23cf12ddec87f1479627d6b4f9ed7ab65abe8f619f
# node by its full path: the sandboxed steps run with PATH=/usr/bin:/bin, and on a GitHub runner node
# lives in the tool cache, not /usr/bin.
NODE=${S8_NODE:-$(command -v node || true)}  # the inner run gets it from the outer one (env -i)

die() { echo "m09-upgrade: $*" >&2; exit 3; }
# 0.10.x too (M10): the rename upgrade is still tested from the published 0.8.0 to this tree.
[[ $S8_VERSION =~ ^0\.(9|[1-9][0-9])\.[0-9]+(-dev)?$ ]] || die "S8_VERSION must be 0.9.x or a later 0.x, or one of them with -dev"

# ---- build ------------------------------------------------------------------------------------------
MANIFESTS=(Cargo.toml Cargo.lock connector/Cargo.toml connector/Cargo.lock gateway/Cargo.toml gateway/Cargo.lock
  protocol/rea-protocol/Cargo.toml crates/optermix-migrate/Cargo.toml)

bump() {  # the version of our own crates, in their manifests and the lock files' entries
  python3 -I - "$ROOT" "$S8_VERSION" "${MANIFESTS[@]}" <<'PY'
import re, sys, pathlib
root, v, *files = sys.argv[1:]
ours = ("herdr-app", "optermix-connector", "optermix-hub", "rea-protocol", "optermix-migrate")
for f in files:
    p = pathlib.Path(root, f); t = p.read_text()
    if f.endswith("Cargo.toml"):
        n = re.sub(r'(?m)^(\[package\][^\[]*?^version = )"0\.8\.0"', lambda m: m.group(1) + f'"{v}"', t, count=1, flags=re.S | re.M)
    else:
        n = t
        for name in ours:
            n = n.replace(f'name = "{name}"\nversion = "0.8.0"', f'name = "{name}"\nversion = "{v}"')
    # The release commit already says the test version: nothing to bump there.
    if n == t and f'version = "{v}"' not in t: raise SystemExit(f"bump: nothing changed in {f}")
    p.write_text(n)
PY
}

cmd_build() {
  cd "$ROOT"
  local dirty; dirty=$(git status --porcelain -- "${MANIFESTS[@]}")
  [[ -z $dirty ]] || die "the manifests have local changes; build refuses to bump and restore them: $dirty"
  local out=$BASE/new log=$BASE/build
  rm -rf "$out"; mkdir -p "$out" "$log"
  export RUSTUP_TOOLCHAIN=1.95.0 CARGO_INCREMENTAL=0 CARGO_BUILD_JOBS=2
  trap 'git -C "$ROOT" checkout -- "${MANIFESTS[@]}"; echo "manifests restored" >&2' EXIT
  bump
  echo "$(date -Is) bumped to $S8_VERSION" | tee "$log/steps.txt"
  cargo build --locked --release -j 2 --manifest-path connector/Cargo.toml > "$log/connector.log" 2>&1
  echo "$(date -Is) connector built" | tee -a "$log/steps.txt"
  cargo build --locked --release -j 2 --manifest-path gateway/Cargo.toml > "$log/hub.log" 2>&1
  echo "$(date -Is) hub built" | tee -a "$log/steps.txt"
  # .tools/env.sh (not committed) puts this checkout's zig and libclang on PATH, as for M06-M09.
  ( [[ -f .tools/env.sh ]] && source .tools/env.sh; source scripts/rea-env.sh; unset HERDR_APP_RELEASE
    cargo build --locked --release -j 2 --target x86_64-unknown-linux-gnu ) > "$log/desktop.log" 2>&1
  echo "$(date -Is) desktop built" | tee -a "$log/steps.txt"
  python3 scripts/package-linux.py --core-dir .tools/vendor-core-linux/0.1.22 --core-sha256 "$CORE_SHA" \
    --connector connector/target/release/optermix-connector --output .tools/m09/s8/new > "$log/package.log" 2>&1
  cp gateway/target/release/optermix-hub "$out/optermix-hub"
  "$out/optermix-hub" --version > "$log/hub-version.txt"
  ( cd "$out" && sha256sum -c SHA256SUMS.txt && sha256sum optermix-hub >> SHA256SUMS-s8.txt )
  python3 -I - "$out" "$S8_VERSION" "$(git rev-parse HEAD)" <<'PY'
import hashlib, json, os, sys
out, v, head = sys.argv[1:]
files = {f: hashlib.sha256(open(os.path.join(out, f), 'rb').read()).hexdigest() for f in sorted(os.listdir(out)) if os.path.isfile(os.path.join(out, f))}
json.dump({"what": "M09 S8 0.9.0 test build", "label": "newly executed", "version": v, "commit": head,
           "note": "manifests bumped to the test version in the working tree for this build only, then restored", "files": files},
          open(os.path.join(out, "s8-build.json"), "w"), indent=1)
PY
  echo "$(date -Is) packaged" | tee -a "$log/steps.txt"
}


# ---- the sandbox ------------------------------------------------------------------------------------
SB=$BASE/sb
PORT=${S8_PORT:-47981}
[[ $PORT =~ ^479[89][0-9]$ ]] || die "S8_PORT must be 47980-47999"
REL=$BASE/rel
OLD_DEB=$REL/HerdrREA-0.8.0-linux-x86_64.deb    # name-check: keep (the published 0.8.0 deb)
OLD_TGZ=$REL/HerdrREA-0.8.0-linux-x86_64.tar.gz # name-check: keep (the published 0.8.0 tar.gz)
NEW=$BASE/new
HUB080=$BASE/hub080/$LEGACY
VCORE=$ROOT/.tools/vendor-core-linux/0.1.22/herdr-core
NEUTRAL_SHELL=$ROOT/scripts/m08/neutral-shell.sh
EVID=${S8_EVID:-$ROOT/docs/evidence/m09/s8}
MARK=rea-m09-s8
BUS_FILE=$SB/kr/bus

guard_sb() {  # every sandbox path is inside .tools/m09/s8/sb and no part of it is a link
  local real; real=$(realpath -m "$1")
  [[ $real == "$SB" || $real == "$SB"/* ]] || die "refusing a path outside the sandbox: $1"
  [[ ! -L $SB ]] || die "the sandbox folder is a link"
}
session_of() { local s="$MARK-$1"; [[ $s =~ ^rea-m09-s8-[a-z0-9]{1,4}$ ]] || die "bad session $s"; printf '%s' "$s"; }

dev_dir() { printf '%s/%s' "$SB" "$1"; }
dev_init() {  # dev_init <dev>: throwaway HOME, XDG folders, runtime folder (the device folder), stub systemctl
  local D; D=$(dev_dir "$1"); guard_sb "$D"
  mkdir -p "$D"/home/.config "$D"/data "$D"/state "$D"/cache "$D"/stub
  chmod 700 "$D"
  printf '#!/bin/sh\n# m09 S8 stub: records the call, never reaches a systemd manager\nprintf "%%s\\n" "$*" >> %q/systemctl.calls\nexit 0\n' "$D" > "$D/stub/systemctl"
  chmod 755 "$D/stub/systemctl"
  # The socket budget of herdr-core (runtime folder + /herdr-core/ + session + 24 <= 107).
  local s; s=$(session_of "$1")
  (( ${#D} + 12 + ${#s} + 24 <= 107 )) || die "socket path too long for $D"
}
# The environment of a device: never the person's HOME, bus, keyring, runtime folder or core.
dev_env() {
  local dev=$1 D; D=$(dev_dir "$dev")
  printf '%s\0' PATH="$D/stub:/usr/local/bin:/usr/bin:/bin" HOME="$D/home" XDG_CONFIG_HOME="$D/home/.config" \
    XDG_DATA_HOME="$D/data" XDG_STATE_HOME="$D/state" XDG_CACHE_HOME="$D/cache" XDG_RUNTIME_DIR="$D" \
    HC_SESSION="$(session_of "$dev")" HISTFILE= SHELL="$NEUTRAL_SHELL" LANG=C.UTF-8 TERM=xterm-256color \
    DBUS_SESSION_BUS_ADDRESS="$(cat "$BUS_FILE")" S8_SANDBOX="$SB" USER="${USER:-s8}"
}
on() {  # on <dev> <cmd...>: a plain process of the device
  local dev=$1; shift; local -a e; mapfile -d '' e < <(dev_env "$dev")
  env -i "${e[@]}" "$@"
}
inroot() {  # inroot <dev> <cmd...>: the device's package root shown as /opt (bwrap), marker checked
  local dev=$1 D; shift; D=$(dev_dir "$dev"); local -a e; mapfile -d '' e < <(dev_env "$dev")
  [[ -e $D/root/opt/.$MARK-root ]] || die "no package root for $dev"
  env -i "${e[@]}" bwrap --dev-bind / / --bind "$D/root/opt" /opt -- /bin/sh -c 'test -e /opt/.rea-m09-s8-root || exit 97; exec "$@"' sh "$@"
}
hcd() { on "$1" "$VCORE" "${@:2}"; }  # the device's core through the vendored 0.1.22 client
hub() { S8_HUB="http://127.0.0.1:$PORT" S8_OWNER="$SB/owner.json" "$NODE" "$ROOT/scripts/m09/s8-hub.mjs" "$@"; }
jq_() { python3 -I -c 'import json,sys
v=json.loads(sys.stdin.read().strip().splitlines()[-1] or "null")
for k in sys.argv[1].split("."):
    if k == "": continue
    v = v[int(k)] if isinstance(v, list) else (v or {}).get(k)
print("" if v is None else (json.dumps(v) if isinstance(v,(dict,list,bool)) else v))' "$1"; }

# ---- records ----------------------------------------------------------------------------------------
REC=$SB/records.jsonl
rec() {  # rec <gate> <check> <0|1 or true|false> <detail>
  local ok=$3; [[ $ok == 0 || $ok == true ]] && ok=true || ok=false
  python3 -I -c 'import json,sys; print(json.dumps({"gate": sys.argv[1], "check": sys.argv[2], "result": "PASS" if sys.argv[3]=="true" else "FAIL", "detail": sys.argv[4][:600]}))' \
    "$1" "$2" "$ok" "$4" >> "$REC"
  printf '%s  [%s] %s\n' "$([[ $ok == true ]] && echo PASS || echo FAIL)" "$1" "$2" >&2
}
is() { "$@" >/dev/null 2>&1 && echo 0 || echo 1; }
note() { printf '%s %s\n' "$(date +%T)" "$*" >&2; }

# ---- packages (replayed without root) -----------------------------------------------------------------
pkg_files() { dpkg-deb --fsys-tarfile "$1" | tar -t | sed 's#^\./#/#' | grep -v '/$' || true; }
pkg_install() {  # pkg_install <dev> <deb>: dpkg-deb -x into the device root
  local D; D=$(dev_dir "$1"); mkdir -p "$D/root/opt"; touch "$D/root/opt/.$MARK-root"
  dpkg-deb -x "$2" "$D/root"
}
pkg_remove() {  # pkg_remove <dev> <deb>: the package's files and links go, then its emptied folders
  local D f; D=$(dev_dir "$1")
  while IFS= read -r f; do [[ -n $f ]] && rm -f "$D/root$f"; done < <(pkg_files "$2")
  find "$D/root/opt" "$D/root/usr" -depth -type d -empty ! -path "$D/root/opt" -delete 2>/dev/null || true
}
pkg_upgrade() {  # apt install ./optermix_<v>.deb over the 0.8.0 package: dpkg removes the conflicting package, then unpacks
  pkg_remove "$1" "$OLD_DEB"; pkg_install "$1" "$NEW_DEB"
}

# ---- fixtures and snapshots -----------------------------------------------------------------------------
fixtures() {  # the person's 0.8.0 files: settings, keys, a layout, a mod, the lost-programs record
  local H; H=$(dev_dir "$1")/home/.config/$LEGACY
  mkdir -p "$H/layouts" "$H/mods/s8-note" "$H/data"
  printf '{\n  "theme": "graphite",\n  "font_size": 15,\n  "sound": "mods/s8-note/ding.wav",\n  "s8_marker": "%s"\n}\n' "$1" > "$H/settings.json"
  printf '[\n  {"key": "ctrl-shift-s", "command": "s8.note"}\n]\n' > "$H/keys.json"
  printf '{"name":"S8 layout","panes":[{"split":"h","size":0.5}],"s8":"%s"}\n' "$1" > "$H/layouts/s8.json"
  printf 'export default function main(herdr) { /* m09 s8 fixture mod */ }\n' > "$H/mods/s8-note/main.js"
  head -c 2048 /dev/urandom > "$H/mods/s8-note/ding.wav"
  printf '{"v":1,"programs":[{"terminal":"t9","argv":["sleep","1"],"cwd":"/tmp"}]}\n' > "$H/data/rea-programs.json"
}
USER_FILES="settings.json keys.json layouts/s8.json mods/s8-note/main.js mods/s8-note/ding.wav data/rea-programs.json connector/device.json connector/policy.json"
files_sum() {  # files_sum <home>: sha256 of the person's files (the gate 5 list)
  local f; for f in $USER_FILES; do [[ -f $1/$f ]] && printf '%s %s\n' "$(sha256sum < "$1/$f" | cut -c1-64)" "$f" || printf 'missing %s\n' "$f"; done
}
secrets() {  # secrets <out.json>: every Secret Service item of the connector (attributes, label, times; secret only as an equality hash kept in the sandbox)
  # secret-tool prints the attributes on stderr and the rest on stdout: unbuffered, in one stream.
  on kr stdbuf -o0 -e0 secret-tool search --all --unlock application "$LEGACY_CONN" 2>&1 | python3 -I -c '
import hashlib, json, sys
items, cur = [], None
for line in sys.stdin.buffer.read().decode("utf-8", "surrogateescape").splitlines():
    if line.startswith("["):
        cur = {"path": line.strip("[]"), "attrs": {}}; items.append(cur); continue
    if cur is None or " = " not in line: continue
    k, v = line.split(" = ", 1)
    if k == "secret": cur["secret_sha"] = hashlib.sha256(v.encode("utf-8", "surrogateescape")).hexdigest()
    elif k.startswith("attribute."): cur["attrs"][k[10:]] = v
    else: cur[k] = v
items.sort(key=lambda i: (i["attrs"].get("hub_id",""), i["attrs"].get("home_tag",""), i["attrs"].get("slot","")))
json.dump(items, open(sys.argv[1], "w"), indent=1)
print(len(items))' "$1"
}
secrets_view() {  # secrets_view <json> <home_tag>: that home's items without the secret hash (for the evidence)
  python3 -I -c 'import json,sys; print(json.dumps([{"attrs": i["attrs"], "label": i.get("label"), "created": i.get("created"), "modified": i.get("modified")} for i in json.load(open(sys.argv[1])) if i["attrs"].get("home_tag")==sys.argv[2]]))' "$1" "$2"
}
secrets_same() {  # secrets_same <before> <after> <home_tag>: same items, attributes, labels, times and secrets
  python3 -I -c 'import json,sys
f=lambda p:[i for i in json.load(open(p)) if i["attrs"].get("home_tag")==sys.argv[3]]
a,b=f(sys.argv[1]),f(sys.argv[2]); strip=lambda l:[{k:v for k,v in i.items() if k!="path"} for i in l]
sys.exit(0 if a and strip(a)==strip(b) else 1)' "$1" "$2" "$3"
}
path_tag() { printf '%s' "$(realpath -e "$1")" | sha256sum | cut -c1-16; }
status_of() { "$@" --json status 2>/dev/null | tail -n1; }
wait_state() {  # wait_state <secs> <want> <status cmd...>
  local secs=$1 want=$2 st=; shift 2
  for _ in $(seq $((secs * 4))); do st=$("$@" --json status 2>/dev/null | tail -n1 | jq_ state); [[ $st == "$want" ]] && break; sleep 0.25; done
  printf '%s' "$st"
}
procs() {  # every process of the sandbox (its environment names it), but not this script and its ancestors
  local mine=" $$ $BASHPID " p q
  p=$$; while [[ $p =~ ^[0-9]+$ ]] && (( p > 1 )); do mine+="$p "; p=$(awk '/^PPid:/{print $2}' /proc/$p/status 2>/dev/null || echo 0); done
  for q in $(env -i PATH=/usr/bin:/bin grep -lzxF "S8_SANDBOX=$SB" /proc/[0-9]*/environ 2>/dev/null | cut -d/ -f3); do
    [[ $mine == *" $q "* ]] && continue
    [[ -r /proc/$q/cmdline ]] && echo "$q"
  done; true
}
dev_procs() {  # dev_procs <dev>: processes whose runtime folder is the device's
  env -i PATH=/usr/bin:/bin grep -lzxF "XDG_RUNTIME_DIR=$(dev_dir "$1")" /proc/[0-9]*/environ 2>/dev/null | cut -d/ -f3 | while read -r q; do [[ $q != "$$" && $q != "$BASHPID" ]] && echo "$q"; done; true
}
exe_of() { readlink "/proc/$1/exe" 2>/dev/null || true; }
kill_pids() { local p; (( $# )) || return 0; kill -TERM "$@" 2>/dev/null || true; for _ in $(seq 30); do local alive=0; for p in "$@"; do kill -0 "$p" 2>/dev/null && alive=1; done; (( alive )) || return 0; sleep 0.1; done; kill -KILL "$@" 2>/dev/null || true; }


# ---- the Hubs ---------------------------------------------------------------------------------------------
HUB_D=$SB/hub
hub_start() {  # hub_start <080|090>: on the same data folder and core session each time
  local which=$1 bin hc web
  case $which in
    080) bin=$HUB080/$LEGACY-gateway; hc=$HUB080/core/hc; web=$HUB080/web ;;  # name-check: keep (0.8.0 Hub program)
    090) bin=$NEW/optermix-hub; hc=$VCORE; web=$ROOT/web/dist/web/browser ;;
  esac
  mkdir -p "$HUB_D/data" "$HUB_D/ws" "$HUB_D/home"; chmod 700 "$HUB_D" "$HUB_D/data"
  local -a e; mapfile -d '' e < <(dev_env hub)
  env -i "${e[@]}" REA_GW_BIND="127.0.0.1:$PORT" REA_GW_DATA="$HUB_D/data" REA_GW_HC="$hc" REA_GW_CORE_SESSION="$(session_of hub)" \
    REA_GW_ROOTS="$HUB_D/ws" REA_GW_COOKIE_SECURE=0 REA_GW_WEB="$web" REA_HUB_CONNECTORS=1 REA_HUB_NAME="S8 Hub" REA_GW_LOG=info \
    setsid "$bin" >> "$HUB_D/hub-$which.log" 2>&1 < /dev/null &
  echo $! > "$HUB_D/pid"
  for _ in $(seq 100); do curl -fsS "http://127.0.0.1:$PORT/api/v1/health" >/dev/null 2>&1 && return 0; sleep 0.1; done
  die "the $which Hub did not answer /api/v1/health"
}
hub_stop() { local p; p=$(cat "$HUB_D/pid" 2>/dev/null || true); [[ -n $p ]] && kill_pids "$p"; rm -f "$HUB_D/pid"; }

# ---- one device's 0.8.0 setup, and the M08 e2e subset (pairing, sync, attach, Needs You) ------------------
# conn_<dev>: the connector command of that device (an array name), set by the scenario.
pair_dev() {  # pair_dev <gate> <dev> <name> <conn...>: window, the connector's pair, approval, online, review
  local gate=$1 dev=$2 name=$3; shift 3
  local code req out dj
  code=$(hub window | jq_ code)
  out=$("$@" --json pair --hub "http://127.0.0.1:$PORT" --code "$code" --name "$name" --allow-insecure-loopback 2>&1 | tail -n1)
  req=$(jq_ request_id <<<"$out")
  local ap; ap=$(hub approve "$req")
  eval "DEV_ID_$dev=\$(jq_ device_id <<<\"\$ap\"); MACH_$dev=\$(jq_ machine_id <<<\"\$ap\")"
  local did="DEV_ID_$dev" mid="MACH_$dev"
  local st; st=$(wait_state 30 online "$@")
  rec "$gate" "$dev: pairs ($(jq_ key_store <<<"$(status_of "$@")") key store), approved, online" "$(is test "$st" = online -a -n "${!did}")" "pair: $(head -c 200 <<<"$out"); approve: $ap; state: $st"
  local rv; rv=$(hub review "${!mid}")
  rec "$gate" "$dev: the owner's review accepts the machine" "$(is test "$(jq_ ok <<<"$rv")" = true)" "$rv"
}
term_start() {  # term_start <dev> <name> <cmd...>: a kept terminal in the device core, prints its address
  local dev=$1 name=$2; shift 2
  hcd "$dev" run --bg --keep --json --name "$name" --cwd "$(dev_dir "$dev")/home" -- "$@" | tail -n1
}
term_facts() { hcd "$1" get --json "$2" 2>/dev/null | tail -n1; }
core_id() { hcd "$1" server status --json 2>/dev/null | tail -n1 | python3 -I -c 'import json,sys; v=json.loads(sys.stdin.read()); print((v.get("core") or {}).get("id") or v.get("core_id") or v.get("id") or "")'; }
subset() {  # subset <gate> <dev> <label>: sync, attach and Needs You through the Hub for the device's marker terminal and agent
  local gate=$1 dev=$2 label=$3 mid="MACH_$2" addr core facts terms att inbox
  addr=$(cat "$(dev_dir "$dev")/mark.addr"); core=$(core_id "$dev"); facts=$(term_facts "$dev" "$addr")
  terms=""; for _ in $(seq 40); do terms=$(hub terminals "${!mid}"); grep -q "\"$core/$addr\"" <<<"$terms" && break; sleep 0.25; done
  rec "$gate" "$label: sync lists the device's marker terminal (machine $dev, its core)" "$(is grep -q "\"$core/$addr\"" <<<"$terms")" "$(head -c 300 <<<"$terms")"
  att=$(hub attach "$core" "$addr" 'S8MARK-[0-9]+')
  rec "$gate" "$label: terminal attach (rea-terminal.v2 observe) shows live output, pid and created_ms as the core's" \
    "$(is python3 -I -c 'import json,sys; a,f=json.loads(sys.argv[1]),json.loads(sys.argv[2]); assert a["ok"] and a["pid"]==f.get("pid") and a["matches"]>=2' "$att" "$facts")" "attach $att; core $facts"
  local aaddr; aaddr=$(cat "$(dev_dir "$dev")/agent.addr")
  inbox=""; for _ in $(seq 40); do inbox=$(hub inbox); grep -q "\"$core/$aaddr\"" <<<"$inbox" && break; sleep 0.25; done
  rec "$gate" "$label: Needs You lists the blocked agent (kind permission)" \
    "$(is python3 -I -c 'import json,sys; i=[x for x in json.loads(sys.argv[1]) if x.get("ref")==sys.argv[2]]; assert i and i[0].get("kind")=="permission"' "$inbox" "$core/$aaddr")" "$(head -c 300 <<<"$inbox")"
}
work_start() {  # the marker loop and a blocked fake agent in the device core
  local dev=$1 D; D=$(dev_dir "$dev")
  term_start "$dev" s8mark sh -c 'i=0; while :; do i=$((i+1)); echo S8MARK-$i; sleep 0.5; done' | jq_ address > "$D/mark.addr"
  term_start "$dev" s8agent "$NODE" "$ROOT/scripts/m08/fake-agent.mjs" --app rea-fake-agent --steps "working,sleep:300,blocked:permission,sleep:3600000" | jq_ address > "$D/agent.addr"
  term_facts "$dev" "$(cat "$D/mark.addr")" > "$D/mark.before.json"
}


# ---- the run ------------------------------------------------------------------------------------------------
host_snapshot() { bash "$ROOT/scripts/m08-sandbox.sh" snapshot; }
cmd_run() {
  cd "$ROOT"
  local min=${S8_MIN_FREE_MB:-10240}  # 10 GB on the homelab host (shared with production); a CI runner sets less
  [[ $min =~ ^[0-9]+$ ]] || die "S8_MIN_FREE_MB must be a number"
  (( $(df -Pm / | awk 'NR==2{print $4}') >= min )) || die "less than $min MB free on /: stopping"
  [[ ! -e $SB ]] || die "$SB exists: run 'scripts/m09/upgrade.sh clean' first"
  ( cd "$REL" && sha256sum -c --ignore-missing SHA256SUMS.txt >/dev/null ) || die "the 0.8.0 release files do not match SHA256SUMS.txt"
  [[ -x $HUB080/$LEGACY-gateway && -d $HUB080/web ]] || die "no 0.8.0 Hub in $HUB080: docker create + docker cp of /opt/$LEGACY from herdr-rea-gateway:0.8.0-uid1000 first"  # name-check: keep (0.8.0 image)
  NEW_DEB=$(ls "$NEW"/optermix_0.*_amd64.deb 2>/dev/null | head -1); [[ -f $NEW_DEB ]] || die "no 0.9.0 deb in $NEW: run build"
  [[ -x $NEW/optermix-hub && -f $ROOT/web/dist/web/browser/index.html ]] || die "no 0.9.0 Hub build or web build"
  for c in bwrap dbus-run-session gnome-keyring-daemon secret-tool node curl; do command -v $c >/dev/null || die "$c is required"; done
  [[ -n $NODE && -x $NODE ]] || die "node is required (full path)"
  mkdir -p "$SB" "$EVID"; chmod 700 "$SB"
  host_snapshot > "$SB/host-before.json"
  date -Is > "$SB/started"
  mkdir -p "$SB/kr/data/keyrings" "$SB/kr/home"; chmod 700 "$SB/kr"
  cat > "$SB/kr/dbus.conf" <<CONF
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN" "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <!-- OpTermix M09 S8: a private session bus inside the sandbox; no service activation. -->
  <type>session</type>
  <keep_umask/>
  <listen>unix:dir=$SB/kr</listen>
  <auth>EXTERNAL</auth>
  <policy context="default"><allow send_destination="*" eavesdrop="true"/><allow eavesdrop="true"/><allow own="*"/></policy>
</busconfig>
CONF
  local rc=0
  env -i PATH=/usr/bin:/bin HOME="$SB/kr/home" XDG_RUNTIME_DIR="$SB/kr" XDG_DATA_HOME="$SB/kr/data" HISTFILE= S8_SANDBOX="$SB" \
    S8_VERSION="$S8_VERSION" S8_PORT="$PORT" S8_EVID="$EVID" NEW_DEB="$NEW_DEB" S8_NODE="$NODE" LANG=C.UTF-8 USER="${USER:-s8}" \
    dbus-run-session --config-file="$SB/kr/dbus.conf" -- bash "$SELF" __inner || rc=$?
  cmd_clean_procs
  host_snapshot > "$SB/host-after.json"
  finish "$rc"
}

keyring_start() {
  printf '%s' "$DBUS_SESSION_BUS_ADDRESS" > "$BUS_FILE"
  [[ $DBUS_SESSION_BUS_ADDRESS == *"path=$SB/kr/"* ]] || die "not on the sandbox bus ($DBUS_SESSION_BUS_ADDRESS)"
  printf '%s' rea-m09-s8-keyring | gnome-keyring-daemon --foreground --unlock --components=secrets > "$SB/kr/keyring.env" 2> "$SB/kr/keyring.log" &
  echo $! > "$SB/kr/pid"
  for _ in $(seq 100); do
    dbus-send --session --print-reply --dest=org.freedesktop.DBus /org/freedesktop/DBus org.freedesktop.DBus.NameHasOwner string:org.freedesktop.secrets 2>/dev/null | grep -q 'boolean true' && return 0
    sleep 0.05
  done
  die "the sandbox gnome-keyring did not take org.freedesktop.secrets"
}

declare -a C_U C_G C_E C_N C_W C_T
cmd_inner() {
  set +e -uo pipefail
  : > "$REC"
  trap 'note "inner ends"; cmd_clean_procs' EXIT
  keyring_start
  rec setup "a private session bus and a throwaway gnome-keyring inside the sandbox" 0 "bus socket in <sb>/kr; keyring files in <sb>/kr/data/keyrings; person keyring untouched (host snapshot)"
  rec setup "0.8.0 release files match the release SHA256SUMS.txt" 0 "$(cd "$REL" && sha256sum -c --ignore-missing SHA256SUMS.txt 2>&1 | tr '\n' ' ')"

  # 1. The 0.8.0 Hub, its owner, and a browser tab signed in to it (gate 14).
  hub_start 080
  local setup; setup=$(hub setup "$HUB_D/data/setup-token")
  HUB_BEFORE=$(hub hub)
  rec 13 "0.8.0 Hub (program from the 0.8.0 image) up: owner, step-up, desktop connections on" "$(is test "$(jq_ ok <<<"$setup")" = true -a "$(jq_ version <<<"$HUB_BEFORE")" = 0.8.0)" "$setup"
  browser_start

  # 2. Device u: the 0.8.0 deb, paired with the Secret Service store, autostart on, a terminal and an agent.
  dev_init u; pkg_install u "$OLD_DEB"; C_U=(inroot u /opt/$LEGACY/$LEGACY_CONN)
  local v; v=$("${C_U[@]}" --json version | tail -n1)
  rec 5 "u: 0.8.0 deb unpacked; its connector answers 0.8.0" "$(is test "$(jq_ connector_version <<<"$v")" = 0.8.0)" "$v"
  inroot u /opt/$LEGACY/core/hc server start --json > /dev/null 2>&1
  fixtures u
  pair_dev 5 u "S8 desk u" "${C_U[@]}"
  local ae; ae=$("${C_U[@]}" --json autostart enable | tail -n1)
  rec 5 "u: 0.8.0 autostart on (systemd user unit in the sandbox's config folder)" "$(is test -f "$SB/u/home/.config/systemd/user/$LEGACY_CONN.service" -a -L "$SB/u/home/.config/systemd/user/default.target.wants/$LEGACY_CONN.service")" "$ae"
  work_start u
  subset 11 u "0.8.0 connector, 0.8.0 Hub (baseline)"

  # 3. Device g (gate 10): the same 0.8.0 setup, without work.
  dev_init g; pkg_install g "$OLD_DEB"; C_G=(inroot g /opt/$LEGACY/$LEGACY_CONN)
  inroot g /opt/$LEGACY/core/hc server start --json > /dev/null 2>&1
  fixtures g
  pair_dev 10 g "S8 desk g" "${C_G[@]}"
  "${C_G[@]}" --json autostart enable > /dev/null

  # 3b. Device w (gate 5, window leg): the same 0.8.0 setup with a terminal.
  dev_init w; pkg_install w "$OLD_DEB"; C_W=(inroot w /opt/$LEGACY/$LEGACY_CONN)
  inroot w /opt/$LEGACY/core/hc server start --json > /dev/null 2>&1
  fixtures w
  pair_dev 5 w "S8 desk w" "${C_W[@]}"
  "${C_W[@]}" --json autostart enable > /dev/null
  term_start w s8mark sh -c 'i=0; while :; do i=$((i+1)); echo S8MARK-$i; sleep 0.5; done' | jq_ address > "$SB/w/mark.addr"
  term_facts w "$(cat "$SB/w/mark.addr")" > "$SB/w/mark.before.json"

  # 3c. Device t (gate 5, tar.gz leg): the 0.8.0 tar.gz with XDG autostart (no systemd seen).
  setup_tgz_t

  # 4. Device n (gate 11): a fresh 0.9.0 tar.gz connector pairs with the 0.8.0 Hub.
  dev_init n; mkdir -p "$SB/n/app"; tar -xzf "$NEW_TGZ" -C "$SB/n/app" --strip-components=1
  C_N=(on n "$SB/n/app/optermix-connector")
  hcd n server start --json > /dev/null 2>&1
  pair_dev 11 n "S8 desk n" "${C_N[@]}"
  work_start n
  subset 11 n "0.9.0 connector (fresh), 0.8.0 Hub"

  scenario_upgrade_u    # gate 5
  scenario_window_w     # gate 5, the window
  scenario_tgz_t        # gate 5, the tar.gz and XDG autostart
  scenario_reboot_gap_g # gate 10
  scenario_hub_upgrade  # gate 13 (desktop part), 14
  # 7. Device e (gate 11): a fresh 0.8.0 tar.gz connector pairs with the 0.9.0 Hub.
  dev_init e; mkdir -p "$SB/e/app"; tar -xzf "$OLD_TGZ" -C "$SB/e/app" --strip-components=1
  C_E=(on e "$SB/e/app/$LEGACY_CONN")
  hcd e server start --json > /dev/null 2>&1
  pair_dev 11 e "S8 desk e" "${C_E[@]}"
  work_start e
  subset 11 e "0.8.0 connector (fresh), 0.9.0 Hub"
  scenario_rollback_u   # gate 9
  teardown
}


# ---- gate 5: the deb upgrade over a paired, running 0.8.0 install; then the app is opened ----------------------
scenario_upgrade_u() {
  local D=$SB/u H=$SB/u/home/.config L N
  L=$H/$LEGACY; N=$H/optermix
  local tag_old; tag_old=$(path_tag "$L")
  files_sum "$L" > "$D/files.before"; secrets "$D/secrets.before.json" > /dev/null
  local st_before dev_before devs_before old_pid
  st_before=$(status_of "${C_U[@]}"); dev_before=$(cat "$L/connector/device.json")
  devs_before=$(hub devices)
  old_pid=$(head -c 20 "$L/connector/connector.lock" 2>/dev/null | tr -dc 0-9); [[ -n $old_pid ]] || old_pid=$(for q in $(dev_procs u); do [[ $(exe_of "$q") == */$LEGACY_CONN* ]] && echo "$q"; done | head -1)
  local n_before; n_before=$(secrets_view "$D/secrets.before.json" "$tag_old" | python3 -I -c 'import json,sys; print(len(json.load(sys.stdin)))')
  rec 5 "u before: 0.8.0 daemon online, $n_before Secret Service item(s) of application=$LEGACY_CONN under the 0.8.0 path tag" \
    "$(is test "$(jq_ state <<<"$st_before")" = online -a "${n_before:-0}" -ge 1)" "tag $tag_old; items $(secrets_view "$D/secrets.before.json" "$tag_old")"

  # The package upgrade, with the 0.8.0 daemon and core still running (apt install ./optermix_<v>.deb).
  pkg_upgrade u
  local left; left=$(cd "$D/root/opt/$LEGACY" && find . -mindepth 1 | LC_ALL=C sort | tr '\n' ' ')
  rec 5 "u: package replay: /opt/$LEGACY holds only the compat links, /opt/optermix the new programs" \
    "$(is test "$left" = "./core ./core/hc ./core/herdr-core ./$LEGACY ./$LEGACY_CONN " -a -x "$D/root/opt/optermix/optermix-connector")" "$left"
  local nv; nv=$(inroot u /opt/optermix/optermix-connector --json version | tail -n1)
  rec 5 "u: the new connector reports $S8_VERSION" "$(is test "$(jq_ connector_version <<<"$nv")" = "$S8_VERSION")" "$nv"
  rec 5 "u: the 0.8.0 daemon keeps running across the package upgrade (old program, old folder)" "$(is kill -0 "$old_pid")" "pid $old_pid exe $(exe_of "$old_pid" | sed "s#$SB#<sb>#")"

  # The person opens OpTermix: the window runs `optermix-connector ensure-running` (src/rea.rs
  # start_connector; the window's own migrate is the same crate, tested in S2). Its first start moves the folder.
  local t0 er; t0=$(date +%s%3N)
  er=$(inroot u /opt/optermix/optermix-connector --json ensure-running 2>"$D/ensure.stderr" | tail -n1)
  C_U=(inroot u /opt/optermix/optermix-connector)
  local st; st=$(wait_state 30 online "${C_U[@]}")
  local ms=$(( $(date +%s%3N) - t0 ))
  rec 5 "u: first 0.9.0 start: the 0.8.0 daemon was stopped through its inbox and is gone" "$(is test ! -e "/proc/$old_pid")" "ensure-running: $er"
  rec 5 "u: ~/.config/optermix exists, ~/.config/$LEGACY is gone" "$(is test -d "$N" -a ! -e "$L")" "$(ls -a "$H" | tr '\n' ' ')"
  local mf; mf=$(cat "$N/migrated-from.json" 2>/dev/null || true)
  rec 5 "u: migrated-from.json written (rename, pinned tag = the 0.8.0 path tag, version $S8_VERSION)" \
    "$(is python3 -I -c 'import json,sys; m=json.loads(sys.argv[1]); assert m["method"]=="rename" and m["pinned_home_tag"]==sys.argv[2] and m["version"]==sys.argv[3] and m["by"]=="optermix-connector"' "$mf" "$tag_old" "$S8_VERSION")" \
    "$(sed "s#$SB#<sb>#g" <<<"$mf")"
  rec 5 "u: connector/home_tag.pinned holds the 0.8.0 tag" "$(is test "$(tr -d '\n' < "$N/connector/home_tag.pinned")" = "$tag_old")" "$(cat "$N/connector/home_tag.pinned" 2>/dev/null)"
  files_sum "$N" > "$D/files.after"
  rec 5 "u: settings.json, keys.json, layout, mod files, rea-programs.json, device.json, policy.json byte-identical" "$(is diff "$D/files.before" "$D/files.after")" "$(diff "$D/files.before" "$D/files.after" | head -c 300; wc -l < "$D/files.after") files"
  local dev_after; dev_after=$(cat "$N/connector/device.json")
  rec 5 "u: device.json: same device_id and hub_id" "$(is python3 -I -c 'import json,sys; a,b=json.loads(sys.argv[1]),json.loads(sys.argv[2]); assert a["device_id"]==b["device_id"] and a["hub_id"]==b["hub_id"]' "$dev_before" "$dev_after")" \
    "$(python3 -I -c 'import json,sys; b=json.loads(sys.argv[1]); print(b["device_id"], b["hub_id"])' "$dev_after")"
  secrets "$D/secrets.after.json" > /dev/null
  rec 5 "u: Secret Service items unchanged (same attributes incl. application=$LEGACY_CONN, count, label, created and modified time, same secret)" \
    "$(is secrets_same "$D/secrets.before.json" "$D/secrets.after.json" "$tag_old")" "after: $(secrets_view "$D/secrets.after.json" "$tag_old")"
  local wc; wc=$(hub wait-conn "$MACH_u" "$S8_VERSION" 30000)
  rec 5 "u: the 0.9.0 connector authenticates to the Hub as the same device (Hub sync status: machine u online through the connector, connector $S8_VERSION; local status online, same machine and version)" \
    "$(is test "$(jq_ ok <<<"$wc")" = true -a "$st" = online -a "$(jq_ machine_id <<<"$(status_of "${C_U[@]}")")" = "$MACH_u" -a "$(status_of "${C_U[@]}" | jq_ connector_version)" = "$S8_VERSION")" \
    "hub: $wc; local: state $st after ${ms} ms, connector $(status_of "${C_U[@]}" | jq_ connector_version)"
  local lg; lg=$(grep -E 'daemon .* started|session ended: Shutdown|daemon stopped' "$N/connector/connector.log" | tail -n 4 | cut -d' ' -f2- | tr '\n' ';')
  rec 5 "u: connector.log: the 0.8.0 daemon ended on the inbox stop, then the $S8_VERSION daemon started" \
    "$(is grep -q "Shutdown(\"stop\");daemon stopped;daemon $S8_VERSION started" <<<"${lg//info /}")" "$lg"
  local devs_after; devs_after=$(hub devices)
  rec 5 "u: the Hub's device list is unchanged (same ids, names, key fingerprints; no new pairing)" \
    "$(is python3 -I -c 'import json,sys
f=lambda s: sorted((d["device_id"], d.get("name"), d.get("pubkey_fpr")) for d in json.loads(s))
assert f(sys.argv[1]) == f(sys.argv[2])' "$devs_before" "$devs_after")" "$(python3 -I -c 'import json,sys; print([(d["device_id"], d.get("online")) for d in json.loads(sys.argv[1])])' "$devs_after")"
  local u=$H/systemd/user
  local unit; unit=$(cat "$u/optermix-connector.service" 2>/dev/null || true)
  rec 5 "u: autostart rewritten: optermix-connector.service (+ default.target.wants link) with the same session and the new folder; the 0.8.0 unit and link are gone" \
    "$(is test -n "$unit" -a -L "$u/default.target.wants/optermix-connector.service" -a ! -e "$u/$LEGACY_CONN.service" -a ! -L "$u/default.target.wants/$LEGACY_CONN.service" \
      -a "$(grep -c -F "ExecStart=\"/opt/optermix/optermix-connector\" run --home \"$N\" --session \"$(session_of u)\"" <<<"$unit")" = 1)" \
    "$(grep -E '^(ExecStart|Description)=' <<<"$unit" | sed "s#$SB#<sb>#g" | tr '\n' ' ') systemctl: $(tr '\n' ';' < "$D/systemctl.calls" 2>/dev/null)"
  local after; after=$(term_facts u "$(cat "$D/mark.addr")")
  rec 5 "u: the terminal started before the upgrade still runs in the device's core session (same pid and created_ms)" \
    "$(is python3 -I -c 'import json,sys; a,b=json.loads(sys.argv[1]),json.loads(sys.argv[2]); assert a["pid"]==b["pid"] and a.get("created_ms")==b.get("created_ms") and b.get("state","live") in ("live","running")' "$(cat "$D/mark.before.json")" "$after")" \
    "session $(session_of u) (the sandbox name for the kept core session); $(head -c 200 <<<"$after")"
  subset 11 u "0.9.0 connector (upgraded), 0.8.0 Hub"
  local au; au=$(grep -c '"kind":"home_migrated"' "$N/connector/audit.jsonl" 2>/dev/null || true)
  rec 5 "u: audit.jsonl has one home_migrated line" "$(is test "$au" = 1)" "$au"
}

# ---- gate 5, window leg: the real 0.9.0 window opened after the upgrade (private Xvfb) -------------------------
DISPLAY_NUM=${S8_DISPLAY:-197}
scenario_window_w() {
  local D=$SB/w H=$SB/w/home/.config; local L=$H/$LEGACY N=$H/optermix
  [[ ! -e /tmp/.X11-unix/X$DISPLAY_NUM ]] || { rec 5 "w: window leg (display :$DISPLAY_NUM in use)" false "not run"; return; }
  local tag_old; tag_old=$(path_tag "$L"); files_sum "$L" > "$D/files.before"; secrets "$D/secrets.before.json" > /dev/null
  local old_pid; old_pid=$(head -c 20 "$L/connector/connector.lock" 2>/dev/null | tr -dc 0-9)
  pkg_upgrade w
  env -i PATH=/usr/bin:/bin S8_SANDBOX="$SB" HOME="$D/home" setsid Xvfb ":$DISPLAY_NUM" -screen 0 1280x800x24 -nolisten tcp -noreset > "$D/xvfb.log" 2>&1 < /dev/null &
  echo $! > "$D/xvfb.pid"
  for _ in $(seq 50); do [[ -e /tmp/.X11-unix/X$DISPLAY_NUM ]] && break; sleep 0.1; done
  # A bare launch, as the menu entry does (Exec=optermix): the window's own migrate runs first.
  inroot w /bin/sh -c 'exec setsid env DISPLAY=:'"$DISPLAY_NUM"' GDK_BACKEND=x11 /opt/optermix/optermix < /dev/null > "$0/window.log" 2>&1 &' "$D"
  local mf=""; for _ in $(seq 120); do mf=$(cat "$N/migrated-from.json" 2>/dev/null) && [[ -n $mf ]] && break; sleep 0.25; done
  C_W=(inroot w /opt/optermix/optermix-connector)
  local st; st=$(wait_state 30 online "${C_W[@]}")
  local wpid; wpid=$(for q in $(dev_procs w); do [[ $(exe_of "$q") == /opt/optermix/optermix ]] && echo "$q"; done | head -1)
  rec 5 "w: the 0.9.0 window (optermix, bare launch on a private Xvfb) starts after the package upgrade" "$(is test -n "$wpid")" "pid ${wpid:-none}; log: $(tail -c 200 "$D/window.log" 2>/dev/null | tr '\n' ' ' | sed "s#$SB#<sb>#g")"
  rec 5 "w: the window moved the folder itself (migrated-from.json by herdr-app, rename, pinned tag = the 0.8.0 path tag) and the 0.8.0 daemon is gone" \
    "$(is python3 -I -c 'import json,sys; m=json.loads(sys.argv[1]); assert m["by"]=="herdr-app" and m["method"]=="rename" and m["pinned_home_tag"]==sys.argv[2]' "$mf" "$tag_old")" "$(sed "s#$SB#<sb>#g" <<<"$mf"); old daemon $( [[ -e /proc/$old_pid ]] && echo running || echo gone)"
  files_sum "$N" > "$D/files.after"
  rec 5 "w: the fixture files are byte-identical after the window's move" "$(is diff "$D/files.before" "$D/files.after")" "$(diff "$D/files.before" "$D/files.after" | head -c 200)"
  secrets "$D/secrets.after.json" > /dev/null
  rec 5 "w: the window started the 0.9.0 connector, which authenticates as the same device with unchanged Secret Service items" \
    "$(is test "$st" = online -a "$(jq_ ok <<<"$(hub wait-conn "$MACH_w" "$S8_VERSION" 30000)")" = true -a "$(is secrets_same "$D/secrets.before.json" "$D/secrets.after.json" "$tag_old")" = 0)" "state $st; hub: $(hub wait-conn "$MACH_w" "$S8_VERSION" 5000)"
  local unit; unit=$(cat "$H/systemd/user/optermix-connector.service" 2>/dev/null || true)
  rec 5 "w: autostart rewritten to optermix-connector.service (same session, new folder); 0.8.0 unit gone" \
    "$(is test -n "$unit" -a ! -e "$H/systemd/user/$LEGACY_CONN.service" -a "$(grep -c -F -- "--home \"$N\" --session \"$(session_of w)\"" <<<"$unit")" = 1)" "$(grep '^ExecStart=' <<<"$unit" | sed "s#$SB#<sb>#g")"
  local after; after=$(term_facts w "$(cat "$D/mark.addr")")
  rec 5 "w: the terminal from before the upgrade still runs (same pid)" \
    "$(is python3 -I -c 'import json,sys; a,b=json.loads(sys.argv[1]),json.loads(sys.argv[2]); assert a["pid"]==b["pid"]' "$(cat "$D/mark.before.json")" "$after")" "$(head -c 120 <<<"$after")"
  [[ -n $wpid ]] && kill_pids "$wpid"
  kill_pids "$(cat "$D/xvfb.pid")"
}

# ---- gate 5, tar.gz leg without systemd: the portable 0.9.0 folder beside the 0.8.0 one; XDG autostart ---------
nosd() {  # nosd <dev> <cmd...>: a plain device process that sees no /run/systemd (the XDG autostart fallback)
  local dev=$1; shift; local -a e; mapfile -d '' e < <(dev_env "$dev")
  env -i "${e[@]}" bwrap --dev-bind / / --tmpfs /run/systemd -- "$@"
}
setup_tgz_t() {
  dev_init t; mkdir -p "$SB/t/old" "$SB/t/new"; tar -xzf "$OLD_TGZ" -C "$SB/t/old" --strip-components=1
  C_T=(nosd t "$SB/t/old/$LEGACY_CONN")
  nosd t "$SB/t/old/core/hc" server start --json > /dev/null 2>&1
  fixtures t
  pair_dev 5 t "S8 desk t" "${C_T[@]}"
  local ae; ae=$("${C_T[@]}" --json autostart enable | tail -n1)
  rec 5 "t: 0.8.0 tar.gz autostart without systemd: an XDG autostart file" "$(is test -f "$SB/t/home/.config/autostart/$LEGACY_CONN.desktop" -a ! -e "$SB/t/home/.config/systemd")" "$ae"
  term_start t s8mark sh -c 'i=0; while :; do i=$((i+1)); echo S8MARK-$i; sleep 0.5; done' | jq_ address > "$SB/t/mark.addr"
  term_facts t "$(cat "$SB/t/mark.addr")" > "$SB/t/mark.before.json"
}
scenario_tgz_t() {
  local D=$SB/t H=$SB/t/home/.config; local L=$H/$LEGACY N=$H/optermix
  local tag_old; tag_old=$(path_tag "$L"); files_sum "$L" > "$D/files.before"; secrets "$D/secrets.before.json" > /dev/null
  # The person extracts the 0.9.0 tar.gz into a new folder and starts it (the old folder stays).
  tar -xzf "$NEW_TGZ" -C "$D/new" --strip-components=1
  local er; er=$(nosd t "$D/new/optermix-connector" --json ensure-running | tail -n1)
  C_T=(nosd t "$D/new/optermix-connector")
  local st; st=$(wait_state 30 online "${C_T[@]}")
  rec 5 "t: the portable 0.9.0 connector moved the folder (pinned tag = the 0.8.0 path tag)" \
    "$(is test -d "$N" -a ! -e "$L" -a "$(tr -d '\n' < "$N/connector/home_tag.pinned" 2>/dev/null)" = "$tag_old")" "$(sed "s#$SB#<sb>#g" "$N/migrated-from.json" 2>/dev/null)"
  files_sum "$N" > "$D/files.after"
  rec 5 "t: user files byte-identical" "$(is diff "$D/files.before" "$D/files.after")" "$(diff "$D/files.before" "$D/files.after" | head -c 200)"
  local a=$H/autostart; local f; f=$(cat "$a/optermix-connector.desktop" 2>/dev/null || true)
  rec 5 "t: XDG autostart rewritten: optermix-connector.desktop runs the new folder's connector with the moved home and the same session; the 0.8.0 file is gone" \
    "$(is test -n "$f" -a ! -e "$a/$LEGACY_CONN.desktop" -a "$(grep -c -F "Exec=\"$D/new/optermix-connector\" run --home \"$N\" --session \"$(session_of t)\"" <<<"$f")" = 1)" \
    "$(grep -E '^(Name|Exec)=' <<<"$f" | sed "s#$SB#<sb>#g" | tr '\n' ' ')"
  secrets "$D/secrets.after.json" > /dev/null
  rec 5 "t: authenticates as the same device (Hub link $S8_VERSION) with unchanged Secret Service items" \
    "$(is test "$st" = online -a "$(jq_ ok <<<"$(hub wait-conn "$MACH_t" "$S8_VERSION" 30000)")" = true -a "$(is secrets_same "$D/secrets.before.json" "$D/secrets.after.json" "$tag_old")" = 0)" "$er; hub: $(hub wait-conn "$MACH_t" "$S8_VERSION" 5000)"
  local after; after=$(term_facts t "$(cat "$D/mark.addr")")
  rec 5 "t: the terminal from before the upgrade still runs (same pid)" \
    "$(is python3 -I -c 'import json,sys; a,b=json.loads(sys.argv[1]),json.loads(sys.argv[2]); assert a["pid"]==b["pid"]' "$(cat "$D/mark.before.json")" "$after")" "$(head -c 120 <<<"$after")"
}

# ---- gate 10: reboot before the app is opened: the old unit starts the 0.9.0 connector through the link -------
scenario_reboot_gap_g() {
  local D=$SB/g H=$SB/g/home/.config; local L=$H/$LEGACY N=$H/optermix
  local tag_old; tag_old=$(path_tag "$L"); secrets "$D/secrets.before.json" > /dev/null
  files_sum "$L" > "$D/files.before"
  local unitf=$H/systemd/user/$LEGACY_CONN.service
  # The reboot: every process of the device ends (daemon and core), the package was upgraded before it.
  pkg_upgrade g
  local i left; for i in 1 2 3; do
    left=$(dev_procs g | tr '\n' ' '); [[ -z ${left// } ]] && break
    # shellcheck disable=SC2086
    kill_pids $left; sleep 0.5
  done
  left=$(for q in $(dev_procs g); do printf '%s(%s) ' "$q" "$(cat /proc/$q/comm 2>/dev/null)"; done)
  rec 10 "g: 'reboot': no process of the device is left (daemon and core ended)" "$(is test -z "${left// }")" "$left"
  # The user manager at the next login: the WantedBy link, ConditionFileIsExecutable, then ExecStart.
  local cond exec_line
  cond=$(sed -n 's/^ConditionFileIsExecutable=//p' "$unitf"); exec_line=$(sed -n 's/^ExecStart=//p' "$unitf")
  rec 10 "g: the 0.8.0 unit is still enabled and its condition holds through the compat link" \
    "$(is inroot g test -L "/opt/$LEGACY/$LEGACY_CONN" -a -x "$cond" -a -L "$H/systemd/user/default.target.wants/$LEGACY_CONN.service")" "Condition $cond; ExecStart $(sed "s#$SB#<sb>#g" <<<"$exec_line")"
  local -a argv; mapfile -t argv < <(python3 -I -c 'import shlex,sys; [print(a) for a in shlex.split(sys.argv[1])]' "$exec_line")
  inroot g /bin/sh -c 'cd / && exec setsid "$@" < /dev/null > /dev/null 2>&1 &' sh "${argv[@]}"
  C_G=(inroot g /opt/optermix/optermix-connector)
  local st; st=$(wait_state 30 online "${C_G[@]}")
  local dpid; dpid=$(for q in $(dev_procs g); do [[ $(tr '\0' ' ' < /proc/$q/cmdline 2>/dev/null) == *" run --home "* ]] && echo "$q"; done | head -1)
  rec 10 "g: the old unit's ExecStart ran the 0.9.0 connector through /opt/$LEGACY/$LEGACY_CONN" "$(is test "$(exe_of "$dpid")" = /opt/optermix/optermix-connector)" "pid $dpid exe $(exe_of "$dpid")"
  rec 10 "g: it moved the folder (pinned tag = the 0.8.0 path tag) and files are byte-identical" \
    "$(is test -d "$N" -a ! -e "$L" -a "$(tr -d '\n' < "$N/connector/home_tag.pinned" 2>/dev/null)" = "$tag_old")" "$(sed "s#$SB#<sb>#g" "$N/migrated-from.json" 2>/dev/null)"
  files_sum "$N" > "$D/files.after"
  rec 10 "g: user files byte-identical after the move" "$(is diff "$D/files.before" "$D/files.after")" "$(diff "$D/files.before" "$D/files.after" | head -c 200)"
  local unit; unit=$(cat "$H/systemd/user/optermix-connector.service" 2>/dev/null || true)
  rec 10 "g: it rewrote the unit: optermix-connector.service with the new folder and the same session; old unit and link gone" \
    "$(is test -n "$unit" -a ! -e "$unitf" -a -L "$H/systemd/user/default.target.wants/optermix-connector.service" -a "$(grep -c -F -- "--home \"$N\" --session \"$(session_of g)\"" <<<"$unit")" = 1)" \
    "$(grep '^ExecStart=' <<<"$unit" | sed "s#$SB#<sb>#g") systemctl: $(tr '\n' ';' < "$D/systemctl.calls" 2>/dev/null)"
  secrets "$D/secrets.after.json" > /dev/null
  rec 10 "g: the daemon authenticates as the same device with the unchanged Secret Service items" \
    "$(is test "$st" = online -a "$(jq_ ok <<<"$(hub wait-conn "$MACH_g" "$S8_VERSION" 30000)")" = true -a "$(is secrets_same "$D/secrets.before.json" "$D/secrets.after.json" "$tag_old")" = 0)" "state $st; hub: $(hub wait-conn "$MACH_g" "$S8_VERSION" 5000)"
  # The core was not running at "boot": the app starts it later; nothing here depends on it.
  inroot g /opt/optermix/core/hc server start --json > /dev/null 2>&1 || true
}

# ---- gate 13 (desktop part) and 14: the Hub 0.8.0 -> 0.9.0 under paired desktops and a signed-in tab -----------
scenario_hub_upgrade() {
  local devs_before; devs_before=$(hub devices)
  hub_stop
  hub_start 090
  local hb; hb=$(hub hub)
  rec 13 "Hub program 0.8.0 -> $S8_VERSION on the same data: same hub_id and key fingerprint" \
    "$(is python3 -I -c 'import json,sys; a,b=json.loads(sys.argv[1]),json.loads(sys.argv[2]); assert a["hub_id"]==b["hub_id"] and a.get("hub_fpr")==b.get("hub_fpr") and b["version"]==sys.argv[3]' "$HUB_BEFORE" "$hb" "$S8_VERSION")" \
    "$(python3 -I -c 'import json,sys; [print(json.loads(s).get("version"), json.loads(s)["hub_id"], json.loads(s).get("hub_fpr")) for s in sys.argv[1:]]' "$HUB_BEFORE" "$hb" | tr '\n' ' ')"
  local ck; ck=$(hub cookie-check)
  rec 13 "the owner's session cookie from 0.8.0 is still valid on 0.9.0" "$(is test "$(jq_ ok <<<"$ck")" = true)" "$ck"
  local dev w; for dev in u g w t n; do
    local id="DEV_ID_$dev" mid="MACH_$dev"; w=$(hub wait-online "${!id}" 30000)
    rec 13 "$dev (paired before) reconnects to the 0.9.0 Hub without re-pairing" "$(is test "$(jq_ ok <<<"$w")" = true)" "$w; link: $(hub wait-conn "${!mid}" "$S8_VERSION" 10000)"
  done
  local devs_after; devs_after=$(hub devices)
  rec 13 "the Hub's device list is unchanged across the Hub upgrade (no re-pairing)" \
    "$(is python3 -I -c 'import json,sys
f=lambda s: sorted((d["device_id"], d.get("pubkey_fpr")) for d in json.loads(s))
assert f(sys.argv[1]) == f(sys.argv[2])' "$devs_before" "$devs_after")" "$(python3 -I -c 'import json,sys; print(len(json.loads(sys.argv[1])))' "$devs_after") devices"
  subset 11 u "0.9.0 connector (upgraded), 0.9.0 Hub"
  browser_finish
}

# ---- gate 9: rollback 0.9.0 -> 0.8.0 by the documented steps (MIGRATION-GUIDE "Rolling back to 0.8.0") -------
scenario_rollback_u() {
  local D=$SB/u H=$SB/u/home/.config; local L=$H/$LEGACY N=$H/optermix
  local tag_old; tag_old=$(sed -n 1p "$N/connector/home_tag.pinned")
  secrets "$D/secrets.rb.before.json" > /dev/null
  local ad sp
  ad=$("${C_U[@]}" --json autostart disable | tail -n1); sp=$("${C_U[@]}" --json stop | tail -n1)
  rec 9 "u rollback: optermix-connector autostart disable and stop" "$(is test "$(jq_ ok <<<"$ad")" = true -a "$(jq_ ok <<<"$sp")" = true -a ! -e "$H/systemd/user/optermix-connector.service")" "$ad $sp"
  pkg_remove u "$NEW_DEB"; pkg_install u "$OLD_DEB"
  mv "$N" "$L"; rm "$L/connector/home_tag.pinned"
  C_U=(inroot u /opt/$LEGACY/$LEGACY_CONN)
  rec 9 "u rollback: the 0.8.0 deb is back, the folder moved back, the pinned tag removed; the path tag equals the tag the keys were stored under" \
    "$(is test -f "$D/root/opt/$LEGACY/$LEGACY_CONN" -a ! -L "$D/root/opt/$LEGACY/$LEGACY_CONN" -a ! -e "$D/root/opt/optermix" -a "$(path_tag "$L")" = "$tag_old")" "path tag $(path_tag "$L")"
  local er; er=$("${C_U[@]}" --json ensure-running | tail -n1)
  local st; st=$(wait_state 30 online "${C_U[@]}")
  local s; s=$(status_of "${C_U[@]}")
  secrets "$D/secrets.rb.after.json" > /dev/null
  rec 9 "u rollback: the 0.8.0 connector authenticates with the same keys (online, same device and machine, connector 0.8.0)" \
    "$(is test "$st" = online -a "$(jq_ machine_id <<<"$s")" = "$MACH_u" -a "$(jq_ device.id <<<"$s")" = "$DEV_ID_u" -a "$(jq_ ok <<<"$(hub wait-conn "$MACH_u" 0.8.0 30000)")" = true)" "$er; state $st; hub: $(hub wait-conn "$MACH_u" 0.8.0 5000)"
  rec 9 "u rollback: the Secret Service items are the same ones (nothing rewritten either way)" "$(is secrets_same "$D/secrets.before.json" "$D/secrets.rb.after.json" "$tag_old")" "$(secrets_view "$D/secrets.rb.after.json" "$tag_old")"
  local w; w=$(hub wait-online "$DEV_ID_u" 20000)
  rec 9 "u rollback: the Hub lists the device online again" "$(is test "$(jq_ ok <<<"$w")" = true)" "$w"
  subset 11 u "0.8.0 connector (rolled back), 0.9.0 Hub"
  local after; after=$(term_facts u "$(cat "$D/mark.addr")")
  rec 9 "u rollback: the terminal from before the upgrade is still the same process" \
    "$(is python3 -I -c 'import json,sys; a,b=json.loads(sys.argv[1]),json.loads(sys.argv[2]); assert a["pid"]==b["pid"]' "$(cat "$D/mark.before.json")" "$after")" "$(head -c 160 <<<"$after")"
}


# ---- gate 14: the browser tab ---------------------------------------------------------------------------------
browser_start() {
  local B=$SB/br; mkdir -p "$B/home"; chmod 700 "$B"
  env -i PATH=/usr/bin:/bin HOME="$B/home" XDG_CONFIG_HOME="$B/home/.config" XDG_CACHE_HOME="$B/home/.cache" XDG_RUNTIME_DIR="$B" \
    PLAYWRIGHT_BROWSERS_PATH="$ROOT/.tools/pw-browsers" S8_SANDBOX="$SB" HISTFILE= LANG=C.UTF-8 \
    setsid "$NODE" "$ROOT/scripts/m09/s8-browser.mjs" "http://127.0.0.1:$PORT" "$B" > "$B/browser.log" 2>&1 < /dev/null &
  echo $! > "$B/pid"
  for _ in $(seq 240); do [[ -s $B/before.json ]] && break; kill -0 "$(cat "$B/pid")" 2>/dev/null || break; sleep 0.25; done
  rec 14 "a Chrome tab signs in to the 0.8.0 Hub (owner) and opens the app" \
    "$(is python3 -I -c 'import json,sys; b=json.load(open(sys.argv[1])); assert b["login"]==200 and b["api_status"]==200 and not b["url"].startswith("/sign")' "$B/before.json")" \
    "$(python3 -I -c 'import json,sys; b=json.load(open(sys.argv[1])); print(json.dumps({k:b[k] for k in ("url","title","manifest","api_status","cookies")}))' "$B/before.json" 2>/dev/null || tail -c 300 "$B/browser.log")"
}
browser_finish() {
  local B=$SB/br; touch "$B/go"
  for _ in $(seq 240); do [[ -s $B/after.json ]] && break; kill -0 "$(cat "$B/pid")" 2>/dev/null || break; sleep 0.25; done
  local chk='import json,sys
b,a=json.load(open(sys.argv[1])),json.load(open(sys.argv[2]))
'
  rec 14 "the same tab after the Hub upgrade: still signed in (no sign-in page, API 200 with the same cookie)" \
    "$(is python3 -I -c "$chk"'assert a["api_status"]==200 and not a["url"].startswith("/sign") and a["cookie_fingerprint"]==b["cookie_fingerprint"] and a["cookie_fingerprint"]' "$B/before.json" "$B/after.json")" \
    "$(python3 -I -c 'import json,sys; a=json.load(open(sys.argv[1])); print(json.dumps({k:a[k] for k in ("url","api_status","cookies")}))' "$B/after.json" 2>/dev/null || tail -c 300 "$B/browser.log")"
  # rea.tabs.v1 lists the open documents: a document removes its own entry when it unloads, so
  # the reloaded page registers again under the client id it kept (sessionStorage rea.client_id).
  rec 14 "browser state kept: rea.view.v1 as before at document start of the first reload and after the switch to the new app; the tab keeps its client id (rea.client_id) and rea.tabs.v1 lists it again" \
    "$(is python3 -I -c "$chk"'f=a["first_reload_at_start"]; c=b["now"]["client"]; assert f["view"]==b["now"]["view"] and "kept-across-the-hub-upgrade" in a["at_start"]["view"] and c and f["client"]==c and a["now"]["client"]==c and c in json.loads(a["now"]["tabs"]) and c in json.loads(b["now"]["tabs"])' "$B/before.json" "$B/after.json")" \
    "$(python3 -I -c 'import json,sys; b,a=json.load(open(sys.argv[1])),json.load(open(sys.argv[2])); print(json.dumps({"view_before": b["now"]["view"], "view_first_reload": a["first_reload_at_start"]["view"], "client_kept": a["now"]["client"]==b["now"]["client"], "tabs_keys_before": list(json.loads(b["now"]["tabs"] or "{}")), "tabs_keys_after": list(json.loads(a["now"]["tabs"] or "{}"))}))' "$B/before.json" "$B/after.json" 2>/dev/null)"
  rec 14 "after the service worker serves the new app, the title and manifest name are OpTermix; the manifest identity is unchanged (0.8.0 had no id = start_url /, 0.9.0 id /)" \
    "$(is python3 -I -c "$chk"'m0,m1=b["manifest"],a["manifest"]; assert m1["name"]=="OpTermix" and "OpTermix" in a["title"] and (m0["id"] or m0["start_url"])==(m1["id"] or m1["start_url"])=="/" and m0["scope"]==m1["scope"]' "$B/before.json" "$B/after.json")" \
    "$(python3 -I -c 'import json,sys; b,a=json.load(open(sys.argv[1])),json.load(open(sys.argv[2])); print(json.dumps({"before": [b["title"], b["manifest"]], "after": [a["title"], a["manifest"]], "reloads_until_new_app": a.get("reloads")}))' "$B/before.json" "$B/after.json" 2>/dev/null)"
  rec 14 "an installed PWA: not run (headless Chrome cannot install one; manifest identity checked above)" true "not run"
  for _ in $(seq 40); do kill -0 "$(cat "$B/pid")" 2>/dev/null || break; sleep 0.25; done
}

# ---- the end --------------------------------------------------------------------------------------------------
teardown() {
  local dev c
  for dev in u g w t n e; do
    [[ -d $SB/$dev ]] || continue
    case $dev in u) c=("${C_U[@]}") ;; g) c=("${C_G[@]}") ;; w) c=("${C_W[@]}") ;; t) c=("${C_T[@]}") ;; n) c=("${C_N[@]}") ;; e) c=("${C_E[@]}") ;; esac
    "${c[@]}" --json stop > /dev/null 2>&1 || true
    hcd "$dev" server stop --json > /dev/null 2>&1 || true
  done
  hub_stop
  on hub "$VCORE" server stop --json > /dev/null 2>&1 || true
}
cmd_clean_procs() {  # every process the sandbox started, then nothing may be left
  local p; p=$(procs | tr '\n' ' ')
  # shellcheck disable=SC2086
  [[ -n ${p// } ]] && kill_pids $p
  sleep 0.3
  p=$(procs | tr '\n' ' '); [[ -n ${p// } ]] && { kill -KILL $p 2>/dev/null || true; }
  true
}
finish() {  # finish <inner rc>: the evidence (no personal paths), the host check, the sandbox removed
  local rc=$1 left
  left=$(procs | tr '\n' ' ')
  python3 -I - "$SB" "$EVID/upgrade.json" "$ROOT" "$HOME" "$rc" "${left// /}" "$NEW_DEB" "$OLD_DEB" "$OLD_TGZ" "$S8_VERSION" <<'PY'
import hashlib, json, os, sys
sb, out, repo, home, rc, left, new_deb, old_deb, old_tgz, ver = sys.argv[1:]
recs = [json.loads(l) for l in open(os.path.join(sb, "records.jsonl"))] if os.path.exists(os.path.join(sb, "records.jsonl")) else []
before, after = (json.load(open(os.path.join(sb, f))) for f in ("host-before.json", "host-after.json"))
def red(s): return s.replace(sb, "<sb>").replace(repo, "<repo>").replace(home, "~")
hist_same = before["shell_history"] == after["shell_history"]
core_same = before["strict"] == after["strict"] and before["person_core_runtime"] == after["person_core_runtime"]
info_same = before["info"] == after["info"]
recs.append({"gate": "host", "check": "~/.bash_history size and mtime unchanged", "result": "PASS" if hist_same else "FAIL", "detail": json.dumps([{k: v for k, v in h.items() if k != "path"} for h in after["shell_history"]])})
recs.append({"gate": "host", "check": "the person's core runtime folder, 0.8.0 app home and keyring files unchanged (inode, mtime, ctime)", "result": "PASS" if core_same and info_same else "FAIL", "detail": f"core {core_same}, keyrings/home {info_same}"})
recs.append({"gate": "host", "check": "no sandbox process left", "result": "PASS" if not left else "FAIL", "detail": left})
sha = lambda p: hashlib.sha256(open(p, "rb").read()).hexdigest()
for r in recs: r["detail"] = red(r["detail"])
gates = {}
for r in recs: gates.setdefault(r["gate"], {"pass": 0, "fail": 0})["pass" if r["result"] == "PASS" else "fail"] += 1
doc = {"slice": "M09 S8", "what": "Linux upgrade 0.8.0 -> 0.9.0 in a throwaway sandbox (scripts/m09/upgrade.sh run)", "label": "newly executed",
       "started": open(os.path.join(sb, "started")).read().strip(), "ended": __import__("datetime").datetime.now().astimezone().isoformat(timespec="seconds"),
       "inputs": {"old_deb": {"file": os.path.basename(old_deb), "sha256": sha(old_deb)}, "old_tgz": {"file": os.path.basename(old_tgz), "sha256": sha(old_tgz)},
                  "new_deb": {"file": os.path.basename(new_deb), "sha256": sha(new_deb), "version": ver},
                  "hub_0.8.0": "program and web copied from the 0.8.0 Hub image, image id sha256:8ecc8b313af1", "hub_new": f"optermix-hub {ver} (this tree, release build)"},
       "inner_rc": int(rc), "gates": gates, "passed": sum(g["pass"] for g in gates.values()), "failed": sum(g["fail"] for g in gates.values()), "checks": recs}
json.dump(doc, open(out, "w"), indent=1); open(out, "a").write("\n")
print(f"S8 upgrade run: {doc['passed']} passed, {doc['failed']} failed -> {red(out)}")
PY
  local failed; failed=$(python3 -I -c 'import json,sys; print(json.load(open(sys.argv[1]))["failed"])' "$EVID/upgrade.json")
  [[ ${S8_KEEP:-0} == 1 ]] || cmd_clean
  [[ $failed == 0 && $rc == 0 ]]
}
cmd_clean() {
  cmd_clean_procs
  if [[ -d $SB ]]; then
    local real; real=$(realpath -e "$SB"); [[ $real == "$BASE/sb" ]] || die "refusing to remove $real"
    chmod -R u+w "$real" 2>/dev/null || true
    rm -rf "$real"
  fi
  echo "sandbox removed"
}

case "${1:-}" in
  build) cmd_build ;;
  run) cmd_run ;;
  __inner) NEW_DEB=${NEW_DEB:?}; NEW_TGZ=$(ls "$NEW"/OpTermix-0.*-linux-x86_64.tar.gz | head -1); cmd_inner ;;
  clean) cmd_clean ;;
  *) sed -n 2,38p "$SELF"; exit 2 ;;
esac
