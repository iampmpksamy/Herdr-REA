// HERDR REA M07 Phase J: what survives a gateway restart and a core restart, measured with
// real process ids. Run by scripts against a gateway from scripts/m07-gateway-run.sh.
//   node gateway/tests/lifetime-e2e.mjs <base> <token-file> <sandbox-dir> <core-session> <core-binary> [out]
import { readFileSync, writeFileSync, existsSync } from "node:fs";
import { execFileSync, spawnSync } from "node:child_process";

const [base, tokenFile, sandbox, session, core, out] = process.argv.slice(2);
const origin = new URL(base).origin;
const results = [];
const record = (n, ok, d = "") => { results.push({ check: n, result: ok ? "PASS" : "FAIL", detail: String(d).slice(0, 400) }); console.log(`${ok ? "PASS" : "FAIL"}  ${n}${d ? ": " + String(d).slice(0, 180) : ""}`); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
let cookie = "", csrf = "";
async function api(method, path, body) {
  const headers = { "content-type": "application/json", origin, ...(cookie ? { cookie } : {}), ...(csrf ? { "x-csrf-token": csrf } : {}) };
  try {
    const r = await fetch(base + "/api/v1" + path, { method, headers, body: body === undefined ? undefined : JSON.stringify(body) });
    return { status: r.status, json: await r.json().catch(() => null), headers: r.headers };
  } catch { return { status: 0, json: null }; }
}
function attach(address) {
  const sock = new WebSocket(base.replace(/^http/, "ws") + `/api/v1/attach/${address}?cols=100&rows=30`, { protocols: ["rea-terminal.v1"], headers: { origin, cookie } });
  sock.binaryType = "arraybuffer";
  const t = { text: "", control: [], closed: null, sock };
  const dec = new TextDecoder();
  sock.onmessage = (e) => (typeof e.data === "string" ? t.control.push(JSON.parse(e.data)) : (t.text += dec.decode(e.data, { stream: true })));
  sock.onclose = (e) => (t.closed = e.code);
  sock.onerror = () => {};
  t.until = async (p, ms = 20000) => { const end = Date.now() + ms; while (Date.now() < end) { if (p(t)) return true; await sleep(100); } return false; };
  t.type = (s) => sock.send(new TextEncoder().encode(s));
  return t;
}
const alive = (pid) => spawnSync("kill", ["-0", String(pid)]).status === 0;
const ws = `${sandbox}/ws`;

const pw = "correct horse battery staple";
await api("POST", "/setup", { token: readFileSync(tokenFile, "utf8").trim(), username: "owner", password: pw });
const login = await api("POST", "/auth/login", { username: "owner", password: pw });
cookie = (login.headers.get("set-cookie") || "").split(";")[0];
csrf = login.json.csrf;

// A program that records each start, then waits.
let r = await api("POST", "/terminals", { kind: "shell", cwd: ws, name: "life" });
const addr = r.json.address;
const a = attach(addr);
await a.until((t) => t.control.some((c) => c.type === "hello"));
a.type("echo started >> runs.txt; exec sleep 1000\r");
await sleep(1500);
const sleepPid = Number(execFileSync("pgrep", ["-f", "^sleep 1000$"]).toString().trim().split("\n").pop());
record("program running", sleepPid > 0 && alive(sleepPid), `sleep pid ${sleepPid}`);

// 1. Gateway restart: the gateway is not the core; the program keeps running, same pid.
const gwPid = Number(readFileSync(`${sandbox}/gw.pid`, "utf8").trim());
process.kill(gwPid, "SIGTERM");
await a.until((t) => t.closed !== null, 10000);
record("gateway stopped: browser stream closed", a.closed !== null, `close ${a.closed}`);
record("gateway stopped: program still running", alive(sleepPid), `pid ${sleepPid}`);
execFileSync("bash", ["-c", `cd ${process.cwd()} && REA_KEEP=1 bash scripts/m07-gateway-run.sh restart-gateway ${sandbox.split("/").pop()}`]);
let up = false;
for (let i = 0; i < 50 && !up; i++) { up = (await api("GET", "/health")).status === 200; await sleep(200); }
r = await api("GET", "/terminals");
record("gateway restarted: same session cookie still valid", r.status === 200, r.status);
const b = attach(addr);
await b.until((t) => t.control.some((c) => c.type === "hello"));
record("gateway restarted: reattached to the same program", alive(sleepPid) && r.json.terminals.some((t) => t.address === addr), `pid ${sleepPid} alive=${alive(sleepPid)}`);

// 2. Core restart: the program ends; it is not re-run; the browser is told and reattaches.
execFileSync(core, ["server", "stop"], { env: { ...process.env, HC_SESSION: session, XDG_STATE_HOME: `${sandbox}/state` } });
const lost = await b.until((t) => t.control.some((c) => c.type === "lost") || t.closed !== null, 15000);
record("core stopped: browser told the stream was lost", lost, JSON.stringify(b.control.at(-1)));
await sleep(1000);
record("core stopped: the program ended (pid gone)", !alive(sleepPid), `pid ${sleepPid}`);
let back = null;
for (let i = 0; i < 40 && !back; i++) { const l = await api("GET", "/terminals"); back = l.json?.terminals?.find((t) => t.address === addr); await sleep(500); }
record("core back: the terminal is there again (kept, with a fresh shell)", !!back && back.foreground !== "sleep", JSON.stringify(back && { address: back.address, foreground: back.foreground, pid: back.pid }));
const c = attach(addr);
await c.until((t) => t.control.some((x) => x.type === "hello"));
await sleep(1500);
const runs = readFileSync(`${ws}/runs.txt`, "utf8").trim().split("\n");
record("nothing was re-run after the core restart", runs.length === 1 && !execFileSync("bash", ["-c", "pgrep -f '^sleep 1000$' || true"]).toString().trim(), `runs.txt lines ${runs.length}`);
c.type("echo AFTER_RESTART_OK\r");
record("the fresh shell works", await c.until((t) => /AFTER_RESTART_OK\r?\n/.test(t.text)));

const failed = results.filter((x) => x.result === "FAIL");
console.log(`\n${results.length - failed.length} pass, ${failed.length} fail`);
if (out) writeFileSync(out, JSON.stringify({ results }, null, 2) + "\n");
process.exit(failed.length ? 1 : 0);
