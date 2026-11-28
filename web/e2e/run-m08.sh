#!/usr/bin/env bash
# HERDR REA M08 (S16): run the web's browser tests against a sandbox Hub that is already up
# (scripts/m08-sandbox.sh hub-start <run> <port>, REA_GW_WEB=<repo>/web/dist/web/browser,
# REA_HUB_CONNECTORS=1). Run it through scripts/heavy.sh, alone, with one worker:
#   HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 3000 bash web/e2e/run-m08.sh <run> <port> [project] [spec...]
# Optional (each spec skips without it):
#   REA_PAIR_CONNECTOR=<connector binary>: m08-pair pairs it through scripts/m08/pair-cmd.sh
#     (or REA_PAIR_CMD=<script code name>);
#   REA_ANSWER_CONNECTOR=<connector built with --features test-adapters>: m08-answer pairs it and runs
#     the fake agent through scripts/m08/answer-cmd.sh (or REA_ANSWER_CMD=<script pair|agent|stop ...>);
#   REA_PREFS_CONNECTOR=<connector binary> (default: REA_PAIR_CONNECTOR): m08-prefs pairs a desktop
#     device through scripts/m08/prefs-cmd.sh and reads its settings.json (or REA_PREFS_CMD=<script>);
#   REA_FILES_CONNECTOR=<connector binary> (default: REA_PAIR_CONNECTOR): m08-files pairs a desktop
#     device with a sandbox shared folder through scripts/m08/files-cmd.sh (or REA_FILES_CMD=<script>);
#   REA_SSH_TARGET=<user@127.0.0.1:port> (and REA_SSH_FPR=<SHA256:...> to compare): m08-machines adds
#     that sshd fixture (scripts/m06-ssh-fixture.sh) through the Add SSH machine dialog, and the Hub's
#     ssh writes the confirmed key to the first UserKnownHostsFile `ssh -G` names. OpenSSH finds ~
#     through the passwd entry, not $HOME, so this script proves the Hub is safe first: the process in
#     <run>'s gw.pid must be the one listening on 127.0.0.1:<port> (the Hub the specs talk to), and its
#     own PATH must lead to an ssh under <repo>/.tools/m08 whose known_hosts files for REA_SSH_TARGET
#     (`ssh -G` of that user, host and port) all lie there (scripts/m08/s13-machines-e2e.sh `web` and
#     `wrapper` make one). Otherwise it refuses to run (exit 2); the spec itself skips unless this
#     check passed (REA_SSH_ISOLATED=1). REA_SSH_CHECK_ONLY=1 runs this check alone (exit 0 or 2).
# Start the sandbox Hub with SHELL=<repo>/scripts/m08/neutral-shell.sh so no shell files of the person
# are read, and with REA_GW_GIT_WRITE=@hub (S14 narrowing: Git is read-only on the Hub's own machine
# otherwise, and workspace.spec commits there). Default specs: m08-sync m08-lease m08-inbox m08-answer m08-pair m08-prefs m08-files m08-machines m08-mobile m08-security workspace.
set -euo pipefail
cd "$(dirname "$0")/.."
ROOT=$(cd .. && pwd)
run=${1:?run}; port=${2:?port}; project=${3:-chrome}; shift 3 || shift $#
SB=${M08_SANDBOX_ROOT:-$ROOT/.tools/m08/sb}
H=$SB/$run/hub/hub
[[ -f $H/data/setup-token || -f $H/data/gateway.db ]] || { echo "no sandbox Hub at $H" >&2; exit 2; }
export REA_BASE=http://127.0.0.1:$port
export REA_SETUP_TOKEN_FILE=$H/data/setup-token
export REA_WORKSPACE=$H/ws
export REA_SHOTS=${REA_SHOTS:-$ROOT/docs/evidence/m08/shots}
export REA_PW_JSON=${REA_PW_JSON:-$ROOT/.tools/m08/s16/playwright-$project.json}
export M08_SANDBOX_ROOT=$SB REA_RUN=$run REA_PORT=$port
[[ -n ${REA_PAIR_CMD:-} || -z ${REA_PAIR_CONNECTOR:-} ]] || export REA_PAIR_CMD=$ROOT/scripts/m08/pair-cmd.sh
[[ -n ${REA_ANSWER_CMD:-} || -z ${REA_ANSWER_CONNECTOR:-} ]] || export REA_ANSWER_CMD=$ROOT/scripts/m08/answer-cmd.sh
[[ -n ${REA_PREFS_CMD:-} || -z ${REA_PREFS_CONNECTOR:-${REA_PAIR_CONNECTOR:-}} ]] || export REA_PREFS_CMD=$ROOT/scripts/m08/prefs-cmd.sh
[[ -n ${REA_FILES_CMD:-} || -z ${REA_FILES_CONNECTOR:-${REA_PAIR_CONNECTOR:-}} ]] || export REA_FILES_CMD=$ROOT/scripts/m08/files-cmd.sh
# S13 review: never a Hub whose ssh would write to the person's own ~/.ssh/known_hosts.
# Round 2: the process checked is the one that listens on 127.0.0.1:$port (the Hub the specs use).
listens_on() {  # listens_on <pid> <port>: <pid> holds the LISTEN socket on 127.0.0.1:<port>
  local pid=$1 hex ino fd
  hex=$(printf '%04X' "$2")
  for ino in $(awk -v a="0100007F:$hex" 'NR > 1 && $2 == a && $4 == "0A" { print $10 }' /proc/net/tcp); do
    for fd in /proc/"$pid"/fd/*; do
      [[ $(readlink "$fd" 2>/dev/null) == "socket:[$ino]" ]] && return 0
    done
  done
  return 1
}
isolated_ssh() {
  local pid hpath d ssh= files f top user host tport
  top=$(realpath -e "$ROOT/.tools/m08") || { echo "no <repo>/.tools/m08"; return 1; }
  pid=$(cat "$H/gw.pid" 2>/dev/null) || { echo "no $H/gw.pid"; return 1; }
  [[ $pid =~ ^[0-9]+$ && -r /proc/$pid/environ ]] || { echo "the Hub (pid $pid) is not running"; return 1; }
  listens_on "$pid" "$port" || { echo "the Hub of run $run (pid $pid) is not the one listening on 127.0.0.1:$port"; return 1; }
  # REA_SSH_TARGET as the specs use it: [user@]host[:port].
  [[ ${REA_SSH_TARGET:-} =~ ^(([A-Za-z0-9._-]+)@)?([A-Za-z0-9._-]+)(:([0-9]{1,5}))?$ ]] || { echo "REA_SSH_TARGET is not [user@]host[:port]"; return 1; }
  user=${BASH_REMATCH[2]}; host=${BASH_REMATCH[3]}; tport=${BASH_REMATCH[5]:-22}
  hpath=$(tr '\0' '\n' < "/proc/$pid/environ" | sed -n 's/^PATH=//p' | head -1)
  IFS=: read -ra dirs <<< "$hpath"
  for d in "${dirs[@]}"; do
    if [[ -n $d && -f $d/ssh && -x $d/ssh ]]; then ssh=$d/ssh; break; fi
  done
  [[ -n $ssh ]] || { echo "no ssh on the Hub's PATH"; return 1; }
  ssh=$(realpath -e "$ssh") || return 1
  [[ $ssh == "$top"/* ]] || { echo "the Hub's ssh is $ssh, not an isolated wrapper under <repo>/.tools/m08"; return 1; }
  # Run only a wrapper that names its own config there (`ssh -F <config>`): never one that would read
  # the person's ~/.ssh/config.
  grep -Fq -- "-F \"$top/" "$ssh" || { echo "the Hub's ssh ($ssh) does not name its own config under <repo>/.tools/m08 (-F)"; return 1; }
  files=$("$ssh" -G -p "$tport" -- "${user:+$user@}$host" 2>/dev/null | sed -n 's/^userknownhostsfile //p')
  [[ -n $files ]] || { echo "the Hub's ssh names no UserKnownHostsFile"; return 1; }
  for f in $files; do
    [[ $(realpath -m "$f") == "$top"/* ]] || { echo "the Hub's ssh writes known_hosts to $f, outside <repo>/.tools/m08"; return 1; }
  done
}
unset REA_SSH_ISOLATED
if [[ -n ${REA_SSH_TARGET:-} ]]; then
  if why=$(isolated_ssh); then
    export REA_SSH_ISOLATED=1
  else
    echo "run-m08.sh: REFUSED: REA_SSH_TARGET is set but $why. Start the Hub with scripts/m08/s13-machines-e2e.sh web (or an isolated wrapper first on its PATH), or unset REA_SSH_TARGET." >&2
    exit 2
  fi
fi
[[ ${REA_SSH_CHECK_ONLY:-} != 1 ]] || { echo "run-m08.sh: the isolated-ssh check passed${REA_SSH_TARGET:+ for $REA_SSH_TARGET}"; exit 0; }
mkdir -p "$REA_SHOTS" "$(dirname "$REA_PW_JSON")"
specs=("$@")
[[ ${#specs[@]} -gt 0 ]] || specs=(m08-sync m08-lease m08-inbox m08-answer m08-pair m08-prefs m08-files m08-machines m08-mobile m08-security workspace)
exec npx playwright test -c e2e --project="$project" --workers=1 "${specs[@]}"
