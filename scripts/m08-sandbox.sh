#!/usr/bin/env bash
# HERDR REA M08 sandbox: isolated "devices" on this one Linux host, for M08 tests.
# A device <run>/<dev> has its own HERDR_APP_HOME, XDG_CONFIG/DATA/STATE/CACHE folders, a
# private XDG_RUNTIME_DIR (0700) and the explicit core session HC_SESSION=rea-m08-<run>-<dev>,
# with the vendored herdr-core 0.1.22 first on PATH as `hc`. It never uses the person's
# default core, the 'herdr-rea' / 'herdr-rea-web' sessions, ~/.config/herdr-rea, the
# session bus, the login keyring, ~/.local/bin/herdr-core or /run/user/<uid>/herdr-core.
#
#   scripts/m08-sandbox.sh env         <run> <dev> [--json]  exports for `eval`, or JSON for Node tests
#   scripts/m08-sandbox.sh exec        <run> <dev> <cmd...>  run a command as that device
#   scripts/m08-sandbox.sh hc          <run> <dev> <args...> the device's own core CLI
#   scripts/m08-sandbox.sh core-start  <run> <dev>           start the device core, then verify its sockets
#   scripts/m08-sandbox.sh core-stop   <run> <dev>           hc server stop, then end leftover core processes
#   scripts/m08-sandbox.sh core-status <run> <dev>           hc server status --json (exit 1 when not running)
#   scripts/m08-sandbox.sh verify      <run> <dev>           every socket the device listens on is inside it
#   scripts/m08-sandbox.sh ps          <run> <dev>           the device's processes (by its XDG_RUNTIME_DIR)
#   scripts/m08-sandbox.sh keyring     <run> <dev> <cmd...>  cmd in a private dbus-run-session with an
#                                                            unlocked gnome-keyring (Secret Service only)
#   scripts/m08-sandbox.sh hub-start   <run> <port> [workspace]  loopback Hub on device 'hub' (fresh)
#   scripts/m08-sandbox.sh hub-restart <run>                 the Hub again, data and core session kept
#   scripts/m08-sandbox.sh hub-stop    <run>                 the Hub and its core session
#   scripts/m08-sandbox.sh ca-init     <run>                 internal CA + 127.0.0.1/localhost leaf (openssl)
#   scripts/m08-sandbox.sh scope       <cpu%> <mem> <cmd...> cmd in a systemd --user scope (200% 3G, ...)
#   scripts/m08-sandbox.sh snapshot                          inode+mtime of the protected host paths, size+mtime
#                                                            of ~/.bash_history (JSON)
#   scripts/m08-sandbox.sh self-test   [run]                 S0 self-test: guards, one core up and down
#   scripts/m08-sandbox.sh keyring-test [run]                secret-tool store/lookup in the private keyring
#   scripts/m08-sandbox.sh destroy     <run>                 stop every device of <run>, delete its folder
#   scripts/m08-sandbox.sh gui-help                          running the desktop in a device (m06-gui.sh)
#
# Names: <run> 1-12 and <dev> 1-8 of a-z 0-9. Unix socket paths may be at most 107 bytes and
# the core's holder socket is the longest ($XDG_RUNTIME_DIR/herdr-core/<session>.holder.<hex>.sock),
# so the device folder itself is the XDG_RUNTIME_DIR (0700) and the guard refuses names that do not
# fit: in this checkout with the default root, len(run) + len(dev) <= 6 (spike/a, e2e/hub, t1/d1).
#
# Environment:
#   M08_SANDBOX_ROOT  where devices live (default <repo>/.tools/m08/sb; must be inside .tools/m08,
#                     or .tools/m09 for the M09 slices)
#   REA_CORE          core binary (default .tools/vendor-core-linux/0.1.22/herdr-core; must be in the checkout)
#   REA_GW_BIN        Hub binary (default gateway/target/debug/herdr-rea-gateway); other REA_GW_* pass through
#   M08_SCOPE=0       hub-start without the systemd --user scope (default: CPUQuota=200%, MemoryMax=2G)
#   M08_KEYRING_PASSWORD  password of the throwaway sandbox keyring (default rea-m08-sandbox)
#
# Refusals: HC_SESSION empty, 'default', 'herdr-rea' or 'herdr-rea-web' (or not rea-m08-<run>-<dev>);
# a runtime folder or core socket that resolves outside the device folder; a config.toml 'socket'
# outside it; a sandbox root outside .tools/m08; a core binary outside the checkout.
# Inherited CLAUDE*, CODEX_*, every HC_* (HC_SESSION is then set), DBUS_SESSION_BUS_ADDRESS,
# DISPLAY, WAYLAND_DISPLAY, XAUTHORITY, SSH_AUTH_SOCK and GNOME_KEYRING_CONTROL are removed.
# `verify` accepts one listener outside the device: the X11 socket (/tmp/.X11-unix/X<n>, and its
# abstract twin) of a private Xvfb started as the device (m06-gui.sh x11 runs); it is listed apart.
set -euo pipefail
# Shells started inside sandbox cores and Hubs (terminals the tests open and type into) must never
# write the person's ~/.bash_history (S19-SEC-4). Empty, not unset: bash then saves no history.
# Inherited by every core, Hub and desktop this script starts.
export HISTFILE=
SELF=$(realpath -e "${BASH_SOURCE[0]}")
ROOT=$(cd "$(dirname "$SELF")/.." && pwd -P)
M08=$ROOT/.tools/m08
UID_RUN=/run/user/$(id -u)

die() { echo "m08-sandbox: REFUSED: $*" >&2; exit 3; }
note() { echo "m08-sandbox: $*" >&2; }

guard_session() {
  local s=${1-}
  case "$s" in
    '') die "HC_SESSION is unset or empty" ;;
    default|herdr-rea|herdr-rea-web) die "HC_SESSION '$s' belongs to the person or production" ;;
  esac
  [[ $s =~ ^rea-m08-[a-z0-9]+-[a-z0-9]+$ ]] || die "HC_SESSION '$s' is not rea-m08-<run>-<dev>"
}

core_binary() {
  local c=${REA_CORE:-$ROOT/.tools/vendor-core-linux/0.1.22/herdr-core} real
  real=$(realpath -e "$c" 2>/dev/null) || die "core binary $c does not exist"
  [[ $real == "$ROOT"/* ]] || die "REA_CORE must be a core inside this checkout, not $real"
  [[ -x $real ]] || die "core binary $real is not executable"
  printf '%s' "$real"
}

sandbox_root() {
  # M09: the M09 slices keep their sandboxes in .tools/m09/<slice> (same guards).
  local sb=${M08_SANDBOX_ROOT:-$M08/sb} real m09=$ROOT/.tools/m09
  mkdir -p "$M08"
  real=$(realpath -m "$sb")
  [[ $real == "$M08"/* || $real == "$m09"/* ]] || die "M08_SANDBOX_ROOT must be inside $M08 or $m09 (got $real)"
  mkdir -p "$real"
  real=$(realpath -e "$real")
  [[ $real == "$M08"/* || $real == "$m09"/* ]] || die "M08_SANDBOX_ROOT resolves outside $M08 and $m09 ($real)"
  printf '%s' "$real"
}

check_names() {
  [[ ${1-} =~ ^[a-z0-9]{1,12}$ ]] || die "bad run name '${1-}' (1-12 of a-z 0-9)"
  [[ ${2-} =~ ^[a-z0-9]{1,8}$ ]] || die "bad device name '${2-}' (1-8 of a-z 0-9)"
}

scrub_env() {
  local v
  for v in $(compgen -e); do
    case "$v" in
      # Every HC_* (HC_SOCKET, HC_TERMINAL_*, HC_RUNTIME, HC_SCOPE*, HC_INSTALL_DIR, ...): the
      # device then gets its own HC_SESSION and nothing else of the caller's core.
      CLAUDE*|CODEX_*|HC_*) unset "$v" ;;
      DBUS_SESSION_BUS_ADDRESS|DISPLAY|WAYLAND_DISPLAY|XAUTHORITY|SSH_AUTH_SOCK|GNOME_KEYRING_CONTROL) unset "$v" ;;
    esac
  done
}

strip_path() {
  # The person's ~/.local/bin holds the official Herdr core (hc / herdr-core): never on PATH here.
  printf '%s' "$PATH" | tr ':' '\n' | grep -vx -e "$HOME/.local/bin" -e '' | paste -sd: -
}

# The device paths, with every socket guard. Sets RUN DEV SB D R SESSION CORE_REAL.
device_paths() {
  RUN=$1 DEV=$2
  check_names "$RUN" "$DEV"
  CORE_REAL=$(core_binary)
  SB=$(sandbox_root)
  D=$SB/$RUN/$DEV
  R=$D   # the device folder is its XDG_RUNTIME_DIR: every byte counts for the socket paths
  SESSION=rea-m08-$RUN-$DEV
  guard_session "$SESSION"
  # The core's own check: runtime folder + "/herdr-core/" + session + holder suffix (24) <= 107.
  local budget=$(( ${#R} + 12 + ${#SESSION} + 24 ))
  (( budget <= 107 )) || die "socket path would be $budget bytes (limit 107): shorten <run>/<dev> (now ${#RUN}+${#DEV} characters) or M08_SANDBOX_ROOT"
}

guard_sockets() {
  local real sock cfg val
  [[ -L $D || -L $R || -L $R/herdr-core ]] && die "the device or runtime folder is a symlink ($D)"
  real=$(realpath -e "$D"); [[ $real == "$SB"/* ]] || die "device folder resolves outside the sandbox ($real)"
  real=$(realpath -e "$R"); [[ $real == "$D" ]] || die "XDG_RUNTIME_DIR resolves outside the device ($real)"
  if [[ -e $R/herdr-core ]]; then
    real=$(realpath -e "$R/herdr-core"); [[ $real == "$D"/* ]] || die "core socket folder resolves outside the device ($real)"
  fi
  sock=$(realpath -m "$R/herdr-core/$SESSION.sock")
  [[ $sock == "$D"/* ]] || die "core socket resolves outside the device ($sock)"
  cfg=$D/config/herdr-core/config.toml
  if [[ -f $cfg ]]; then
    val=$(sed -n 's/^[[:space:]]*socket[[:space:]]*=[[:space:]]*["'\'']\{0,1\}\([^"'\'']*\)["'\'']\{0,1\}[[:space:]]*$/\1/p' "$cfg" | head -1)
    if [[ -n $val ]]; then
      [[ $val == /* ]] || val=$D/config/herdr-core/$val
      real=$(realpath -m "$val"); [[ $real == "$D"/* ]] || die "config.toml socket resolves outside the device ($real)"
    fi
  fi
  [[ -z ${HC_SOCKET:-} ]] || die "HC_SOCKET is set ($HC_SOCKET)"
}

enter_device() {
  device_paths "$1" "$2"
  # Refused before anything is created through a symlink.
  [[ -L $SB/$RUN || -L $D || -L $D/bin ]] && die "the run or device folder is a symlink ($D)"
  mkdir -p "$D"/home "$D"/config "$D"/data "$D"/state "$D"/cache "$D"/bin
  chmod 700 "$D"
  ln -sfn "$CORE_REAL" "$D/bin/hc"; ln -sfn "$CORE_REAL" "$D/bin/herdr-core"
  scrub_env
  export HC_SESSION=$SESSION HERDR_APP_HOME=$D/home
  export XDG_CONFIG_HOME=$D/config XDG_DATA_HOME=$D/data XDG_STATE_HOME=$D/state XDG_CACHE_HOME=$D/cache
  export XDG_RUNTIME_DIR=$R
  export M08_RUN=$RUN M08_DEV=$DEV M08_DEVICE_DIR=$D
  PATH="$D/bin:$(strip_path)"; export PATH
  guard_sockets
  guard_session "$HC_SESSION"
}

# Processes started as this device: their environment carries its XDG_RUNTIME_DIR.
device_pids() {
  env -i PATH=/usr/bin:/bin grep -lzxF "XDG_RUNTIME_DIR=$R" /proc/[0-9]*/environ 2>/dev/null | cut -d/ -f3 | sort -n || true
}
self_and_ancestors() {
  local p=$$
  echo "$BASHPID"
  while [[ $p =~ ^[0-9]+$ ]] && (( p > 1 )); do
    echo "$p"; p=$(awk '/^PPid:/{print $2}' "/proc/$p/status" 2>/dev/null || echo 0)
  done
}
is_mine() {  # this script, one of its ancestors, or one of its own helper processes
  local p=$1 i=0
  [[ $MINE == *" $p "* ]] && return 0
  while (( i < 64 )); do
    p=$(awk '/^PPid:/{print $2}' "/proc/$p/status" 2>/dev/null) || return 1
    [[ $p =~ ^[0-9]+$ ]] && (( p > 1 )) || return 1
    (( p == $$ )) && return 0
    i=$((i + 1))
  done
  return 1
}
other_device_pids() {
  MINE=" $(self_and_ancestors | tr '\n' ' ') "
  local p; for p in $(device_pids); do
    is_mine "$p" && continue
    [[ -r /proc/$p/cmdline ]] && echo "$p"
  done
  return 0
}
core_pids() {
  local p; for p in $(device_pids); do
    [[ $(readlink "/proc/$p/exe" 2>/dev/null) == "$CORE_REAL" ]] && echo "$p"
  done
  return 0
}
end_pids() {  # TERM, wait up to 3 s, then KILL
  local pids=("$@") p i
  (( ${#pids[@]} )) || return 0
  kill -TERM "${pids[@]}" 2>/dev/null || true
  for i in $(seq 30); do
    local alive=0; for p in "${pids[@]}"; do kill -0 "$p" 2>/dev/null && alive=1; done
    (( alive )) || return 0; sleep 0.1
  done
  kill -KILL "${pids[@]}" 2>/dev/null || true
}

# Every unix socket a device process listens on must be a file inside the device folder;
# every TCP listener must be on loopback; nothing of this session may appear in the
# person's /run/user/<uid>/herdr-core.
verify_live() {
  local pids; pids=$(device_pids | tr '\n' ' ')
  M08_D=$D M08_R=$R M08_SESSION=$SESSION M08_PIDS="$pids" M08_UIDRUN=$UID_RUN \
  python3 -I - "$(ss -xlpnH 2>/dev/null)" "$(ss -ltnpH 2>/dev/null)" <<'PY'
import json, os, re, sys
D = os.path.realpath(os.environ["M08_D"]); R = os.environ["M08_R"]; S = os.environ["M08_SESSION"]
pids = set(os.environ["M08_PIDS"].split())
def owners(line): return sorted(set(re.findall(r"pid=(\d+),", line)) & pids)
def comm(p):
    try: return open(f"/proc/{p}/comm").read().strip()
    except OSError: return ""
unix, tcp, x11, bad = [], [], [], []
for line in sys.argv[1].splitlines():
    o = owners(line)
    if not o: continue
    path = line.split()[4]
    inside = path.startswith("/") and (os.path.realpath(path) + "/").startswith(D + "/")
    if not inside and re.fullmatch(r"@?/tmp/\.X11-unix/X\d+", path) and all(comm(p) == "Xvfb" for p in o):
        x11.append({"path": path, "pids": o, "owner": "Xvfb"})  # the device's private display
        continue
    unix.append({"path": path, "pids": o, "inside": inside})
    if not inside: bad.append("unix socket outside the device: " + path)
for line in sys.argv[2].splitlines():
    o = owners(line)
    if not o: continue
    addr = line.split()[3]
    loop = addr.startswith("127.0.0.1:") or addr.startswith("[::1]:")
    tcp.append({"addr": addr, "pids": o, "loopback": loop})
    if not loop: bad.append("tcp listener not on loopback: " + addr)
person = os.environ["M08_UIDRUN"] + "/herdr-core"
escaped = sorted(n for n in (os.listdir(person) if os.path.isdir(person) else []) if S in n or "rea-m08-" in n)
bad += ["sandbox entry in " + person + ": " + n for n in escaped]
rdir = os.path.join(R, "herdr-core")
files = sorted(os.listdir(rdir)) if os.path.isdir(rdir) else []
out = {"ok": not bad, "session": S, "device_dir": D, "pids": sorted(pids, key=int),
       "unix_listen": unix, "tcp_listen": tcp, "x11_display": x11, "runtime_core_dir": files, "problems": bad}
print(json.dumps(out))
sys.exit(0 if not bad else 1)
PY
}

snapshot() {
  python3 -I - "$UID_RUN" "$HOME" <<'PY'
import glob, json, os, sys
run, home = sys.argv[1], sys.argv[2]
def st(p):
    s = os.lstat(p)
    return {"path": p, "inode": s.st_ino, "mtime_ns": s.st_mtime_ns, "ctime_ns": s.st_ctime_ns, "mode": oct(s.st_mode)}
core = run + "/herdr-core"
strict = [st(p) for p in sorted(glob.glob(core + "/*"))]
info_paths = [home + "/.config/herdr-rea", home + "/.local/share/keyrings"] + sorted(glob.glob(home + "/.local/share/keyrings/*"))
info = [st(p) for p in info_paths if os.path.lexists(p)]
def names(d): return sorted(os.listdir(d)) if os.path.isdir(d) else None
# S19 review: the person's shell history (size and mtime only, never its content). A test shell that
# runs with the person's HOME and saves its history there changes it; so does the person's own shell.
def hist(p):
    if not os.path.lexists(p): return {"path": p, "exists": False}
    s = os.lstat(p)
    return {"path": p, "size": s.st_size, "mtime_ns": s.st_mtime_ns}
print(json.dumps({"strict": strict, "person_core_runtime": names(core),
                  "person_core_state": names(home + "/.local/state/herdr-core"), "info": info,
                  "shell_history": [hist(home + "/.bash_history")]}, sort_keys=True))
PY
}

write_dbus_conf() {
  cat > "$D/dbus.conf" <<CONF
<!DOCTYPE busconfig PUBLIC "-//freedesktop//DTD D-Bus Bus Configuration 1.0//EN"
 "http://www.freedesktop.org/standards/dbus/1.0/busconfig.dtd">
<busconfig>
  <!-- HERDR REA M08: a private session bus whose socket lives in the device runtime folder. -->
  <type>session</type>
  <keep_umask/>
  <listen>unix:dir=$R</listen>
  <auth>EXTERNAL</auth>
  <policy context="default">
    <allow send_destination="*" eavesdrop="true"/>
    <allow eavesdrop="true"/>
    <allow own="*"/>
  </policy>
</busconfig>
CONF
}

hub_stop_quiet() {  # needs enter_device <run> hub
  local H=$D/hub
  if [[ -f $H/gw.pid ]]; then
    local p; p=$(cat "$H/gw.pid")
    if [[ -n $p ]] && kill -0 "$p" 2>/dev/null && grep -qzxF "XDG_RUNTIME_DIR=$R" "/proc/$p/environ" 2>/dev/null; then
      end_pids "$p"
    fi
    rm -f "$H/gw.pid"
  fi
}

core_stop() {  # needs enter_device
  local out rc=0 i
  if [[ -S $R/herdr-core/$SESSION.sock ]]; then
    out=$(timeout 30 hc server stop --json 2>&1) || rc=$?
  else
    out='{"stopped":false,"note":"no core socket"}'
  fi
  for i in $(seq 50); do [[ -z $(core_pids) ]] && break; sleep 0.1; done
  local left; left=$(core_pids | tr '\n' ' ')
  # shellcheck disable=SC2086
  [[ -n ${left// } ]] && end_pids $left
  local remain; remain=$(core_pids | tr '\n' ' ')
  printf '{"session":"%s","hc_server_stop":%s,"hc_rc":%d,"leftovers_ended":"%s","remaining":"%s"}\n' \
    "$SESSION" "$(printf '%s' "$out" | python3 -I -c 'import json,sys; t=sys.stdin.read().strip()
try: json.loads(t); print(t)
except Exception: print(json.dumps(t))')" "$rc" "${left% }" "${remain% }"
  [[ -z ${remain// } ]]
}

cmd=${1:-}
case "$cmd" in
  env)
    enter_device "${2-}" "${3-}"
    keys=(HC_SESSION HERDR_APP_HOME XDG_CONFIG_HOME XDG_DATA_HOME XDG_STATE_HOME XDG_CACHE_HOME XDG_RUNTIME_DIR M08_RUN M08_DEV M08_DEVICE_DIR PATH)
    unsets=(HC_SOCKET HC_TERMINAL_ID HC_TERMINAL_SOCKET HC_RUNTIME DBUS_SESSION_BUS_ADDRESS DISPLAY WAYLAND_DISPLAY XAUTHORITY SSH_AUTH_SOCK GNOME_KEYRING_CONTROL)
    if [[ ${4:-} == --json ]]; then
      python3 -I -c 'import json, os, sys
keys, unsets = sys.argv[1].split(), sys.argv[2].split()
print(json.dumps({"env": {k: os.environ[k] for k in keys}, "unset": unsets, "unset_prefixes": ["CLAUDE", "CODEX_", "HC_"],
                  "hc": os.environ["M08_DEVICE_DIR"] + "/bin/hc"}))' "${keys[*]}" "${unsets[*]}"
    else
      printf 'unset %s\n' "${unsets[*]}"
      printf 'for __v in $(compgen -e); do case "$__v" in CLAUDE*|CODEX_*|HC_*) unset "$__v";; esac; done; unset __v\n'
      for k in "${keys[@]}"; do printf 'export %s=%q\n' "$k" "${!k}"; done
    fi
    ;;
  exec)
    enter_device "${2-}" "${3-}"; shift 3
    (( $# )) || die "exec needs a command"
    exec "$@"
    ;;
  hc)
    enter_device "${2-}" "${3-}"; shift 3
    exec "$D/bin/hc" "$@"
    ;;
  core-start)
    enter_device "${2-}" "${3-}"
    timeout 30 hc server start --json
    verify_live
    ;;
  core-stop)
    enter_device "${2-}" "${3-}"
    core_stop
    ;;
  core-status)
    enter_device "${2-}" "${3-}"
    [[ -S $R/herdr-core/$SESSION.sock ]] || { echo '{"running":false}'; exit 1; }
    exec timeout 10 hc server status --json
    ;;
  verify)
    enter_device "${2-}" "${3-}"
    verify_live
    ;;
  ps)
    enter_device "${2-}" "${3-}"
    for p in $(other_device_pids); do
      c=$(cat "/proc/$p/cmdline" 2>/dev/null | tr '\0' ' ') || true
      [[ -n $c ]] && printf '%s %s\n' "$p" "$c"
    done
    exit 0
    ;;
  keyring)
    enter_device "${2-}" "${3-}"; shift 3
    (( $# )) || die "keyring needs a command"
    command -v dbus-run-session >/dev/null && command -v gnome-keyring-daemon >/dev/null || die "dbus-run-session and gnome-keyring-daemon are required"
    write_dbus_conf
    exec dbus-run-session --config-file="$D/dbus.conf" -- "$BASH" "$SELF" __keyring-inner "$@"
    ;;
  __keyring-inner)
    shift
    guard_session "${HC_SESSION-}"
    R=${XDG_RUNTIME_DIR:?}; D=${M08_DEVICE_DIR:?}
    [[ $R == "$D" && ${DBUS_SESSION_BUS_ADDRESS-} == *"path=$R/dbus-"* ]] || die "not inside the device's private session bus (${DBUS_SESSION_BUS_ADDRESS-unset})"
    mkdir -p "$XDG_DATA_HOME/keyrings"; chmod 700 "$XDG_DATA_HOME/keyrings"
    printf '%s' "${M08_KEYRING_PASSWORD:-rea-m08-sandbox}" | gnome-keyring-daemon --foreground --unlock --components=secrets > "$D/keyring.env" 2> "$D/keyring.log" &
    kpid=$!
    trap 'kill "$kpid" 2>/dev/null || true; wait "$kpid" 2>/dev/null || true' EXIT
    ready=0
    for _ in $(seq 100); do
      if dbus-send --session --print-reply --dest=org.freedesktop.DBus /org/freedesktop/DBus \
           org.freedesktop.DBus.NameHasOwner string:org.freedesktop.secrets 2>/dev/null | grep -q 'boolean true'; then ready=1; break; fi
      kill -0 "$kpid" 2>/dev/null || break
      sleep 0.05
    done
    (( ready )) || { cat "$D/keyring.log" >&2; die "gnome-keyring-daemon did not take org.freedesktop.secrets"; }
    ctl=$(sed -n 's/^GNOME_KEYRING_CONTROL=//p' "$D/keyring.env" | head -1)
    [[ -n $ctl ]] && export GNOME_KEYRING_CONTROL=$ctl
    export M08_KEYRING_PID=$kpid
    set +e; "$@"; rc=$?; set -e
    exit "$rc"
    ;;
  hub-start)
    run=${2-}; port=${3-}
    [[ $port =~ ^[0-9]+$ ]] && (( port >= 1024 && port <= 65535 )) || die "port must be 1024-65535"
    enter_device "$run" hub
    BIN=${REA_GW_BIN:-$ROOT/gateway/target/debug/herdr-rea-gateway}
    [[ -x $BIN ]] || die "no Hub binary at $BIN (set REA_GW_BIN)"
    # Fresh means fresh: the old Hub, its core session and its folder go first.
    hub_stop_quiet; core_stop >/dev/null || true
    rm -rf "$D"; enter_device "$run" hub
    H=$D/hub; mkdir -p "$H/data" "$H/ws"; chmod 700 "$H" "$H/data"
    ws=${4:-$H/ws}
    {
      echo '#!/usr/bin/env bash'
      echo '# Written by scripts/m08-sandbox.sh hub-start: the Hub on its sandbox device (data kept on restart).'
      echo 'set -euo pipefail'
      printf 'cd %q\n' "$ROOT"
      printf 'eval "$(M08_SANDBOX_ROOT=%q REA_CORE=%q bash %q env %q hub)"\n' "$SB" "$CORE_REAL" "$SELF" "$run"
      printf 'export REA_GW_BIND=127.0.0.1:%s REA_GW_DATA=%q REA_GW_HC=%q REA_GW_CORE_SESSION=%q REA_GW_ROOTS=%q\n' \
        "$port" "$H/data" "$D/bin/hc" "$SESSION" "$ws${REA_EXTRA_ROOTS:+,$REA_EXTRA_ROOTS}"
      printf 'export REA_GW_COOKIE_SECURE=%q REA_GW_LOG=%q\n' "${REA_GW_COOKIE_SECURE:-0}" "${REA_GW_LOG:-info}"
      for v in $(compgen -e); do
        case "$v" in REA_GW_BIND|REA_GW_DATA|REA_GW_HC|REA_GW_CORE_SESSION|REA_GW_ROOTS|REA_GW_COOKIE_SECURE|REA_GW_LOG|REA_GW_BIN) ;;
          REA_GW_*) printf 'export %s=%q\n' "$v" "${!v}" ;; esac
      done
      if [[ ${M08_SCOPE:-1} != 0 ]] && env -u DBUS_SESSION_BUS_ADDRESS XDG_RUNTIME_DIR="$UID_RUN" timeout 10 systemd-run --user --scope --quiet true 2>/dev/null; then
        printf 'nohup env -u DBUS_SESSION_BUS_ADDRESS XDG_RUNTIME_DIR=%q systemd-run --user --scope --quiet -p CPUQuota=200%% -p MemoryMax=2G -- env XDG_RUNTIME_DIR=%q %q >> %q 2>&1 &\n' \
          "$UID_RUN" "$R" "$BIN" "$H/gateway.log"
      else
        printf 'nohup %q >> %q 2>&1 &\n' "$BIN" "$H/gateway.log"
      fi
      printf 'echo $! > %q\n' "$H/gw.pid"
      printf 'for _ in $(seq 100); do curl -fsS http://127.0.0.1:%s/api/v1/health >/dev/null 2>&1 && exit 0; sleep 0.1; done\n' "$port"
      echo 'echo "the Hub did not answer /api/v1/health in 10 s" >&2; exit 1'
    } > "$H/launch.sh"
    bash "$H/launch.sh"
    verify_live >/dev/null || { verify_live >&2 || true; die "the Hub's sockets are not confined; stop it with hub-stop"; }
    printf '{"hub":"http://127.0.0.1:%s","session":"%s","data":"%s","setup_token_file":"%s","workspace":"%s","log":"%s"}\n' \
      "$port" "$SESSION" "$H/data" "$H/data/setup-token" "$ws" "$H/gateway.log"
    ;;
  hub-restart)
    enter_device "${2-}" hub
    [[ -f $D/hub/launch.sh ]] || die "no Hub in run ${2-}"
    hub_stop_quiet
    bash "$D/hub/launch.sh"
    verify_live >/dev/null || die "the Hub's sockets are not confined"
    ;;
  hub-stop)
    enter_device "${2-}" hub
    hub_stop_quiet
    core_stop
    ;;
  ca-init)
    run=${2-}; check_names "$run" x
    SB=$(sandbox_root); C=$SB/$run/ca; mkdir -p "$C"; chmod 700 "$C"
    command -v openssl >/dev/null || die "openssl is required"
    # Caddy is not installed on this host: this is the same shape as Caddy's `tls internal`
    # (a local root plus a short-lived leaf for 127.0.0.1/localhost), made with openssl.
    openssl ecparam -name prime256v1 -genkey -noout -out "$C/ca.key" 2>/dev/null
    openssl req -x509 -new -key "$C/ca.key" -sha256 -days 7 -subj "/CN=HERDR REA M08 sandbox CA $run" \
      -addext 'basicConstraints=critical,CA:TRUE' -addext 'keyUsage=critical,keyCertSign,cRLSign' -out "$C/ca.pem" 2>/dev/null
    openssl ecparam -name prime256v1 -genkey -noout -out "$C/leaf.key" 2>/dev/null
    openssl req -new -key "$C/leaf.key" -subj '/CN=localhost' -out "$C/leaf.csr" 2>/dev/null
    printf 'subjectAltName=DNS:localhost,IP:127.0.0.1,IP:::1\nextendedKeyUsage=serverAuth\nbasicConstraints=CA:FALSE\nkeyUsage=critical,digitalSignature\n' > "$C/leaf.ext"
    openssl x509 -req -in "$C/leaf.csr" -CA "$C/ca.pem" -CAkey "$C/ca.key" -CAcreateserial -days 2 -sha256 \
      -extfile "$C/leaf.ext" -out "$C/leaf.pem" 2>/dev/null
    cat "$C/leaf.pem" "$C/ca.pem" > "$C/chain.pem"
    chmod 600 "$C"/*.key
    openssl verify -CAfile "$C/ca.pem" "$C/leaf.pem" >/dev/null || die "the leaf does not verify against the CA"
    printf '{"ca":"%s","cert":"%s","key":"%s","chain":"%s","spki_sha256":"%s"}\n' "$C/ca.pem" "$C/leaf.pem" "$C/leaf.key" "$C/chain.pem" \
      "$(openssl x509 -in "$C/leaf.pem" -pubkey -noout | openssl pkey -pubin -outform DER 2>/dev/null | openssl dgst -sha256 -binary | base64)"
    ;;
  scope)
    cpu=${2-}; mem=${3-}; shift 3 || die "scope <cpu%> <mem> <cmd...>"
    [[ $cpu =~ ^[0-9]+%$ && $mem =~ ^[0-9]+[KMG]$ ]] || die "scope <cpu%> <mem> <cmd...> (like 200% 3G)"
    (( $# )) || die "scope needs a command"
    inner=(env)
    if [[ -n ${XDG_RUNTIME_DIR:-} ]]; then inner+=("XDG_RUNTIME_DIR=$XDG_RUNTIME_DIR"); else inner+=(-u XDG_RUNTIME_DIR); fi
    [[ -n ${DBUS_SESSION_BUS_ADDRESS:-} ]] && inner+=("DBUS_SESSION_BUS_ADDRESS=$DBUS_SESSION_BUS_ADDRESS")
    exec env -u DBUS_SESSION_BUS_ADDRESS XDG_RUNTIME_DIR="$UID_RUN" systemd-run --user --scope --quiet \
      -p CPUQuota="$cpu" -p MemoryMax="$mem" -- "${inner[@]}" "$@"
    ;;
  snapshot) snapshot ;;
  __guard-session) guard_session "${2-}"; echo ok ;;
  destroy)
    run=${2-}; check_names "$run" x
    SB=$(sandbox_root)
    [[ -d $SB/$run ]] || { echo "nothing to destroy"; exit 0; }
    for dd in "$SB/$run"/*/; do
      dev=$(basename "$dd"); [[ $dev =~ ^[a-z0-9]{1,8}$ && -d $dd/state ]] || continue
      ( enter_device "$run" "$dev"; [[ $dev == hub ]] && hub_stop_quiet; core_stop >/dev/null || true
        left=$(other_device_pids | tr '\n' ' '); [[ -n ${left// } ]] && { note "ending leftover processes of $dev: $left"; end_pids $left; } || true )
    done
    real=$(realpath -e "$SB/$run"); [[ $real == "$SB"/?* ]] || die "refusing to delete $real"
    rm -rf "$real"; echo "destroyed $run"
    ;;
  self-test)
    run=${2:-st}; check_names "$run" d1
    exec bash "$ROOT/scripts/m08/sandbox-selftest.sh" "$run"
    ;;
  keyring-test)
    run=${2:-kr}; check_names "$run" d1
    exec bash "$ROOT/scripts/m08/keyring-selftest.sh" "$run"
    ;;
  gui-help)
    cat <<'HELP'
Desktop in a sandbox device (S9 runs it; this script does not start the GUI):

  1. Start the device core first, so the core's state is the device's:
       scripts/m08-sandbox.sh core-start <run> <dev>
  2. Start the app through scripts/m06-gui.sh inside the device environment:
       scripts/m08-sandbox.sh exec <run> <dev> bash scripts/m06-gui.sh start <run>-<dev> x11 1280x800
     m06-gui.sh keeps HC_SESSION (it only sets it when unset) and XDG_RUNTIME_DIR from this
     environment, so the app attaches to the device core (same session, same runtime folder).
     It sets its own HERDR_APP_HOME and XDG_CONFIG/DATA/STATE/CACHE under .tools/gui/<run>-<dev>/:
     the app home (and so <app home>/connector/) is .tools/gui/<run>-<dev>/home, not the device's
     home. Pass that home to the connector (--home) or extend m06-gui.sh with an override.
     Wayland: `... start <run>-<dev> wayland 1280x800` puts the Weston socket in the device runtime
     folder. X11: the display socket is /tmp/.X11-unix/X<n> as in M06 (pick an unused number);
     `verify` lists it under "x11_display" (allowed only when its owner is the device's Xvfb).
  3. Drive it:   scripts/m08-sandbox.sh exec <run> <dev> bash scripts/m06-gui.sh do <run>-<dev> ls
     Stop it:    scripts/m08-sandbox.sh exec <run> <dev> bash scripts/m06-gui.sh stop <run>-<dev>
                 scripts/m08-sandbox.sh core-stop <run> <dev>
  The connector goes beside the app in .tools/run/herdr-rea/ (APP=... for another build); run its
  daemon with `scripts/m08-sandbox.sh keyring <run> <dev> <connector> run --home <app home>
  --session rea-m08-<run>-<dev>` so its Secret Service is the device's private keyring.
  The GPUI build and the headless desktop are heavy: run them alone through scripts/heavy.sh.
HELP
    ;;
  *) awk 'NR > 1 && /^set -euo/ { exit } NR > 1' "$SELF"; exit 2 ;;
esac
