// HERDR REA M09 (S6, S9) m09-brand: the web shows OpTermix and its icons, and keeps what browsers
// already hold. Run it first on a fresh sandbox Hub (it screenshots the setup page before anyone
// signs up): titles and visible text on setup, Home, Pair and sign-in carry no 0.8.0 name; the
// manifest has `id: "/"`, the new name and loadable `any` and `maskable` icons of the declared size;
// favicon and apple-touch icon load; the session cookie and the `rea.*` storage keys are unchanged;
// Chromium reports the app installable.
import { expect, test, type Page } from '@playwright/test';
import { SHOTS, newContext, signIn, snap } from './m08-helpers';

const OLD = /Herdr REA|herdr-rea/i;

async function visibleText(page: Page): Promise<string> {
  return page.evaluate(() => document.body.innerText);
}

/** Width and height from a PNG's IHDR chunk. */
function pngSize(buf: Buffer): [number, number] {
  expect(buf.subarray(1, 4).toString('latin1')).toBe('PNG');
  return [buf.readUInt32BE(16), buf.readUInt32BE(20)];
}

test.describe.configure({ mode: 'serial' });

test('OpTermix text on setup, Home, Pair and sign-in; cookie and storage keys kept', async ({ browser }) => {
  const { ctx, page } = await newContext(browser);
  await page.goto('/');
  const setup = page.getByRole('heading', { name: 'Set up OpTermix' });
  const login = page.getByRole('button', { name: 'Sign in' });
  await expect(setup.or(login)).toBeVisible({ timeout: 20000 });
  if (await setup.isVisible()) {
    await expect(page).toHaveTitle('Set up · OpTermix');
    expect(await visibleText(page)).not.toMatch(OLD);
    await snap(page, `${SHOTS}/m09-web-setup.png`);
  }

  await signIn(page);
  await expect(page).toHaveTitle('OpTermix');
  await expect(page.locator('rea-shell .brand b, rea-shell .side-brand b').first()).toHaveText('OpTermix');
  // The logo glyph is the OpTermix mark: the screen frame, the prompt and the dot.
  await expect(page.locator('rea-shell .logo svg rect').first()).toBeAttached();
  await expect(page.locator('rea-shell .logo svg circle').first()).toBeAttached();
  expect(await visibleText(page)).not.toMatch(OLD);
  await snap(page, `${SHOTS}/m09-web-home.png`);

  await page.goto('/pair');
  await expect(page).toHaveTitle('Pair a device · OpTermix');
  await expect(page.getByRole('heading').first()).toBeVisible();
  expect(await visibleText(page)).not.toMatch(OLD);
  await snap(page, `${SHOTS}/m09-web-pair.png`);

  // Kept on purpose (owner decision): the cookie and the browser storage keys.
  const cookies = (await ctx.cookies()).map((c) => c.name);
  expect(cookies.some((n) => n === 'rea_session' || n === '__Host-rea_session')).toBe(true);
  expect(cookies.filter((n) => /optermix/i.test(n))).toEqual([]);
  const keys = await page.evaluate(() => [...Object.keys(localStorage), ...Object.keys(sessionStorage)]);
  expect(keys.filter((k) => /optermix/i.test(k))).toEqual([]);
  expect(keys.some((k) => k.startsWith('rea.'))).toBe(true);
  test.info().annotations.push({ type: 'storage-keys', description: [...new Set(keys)].sort().join(',') });

  // Sign out: the sign-in page.
  await page.locator('rea-shell .avatar').first().click();
  await page.getByRole('menuitem', { name: 'Sign out' }).click();
  await expect(login).toBeVisible({ timeout: 20000 });
  await expect(page).toHaveTitle('Sign in · OpTermix');
  expect(await visibleText(page)).not.toMatch(OLD);
  await snap(page, `${SHOTS}/m09-web-signin.png`);
  await ctx.close();
});

test('manifest, PWA icons, favicon and apple-touch icon', async ({ browser, browserName }) => {
  const { ctx, page } = await newContext(browser);
  await page.goto('/');
  const res = await page.request.get('/manifest.webmanifest');
  expect(res.status()).toBe(200);
  const m = await res.json();
  expect(m.id).toBe('/');
  expect(m.name).toBe('OpTermix');
  expect(m.short_name).toBe('OpTermix');
  expect(m.start_url).toBe('/');
  const purposes = new Set<string>();
  for (const icon of m.icons as { src: string; sizes: string; type: string; purpose: string }[]) {
    const r = await page.request.get('/' + icon.src);
    expect(r.status(), icon.src).toBe(200);
    expect(r.headers()['content-type'], icon.src).toContain('image/png');
    const [w, h] = pngSize(await r.body());
    expect(`${w}x${h}`, icon.src).toBe(icon.sizes);
    purposes.add(icon.purpose);
  }
  expect([...purposes].sort()).toEqual(['any', 'maskable']);
  expect((m.icons as { sizes: string; purpose: string }[]).some((i) => i.purpose === 'maskable' && i.sizes === '512x512')).toBe(true);

  const fav = await page.request.get('/favicon.ico');
  expect(fav.status()).toBe(200);
  const ico = await fav.body();
  expect(ico.readUInt16LE(2)).toBe(1); // ICO
  expect(ico.readUInt16LE(4)).toBe(3); // 16, 32, 48
  const touchHref = await page.locator('link[rel="apple-touch-icon"]').getAttribute('href');
  expect(touchHref).toBe('icons/apple-touch-icon.png');
  const touch = await page.request.get('/' + touchHref);
  expect(touch.status()).toBe(200);
  expect(pngSize(await touch.body())).toEqual([180, 180]);

  if (browserName === 'chromium') {
    const cdp = await ctx.newCDPSession(page);
    const app = await cdp.send('Page.getAppManifest');
    expect(app.errors ?? []).toEqual([]);
    const inst = await cdp.send('Page.getInstallabilityErrors');
    test.info().annotations.push({ type: 'installability-errors', description: JSON.stringify(inst.installabilityErrors) });
    // Playwright's contexts are always incognito, where Chrome never offers an install: that one
    // reason is the test browser, not the app. Any other reason (manifest, icons, scope) fails.
    expect(inst.installabilityErrors.filter((e: { errorId: string }) => e.errorId !== 'in-incognito')).toEqual([]);
  }
  await ctx.close();
});
