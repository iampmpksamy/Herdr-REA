import html, pathlib, json, os
B = pathlib.Path(__file__).parent
S = os.environ.get('M08_SCRATCH', '<scratchpad>/m08')  # where the review's proof-of-concept output was kept
def clean(t): return t.replace(S + '/r4-policy/inc', '<sandbox>').replace(S, '<sandbox>').replace(os.path.expanduser('~'), '~')
def rd(p): return clean(pathlib.Path(p).read_text())
CSS = """
*{box-sizing:border-box}body{margin:0;font:15px/1.5 Inter,Segoe UI,system-ui,sans-serif;background:#0b111a;color:#e6edf3;padding:32px;width:1280px}
.top{display:flex;gap:10px;align-items:center;margin-bottom:6px}.tag{font:600 12px Inter,sans-serif;padding:3px 9px;border-radius:99px;letter-spacing:.3px}
.hi{background:#5c1d1d;color:#ffb4b4}.p0{background:#4a2a00;color:#ffcf80}.p1{background:#3a3300;color:#f3e27a}.st{background:#14324a;color:#9fd2ff}.ok{background:#123d2c;color:#7ee2b8}
h1{font-size:26px;margin:6px 0 4px}.sub{color:#9aa7b4;margin-bottom:22px}
.grid{display:grid;grid-template-columns:1fr 1fr;gap:18px}.card{background:#121a25;border:1px solid #233142;border-radius:12px;padding:18px 20px}
.card h2{font-size:13px;text-transform:uppercase;letter-spacing:.8px;color:#44e5ae;margin:0 0 10px}
.steps{counter-reset:s;list-style:none;padding:0;margin:0}.steps li{counter-increment:s;position:relative;padding:8px 0 8px 40px;border-left:2px solid #2b3a4d;margin-left:13px}
.steps li:before{content:counter(s);position:absolute;left:-14px;top:6px;width:26px;height:26px;border-radius:50%;background:#1d2a3a;border:2px solid #44e5ae;color:#44e5ae;font-weight:700;display:flex;align-items:center;justify-content:center;font-size:13px}
.steps li.bad:before{border-color:#ff6b6b;color:#ff6b6b}.steps li.bad{color:#ffb4b4;font-weight:600}
pre{background:#070b11;border:1px solid #1f2b3a;border-radius:8px;padding:12px 14px;font:12.5px/1.45 'Liberation Mono',Consolas,monospace;white-space:pre-wrap;word-break:break-word;margin:6px 0 0;color:#cfe3f5}
.lbl{font:600 12px Inter,sans-serif;color:#9aa7b4;margin-top:12px}.full{grid-column:1/3}.pass{color:#ff8a8a;font-weight:700}
code{font-family:'Liberation Mono',monospace;background:#1b2634;padding:1px 5px;border-radius:4px;font-size:13px}
ul{margin:4px 0 0 18px;padding:0}li{margin:3px 0}.foot{color:#6f7d8c;font-size:12px;margin-top:18px}
"""
def page(num, title, sev, prio, status, status_cls, summary, steps, evidence_html, fix_html, foot):
    st = ''.join(f'<li class="{"bad" if b else ""}">{t}</li>' for t, b in steps)
    return f"""<!doctype html><html><head><meta charset="utf-8"><style>{CSS}</style></head><body>
<div class="top"><span class="tag hi">Severity: {sev}</span><span class="tag {prio.lower()}">Priority {prio}</span><span class="tag {status_cls}">{status}</span><span class="tag st">M08 · S14 Files &amp; Git · not released</span></div>
<h1>Bug {num} · {html.escape(title)}</h1><div class="sub">{summary}</div>
<div class="grid"><div class="card"><h2>How the attack works</h2><ol class="steps">{st}</ol></div>
<div class="card"><h2>Fix status</h2>{fix_html}</div>
<div class="card full"><h2>Evidence</h2>{evidence_html}</div></div>
<div class="foot">{foot}</div></body></html>"""

poc = rd(S + '/r4-policy/poc.out')
b6 = page(6, 'Opening the Agents page could run a planted shell startup file', 'high', 'P0', 'Fixed, not committed yet', 'p1',
  'A browser client with <b>only Files access</b> (control, start and git all off) could make the desktop run its own command, just by the owner opening the Agents page.',
  [("The owner shares a folder that holds a shell startup file, e.g. a dotfiles folder (<code>.bash_profile</code>) or the whole home folder.", False),
   ("The client renames the real startup file aside and uploads its own version (Files: rename + upload, all allowed).", False),
   ("Anyone opens the Agents page (or calls <code>GET /api/v2/agents</code>).", False),
   ("The connector looks for installed agents by starting the person's login shell (<code>$SHELL -lic</code>), which reads the startup file.", False),
   ("The client's command runs on the desktop as the owner.", True)],
  '<div class="lbl">Real attack test on the code before the fix: connector + sandbox Hub, Files on and everything else off (review round 4, 2026-11-28 03:23–03:25 IST). PASS = that step of the attack behaved as the reviewer predicted, so legs A and B mean the attack worked; "marker=present" / "ran as &lt;user&gt;" is the proof the planted command ran.</div><pre>' + html.escape(poc) + '</pre>',
  '<ul><li><b>Round-4 fix (in the working tree, not committed):</b> the login-shell lookup runs only when the <code>start</code> capability is on. Otherwise a lookup that runs nothing is used.</li><li><b>S14 narrowing (in progress):</b> Files can no longer write any dotfile or dot-folder, so startup files cannot be planted at all.</li><li><b>Done when:</b> the attack test above is re-run and fails at step 2 and step 4.</li></ul>',
  'Source: S14 review round 4, policy lens. Script: scratchpad m08/r4-policy/rce-poc.mjs. Details: docs/evidence/m08/s14/review.json')

ev5 = ('<div class="lbl">Real proof of concept (review round 4, 2026-11-28 03:25 IST, throwaway HOME, plain git):</div>'
  '<div class="lbl">1 · The owner\'s global git config includes another file (a common setup)</div><pre>' + html.escape(rd(S + '/r4-policy/inc/home/.gitconfig')) + '</pre>'
  '<div class="lbl">2 · The included file lies in a shared folder, so a Files client replaced it with this</div><pre>' + html.escape(rd(S + '/r4-policy/inc/home/.gitconfig.local')) + '</pre>'
  '<div class="lbl">3 · …and this attributes file</div><pre>' + html.escape(rd(S + '/r4-policy/inc/home/attrs')) + '</pre>'
  '<div class="lbl">4 · The next ordinary git operation from the Hub ran the planted filter: the marker file appeared</div><pre>$ ls -l &lt;sandbox&gt;/FILTER_RAN &amp;&amp; cat &lt;sandbox&gt;/FILTER_RAN\n-rw-r--r-- 1 user user 4 03:25:22 &lt;sandbox&gt;/FILTER_RAN\nran</pre>')
b5 = page(5, 'Git settings pulled in from other files were not protected', 'high', 'P1', 'Fixed, not committed yet', 'p1',
  'Git also reads settings from files your main git config <i>points to</i>. If one of them sat in a shared folder, a Files client could replace it and make git run a command.',
  [("The owner's <code>~/.gitconfig</code> includes another file (<code>include.path</code>, <code>includeIf</code>, <code>core.attributesFile</code>, <code>core.hooksPath</code>…) that lies inside a shared folder.", False),
   ("Earlier fixes protected only <code>~/.gitconfig</code> and <code>~/.config/git</code> by name, not the files they include.", False),
   ("The client renames the included file aside and uploads its own with a git \"filter\" command.", False),
   ("The next git status, diff or stage from the Hub runs that filter.", True)],
  ev5,
  '<ul><li><b>Round-4 fix (in the working tree, not committed):</b> the protected list is built from what git actually reads, following every include and the attributes, excludes and hooks paths, recursively.</li><li><b>S14 narrowing (in progress):</b> Files never writes dotfiles, so <code>.gitconfig.local</code>-style files cannot be replaced; git is read-only by default.</li><li><b>Still to check:</b> an included file with a normal (non-dot) name in a shared folder. The round-4 list covers it; it needs re-review.</li></ul>',
  'Source: S14 review round 4, policy and git-execution lenses. Details: docs/evidence/m08/s14/review.json')

ev7 = ('<div class="lbl">A typical GNU stow / dotfiles-manager layout (each file inside the folder is a link into a dotfiles repo):</div><pre>'
  '~/.ssh/                      (real folder, protected)\n'
  '  config           -> ~/dotfiles/ssh/config            ← target NOT protected\n'
  '  authorized_keys  -> ~/dotfiles/ssh/authorized_keys   ← target NOT protected\n'
  '~/.config/git/               (real folder, protected)\n'
  '  config           -> ~/dotfiles/git/config            ← git\'s own global config, target NOT protected\n'
  '~/.zshrc           -> ~/dotfiles/zshrc   (dangling: target missing) ← could be created by the client\n\n'
  'Shared Files root: ~/dotfiles   → a client can rewrite all the targets above</pre>'
  '<div class="lbl">Why: the protected lists (connector/src/files/mod.rs, planned_all / Private::for_places) resolve a link only when the listed path itself is the link. Links <i>inside</i> a protected folder are not followed.</div>'
  '<div class="lbl">Status of the evidence: found by code reading in review round 5. <b>Not yet confirmed by the judge and not reproduced</b> (round 5 was stopped for the S14 narrowing).</div>')
b7 = page(7, 'Linked dotfiles (GNU stow) are not protected', 'high (unconfirmed)', 'P1', 'Open', 'p0',
  'Many people keep their dotfiles in one folder and link them into place. If that dotfiles folder is shared with Files on, a client could rewrite SSH keys, git\'s config or shell startup files through the links.',
  [("The owner manages dotfiles with GNU stow (or similar): <code>~/.ssh/authorized_keys</code> is a link to <code>~/dotfiles/ssh/authorized_keys</code>.", False),
   ("The owner shares <code>~/dotfiles</code> (or a parent folder) as a Files root.", False),
   ("Protection follows the link only for the protected path itself, not for links inside <code>~/.ssh</code> or <code>~/.config/git</code>.", False),
   ("The client edits <code>~/dotfiles/ssh/authorized_keys</code> (adds its own SSH key) or git's config (adds a filter).", False),
   ("Result: SSH login as the owner, or a command run by git.", True)],
  ev7,
  '<ul><li><b>Not fixed yet.</b></li><li><b>S14 narrowing (in progress)</b> refuses writes to any path with a dot component. That covers the stow targets only when they live under a dot-folder (<code>~/.dotfiles</code>). A plain <code>~/dotfiles</code> folder still needs one of:<ul><li>follow links inside protected folders and protect their targets (the reviewer\'s fix), or</li><li>refuse a Files root that holds the target of any link from a protected place.</li></ul></li><li><b>First step:</b> reproduce it in the sandbox, then confirm and fix.</li></ul>',
  'Source: S14 review round 5, confinement and policy lenses (stopped before judging). Details: docs/evidence/m08/s14/review.json and open-items.md row 27.')
for n, h in ((5, b5), (6, b6), (7, b7)):
    (B / f'bug{n}.html').write_text(h)
print('written')
