#!/usr/bin/env node
// HERDR REA M08 S11: a deterministic fake coding agent for tests (never a real provider). It
// reports its state only through OSC 7501, the way herdr-core 0.1.22 records it:
//
//   ESC ] 7501 ; state=<working|idle|done|blocked|error> : app=<app> [: kind=<permission|question|auth>] ESC \
//
// (it sends no `msg=`; the core keeps one only as base64, see docs/AGENT-INTEGRATION.md). Its blocked prompts are answered by one key read from the
// terminal (raw mode): `y` approves, `n` denies, which is exactly what the connector's verified
// test adapter (cargo feature `test-adapters`, connector/src/answers.rs) writes. Every key that
// reaches it is logged, so a test can tell that an answer arrived exactly once.
//
//   node scripts/m08/fake-agent.mjs [--app rea-fake-agent] [--log <file.jsonl>] [--ctl <file>] [--steps <s1,s2,...>]
//
// Steps run in order: `working`, `idle`, `done`, `error`, `blocked:<kind>` (report only),
// `ask:<kind>` (report blocked, print a prompt, wait for one key, print ANSWER=<key>),
// `sleep:<ms>`, `cycle:<n>:<ms>` (n reports alternating working/done, one every <ms>), `exit:<code>`.
// With --ctl, each new line appended to that file is a further list of steps (polled every 20 ms);
// the agent keeps running until `exit`. The log has one JSON line per event:
// {t:'emit', state, kind, at} for each report (at = Date.now() right before the OSC is written),
// {t:'key', hex, at} for each chunk read from the terminal, {t:'answer', key, kind, at}.
import { appendFileSync, existsSync, readFileSync } from "node:fs";

const args = process.argv.slice(2);
const opt = (name, dflt = null) => { const i = args.indexOf(`--${name}`); return i >= 0 && i + 1 < args.length ? args[i + 1] : dflt; };
const APP = opt("app", "rea-fake-agent");
const LOG = opt("log");
const CTL = opt("ctl");
const KINDS = new Set(["permission", "question", "auth"]);
const STATES = new Set(["working", "idle", "done", "blocked", "error"]);
if (!/^[A-Za-z0-9._-]{1,40}$/.test(APP)) { console.error("--app: letters, digits, . _ - only"); process.exit(2); }

const log = (o) => { if (LOG) appendFileSync(LOG, JSON.stringify(o) + "\n"); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function emit(state, kind = null) {
  if (!STATES.has(state) || (kind !== null && !KINDS.has(kind))) throw new Error(`bad report ${state} ${kind}`);
  const osc = `\x1b]7501;state=${state}:app=${APP}${kind ? `:kind=${kind}` : ""}\x1b\\`;
  log({ t: "emit", state, kind, at: Date.now() });
  process.stdout.write(osc);
  process.stdout.write(`[fake-agent] ${state}${kind ? ` (${kind})` : ""}\r\n`);
}

// ---- the terminal: raw keys, each logged ---------------------------------------------------------
let waiting = null;
let asked = 0;
if (process.stdin.isTTY) process.stdin.setRawMode(true);
process.stdin.on("data", (chunk) => {
  log({ t: "key", hex: Buffer.from(chunk).toString("hex"), at: Date.now() });
  if (chunk.includes(3)) process.exit(130);
  if (waiting) { const w = waiting; waiting = null; w(String.fromCharCode(chunk[0])); }
});
process.stdin.on("end", () => {});

async function ask(kind) {
  asked += 1;
  emit("blocked", kind);
  process.stdout.write(`Allow fake action #${asked} (${kind})? [y/n] `);
  const key = await new Promise((r) => (waiting = r));
  log({ t: "answer", key, kind, at: Date.now() });
  process.stdout.write(`\r\nANSWER=${key === "y" ? "y" : key === "n" ? "n" : "other"}\r\n`);
}

// ---- steps --------------------------------------------------------------------------------------
const queue = [];
const push = (list) => { for (const s of String(list).split(",").map((x) => x.trim()).filter(Boolean)) queue.push(s); };
if (opt("steps")) push(opt("steps"));

async function run(step) {
  const [word, a, b] = step.split(":");
  if (STATES.has(word) && word !== "blocked") return emit(word);
  switch (word) {
    case "blocked": return emit("blocked", a || "question");
    case "ask": return ask(a || "permission");
    case "sleep": return sleep(Number(a) || 0);
    case "cycle": {
      const n = Number(a) || 0, ms = Number(b) || 1000;
      for (let i = 0; i < n; i++) { emit(i % 2 === 0 ? "working" : "done"); await sleep(ms); }
      return;
    }
    case "exit": process.exit(Number(a) || 0);
    default: process.stdout.write(`[fake-agent] unknown step ${step}\r\n`);
  }
}

let ctlLines = 0;
function pollCtl() {
  if (!CTL || !existsSync(CTL)) return;
  const lines = readFileSync(CTL, "utf8").split("\n");
  // Only complete lines (a line is complete once its newline was written).
  const done = lines.slice(0, -1);
  for (let i = ctlLines; i < done.length; i++) push(done[i]);
  ctlLines = Math.max(ctlLines, done.length);
}

process.stdout.write(`[fake-agent] ${APP} pid ${process.pid}\r\n`);
for (;;) {
  pollCtl();
  if (queue.length) { await run(queue.shift()); continue; }
  if (!CTL) break;
  await sleep(20);
}
// No --ctl: stay alive after the steps (an agent waiting at its own prompt).
setInterval(() => {}, 1 << 30);
