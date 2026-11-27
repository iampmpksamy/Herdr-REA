// HERDR REA M08 (S13) m08-machines: adding an SSH machine to the Hub from the web (open item 12,
// S16 F15, TM-18). The dialog reads the machine's host key through the Hub
// (POST /api/v2/machines/host-key) and shows it as OpenSSH prints it and as a 4×4 grid; the
// confirmation stays off until a fingerprint is shown, and editing the target hides it again;
// adding asks for the password (step-up) and names exactly the fingerprint shown. A phone sees the
// same dialog without sideways scrolling. S13 review (finding 12): forgetting through the dialog,
// the same server added again coming back for review (the review dialog's preview, Accept), the
// merge preview's refusals, and the import dialog (nothing picked for the owner, the confirmation
// off until a host key is shown, per-item results; its preview and commit are stubbed in the page,
// the host key check is the Hub's real one). S13 review round 2: an add names the target and core
// it was checked for; a `409 sighting_changed` reloads the preview and drops that key.
//
// Needs REA_SSH_TARGET (an sshd fixture the sandbox Hub reaches with its own ssh wrapper and an
// empty known_hosts, scripts/m06-ssh-fixture.sh) and, to compare, REA_SSH_FPR (the fixture's key as
// `ssh-keygen -lf` prints it inside the container), and REA_SSH_ISOLATED=1, which web/e2e/run-m08.sh
// sets only after it proved the Hub's ssh writes known_hosts under <repo>/.tools/m08 (never the
// person's ~/.ssh). Without them the tests skip.
import { Page, expect, test } from '@playwright/test';
import { PASSWORD, RUN, SHOTS, hub, newContext, noSideScroll, signIn, snap } from './m08-helpers';

const TARGET = process.env.REA_SSH_TARGET ?? '';
const FPR = process.env.REA_SSH_FPR ?? '';
const ISOLATED = process.env.REA_SSH_ISOLATED === '1';
const SKIP = !TARGET || !ISOLATED;
const WHY = 'REA_SSH_TARGET (an sshd fixture the sandbox Hub reaches) is not set, or run-m08.sh did not prove the Hub uses an isolated ssh (REA_SSH_ISOLATED)';
/** The machine the first test adds (the later ones use it). */
let NAME = '';

test.describe.configure({ mode: 'serial' });

/** The step-up dialog must come up now: answer it. */
async function mustConfirmPassword(page: import('@playwright/test').Page) {
  const dlg = page.getByRole('dialog', { name: 'Confirm your password' });
  await expect(dlg).toBeVisible({ timeout: 10000 });
  await dlg.getByLabel('Password').fill(PASSWORD);
  await dlg.getByRole('button', { name: 'Confirm' }).click();
  await expect(dlg).toHaveCount(0);
}

/** A fresh step-up for this page's session (the routes after it ask for no password). */
async function stepUp(page: Page) {
  const r = await hub(page, 'POST', '/api/v2/auth/reauth', { password: PASSWORD });
  expect(r.status, JSON.stringify(r.json)).toBe(200);
}

async function machineList(page: Page): Promise<{ machine_id: string; display_name: string; route: string; core_id: string | null; state: string }[]> {
  return (await hub(page, 'GET', '/api/v2/machines')).json;
}

test('add an SSH machine: the host key as a 4x4 grid, confirmed only once shown, then step-up', async ({ browser, browserName }) => {
  test.skip(SKIP, WHY);
  const name = `fx${browserName.slice(0, 2)}${RUN}`.toLowerCase().replace(/[^a-z0-9]/g, '').slice(0, 20);
  NAME = name;
  const { ctx, page } = await newContext(browser);
  await signIn(page);
  await page.goto('/machines');
  await page.getByRole('button', { name: 'Add SSH machine' }).click();
  const dlg = page.getByRole('dialog', { name: 'Add an SSH machine to the Hub' });
  const box = dlg.getByRole('checkbox', { name: 'The machine shows the same fingerprint' });
  const add = dlg.getByRole('button', { name: 'Add machine' });
  await expect(box).toBeDisabled();
  await expect(add).toBeDisabled();
  await dlg.getByLabel('SSH target').fill(TARGET);
  await dlg.getByLabel('Name').fill(name);
  await expect(box, 'no fingerprint shown yet').toBeDisabled();
  await expect(add).toBeDisabled();

  await dlg.getByRole('button', { name: 'Check host key' }).click();
  const grid = dlg.getByRole('img', { name: /^Fingerprint SHA256:/ });
  await expect(grid).toBeVisible({ timeout: 20000 });
  await expect(grid.locator('span')).toHaveCount(16);
  const shown = ((await grid.getAttribute('aria-label')) ?? '').replace(/^Fingerprint /, '');
  expect(shown).toMatch(/^SHA256:[A-Za-z0-9+/]{43}$/);
  expect((await grid.locator('span').allInnerTexts()).join('')).toBe(shown.slice('SHA256:'.length));
  if (FPR) expect(shown, 'the key the machine really has').toBe(FPR);
  await expect(dlg.getByText(shown, { exact: true })).toBeVisible();
  await expect(dlg.getByText("New to the Hub: confirming it adds this key to the Hub's known_hosts.")).toBeVisible();
  await expect(box).toBeEnabled();
  await expect(add, 'shown but not confirmed').toBeDisabled();
  await snap(page, `${SHOTS}/Web-add-ssh-hostkey-${browserName}.png`);

  // Another target: the key shown was the old one's, so nothing stays confirmed.
  await box.check();
  await expect(add, "enabled at once").toBeEnabled({ timeout: 1000 });
  await dlg.getByLabel('SSH target').fill(TARGET.slice(0, -1));
  await expect(grid).toHaveCount(0);
  await expect(box).toBeDisabled();
  await expect(add).toBeDisabled();
  await dlg.getByLabel('SSH target').fill(TARGET);
  await dlg.getByRole('button', { name: 'Check host key' }).click();
  await expect(grid).toBeVisible({ timeout: 20000 });

  await box.check();
  await expect(add).toBeEnabled({ timeout: 1000 });
  await add.click();
  await mustConfirmPassword(page);
  await expect(dlg).toHaveCount(0, { timeout: 60000 });
  const card = page.getByRole('article', { name });
  await expect(card).toBeVisible({ timeout: 15000 });
  // Online (or Pending review when an earlier run forgot this machine: it comes back for review).
  await expect(card.getByText(/^(Online|Connecting|Pending review)$/)).toBeVisible({ timeout: 15000 });

  // Checked again, the key is now one the Hub trusts.
  await page.getByRole('button', { name: 'Add SSH machine' }).click();
  await dlg.getByLabel('SSH target').fill(TARGET);
  await dlg.getByRole('button', { name: 'Check host key' }).click();
  await expect(dlg.getByText('The Hub already trusts this key.')).toBeVisible({ timeout: 20000 });
  await dlg.getByRole('button', { name: 'Cancel' }).click();
  await ctx.close();
});

test('merge refusals, forget through the dialog, and the same server back for review: preview and Accept', async ({ browser }) => {
  test.skip(SKIP || !NAME, WHY);
  const name = NAME;
  const { ctx, page } = await newContext(browser);
  await signIn(page);
  await stepUp(page);
  await page.goto('/machines');
  const card = page.getByRole('article', { name, exact: true });
  // The state chip (the card's route text may repeat the state).
  const state = (re: RegExp) => card.locator('span.chip').filter({ hasText: re });
  await expect(state(/^\s*(Online|Connecting)\s*$/)).toBeVisible({ timeout: 20000 });
  const hubRow = (await machineList(page)).find((m) => m.route === 'hub-core')!;
  expect(hubRow).toBeTruthy();

  // Merge: a record that is reachable now is never the stale one; the Hub's own core never is.
  await card.getByRole('button', { name: 'Merge…' }).click();
  let mdlg = page.getByRole('dialog', { name: `Merge ${name}` });
  await mdlg.getByLabel('Merge into').selectOption(hubRow.machine_id);
  await expect(mdlg.getByRole('alert')).toContainText('This record is reachable now', { timeout: 10000 });
  await expect(mdlg.getByRole('button', { name: 'Merge', exact: true })).toBeDisabled();
  await mdlg.getByRole('button', { name: 'Cancel' }).click();
  await page.getByRole('article', { name: hubRow.display_name, exact: true }).getByRole('button', { name: 'Merge…' }).click();
  mdlg = page.getByRole('dialog', { name: `Merge ${hubRow.display_name}` });
  await expect(mdlg.getByRole('alert')).toContainText("The Hub's own core is never merged", { timeout: 10000 });
  await expect(mdlg.getByRole('button', { name: 'Merge', exact: true })).toBeDisabled();
  await mdlg.getByRole('button', { name: 'Cancel' }).click();

  // Forget through the dialog: the card goes, the Hub core forgets its SSH name.
  await card.getByRole('button', { name: 'Forget…' }).click();
  const fdlg = page.getByRole('dialog', { name: `Forget ${name}?` });
  await expect(fdlg.getByText("The Hub's core forgets its SSH name.")).toBeVisible();
  await fdlg.getByRole('button', { name: 'Forget', exact: true }).click();
  await expect(fdlg).toHaveCount(0, { timeout: 30000 });
  await expect(card).toHaveCount(0, { timeout: 15000 });
  expect((await machineList(page)).some((m) => m.display_name === name)).toBe(false);

  // Added again: the forgotten core comes back as a new record waiting for review.
  await page.getByRole('button', { name: 'Add SSH machine' }).click();
  const dlg = page.getByRole('dialog', { name: 'Add an SSH machine to the Hub' });
  await dlg.getByLabel('SSH target').fill(TARGET);
  await dlg.getByLabel('Name').fill(name);
  await dlg.getByRole('button', { name: 'Check host key' }).click();
  await expect(dlg.getByText('The Hub already trusts this key.')).toBeVisible({ timeout: 20000 });
  await dlg.getByRole('checkbox', { name: 'The machine shows the same fingerprint' }).check();
  await dlg.getByRole('button', { name: 'Add machine' }).click();
  await expect(dlg).toHaveCount(0, { timeout: 60000 });
  await expect(page.getByText(`${name} was forgotten before: review it before the Hub uses it.`)).toBeVisible({ timeout: 10000 });
  await expect(state(/^\s*Pending review\s*$/)).toBeVisible({ timeout: 15000 });

  // The review dialog reads the machine through the Hub core: its live terminals, no duplicate
  // (the old record is a tombstone), then Accept.
  await card.getByRole('button', { name: 'Review…' }).click();
  const rdlg = page.getByRole('dialog', { name: `Review ${name}` });
  await expect(rdlg.locator('dl[aria-label="What accepting brings in"]')).toBeVisible({ timeout: 20000 });
  await expect(rdlg.locator('dt', { hasText: 'Live terminals' }).locator('xpath=following-sibling::dd[1]')).toHaveText(/^\d+$/);
  await expect(rdlg.locator('dt', { hasText: 'Possible duplicates' }).locator('xpath=following-sibling::dd[1]')).toHaveText('None');
  await rdlg.getByRole('button', { name: 'Accept' }).click();
  await expect(rdlg).toHaveCount(0, { timeout: 15000 });
  await expect(state(/^\s*(Online|Connecting)\s*$/)).toBeVisible({ timeout: 20000 });

  // Forgotten again through the API, so the next run starts clean.
  const mid = (await machineList(page)).find((m) => m.display_name === name)?.machine_id;
  const f = await hub(page, 'DELETE', `/api/v2/machines/${mid}?confirm=forget`);
  expect(f.status, JSON.stringify(f.json)).toBe(200);
  expect(f.json?.alias_removed).toBe(name);
  await ctx.close();
});

test('import: nothing is picked for the owner, Add to the Hub needs a shown and confirmed host key, per-item results', async ({ browser }) => {
  test.skip(SKIP, WHY);
  // The app's service worker proxies its fetches, and page.route never sees those: this context
  // runs without it, so the stubs below answer.
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, baseURL: process.env.REA_BASE ?? 'http://127.0.0.1:18916', serviceWorkers: 'block' });
  const page = await ctx.newPage();
  await signIn(page);
  await page.goto('/machines');
  await expect(page.getByRole('article').first()).toBeVisible({ timeout: 20000 });
  const hubRow = (await machineList(page)).find((m) => m.route === 'hub-core')!;
  const now = Date.now();
  const certain = { sighting_id: 'sg_' + 'c'.repeat(26), alias: 'same', core_id: hubRow.core_id, host: 'hubhost', target: 'rea@192.0.2.10:22', seen_by: hubRow.machine_id,
    classification: 'certain', match_machine_id: hubRow.machine_id, reason: 'same_core_id', state: 'connected', last_seen: now, addable: true };
  const fresh = { sighting_id: 'sg_' + 'f'.repeat(26), alias: 'fixture', core_id: 'f'.repeat(32), host: 'fixture-host', target: TARGET, seen_by: hubRow.machine_id,
    classification: 'new', state: 'connected', last_seen: now, addable: true };
  // The desktop names another user at that target once the first commit went (the stubbed Hub
  // answers 409 sighting_changed for it, then the new target is in the preview).
  const moved = { ...fresh, target: TARGET.replace(/^[^@]*@/, 'other@') };
  let previewNow: any[] = [certain, fresh];
  await page.route('**/api/v2/machines/import/preview', (r) => r.fulfill({ json: { candidates: previewNow, asked: 1, answered: 1 } }));
  const commits: any[] = [];
  await page.route('**/api/v2/machines/import/commit', (r) => {
    commits.push(r.request().postDataJSON());
    if (commits.length === 1) {
      previewNow = [certain, moved];
      return r.fulfill({ status: 409, json: { error: { code: 'sighting_changed', message: "This machine's entry changed since the preview (another target or core): check its host key again" }, sighting_id: fresh.sighting_id, target: moved.target, core_id: moved.core_id } });
    }
    return r.fulfill({ json: { results: [{ sighting_id: fresh.sighting_id, ok: false, error: { code: 'core_mismatch', message: 'The Hub reached another core at that target than the desktop sees (another hc session there?): nothing was added' } }] } });
  });

  await page.getByRole('button', { name: 'Import from desktops…' }).click();
  const dlg = page.getByRole('dialog', { name: 'Import machines your desktops know' });
  const apply = dlg.getByRole('button', { name: 'Apply' });
  const c1 = dlg.getByLabel('Candidate same');
  const c2 = dlg.getByLabel('Candidate fixture');
  await expect(c2).toBeVisible({ timeout: 15000 });
  // Nothing is picked for the owner: every candidate starts at "Decide later", Apply is off.
  await expect(c1.getByLabel('What to do')).toHaveValue('later');
  await expect(c2.getByLabel('What to do')).toHaveValue('later');
  await expect(apply).toBeDisabled();
  await expect(c1.getByLabel('What to do').locator('option', { hasText: `It is ${hubRow.display_name}` })).toHaveCount(1);
  await expect(c1.getByLabel('What to do').locator('option[value="add_to_hub"]')).toHaveCount(0);

  // Add to the Hub: the confirmation stays off until a host key is shown.
  await c2.getByLabel('What to do').selectOption('add_to_hub');
  const box = c2.getByRole('checkbox', { name: 'The machine shows the same fingerprint' });
  await expect(box).toBeDisabled();
  await expect(apply).toBeEnabled();
  await apply.click();
  await expect(dlg.getByText('Check the host key of every machine you add to the Hub and confirm its fingerprint.')).toBeVisible();
  expect(commits, 'nothing sent without a confirmed key').toHaveLength(0);
  await c2.getByRole('button', { name: 'Check host key' }).click();
  const grid = c2.getByRole('img', { name: /^Fingerprint SHA256:/ });
  await expect(grid).toBeVisible({ timeout: 20000 });
  const shown = ((await grid.getAttribute('aria-label')) ?? '').replace(/^Fingerprint /, '');
  if (FPR) expect(shown).toBe(FPR);
  await expect(box).toBeEnabled();
  await box.check();
  await apply.click();
  // Only the picked candidate goes, with exactly the fingerprint shown and the target and core it
  // was checked for. The desktop named another target meanwhile: nothing done, the preview is read
  // again, that candidate's key and confirmation are gone and it must be checked again.
  await expect(c2.getByRole('alert')).toContainText('changed since you checked it', { timeout: 15000 });
  expect(commits).toEqual([{ items: [{ sighting_id: fresh.sighting_id, action: 'add_to_hub', host_key_fpr_confirmed: shown, target: TARGET, core_id: fresh.core_id }] }]);
  await expect(c2.locator('.mono').first()).toHaveText(moved.target);
  await expect(c2.getByRole('img', { name: /^Fingerprint SHA256:/ })).toHaveCount(0);
  await expect(box).toBeDisabled();
  await expect(c2.getByLabel('What to do')).toHaveValue('add_to_hub');
  await c2.getByRole('button', { name: 'Check host key' }).click();
  await expect(grid).toBeVisible({ timeout: 20000 });
  await box.check();
  await apply.click();
  // Its failure stays listed.
  await expect(dlg.getByText('1 of 1 not done.')).toBeVisible({ timeout: 15000 });
  expect(commits[1]).toEqual({ items: [{ sighting_id: fresh.sighting_id, action: 'add_to_hub', host_key_fpr_confirmed: shown, target: moved.target, core_id: fresh.core_id }] });
  await expect(c2.getByRole('alert')).toContainText('The Hub reached another core at that target');
  await expect(c1.getByLabel('What to do')).toHaveValue('later');
  await dlg.getByRole('button', { name: 'Close' }).click();
  await ctx.close();
});

test('the add dialog on a phone: the host key grid fits, no sideways scrolling', async ({ browser }) => {
  test.skip(SKIP, WHY);
  const { ctx, page } = await newContext(browser, { width: 390, height: 844 }, true);
  await signIn(page);
  await page.goto('/machines');
  await page.getByRole('button', { name: 'Add SSH machine' }).click();
  const dlg = page.getByRole('dialog', { name: 'Add an SSH machine to the Hub' });
  await dlg.getByLabel('SSH target').fill(TARGET);
  await dlg.getByRole('button', { name: 'Check host key' }).click();
  const grid = dlg.getByRole('img', { name: /^Fingerprint SHA256:/ });
  await expect(grid).toBeVisible({ timeout: 20000 });
  const box = await grid.boundingBox();
  expect(box && box.x >= 0 && box.x + box.width <= 390, `grid at ${JSON.stringify(box)}`).toBe(true);
  await noSideScroll(page);
  await snap(page, `${SHOTS}/Mobile-add-ssh-hostkey.png`);
  await ctx.close();
});
