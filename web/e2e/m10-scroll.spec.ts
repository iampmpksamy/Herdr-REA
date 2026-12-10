// OpTermix (after 0.11.0) m10-scroll: a page taller than the window scrolls inside the window.
// Found by the owner: on Pair a device, "Approve device" lay below the window and the page did
// not scroll; only zooming the browser out reached it. The rule that gives a page the height left
// under the top bar was in the shell's scoped styles and matched no page, so every page was as
// tall as its content while the body does not scroll. No test saw it: Playwright scrolls an
// element into view by script before it clicks, which works where a person's wheel does not.
// This spec therefore measures and turns the wheel itself, and never lets Playwright scroll.
// That "Approve device" is reached with the wheel is checked in m10-phone, on the request that
// spec makes anyway: the Hub takes five pairing requests from one address in ten minutes, and a
// request of this spec's own in each browser was one too many (the first CI run said 429).
import { expect, test, type Page } from '@playwright/test';
import { newContext, signIn, wheel } from './m08-helpers';

/** The page's own box and what the window gives it. */
const box = (page: Page) =>
  page.evaluate(() => {
    const content = document.querySelector<HTMLElement>('rea-shell .content')!;
    const host = Array.from(content.children).find((c) => c.tagName !== 'ROUTER-OUTLET' && !c.classList.contains('offline')) as HTMLElement;
    const pg = host.querySelector<HTMLElement>('.page')!;
    return { window: innerHeight, content: content.clientHeight, host: host.clientHeight, page: pg.clientHeight, inside: pg.scrollHeight, top: pg.scrollTop, bodyScrolled: document.scrollingElement!.scrollTop };
  });

test('a page is as tall as the window lets it be, and scrolls inside it', async ({ browser }) => {
  const { ctx, page } = await newContext(browser, { width: 1280, height: 560 });
  await signIn(page);
  for (const path of ['/', '/apps', '/settings/devices', '/settings/server', '/pair']) {
    await page.goto(path);
    await expect(page.locator('rea-shell .content .page')).toBeVisible();
    await page.waitForTimeout(400);
    const b = await box(page);
    expect(b.content, `${path}: the content area fits in the window`).toBeLessThanOrEqual(b.window);
    expect(b.host, `${path}: the page takes the content area's height, not its own content's`).toBe(b.content);
    expect(b.page, `${path}: so does its scrolling box`).toBe(b.content);
    if (b.inside > b.page + 1) {
      await wheel(page, 300);
      const after = await box(page);
      expect(after.top, `${path}: the wheel scrolls the page (${b.inside} px inside ${b.page})`).toBeGreaterThan(0);
      expect(after.bodyScrolled, `${path}: the page scrolls, not the document`).toBe(0);
    }
  }
  await ctx.close();
});
