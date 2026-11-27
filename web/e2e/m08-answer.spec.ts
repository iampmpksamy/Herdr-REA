// HERDR REA M08 (S11) m08-answer: Approve from the web, end to end, with a desktop connector built
// with the cargo feature `test-adapters` (the fake agent's verified adapter; release builds have
// none) and scripts/m08/fake-agent.mjs, which reports over OSC 7501 and reads one key. The Agents
// card offers "Take control & answer" (never an Always); it takes the lease for this tab and opens
// the terminal, whose Needs-you bar sends Approve once on this tab's own control stream.
// Needs REA_ANSWER_CMD (a sandbox device with that connector); skipped without it.
import { expect, test } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import { appendFileSync, readFileSync, writeFileSync } from 'node:fs';
import { PASSWORD, RUN, SHOTS, WS, hub, newContext, paneReady, signIn, snap } from './m08-helpers';

const CMD = process.env.REA_ANSWER_CMD ?? '';

test('Take control & answer: Approve goes once from the terminal, never an Always', async ({ browser, browserName }) => {
  test.skip(!CMD, 'REA_ANSWER_CMD (a sandbox test-adapters connector) is not set');
  const { ctx, page } = await newContext(browser);
  await signIn(page);
  const eco = await hub(page, 'GET', '/api/v2/settings/ecosystem');
  test.skip(!eco.json?.connectors_env, 'the Hub runs without REA_HUB_CONNECTORS=1');

  // The desktop: connections on, a pairing window, the test connector pairs, approve, review.
  // (Put back as found at the end: m08-pair turns them on itself, with its own step-up.)
  const wasOn = eco.json?.connectors_enabled === true;
  expect((await hub(page, 'POST', '/api/v2/auth/reauth', { password: PASSWORD })).status).toBe(200);
  expect((await hub(page, 'PUT', '/api/v2/settings/ecosystem', { connectors_enabled: true })).status).toBe(200);
  let win = await hub(page, 'POST', '/api/v2/pairing/windows');
  if (win.status !== 201) {
    // A window another spec left open: close it and open this one.
    await hub(page, 'DELETE', '/api/v2/pairing/windows/current');
    win = await hub(page, 'POST', '/api/v2/pairing/windows');
  }
  expect(win.status, JSON.stringify(win.json)).toBe(201);
  const name = `ans-${browserName}-${RUN}`;
  const paired = JSON.parse(execFileSync('bash', [CMD, 'pair', win.json.code, name], { encoding: 'utf8', timeout: 60000 }).trim().split('\n').pop()!);
  expect(paired.ok, JSON.stringify(paired)).toBe(true);
  const ap = await hub(page, 'POST', `/api/v2/pairing/requests/${paired.request_id}/approve`, { fingerprint_confirmed: true });
  expect(ap.status, JSON.stringify(ap.json)).toBe(200);
  const mid = ap.json.machine_id as string;
  const deviceId = ap.json.device_id as string;
  await expect.poll(async () => (await hub(page, 'GET', `/api/v2/machines/${mid}`)).json?.state, { timeout: 30000 }).toMatch(/online|pending_review/);
  expect((await hub(page, 'POST', `/api/v2/machines/${mid}/review`, { accept: true })).status).toBe(200);
  await expect.poll(async () => (await hub(page, 'GET', `/api/v2/machines/${mid}`)).json?.state, { timeout: 30000 }).toBe('online');

  // The fake agent asks for permission on that desktop.
  const log = `${WS}/answer-${browserName}-${RUN}.jsonl`, ctl = `${WS}/answer-${browserName}-${RUN}.ctl`;
  writeFileSync(log, ''); writeFileSync(ctl, '');
  const agent = JSON.parse(execFileSync('bash', [CMD, 'agent', log, ctl], { encoding: 'utf8', timeout: 60000 }).trim().split('\n').pop()!);
  appendFileSync(ctl, 'working,sleep:300,ask:permission\n');
  const keys = () => readFileSync(log, 'utf8').split('\n').filter(Boolean).map((l) => JSON.parse(l)).filter((x) => x.t === 'key');

  try {
    // Agents: the card lists Take control & answer (the page holds no stream), no Always.
    await page.goto('/agents');
    const card = page.getByRole('article').filter({ hasText: 'rea-fake-agent' }).filter({ hasText: 'wants permission' }).first();
    await expect(card).toBeVisible({ timeout: 20000 });
    expect(((await card.getAttribute('data-actions')) ?? '').split(' ')).toEqual(['open', 'approve', 'deny']);
    const labels = (await card.getByRole('button').allInnerTexts()).map((l) => l.trim());
    expect(labels).toEqual(['Open terminal', 'Take control & answer']);
    expect(labels.some((l) => /always/i.test(l))).toBe(false);
    await card.getByRole('button', { name: 'Take control & answer' }).click();
    await page.waitForURL(new RegExp(`/t/${agent.core_id}/${agent.address}`), { timeout: 20000 });
    await paneReady(page, 'rea-terminal-link');

    // The terminal opens in control; its Needs-you bar offers Approve and Deny, never an Always.
    const bar = page.getByRole('region', { name: 'Needs you in this terminal' });
    await expect(bar.getByRole('button', { name: 'Approve' })).toBeVisible({ timeout: 20000 });
    await expect(bar.getByRole('button', { name: 'Deny' })).toBeVisible();
    expect((await bar.getByRole('button').allInnerTexts()).some((l) => /always/i.test(l))).toBe(false);
    await snap(page, `${SHOTS}/Web-Answer-${browserName}.png`, true);
    expect(keys()).toHaveLength(0);
    await bar.getByRole('button', { name: 'Approve' }).click();
    await expect(page.getByRole('status').filter({ hasText: 'Sent: Approve.' })).toBeVisible({ timeout: 10000 });
    await expect.poll(() => keys().map((k) => k.hex), { timeout: 10000 }).toEqual(['79']);
    // The agent works again: the bar is gone; the agent got exactly one key.
    appendFileSync(ctl, 'working\n');
    await expect(bar).toHaveCount(0, { timeout: 15000 });
    await page.waitForTimeout(1000);
    expect(keys()).toHaveLength(1);
  } finally {
    appendFileSync(ctl, 'exit:0\n');
    // Leave the Hub as it was for the other specs: revoke the device, stop its connector and core.
    await hub(page, 'POST', '/api/v2/auth/reauth', { password: PASSWORD });
    await hub(page, 'POST', `/api/v2/devices/${deviceId}/revoke`);
    await hub(page, 'DELETE', '/api/v2/pairing/windows/current');
    if (!wasOn) await hub(page, 'PUT', '/api/v2/settings/ecosystem', { connectors_enabled: false });
    execFileSync('bash', [CMD, 'stop'], { encoding: 'utf8', timeout: 60000 });
    await ctx.close();
  }
});
