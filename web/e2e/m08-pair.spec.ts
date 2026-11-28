// HERDR REA M08 (S16) m08-pair: pairing a computer from the web. Desktop connections on (step-up),
// a pairing window and its one-time code, a real connector (REA_PAIR_CMD: herdr-rea-connector
// pair in a sandbox device) sends a signed request, the fingerprint shows as a 4×4 grid, Approve
// stays off until the fingerprint is confirmed, approving asks for the password (checked in a
// fresh browser session, so no earlier step-up can answer for it), then revoke.
import { expect, test } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import { PASSWORD, RUN, SHOTS, hub, newContext, signIn, snap } from './m08-helpers';

const PAIR_CMD = process.env.REA_PAIR_CMD ?? '';

test.describe.configure({ mode: 'serial' });

/** Answers the step-up dialog if it is up (a step-up stays valid for 10 minutes). */
async function confirmPassword(page: import('@playwright/test').Page) {
  const dlg = page.getByRole('dialog', { name: 'Confirm your password' });
  if (await dlg.isVisible().catch(() => false)) {
    await dlg.getByLabel('Password').fill(PASSWORD);
    await dlg.getByRole('button', { name: 'Confirm' }).click();
    await expect(dlg).toHaveCount(0);
  }
}

/** The step-up dialog must come up now (review S16 F12): answer it. */
async function mustConfirmPassword(page: import('@playwright/test').Page) {
  const dlg = page.getByRole('dialog', { name: 'Confirm your password' });
  await expect(dlg).toBeVisible({ timeout: 10000 });
  await dlg.getByLabel('Password').fill(PASSWORD);
  await dlg.getByRole('button', { name: 'Confirm' }).click();
  await expect(dlg).toHaveCount(0);
}

test('pair a computer: window, code, fingerprint, step-up, approve, revoke', async ({ browser, browserName }) => {
  test.skip(!PAIR_CMD, 'REA_PAIR_CMD (a sandbox connector) is not set');
  const dev = `pc-${browserName}-${RUN}`;
  const { ctx, page } = await newContext(browser);
  await signIn(page);
  const eco = await hub(page, 'GET', '/api/v2/settings/ecosystem');
  test.skip(!eco.json?.connectors_env, 'the Hub runs without REA_HUB_CONNECTORS=1');

  // Settings › Server connection: allow desktop connections (asks for the password once).
  await page.goto('/settings/server');
  const toggle = page.getByRole('switch', { name: 'Allow desktop connections' });
  await expect(toggle).toBeVisible();
  if (!(await toggle.isChecked())) {
    await toggle.check({ force: true });
    await expect(page.getByRole('dialog', { name: 'Confirm your password' })).toBeVisible();
    await snap(page, `${SHOTS}/Web-stepup-${browserName}.png`);
    await confirmPassword(page);
  }
  await expect(toggle).toBeChecked({ timeout: 10000 });

  // Pair: open a window; the code is shown here once (never in the URL).
  await page.goto('/pair');
  await page.getByRole('button', { name: 'Open a pairing window' }).click();
  await confirmPassword(page);
  const codeEl = page.getByLabel('Pairing code');
  await expect(codeEl).toBeVisible({ timeout: 10000 });
  const code = (await codeEl.innerText()).trim();
  expect(code).toMatch(/^[0-9A-Z]{4,5}(-[0-9A-Z]{1,5})+$/);
  expect(page.url()).not.toContain(code.replace(/-/g, ''));
  await expect(page.getByRole('timer')).toContainText(/expires in (09|10):\d\d/);

  // The desktop side: a real connector in a sandbox device enters the code.
  const out = execFileSync('bash', [PAIR_CMD, code, dev], { encoding: 'utf8', timeout: 60000 });
  const res = JSON.parse(out.trim().split('\n').pop()!);
  expect(res.ok, out).toBe(true);

  // The request appears live, with the same fingerprint as the connector shows.
  const req = page.getByRole('region', { name: `${dev} wants to join` });
  await expect(req).toBeVisible({ timeout: 15000 });
  await expect(req.getByRole('img', { name: `Fingerprint ${res.fingerprint}` })).toBeVisible();
  await expect(req.getByRole('button', { name: 'Approve device' })).toBeDisabled();
  await snap(page, `${SHOTS}/Web-Approve-${browserName}.png`, true);
  await ctx.close();

  // Approve from a fresh browser session: no step-up of the first session counts here, so the
  // password prompt must appear (its own session has never confirmed it).
  const second = await newContext(browser);
  const page2 = second.page;
  await signIn(page2);
  await page2.goto('/pair');
  const req2 = page2.getByRole('region', { name: `${dev} wants to join` });
  await expect(req2).toBeVisible({ timeout: 15000 });
  await expect(req2.getByRole('img', { name: `Fingerprint ${res.fingerprint}` })).toBeVisible();
  const approve = req2.getByRole('button', { name: 'Approve device' });
  await expect(approve).toBeDisabled();
  await req2.getByText('The desktop shows the same fingerprint').click();
  await expect(approve).toBeEnabled();
  await approve.click();
  await mustConfirmPassword(page2);
  await expect(page2.getByText(/paired\. Its connector dials out/)).toBeVisible({ timeout: 15000 });

  // Settings › My devices lists it; revoking asks for the password (fresh step-up still valid).
  await page2.goto('/settings/devices');
  const row = page2.getByRole('row').filter({ hasText: dev });
  await expect(row).toBeVisible({ timeout: 15000 });
  await snap(page2, `${SHOTS}/Admin-Devices-${browserName}.png`, true);
  await row.getByRole('button', { name: 'Revoke' }).click();
  await page2.getByRole('dialog', { name: 'Revoke device' }).getByRole('button', { name: 'Revoke' }).click();
  await confirmPassword(page2);
  await expect(page2.getByRole('row').filter({ hasText: dev }).getByText('Revoked')).toBeVisible({ timeout: 15000 });

  await page2.goto('/settings/security');
  await snap(page2, `${SHOTS}/Admin-Security-${browserName}.png`, true);
  await page2.goto('/settings/audit');
  await expect(page2.locator('table.list')).toBeVisible();
  await snap(page2, `${SHOTS}/Admin-Audit-${browserName}.png`, true);
  await second.ctx.close();
});
