// HERDR REA M07: browser end-to-end tests against the real gateway + herdr-core
// (scripts/m07-gateway-run.sh with REA_GW_WEB pointing at the built app). Run with
// `npx playwright test -c e2e` from web/. Projects: Google Chrome and Playwright Firefox.
import { test, expect, Page } from '@playwright/test';
import { readFileSync, writeFileSync, mkdirSync } from 'node:fs';
import { execFileSync } from 'node:child_process';

const TOKEN = process.env.REA_SETUP_TOKEN_FILE!;
const WS = process.env.REA_WORKSPACE!;
const SHOTS = process.env.REA_SHOTS!;
const PASSWORD = 'correct horse battery staple';

test.describe.configure({ mode: 'serial' });

function watchCsp(page: Page, sink: string[]) {
  page.on('console', (m) => /Content.Security.Policy|CSP/i.test(m.text()) && sink.push(m.text()));
  page.on('pageerror', (e) => sink.push('pageerror: ' + e.message));
}

async function signIn(page: Page) {
  await page.goto('/');
  // The guard redirects asynchronously: wait for whichever screen it settles on.
  const setup = page.getByRole('heading', { name: 'Set up Herdr REA' });
  const login = page.getByRole('button', { name: 'Sign in' });
  await expect(setup.or(login).or(page.locator('.brand'))).toBeVisible({ timeout: 15000 });
  if (await setup.isVisible()) {
    await page.getByLabel('Setup token').fill(readFileSync(TOKEN, 'utf8').trim());
    await page.getByLabel('Name').fill('owner');
    await page.getByLabel(/^Password/).fill(PASSWORD);
    await page.getByRole('button', { name: 'Create owner' }).click();
  } else if (await login.isVisible()) {
    await page.getByLabel('Name').fill('owner');
    await page.getByLabel('Password').fill(PASSWORD);
    await page.getByRole('button', { name: 'Sign in' }).click();
  }
  await expect(page.locator('.brand')).toContainText('Herdr REA');
}

async function terminalText(page: Page) {
  return (await page.locator('.pane.focused .xterm-rows').innerText()).replace(/ /g, ' ');
}

test('setup, sign in, real terminal by keyboard, reload keeps the program', async ({ page, browserName }) => {
  const csp: string[] = [];
  watchCsp(page, csp);
  await signIn(page);
  await page.getByRole('button', { name: 'New terminal' }).first().click();
  await page.getByLabel(/^Folder/).fill(WS);
  await page.getByLabel(/^Name/).fill(`web-${browserName}`);
  await page.locator('.dialog').getByRole('button', { name: 'Start', exact: true }).click();
  const pane = page.locator('.pane.focused');
  await expect(pane.locator('.xterm')).toBeVisible();
  await expect(pane.locator('.overlay')).toHaveCount(0, { timeout: 15000 });
  await pane.locator('.xterm').click();
  await page.keyboard.type('echo BROWSER_$((6*7)) > typed.txt; cat typed.txt; echo $$ > pid-' + browserName + '.txt');
  await page.keyboard.press('Enter');
  await expect.poll(() => terminalText(page), { timeout: 15000 }).toContain('BROWSER_42');
  await page.keyboard.type("printf '%s\\n' 'தமிழ் ✓'");
  await page.keyboard.press('Enter');
  await expect.poll(() => terminalText(page)).toContain('தமிழ் ✓');
  const pidBefore = readFileSync(`${WS}/pid-${browserName}.txt`, 'utf8').trim();
  await page.screenshot({ path: `${SHOTS}/${browserName}-terminal.png` });

  // Reload: the browser detaches; the program keeps running; reopening shows its history.
  await page.reload();
  await expect(page.locator('.brand')).toContainText('Herdr REA');
  await page.locator('.term', { hasText: `web-${browserName}` }).click();
  await expect.poll(() => terminalText(page), { timeout: 15000 }).toContain('BROWSER_42');
  await page.locator('.pane.focused .xterm').click();
  await page.keyboard.type('echo $$');
  await page.keyboard.press('Enter');
  await expect.poll(() => terminalText(page)).toContain(pidBefore);
  expect(readFileSync(`${WS}/typed.txt`, 'utf8').trim()).toBe('BROWSER_42'); // ran once, not replayed
  expect(csp, csp.join('\n')).toEqual([]);
});

test('files, changes with an explicit commit, palette', async ({ page, browserName }) => {
  await signIn(page);
  writeFileSync(`${WS}/notes-${browserName}.txt`, 'from disk\n');
  await page.getByRole('button', { name: 'Files', exact: true }).click();
  const files = page.locator('rea-files');
  await expect(files.getByText(`notes-${browserName}.txt`)).toBeVisible();
  await files.getByText(`notes-${browserName}.txt`).click();
  await expect(files.locator('.preview pre')).toHaveText('from disk\n');
  await page.screenshot({ path: `${SHOTS}/${browserName}-files.png` });
  await page.getByRole('button', { name: 'Changes', exact: true }).click();
  const changes = page.locator('rea-changes');
  const row = changes.locator('li', { hasText: `notes-${browserName}.txt` });
  await expect(row).toBeVisible();
  await row.getByRole('button').click(); // stage
  await expect(row.locator('.badge')).toHaveText('A');
  await changes.getByLabel('Commit message').fill(`commit from ${browserName}`);
  await changes.getByRole('button', { name: 'Commit' }).click();
  await expect(changes.getByText(/^Committed /)).toBeVisible();
  expect(execFileSync('git', ['-C', WS, 'log', '-1', '--format=%s']).toString().trim()).toBe(`commit from ${browserName}`);
  await page.screenshot({ path: `${SHOTS}/${browserName}-changes.png` });
  await page.keyboard.press('Control+k');
  const command = page.getByRole('textbox', { name: 'Command' });
  await expect(command).toBeVisible();
  await command.fill('split');
  await expect(page.getByRole('dialog', { name: 'Commands' })).toContainText('Split right');
  await page.screenshot({ path: `${SHOTS}/${browserName}-palette.png` });
  await page.keyboard.press('Escape');
});

test('settings, sessions, sign out leaves nothing cached', async ({ page, browserName }) => {
  await signIn(page);
  await page.getByRole('link', { name: /Settings/ }).click();
  await expect(page.getByText('herdr-core')).toBeVisible();
  await expect(page.getByText('this one')).toBeVisible();
  await page.screenshot({ path: `${SHOTS}/${browserName}-settings.png`, fullPage: true });
  await page.getByRole('button', { name: 'Sign out' }).click();
  await expect(page).toHaveURL(/\/login/);
  // The service worker may keep app files only: no API answer, terminal output or file content.
  const cached = await page.evaluate(async () => {
    const urls: string[] = [];
    for (const k of await caches.keys()) for (const r of await (await caches.open(k)).keys()) urls.push(r.url);
    return urls;
  });
  expect(cached.filter((u) => u.includes('/api/')), cached.join('\n')).toEqual([]);
  const status = await page.evaluate(() => fetch('/api/v1/terminals').then((r) => r.status));
  expect(status).toBe(401);
});

const SIZES: [number, number, boolean][] = [
  [360, 800, true], [390, 844, true], [768, 1024, true], [1024, 768, true],
  [1366, 768, false], [1440, 900, false], [1920, 1080, false], [2560, 1440, false],
];

test('responsive layouts at the required sizes', async ({ browser, browserName }) => {
  test.skip(browserName !== 'chromium', 'one engine is enough for the layout matrix');
  mkdirSync(`${SHOTS}/responsive`, { recursive: true });
  const report: string[] = [];
  for (const [w, h, touch] of SIZES) {
    const ctx = await browser.newContext({ viewport: { width: w, height: h }, hasTouch: touch, isMobile: touch && w < 800 });
    const page = await ctx.newPage();
    await signIn(page);
    // Up to 1100 px the sidebar is a drawer: open it from the menu button first.
    if (w <= 1100) await page.locator('.menu').click({ timeout: 5000 });
    await page.locator('.term').first().click({ timeout: 5000 });
    await expect(page.locator('.pane.focused .xterm')).toBeVisible();
    const sidebar = await page.locator('.sidebar').boundingBox();
    const toolbar = await page.locator('.pane.focused .toolbar').isVisible();
    const overflow = await page.evaluate(() => document.documentElement.scrollWidth > window.innerWidth);
    report.push(`${w}x${h} sidebar=${sidebar && sidebar.x >= 0 ? 'docked' : 'drawer'} touch-keys=${toolbar} horizontal-overflow=${overflow}`);
    expect(overflow).toBe(false);
    if (w < 800) expect(toolbar).toBe(true);
    await page.waitForTimeout(400); // the drawer's slide-out animation
    await page.screenshot({ path: `${SHOTS}/responsive/${w}x${h}.png` });
    await ctx.close();
  }
  writeFileSync(`${SHOTS}/responsive/report.txt`, report.join('\n') + '\n');
});
