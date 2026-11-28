// Render every .dc.html board of the UI/UX v1 canvas in headless Chromium (default state:
// holes filled from the board's own renderVals(), <sc-if> resolved) and record what the
// browser drew: boxes, borders, radii, shadows, text runs, SVGs, links. One JSON per board.
// Usage: node extract.mjs <project-dir> <out-dir> [Board.dc.html ...]
import { createRequire } from 'node:module';
const { chromium } = createRequire(new URL('../../web/package.json', import.meta.url))('playwright');
import fs from 'node:fs';
import path from 'node:path';

const [, , PROJECT, OUT, ...only] = process.argv;
fs.mkdirSync(OUT, { recursive: true });
const canvas = JSON.parse(fs.readFileSync(path.join(PROJECT, 'canvas.json'), 'utf8'));
const files = (only.length ? only : canvas.order).filter((f) => canvas.boards[f]);

function parseBoard(file) {
  const s = fs.readFileSync(path.join(PROJECT, file), 'utf8');
  const xdc = s.slice(s.indexOf('<x-dc>') + 6, s.indexOf('</x-dc>'));
  const hm = xdc.match(/<helmet>([\s\S]*?)<\/helmet>/);
  const helmet = hm ? hm[1] : '';
  const body = hm ? xdc.replace(hm[0], '') : xdc;
  const sm = s.match(/<script type="text\/x-dc" data-dc-script(?: data-props='([^']*)')?[^>]*>([\s\S]*?)<\/script>/);
  const propsDecl = sm && sm[1] ? JSON.parse(sm[1].replace(/&apos;/g, "'").replace(/&quot;/g, '"').replace(/&amp;/g, '&')) : {};
  const js = sm ? sm[2] : 'class Component extends DCLogic { renderVals() { return {}; } }';
  return { helmet, body, propsDecl, js };
}

function values(b) {
  class DCLogic {
    constructor(props) { this.props = props || {}; this.state = {}; }
    setState(p) { this.state = Object.assign({}, this.state, typeof p === 'function' ? p(this.state, this.props) : p); }
    forceUpdate() {}
  }
  const props = {};
  for (const [k, d] of Object.entries(b.propsDecl)) if (!k.startsWith('$') && d && 'default' in d) props[k] = d.default;
  const Component = new Function('DCLogic', b.js + '\nreturn Component;')(DCLogic);
  const c = new Component(props);
  c.props = Object.assign({}, props, c.props);
  const v = c.renderVals();
  // Functions and refs cannot cross into the page; mark them so attributes holding them are dropped.
  return JSON.parse(JSON.stringify(v, (k, x) => (typeof x === 'function' ? '__fn__' : x)));
}

// Runs in the page: resolve the template, then walk the rendered DOM.
function resolveTemplate(vals) {
  const look = (p) => {
    p = p.trim();
    if (p === 'true') return true; if (p === 'false') return false; if (p === 'null') return null;
    if (/^-?\d+(\.\d+)?$/.test(p)) return Number(p);
    if (/^(['"]).*\1$/.test(p)) return p.slice(1, -1);
    let o = vals;
    for (const k of p.split('.')) { if (o == null) return undefined; o = o[k]; }
    return o;
  };
  const HOLE = /\{\{\s*([^}]+?)\s*\}\}/g;
  // <sc-if>: keep the children when truthy, drop otherwise (outer first).
  let ifs;
  while ((ifs = document.querySelectorAll('sc-if')).length) {
    const el = ifs[0];
    const m = (el.getAttribute('value') || '').match(/^\s*\{\{\s*([^}]+?)\s*\}\}\s*$/);
    const ok = m ? !!look(m[1]) : !!el.getAttribute('value');
    if (ok) el.replaceWith(...el.childNodes); else el.remove();
  }
  if (document.querySelector('sc-for, dc-import')) throw new Error('sc-for/dc-import not supported');
  const walker = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
  const texts = []; while (walker.nextNode()) texts.push(walker.currentNode);
  for (const t of texts) if (t.data.includes('{{')) t.data = t.data.replace(HOLE, (_, p) => { const v = look(p); return v == null || v === '__fn__' ? '' : String(v); });
  for (const el of document.body.querySelectorAll('*')) {
    for (const a of [...el.attributes]) {
      if (/^on[A-Z]/.test(a.name) || /^on[a-z]+$/.test(a.name)) { el.removeAttribute(a.name); continue; }
      if (!a.value.includes('{{')) continue;
      const whole = a.value.match(/^\s*\{\{\s*([^}]+?)\s*\}\}\s*$/);
      if (whole) {
        const v = look(whole[1]);
        if (v == null || v === false || v === '__fn__' || typeof v === 'object') el.removeAttribute(a.name);
        else el.setAttribute(a.name, String(v));
      } else el.setAttribute(a.name, a.value.replace(HOLE, (_, p) => { const v = look(p); return v == null || v === '__fn__' ? '' : String(v); }));
    }
  }
  // Inputs: the value attribute is the rendered value.
}

function walkDom({ W, H }) {
  const root = document.getElementById('__root');
  const top = root.firstElementChild;
  const R0 = root.getBoundingClientRect();
  const r = (x) => Math.round(x * 100) / 100;
  const box = (rc) => ({ x: r(rc.left - R0.left), y: r(rc.top - R0.top), w: r(rc.width), h: r(rc.height) });
  const col = (c) => {
    const m = c && c.match(/rgba?\(([\d.]+),\s*([\d.]+),\s*([\d.]+)(?:,\s*([\d.]+))?\)/);
    if (!m) return null;
    const a = m[4] === undefined ? 1 : Number(m[4]);
    if (a === 0) return null;
    const h = (n) => Math.round(Number(n)).toString(16).padStart(2, '0');
    return '#' + h(m[1]) + h(m[2]) + h(m[3]) + (a < 1 ? h(a * 255) : '');
  };
  const px = (v) => parseFloat(v) || 0;
  const radius = (v, w, h) => (String(v).endsWith('%') ? (parseFloat(v) / 100) * Math.min(w, h) : px(v));
  const SEMANTIC = new Set(['HEADER', 'NAV', 'ASIDE', 'MAIN', 'SECTION', 'FOOTER', 'FORM', 'TABLE', 'UL', 'OL', 'A', 'BUTTON', 'INPUT', 'SELECT', 'LABEL', 'H1', 'H2', 'H3']);
  const clean = (s) => s.replace(/\s+/g, ' ').trim();
  function nameOf(el) {
    const label = el.getAttribute('aria-label') || el.getAttribute('title');
    const txt = clean(el.textContent || '').slice(0, 28);
    const tag = el.tagName.toLowerCase();
    const kind = { a: 'Link', button: 'Button', input: 'Input', select: 'Select', header: 'Header', nav: 'Nav', aside: 'Sidebar', main: 'Main', section: 'Section', footer: 'Footer', form: 'Form', label: 'Label', table: 'Table', ul: 'List', ol: 'List', li: 'Item' }[tag];
    if (label) return (kind ? kind + ' · ' : '') + label;
    if (kind) return kind + (txt ? ' · ' + txt : '');
    return txt ? txt : tag;
  }
  function shadows(v) {
    if (!v || v === 'none') return [];
    return v.split(/,(?![^(]*\))/).map((s) => {
      const c = s.match(/rgba?\([^)]*\)/); const rest = s.replace(c ? c[0] : '', '').trim();
      const n = rest.replace('inset', '').trim().split(/\s+/).map(px);
      return { inset: rest.includes('inset'), color: col(c ? c[0] : 'rgb(0,0,0)'), x: n[0] || 0, y: n[1] || 0, blur: n[2] || 0, spread: n[3] || 0 };
    }).filter((s) => s.color);
  }
  function svgNode(el) {
    const rc = el.getBoundingClientRect();
    const clone = el.cloneNode(true);
    // Inline the computed paint of every shape so currentColor and inherited styles survive.
    const src = [el, ...el.querySelectorAll('*')]; const dst = [clone, ...clone.querySelectorAll('*')];
    src.forEach((s, i) => {
      const cs = getComputedStyle(s); const d = dst[i];
      if (['path', 'rect', 'circle', 'ellipse', 'line', 'polyline', 'polygon', 'text', 'tspan', 'g', 'svg', 'use'].includes(s.tagName)) {
        for (const p of ['fill', 'stroke', 'stroke-width', 'stroke-linecap', 'stroke-linejoin', 'stroke-dasharray', 'opacity', 'fill-opacity', 'stroke-opacity', 'font-size', 'font-family', 'font-weight']) {
          let v = cs.getPropertyValue(p); if (!v) continue;
          if (p === 'font-family') v = /mono/i.test(v) ? 'Liberation Mono' : 'Inter';
          if ((p === 'fill' || p === 'stroke') && v.startsWith('rgb')) v = col(v) || 'none';
          d.setAttribute(p, v);
        }
      }
    });
    clone.setAttribute('xmlns', 'http://www.w3.org/2000/svg');
    clone.setAttribute('width', r(rc.width)); clone.setAttribute('height', r(rc.height));
    clone.removeAttribute('style'); clone.removeAttribute('class');
    return { t: 'svg', name: el.getAttribute('aria-label') || 'Icon', ...box(rc), svg: clone.outerHTML };
  }
  function textRuns(el, out) {
    const cs = getComputedStyle(el);
    const pre = /^pre/.test(cs.whiteSpace);
    const lh = cs.lineHeight === 'normal' ? null : px(cs.lineHeight);
    const fam = /mono/i.test(cs.fontFamily.split(',')[0]) || /^\s*(ui-)?monospace/.test(cs.fontFamily) ? 'mono' : 'sans';
    const trunc = cs.textOverflow === 'ellipsis' && cs.overflow !== 'visible';
    const er = el.getBoundingClientRect();
    const rangeOf = (n, a, b) => { const rg = document.createRange(); rg.setStart(n, a); rg.setEnd(n, b); return rg; };
    // One text layer for the characters [a, b) of text node n, measured where the browser drew them
    // (only visible characters, so a space drawn before them moves the left edge, not the text).
    const push = (n, a, b, keepSpaces) => {
      const rg = rangeOf(n, a, b);
      const rects = [...rg.getClientRects()].filter((q) => q.width > 0 && q.height > 0);
      if (!rects.length) return;
      const bb = rg.getBoundingClientRect();
      let text = keepSpaces ? n.data.slice(a, b) : clean(n.data.slice(a, b));
      if (!text) return;
      if (cs.textTransform === 'uppercase') text = text.toUpperCase();
      const tops = [...new Set(rects.map((q) => Math.round(q.top)))];
      out.push({ t: 'text', text, ...box(bb), lines: tops.length, lineH: rects[0].height, fam,
        size: px(cs.fontSize), weight: Number(cs.fontWeight) || 400, italic: cs.fontStyle === 'italic', color: col(cs.color) || '#e7e7ea',
        lh, ls: cs.letterSpacing === 'normal' ? 0 : px(cs.letterSpacing), align: cs.textAlign, pre,
        decoration: cs.textDecorationLine && cs.textDecorationLine !== 'none' ? cs.textDecorationLine : null,
        trunc: trunc ? { w: r(Math.min(er.right, R0.right) - bb.left) } : null });
    };
    const visible = (n, a, b) => { while (a < b && /\s/.test(n.data[a])) a++; while (b > a && /\s/.test(n.data[b - 1])) b--; return [a, b]; };
    for (const n of el.childNodes) {
      if (n.nodeType !== 3 || !clean(n.data)) continue;
      if (pre) {
        // Terminal text: one layer per source line, spaces inside the line kept.
        let off = 0;
        for (const line of n.data.split('\n')) {
          const [a, b] = visible(n, off, off + line.length);
          if (b > a) push(n, a, b, true);
          off += line.length + 1;
        }
        continue;
      }
      const [s0, s1] = visible(n, 0, n.data.length);
      const rects = [...rangeOf(n, s0, s1).getClientRects()].filter((q) => q.width > 0 && q.height > 0);
      if (!rects.length) continue;
      const minLeft = Math.min(...rects.map((q) => q.left));
      if (new Set(rects.map((q) => Math.round(q.top))).size > 1 && rects[0].left > minLeft + 2) {
        // A wrapped run that starts after other inline content: its first line starts further
        // right than the rest, so each drawn line becomes its own layer.
        let start = s0, top = null;
        for (let i = s0; i < s1; i++) {
          if (/\s/.test(n.data[i])) continue;
          const t = Math.round(rangeOf(n, i, i + 1).getBoundingClientRect().top);
          if (top === null) { top = t; start = i; continue; }
          if (Math.abs(t - top) > 2) { const [a, b] = visible(n, start, i); push(n, a, b, false); start = i; top = t; }
        }
        const [a, b] = visible(n, start, s1); push(n, a, b, false);
        continue;
      }
      push(n, s0, s1, false);
    }
  }
  function visit(el, parent) {
    if (el.nodeType !== 1) return;
    const tag = el.tagName;
    if (['SCRIPT', 'STYLE', 'TITLE', 'HELMET', 'LINK', 'META', 'TEMPLATE'].includes(tag)) return;
    const cs = getComputedStyle(el);
    if (cs.display === 'none' || cs.visibility === 'hidden') return;
    const rc = el.getBoundingClientRect();
    if (tag === 'svg') { if (rc.width > 0 && rc.height > 0) parent.children.push(svgNode(el)); return; }
    const w = rc.width, h = rc.height;
    const fill = col(cs.backgroundColor);
    const bw = ['Top', 'Right', 'Bottom', 'Left'].map((s) => (cs['border' + s + 'Style'] === 'none' || cs['border' + s + 'Style'] === 'hidden' ? 0 : px(cs['border' + s + 'Width'])));
    const bc = ['Top', 'Right', 'Bottom', 'Left'].map((s) => col(cs['border' + s + 'Color']));
    const hasBorder = bw.some((x, i) => x > 0 && bc[i]);
    const sh = shadows(cs.boxShadow);
    const outline = cs.outlineStyle !== 'none' && px(cs.outlineWidth) > 0 ? { w: px(cs.outlineWidth), c: col(cs.outlineColor), off: px(cs.outlineOffset) } : null;
    const clip = cs.overflow !== 'visible' || cs.overflowX !== 'visible' || cs.overflowY !== 'visible';
    const op = Number(cs.opacity);
    const href = tag === 'A' ? el.getAttribute('href') : null;
    const visual = fill || hasBorder || sh.length || outline || op < 1 || href || SEMANTIC.has(tag) || el.hasAttribute('aria-label');
    let me = parent;
    if (visual && w > 0 && h > 0) {
      me = { t: 'frame', name: nameOf(el), tag: tag.toLowerCase(), ...box(rc), fill, clip: clip && el.children.length > 0, opacity: op < 1 ? op : null,
        border: hasBorder ? { w: bw, c: bc.find((c, i) => c && bw[i] > 0), dashed: ['Top', 'Right', 'Bottom', 'Left'].some((s) => cs['border' + s + 'Style'] === 'dashed') } : null,
        radius: ['TopLeft', 'TopRight', 'BottomRight', 'BottomLeft'].map((s) => radius(cs['border' + s + 'Radius'], w, h)),
        shadows: sh, outline, href, children: [] };
      parent.children.push(me);
    } else if ((w === 0 || h === 0) && !el.children.length && !clean(el.textContent || '')) return;
    if (tag === 'INPUT' || tag === 'SELECT') {
      const isSel = tag === 'SELECT';
      const val = isSel ? (el.options[el.selectedIndex] || {}).text || '' : el.value;
      const ph = !isSel && !val ? el.getAttribute('placeholder') || '' : '';
      const text = val || ph;
      if (text && el.type !== 'checkbox' && el.type !== 'radio') {
        const pcs = ph ? getComputedStyle(el, '::placeholder') : cs;
        const pl = px(cs.paddingLeft) + px(cs.borderLeftWidth);
        const lineH = px(cs.fontSize) * 1.21;
        me.children.push({ t: 'text', text: el.type === 'password' && val ? '•'.repeat(val.length) : text, x: r(rc.left - R0.left + pl), y: r(rc.top - R0.top + (h - lineH) / 2), w: r(w - pl - px(cs.paddingRight)), h: lineH,
          lines: 1, lineH, fam: /mono/i.test(cs.fontFamily.split(',')[0]) ? 'mono' : 'sans', size: px(cs.fontSize), weight: Number(cs.fontWeight) || 400, italic: false,
          color: col(pcs.color) || '#9a9ca3', lh: null, ls: cs.letterSpacing === 'normal' ? 0 : px(cs.letterSpacing), align: 'left', pre: false, decoration: null, trunc: { w: r(w - pl - px(cs.paddingRight) - (isSel ? 18 : 0)) } });
      }
      if (el.type === 'checkbox' || el.type === 'radio') me.children.push({ t: 'frame', name: el.type, tag: 'input', ...box(rc), fill: el.checked ? '#2dd4bf' : null, clip: false, opacity: null,
        border: { w: [1, 1, 1, 1], c: el.checked ? '#2dd4bf' : '#5b5e66', dashed: false }, radius: el.type === 'radio' ? [99, 99, 99, 99] : [3, 3, 3, 3], shadows: [], outline: null, href: null, children: [] });
      return;
    }
    textRuns(el, me.children);
    for (const c of el.children) visit(c, me);
  }
  const doc = { t: 'frame', name: 'root', x: 0, y: 0, w: W, h: H, children: [] };
  visit(top, doc);
  return { root: doc.children[0], overflowH: Math.round(top.getBoundingClientRect().height) };
}

const browser = await chromium.launch({ args: ['--font-render-hinting=none'] });
const ctx = await browser.newContext({ deviceScaleFactor: 1 });
const results = [];
for (const file of files) {
  const meta = canvas.boards[file];
  const b = parseBoard(file);
  let vals = {};
  try { vals = values(b); } catch (e) { results.push({ file, error: 'renderVals: ' + e.message }); }
  // Mono text renders in Liberation Mono so the browser measures it as FigCraft will.
  const helmet = b.helmet.replace(/&family=JetBrains\+Mono[^&"]*/g, '');
  const html = `<!doctype html><html lang="en"><head><meta charset="utf-8">
<style>@font-face{font-family:'JetBrains Mono';src:local('Liberation Mono');font-weight:100 900}
@font-face{font-family:'ui-monospace';src:local('Liberation Mono')}</style>${helmet}
<style>html,body{margin:0}#__root{width:${meta.w}px;min-height:${meta.h}px}</style></head>
<body><div id="__root">${b.body}</div></body></html>`;
  const page = await ctx.newPage();
  await page.setViewportSize({ width: meta.w, height: meta.h });
  await page.setContent(html, { waitUntil: 'networkidle', timeout: 60000 });
  await page.evaluate(resolveTemplate, vals);
  await page.evaluate(() => document.fonts.ready);
  await page.waitForTimeout(150);
  const tree = await page.evaluate(walkDom, { W: meta.w, H: meta.h });
  const shot = path.join(OUT, file.replace('.dc.html', '.browser.png'));
  await page.screenshot({ path: shot, clip: { x: 0, y: 0, width: meta.w, height: meta.h } });
  fs.writeFileSync(path.join(OUT, file.replace('.dc.html', '.json')), JSON.stringify({ file, meta, ...tree }));
  results.push({ file, ok: true, contentH: tree.overflowH, frameH: meta.h });
  await page.close();
}
await browser.close();
console.log(JSON.stringify(results));
