// HERDR REA M08 (S14) m08-files: the Files and Changes panels of a space on a DESKTOP, through the
// /api/v2 files and git routes, with a real sandbox desktop connector (scripts/m08/files-cmd.sh,
// device <run>/df) whose shared folder is a sandbox git repository. Files and Git stay off until
// the desktop's own policy allows them (the panels say so); then the folder lists, a file previews,
// a link out of the folder is refused, a file uploads and downloads byte for byte, a new folder is
// made, and deletion goes to the desktop's trash; Changes stages and commits only on the click
// (one commit) once the desktop turns git_write on (S14 narrowing: off by default, the panel says
// so); a dotfile's actions are disabled. Needs REA_FILES_CMD; skipped without it.
import { expect, test } from '@playwright/test';
import { execFileSync } from 'node:child_process';
import { readFileSync, writeFileSync } from 'node:fs';
import { PASSWORD, RUN, SHOTS, hub, signIn, snap } from './m08-helpers';

const CMD = process.env.REA_FILES_CMD ?? '';
const cmd = (...args: string[]) => execFileSync('bash', [CMD, ...args], { encoding: 'utf8', timeout: 60000 }).trim().split('\n').pop()!;

test('Files and Changes on a desktop: off until it allows them, then confined, with upload, download and a commit on the click', async ({ browser, browserName }) => {
  test.skip(!CMD, 'REA_FILES_CMD (a sandbox desktop connector) is not set');
  test.setTimeout(240000);
  const ctx = await browser.newContext({ viewport: { width: 1440, height: 900 }, baseURL: process.env.REA_BASE ?? 'http://127.0.0.1:18916', acceptDownloads: true });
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
  const name = `files-${browserName}-${RUN}`;
  const paired = JSON.parse(cmd('pair', win.json.code, name));
  expect(paired.ok, JSON.stringify(paired)).toBe(true);
  const ap = await hub(page, 'POST', `/api/v2/pairing/requests/${paired.request_id}/approve`, { fingerprint_confirmed: true });
  expect(ap.status, JSON.stringify(ap.json)).toBe(200);
  const mid = ap.json.machine_id as string;
  const deviceId = ap.json.device_id as string;
  const { work } = JSON.parse(cmd('path'));
  try {
    // The desktop shares one folder and lets the web start terminals there; Files and Git stay off.
    const roots = JSON.stringify([{ id: 'work', label: 'Work', path: work }]);
    expect(JSON.parse(cmd('policy', `roots=${roots}`, `start_roots=${JSON.stringify([work])}`, 'capabilities.start=true')).ok).toBe(true);
    await expect.poll(async () => (await hub(page, 'GET', `/api/v2/machines/${mid}`)).json?.state, { timeout: 30000 }).toMatch(/online|pending_review/);
    expect((await hub(page, 'POST', `/api/v2/machines/${mid}/review`, { accept: true })).status).toBe(200);
    await expect.poll(() => JSON.parse(cmd('status')).state, { timeout: 30000 }).toBe('online');
    await expect.poll(async () => (await hub(page, 'GET', `/api/v2/machines/${mid}`)).json?.capabilities?.start, { timeout: 10000 }).toBe(true);

    // A space on that desktop, from the web.
    await page.getByRole('button', { name: 'New terminal' }).filter({ visible: true }).first().click();
    const dlg = page.getByRole('dialog', { name: 'New terminal' });
    await dlg.getByLabel('Machine').selectOption(mid);
    await dlg.getByLabel('Space name (optional)').fill(`files-${browserName}`);
    await dlg.getByLabel('Folder (optional, absolute)').fill(work);
    await dlg.getByRole('button', { name: 'Start', exact: true }).click();
    await expect(dlg).toHaveCount(0, { timeout: 20000 });
    await page.waitForURL(new RegExp(`/spaces/${mid}/`), { timeout: 20000 });

    // Off: both panels say so, nothing is listed.
    await page.getByRole('button', { name: 'Files', exact: true }).click();
    const files = page.locator('rea-files');
    const entry = (n: string) => files.getByRole('listbox', { name: 'Files' }).getByText(n, { exact: true });
    await expect(files.getByText(/Files are turned off on /)).toBeVisible({ timeout: 15000 });
    await page.getByRole('button', { name: 'Changes', exact: true }).click();
    const changes = page.locator('rea-changes');
    await expect(changes.getByText(/Git is turned off on /)).toBeVisible({ timeout: 15000 });

    // On (the desktop's own policy): the panels follow without a reload.
    expect(JSON.parse(cmd('policy', 'capabilities.files=true', 'capabilities.git=true')).ok).toBe(true);
    await page.getByRole('button', { name: 'Files', exact: true }).click();
    await expect(entry('readme.md')).toBeVisible({ timeout: 15000 });
    await expect(entry('notes.txt')).toBeVisible();
    await entry('readme.md').click();
    await expect(files.locator('.preview pre')).toHaveText('# work\n');
    // A link out of the shared folder: listed as a link, never opened.
    await entry('out').click();
    await expect(files.getByRole('alert')).toContainText('refused');
    await expect(files.locator('.preview pre')).not.toContainText('SECRET');

    // Upload, then download the same bytes.
    const bytes = Buffer.from(Array.from({ length: 300 * 1024 }, (_, i) => i % 251));
    await files.locator('input[type=file]').setInputFiles({ name: `up-${browserName}.bin`, mimeType: 'application/octet-stream', buffer: bytes });
    await expect(files.getByText(`Uploaded up-${browserName}.bin`)).toBeVisible({ timeout: 20000 });
    expect(readFileSync(`${work}/up-${browserName}.bin`).equals(bytes)).toBe(true);
    await entry(`up-${browserName}.bin`).click();
    const [download] = await Promise.all([page.waitForEvent('download'), files.getByRole('link', { name: 'Download' }).click()]);
    expect(download.suggestedFilename()).toBe(`up-${browserName}.bin`);
    expect(readFileSync(await download.path()).equals(bytes)).toBe(true);
    // A new folder, and deletion to the desktop's trash.
    await files.getByRole('button', { name: 'New folder' }).click();
    const nd = page.getByRole('dialog', { name: 'New folder' });
    await nd.getByLabel('Name').fill('CON');
    await nd.getByRole('button', { name: 'Save' }).click();
    await expect(nd.getByRole('alert')).toContainText('reserved');
    await nd.getByLabel('Name').fill(`docs-${browserName}`);
    await nd.getByRole('button', { name: 'Save' }).click();
    await expect(entry(`docs-${browserName}`)).toBeVisible();
    await entry(`up-${browserName}.bin`).click();
    await files.getByRole('button', { name: 'Delete' }).click();
    const del = page.getByRole('dialog', { name: 'Move to trash' });
    await del.getByRole('button', { name: 'Move to trash' }).click();
    await expect(entry(`up-${browserName}.bin`)).toHaveCount(0);
    expect(JSON.parse(cmd('trash'))).toContain(`up-${browserName}.bin`);
    await snap(page, `${SHOTS}/Web-Files-desktop-${browserName}.png`);

    // S14 narrowing: a dotfile is read-only from the Hub (its actions disabled, saying why).
    writeFileSync(`${work}/.envrc`, 'echo hi\n');
    await files.getByRole('button', { name: 'Refresh' }).click();
    await entry('.envrc').click();
    await expect(files.getByRole('button', { name: 'Rename' })).toBeDisabled();
    await expect(files.getByRole('button', { name: 'Delete' })).toBeDisabled();
    await expect(files.getByText(/Read-only from the Hub/)).toBeVisible();

    // Changes: Git is read-only until the desktop turns git_write on; then stage, and commit
    // only on the click.
    const count = Number(cmd('git', 'rev-list', '--count', 'HEAD'));
    await page.getByRole('button', { name: 'Changes', exact: true }).click();
    const row = changes.locator('li', { hasText: 'notes.txt' });
    await expect(row).toBeVisible({ timeout: 15000 });
    await expect(changes.getByText(/Commits are off on /)).toBeVisible();
    await expect(row.getByRole('button')).toBeDisabled();
    expect(JSON.parse(cmd('policy', 'capabilities.git_write=true')).ok).toBe(true);
    await expect(changes.getByText(/Commits are off on /)).toHaveCount(0, { timeout: 15000 });
    await expect(row.getByRole('button')).toBeEnabled();
    await row.getByRole('button').click();
    await expect(row.locator('.badge')).toHaveText('A');
    await changes.getByLabel('Commit message').fill(`commit from ${browserName}`);
    await changes.getByRole('button', { name: 'Commit' }).click();
    await expect(changes.getByText(/^Committed /)).toBeVisible();
    expect(cmd('git', 'log', '-1', '--format=%s')).toBe(`commit from ${browserName}`);
    expect(Number(cmd('git', 'rev-list', '--count', 'HEAD'))).toBe(count + 1);
    await snap(page, `${SHOTS}/Web-Changes-desktop-${browserName}.png`);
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
