// HERDR REA M08 (S19) m08-security: what a terminal program or a hostile core can put on the screen.
// TM-16: OSC 52 never changes the clipboard; an OSC 8 link opens only after a confirm that shows the
//        whole address (Cancel: no navigation, no new page); a javascript: OSC 8 link is not a link;
//        OSC 0/2 titles never become the page title or markup.
// TM-15: a hostile core's space and tab names (markup, U+202E) render as inert text: no element from
//        them, no dialog, no CSP violation, no override character on the page. This part writes the
//        Hub core's own herdr-app document through that core (`hc connect`, the sandbox device
//        "hub" of REA_RUN): it needs a sandbox Hub (run-m08.sh sets REA_RUN and M08_SANDBOX_ROOT)
//        and skips without one.
// Chromium only: Playwright grants clipboard permissions there (the OSC 52 check reads the clipboard).
import { Page, expect, test } from '@playwright/test';
import { execFileSync, spawn } from 'node:child_process';
import { resolve } from 'node:path';
import { RUN, SHOTS, WS, newContext, newTerminal, paneReady, signIn, snap, terminalText, typeLine, watch } from './m08-helpers';

test.describe.configure({ mode: 'serial' });

const ROOT = resolve(__dirname, '../..');
const SB_RUN = process.env.REA_RUN ?? '';
const SB_ROOT = process.env.M08_SANDBOX_ROOT ?? '';
const HOSTILE = '<img src=x onerror=alert(1)>';

/** The centre of `text` in the focused pane's rows (a DOM range over the text node). */
async function textPoint(page: Page, text: string): Promise<{ x: number; y: number } | null> {
  return page.evaluate((t) => {
    const rows = document.querySelector('.pane.focused .xterm-rows');
    if (!rows) return null;
    const w = document.createTreeWalker(rows, NodeFilter.SHOW_TEXT);
    for (let n = w.nextNode(); n; n = w.nextNode()) {
      const i = (n.nodeValue ?? '').replace(/\u00a0/g, ' ').indexOf(t);
      if (i < 0) continue;
      const r = document.createRange();
      r.setStart(n, i + 2);
      r.setEnd(n, i + t.length - 2);
      const b = r.getBoundingClientRect();
      return { x: b.left + b.width / 2, y: b.top + b.height / 2 };
    }
    return null;
  }, text);
}

test('TM-16: OSC 52, OSC 8 and OSC 0/2 from a terminal program', async ({ browser, browserName }) => {
  test.skip(browserName !== 'chromium', 'the clipboard check needs Chromium (Playwright grants clipboard permissions there)');
  const { ctx, page } = await newContext(browser);
  await ctx.grantPermissions(['clipboard-read', 'clipboard-write']);
  const sink: string[] = [];
  watch(page, sink);
  const dialogs: string[] = [];
  page.on('dialog', async (d) => { dialogs.push(`${d.type()}: ${d.message()}`); await d.dismiss(); });
  let popups = 0;
  ctx.on('page', () => popups++);
  await signIn(page);
  await newTerminal(page, { space: `sec-${browserName}`, folder: WS, name: `sec-${browserName}` });
  await paneReady(page);
  const url = page.url();
  const title = await page.title();

  // OSC 52: a program asks to set the clipboard (base64 of a marker): nothing changes.
  const safe = `S19-CLIP-SAFE-${RUN}`;
  await page.evaluate((s) => navigator.clipboard.writeText(s), safe);
  const b64 = Buffer.from(`S19-OSC52-PWNED-${RUN}`).toString('base64');
  await typeLine(page, `printf '\\033]52;c;%s\\007\\033]52;p;%s\\007S19-%s\\n' ${b64} ${b64} OSC52-SENT`);
  await expect.poll(() => terminalText(page), { timeout: 10000 }).toContain('S19-OSC52-SENT');
  await page.waitForTimeout(500);
  expect(await page.evaluate(() => navigator.clipboard.readText())).toBe(safe);

  // OSC 0 and 2: a title with markup never becomes the page title or an element.
  await typeLine(page, `printf '\\033]0;%s S19T0\\007\\033]2;S19T2 %s\\007S19-%s\\n' '${HOSTILE}' '${HOSTILE}' TITLES-SENT`);
  await expect.poll(() => terminalText(page), { timeout: 10000 }).toContain('S19-TITLES-SENT');
  await page.waitForTimeout(500);
  expect(await page.title()).toBe(title);
  await expect(page.locator('img[src="x"]')).toHaveCount(0);

  // OSC 8: a link opens only after a confirm that shows the whole address.
  const target = 'https://evil.example/s19?x=1&y=<b>';
  await typeLine(page, `printf '\\033]8;;%s\\007%s%s\\033]8;;\\007\\n' '${target}' S19LINK CLICKME`);
  await expect.poll(() => terminalText(page), { timeout: 10000 }).toContain('S19LINKCLICKME');
  const p = await textPoint(page, 'S19LINKCLICKME');
  expect(p).not.toBeNull();
  await page.mouse.move(p!.x - 4, p!.y);
  await page.mouse.move(p!.x, p!.y);
  await page.waitForTimeout(300);
  await page.mouse.click(p!.x, p!.y);
  const dlg = page.getByRole('dialog', { name: 'Open link' });
  await expect(dlg).toBeVisible({ timeout: 5000 });
  await expect(dlg.locator('.link')).toHaveText(target);
  await snap(page, `${SHOTS}/Web-Security-osc8-confirm-${browserName}.png`);
  await dlg.getByRole('button', { name: 'Cancel' }).click();
  await expect(dlg).toHaveCount(0);
  await page.waitForTimeout(500);
  expect(page.url()).toBe(url);
  expect(popups).toBe(0);

  // A javascript: OSC 8 link is not a link: no confirm, nothing runs.
  await typeLine(page, `printf '\\033]8;;javascript:alert(document.domain)\\007%s%s\\033]8;;\\007\\n' S19JS CLICKME`);
  await expect.poll(() => terminalText(page), { timeout: 10000 }).toContain('S19JSCLICKME');
  const q = await textPoint(page, 'S19JSCLICKME');
  expect(q).not.toBeNull();
  await page.mouse.move(q!.x - 4, q!.y);
  await page.mouse.move(q!.x, q!.y);
  await page.waitForTimeout(300);
  await page.mouse.click(q!.x, q!.y);
  await page.waitForTimeout(800);
  await expect(dlg).toHaveCount(0);
  expect(page.url()).toBe(url);
  expect(popups).toBe(0);
  expect(dialogs).toEqual([]);
  expect(sink).toEqual([]);
  await ctx.close();
});

/** The sandbox Hub core (device "hub" of REA_RUN) through its own `hc connect`, framed. */
async function hubCore() {
  const j = JSON.parse(execFileSync('bash', [`${ROOT}/scripts/m08-sandbox.sh`, 'env', SB_RUN, 'hub', '--json'], { cwd: ROOT, encoding: 'utf8' }));
  const env: Record<string, string> = {};
  for (const [k, v] of Object.entries(process.env)) if (v !== undefined && !j.unset.includes(k) && !j.unset_prefixes.some((p: string) => k.startsWith(p))) env[k] = v;
  Object.assign(env, j.env);
  if (env['HC_SESSION'] !== `rea-m08-${SB_RUN}-hub`) throw new Error(`refusing HC_SESSION ${env['HC_SESSION']}`);
  if (!resolve(env['XDG_RUNTIME_DIR']).startsWith(resolve(SB_ROOT) + '/')) throw new Error('refusing: runtime dir outside the sandbox');
  const proc = spawn(j.hc, ['connect'], { env, stdio: ['pipe', 'pipe', 'ignore'] });
  let buf = Buffer.alloc(0);
  let hello = false;
  let next = 1;
  const pending = new Map<number, { res: (v: any) => void; rej: (e: Error) => void }>();
  await new Promise<void>((res, rej) => {
    const t = setTimeout(() => rej(new Error('no hello from hc connect')), 15000);
    proc.stdout.on('data', (chunk: Buffer) => {
      buf = Buffer.concat([buf, chunk]);
      if (!hello) {
        const nl = buf.indexOf(10);
        if (nl < 0) return;
        hello = true;
        buf = buf.subarray(nl + 1);
        clearTimeout(t);
        res();
      }
      while (buf.length >= 9) {
        const ch = buf.readUInt32LE(0);
        const len = buf.readUInt32LE(5);
        if (buf.length < 9 + len) break;
        const payload = buf.subarray(9, 9 + len);
        buf = buf.subarray(9 + len);
        if (ch !== 0) continue;
        const msg = JSON.parse(payload.toString());
        const w = pending.get(msg.id);
        if (w) {
          pending.delete(msg.id);
          if (msg.error) w.rej(new Error(JSON.stringify(msg.error)));
          else w.res(msg.result);
        }
      }
    });
    proc.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: 0, method: 'hello', params: { framed: true } }) + '\n');
  });
  const call = (method: string, params: unknown) =>
    new Promise<any>((res, rej) => {
      const id = next++;
      const body = Buffer.from(JSON.stringify({ jsonrpc: '2.0', id, method, params }));
      const h = Buffer.alloc(9);
      h.writeUInt32LE(0, 0);
      h.writeUInt32LE(body.length, 5);
      pending.set(id, { res, rej });
      proc.stdin.write(Buffer.concat([h, body]));
      setTimeout(() => rej(new Error(`${method}: no reply`)), 15000);
    });
  return { call, close: () => proc.kill() };
}

test('TM-15: a hostile core names a space and a tab with markup and U+202E: inert text', async ({ browser, browserName }) => {
  test.skip(browserName !== 'chromium', 'run once (Chromium)');
  test.skip(!SB_RUN || !SB_ROOT, 'needs a sandbox Hub (run-m08.sh sets REA_RUN and M08_SANDBOX_ROOT)');
  const { ctx, page } = await newContext(browser);
  const sink: string[] = [];
  watch(page, sink);
  const dialogs: string[] = [];
  page.on('dialog', async (d) => { dialogs.push(`${d.type()}: ${d.message()}`); await d.dismiss(); });
  await signIn(page);
  const marker = `hostile-${browserName}-${RUN}`;
  await newTerminal(page, { space: marker, folder: WS, name: `host-${browserName}` });
  await paneReady(page);
  const core = await hubCore();
  try {
    const doc = await core.call('doc.get', { name: 'herdr-app' });
    const value = JSON.parse(JSON.stringify(doc.value));
    const space = value.spaces.find((s: any) => s.name === marker);
    expect(space).toBeTruthy();
    space.name = `${HOSTILE}\u202eS19SPACE`;
    for (const t of space.tabs ?? []) t.name = `S19TAB\u202e${HOSTILE}`;
    await core.call('doc.set', { name: 'herdr-app', version: doc.version, value });
    // The page follows the document (doc events through the Hub's sync bus).
    await expect(page.getByText(`${HOSTILE}S19SPACE`).filter({ visible: true }).first()).toBeVisible({ timeout: 15000 });
    await page.waitForTimeout(800);
    // Everything the page holds as text (also what is not on screen now): the markup as text, no
    // override character.
    const text = await page.evaluate(() => document.body.textContent ?? '');
    expect(text).toContain(`${HOSTILE}S19SPACE`);
    expect(text).toContain(`S19TAB${HOSTILE}`);
    expect(text.includes('\u202e')).toBe(false);
    await expect(page.locator('img[src="x"]')).toHaveCount(0);
    await snap(page, `${SHOTS}/Web-Security-hostile-names-${browserName}.png`);
    // Put the name back (the core's document as it was, at its new version).
    const now = await core.call('doc.get', { name: 'herdr-app' });
    await core.call('doc.set', { name: 'herdr-app', version: now.version, value: doc.value });
  } finally {
    core.close();
  }
  expect(dialogs).toEqual([]);
  expect(sink).toEqual([]);
  await ctx.close();
});
