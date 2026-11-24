#!/usr/bin/env bash
# HERDR REA M06: run the real Linux app headless (Xvfb for X11, Weston headless for
# Wayland) with an isolated home, XDG folders and herdr-core session. Never uses the
# person's display, default core session, ~/.config or ~/.ssh.
#
#   bash scripts/m06-gui.sh start <run> x11|wayland <W>x<H> [scale] [display-number]
#   bash scripts/m06-gui.sh do    <run> <herdr-app client args...>   (do / ls / status / shot)
#   bash scripts/m06-gui.sh grab  <run> <file.png>                   (display-level capture, X11)
#   bash scripts/m06-gui.sh stop  <run>                              (window only; core keeps running)
#   bash scripts/m06-gui.sh core  <run> <hc args...>                 (the run's own core session)
#
# APP defaults to .tools/run/herdr-rea/herdr-rea (bundled core in core/ beside it).
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$PWD
APP=${APP:-$ROOT/.tools/run/herdr-rea/herdr-rea}
run=${2:?run name}; [[ $run =~ ^[a-z0-9-]+$ ]] || { echo "bad run name" >&2; exit 2; }
D=$ROOT/.tools/gui/$run
mkdir -p "$D"

app_env() {
  # Nothing inherited from a coding-agent session that runs this harness (as M04 did).
  for v in $(env | sed -n 's/^\(CLAUDE[A-Z_]*\|CLAUDECODE[A-Z_]*\|HC_TERMINAL_ID\|CODEX_[A-Z_]*\)=.*/\1/p'); do unset "$v"; done
  export HERDR_APP_HOME=$D/home
  export XDG_CONFIG_HOME=$D/xdg/config XDG_DATA_HOME=$D/xdg/data XDG_STATE_HOME=$D/xdg/state XDG_CACHE_HOME=$D/xdg/cache
  export HC_SESSION=${HC_SESSION:-rea-m06-$run}
  # Optional: the isolated ssh wrapper (scripts/m06-ssh-fixture.sh) ahead of /usr/bin/ssh.
  if [[ ${REA_SSH_FIXTURE:-} == 1 ]]; then export PATH="$ROOT/.tools/ssh-test/bin:$PATH"; fi
  # Keep the person's ~/.local/bin hc (official Herdr's core) out of this run's PATH.
  PATH=$(printf '%s' "$PATH" | tr ':' '\n' | grep -vx "$HOME/.local/bin" | paste -sd: -)
  export PATH
  mkdir -p "$HERDR_APP_HOME" "$XDG_CONFIG_HOME" "$XDG_DATA_HOME" "$XDG_STATE_HOME" "$XDG_CACHE_HOME"
  [[ -f $D/display.env ]] && source "$D/display.env"
  return 0
}

case "${1:-}" in
  start)
    kind=$3; size=$4; scale=${5:-1}; num=${6:-191}
    W=${size%x*}; H=${size#*x}
    : > "$D/display.env"
    if [[ $kind == x11 ]]; then
      [[ -e /tmp/.X11-unix/X$num ]] && { echo "display :$num in use" >&2; exit 2; }
      dpi=$(python3 -c 'import sys; print(round(96 * float(sys.argv[1])))' "$scale")
      Xvfb ":$num" -screen 0 "${W}x${H}x24" -dpi "$dpi" -nolisten tcp -noreset > "$D/xvfb.log" 2>&1 &
      echo $! > "$D/server.pid"
      for _ in $(seq 50); do [[ -e /tmp/.X11-unix/X$num ]] && break; sleep 0.1; done
      printf 'export DISPLAY=:%s\nunset WAYLAND_DISPLAY\nexport GDK_BACKEND=x11\n' "$num" > "$D/display.env"
      # GPUI reads the X resource database for the scale factor (as desktops set it).
      printf 'Xft.dpi: %s\n' "$dpi" | DISPLAY=:$num xrdb -merge 2>/dev/null || true
    else
      sock=rea-m06-$run
      export XDG_RUNTIME_DIR=${XDG_RUNTIME_DIR:-/run/user/$(id -u)}
      # Weston's headless backend offers no wl_seat, which GPUI requires, so Weston runs
      # with its X11 backend inside a private Xvfb: the X pointer/keyboard become a real
      # wl_seat. The app itself gets only WAYLAND_DISPLAY (no DISPLAY): a pure Wayland client.
      [[ -e /tmp/.X11-unix/X$num ]] && { echo "display :$num in use" >&2; exit 2; }
      Xvfb ":$num" -screen 0 "$((W * ${scale%.*}))x$((H * ${scale%.*}))x24" -nolisten tcp -noreset > "$D/xvfb.log" 2>&1 &
      echo $! > "$D/xvfb.pid"
      for _ in $(seq 50); do [[ -e /tmp/.X11-unix/X$num ]] && break; sleep 0.1; done
      DISPLAY=:$num weston --backend=x11 --renderer=pixman --width="$W" --height="$H" --scale="$scale" \
        --socket="$sock" --shell=desktop --idle-time=0 > "$D/weston.log" 2>&1 &
      echo $! > "$D/server.pid"
      printf 'export REA_GRAB_DISPLAY=:%s\n' "$num" > "$D/grab.env"
      for _ in $(seq 50); do [[ -S $XDG_RUNTIME_DIR/$sock ]] && break; sleep 0.1; done
      printf 'export WAYLAND_DISPLAY=%s\nunset DISPLAY\n' "$sock" > "$D/display.env"
    fi
    app_env
    start=$(date +%s.%N)
    RUST_LOG=${RUST_LOG:-info} "$APP" > "$D/app.log" 2>&1 &
    echo $! > "$D/app.pid"
    # Ready when the control socket answers.
    for _ in $(seq 300); do "$APP" status > "$D/status.json" 2>/dev/null && break; sleep 0.1; done
    end=$(date +%s.%N)
    printf 'startup_to_control_socket_s=%s\n' "$(python3 -c "print(round($end-$start,2))")" | tee "$D/startup.txt"
    ;;
  reopen)
    # The window again, on the run's existing display, home and core session.
    app_env
    RUST_LOG=${RUST_LOG:-info} "$APP" >> "$D/app.log" 2>&1 &
    echo $! > "$D/app.pid"
    for _ in $(seq 300); do "$APP" status > "$D/status.json" 2>/dev/null && break; sleep 0.1; done
    ;;
  crash) kill -KILL "$(cat "$D/app.pid")" ;;
  do) shift 2; app_env; exec "$APP" "$@" ;;
  core) shift 2; app_env; exec "$(dirname "$APP")/core/hc" "$@" ;;
  grab)
    app_env; out=$3
    # X11 runs: the app's display. Wayland runs: the Xvfb that shows Weston's output.
    [[ -f $D/grab.env ]] && source "$D/grab.env" && DISPLAY=$REA_GRAB_DISPLAY
    [[ -n ${DISPLAY:-} ]] || { echo "no display to grab" >&2; exit 2; }
    DISPLAY=$DISPLAY xwd -root -silent | convert xwd:- "$out"
    ;;
  stop)
    [[ -f $D/app.pid ]] && kill "$(cat "$D/app.pid")" 2>/dev/null || true
    sleep 1
    [[ -f $D/server.pid ]] && kill "$(cat "$D/server.pid")" 2>/dev/null || true
    [[ -f $D/xvfb.pid ]] && kill "$(cat "$D/xvfb.pid")" 2>/dev/null || true
    rm -f "$D/app.pid" "$D/server.pid" "$D/xvfb.pid"
    ;;
  *) sed -n 2,11p "$0"; exit 2 ;;
esac
