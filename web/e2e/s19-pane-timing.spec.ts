// HERDR REA M08 S19 (performance): how long a second browser takes to show a space's panes after
// it opens the space. This is the m08-sync step (spec line 72) that once waited more than 15 s in a
// CI Firefox run (PR #62, run 46102454243 attempt 1: 0 panes after 15 s). Measurement only: it runs
// when REA_PANE_TIMING=<out.json> is set, and is skipped otherwise (CI runs every spec in e2e/).
//
//   REA_PANE_TIMING=<out.json> [REA_PANE_ROUNDS=20] [REA_PANE_SW=allow|block] \
//     HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 1800 bash web/e2e/run-m08.sh <run> <port> chrome s19-pane-timing
//
// Cold rounds repeat m08-sync's order: browser B is a NEW context (nothing cached; its service
// worker installs as on a first visit), signs in and waits on /spaces; browser A starts a terminal
// in a new space, B sees the space's link appear live, A splits it (2 panes), and B clicks the link
// right away. Warm rounds: one B context, already showing the app, opens each space again from
// /spaces. Times are taken inside B's page with performance.now(): the click on the link, the
// router's pushState, the first and the second `.pane` element in the DOM (a MutationObserver), the
// JS chunks fetched after the click (resource timing) and whether a service worker controlled the
// page at the click; what the press and the release of the click hit; and a timeline of the Spaces
// list (its Unplaced rows, page height, scroll position). Raw samples go to REA_PANE_TIMING;
// percentiles come from scripts/m08/measure.mjs.
//
// Finding (S19): the panes render 100-220 ms after a click that reaches the link. Locally, Firefox
// reproduced a click that reached no link: B's list flashed an "Unplaced" row for the split's new
// terminal (123-267 ms in 100 cold rounds before the fix, until B had read the new layout); on a
// list scrolled to its end the row's removal moved the rows between the press (on the new space)
// and the release (on the space above), so the click went to their common parent. That is the most
// likely cause of the CI wait (CI kept no evidence of browser B). Fixed in the web app
// (WorkspaceStore UNPLACED_GRACE_MS); this spec now also fails when an Unplaced row appears within
// 1 s of a cold click (warm rounds make no split, so they cannot show it).
import { BrowserContext, Page, expect, test } from '@playwright/test';
import { writeFileSync } from 'node:fs';
import { RUN, WS, newContext, newTerminal, paneReady, signIn } from './m08-helpers';

const OUT = process.env.REA_PANE_TIMING ?? '';
const ROUNDS = Number(process.env.REA_PANE_ROUNDS ?? 20);
const SW = (process.env.REA_PANE_SW ?? 'allow') === 'block' ? 'block' : 'allow';

test.skip(!OUT, 'measurement only: set REA_PANE_TIMING=<out.json>');
test.describe.configure({ mode: 'serial' });

/** Installed before any page script: stamps for one armed click, what an armed click hit, and a
 *  timeline of the Spaces list's layout (its unplaced-terminal rows, the page height, the scroll
 *  position) to tell a click that missed its link from a slow page. */
function instrument() {
  const w = window as any;
  w.__pt = { armed: false };
  w.__layout = [];
  const describe = (el: Element | null) => (el ? `${el.tagName.toLowerCase()}${el.className && typeof el.className === 'string' ? '.' + el.className.trim().split(/\s+/).join('.') : ''} "${(el.textContent ?? '').trim().replace(/\s+/g, ' ').slice(0, 40)}"` : null);
  // The press and the release of an armed click: a click event goes to their common ancestor, so a
  // row that moves between the two makes a click that hits no link.
  for (const kind of ['mousedown', 'mouseup']) {
    document.addEventListener(
      kind,
      (e) => {
        if (!w.__pt.armed) return;
        const me = e as MouseEvent;
        const a = (e.target as Element | null)?.closest?.('a');
        (w.__pt.presses ??= []).push({ kind, at: performance.now(), target: describe(e.target as Element), href: a?.getAttribute('href') ?? null, y: Math.round(me.clientY), scroll_y: Math.round(scrollY), page_h: document.documentElement.scrollHeight });
      },
      true,
    );
  }
  document.addEventListener(
    'click',
    (e) => {
      const a = (e.target as Element | null)?.closest?.('a');
      if (w.__pt.armed && !a) {
        const me = e as MouseEvent;
        (w.__pt.misses ??= []).push({ at: performance.now(), target: describe(e.target as Element), x: Math.round(me.clientX), y: Math.round(me.clientY), scroll_y: Math.round(scrollY), page_h: document.documentElement.scrollHeight });
      }
      if (!w.__pt.armed || !a) return;
      w.__pt.armed = false;
      w.__pt.click = performance.now();
      w.__pt.href = a.getAttribute('href');
      w.__pt.sw_controlled = !!navigator.serviceWorker?.controller;
      w.__pt.panes_at_click = document.querySelectorAll('.pane').length;
    },
    true,
  );
  const push = history.pushState.bind(history);
  history.pushState = function (...args: any[]) {
    if (w.__pt.click !== undefined && w.__pt.push === undefined) w.__pt.push = performance.now();
    return push(...(args as [any, string, string?]));
  };
  let last = '';
  const tick = () => {
    if (location.pathname === '/spaces') {
      const n = document.querySelectorAll('rea-spaces a.item[href^="/t/"]').length;
      const key = `${n}:${document.documentElement.scrollHeight}:${Math.round(scrollY)}`;
      if (key !== last) {
        last = key;
        w.__layout.push({ at: performance.now(), unplaced_rows: n, page_h: document.documentElement.scrollHeight, scroll_y: Math.round(scrollY) });
        if (w.__layout.length > 400) w.__layout.splice(0, 200);
      }
    }
    if (w.__pt.click === undefined) return;
    const n = document.querySelectorAll('.pane').length;
    if (n >= 1 && w.__pt.pane1 === undefined) w.__pt.pane1 = performance.now();
    if (n >= 2 && w.__pt.pane2 === undefined) w.__pt.pane2 = performance.now();
  };
  new MutationObserver(tick).observe(document, { subtree: true, childList: true });
}

async function arm(page: Page) {
  await page.evaluate(() => {
    (window as any).__pt = { armed: true, armed_at: performance.now() };
  });
}

/** What B's page recorded for the last armed click, relative to the click. */
async function collect(page: Page) {
  return page.evaluate(async () => {
    const t = (window as any).__pt;
    const rel = (x: number | undefined) => (x === undefined ? null : Math.round((x - t.click) * 10) / 10);
    const chunks = performance
      .getEntriesByType('resource')
      .filter((e) => e.startTime >= t.click - 1 && /\.js$/.test(new URL(e.name).pathname))
      .map((e) => {
        const r = e as PerformanceResourceTiming;
        return { file: new URL(r.name).pathname, start_ms: Math.round((r.startTime - t.click) * 10) / 10, duration_ms: Math.round(r.duration * 10) / 10, via_worker: r.workerStart > 0, transfer: r.transferSize };
      });
    const reg = await navigator.serviceWorker?.getRegistration().catch(() => undefined);
    const ref = t.click ?? t.armed_at;
    const layout = ((window as any).__layout as any[]).filter((x) => x.at >= ref - 3000 && x.at <= ref + 1000).map((x) => ({ ...x, at: Math.round(x.at - ref) }));
    return {
      clicked_link: t.click !== undefined,
      missed_clicks: (t.misses ?? []).map((m: any) => ({ ...m, at: Math.round(m.at - t.armed_at) })),
      presses: (t.presses ?? []).map((m: any) => ({ ...m, at: Math.round(m.at - t.armed_at) })),
      layout_around_click: layout,
      href: t.href ?? null,
      page_age_ms: t.click === undefined ? null : Math.round(t.click),
      sw_controlled_at_click: t.sw_controlled ?? null,
      sw_now: reg ? (reg.active?.state ?? reg.installing?.state ?? reg.waiting?.state ?? 'none') : 'none',
      panes_at_click: t.panes_at_click ?? null,
      push_ms: rel(t.push),
      pane1_ms: rel(t.pane1),
      pane2_ms: rel(t.pane2),
      chunks,
    };
  });
}

/** B's page errors and console errors (a failed lazy chunk would show here), with B's URL. */
async function bContext(browser: any): Promise<{ ctx: BrowserContext; page: Page; errors: string[] }> {
  const ctx: BrowserContext = await browser.newContext({ viewport: { width: 1440, height: 900 }, baseURL: process.env.REA_BASE, serviceWorkers: SW });
  await ctx.addInitScript(instrument);
  const page = await ctx.newPage();
  const errors: string[] = [];
  page.on('pageerror', (e) => errors.push(`pageerror: ${e.message}`.slice(0, 300)));
  page.on('console', (m) => m.type() === 'error' && errors.push(`console: ${m.text()}`.slice(0, 300)));
  return { ctx, page, errors };
}

test('a second browser opens a space: time to the first and second pane', async ({ browser, browserName }) => {
  test.setTimeout(ROUNDS * 2 * 45_000 + 120_000);
  const started = new Date().toISOString();
  const a = await newContext(browser);
  await signIn(a.page);
  const cold: any[] = [];
  const spaces: string[] = [];
  for (let i = 1; i <= ROUNDS; i++) {
    const b = await bContext(browser);
    await signIn(b.page);
    await b.page.goto('/spaces');
    await expect(b.page.getByRole('heading', { name: 'Spaces' })).toBeVisible();
    const name = `pt-${browserName}-${RUN}-${SW}-${i}`;
    await newTerminal(a.page, { space: name, folder: WS });
    await paneReady(a.page);
    const link = b.page.getByRole('link', { name: new RegExp(`^${name}(\\s|$)`) });
    await expect(link).toBeVisible({ timeout: 15000 });
    await a.page.getByRole('button', { name: 'Split right' }).filter({ visible: true }).first().click();
    await expect(a.page.locator('.pane')).toHaveCount(2, { timeout: 15000 });
    const box = await link.boundingBox();
    await arm(b.page);
    const t0 = Date.now();
    await link.click();
    let ok = true;
    try {
      await expect(b.page.locator('.pane')).toHaveCount(2, { timeout: 30000 });
    } catch {
      ok = false;
    }
    const wall = Date.now() - t0;
    const link_box = box && { x: Math.round(box.x), y: Math.round(box.y), w: Math.round(box.width), h: Math.round(box.height) };
    cold.push({ round: i, kind: 'cold', ok, wall_click_to_two_panes_ms: wall, link_box_before_click: link_box, url_after: new URL(b.page.url()).pathname.split('/').length > 2 ? '/spaces/<machine>/<space>' : new URL(b.page.url()).pathname, errors: [...b.errors], ...(await collect(b.page)) });
    spaces.push(name);
    await b.ctx.close();
  }
  // Warm: one B context that already shows the app opens every space again from /spaces.
  const warm: any[] = [];
  const b = await bContext(browser);
  await signIn(b.page);
  for (let i = 0; i < spaces.length; i++) {
    // In-app navigation (no document load): the space page's chunk stays loaded.
    await b.page.getByRole('navigation', { name: 'Main' }).getByRole('link', { name: 'Spaces' }).click();
    await expect(b.page.getByRole('heading', { name: 'Spaces' })).toBeVisible();
    const link = b.page.getByRole('link', { name: new RegExp(`^${spaces[i]}(\\s|$)`) });
    await expect(link).toBeVisible({ timeout: 15000 });
    await arm(b.page);
    const t0 = Date.now();
    await link.click();
    let ok = true;
    try {
      await expect(b.page.locator('.pane')).toHaveCount(2, { timeout: 30000 });
    } catch {
      ok = false;
    }
    warm.push({ round: i + 1, kind: 'warm', ok, wall_click_to_two_panes_ms: Date.now() - t0, url_after: new URL(b.page.url()).pathname.split('/').length > 2 ? '/spaces/<machine>/<space>' : new URL(b.page.url()).pathname, errors: b.errors.splice(0), ...(await collect(b.page)) });
  }
  await b.ctx.close();
  await a.ctx.close();
  const flat = [...cold, ...warm].map((r) => ({ ...r, chunks: r.chunks.length, chunk_ms: r.chunks.reduce((m: number, c: any) => Math.max(m, c.start_ms + c.duration_ms), 0) }));
  writeFileSync(
    OUT,
    JSON.stringify(
      { what: 'second browser: click on a space link -> panes in the DOM (ms, B page clock)', label: 'newly executed', browser: browserName, service_workers: SW, rounds: ROUNDS, started, finished: new Date().toISOString(), cold, warm, flat },
      null,
      1,
    ),
  );
  expect(cold.filter((r) => !r.ok).length + warm.filter((r) => !r.ok).length, 'rounds without 2 panes in 30 s').toBe(0);
  const flashes = cold.filter((r) => r.layout_around_click.some((x: any) => x.at > -1000 && x.unplaced_rows > 0)).map((r) => r.round);
  expect(flashes, 'cold rounds where an Unplaced row appeared within 1 s of the click (the list moved under the pointer)').toEqual([]);
});
