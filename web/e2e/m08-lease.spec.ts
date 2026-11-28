// HERDR REA M08 (S16) m08-lease: one controller at a time. Two browsers on the same terminal:
// the second observes, cannot type (nothing queued), takes control in place; the first is
// demoted in place (no reconnect) and its typing is dropped. A phone observer sees the banner.
import { expect, test } from '@playwright/test';
import { existsSync, readFileSync } from 'node:fs';
import { SHOTS, WS, newContext, newTerminal, paneReady, signIn, snap, terminalText, typeLine } from './m08-helpers';

test.describe.configure({ mode: 'serial' });

test('observe, take control in place, demotion, release; nothing typed while watching is sent', async ({ browser, browserName }) => {
  const a = await newContext(browser);
  const b = await newContext(browser);
  await signIn(a.page);
  await signIn(b.page);
  const url = await newTerminal(a.page, { space: `lease-${browserName}`, folder: WS, name: `lease-${browserName}` });
  await paneReady(a.page);
  await expect(a.page.locator('.pane.focused .ph .chip')).toHaveText('You control');

  // B opens the same space: it observes, and says who controls.
  let bSockets = 0;
  b.page.on('websocket', (ws) => /\/api\/v2\/attach\//.test(ws.url()) && bSockets++);
  let aSockets = 0;
  a.page.on('websocket', (ws) => /\/api\/v2\/attach\//.test(ws.url()) && aSockets++);
  await b.page.goto(new URL(url).pathname);
  await paneReady(b.page);
  await expect(b.page.locator('.pane.focused .ph .chip')).toContainText('Observing ·');
  await expect(b.page.getByText(/Watching · .* is in control/)).toBeVisible();

  // B types while watching: refused on the spot, never queued. (Paths relative to the space
  // folder, the terminal's working directory: screenshots show no host paths.)
  const fB = `${WS}/b-watch-${browserName}.txt`;
  await typeLine(b.page, `echo NO > b-watch-${browserName}.txt`);
  await expect(b.page.getByText('Not sent: you are watching. Take control to type.')).toBeVisible();
  await b.page.waitForTimeout(800);
  expect(existsSync(fB)).toBe(false);
  await snap(b.page, `${SHOTS}/Web-Workspace-observing-${browserName}.png`);

  // B takes control in place; A is demoted in place.
  await b.page.locator('.pane.focused .ph').getByRole('button', { name: 'Take control' }).click();
  await expect(b.page.locator('.pane.focused .ph .chip')).toHaveText('You control', { timeout: 10000 });
  await expect(a.page.locator('.pane.focused .ph .chip')).toContainText('Observing ·', { timeout: 10000 });
  await expect(a.page.getByText(/took control/)).toBeVisible();
  const fA = `${WS}/a-after-${browserName}.txt`;
  await typeLine(a.page, `echo NO > a-after-${browserName}.txt`);
  await typeLine(b.page, `echo B_TOOK_$((40+2)) > b-took-${browserName}.txt`);
  await expect.poll(() => (existsSync(`${WS}/b-took-${browserName}.txt`) ? readFileSync(`${WS}/b-took-${browserName}.txt`, 'utf8').trim() : ''), { timeout: 10000 }).toBe('B_TOOK_42');
  await expect.poll(() => terminalText(a.page), { timeout: 10000 }).toContain('B_TOOK_');
  expect(existsSync(fA)).toBe(false);
  // Nothing typed while watching was sent when control was granted either (no flush of a
  // queue): B's watched line never reached the shell, on either screen (review S16 F6).
  await b.page.waitForTimeout(800);
  expect(existsSync(fB)).toBe(false);
  expect(await terminalText(b.page)).not.toContain(`b-watch-${browserName}`);
  expect(await terminalText(a.page)).not.toContain(`b-watch-${browserName}`);
  expect(await terminalText(b.page)).not.toContain(`a-after-${browserName}`);
  // In place: no new terminal sockets for either browser.
  expect(aSockets).toBe(0);
  expect(bSockets).toBe(1);

  // B releases: control is free on both.
  await b.page.locator('.pane.focused .ph').getByRole('button', { name: 'Release' }).click();
  await expect(a.page.locator('.pane.focused .ph .chip')).toHaveText('Control is free', { timeout: 10000 });
  await snap(a.page, `${SHOTS}/Win-Lease-web-free-${browserName}.png`);
  await a.ctx.close();
  await b.ctx.close();
});

test('a phone observer: the banner, take control, fit=keep by default with "Fit to this screen"', async ({ browser, browserName }) => {
  const a = await newContext(browser);
  await signIn(a.page);
  const url = await newTerminal(a.page, { space: `phone-${browserName}`, folder: WS });
  await paneReady(a.page);
  const p = await newContext(browser, { width: 390, height: 844 }, true);
  await signIn(p.page);
  await p.page.goto(new URL(url).pathname);
  await expect(p.page.locator('.xterm').first()).toBeVisible({ timeout: 20000 });
  await expect(p.page.getByText(/Watching · .* is in control/)).toBeVisible({ timeout: 15000 });
  // Bottom tabs are hidden while a space fills the phone screen; the key bar is there.
  await expect(p.page.locator('rea-bottom-tabs')).toBeHidden();
  const keys = p.page.getByRole('group', { name: 'Terminal keys' }).or(p.page.locator('.keybar.show')).first();
  await expect(keys).toBeVisible();
  for (const box of await p.page.locator('.keybar.show button').evaluateAll((bs) => bs.map((b) => b.getBoundingClientRect().height))) expect(box).toBeGreaterThanOrEqual(44);
  await snap(p.page, `${SHOTS}/Mobile-Terminal-watching-${browserName}.png`);
  // The lease banner's button is a 44 px target too (review S16 F3).
  expect((await p.page.locator('rea-lease-banner').getByRole('button', { name: 'Take control' }).boundingBox())!.height).toBeGreaterThanOrEqual(44);
  await p.page.getByRole('button', { name: 'Take control' }).first().click();
  await expect(p.page.getByRole('button', { name: 'Fit to this screen' })).toBeVisible({ timeout: 10000 });
  await expect(p.page.getByText("You're in control")).toBeVisible();
  for (const name of ['Release', 'Fit to this screen']) expect((await p.page.locator('rea-lease-banner').getByRole('button', { name }).boundingBox())!.height).toBeGreaterThanOrEqual(44);
  // The Hub's own container core has no desktop: no "Local programs … can still type" note.
  await expect(p.page.getByText(/Local programs on .* can still type/)).toHaveCount(0);
  await snap(p.page, `${SHOTS}/Mobile-Terminal-${browserName}.png`);
  await p.ctx.close();
  await a.ctx.close();
});
