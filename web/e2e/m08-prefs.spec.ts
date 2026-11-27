// HERDR REA M08 (S12) m08-prefs: Settings › Shared preferences end to end, with a real sandbox
// desktop connector (scripts/m08/prefs-cmd.sh, device <run>/dp) whose app home holds the
// settings.json the preferences are applied to. A theme saved here reaches that file within 2 s
// while the desktop shares its theme, and never while it does not; a key that is not shared is
// refused (422); an edit made on the desktop reaches this page; a change made elsewhere first is
// shown with "Use mine" / "Keep server", never overwritten. Needs REA_PREFS_CMD; skipped without it.
import { expect, test } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import { PASSWORD, RUN, SHOTS, hub, signIn, snap } from './m08-helpers';

const CMD = process.env.REA_PREFS_CMD ?? '';
const cmd = (...args: string[]) => execFileSync('bash', [CMD, ...args], { encoding: 'utf8', timeout: 60000 }).trim().split('\n').pop()!;
const desk = () => JSON.parse(cmd('settings'));
const opId = () => 'op_' + Array.from(crypto.getRandomValues(new Uint8Array(26)), (b) => '0123456789abcdefghjkmnpqrstvwxyz'[b & 31]).join('');

test('Shared preferences: a theme from the web reaches a sharing desktop within 2 s, never one that opted out', async ({ browser, browserName }) => {
  test.skip(!CMD, 'REA_PREFS_CMD (a sandbox desktop connector) is not set');
  test.setTimeout(180000);
  // Service workers blocked: the page's requests must reach page.route (step 5) directly.
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, baseURL: process.env.REA_BASE ?? 'http://127.0.0.1:18916', serviceWorkers: 'block' });
  const page = await ctx.newPage();
  await signIn(page);
  const eco = await hub(page, 'GET', '/api/v2/settings/ecosystem');
  test.skip(!eco.json?.connectors_env, 'the Hub runs without REA_HUB_CONNECTORS=1');
  const wasOn = eco.json?.connectors_enabled === true;
  expect((await hub(page, 'POST', '/api/v2/auth/reauth', { password: PASSWORD })).status).toBe(200);
  expect((await hub(page, 'PUT', '/api/v2/settings/ecosystem', { connectors_enabled: true })).status).toBe(200);
  let win = await hub(page, 'POST', '/api/v2/pairing/windows');
  if (win.status !== 201) {
    await hub(page, 'DELETE', '/api/v2/pairing/windows/current');
    win = await hub(page, 'POST', '/api/v2/pairing/windows');
  }
  expect(win.status, JSON.stringify(win.json)).toBe(201);
  const paired = JSON.parse(cmd('pair', win.json.code, `prefs-${browserName}-${RUN}`));
  expect(paired.ok, JSON.stringify(paired)).toBe(true);
  const ap = await hub(page, 'POST', `/api/v2/pairing/requests/${paired.request_id}/approve`, { fingerprint_confirmed: true });
  expect(ap.status, JSON.stringify(ap.json)).toBe(200);
  const mid = ap.json.machine_id as string;
  const deviceId = ap.json.device_id as string;
  await expect.poll(async () => (await hub(page, 'GET', `/api/v2/machines/${mid}`)).json?.state, { timeout: 30000 }).toMatch(/online|pending_review/);
  expect((await hub(page, 'POST', `/api/v2/machines/${mid}/review`, { accept: true })).status).toBe(200);
  await expect.poll(() => JSON.parse(cmd('status')).state, { timeout: 30000 }).toBe('online');

  try {
    // The desktop shares its theme (Preferences and Theme on; fonts and terminal look off).
    expect(JSON.parse(cmd('policy', 'sync.prefs=true', 'sync.theme=true')).ok).toBe(true);
    await page.waitForTimeout(1200); // the connector reads policy.json every 500 ms
    const before = desk();

    await page.goto('/settings/prefs');
    const themeRow = page.locator('[data-pref="theme"]');
    await expect(themeRow).toBeVisible({ timeout: 20000 });
    for (const label of ['Theme', 'Appearance', 'Colours', 'Terminal font', 'Line height', 'Favourite spaces']) {
      await expect(page.getByLabel(`New value for ${label}`)).toBeVisible();
    }
    for (const local of ['Zoom', 'Font size', 'Sounds', 'Telemetry']) await expect(page.getByLabel(`New value for ${local}`)).toHaveCount(0);

    // 1. The web saves "paper": the sharing desktop's settings.json has it within 2 s.
    const target = (desk().theme ?? '') === 'paper' ? 'ink' : 'paper';
    await page.getByLabel('New value for Theme').fill(target);
    const t0 = Date.now();
    await page.getByRole('button', { name: 'Save Theme' }).click();
    await expect.poll(() => desk().theme, { timeout: 2000, intervals: [50] }).toBe(target);
    const reachedMs = Date.now() - t0;
    console.log(`S12 theme web → desktop settings.json: ${reachedMs} ms`);
    expect(reachedMs).toBeLessThanOrEqual(2000);
    await expect(themeRow.locator('.pval')).toContainText(target);
    // Only the theme changed in that file.
    const after = desk();
    expect({ ...after, theme: undefined }).toEqual({ ...before, theme: undefined });
    await snap(page, `${SHOTS}/Web-Prefs-${browserName}.png`, true);

    // 2. Opted out of the theme: a later change stays on the Hub.
    expect(JSON.parse(cmd('policy', 'sync.theme=false')).ok).toBe(true);
    await page.waitForTimeout(1200);
    const other = target === 'paper' ? 'moss' : 'paper';
    await page.getByLabel('New value for Theme').fill(other);
    await page.getByRole('button', { name: 'Save Theme' }).click();
    await expect(themeRow.locator('.pval')).toContainText(other);
    await page.waitForTimeout(2500);
    expect(desk().theme).toBe(target);
    // Opted in again: the Hub's latest theme applies (the desktop kept the one applied last).
    expect(JSON.parse(cmd('policy', 'sync.theme=true')).ok).toBe(true);
    await expect.poll(() => desk().theme, { timeout: 5000 }).toBe(other);

    // 3. Keys that are not shared: 422, nothing stored.
    for (const key of ['zoom', 'font_size', 'keys.json', 'nonsense']) {
      const r = await hub(page, 'PATCH', '/api/v2/prefs', { op_id: opId(), changes: [{ key, value: 2, base_rev: 0 }] });
      expect([r.status, r.json?.error?.code, r.json?.key]).toEqual([422, 'invalid', key]);
    }
    expect(Object.keys((await hub(page, 'GET', '/api/v2/prefs')).json.values).some((k) => ['zoom', 'font_size'].includes(k))).toBe(false);

    // 4. An edit made on the desktop reaches this page (published with the rev it was made from).
    cmd('write', JSON.stringify({ ...desk(), theme: 'graphite', zoom: 1.75 }));
    await expect(themeRow.locator('.pval')).toContainText('graphite', { timeout: 10000 });
    expect((await hub(page, 'GET', '/api/v2/prefs')).json.values.zoom).toBeUndefined();
    // A connector that did publish zoom would get ok:false and list it as a conflict (S12 review).
    expect(JSON.parse(cmd('status')).conflicts ?? null).toEqual([]);

    // 5. A change made elsewhere first: shown, never overwritten. The request goes out with a
    //    stale base rev (as from a tab that had not heard of the desktop's edit yet).
    let rewrote = 0;
    await page.route('**/api/v2/prefs', async (route) => {
      if (route.request().method() !== 'PATCH' || rewrote) return route.continue();
      rewrote += 1;
      const body = JSON.parse(route.request().postData() ?? '{}');
      body.changes[0].base_rev = 0;
      await route.continue({ postData: JSON.stringify(body) });
    });
    await page.getByLabel('New value for Theme').fill('ink');
    await page.getByRole('button', { name: 'Save Theme' }).click();
    const conflict = page.locator('[data-conflict="theme"]');
    await expect(conflict).toContainText('Changed elsewhere: the Hub now has graphite');
    await expect(conflict.getByRole('button', { name: 'Use mine' })).toBeVisible();
    await expect(conflict.getByRole('button', { name: 'Keep server' })).toBeVisible();
    await snap(page, `${SHOTS}/Web-Prefs-Conflict-${browserName}.png`, true);
    expect(desk().theme).toBe('graphite');
    await conflict.getByRole('button', { name: 'Use mine' }).click();
    await expect(conflict).toHaveCount(0);
    await expect.poll(() => desk().theme, { timeout: 3000 }).toBe('ink');
    // "Keep server" drops the edit.
    rewrote = 0;
    await page.getByLabel('New value for Theme').fill('moss');
    await page.getByRole('button', { name: 'Save Theme' }).click();
    await expect(conflict).toBeVisible();
    await conflict.getByRole('button', { name: 'Keep server' }).click();
    await expect(conflict).toHaveCount(0);
    await page.waitForTimeout(1000);
    expect(desk().theme).toBe('ink');
    await page.unroute('**/api/v2/prefs');
  } finally {
    // Leave the Hub as it was for the other specs: revoke the device, stop its connector and core.
    await hub(page, 'POST', '/api/v2/auth/reauth', { password: PASSWORD });
    await hub(page, 'POST', `/api/v2/devices/${deviceId}/revoke`);
    await hub(page, 'DELETE', '/api/v2/pairing/windows/current');
    if (!wasOn) await hub(page, 'PUT', '/api/v2/settings/ecosystem', { connectors_enabled: false });
    cmd('stop');
    await ctx.close();
  }
});
