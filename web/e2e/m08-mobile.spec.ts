// HERDR REA M08 (S16) m08-mobile: the shell at the four design sizes. 390x844 (a touch phone):
// bottom tabs (Spaces, Agents, Machines, Settings), no sidebar, every control on screen a 44 px
// target; 768x1024 and 1180x820 (touch tablets): the docked 300 px sidebar, no drawer, 44 px
// targets; 1440x900: the top nav. No horizontal scroll anywhere, in the document or in any page
// scroller. Screenshots are named after the UI/UX v1 frames they correspond to.
import { Page, expect, test } from '@playwright/test';
import { SHOTS, WS, newContext, newTerminal, noSideScroll, paneReady, signIn, snap, touchTargets } from './m08-helpers';

test.describe.configure({ mode: 'serial' });

async function shot(page: Page, name: string, full = false) {
  await page.waitForTimeout(300);
  await snap(page, `${SHOTS}/${name}.png`, full);
}

test('390x844 touch phone: bottom tabs, Spaces first, 44 px targets on every screen', async ({ browser, browserName }) => {
  const { ctx, page } = await newContext(browser, { width: 390, height: 844 }, true);
  await page.goto('/login');
  await expect(page.getByRole('heading', { name: 'Sign in to your Hub' })).toBeVisible();
  await touchTargets(page);
  await shot(page, `Mobile-Login-${browserName}`);
  await signIn(page);
  await expect(page).toHaveURL(/\/spaces$/);
  const tabs = page.getByRole('navigation', { name: 'Tabs' });
  await expect(tabs).toBeVisible();
  await expect(tabs.getByRole('link')).toHaveText([/Spaces/, /Agents/, /Machines/, /Settings/]);
  await expect(page.locator('aside.side')).toBeHidden();
  await expect(page.locator('header.topnav')).toBeHidden();
  await noSideScroll(page);
  await touchTargets(page);
  await shot(page, `Mobile-Spaces-${browserName}`);
  for (const [link, frame, path] of [
    ['Agents', 'Mobile-Agents', /\/agents$/],
    ['Machines', 'Mobile-Machines', /\/machines$/],
    ['Settings', 'Mobile-Settings', /\/settings\/menu$/],
  ] as const) {
    await tabs.getByRole('link', { name: link }).click();
    await expect(page).toHaveURL(path);
    await page.waitForTimeout(300);
    await noSideScroll(page);
    await touchTargets(page);
    await shot(page, `${frame}-${browserName}`);
  }
  // Settings sections have a back button on phones.
  for (const section of [/Synchronization/, /Server connection/, /Shared preferences/]) {
    await page.goto('/settings/menu');
    await page.getByRole('link', { name: section }).first().click();
    await expect(page.getByRole('link', { name: 'Back to settings' })).toBeVisible();
    await page.waitForTimeout(300);
    await noSideScroll(page);
    await touchTargets(page);
  }
  await page.goto('/pair');
  await noSideScroll(page);
  await touchTargets(page);
  await shot(page, `Mobile-Pair-${browserName}`);
  // The plus opens the launcher (Terminal/Agent and Split toggles, fields: 44 px too).
  await page.goto('/spaces');
  await page.getByRole('button', { name: 'New terminal' }).filter({ visible: true }).first().click();
  await expect(page.getByRole('dialog', { name: 'New terminal' })).toBeVisible();
  await touchTargets(page);
  await page.getByRole('dialog', { name: 'New terminal' }).getByRole('button', { name: 'Cancel' }).click();
  await expect(page.getByRole('dialog', { name: 'New terminal' })).toHaveCount(0);
  // The space opens immersive (no bottom tabs) with the key bar and the lease banner.
  await newTerminal(page, { space: `m-${browserName}`, folder: WS });
  await expect(page.locator('.xterm').first()).toBeVisible({ timeout: 20000 });
  await expect(tabs).toBeHidden();
  await expect(page.locator('.keybar.show')).toBeVisible();
  await expect(page.getByRole('link', { name: 'Back to spaces' })).toBeVisible();
  await expect(page.getByRole('button', { name: 'Fit to this screen' })).toBeVisible({ timeout: 15000 });
  // The key row scrolls sideways; Split and Aa (show keyboard) stay fully in view (review S16 F10).
  for (const name of ['Show keyboard', 'Split']) {
    const b = (await page.locator('.keybar.show').getByRole('button', { name, exact: true }).boundingBox())!;
    expect(b.x).toBeGreaterThanOrEqual(0);
    expect(b.x + b.width).toBeLessThanOrEqual(390);
  }
  await noSideScroll(page);
  await touchTargets(page);
  await shot(page, `Mobile-Terminal-own-${browserName}`);
  await ctx.close();
});

for (const [w, h, frame] of [
  [768, 1024, 'Tablet-Home'],
  [1180, 820, 'Tablet'],
] as const) {
  test(`${w}x${h} touch tablet: the docked 300 px sidebar, no top nav, no drawer, 44 px targets`, async ({ browser, browserName }) => {
    const { ctx, page } = await newContext(browser, { width: w, height: h }, true);
    await signIn(page);
    const side = page.locator('aside.side');
    await expect(side).toBeVisible();
    expect(Math.round((await side.boundingBox())!.width)).toBe(300);
    await expect(page.locator('header.topnav')).toBeHidden();
    await expect(page.getByRole('navigation', { name: 'Tabs' })).toBeHidden();
    await noSideScroll(page);
    await touchTargets(page);
    await shot(page, `${frame}-${browserName}`);
    await newTerminal(page, { space: `t${w}-${browserName}`, folder: WS });
    await paneReady(page);
    await expect(side).toBeVisible();
    await page.getByRole('button', { name: 'Split right' }).filter({ visible: true }).first().click();
    await expect(page.locator('.pane')).toHaveCount(2, { timeout: 15000 });
    await page.waitForTimeout(300);
    await noSideScroll(page);
    await touchTargets(page);
    await shot(page, `${frame === 'Tablet' ? 'Tablet-Split' : 'Tablet-Home-space'}-${browserName}`);
    await ctx.close();
  });
}

test('1440x900 web: the top nav, home, workspace, machines, settings', async ({ browser, browserName }) => {
  const { ctx, page } = await newContext(browser, { width: 1440, height: 900 });
  await page.goto('/login');
  await shot(page, `Web-Login-${browserName}`);
  await signIn(page);
  const nav = page.locator('header.topnav');
  await expect(nav).toBeVisible();
  await expect(nav.getByRole('navigation', { name: 'Main' }).getByRole('link')).toHaveText(['Home', 'Spaces', /Agents/, 'Machines']);
  await expect(page.locator('aside.side')).toBeHidden();
  await expect(page.getByRole('heading', { name: /^Good (morning|afternoon|evening)/ })).toBeVisible();
  await noSideScroll(page);
  await shot(page, `Web-home-${browserName}`, true);
  await page.goto('/machines');
  await expect(page.getByRole('heading', { name: 'Machines' })).toBeVisible();
  await shot(page, `Admin-Overview-machines-${browserName}`, true);
  await page.goto('/settings/sync');
  await shot(page, `Web-Settings-sync-${browserName}`, true);
  await page.goto('/admin');
  await expect(page).toHaveURL(/\/settings\/account$/);
  await shot(page, `Web-Settings-account-${browserName}`, true);
  await ctx.close();
});
