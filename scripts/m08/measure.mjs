#!/usr/bin/env node
// HERDR REA M08 S10: measurement helpers shared by the M08 end-to-end scripts (settle times,
// take races, latencies), and a small CLI that summarizes a rounds file.
//
//   node scripts/m08/measure.mjs <rounds.json> [field ...]
//     rounds.json: a JSON array of objects (one per round). Prints, per numeric field (default:
//     every field that is a number in some round), {n, min, p50, p95, p99, max, mean} as JSON.
//
// Library:
//   import { pct, summary, timed, until, sleep } from './measure.mjs';
//   pct([..], 95)            nearest-rank percentile (the value at rank ceil(p/100 * n))
//   summary([..])            {n, min, p50, p95, p99, max, mean}
//   await until(pred, ms)    polls pred (sync or async) every `step` ms; true when it held
//   await timed(pred, ms)    {ok, ms}: how long until pred held (from the call)
import { readFileSync } from 'node:fs';
import { pathToFileURL } from 'node:url';

export const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

/** Nearest-rank percentile of the numbers in `xs` (null when empty). */
export function pct(xs, p) {
  const s = xs.filter((x) => typeof x === 'number' && Number.isFinite(x)).sort((a, b) => a - b);
  if (!s.length) return null;
  return s[Math.min(s.length - 1, Math.max(0, Math.ceil((p / 100) * s.length) - 1))];
}

export function summary(xs) {
  const s = xs.filter((x) => typeof x === 'number' && Number.isFinite(x));
  if (!s.length) return { n: 0, min: null, p50: null, p95: null, p99: null, max: null, mean: null };
  const sum = s.reduce((a, b) => a + b, 0);
  return { n: s.length, min: Math.min(...s), p50: pct(s, 50), p95: pct(s, 95), p99: pct(s, 99), max: Math.max(...s), mean: Math.round((sum / s.length) * 10) / 10 };
}

export async function until(pred, ms = 5000, step = 20) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    try { if (await pred()) return true; } catch {}
    await sleep(step);
  }
  try { return !!(await pred()); } catch { return false; }
}

export async function timed(pred, ms = 5000, step = 20) {
  const t0 = Date.now();
  const ok = await until(pred, ms, step);
  return { ok, ms: Date.now() - t0 };
}

function main(argv) {
  const [file, ...fields] = argv;
  if (!file) {
    console.error('usage: node scripts/m08/measure.mjs <rounds.json> [field ...]');
    return 2;
  }
  const rounds = JSON.parse(readFileSync(file, 'utf8'));
  if (!Array.isArray(rounds)) { console.error('the file must hold a JSON array'); return 2; }
  const keys = fields.length ? fields : [...new Set(rounds.flatMap((r) => Object.keys(r).filter((k) => typeof r[k] === 'number')))];
  const out = {};
  for (const k of keys) out[k] = summary(rounds.map((r) => r[k]));
  console.log(JSON.stringify({ rounds: rounds.length, fields: out }, null, 1));
  return 0;
}

if (import.meta.url === pathToFileURL(process.argv[1] ?? '').href) process.exit(main(process.argv.slice(2)));
