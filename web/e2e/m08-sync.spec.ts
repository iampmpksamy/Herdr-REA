// HERDR REA M08 (S16) m08-sync: two signed-in browsers and the Hub's own core. Layout changes
// made in one browser reach the other live over rea-sync.v1 (no reload, no /terminals poll);
// typing is never queued or replayed (M07 behaviour kept). The desktop side (a paired Linux
// desktop through its connector) needs the Hub's connector link (S7/S8); it is not part of this
// spec yet.
import { expect, test } from '@playwright/test';
import { readFileSync, rmSync } from 'node:fs';
import { RUN, SHOTS, WS, newContext, newTerminal, paneReady, signIn, snap, terminalText, typeLine, watch } from './m08-helpers';

test.describe.configure({ mode: 'serial' });

test('setup, a real terminal by keyboard, reload keeps the program, nothing replayed', async ({ browser, browserName }) => {
  rmSync(`${WS}/typed-${browserName}.txt`, { force: true });
  const { ctx, page } = await newContext(browser);
  const errs: string[] = [];
  watch(page, errs);
  await signIn(page);
  await newTerminal(page, { space: `alpha-${browserName}`, folder: WS, name: `sync-${browserName}` });
  await paneReady(page);
  // Appends (>>): a replay after the reload would leave a second line (review S16 F5).
  await typeLine(page, `echo BROWSER_$((6*7)) >> typed-${browserName}.txt; cat typed-${browserName}.txt; echo $$ > pid-${browserName}.txt`);
  await expect.poll(() => terminalText(page), { timeout: 15000 }).toContain('BROWSER_42');
  await typeLine(page, "printf '%s\\n' 'தமிழ் ✓'");
  await expect.poll(() => terminalText(page)).toContain('தமிழ் ✓');
  const pid = readFileSync(`${WS}/pid-${browserName}.txt`, 'utf8').trim();
  await snap(page, `${SHOTS}/Web-Workspace-${browserName}.png`);

  // Reload: the browser detaches; the program keeps running; the space reopens with its history.
  const url = page.url();
  await page.reload();
  await expect(page).toHaveURL(url);
  await paneReady(page);
  await expect.poll(() => terminalText(page), { timeout: 15000 }).toContain('BROWSER_42');
  await typeLine(page, 'echo PID_$$');
  await expect.poll(() => terminalText(page)).toContain(`PID_${pid}`);
  // Ran once: nothing typed before the reload was sent again (one line, after a pause).
  await page.waitForTimeout(1000);
  expect(readFileSync(`${WS}/typed-${browserName}.txt`, 'utf8').trim().split('\n')).toEqual(['BROWSER_42']);
  expect(errs, errs.join('\n')).toEqual([]);
  await ctx.close();
});

test('a second browser sees a new space, a rename, a split and an unplaced terminal live', async ({ browser, browserName }) => {
  const a = await newContext(browser);
  const b = await newContext(browser);
  await signIn(a.page);
  await signIn(b.page);
  const polls: string[] = [];
  b.page.on('request', (r) => /\/api\/v[12]\/terminals(\?|$)/.test(r.url()) && r.method() === 'GET' && polls.push(r.url()));
  await b.page.goto('/spaces');
  await expect(b.page.getByRole('heading', { name: 'Spaces' })).toBeVisible();

  // A: a new space. B: it appears without a reload.
  const name = `beta-${browserName}-${RUN}`;
  await newTerminal(a.page, { space: name, folder: WS });
  await paneReady(a.page);
  await expect(b.page.getByRole('link', { name: new RegExp(name) })).toBeVisible({ timeout: 15000 });

  // A: rename the space (an intent; the Hub applies it to the core's document).
  await a.page.getByRole('button', { name: 'More actions' }).filter({ visible: true }).click();
  await a.page.getByRole('menuitem', { name: 'Rename space' }).click();
  const dlg = a.page.getByRole('dialog', { name: 'Rename space' });
  await dlg.getByLabel('Name').fill(`${name}-renamed`);
  await dlg.getByRole('button', { name: 'Save' }).click();
  await expect(dlg).toHaveCount(0);
  await expect(b.page.getByRole('link', { name: new RegExp(`${name}-renamed`) })).toBeVisible({ timeout: 15000 });

  // A: split right. B: opens the space and sees two panes from the same document.
  await a.page.getByRole('button', { name: 'Split right' }).filter({ visible: true }).first().click();
  await expect(a.page.locator('.pane')).toHaveCount(2, { timeout: 15000 });
  await b.page.getByRole('link', { name: new RegExp(`${name}-renamed`) }).click();
  await expect(b.page.locator('.pane')).toHaveCount(2, { timeout: 15000 });
  await snap(b.page, `${SHOTS}/Web-Workspace-split-${browserName}.png`);

  // B watches what A types (A holds the lease: B observes).
  await a.page.locator('.pane').first().click();
  await typeLine(a.page, `echo SEEN_BY_B_${browserName}`, '.pane.focused');
  await expect.poll(() => b.page.locator('.pane .xterm-rows').allInnerTexts().then((t) => t.join('\n').replace(/ /g, ' ')), { timeout: 15000 }).toContain(`SEEN_BY_B_${browserName}`);

  // A: close the second pane, keeping its terminal running: B lists it under Unplaced.
  await a.page.locator('.pane').nth(1).getByRole('button', { name: 'Close pane' }).click();
  await a.page.getByRole('dialog', { name: 'Close pane' }).getByRole('button', { name: 'Keep terminals running (detach)' }).click();
  await expect(a.page.locator('.pane')).toHaveCount(1, { timeout: 15000 });
  await expect(b.page.locator('.pane')).toHaveCount(1, { timeout: 15000 });
  await b.page.goto('/spaces');
  await expect(b.page.locator('rea-spaces').getByText(/^Unplaced ·/).first()).toBeVisible({ timeout: 15000 });
  await snap(b.page, `${SHOTS}/Web-Spaces-unplaced-${browserName}.png`);

  // The sync socket replaced the M07 4 s /terminals poll.
  expect(polls, polls.join('\n')).toEqual([]);
  await a.ctx.close();
  await b.ctx.close();
});

test('the palette opens spaces and commands with the keyboard', async ({ browser }) => {
  const { ctx, page } = await newContext(browser);
  await signIn(page);
  await page.keyboard.press('Control+k');
  const pal = page.getByRole('dialog', { name: 'Commands' });
  await expect(pal).toBeVisible();
  await expect(pal.getByRole('combobox', { name: 'Command' })).toBeFocused();
  await page.keyboard.type('Machines');
  await expect(pal.locator('button.sel')).toContainText('Machines');
  await page.keyboard.press('Enter');
  await expect(page).toHaveURL(/\/machines$/);
  await page.keyboard.press('Control+k');
  await expect(pal.getByRole('combobox', { name: 'Command' })).toBeFocused();
  await page.keyboard.type('Space');
  await page.keyboard.press('ArrowDown');
  await expect(pal.locator('button.sel')).toHaveCount(1);
  await page.keyboard.press('Escape');
  await expect(pal).toHaveCount(0);
  await ctx.close();
});
