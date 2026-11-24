#!/usr/bin/env python3
"""HERDR REA M06 Phase F: drive a real terminal of a running Linux app (scripts/m06-gui.sh run).

Every check types into the terminal through the run's own herdr-core (`hc send/keys`), waits
for the program's output and reads the terminal's actual screen and history back. Nothing is
mocked; a check that cannot run is reported as SKIP with the reason, never as PASS.

    python3 scripts/m06_terminal_test.py <run> <terminal> [out.json]
"""
import json
import os
import shutil
import subprocess
import sys
import time
import uuid
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RUN, TERM = sys.argv[1], sys.argv[2]
OUT = Path(sys.argv[3]) if len(sys.argv) > 3 else None
GUI = ['bash', str(ROOT / 'scripts/m06-gui.sh')]
results = []


def hc(*args, timeout=60, check=True):
    r = subprocess.run(GUI + ['core', RUN, *args], capture_output=True, text=True, timeout=timeout)
    if check and r.returncode != 0:
        raise RuntimeError(f'hc {" ".join(args)}: {r.returncode} {r.stderr.strip()}')
    return r


def app(*args, timeout=30):
    r = subprocess.run(GUI + ['do', RUN, *args], capture_output=True, text=True, timeout=timeout)
    if r.returncode != 0:
        raise RuntimeError(f'app {" ".join(args)}: {r.stderr.strip()}')
    return r.stdout


def text(lines=2000, term=TERM):
    return hc('read', term, '--lines', str(lines), timeout=60).stdout


def run(command, marker, timeout=30, term=TERM):
    """Paste a command line, press Enter, and wait until `marker` is printed."""
    hc('send', term, command)
    hc('wait', term, '--output', marker, '--timeout', str(timeout), timeout=timeout + 15, check=False)
    return text(term=term)


def record(name, ok, evidence, skip=None):
    status = 'SKIP' if skip else ('PASS' if ok else 'FAIL')
    results.append({'check': name, 'result': status, 'evidence': (skip or evidence)[-600:]})
    print(f'{status:4}  {name}: {(skip or evidence)[-160:]!r}')


def check(name, command, expect, timeout=30):
    marker = 'M' + uuid.uuid4().hex[:8]
    out = run(f'{command}; echo {marker}_END', f'{marker}_END', timeout)
    wanted = [expect] if isinstance(expect, str) else expect
    # The echoed command line itself contains the text; look only after it.
    after = out.split(f'echo {marker}_END', 1)[-1]
    record(name, all(w in after for w in wanted), after.strip()[-400:])


def main():
    ws = json.loads(app('ls'))['spaces'][0]['folder']
    check('cwd is the space folder', 'pwd', ws)
    check('command stdout', 'echo REA_OUT_$((6*7))', 'REA_OUT_42')
    check('stderr shown', 'echo REA_STDERR_7 1>&2', 'REA_STDERR_7')
    check('environment variable', 'export REA_V=x-y-z; echo "v=$REA_V"', 'v=x-y-z')
    check('session env (HC_SESSION, TERM, COLORTERM)', 'echo "s=$HC_SESSION t=$TERM c=$COLORTERM"',
          [f's=rea-m06-{RUN}', 't=xterm'])
    check('exit codes', 'false; echo "c1=$?"; (exit 7); echo "c7=$?"', ['c1=1', 'c7=7'])
    check('stdin from a pipe', "printf 'a\\nb\\nc\\n' | wc -l | sed 's/^/lines=/'", 'lines=3')

    # Ctrl+C interrupts a foreground program (SIGINT -> 130).
    hc('send', TERM, 'sleep 300')
    time.sleep(1.0)
    hc('keys', TERM, 'ctrl+c')
    check('Ctrl+C ends a foreground program', 'echo "int=$?"', 'int=130')

    # Ctrl+D ends input (EOF) for a program reading stdin.
    hc('send', TERM, 'cat > ctrl-d.txt')
    time.sleep(0.5)
    hc('send', TERM, 'typed-before-eof')
    hc('keys', TERM, 'ctrl+d')
    check('Ctrl+D sends EOF', 'cat ctrl-d.txt; echo "eof=$?"', ['typed-before-eof', 'eof=0'])

    # Unicode, wide characters, Tamil and UTF-8 input pasted from outside.
    sample = 'தமிழ் 日本語 한국어 😀 ✓ café'
    check('Unicode/Tamil/wide output', f"printf '%s\\n' '{sample}'", sample)
    check('UTF-8 input bytes', f"x='தமிழ்'; printf '%s' \"$x\" | wc -c | sed 's/^/bytes=/'", 'bytes=15')

    # Colors: 16, 256 and true colour sequences reach the screen as text (rendering is
    # judged from the screenshot taken by the caller).
    check('ANSI 16/256/truecolor sequences accepted',
          "printf '\\e[31mRED\\e[0m \\e[38;5;208mORANGE256\\e[0m \\e[38;2;0;200;120mTRUE\\e[0m\\n'",
          ['RED', 'ORANGE256', 'TRUE'])

    # Bracketed paste: a program that enables mode 2004 receives the paste markers.
    marker = 'P' + uuid.uuid4().hex[:6]
    hc('send', TERM, "printf '\\e[?2004h'; cat -v > paste.txt")
    time.sleep(0.5)
    hc('send', TERM, f'pasted-{marker}')
    time.sleep(0.5)
    hc('keys', TERM, 'ctrl+d')
    time.sleep(0.3)
    check('bracketed paste markers delivered', "printf '\\e[?2004l'; cat paste.txt",
          ['^[[200~', f'pasted-{marker}', '^[[201~'])

    # 60,000 lines of output; the terminal stays responsive and keeps a long history.
    t0 = time.time()
    out = run('seq 1 60000 | sed "s/^/line-/"; echo BULK_DONE', 'BULK_DONE', 120)
    elapsed = time.time() - t0
    hist = text(lines=100000)
    have = [n for n in (1, 30000, 59999, 60000) if f'line-{n}\n' in hist]
    record('60,000 lines printed, end visible', 'line-60000' in out,
           f'{elapsed:.1f}s; history lines readable back: {hist.count(chr(10))}; markers present: {have}')
    check('responsive after bulk output', 'echo after-bulk-ok', 'after-bulk-ok')

    # SIGWINCH: a program sees the new size when the pane is split.
    py = ("import signal,os,time,sys;"
          "signal.signal(signal.SIGWINCH,lambda *a:print('WINCH',os.get_terminal_size(),flush=True));"
          "print('READY',os.get_terminal_size(),flush=True);time.sleep(20)")
    hc('send', TERM, f'python3 -c "{py}"')
    hc('wait', TERM, '--output', 'READY', '--timeout', '15', timeout=30, check=False)
    before = text()
    app('do', 'pane.split', '--direction', 'right')
    time.sleep(3)
    after = text()
    record('resize delivers SIGWINCH with the new size', 'WINCH' in after,
           [l for l in after.splitlines() if 'READY' in l or 'WINCH' in l][-3:].__repr__())
    hc('keys', TERM, 'ctrl+c')

    # Alternate-screen programs.
    for prog, start, quit_keys, needle in (
            ('less', 'seq 101 600 | less', ['q'], '\n115\n'),
            ('vim', 'vim -u NONE -c "set nocompatible" ctrl-d.txt', ['esc', 'shift+z', 'shift+q'], '"ctrl-d.txt"'),
            ('top', 'top -d 1', ['q'], 'load average')):
        if not shutil.which(prog):
            record(f'alternate screen: {prog}', False, '', skip=f'{prog} not installed')
            continue
        hc('send', TERM, start)
        time.sleep(2.5)
        screen = text(lines=0)
        hc('keys', TERM, *quit_keys)
        time.sleep(1.0)
        back = text(lines=0)
        record(f'alternate screen: {prog}', needle in screen and needle not in back,
               f'in app: {screen.strip()[:120]!r} | after quit: {back.strip()[-80:]!r}')

    if OUT:
        OUT.parent.mkdir(parents=True, exist_ok=True)
        OUT.write_text(json.dumps({'run': RUN, 'terminal': TERM, 'results': results}, indent=2, ensure_ascii=False) + '\n')
    failed = [r for r in results if r['result'] == 'FAIL']
    print(f"\n{sum(r['result']=='PASS' for r in results)} pass, {len(failed)} fail, "
          f"{sum(r['result']=='SKIP' for r in results)} skip")
    return 1 if failed else 0


if __name__ == '__main__':
    sys.exit(main())
