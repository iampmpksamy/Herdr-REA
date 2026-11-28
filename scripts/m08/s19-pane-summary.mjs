// HERDR REA M08 S19 (performance): the pane-timing evidence from scripts/m08/s19-pane-run.sh.
//
//   node scripts/m08/s19-pane-summary.mjs add <label> <out-dir>/samples.json
//       copies a variant's raw rounds into docs/evidence/m08/s19/performance/pane-timing/ as
//       <label>.samples.json.gz (gzip -9) and writes <label>.{cold,warm}.rounds.json and
//       <label>.{cold,warm}.percentiles.json (scripts/m08/measure.mjs, nearest rank)
//   node scripts/m08/s19-pane-summary.mjs summary
//       (re)writes pane-timing/summary.json from every variant below whose samples are there
//
// A flash is an Unplaced row in B's Spaces list (layout_around_click, recorded by the spec): a
// cold round "flashed" when the list showed one within 1 s before the click. Its length is that of
// the last Unplaced segment that started within 1 s before the click (the split's new terminal).
// Warm rounds make no split, so they cannot show this flash; they are counted apart.
import { existsSync, readFileSync, writeFileSync } from "node:fs";
import { gunzipSync, gzipSync } from "node:zlib";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import { summary } from "./measure.mjs";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const E = `${ROOT}/docs/evidence/m08/s19/performance/pane-timing`;
const VARIANTS = [
  ["chrome-sw-allow", "Chrome, service worker allowed (as CI), web/dist before the fix"],
  ["chrome-sw-block", "Chrome, service workers blocked, web/dist before the fix"],
  ["firefox-sw-allow", "Firefox, before the fix (first instrumentation: no press/release or layout capture)"],
  ["firefox-sw-allow-2", "Firefox, before the fix, layout timeline"],
  ["firefox-sw-allow-3", "Firefox, before the fix, layout timeline and press/release capture"],
  ["firefox-fixed", "Firefox, fixed web build (UNPLACED_GRACE_MS)"],
  ["chrome-fixed", "Chrome, fixed web build"],
  ["firefox-final-old", "final spec (with the Unplaced-flash check), Firefox, web/dist before the fix"],
  ["firefox-final-fixed", "final spec, Firefox, fixed web build"],
];

function load(label) {
  for (const [f, gz] of [[`${E}/${label}.samples.json.gz`, true], [`${E}/${label}.samples.json`, false]]) {
    if (existsSync(f)) return JSON.parse(gz ? gunzipSync(readFileSync(f)).toString("utf8") : readFileSync(f, "utf8"));
  }
  return null;
}
/** Closed Unplaced segments of a layout timeline: [{start, end, ms}] (ms relative to the click). */
function segments(layout) {
  const out = [];
  let start = null;
  for (const x of layout) {
    if (x.unplaced_rows > 0 && start === null) start = x.at;
    else if (x.unplaced_rows === 0 && start !== null) { out.push({ start, end: x.at, ms: x.at - start }); start = null; }
  }
  return out;
}
const hasLayout = (rows) => rows.length > 0 && rows.every((r) => Array.isArray(r.layout_around_click));
const flashed = (r) => r.layout_around_click.some((x) => x.at > -1000 && x.unplaced_rows > 0);

function add(label, samplesPath) {
  const raw = readFileSync(samplesPath);
  const d = JSON.parse(raw.toString("utf8"));
  writeFileSync(`${E}/${label}.samples.json.gz`, gzipSync(raw, { level: 9 }));
  for (const k of ["cold", "warm"]) {
    const rounds = d.flat.filter((r) => r.kind === k).map((r) => ({ push_ms: r.push_ms, pane1_ms: r.pane1_ms, pane2_ms: r.pane2_ms, wall_click_to_two_panes_ms: r.wall_click_to_two_panes_ms, chunk_ms: r.chunk_ms, page_age_ms: r.page_age_ms }));
    writeFileSync(`${E}/${label}.${k}.rounds.json`, JSON.stringify(rounds));
    const keys = [...new Set(rounds.flatMap((r) => Object.keys(r).filter((x) => typeof r[x] === "number")))];
    writeFileSync(`${E}/${label}.${k}.percentiles.json`, JSON.stringify({ rounds: rounds.length, fields: Object.fromEntries(keys.map((x) => [x, summary(rounds.map((r) => r[x]))])) }, null, 1) + "\n");
  }
  console.log(`added ${label}: ${d.cold.length} cold, ${d.warm.length} warm`);
}

function writeSummary() {
  const rows = [];
  for (const [label, what] of VARIANTS) {
    const d = load(label);
    if (!d) continue;
    const cold = d.cold, warm = d.warm;
    const known = hasLayout(cold);
    const split = [], before = [];
    if (known) for (const r of cold) {
      const s = segments(r.layout_around_click).filter((x) => x.start > -1000);
      if (s.length) { split.push(s[s.length - 1].ms); before.push(-s[s.length - 1].start); }
    }
    rows.push({
      label, what, browser: d.browser, service_workers: d.service_workers, started: d.started, finished: d.finished,
      cold_rounds: cold.length, warm_rounds: warm.length,
      cold_no_panes_30s: cold.filter((r) => !r.ok).map((r) => r.round), warm_no_panes_30s: warm.filter((r) => !r.ok).map((r) => r.round),
      cold_clicks_that_reached_no_link: cold.filter((r) => r.page_age_ms === null).map((r) => r.round),
      cold_rounds_with_unplaced_flash_within_1s: known ? cold.filter(flashed).length : "not recorded",
      warm_rounds_with_unplaced_flash_within_1s: hasLayout(warm) ? warm.filter(flashed).length : "not recorded",
      cold_split_flash_ms: known ? summary(split) : "not recorded",
      cold_split_flash_started_before_click_ms: known && before.length ? { min: Math.min(...before), max: Math.max(...before) } : known ? null : "not recorded",
      cold_click_to_first_pane_ms: summary(cold.map((r) => r.pane1_ms)), cold_click_to_two_panes_ms: summary(cold.map((r) => r.pane2_ms)),
      cold_click_to_url_ms: summary(cold.map((r) => r.push_ms)),
      warm_click_to_two_panes_ms: summary(warm.map((r) => r.pane2_ms)),
      sw_controlled_at_click: cold.filter((r) => r.sw_controlled_at_click === true).length,
    });
  }
  const before = rows.filter((r) => r.label.startsWith("firefox") && !r.label.includes("fixed") && typeof r.cold_rounds_with_unplaced_flash_within_1s === "number");
  const after = rows.filter((r) => r.label.includes("fixed"));
  writeFileSync(`${E}/summary.json`, JSON.stringify({
    what: "second browser opens a space: ms from the click (B's page clock) to the URL change, the first and the second .pane; percentiles over the rounds that navigated (scripts/m08/measure.mjs summary, nearest rank); Unplaced flashes from the spec's layout timeline",
    label: "computed by scripts/m08/s19-pane-summary.mjs from the variants' raw samples, which were newly executed by the S19 performance part on 2026-11-28 (each variant's own start/finish below)",
    spec: "web/e2e/s19-pane-timing.spec.ts",
    runner: "scripts/m08/s19-pane-run.sh (the S19 runs used the same steps from <repo>/.tools/m08/s19-perf/pane-run.sh; moved into the repo in the S19 review); sandbox Hub run w, release gateway built from f6b4de8",
    resource_limits: "browsers A and B (one Playwright process) share one systemd scope of 2 CPUs and 3 GiB (CPUQuota=200%, MemoryMax=3G); the Hub runs in its own scope of 2 CPUs and 2 GiB (CPUQuota=200%, MemoryMax=2G, the sandbox default)",
    flash_definition: "a cold round flashed when B's Spaces list showed an Unplaced row within 1 s before the click; cold_split_flash_ms is the length of the last Unplaced segment that started within that second (the split's new terminal). Warm rounds make no split before the click, so they cannot show it and are counted apart",
    totals: {
      firefox_before_fix_cold_rounds_with_layout: before.reduce((n, r) => n + r.cold_rounds, 0),
      firefox_before_fix_cold_flashes: before.reduce((n, r) => n + r.cold_rounds_with_unplaced_flash_within_1s, 0),
      firefox_before_fix_warm_flashes: before.reduce((n, r) => n + (typeof r.warm_rounds_with_unplaced_flash_within_1s === "number" ? r.warm_rounds_with_unplaced_flash_within_1s : 0), 0),
      after_fix_cold: after.map((r) => ({ label: r.label, cold_rounds: r.cold_rounds, flashes: r.cold_rounds_with_unplaced_flash_within_1s, no_panes: r.cold_no_panes_30s.length })),
      chrome_before_fix_flash: "not recorded (chrome-sw-allow and chrome-sw-block had no layout timeline)",
    },
    variants: rows,
  }, null, 1) + "\n");
  for (const r of rows) console.log(r.label, r.cold_rounds, "no-panes", JSON.stringify(r.cold_no_panes_30s), "flash cold", r.cold_rounds_with_unplaced_flash_within_1s, "warm", r.warm_rounds_with_unplaced_flash_within_1s, "split", JSON.stringify(r.cold_split_flash_ms?.p50 ?? r.cold_split_flash_ms), "p50/p95", r.cold_click_to_two_panes_ms.p50, r.cold_click_to_two_panes_ms.p95);
}

const [cmd, ...rest] = process.argv.slice(2);
if (cmd === "add" && rest.length === 2) add(rest[0], rest[1]);
else if (cmd === "summary") writeSummary();
else { console.error("usage: node scripts/m08/s19-pane-summary.mjs add <label> <samples.json> | summary"); process.exit(2); }
