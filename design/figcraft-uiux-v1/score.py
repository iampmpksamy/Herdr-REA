import json, os, re
from PIL import Image, ImageChops
import pathlib; P = str(pathlib.Path(__file__).resolve().parent.parent / 'uiux-v1' / 'project')
c = json.load(open(P + '/canvas.json'))
pages = {p['id']: p['name'] for p in c['pages']}
rows = []
for f in c['order']:
    m = c['boards'][f]
    fx = f"fx/{pages[m['page']]}/{re.sub(r'[:/]', '_', m['title'])}.png"
    a = Image.open('ex/' + f.replace('.dc.html', '.browser.png')).convert('RGB')
    if not os.path.exists(fx):
        rows.append({'board': f, 'missing': fx}); continue
    b = Image.open(fx).convert('RGB').crop((0, 0, a.width, a.height))
    d = ImageChops.difference(a, b).convert('L')
    rows.append({'board': f, 'pct_pixels_off': round(sum(1 for v in d.getdata() if v > 40) / (a.width * a.height) * 100, 2)})
json.dump(rows, open('score.json', 'w'), indent=1)
ok = [r for r in rows if 'pct_pixels_off' in r]
print('boards', len(rows), 'exported', len(ok), 'worst', sorted(ok, key=lambda r: -r['pct_pixels_off'])[:5], 'mean', round(sum(r['pct_pixels_off'] for r in ok) / len(ok), 2))
