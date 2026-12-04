#!/usr/bin/env bash
# Runs inside the disposable container (see m06-package-test.sh). Prints PASS/FAIL lines.
# HERDR REA M09: 0.8.0 package layout only (herdr-rea paths and product name); the outer script
# refuses OpTermix packages. For OpTermix use scripts/m09-s4-deb-upgrade.sh.
set -uo pipefail
export DEBIAN_FRONTEND=noninteractive
pass=0; fail=0
check() { local what=$1; shift; if "$@" >/tmp/check.out 2>&1; then echo "PASS  $what"; pass=$((pass+1)); else echo "FAIL  $what: $(tail -c 300 /tmp/check.out)"; fail=$((fail+1)); fi; }
deb=$(ls /dist/*.deb); tgz=$(ls /dist/*.tar.gz)
echo "== image: $(. /etc/os-release; echo "$PRETTY_NAME") $(uname -m)"
apt-get update -qq >/dev/null
# Test tools only (not package dependencies): a virtual display and a desktop-file checker.
apt-get install -y -qq xvfb desktop-file-utils procps file >/dev/null 2>&1
check "checksums match SHA256SUMS.txt" sh -c 'cd /dist && sha256sum -c SHA256SUMS.txt'
check "clean install resolves every declared dependency" apt-get install -y -qq "$deb"
dpkg -s herdr-rea | grep -E '^(Version|Status):'
check "launcher /usr/bin/herdr-rea -> /opt/herdr-rea/herdr-rea" test "$(readlink /usr/bin/herdr-rea)" = /opt/herdr-rea/herdr-rea
check "desktop entry is valid" desktop-file-validate /usr/share/applications/herdr-rea.desktop
check "icon installed in hicolor" sh -c 'ls /usr/share/icons/hicolor/*/apps/herdr-rea.png'
check "no maintainer scripts" sh -c '! ls /var/lib/dpkg/info/herdr-rea.{preinst,postinst,prerm,postrm} 2>/dev/null | grep -q .'
check "does not claim official Herdr paths" sh -c '! dpkg -L herdr-rea | grep -E "herdr-app|/usr/bin/hc$|/usr/bin/herdr-core$"'
check "real x86-64 ELF executables" sh -c 'file /opt/herdr-rea/herdr-rea /opt/herdr-rea/core/herdr-core | grep -c "ELF 64-bit LSB pie executable, x86-64" | grep -qx 2'
check "app version" sh -c '/usr/bin/herdr-rea --version | grep -q "(Herdr REA)"' # name-check: keep (0.8.0 --version suffix, 0.8.0-only test)
check "bundled core version" sh -c '/opt/herdr-rea/core/hc --version | grep -qx "hc 0.1.22"'
check "all shared libraries resolve" sh -c '! ldd /opt/herdr-rea/herdr-rea | grep -q "not found"'

useradd -m -s /bin/bash tester
as() { su - tester -c "export XDG_RUNTIME_DIR=/tmp/rt-tester; mkdir -p -m 700 \$XDG_RUNTIME_DIR; $*"; }
if [[ -e /official-core ]]; then
  # An "official" Herdr core for the same person, default session, started first.
  as "mkdir -p ~/.local/bin && cp /official-core ~/.local/bin/herdr-core && ln -sf herdr-core ~/.local/bin/hc && ~/.local/bin/hc server start >/dev/null && ~/.local/bin/hc run --bg --name official-job 'sleep infinity' >/dev/null"
  sleep 1
  official_before=$(as "~/.local/bin/hc server status --json" | tr -d '\n')
  official_pid=$(pgrep -u tester -f '.local/bin/herdr-core serve')
  echo "official core: pid $official_pid $(as '~/.local/bin/hc --version')"
fi
Xvfb :9 -screen 0 1920x1080x24 -nolisten tcp >/dev/null 2>&1 &
sleep 1
# First launch from the launcher on PATH, as the desktop entry does.
as "export DISPLAY=:9; export PATH=\$HOME/.local/bin:\$PATH; nohup /usr/bin/herdr-rea >/tmp/app.log 2>&1 &"
for _ in $(seq 100); do as "DISPLAY=:9 herdr-rea status" >/dev/null 2>&1 && break; sleep 0.2; done
check "app starts and answers on its control socket" as "DISPLAY=:9 herdr-rea status"
# The core's environment is read as its owner (the container drops CAP_SYS_PTRACE for root).
check "core in use is the bundled one, session herdr-rea" sh -c 'ps -u tester -o args= | grep -qx "/opt/herdr-rea/core/herdr-core serve" && su tester -c "tr \"\\0\" \"\\n\" < /proc/$(pgrep -u tester -f "^/opt/herdr-rea/core/herdr-core serve")/environ" | grep -qx HC_SESSION=herdr-rea'
check "home is ~/.config/herdr-rea" as "test -d ~/.config/herdr-rea/mods"
check "control socket is owner-only (0600)" as "test \"\$(stat -c %a ~/.config/herdr-rea/herdr-app.sock)\" = 600"
echo "     home mode $(as 'stat -c %a ~/.config/herdr-rea'), socket $(as 'stat -c %a ~/.config/herdr-rea/herdr-app.sock'), core runtime $(as 'stat -c %a $XDG_RUNTIME_DIR/herdr-core')"
check "core runtime directory is owner-only (0700)" as 'test "$(stat -c %a $XDG_RUNTIME_DIR/herdr-core)" = 700'
check "never reads or creates official Herdr's home" as "test ! -e ~/.config/herdr-app"
term=$(as "DISPLAY=:9 herdr-rea do space.new --name pkg --folder /tmp" | sed -n 's/.*"terminal": *"\([^"]*\)".*/\1/p')
sleep 1.5
# HC_SESSION names REA's session: without it hc addresses the default (official) one.
as "HC_SESSION=herdr-rea /opt/herdr-rea/core/hc send $term 'echo PKG_\$((40+2)) \$(command -v hc)'" >/dev/null 2>&1
sleep 1.5
check "terminal runs commands (bundled core session)" sh -c "su - tester -c 'XDG_RUNTIME_DIR=/tmp/rt-tester HC_SESSION=herdr-rea /opt/herdr-rea/core/hc read $term' | grep -q PKG_42"
as "DISPLAY=:9 herdr-rea shot /tmp/pkg-shot.png" >/dev/null 2>&1 && cp /tmp/pkg-shot.png /out/installed-deb-first-launch.png 2>/dev/null || true
if [[ -e /official-core ]]; then
  check "official core untouched (same pid, its job still running)" sh -c "pgrep -u tester -f '.local/bin/herdr-core serve' | grep -qx $official_pid && su - tester -c 'XDG_RUNTIME_DIR=/tmp/rt-tester ~/.local/bin/hc ls --json' | grep -q official-job"
  check "the two cores use separate sessions" sh -c 'ls /tmp/rt-tester/herdr-core/ | grep -q "^default.sock$" && ls /tmp/rt-tester/herdr-core/ | grep -q "^herdr-rea.sock$"'
fi
echo "     settings before reinstall: $(as 'ls ~/.config/herdr-rea | wc -l') entries"
check "reinstall" apt-get install -y -qq --reinstall "$deb"
if [[ -e /up ]]; then
  check "upgrade to $(basename /up/*.deb)" apt-get install -y -qq /up/*.deb
  dpkg -s herdr-rea | grep -E '^Version:'
  check "upgraded app version" sh -c '/usr/bin/herdr-rea --version | grep -q "$(dpkg-query -W -f="\${Version}" herdr-rea)"'
fi
pgrep -u tester -f '^/opt/herdr-rea/core/herdr-core serve' > /tmp/core.pid
check "uninstall" apt-get remove -y -qq herdr-rea
check "program files removed" sh -c 'test ! -e /opt/herdr-rea && test ! -e /usr/bin/herdr-rea && test ! -e /usr/share/applications/herdr-rea.desktop'
check "user settings kept after uninstall" as "test -f ~/.config/herdr-rea/settings.json"
check "uninstall did not end the running core or its terminals" sh -c 'kill -0 $(cat /tmp/core.pid)'
if [[ -e /official-core ]]; then
  check "official core still untouched after uninstall" sh -c "pgrep -u tester -f '.local/bin/herdr-core serve' | grep -qx $official_pid"
fi
# Portable archive, extracted by the person into their home and run from there.
pkill -u tester -f 'herdr-rea' >/dev/null 2>&1 || true
as "XDG_RUNTIME_DIR=/tmp/rt-tester HC_SESSION=herdr-rea /proc/$(cat /tmp/core.pid)/exe server stop" >/dev/null 2>&1 || true
apt-get install -y -qq python3 libglib2.0-bin xdg-utils libvulkan1 libwayland-client0 libxkbcommon-x11-0 >/dev/null 2>&1
as "mkdir -p ~/apps && tar -xzf $tgz -C ~/apps"
check "portable archive has the app and its core" as "test -x ~/apps/*/herdr-rea && test -x ~/apps/*/core/hc"
as "export DISPLAY=:9 HERDR_APP_HOME=\$HOME/portable-home; nohup ~/apps/*/herdr-rea >/tmp/portable.log 2>&1 &"
for _ in $(seq 100); do as "DISPLAY=:9 HERDR_APP_HOME=\$HOME/portable-home ~/apps/*/herdr-rea status" >/dev/null 2>&1 && break; sleep 0.2; done
check "portable app starts" as "DISPLAY=:9 HERDR_APP_HOME=\$HOME/portable-home ~/apps/*/herdr-rea status"
check "portable app uses its own bundled core" sh -c 'ps -u tester -o args= | grep -q "/home/tester/apps/.*/core/herdr-core serve"'
# Files written to the host evidence folder belong to the person, not root.
[[ -n ${HOST_UID:-} ]] && chown -R "$HOST_UID" /out 2>/dev/null
echo "== $pass pass, $fail fail"
exit $fail
