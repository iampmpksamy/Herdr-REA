#!/usr/bin/env bash
# HERDR REA M07: run the web gateway against the vendored herdr-core in an isolated sandbox
# (own data folder, core session, XDG state, workspace). Never the person's core or home.
#   bash scripts/m07-gateway-run.sh start <name> <port> [workspace-dir]   (fresh: removes <name>'s sandbox)
#   bash scripts/m07-gateway-run.sh stop  <name>
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
name=${2:?name}; [[ $name =~ ^[a-z0-9-]+$ ]] || { echo "bad name" >&2; exit 2; }
S=$ROOT/.tools/m07/$name
CORE=${REA_CORE:-$ROOT/.tools/vendor-core-linux/0.1.22/herdr-core}
BIN=${REA_GW_BIN:-$ROOT/gateway/target/debug/herdr-rea-gateway}
case "${1:-}" in
  restart-gateway)
    # The gateway again on the same sandbox: data, sessions and the core session are kept.
    [[ -f $S/launch.sh ]] || { echo "no sandbox $name" >&2; exit 2; }
    bash "$S/launch.sh"
    ;;
  start)
    port=${3:?port}
    # Fresh means fresh: the old gateway and its core session (and its terminals) go first.
    [[ -f $S/gw.pid ]] && kill "$(cat "$S/gw.pid")" 2>/dev/null || true
    [[ -d $S/state ]] && XDG_STATE_HOME=$S/state HC_SESSION=rea-m07-$name "$CORE" server stop >/dev/null 2>&1 || true
    rm -rf "$S"; mkdir -p "$S/state" "$S/ws"
    ws=${4:-$S/ws}
    # The core binary is called as `hc`: a private bin folder with that name.
    mkdir -p "$S/bin"; ln -sf "$CORE" "$S/bin/hc"; ln -sf "$CORE" "$S/bin/herdr-core"
    for v in $(env | sed -n 's/^\(CLAUDE[A-Z_]*\|CLAUDECODE[A-Z_]*\|HC_TERMINAL_ID\|HC_SOCKET\|CODEX_[A-Z_]*\)=.*/\1/p'); do unset "$v"; done
    # REA_SSH_FIXTURE=1: the isolated ssh wrapper (scripts/m06-ssh-fixture.sh), never ~/.ssh.
    extra=""; [[ ${REA_SSH_FIXTURE:-} == 1 ]] && extra="$ROOT/.tools/ssh-test/bin:"
    cat > "$S/launch.sh" <<LAUNCH
cd "$ROOT"
PATH="$S/bin:$extra$(printf '%s' "$PATH" | tr ':' '\n' | grep -vx "$HOME/.local/bin" | paste -sd: -)" \\
HISTFILE= XDG_STATE_HOME=$S/state XDG_CONFIG_HOME=$S/config XDG_DATA_HOME=$S/xdg-data \\
REA_GW_BIND=127.0.0.1:$port REA_GW_DATA=$S/data REA_GW_HC=$S/bin/hc REA_GW_CORE_SESSION=rea-m07-$name \\
REA_GW_ROOTS=$ws${REA_EXTRA_ROOTS:+,$REA_EXTRA_ROOTS} REA_GW_COOKIE_SECURE=0 REA_GW_WEB=${REA_GW_WEB:-} REA_GW_LOG=${REA_GW_LOG:-info} \\
  nohup "$BIN" >> "$S/gateway.log" 2>&1 &
echo \$! > "$S/gw.pid"
for _ in \$(seq 100); do curl -fsS "http://127.0.0.1:$port/api/v1/health" >/dev/null 2>&1 && break; sleep 0.1; done
LAUNCH
    bash "$S/launch.sh"
    echo "gateway $name on http://127.0.0.1:$port  token-file=$S/data/setup-token  workspace=$ws"
    ;;
  stop)
    [[ -f $S/gw.pid ]] && kill "$(cat "$S/gw.pid")" 2>/dev/null || true
    sleep 0.5
    XDG_STATE_HOME=$S/state HC_SESSION=rea-m07-$name "$CORE" server stop >/dev/null 2>&1 || true
    echo "stopped $name (gateway and its core session)"
    ;;
  *) sed -n 2,6p "$0"; exit 2 ;;
esac
