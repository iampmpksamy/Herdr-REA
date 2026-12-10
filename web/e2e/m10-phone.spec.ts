// OpTermix M10 (S4) m10-phone: pairing a phone from the web (ADR-21). The owner turns "phones and
// tablets" on (step-up), opens a pairing window; a "phone" (Node crypto: an ECDSA P-256 key, as
// Android Keystore holds one) sends a signed request with the code; the page shows what it is,
// its fingerprint as a 4×4 grid and what a paired phone can do; Approve stays off until the
// fingerprint is confirmed; then the phone's signed requests work, My devices lists it, and
// revoking it cuts it off at once. No connector and no sandbox device is needed, so this runs
// wherever the Hub was started with REA_HUB_MOBILE=1 (CI too).
import jsQR from 'jsqr';
import { expect, test } from '@playwright/test';
import { createHash, generateKeyPairSync, randomBytes, sign } from 'node:crypto';
import { PASSWORD, RUN, SHOTS, hub, newContext, signIn, snap, wheel } from './m08-helpers';

const BASE = process.env.REA_BASE ?? 'http://127.0.0.1:18788';

test.describe.configure({ mode: 'serial' });

/** Answers the step-up dialog if it comes up within 3 s of the action that may need it (a step-up
 *  stays valid for 10 minutes, so it does not always come). */
async function confirmPassword(page: import('@playwright/test').Page) {
  const dlg = page.getByRole('dialog', { name: 'Confirm your password' });
  await dlg.waitFor({ state: 'visible', timeout: 3000 }).catch(() => {});
  if (await dlg.isVisible().catch(() => false)) {
    await dlg.getByLabel('Password').fill(PASSWORD);
    await dlg.getByRole('button', { name: 'Confirm' }).click();
    await expect(dlg).toHaveCount(0);
  }
}

const sha256 = (d: Buffer | string) => createHash('sha256').update(d).digest();
const b64u = (n: number) => randomBytes(n).toString('base64url');

/** A phone: a P-256 key and the signed strings of rea-mobile.v1 (docs/DEVICE-PAIRING.md, 11). */
function phone(name: string, model: string) {
  const { privateKey, publicKey } = generateKeyPairSync('ec', { namedCurve: 'prime256v1' });
  const jwk = publicKey.export({ format: 'jwk' });
  const raw = Buffer.concat([Buffer.from([4]), Buffer.from(jwk.x!, 'base64url'), Buffer.from(jwk.y!, 'base64url')]);
  const signStr = (msg: string) => sign('sha256', Buffer.from(msg, 'utf8'), { key: privateKey, dsaEncoding: 'ieee-p1363' }).toString('base64url');
  const pub = raw.toString('base64url');
  const fingerprint = sha256(raw).subarray(0, 8).toString('hex').toUpperCase().match(/.{4}/g)!.join('-');
  let device = '';
  const post = async (path: string, body: unknown) => {
    const r = await fetch(BASE + path, { method: 'POST', headers: { 'content-type': 'application/json' }, body: JSON.stringify(body) });
    return { status: r.status, json: (await r.json().catch(() => null)) as any };
  };
  return {
    name,
    fingerprint,
    /** The pairing request, with the code as the owner reads it out. */
    async pair(hubId: string, code: string) {
      const normalized = code.toUpperCase().replace(/[- ]/g, '');
      const nonce = b64u(32), ts = Date.now();
      const sig = signStr(['rea-mobile-pair.v1', hubId, sha256(normalized).toString('hex'), nonce, String(ts), pub].join('\n'));
      return post('/api/v2/mobile/pairing/requests', { code, pubkey: pub, nonce, ts, name, form: 'phone', os: 'android', os_version: '14', model, app_version: '0.10.0', key_store: 'android-tee', sig });
    },
    async poll(hubId: string, requestId: string) {
      const ts = Date.now();
      const r = await post(`/api/v2/mobile/pairing/requests/${requestId}/poll`, { ts, sig: signStr(['rea-mobile-pair-poll.v1', hubId, requestId, String(ts)].join('\n')) });
      if (r.json?.device_id) device = r.json.device_id;
      return r;
    },
    /** One signed GET, as the app sends every request. */
    async get(hubId: string, target: string) {
      const nonce = b64u(32), ts = Date.now();
      const sig = signStr(['rea-mobile-req.v1', hubId, device, 'GET', target, sha256('').toString('hex'), String(ts), nonce].join('\n'));
      const r = await fetch(BASE + target, { headers: { authorization: `Rea-Mobile v=1,device=${device},ts=${ts},nonce=${nonce},sig=${sig}` } });
      return { status: r.status, json: (await r.json().catch(() => null)) as any };
    },
  };
}

/**
 * Reads a QR code from a picture of it (a PNG, as a screenshot gives): the picture is decoded to
 * pixels in the page (no network, nothing the page's own rules forbid), the code in Node.
 */
async function readQr(page: import('@playwright/test').Page, png: Buffer): Promise<string | null> {
  const px = await page.evaluate(async (b64) => {
    const bytes = Uint8Array.from(atob(b64), (c) => c.charCodeAt(0));
    const bmp = await createImageBitmap(new Blob([bytes], { type: 'image/png' }));
    const canvas = new OffscreenCanvas(bmp.width, bmp.height);
    const g = canvas.getContext('2d')!;
    g.drawImage(bmp, 0, 0);
    return { data: Array.from(g.getImageData(0, 0, bmp.width, bmp.height).data), width: bmp.width, height: bmp.height };
  }, png.toString('base64'));
  return jsQR(Uint8ClampedArray.from(px.data), px.width, px.height)?.data ?? null;
}

test('pair a phone: toggle, window, what it is, fingerprint, approve, signed requests, revoke', async ({ browser, browserName }) => {
  const name = `phone-${browserName}-${RUN}`;
  const model = `SM-${browserName.slice(0, 3).toUpperCase()}${RUN}`;
  const { ctx, page } = await newContext(browser);
  await signIn(page);
  const eco = await hub(page, 'GET', '/api/v2/settings/ecosystem');
  test.skip(!eco.json?.mobile_env, 'the Hub runs without REA_HUB_MOBILE=1');
  const wasOn = eco.json.mobile_enabled === true;
  const hubId = eco.json.hub_id as string;

  // Settings › Server connection: allow phones and tablets (asks for the password).
  await page.goto('/settings/server');
  const toggle = page.getByRole('switch', { name: 'Allow phones and tablets' });
  await expect(toggle).toBeVisible();
  if (!(await toggle.isChecked())) {
    await toggle.check({ force: true });
    await confirmPassword(page);
  }
  await expect(toggle).toBeChecked({ timeout: 10000 });
  await expect(page.getByText('accepted from paired devices')).toBeVisible();
  await snap(page, `${SHOTS}/Web-Phones-Toggle-${browserName}.png`, true);

  // Pair: a window and its code (a window left open by another spec is replaced).
  await page.goto('/pair');
  const closeOld = page.getByRole('button', { name: 'Close window' });
  if (await closeOld.isVisible().catch(() => false)) await closeOld.click();
  await page.getByRole('button', { name: 'Open a pairing window' }).click();
  await confirmPassword(page);
  const codeEl = page.getByLabel('Pairing code');
  await expect(codeEl).toBeVisible({ timeout: 10000 });
  const code = (await codeEl.innerText()).trim();
  expect(page.url()).not.toContain(code.replace(/-/g, ''));

  // The same code as a QR code for the app's camera (0.11.0). Read back from the picture on the
  // page, it holds this Hub's address, the code and the Hub key's fingerprint, and nothing else.
  const qr = page.getByTestId('pair-qr').locator('svg');
  await expect(qr).toBeVisible();
  const link = await readQr(page, await qr.screenshot());
  expect(link, 'the QR code on the page can be read').toBeTruthy();
  expect(link!.startsWith('optermix://pair?')).toBe(true);
  const said = new URLSearchParams(link!.split('?')[1]);
  expect([...said.keys()]).toEqual(['v', 'h', 'c', 'k']);
  expect(said.get('v')).toBe('1');
  expect(said.get('h')).toBe(new URL(page.url()).origin);
  expect(said.get('c')!.replace(/-/g, '')).toBe(code.replace(/-/g, ''));
  expect(said.get('k')).toBe((await (await page.request.get('/api/v2/hub')).json()).hub_fpr);

  // The phone enters the code.
  const p = phone(name, model);
  const created = await p.pair(hubId, code);
  expect(created.status, JSON.stringify(created.json)).toBe(201);
  expect(created.json.fingerprint).toBe(p.fingerprint);

  // The request appears live: what it is, its fingerprint, and what approving means.
  const req = page.getByRole('region', { name: `${name} wants to join` });
  await expect(req).toBeVisible({ timeout: 15000 });
  await expect(req.getByText(`Android 14 phone · ${model}`)).toBeVisible();
  await expect(req.getByText('Device hardware (Android Keystore)')).toBeVisible();
  await expect(req.getByRole('img', { name: `Fingerprint ${p.fingerprint}` })).toBeVisible();
  await expect(req.getByText(/A paired phone can see your machines and terminals/)).toBeVisible();
  const approve = req.getByRole('button', { name: 'Approve device' });
  await expect(approve).toBeDisabled();

  // The request arrives under the window's card, at the lower edge of the window or below it:
  // the page brings it into view by itself, so the owner sees that the device entered the code.
  await expect.poll(() => req.evaluate((card) => Math.round(card.getBoundingClientRect().top)), { message: 'the request is brought into view when it arrives', timeout: 8000 }).toBeLessThan(300);
  await page.waitForTimeout(600);
  // "Approve device" is reached with the mouse wheel at a laptop, a tablet and a phone size, and
  // nothing lies over it. (Until 0.11.0 no page scrolled, and the owner could reach it only by
  // zooming out; Playwright's own clicks scroll by script and never noticed. See m10-scroll.)
  const where = () =>
    approve.evaluate((button) => {
      const r = button.getBoundingClientRect();
      const at = document.elementFromPoint(r.left + r.width / 2, r.top + r.height / 2);
      return { top: Math.round(r.top), bottom: Math.round(r.bottom), window: innerHeight, hit: at === button || button.contains(at) };
    });
  for (const [width, height] of [[1366, 625], [1024, 640], [412, 780]]) {
    await page.setViewportSize({ width, height });
    await page.waitForTimeout(400);
    await page.evaluate(() => document.querySelector<HTMLElement>('rea-shell .content .page')!.scrollTo(0, 0));
    const first = await where();
    expect(first.bottom, `${width}x${height}: the button starts below the window (else this size tests nothing)`).toBeGreaterThan(first.window);
    for (let i = 0; i < 12; i++) await wheel(page, 400);
    const last = await where();
    expect(last.top, `${width}x${height}: the button is inside the window after scrolling`).toBeGreaterThanOrEqual(0);
    expect(last.bottom, `${width}x${height}: all of it`).toBeLessThanOrEqual(last.window);
    expect(last.hit, `${width}x${height}: and nothing lies over it`).toBe(true);
  }
  await page.setViewportSize({ width: 1440, height: 900 });
  await page.waitForTimeout(300);
  // Until the owner approves, the key opens nothing.
  expect((await p.poll(hubId, created.json.request_id)).json?.state).toBe('pending');
  await snap(page, `${SHOTS}/Web-Approve-Phone-${browserName}.png`, true);
  await req.getByText('The phone shows the same fingerprint').click();
  await expect(approve).toBeEnabled();
  await approve.click();
  await confirmPassword(page);
  await expect(page.getByText(/paired\. The app on the phone connects now/)).toBeVisible({ timeout: 15000 });

  // The phone collects the approval and its signed requests are served.
  await page.waitForTimeout(1100);
  const approved = await p.poll(hubId, created.json.request_id);
  expect(approved.json?.state, JSON.stringify(approved.json)).toBe('approved');
  const machines = await p.get(hubId, '/api/v2/machines');
  expect(machines.status).toBe(200);
  expect((await p.get(hubId, '/api/v2/devices')).json?.error?.code).toBe('mobile_not_allowed');

  // My devices lists it as what it is; it was just used.
  await page.goto('/settings/devices');
  const row = page.getByRole('row').filter({ hasText: name });
  await expect(row).toBeVisible({ timeout: 15000 });
  await expect(row.getByText(`Android 14 phone · ${model}`)).toBeVisible();
  await expect(row.getByText('Device hardware (Android Keystore)')).toBeVisible();
  await expect(row.getByText('lapses after 90 days without use')).toBeVisible();
  await snap(page, `${SHOTS}/Admin-Devices-Phone-${browserName}.png`, true);

  // Home's Devices card names it the same way (before 0.10.0 it read "android 14 mobile" with a
  // desktop icon). Home is the desktop-width start page; a phone-sized window starts elsewhere.
  if ((page.viewportSize()?.width ?? 0) > 1180) {
    await page.goto('/');
    await expect(page.locator('.dcard').filter({ hasText: name })).toContainText(`Android 14 phone · ${model}`, { timeout: 15000 });
    await page.goto('/settings/devices');
    await expect(row).toBeVisible({ timeout: 15000 });
  }

  // Revoke: the dialog says what happens; then the phone is refused at once.
  await row.getByRole('button', { name: 'Revoke' }).click();
  const dlg = page.getByRole('dialog', { name: 'Revoke device' });
  await expect(dlg.getByText(/nothing it types is taken any more/)).toBeVisible();
  await dlg.getByRole('button', { name: 'Revoke' }).click();
  await confirmPassword(page);
  await expect(page.getByRole('row').filter({ hasText: name }).getByText('Revoked')).toBeVisible({ timeout: 15000 });
  const after = await p.get(hubId, '/api/v2/machines');
  expect([after.status, after.json?.error?.code]).toEqual([403, 'revoked']);

  // Security says what a phone is and is not.
  await page.goto('/settings/security');
  await expect(page.getByRole('heading', { name: 'Phones and tablets' })).toBeVisible();
  await expect(page.getByText(/It cannot approve a pairing, change settings/)).toBeVisible();

  // Put the switch back as found.
  if (!wasOn) {
    await page.goto('/settings/server');
    await page.getByRole('switch', { name: 'Allow phones and tablets' }).uncheck({ force: true });
    await confirmPassword(page);
    await expect(page.getByRole('switch', { name: 'Allow phones and tablets' })).not.toBeChecked({ timeout: 10000 });
    await expect(page.getByText('Signed requests:').getByText('refused')).toBeVisible();
    expect((await p.get(hubId, '/api/v2/machines')).json?.error?.code).toBe('mobile_disabled');
  }
  await ctx.close();
});

// Get the apps (0.11.0): every app in one place, as files of this Hub's own release.
test('the apps page offers Windows, Linux and Android from this Hub\'s release, and the web app', async ({ browser, browserName }) => {
  const { ctx, page } = await newContext(browser, { width: 1280, height: 900 });
  await signIn(page);
  const version: string = (await (await page.request.get('/api/v2/hub')).json()).version;
  await page.goto('/apps');
  await expect(page.getByRole('heading', { name: 'Get the apps' })).toBeVisible();
  const files = `https://github.com/iampmpksamy/OpTermix/releases/download/v${version}`;
  await expect(page.getByTestId('app-windows').getByRole('link', { name: 'Installer (.msi)' })).toHaveAttribute('href', `${files}/OpTermix-${version}-x64.msi`);
  await expect(page.getByTestId('app-windows').getByRole('link', { name: 'Portable (.zip)' })).toHaveAttribute('href', `${files}/OpTermix-${version}-x64.zip`);
  await expect(page.getByTestId('app-linux').getByRole('link', { name: 'Package (.deb)' })).toHaveAttribute('href', `${files}/optermix_${version}_amd64.deb`);
  await expect(page.getByTestId('app-linux').getByRole('link', { name: 'Portable (.tar.gz)' })).toHaveAttribute('href', `${files}/OpTermix-${version}-linux-x86_64.tar.gz`);
  await expect(page.getByTestId('app-android').getByRole('link', { name: 'App (.apk)' })).toHaveAttribute('href', `${files}/OpTermix-${version}.apk`);
  await expect(page.getByTestId('app-web')).toContainText('You are using it');
  await expect(page.getByRole('link', { name: 'release page on GitHub' })).toHaveAttribute('href', 'https://github.com/iampmpksamy/OpTermix/releases/latest');
  // It is reached from the account menu and from Pair a device.
  await page.goto('/');
  await page.getByRole('button', { name: /Account menu/ }).click();
  await page.getByRole('menuitem', { name: 'Get the apps' }).click();
  await expect(page).toHaveURL(/\/apps$/);
  await snap(page, `${SHOTS}/Web-Apps-${browserName}.png`, true);
  await ctx.close();
});
