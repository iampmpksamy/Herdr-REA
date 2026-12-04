#!/usr/bin/env bash
# HERDR REA M09 (S4, design M5): the deb upgrade from the published 0.8.0 package to the optermix
# package, in a throwaway dpkg root. Nothing is installed on this computer and nothing needs root:
# dpkg runs under fakeroot with --root (the packages have no maintainer scripts), and the
# installed programs run inside a bwrap namespace that shows the throwaway root's /opt as /opt.
#
#   scripts/m09-s4-deb-upgrade.sh <0.8.0.deb> <optermix.deb> <work-dir> <out.json>
#
# <work-dir> must be under <repo>/.tools/ and is removed at the end. The connector check uses a
# throwaway HOME, XDG dirs and runtime dir, no session bus, and a stub systemctl: it never
# reads or writes the person's home, keyring or units, and starts no core and no daemon.
#
# Legs: (1) install 0.8.0; (2) install optermix over it (dpkg removes herdr-rea in favour of
# optermix: Conflicts + Replaces); (3) the files, links, menu entry and icons; (4) the programs
# through the 0.8.0 paths, and the connector's one-time home move started through the
# /opt/herdr-rea link (what a 0.8.0 autostart entry runs after the upgrade); (5) rollback: remove
# optermix, install 0.8.0 again; (6) remove everything.
set -euo pipefail
ROOT=$(cd "$(dirname "${BASH_SOURCE[0]}")/.." && pwd)
[[ $# == 4 ]] || { echo "usage: $0 <0.8.0.deb> <optermix.deb> <work-dir> <out.json>" >&2; exit 2; }
OLD=$(realpath "$1"); NEW=$(realpath "$2"); W=$(realpath -m "$3"); OUT=$(realpath -m "$4")
case $W/ in "$ROOT"/.tools/*/) ;; *) echo "refusing: the work dir must be under $ROOT/.tools" >&2; exit 2 ;; esac
[[ ! -e $W ]] || { echo "refusing: $W exists" >&2; exit 2; }
export HISTFILE=
LEGACY=herdr-rea  # name-check: keep (0.8.0 package and paths, design M5)
LEGACY_CONN=herdr-rea-connector  # name-check: keep (0.8.0 connector name, design M5)
R=$W/root
mkdir -p "$R/var/lib/dpkg/updates" "$R/var/lib/dpkg/info" "$R/var/lib/dpkg/triggers" "$W/log"
touch "$R/var/lib/dpkg/status" "$R/var/lib/dpkg/available"
export PATH=/usr/sbin:/usr/bin:/sbin:/bin
dp() { fakeroot dpkg --root="$R" --force-not-root --force-depends --log="$W/log/dpkg.log" "$@"; }
state() { dpkg-query --admindir="$R/var/lib/dpkg" -W -f='${db:Status-Status}' "$1" 2>/dev/null || echo not-installed; }
checks=()
rec() { # rec <name> <0|1> <detail>
  local ok=false; [[ $2 == 0 ]] && ok=true
  checks+=("$(python3 -c 'import json,sys; print(json.dumps({"check": sys.argv[1], "pass": sys.argv[2] == "true", "detail": sys.argv[3]}))' "$1" "$ok" "$3")")
}
is() { "$@" >/dev/null 2>&1 && echo 0 || echo 1; }
inside() { bwrap --dev-bind / / --bind "$R/opt" /opt -- "$@"; }
link_is() { [[ -L $R$1 && $(readlink "$R$1") == "$2" ]]; }

# 1. The published 0.8.0 package.
dp -i "$OLD" > "$W/log/install-old.txt" 2>&1 || true
rec "0.8.0 installed" "$(is test "$(state $LEGACY)" = installed)" "$LEGACY: $(state $LEGACY)"
rec "0.8.0 program is a regular file" "$(is test -f "$R/opt/$LEGACY/$LEGACY" -a ! -L "$R/opt/$LEGACY/$LEGACY")" "/opt/$LEGACY/$LEGACY"
old_files=$(dpkg-query --admindir="$R/var/lib/dpkg" -L $LEGACY | wc -l)

# 2. optermix over it, the way apt install ./optermix_<v>_amd64.deb does it in one transaction.
dp -i "$NEW" > "$W/log/install-new.txt" 2>&1 || true
rec "dpkg removes $LEGACY in favour of optermix" "$(is grep -q "will remove $LEGACY in favour of optermix" "$W/log/install-new.txt")" "$(grep -c 'in favour of optermix' "$W/log/install-new.txt") lines"
rec "optermix installed" "$(is test "$(state optermix)" = installed)" "optermix: $(state optermix)"
rec "$LEGACY no longer installed" "$(is test "$(state $LEGACY)" = not-installed)" "$LEGACY: $(state $LEGACY)"
version=$(dpkg-query --admindir="$R/var/lib/dpkg" -W -f='${Version}' optermix)
fields=$(dpkg-query --admindir="$R/var/lib/dpkg" -W -f='${Conflicts}|${Replaces}|${Provides}' optermix)
rec "Conflicts, Replaces and Provides name $LEGACY" "$(is test "$fields" = "$LEGACY|$LEGACY|$LEGACY")" "$fields"

# 3. Files, links, menu entry, icons; no maintainer scripts; nothing of 0.8.0 left behind.
rec "programs in /opt/optermix" "$(is test -x "$R/opt/optermix/optermix" -a -x "$R/opt/optermix/optermix-connector" -a -x "$R/opt/optermix/core/hc" -a -x "$R/opt/optermix/core/herdr-core")" "optermix, optermix-connector, core/hc, core/herdr-core"
for l in "/usr/bin/optermix:/opt/optermix/optermix" "/usr/bin/optermix-connector:/opt/optermix/optermix-connector" \
         "/opt/$LEGACY/$LEGACY:/opt/optermix/optermix" "/opt/$LEGACY/$LEGACY_CONN:/opt/optermix/optermix-connector" \
         "/usr/bin/$LEGACY:/opt/optermix/optermix" "/usr/bin/$LEGACY_CONN:/opt/optermix/optermix-connector" \
         "/opt/$LEGACY/core/hc:/opt/optermix/core/hc" "/opt/$LEGACY/core/herdr-core:/opt/optermix/core/herdr-core"; do
  rec "link ${l%%:*} -> ${l#*:}" "$(is link_is "${l%%:*}" "${l#*:}")" "$(readlink "$R${l%%:*}" 2>/dev/null || echo missing)"
done
left=$(cd "$R/opt/$LEGACY" && find . -mindepth 1 | LC_ALL=C sort | tr '\n' ' ')
rec "/opt/$LEGACY holds only the four links" "$(is test "$left" = "./core ./core/hc ./core/herdr-core ./$LEGACY ./$LEGACY_CONN ")" "$left"
rec "the 0.8.0 menu entry and icon are gone" "$(is test ! -e "$R/usr/share/applications/$LEGACY.desktop" -a -z "$(find "$R/usr/share/icons" -name "$LEGACY.*" 2>/dev/null)")" "usr/share/applications/$LEGACY.desktop, hicolor $LEGACY.png"
rec "menu entry optermix.desktop" "$(is grep -qx 'StartupWMClass=optermix' "$R/usr/share/applications/optermix.desktop")" "$(grep -E '^(Name|Exec|Icon|StartupWMClass)=' "$R/usr/share/applications/optermix.desktop" | tr '\n' ' ')"
if command -v desktop-file-validate >/dev/null; then
  rec "desktop-file-validate optermix.desktop" "$(is desktop-file-validate "$R/usr/share/applications/optermix.desktop")" "$(desktop-file-validate "$R/usr/share/applications/optermix.desktop" 2>&1 | head -c 300)"
fi
icons=$(cd "$R/usr/share/icons/hicolor" && find . -name 'optermix.*' | sort | tr '\n' ' ')
rec "hicolor icons 16-512 px and scalable" "$(is test "$(cd "$R/usr/share/icons/hicolor" && find . -name 'optermix.*' | wc -l)" = 9)" "$icons"
rec "no maintainer scripts" "$(is test -z "$(find "$R/var/lib/dpkg/info" -name 'optermix.*' ! -name '*.list' ! -name '*.md5sums')")" "$(cd "$R/var/lib/dpkg/info" && ls optermix.* | tr '\n' ' ')"
rec "dpkg -S: the 0.8.0 program path belongs to optermix" "$(is test "$(dpkg-query --admindir="$R/var/lib/dpkg" -S "/opt/$LEGACY/$LEGACY_CONN" | cut -d: -f1)" = optermix)" "$(dpkg-query --admindir="$R/var/lib/dpkg" -S "/opt/$LEGACY/$LEGACY_CONN")"

# 4. The programs, through the 0.8.0 paths (bwrap shows the throwaway root's /opt as /opt).
conn_version=$(inside "/opt/$LEGACY/$LEGACY_CONN" version --json 2>&1 | tail -n1 || true)
rec "connector answers through /opt/$LEGACY/$LEGACY_CONN" "$(is python3 -c 'import json,sys; v=json.loads(sys.argv[1]); assert v["ok"] and v["connector_version"]==sys.argv[2]' "$conn_version" "$version")" "$conn_version"
app_version=$(inside "/opt/$LEGACY/$LEGACY" --version 2>&1 | head -n1 || true)
rec "app answers --version through /opt/$LEGACY/$LEGACY" "$(is test "${app_version% (*}" = "herdr-app $version")" "$app_version"
core_version=$(inside /opt/optermix/core/hc --version 2>&1 | head -n1 || true)
rec "bundled core 0.1.22" "$(is test "$core_version" = "hc 0.1.22")" "$core_version"
# S4 review: a 0.8.0 connector daemon still running re-runs the core path it resolved at start
# (/opt/herdr-rea/core/hc connect) on every reconnect; a 0.8.0 window has that folder on PATH.
legacy_core=$(inside "/opt/$LEGACY/core/hc" --version 2>&1 | head -n1 || true)
rec "core answers through /opt/$LEGACY/core/hc" "$(is test "$legacy_core" = "hc 0.1.22")" "$legacy_core"
legacy_core2=$(inside "/opt/$LEGACY/core/herdr-core" --version 2>&1 | head -n1 || true)
rec "core answers through /opt/$LEGACY/core/herdr-core" "$(is test -n "$legacy_core2" -a "${legacy_core2#* }" = 0.1.22)" "$legacy_core2"
legacy_path=$(inside env PATH="/opt/$LEGACY/core:/usr/bin:/bin" sh -c 'command -v hc && hc --version' 2>&1 | tr '\n' ' ' || true)
rec "hc on a 0.8.0 window's PATH still resolves" "$(is test "$legacy_path" = "/opt/$LEGACY/core/hc hc 0.1.22 ")" "$legacy_path"
# The connector run as a 0.8.0 autostart entry runs it after the upgrade, before the app is opened:
# it moves the 0.8.0 home (M1). Throwaway HOME with an unpaired 0.8.0 home; no bus, stub systemctl.
U=$W/user; mkdir -p "$U/home/.config/$LEGACY/layouts" "$U/run" "$U/state" "$U/stub"
chmod 700 "$U/run"
printf '{"theme":"m09-s4"}\n' > "$U/home/.config/$LEGACY/settings.json"
printf '{"layout":1}\n' > "$U/home/.config/$LEGACY/layouts/one.json"
printf '#!/bin/sh\necho "$@" >> %q/systemctl.calls\nexit 0\n' "$U" > "$U/stub/systemctl"; chmod 755 "$U/stub/systemctl"
before=$(cd "$U/home/.config/$LEGACY" && find . -type f | sort | xargs sha256sum)
status=$(env -i HOME="$U/home" XDG_CONFIG_HOME="$U/home/.config" XDG_RUNTIME_DIR="$U/run" XDG_STATE_HOME="$U/state" \
  PATH="$U/stub:/usr/bin:/bin" HC_SESSION=rea-m09-s4u HISTFILE= \
  bwrap --dev-bind / / --bind "$R/opt" /opt -- "/opt/$LEGACY/$LEGACY_CONN" status --json 2>"$W/log/status.stderr" | tail -n1 || true)
after=$( (cd "$U/home/.config/optermix" 2>/dev/null && find . -type f ! -name migrated-from.json | sort | xargs sha256sum) || true)
rec "connector status through the 0.8.0 path answers" "$(is python3 -c 'import json,sys; assert json.loads(sys.argv[1])["ok"]' "$status")" "$status"
rec "the 0.8.0 home moved to ~/.config/optermix, files byte-identical" "$(is test -n "$before" -a "$before" = "$after" -a ! -e "$U/home/.config/$LEGACY")" "$(echo "$after" | wc -l) files; legacy folder $( [[ -e $U/home/.config/$LEGACY ]] && echo present || echo gone)"
rec "migrated-from.json written" "$(is test -s "$U/home/.config/optermix/migrated-from.json")" "$(head -c 300 "$U/home/.config/optermix/migrated-from.json" 2>/dev/null | sed "s#$U#<user>#g")"
mine() { for p in /proc/[0-9]*; do { tr '\0' '\n' < "$p/environ"; } 2>/dev/null | grep -qx "HOME=$U/home" && echo "${p#/proc/}"; done; true; }
rec "no daemon or core left running" "$(is test -z "$(mine)")" "$(mine | wc -l) processes with the throwaway HOME"

# 5. Rollback: optermix out, the 0.8.0 package in again (dpkg -i alone refuses: optermix conflicts).
dp -i "$OLD" > "$W/log/rollback-direct.txt" 2>&1 && direct=0 || direct=1
rec "installing 0.8.0 over optermix is refused (Conflicts)" "$(is test $direct = 1)" "$(grep -m1 -i 'conflict' "$W/log/rollback-direct.txt" || true)"
dp -r optermix > "$W/log/remove-new.txt" 2>&1 || true
dp -i "$OLD" > "$W/log/rollback.txt" 2>&1 || true
rec "rollback: remove optermix, install 0.8.0" "$(is test "$(state $LEGACY)" = installed -a "$(state optermix)" = not-installed -a -f "$R/opt/$LEGACY/$LEGACY" -a ! -e "$R/opt/optermix")" "$LEGACY: $(state $LEGACY), optermix: $(state optermix)"
rec "rollback leaves the user's files alone" "$(is test -s "$U/home/.config/optermix/settings.json")" "packages never touch user files"

# 6. Remove everything.
dp -r $LEGACY > "$W/log/remove-old.txt" 2>&1 || true
rec "removal leaves no program files" "$(is test -z "$(find "$R/opt" "$R/usr" \( -type f -o -type l \) 2>/dev/null)")" "$(find "$R/opt" "$R/usr" \( -type f -o -type l \) 2>/dev/null | wc -l) files"

pass=0; fail=0
for c in "${checks[@]}"; do [[ $c == *'"pass": true'* ]] && pass=$((pass+1)) || fail=$((fail+1)); done
python3 - "$OUT" "$OLD" "$NEW" "$version" "$old_files" "$pass" "$fail" "$ROOT" "$HOME" "${checks[@]}" <<'PY'
import hashlib, json, os, sys
out, old, new, version, old_files, npass, nfail, repo, home, *checks = sys.argv[1:]
# No personal paths in the evidence: the checkout and the home folder become placeholders.
checks = [c.replace(repo, '<repo>').replace(home, '<home>') for c in checks]
sha = lambda p: hashlib.sha256(open(p, 'rb').read()).hexdigest()
json.dump({
    "slice": "M09 S4", "what": "deb upgrade 0.8.0 -> optermix in a throwaway dpkg root (fakeroot dpkg --root; bwrap for the program checks)",
    "label": "newly executed",
    "old_deb": {"file": os.path.basename(old), "sha256": sha(old), "files_listed": int(old_files)},
    "new_deb": {"file": os.path.basename(new), "sha256": sha(new), "version": version},
    "passed": int(npass), "failed": int(nfail), "checks": [json.loads(c) for c in checks],
}, open(out, 'w'), indent=1)
open(out, 'a').write('\n')
PY
rm -rf "$W"
echo "deb upgrade: $pass passed, $fail failed -> $OUT"
[[ $fail == 0 ]]
