// HERDR REA M07 behaviour that still applies in M08, on the M08 web (S16): Files and Changes
// with an explicit commit, the command palette, account sessions, sign-out leaving nothing
// cached, and layouts at the M07 sizes. Setup, typing and reload-without-replay are in
// m08-sync.spec.ts. Runs against a sandbox Hub (see m08-helpers.ts).
import { expect, test } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { SHOTS, WS, newContext, newTerminal, paneReady, sideScrollers, signIn, snap } from './m08-helpers';

test.describe.configure({ mode: 'serial' });

test('files, changes with an explicit commit, palette', async ({ browser, browserName }) => {
  if (!existsSync(`${WS}/.git`)) {
    execFileSync('git', ['-C', WS, 'init', '-q']);
    execFileSync('git', ['-C', WS, 'config', 'user.email', 'e2e@example.invalid']);
    execFileSync('git', ['-C', WS, 'config', 'user.name', 'e2e']);
  }
  writeFileSync(`${WS}/notes-${browserName}.txt`, 'from disk\n');
  const { ctx, page } = await newContext(browser);
  await signIn(page);
  await newTerminal(page, { space: `files-${browserName}`, folder: WS });
  await paneReady(page);
  await page.getByRole('button', { name: 'Files', exact: true }).click();
  const files = page.locator('rea-files');
  await expect(files.getByText(`notes-${browserName}.txt`)).toBeVisible({ timeout: 15000 });
  await files.getByText(`notes-${browserName}.txt`).click();
  await expect(files.locator('.preview pre')).toHaveText('from disk\n');
  await snap(page, `${SHOTS}/Web-Workspace-files-${browserName}.png`);
  await page.getByRole('button', { name: 'Changes', exact: true }).click();
  const changes = page.locator('rea-changes');
  const row = changes.locator('li', { hasText: `notes-${browserName}.txt` });
  await expect(row).toBeVisible({ timeout: 15000 });
  await row.getByRole('button').click(); // stage
  await expect(row.locator('.badge')).toHaveText('A');
  await changes.getByLabel('Commit message').fill(`commit from ${browserName}`);
  await changes.getByRole('button', { name: 'Commit' }).click();
  await expect(changes.getByText(/^Committed /)).toBeVisible();
  expect(execFileSync('git', ['-C', WS, 'log', '-1', '--format=%s']).toString().trim()).toBe(`commit from ${browserName}`);
  await snap(page, `${SHOTS}/Web-Workspace-changes-${browserName}.png`);
  await page.keyboard.press('Control+k');
  const command = page.getByRole('combobox', { name: 'Command' });
  await expect(command).toBeVisible();
  await command.fill('split');
  await expect(page.getByRole('dialog', { name: 'Commands' })).toContainText('Split right');
  await snap(page, `${SHOTS}/Desktop-Palette-web-${browserName}.png`);
  await page.keyboard.press('Escape');
  await ctx.close();
});

test('settings, sessions, sign out leaves nothing cached', async ({ browser, browserName }) => {
  const { ctx, page } = await newContext(browser);
  await signIn(page);
  await page.goto('/settings/account');
  await expect(page.getByText('This browser', { exact: true })).toBeVisible({ timeout: 15000 });
  await snap(page, `${SHOTS}/Web-Settings-sessions-${browserName}.png`, true);
  // Nothing secret in localStorage: the view state and which tab uses which (random, not
  // secret) client id; nothing else.
  const keys = await page.evaluate(() => Object.keys(localStorage));
  expect(keys.filter((k) => k !== 'rea.view.v1' && k !== 'rea.tabs.v1')).toEqual([]);
  const tabs = await page.evaluate(() => JSON.parse(localStorage.getItem('rea.tabs.v1') ?? '{}'));
  for (const [k, v] of Object.entries(tabs)) {
    expect(k).toMatch(/^cl_[0-9a-z]{26}$/);
    expect(Object.keys(v as object).sort()).toEqual(['at', 'owner']);
  }
  await page.getByRole('button', { name: 'Sign out' }).filter({ visible: true }).first().click();
  await expect(page).toHaveURL(/\/login/);
  // Sign-out routes to /login, then does a full load of /login (api.logout): read the caches once
  // that load has settled, retrying if it lands mid-read.
  const readCaches = () =>
    page.evaluate(async () => {
      const urls: string[] = [];
      for (const k of await caches.keys()) for (const r of await (await caches.open(k)).keys()) urls.push(r.url);
      return urls;
    });
  let cached: string[] = [];
  for (let i = 0; ; i++) {
    await page.waitForLoadState('load');
    try {
      cached = await readCaches();
      break;
    } catch (e) {
      if (i >= 4 || !/context was destroyed|navigat/i.test(String(e))) throw e;
      await page.waitForTimeout(250);
    }
  }
  // The service worker may keep app files only: no API answer, terminal output or file content.
  expect(cached.filter((u) => u.includes('/api/')), cached.join('\n')).toEqual([]);
  // Through the context (same cookies), so a late navigation of the page cannot destroy the call.
  expect((await page.request.get('/api/v2/terminals')).status()).toBe(401);
  await ctx.close();
});

const SIZES: [number, number, boolean][] = [
  [360, 800, true], [390, 844, true], [768, 1024, true], [1024, 768, true],
  [1366, 768, false], [1440, 900, false], [1920, 1080, false], [2560, 1440, false],
];

test('responsive layouts at the M07 sizes', async ({ browser, browserName }) => {
  mkdirSync(`${SHOTS}/responsive`, { recursive: true });
  const report: string[] = [];
  for (const [w, h, touch] of SIZES) {
    const ctx = await browser.newContext({ viewport: { width: w, height: h }, hasTouch: touch, isMobile: touch, baseURL: process.env.REA_BASE });
    const page = await ctx.newPage();
    await signIn(page);
    await page.goto('/spaces');
    await page.locator('a.item').first().click({ timeout: 15000 });
    await expect(page.locator('.xterm').first()).toBeVisible({ timeout: 20000 });
    const layout = await page.evaluate(() => ({
      top: !!document.querySelector('header.topnav') && getComputedStyle(document.querySelector('header.topnav')!).display !== 'none',
      side: getComputedStyle(document.querySelector('aside.side')!).display !== 'none',
      tabs: getComputedStyle(document.querySelector('rea-bottom-tabs')!).display !== 'none',
      keys: !!document.querySelector('.keybar.show'),
    }));
    // The document and every page scroller (review S16 F13).
    const scrollers = await sideScrollers(page);
    report.push(`${w}x${h} ${JSON.stringify({ ...layout, sideScroll: scrollers })}`);
    expect(scrollers, scrollers.join('\n')).toEqual([]);
    if (w <= 760) expect(layout.keys).toBe(true);
    if (w > 1180) expect(layout.top).toBe(true);
    else if (w > 760) expect(layout.side).toBe(true);
    await snap(page, `${SHOTS}/responsive/${w}x${h}-${browserName}.png`);
    await ctx.close();
  }
  writeFileSync(`${SHOTS}/responsive/report-${browserName}.txt`, report.join('\n') + '\n');
});
