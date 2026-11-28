// HERDR REA M08 (post-S19) m08-replay: TM-23 in its counted form at the browser layer, against a
// sandbox Hub and its own core (run-m08.sh). A marker command is typed ONCE in a real browser
// terminal; the terminal stream is then cut (the page's WebSocket closed under it through
// page.routeWebSocket), reconnects are refused for a while and another marker is typed meanwhile,
// the stream comes back, and the page is reloaded. Every keystroke the page sends is recorded.
// Expected (ECOSYSTEM-SECURITY TM-23, SYNC-CONFLICT-RESOLUTION "Never queued or replayed"): the
// first marker is in the file exactly once, the marker typed while cut never arrives, and nothing
// typed before a cut is sent again by the page after it. The Hub and connector layers of the same
// test are scripts/m08/post-s19-e2e.mjs (22a-22c).
import { expect, test } from '@playwright/test';
import type { WebSocketRoute } from '@playwright/test';
import { readFileSync, rmSync } from 'node:fs';
import { WS, newContext, newTerminal, paneReady, signIn, typeLine, watch } from './m08-helpers';

test('TM-23 counted marker: typed once; a cut stream, typing while cut and a reload send nothing again', async ({ browser, browserName }) => {
  const name = `tm23-${browserName}.txt`;
  const file = `${WS}/${name}`;
  rmSync(file, { force: true });
  const lines = () => {
    try {
      return readFileSync(file, 'utf8').split('\n').filter(Boolean);
    } catch {
      return [];
    }
  };
  const { ctx, page } = await newContext(browser);
  const errs: string[] = [];
  watch(page, errs);
  // The terminal streams pass through this route: what the page sends is recorded, and a cut
  // closes both sides; while `blocked`, a new attach is closed at once (the stream stays down).
  let blocked = false;
  const sent: string[] = [];
  const open: { page: WebSocketRoute; server: WebSocketRoute }[] = [];
  let attaches = 0;
  await page.routeWebSocket(/\/api\/v2\/attach\//, (ws) => {
    attaches++;
    if (blocked) {
      ws.close({ code: 1011, reason: 'cut by the test' });
      return;
    }
    const server = ws.connectToServer();
    ws.onMessage((m) => {
      if (typeof m !== 'string') sent.push(Buffer.from(m).toString('utf8'));
      server.send(m);
    });
    server.onMessage((m) => ws.send(m));
    open.push({ page: ws, server });
  });
  await signIn(page);
  await newTerminal(page, { space: `replay-${browserName}`, folder: WS, name: `replay-${browserName}` });
  await paneReady(page);

  // 1. Typed once: it runs once.
  await typeLine(page, `echo TM23_$((6*7)) >> ${name}`);
  await expect.poll(lines, { timeout: 15000 }).toEqual(['TM23_42']);
  const typedOnce = sent.join('');
  expect(typedOnce).toContain('TM23_');

  // 2. The stream is cut; reconnects are refused for 4 s; a second marker is typed meanwhile.
  const beforeCut = sent.length;
  blocked = true;
  for (const c of open.splice(0)) {
    await c.page.close({ code: 1011, reason: 'cut by the test' }).catch(() => {});
    await c.server.close().catch(() => {});
  }
  await expect(page.locator('.pane.focused .overlay')).not.toHaveCount(0, { timeout: 10000 });
  await page.keyboard.type(`echo CUT_$((6*7)) >> ${name}`);
  await page.keyboard.press('Enter');
  await page.waitForTimeout(4000);
  blocked = false;
  // 3. The stream comes back by itself (the page's backoff); nothing it held is sent.
  await paneReady(page);
  await page.waitForTimeout(2500);
  const afterCut = sent.slice(beforeCut).join('');
  expect(lines()).toEqual(['TM23_42']);
  expect(afterCut).not.toContain('TM23_');
  expect(afterCut).not.toContain('CUT_');

  // 4. A reload: a new page attaches again; still nothing is sent twice.
  const beforeReload = sent.length;
  await page.reload();
  await paneReady(page);
  await page.waitForTimeout(2500);
  expect(lines()).toEqual(['TM23_42']);
  expect(sent.slice(beforeReload).join('')).not.toContain('TM23_');

  // 5. The path still works: a fresh marker typed once lands once.
  await typeLine(page, `echo AFTER_$((6*7)) >> ${name}`);
  await expect.poll(lines, { timeout: 15000 }).toEqual(['TM23_42', 'AFTER_42']);
  await page.waitForTimeout(1000);
  expect(lines()).toEqual(['TM23_42', 'AFTER_42']);
  test.info().annotations.push({ type: 'tm23', description: JSON.stringify({ attaches, frames_sent: sent.length, file: lines() }) });
  expect(errs, errs.join('\n')).toEqual([]);
  await ctx.close();
});
