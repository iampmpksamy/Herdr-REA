// HERDR REA M08 (S16): shared helpers for the m08-* browser tests. They run against a sandbox
// Hub (scripts/m08-sandbox.sh hub-start, REA_GW_WEB = this app's build) and its own vendored
// herdr-core; never the person's core, data or sessions.
import { Browser, BrowserContext, Page, expect } from '@playwright/test';
import { readFileSync } from 'node:fs';
import { homedir, hostname, userInfo } from 'node:os';

export const TOKEN_FILE = process.env.REA_SETUP_TOKEN_FILE ?? '';
export const WS = process.env.REA_WORKSPACE ?? '';
export const SHOTS = process.env.REA_SHOTS ?? 'test-results/shots';
export const PASSWORD = 'correct horse battery staple';
export const USER = 'owner';
/** Terminal names are unique among live terminals: a per-run suffix keeps reruns apart. */
export const RUN = process.env.REA_RUN_ID ?? Date.now().toString(36).slice(-5);

/** Collects CSP violations and page errors (both must stay empty). */
export function watch(page: Page, sink: string[]) {
  page.on('console', (m) => /Content.Security.Policy|CSP/i.test(m.text()) && sink.push(m.text()));
  page.on('pageerror', (e) => sink.push('pageerror: ' + e.message));
}

/** Setup on first run, else sign in; lands on the signed-in shell. */
export async function signIn(page: Page) {
  await page.goto('/');
  const setup = page.getByRole('heading', { name: 'Set up OpTermix' });
  const login = page.getByRole('button', { name: 'Sign in' });
  const shell = page.locator('rea-shell');
  await expect(setup.or(login).or(shell)).toBeVisible({ timeout: 20000 });
  if (await setup.isVisible()) {
    await page.getByLabel('Setup token').fill(readFileSync(TOKEN_FILE, 'utf8').trim());
    await page.getByLabel('Username').fill(USER);
    await page.getByLabel(/^Password/).fill(PASSWORD);
    await page.getByRole('button', { name: 'Create owner' }).click();
  } else if (await login.isVisible()) {
    await page.getByLabel('Username').fill(USER);
    await page.getByLabel('Password', { exact: true }).fill(PASSWORD);
    await login.click();
  }
  await expect(shell).toBeVisible({ timeout: 20000 });
  await expect(page.getByRole('status', { name: /Status: Up to date/ }).first()).toBeVisible({ timeout: 20000 });
}

/** A browser context; `touch` makes it a phone or tablet (touch events, a coarse pointer, the
 *  mobile viewport), so the `(pointer: coarse)` rules are what the test sees (review S16 F7). */
export async function newContext(browser: Browser, viewport = { width: 1440, height: 900 }, touch = false): Promise<{ ctx: BrowserContext; page: Page }> {
  const ctx = await browser.newContext({ viewport, baseURL: process.env.REA_BASE ?? 'http://127.0.0.1:18916', ...(touch ? { hasTouch: true, isMobile: true } : {}) });
  const page = await ctx.newPage();
  return { ctx, page };
}

const escape = (s: string) => s.replace(/[.*+?^${}()|[\]\\]/g, '\\$&');
/** This host's own names, as they could appear on screen (the sandbox core runs as the person). */
const PRIVATE: [string, string][] = (
  [
    [homedir(), '~'],
    [hostname(), 'sandbox-host'],
    [userInfo().username, 'user'],
  ] as [string, string][]
).filter(([a]) => a.length >= 3);

/** Replaces the host's name, the user's name and home folder with placeholders in what the page
 *  shows (text and field values), right before a screenshot: evidence screenshots carry no
 *  personal details (review S16 F17). Nothing else on the page changes. */
export async function scrub(page: Page) {
  await page.evaluate((pairs) => {
    const res = pairs.map(([a, b]) => [new RegExp(a, 'gi'), b] as const);
    const fix = (t: string) => res.reduce((s, [re, b]) => s.replace(re, b), t);
    const w = document.createTreeWalker(document.body, NodeFilter.SHOW_TEXT);
    for (let n = w.nextNode(); n; n = w.nextNode()) {
      const t = n.nodeValue ?? '';
      const f = fix(t);
      if (f !== t) n.nodeValue = f;
    }
    for (const el of Array.from(document.querySelectorAll<HTMLInputElement | HTMLTextAreaElement>('input, textarea'))) {
      const f = fix(el.value);
      if (f !== el.value) el.value = f;
    }
  }, PRIVATE.map(([a, b]) => [escape(a), b]));
}

/** A screenshot for the evidence folder, scrubbed first. */
export async function snap(page: Page, path: string, fullPage = false) {
  // A page that is still navigating (e.g. right after signing out, seen on WebKit) drops the
  // evaluation context: wait for it to settle and scrub once more.
  for (let attempt = 0; ; attempt++) {
    try {
      await page.waitForLoadState('load');
      await scrub(page);
      break;
    } catch (e) {
      if (attempt >= 2 || !/Execution context was destroyed|navigation/i.test(String(e))) throw e;
    }
  }
  await page.screenshot({ path, fullPage });
}

/** No horizontal scrolling: neither the document nor any scroll container of the page, apart
 *  from the deliberate sideways scrollers (tables, the key row, tab and pane chips, terminals,
 *  preformatted text). Returns what scrolls (review S16 F13). */
export async function sideScrollers(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const out: string[] = [];
    const root = document.documentElement;
    if (root.scrollWidth > innerWidth) out.push(`document ${root.scrollWidth} > ${innerWidth}`);
    const named = Array.from(document.querySelectorAll<HTMLElement>('.page, .ws, .main, .content, .body, .panes, .tabview, .dialog'));
    const scrollers = Array.from(document.querySelectorAll<HTMLElement>('*')).filter((e) => /^(auto|scroll)$/.test(getComputedStyle(e).overflowX));
    for (const e of new Set([...named, ...scrollers])) {
      if (e.closest('.xterm, .table-box, .keybar, .tabbar, .paneswitch, pre')) continue;
      const cs = getComputedStyle(e);
      if (cs.overflowX === 'hidden' || cs.overflowX === 'clip' || cs.display === 'none') continue;
      if (e.scrollWidth > e.clientWidth + 1) out.push(`${e.tagName.toLowerCase()}.${String(e.className).trim().replace(/\s+/g, '.')} ${e.scrollWidth} > ${e.clientWidth}`);
    }
    return out;
  });
}

export async function noSideScroll(page: Page) {
  const s = await sideScrollers(page);
  expect.soft(s, `${new URL(page.url()).pathname}: ${s.join('; ')}`).toEqual([]);
}

/** Controls on screen smaller than 44 px (contract: touch targets are at least 44 px). A
 *  checkbox counts by its label (the label is what a finger hits). Links inside running text
 *  are exempt (WCAG 2.5.8 inline exception), and so are the terminal's own hidden helpers. */
export async function smallTargets(page: Page): Promise<string[]> {
  return page.evaluate(() => {
    const out: string[] = [];
    const sel = 'button, a[href], [role="tab"], [role="switch"], select, input:not([type="hidden"]), textarea';
    for (const el of Array.from(document.querySelectorAll<HTMLElement>(sel))) {
      if (el.closest('.xterm, .sr-only')) continue;
      if (el.matches('p a, .hint a, .foot a, li > p a, .empty a, .notice-box a')) continue;
      const r = el.getBoundingClientRect();
      const cs = getComputedStyle(el);
      if (!r.width || !r.height || cs.visibility === 'hidden') continue;
      if (r.bottom <= 0 || r.top >= innerHeight || r.right <= 0 || r.left >= innerWidth) continue;
      const label = el.matches('input[type="checkbox"]') ? el.closest('label') : null;
      const h = Math.max(r.height, label?.getBoundingClientRect().height ?? 0);
      if (h < 43.5) {
        const name = (el.getAttribute('aria-label') || el.textContent || (el as HTMLInputElement).placeholder || '').trim().replace(/\s+/g, ' ').slice(0, 40);
        out.push(`${el.tagName.toLowerCase()}${el.className ? '.' + String(el.className).trim().replace(/\s+/g, '.') : ''} "${name}" ${Math.round(h)} px`);
      }
    }
    return out;
  });
}

/** Every control on screen is a 44 px target, with a coarse pointer (a touch context). A soft
 *  check: the test goes on and reports every screen's misses at its end. */
export async function touchTargets(page: Page) {
  expect(await page.evaluate(() => matchMedia('(pointer: coarse)').matches)).toBe(true);
  const small = await smallTargets(page);
  expect.soft(small, `${new URL(page.url()).pathname}: ${small.join('; ')}`).toEqual([]);
}

/** The visible text of the focused terminal pane (non-breaking spaces as spaces). */
export async function terminalText(page: Page, scope = '.pane.focused') {
  const rows = page.locator(`${scope} .xterm-rows`).first();
  return ((await rows.innerText().catch(() => '')) ?? '').replace(/ /g, ' ');
}

/** Waits until the focused pane's stream is open. */
export async function paneReady(page: Page, scope = '.pane.focused') {
  await expect(page.locator(`${scope} .xterm`).first()).toBeVisible({ timeout: 20000 });
  await expect(page.locator(`${scope} .overlay`)).toHaveCount(0, { timeout: 20000 });
}

/** New terminal in a new space through the launcher; returns the space URL. */
export async function newTerminal(page: Page, opts: { space?: string; name?: string; folder?: string; where?: string } = {}) {
  await page.getByRole('button', { name: 'New terminal' }).filter({ visible: true }).first().click();
  const dlg = page.getByRole('dialog', { name: 'New terminal' });
  await expect(dlg).toBeVisible();
  if (opts.where) await dlg.getByLabel('Where').selectOption(opts.where);
  if (opts.space !== undefined && (await dlg.getByLabel('Space name (optional)').count())) await dlg.getByLabel('Space name (optional)').fill(opts.space);
  if (opts.folder) await dlg.getByLabel('Folder (optional, absolute)').fill(opts.folder);
  if (opts.name) await dlg.getByLabel('Terminal name (optional)').fill(`${opts.name}-${RUN}`);
  await dlg.getByRole('button', { name: 'Start', exact: true }).click();
  await expect(dlg).toHaveCount(0, { timeout: 20000 });
  await page.waitForURL(/\/spaces\/[^/]+\/[^/]+\/[^/?]+|\/t\//, { timeout: 20000 });
  return page.url();
}

/** Types a line into the focused pane and presses Enter. */
export async function typeLine(page: Page, line: string, scope = '.pane.focused') {
  await page.locator(`${scope} .xterm`).first().click();
  await page.keyboard.type(line);
  await page.keyboard.press('Enter');
}

/** A JSON-friendly Hub call from the page (same-origin cookie and the CSRF token). */
export async function hub(page: Page, method: string, path: string, body?: unknown): Promise<{ status: number; json: any }> {
  return page.evaluate(
    async ([method, path, body]) => {
      const me = await (await fetch('/api/v1/auth/me', { credentials: 'same-origin' })).json();
      const r = await fetch(path as string, {
        method: method as string,
        credentials: 'same-origin',
        headers: { 'content-type': 'application/json', 'x-csrf-token': me.csrf },
        body: body === undefined ? undefined : JSON.stringify(body),
      });
      return { status: r.status, json: await r.json().catch(() => null) };
    },
    [method, path, body] as const,
  );
}

/** Turns the mouse wheel with the pointer over the middle of the window, as a person does.
 *  (Playwright's own clicks scroll by script first, which also works on a page that does not
 *  scroll for a person: a test of scrolling has to turn the wheel itself; see m10-scroll.) */
export async function wheel(page: Page, by: number) {
  const size = page.viewportSize()!;
  await page.mouse.move(Math.round(size.width / 2), Math.round(size.height / 2));
  await page.mouse.wheel(0, by);
  await page.waitForTimeout(250);
}
