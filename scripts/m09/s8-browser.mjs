// OpTermix M09 S8 (gate 14): one signed-in browser tab kept open across the Hub upgrade. Chrome
// (Playwright, channel chrome, headless) with a throwaway profile inside the sandbox.
//
//   node scripts/m09/s8-browser.mjs <hub url> <work dir>
//
// Phase 1: sign in to the Hub, open the app, put a probe value into rea.view.v1, and record
// document.title, the manifest, and the browser storage as the page sees it at document start.
// Writes <work>/before.json, then waits for <work>/go (the Hub was upgraded meanwhile).
// Phase 2: reload the same tab (until the service worker serves the new app, see below); record the same facts (after.json): still signed in (no sign-in
// page, the API answers 200 with the same cookie), rea.tabs.v1 / rea.view.v1 as before, the new
// title and manifest (same manifest id). An installed PWA is not covered (headless Chrome
// cannot install one); the manifest identity is what a PWA update keys on.
import { existsSync, writeFileSync } from "node:fs";
import { createRequire } from "node:module";
import { resolve, dirname } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const require = createRequire(`${ROOT}/web/package.json`);
const { chromium } = require("playwright");
const [hub, work] = process.argv.slice(2);
if (!/^http:\/\/127\.0\.0\.1:\d{4,5}$/.test(hub ?? "") || !resolve(work ?? "/").includes("/.tools/m09/s8/sb/")) {
  console.error("usage: s8-browser.mjs http://127.0.0.1:<port> <.tools/m09/s8/sb/...>");
  process.exit(2);
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const PW = "s8 correct horse battery staple";

const ctx = await chromium.launchPersistentContext(`${work}/profile`, { channel: "chrome", headless: true, args: ["--no-first-run", "--no-default-browser-check"] });
try {
  // The storage as the page finds it, before any app code runs.
  await ctx.addInitScript(() => {
    try { window.__s8 = { tabs: localStorage.getItem("rea.tabs.v1"), view: localStorage.getItem("rea.view.v1"), client: sessionStorage.getItem("rea.client_id") }; } catch { window.__s8 = null; }
  });
  const page = ctx.pages()[0] ?? (await ctx.newPage());
  const login = await ctx.request.post(`${hub}/api/v1/auth/login`, { data: { username: "owner", password: PW }, headers: { origin: hub } });
  const facts = async () => {
    await page.waitForLoadState("networkidle").catch(() => {});
    await sleep(1500);
    const man = await page.evaluate(async () => {
      const l = document.querySelector('link[rel="manifest"]');
      if (!l) return null;
      const r = await fetch(l.href);
      const m = await r.json();
      return { href: l.getAttribute("href"), name: m.name, short_name: m.short_name, id: m.id ?? null, start_url: m.start_url, scope: m.scope };
    });
    const api = await page.evaluate(async () => (await fetch("/api/v2/devices", { credentials: "same-origin" })).status);
    const cookies = (await ctx.cookies(hub)).map((c) => ({ name: c.name, httpOnly: c.httpOnly, sameSite: c.sameSite, value_len: c.value.length, value_sha: null }));
    const cookieVal = (await ctx.cookies(hub)).find((c) => /rea_session$/.test(c.name))?.value ?? "";
    return {
      url: new URL(page.url()).pathname, title: await page.title(), manifest: man, api_status: api, cookies,
      cookie_fingerprint: cookieVal ? (await import("node:crypto")).createHash("sha256").update(cookieVal).digest("hex").slice(0, 12) : null,
      at_start: await page.evaluate(() => window.__s8),
      now: await page.evaluate(() => ({ tabs: localStorage.getItem("rea.tabs.v1"), view: localStorage.getItem("rea.view.v1"), client: sessionStorage.getItem("rea.client_id") })),
    };
  };
  await page.goto(hub + "/");
  await page.waitForLoadState("networkidle").catch(() => {});
  await page.evaluate(() => {
    const v = JSON.parse(localStorage.getItem("rea.view.v1") ?? "{}");
    v.s8probe = "kept-across-the-hub-upgrade";
    localStorage.setItem("rea.view.v1", JSON.stringify(v));
  });
  const before = { login: login.status(), ...(await facts()) };
  writeFileSync(`${work}/before.json`, JSON.stringify(before, null, 1));
  const end = Date.now() + 30 * 60 * 1000;
  while (!existsSync(`${work}/go`) && Date.now() < end) await sleep(250);
  // The app is served by its Angular service worker: the first reload after the Hub upgrade can
  // still be the cached 0.8.0 app while the worker fetches the new version. Reload until the new
  // title shows (a person reloading or reopening the tab), at most 12 times.
  let reloads = 0, after = null;
  const first = { at_start: null };
  while (reloads < 12) {
    await page.reload();
    reloads += 1;
    after = await facts();
    if (reloads === 1) first.at_start = after.at_start;
    if (/OpTermix/.test(after.title)) break;
    await sleep(2500);
  }
  after.reloads = reloads;
  after.first_reload_at_start = first.at_start;
  writeFileSync(`${work}/after.json`, JSON.stringify(after, null, 1));
} finally {
  await ctx.close();
}
