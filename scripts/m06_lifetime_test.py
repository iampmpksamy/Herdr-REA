#!/usr/bin/env python3
"""HERDR REA M06 Phase J: window/core lifetime on Linux (port of scripts/m05-lifetime.ps1).

Runs the real app (scripts/m06-gui.sh run `life`, its own home and core session) with plain
`sleep infinity` programs: no agent, no quota. (Not `ping` as on Windows: Ubuntu's ping has
cap_net_raw, so the kernel makes it non-dumpable and the core cannot see it in front.) Compares terminal addresses AND process ids; a kept
address alone does not prove the program survived. Nothing is re-run after a core restart.

    python3 scripts/m06_lifetime_test.py [out.json]
"""
import json
import os
import subprocess
import sys
import time
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
RUN = 'life'
GUI = ['bash', str(ROOT / 'scripts/m06-gui.sh')]
HOME = ROOT / '.tools/gui' / RUN / 'home'
LEDGER = HOME / 'data' / 'rea-programs.json'
results = []


def sh(*args, check=True, timeout=60):
    r = subprocess.run(list(args), capture_output=True, text=True, timeout=timeout)
    if check and r.returncode:
        raise RuntimeError(f'{args}: {r.stderr.strip()}')
    return r.stdout


def app(*args, **kw):
    return sh(*GUI, 'do', RUN, *args, **kw)


def hc(*args, **kw):
    return sh(*GUI, 'core', RUN, *args, **kw)


def note(step, ok, detail):
    results.append({'step': step, 'result': 'PASS' if ok else 'FAIL', 'detail': detail})
    print(f"{'PASS' if ok else 'FAIL'}  {step}: {detail}")


def window_alive():
    pid = (ROOT / '.tools/gui' / RUN / 'app.pid').read_text().strip()
    return Path(f'/proc/{pid}').exists() and 'zombie' not in sh('ps', '-o', 'stat=', '-p', pid, check=False)


def programs(addrs):
    out = {}
    for a in addrs:
        g = json.loads(hc('get', a, '--json'))
        fg = g.get('foreground') or {}
        out[a] = {'state': g.get('state'), 'pid': fg.get('pid'), 'front': fg.get('name')}
    return out


def notices():
    if not LEDGER.exists():
        return []
    return json.loads(LEDGER.read_text()).get('notices') or []


def reopen():
    sh(*GUI, 'reopen', RUN, timeout=90)
    time.sleep(4)


def close_window():
    app('do', 'window.close', check=False)
    for _ in range(40):
        if not window_alive():
            return True
        time.sleep(0.25)
    return False


def main():
    sh(*GUI, 'start', RUN, 'x11', '1920x1080', '1', '193', timeout=120)
    # Same first-run state as a person's: close the welcome by its own button later is not
    # needed for these checks; the overlay does not affect terminals.
    a = json.loads(app('do', 'space.new', '--name', 'life-sleep-1', '--argv', '["sleep","infinity"]'))['terminal']
    b = json.loads(app('do', 'space.new', '--name', 'life-sleep-2', '--argv', '["sleep","infinity"]'))['terminal']
    time.sleep(4)
    before = programs([a, b])
    print('before', before)
    if not all(v['pid'] and v['front'] == 'sleep' for v in before.values()):
        raise SystemExit(f'cannot see the test programs in front: {before}')

    # 1. The window crashes (SIGKILL).
    sh(*GUI, 'crash', RUN)
    time.sleep(2)
    after = programs([a, b])
    note('window killed: programs keep running (same pids)',
         all(after[x]['state'] == 'live' and after[x]['front'] == 'sleep' and after[x]['pid'] == before[x]['pid'] for x in (a, b)),
         json.dumps(after))
    reopen()
    ls = json.loads(app('ls'))
    shown = {t['terminal'] for s in ls['spaces'] for tb in s['tabs'] for t in tb['terminals']}
    note('window reopened after a crash shows them', {a, b} <= shown, f'spaces: {[s["name"] for s in ls["spaces"]]}')

    # 2. The window is closed normally.
    closed = close_window()
    after2 = programs([a, b])
    note('window closed: programs keep running (same pids)',
         closed and all(after2[x]['pid'] == before[x]['pid'] for x in (a, b)), json.dumps(after2))

    # 3. The core stops while the window is closed (what a reboot or logout does).
    n0 = len(notices())
    hc('server', 'stop')
    pids_gone = [p['pid'] for p in before.values() if not Path(f"/proc/{p['pid']}").exists()]
    reopen()
    time.sleep(4)
    after3 = programs([a, b])
    note('core stopped (window closed): the programs ended', len(pids_gone) == 2,
         f'original pids no longer exist: {pids_gone}')
    note('core restart: programs replaced by shells, not re-run',
         all(after3[x]['front'] == 'bash' for x in (a, b)), json.dumps(after3))
    app('shot', str(ROOT / 'docs/evidence/m06/shots/x11-1920-40-lost-programs-notice.png'), check=False)
    new = notices()[n0:]
    last = new[-1] if new else {}
    note('core restart: the app reports what ended (once)',
         len(new) == 1 and last.get('title') == '2 programs ended' and 'nothing was run again' in last.get('body', ''),
         f"{last.get('title')}: {last.get('body')}")

    # 4. A second start says nothing new.
    close_window()
    reopen()
    time.sleep(4)
    note('reported once: nothing on the next start', len(notices()) == n0 + 1, f'notices now {len(notices())}')

    # 5. The core stops while the window is open, then comes back: reported live.
    c = json.loads(app('do', 'space.new', '--name', 'life-sleep-3', '--argv', '["sleep","infinity"]'))['terminal']
    time.sleep(4)
    pc = programs([c])[c]['pid']
    n5 = len(notices())
    hc('server', 'stop')
    time.sleep(3)
    hc('server', 'start')
    for _ in range(60):
        if len(notices()) > n5:
            break
        time.sleep(1)
    last5 = (notices() or [{}])[-1]
    front5 = programs([c])[c]['front']
    note('core restart with the window open: reported live, window kept',
         len(notices()) == n5 + 1 and 'ended' in last5.get('title', '') and front5 == 'bash' and window_alive(),
         f"{last5.get('title')}: {last5.get('body')} (now in front: {front5}; old pid {pc} exists: {Path(f'/proc/{pc}').exists()})")
    app('shot', str(ROOT / 'docs/evidence/m06/shots/x11-1920-41-core-restart-live-notice.png'), check=False)

    out = ROOT / (sys.argv[1] if len(sys.argv) > 1 else 'docs/evidence/m06/lifetime-linux.json')
    out.write_text(json.dumps(results, indent=2) + '\n')
    sh(*GUI, 'stop', RUN, check=False)
    hc('server', 'stop', check=False)
    failed = [r for r in results if r['result'] == 'FAIL']
    print(f"\n{len(results) - len(failed)} pass, {len(failed)} fail")
    return 1 if failed else 0


if __name__ == '__main__':
    sys.exit(main())
