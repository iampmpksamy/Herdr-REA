// OpTermix (after 0.11.0) m10-scroll: a page taller than the window scrolls inside the window.
// Found by the owner: on Pair a device, "Approve device" lay below the window and the page did
// not scroll; only zooming the browser out reached it. The rule that gives a page the height left
// under the top bar was in the shell's scoped styles and matched no page, so every page was as
// tall as its content while the body does not scroll. No test saw it: Playwright scrolls an
// element into view by script before it clicks, which works where a person's wheel does not.
// This spec therefore measures and turns the wheel itself, and never lets Playwright scroll.
import { expect, test, type Page } from '@playwright/test';
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { PASSWORD, RUN, hub, newContext, signIn } from './m08-helpers';

const BASE = process.env.REA_BASE ?? 'http://127.0.0.1:18788';

test.describe.configure({ mode: 'serial' });

async function confirmPassword(page: Page) {
  const dlg = page.getByRole('dialog', { name: 'Confirm your password' });
  await dlg.waitFor({ state: 'visible', timeout: 3000 }).catch(() => {});
  if (await dlg.isVisible().catch(() => false)) {
    await dlg.getByLabel('Password').fill(PASSWORD);
    await dlg.getByRole('button', { name: 'Confirm' }).click();
    await expect(dlg).toHaveCount(0);
  }
}

/** The page's own box and what the window gives it. */
const box = (page: Page) =>
  page.evaluate(() => {
    const content = document.querySelector<HTMLElement>('rea-shell .content')!;
    const host = Array.from(content.children).find((c) => c.tagName !== 'ROUTER-OUTLET' && !c.classList.contains('offline')) as HTMLElement;
    const pg = host.querySelector<HTMLElement>('.page')!;
    return { window: innerHeight, content: content.clientHeight, host: host.clientHeight, page: pg.clientHeight, inside: pg.scrollHeight, top: pg.scrollTop, bodyScrolled: document.scrollingElement!.scrollTop };
  });

/** Turns the wheel with the pointer over the middle of the page, as a person would. */
async function wheel(page: Page, by: number) {
  const size = page.viewportSize()!;
  await page.mouse.move(Math.round(size.width / 2), Math.round(size.height / 2));
  await page.mouse.wheel(0, by);
  await page.waitForTimeout(250);
}

test('a page is as tall as the window lets it be, and scrolls inside it', async ({ browser }) => {
  const { ctx, page } = await newContext(browser, { width: 1280, height: 560 });
  await signIn(page);
  for (const path of ['/', '/apps', '/settings/devices', '/settings/server', '/pair']) {
    await page.goto(path);
    await expect(page.locator('rea-shell .content .page')).toBeVisible();
    await page.waitForTimeout(400);
    const b = await box(page);
    expect(b.content, `${path}: the content area fits in the window`).toBeLessThanOrEqual(b.window);
    expect(b.host, `${path}: the page takes the content area's height, not its own content's`).toBe(b.content);
    expect(b.page, `${path}: so does its scrolling box`).toBe(b.content);
    if (b.inside > b.page + 1) {
      await wheel(page, 300);
      const after = await box(page);
      expect(after.top, `${path}: the wheel scrolls the page (${b.inside} px inside ${b.page})`).toBeGreaterThan(0);
      expect(after.bodyScrolled, `${path}: the page scrolls, not the document`).toBe(0);
    }
  }
  await ctx.close();
});

test('Approve device can be reached with the wheel at a laptop, a tablet and a phone size', async ({ browser, browserName }) => {
  const { ctx, page } = await newContext(browser, { width: 1366, height: 625 });
  await signIn(page);
  const eco = await hub(page, 'GET', '/api/v2/settings/ecosystem');
  test.skip(!eco.json?.mobile_env, 'the Hub runs without REA_HUB_MOBILE=1');
  const wasOn = eco.json.mobile_enabled === true;
  const hubId = eco.json.hub_id as string;
  await page.goto('/settings/server');
  const toggle = page.getByRole('switch', { name: 'Allow phones and tablets' });
  if (!(await toggle.isChecked())) {
    await toggle.check({ force: true });
    await confirmPassword(page);
  }
  await expect(toggle).toBeChecked({ timeout: 10000 });

  // A window, and a tablet that enters its code (a P-256 key as Android Keystore holds one).
  await page.goto('/pair');
  const closeOld = page.getByRole('button', { name: 'Close window' });
  if (await closeOld.isVisible().catch(() => false)) await closeOld.click();
  await page.getByRole('button', { name: 'Open a pairing window' }).click();
  await confirmPassword(page);
  const code = (await page.getByLabel('Pairing code').innerText()).trim();
  const { privateKey, publicKey } = generateKeyPairSync('ec', { namedCurve: 'prime256v1' });
  const jwk = publicKey.export({ format: 'jwk' });
  const pub = Buffer.concat([Buffer.from([4]), Buffer.from(jwk.x!, 'base64url'), Buffer.from(jwk.y!, 'base64url')]).toString('base64url');
  const nonce = randomBytes(32).toString('base64url');
  const ts = Date.now();
  const name = `scroll-${browserName}-${RUN}`;
  const said = ['rea-mobile-pair.v1', hubId, createHash('sha256').update(code.toUpperCase().replace(/[- ]/g, '')).digest('hex'), nonce, String(ts), pub].join('\n');
  const sig = sign('sha256', Buffer.from(said, 'utf8'), { key: privateKey, dsaEncoding: 'ieee-p1363' }).toString('base64url');
  const made = await fetch(BASE + '/api/v2/mobile/pairing/requests', {
    method: 'POST',
    headers: { 'content-type': 'application/json' },
    body: JSON.stringify({ code, pubkey: pub, nonce, ts, name, form: 'tablet', os: 'android', os_version: '14', model: 'SM-X205', app_version: '0.11.0', key_store: 'android-tee', sig }),
  });
  expect(made.status).toBe(201);
  const req = page.getByRole('region', { name: `${name} wants to join` });
  await expect(req).toHaveCount(1, { timeout: 15000 });

  // It arrives under the window's card, at the lower edge of this window or below it. The page
  // brings it into view by itself: the owner sees that the device has entered the code.
  const cardTop = () => req.evaluate((card) => Math.round(card.getBoundingClientRect().top));
  await expect.poll(cardTop, { message: 'the request is brought into view when it arrives', timeout: 8000 }).toBeLessThan(300);
  await page.waitForTimeout(600);

  /** Where the button is, and what a click at its middle would hit. */
  const approve = () =>
    page.evaluate((label) => {
      const card = Array.from(document.querySelectorAll('section')).find((s) => s.getAttribute('aria-label') === label)!;
      const button = Array.from(card.querySelectorAll('button')).find((b) => b.textContent?.trim() === 'Approve device')!;
      const r = button.getBoundingClientRect();
      const at = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
      return { top: Math.round(r.top), bottom: Math.round(r.bottom), window: innerHeight, hit: at === button || button.contains(at) };
    }, `${name} wants to join`);

  for (const [width, height] of [[1366, 625], [1024, 640], [412, 780]]) {
    await page.setViewportSize({ width, height });
    await page.waitForTimeout(400);
    await page.evaluate(() => document.querySelector<HTMLElement>('rea-shell .content .page')!.scrollTo(0, 0));
    const first = await approve();
    expect(first.bottom, `${width}x${height}: the button starts below the window (else this size tests nothing)`).toBeGreaterThan(first.window);
    // A person turns the wheel until the page ends.
    for (let i = 0; i < 12; i++) await wheel(page, 400);
    const last = await approve();
    expect(last.top, `${width}x${height}: the button is inside the window after scrolling`).toBeGreaterThanOrEqual(0);
    expect(last.bottom, `${width}x${height}: all of it`).toBeLessThanOrEqual(last.window);
    expect(last.hit, `${width}x${height}: and nothing lies over it`).toBe(true);
  }

  // Leave the Hub as found: the request denied, the window closed, the switch as it was.
  await req.getByRole('button', { name: 'Deny' }).click();
  await expect(req).toHaveCount(0, { timeout: 10000 });
  const close = page.getByRole('button', { name: 'Close window' });
  if (await close.isVisible().catch(() => false)) await close.click();
  if (!wasOn) {
    await page.goto('/settings/server');
    await page.getByRole('switch', { name: 'Allow phones and tablets' }).uncheck({ force: true });
    await confirmPassword(page);
    await expect(page.getByRole('switch', { name: 'Allow phones and tablets' })).not.toBeChecked({ timeout: 10000 });
  }
  await ctx.close();
});
