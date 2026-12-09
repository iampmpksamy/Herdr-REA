// HERDR REA M08 (S16) m08-inbox: a fake agent reports over OSC 7501 (never read from the screen).
// "Needs you" shows on Home, Spaces, Agents and the phone tab badge; the card offers Open
// terminal, Approve/Deny only when the Hub lists them, and never an "Always" button. The person
// answers in the terminal; nothing is sent for them. S11: the finished turn is a "done" card
// with Mark seen, which clears it through the real route.
import { expect, test } from '@playwright/test';
import { chmodSync, writeFileSync } from 'node:fs';
import { SHOTS, WS, newContext, newTerminal, paneReady, signIn, snap, terminalText, typeLine } from './m08-helpers';

const AGENT = `#!/bin/sh
# A fake agent for the M08 inbox test: it reports through OSC 7501 only. Its words (msg) are
# base64 in the report, as herdr-core reads them ("Run cargo test?").
printf '\\033]7501;state=working:app=claude\\033\\\\'
sleep 1
printf '\\033]7501;state=blocked:app=claude:kind=permission:msg=UnVuIGNhcmdvIHRlc3Q/\\033\\\\'
printf 'Run cargo test? [y/n] '
read answer
printf 'ANSWER=%s\\n' "$answer"
printf '\\033]7501;state=done:app=claude\\033\\\\'
exec sleep 100000
`;

test('a blocked agent shows as Needs you everywhere; answered in its terminal', async ({ browser, browserName }) => {
  writeFileSync(`${WS}/fake-agent.sh`, AGENT);
  chmodSync(`${WS}/fake-agent.sh`, 0o755);
  const { ctx, page } = await newContext(browser);
  await signIn(page);
  await newTerminal(page, { space: `inbox-${browserName}`, folder: WS });
  await paneReady(page);
  await typeLine(page, './fake-agent.sh');
  await expect.poll(() => terminalText(page), { timeout: 15000 }).toContain('Run cargo test? [y/n]');

  // Home: the Needs-you banner.
  await page.goto('/');
  const banner = page.getByRole('region', { name: 'Needs you' });
  await expect(banner).toContainText('Claude Code', { timeout: 15000 });
  // The agent's own words come with its report (M10: they were dropped while the test sent them plain).
  await expect(banner).toContainText('Run cargo test?');
  await snap(page, `${SHOTS}/Web-${browserName}.png`, true);

  // Agents: one card, Open terminal first, no Always, Approve/Deny only if listed.
  await page.goto('/agents');
  const card = page.getByRole('article').filter({ hasText: 'Claude Code' }).first();
  await expect(card).toBeVisible({ timeout: 15000 });
  // The kind and the words come from the agent's report.
  await expect(card).toContainText(/wants permission|needs you/);
  await expect(card.locator('.msg')).toHaveText('Run cargo test?');
  const labels = await card.getByRole('button').allInnerTexts();
  expect(labels[0]).toBe('Open terminal');
  expect(labels.some((l) => /always/i.test(l))).toBe(false);
  // The oracle is what the page itself received over rea-sync.v1: the item's `actions` (the card
  // carries them as data-actions) and whether this session holds the lease (review S16 F11).
  // Approve/Deny only when listed (and from the holder; else "Take control & answer"), Mark seen
  // only when listed. Which actions the Hub lists for this agent is the Hub's call (S11).
  const listed = ((await card.getAttribute('data-actions')) ?? '').split(' ').filter(Boolean);
  const you = (await card.getAttribute('data-you')) === 'true';
  const answerable = ['approve', 'deny'].filter((a) => listed.includes(a));
  const expected = ['Open terminal'];
  if (answerable.length && !you) expected.push('Take control & answer');
  else for (const a of answerable) expected.push(a === 'approve' ? 'Approve' : 'Deny');
  if (listed.includes('mark_seen')) expected.push('Mark seen');
  expect(labels.map((l) => l.trim())).toEqual(expected);
  test.info().annotations.push({ type: 'inbox-actions', description: `listed=[${listed.join(',')}] derived=${await card.getAttribute('data-derived')} you=${you}` });
  await expect(page.locator('rea-agents')).toContainText('Running');
  await snap(page, `${SHOTS}/Web-Agents-${browserName}.png`, true);

  // Spaces and the phone tab badge.
  const phone = await newContext(browser, { width: 390, height: 844 }, true);
  await signIn(phone.page);
  await phone.page.goto('/spaces');
  await expect(phone.page.getByRole('link', { name: 'Open the agent that needs you' })).toContainText('Claude Code needs you', { timeout: 15000 });
  await expect(phone.page.locator('rea-bottom-tabs .badge')).toHaveText('1');
  await snap(phone.page, `${SHOTS}/Mobile-Spaces-needs-${browserName}.png`);
  await phone.page.goto('/agents');
  await expect(phone.page.getByRole('article').filter({ hasText: 'Claude Code' }).first()).toBeVisible();
  await snap(phone.page, `${SHOTS}/Mobile-Agents-${browserName}.png`);
  await phone.ctx.close();

  // Open terminal leads to the agent's pane; the person answers there.
  await card.getByRole('button', { name: 'Open terminal' }).click();
  await page.waitForURL(/\/spaces\/.+focus=|\/t\//);
  await paneReady(page);
  await typeLine(page, 'y');
  await expect.poll(() => terminalText(page), { timeout: 15000 }).toContain('ANSWER=y');
  // Done: no longer "needs you".
  await page.goto('/agents');
  await expect(page.getByRole('article').filter({ hasText: /wants permission|needs you/ })).toHaveCount(0, { timeout: 15000 });
  // S11: the finished turn is a "done" card until someone sees it (herdr.seen < turn). Mark seen
  // (the Hub writes herdr.seen through the owning core) clears it here; the desktop reads the
  // same label. Done cards never offer an answer.
  const done = page.getByRole('article').filter({ hasText: 'finished' }).first();
  await expect(done).toBeVisible({ timeout: 15000 });
  const doneLabels = (await done.getByRole('button').allInnerTexts()).map((l) => l.trim());
  expect(doneLabels).toEqual(['Open terminal', 'Mark seen']);
  await done.getByRole('button', { name: 'Mark seen' }).click();
  await expect(page.getByRole('article').filter({ hasText: 'finished' })).toHaveCount(0, { timeout: 15000 });
  await ctx.close();
});
