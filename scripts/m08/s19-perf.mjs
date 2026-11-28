// HERDR REA M08 S19: the performance and reliability run (brief: 3 clients, 2 sandbox desktops
// plus the Hub core, 10 spaces, 20 terminals, fake-agent status, 50 MB output, network cuts;
// p50/p95, CPU, RSS, reconnect times; scaled down if the watchdog trips).
//
//   M08_SANDBOX_ROOT=<repo>/.tools/m08/s19-pf HEAVY_WAIT_LOCK=14400 scripts/heavy.sh 3000 \
//     node scripts/m08/s19-perf.mjs <port> <display> <out-dir> [full|half|smoke]
//
// Optional: GUI_GATEWAY / GUI_CONNECTOR / GUI_APP (the binaries to run; defaults below) and
// S19_OUTER_CMD (the wrapper's command line, e.g. the heavy.sh call, recorded as given). run.json's
// `command` is built from the real environment and argv of this process, never a template.
//
// Topology (sandbox run "p"; one GUI at a time on this host, as S11):
//   desktop A = device d: the REAL release desktop window on Xvfb :<display>, its core and its connector;
//   desktop B = device e: core and connector, no window;
//   the Hub = device hub: a loopback sandbox Hub (systemd scope, 2 CPU / 2 GB) and its own core.
//   Each connector reaches the Hub through its own cutproxy (scripts/m08/cutproxy.mjs); the three
//   clients reach it through a third one. Clients are Node over the Hub's v2 API, rea-sync.v1 and
//   rea-terminal.v2 (stand-ins for browser tabs; the browser itself is measured apart in
//   web/e2e/s19-pane-timing.spec.ts). Client reconnects follow the web app's own schedules
//   (sync: 500 ms x 2^n, +-20 %; terminal streams: 500 ms x 2^n), so the times are what a tab sees.
// Load (full):
//   10 spaces: 5 made by desktop A's window (space.new), 5 on the Hub core through the web API
//   (POST /machines/{id}/terminals, place new_space). 20 terminals: 14 fake agents
//   (scripts/m08/fake-agent.mjs, OSC 7501 only: A 5 in its spaces, B 4 unplaced, Hub 5 in its
//   spaces), 3 echo terminals (`cat`, one per machine) and 3 output terminals (one per machine).
//   3 clients: C1 watches the 3 output terminals and A's 5 agents, C2 the 3 output terminals and
//   the Hub's 5 agents, C3 types into the 3 echo terminals; all three hold a sync socket.
//   Agents report working/done every 2 s each (staggered) for the whole run.
// Phases: baseline (60 s), output (50 MiB in all: 3 x 16.7 MiB written as fast as the path takes
//   it, both watchers attached), sustained output (256 KiB/s into each of the 3 terminals for 60 s,
//   about 45 MiB more), cuts (5 rounds: both connector links reset at once, then the
//   clients' path reset 30 s later; rounds 65 s apart so the connector backoff starts at 1 s each
//   time), a 10 s outage (connections refused) on both links, a 5 s pause (bytes held) on both
//   links, and a Hub restart.
// Measured: status propagation (agent report -> each client's terminals event), keystroke echo
//   (C3 -> core -> C3), output throughput, byte-exact delivery and delivery delay, link
//   offline/online times, client sync resume and stream re-attach times, CPU and RSS of every
//   process group (1 s samples; RSS and MemAvailable in MiB), the burst's CPU as the tick delta
//   over its exact window, and the desktop window's CPU per thread group. After the Hub restart,
//   no desktop may be reported online (machines API, each client's first snapshot after the
//   restart) before its link is back in the Hub's own log (S19-PERF-1).
// Controls (S19 review), 30 s each: "window-idle" (the window up, no spaces or agents of this run
//   yet), "agents-quiet" (the 5 agents in the window's spaces running, no report yet),
//   "agents-working" (every agent reported working once and holds it), "agents-done" (every agent
//   reported done once and holds it).
// Targets: the brief's Phase P "reconnection within five seconds where the core and network are
//   available" is checked per leg (link resets, client-path resets, the 10 s outage from `up`, the
//   Hub restart from the Hub answering) for links/sync and for terminal streams. After the outage
//   the run waits (at most 60 s after `up`) for every closed stream to re-attach and records when.
// Nothing is typed into a terminal except the echo markers (into `cat`) and the one `exec` line
// that starts each Hub-core fake agent in its shell. Everything started is stopped and the run
// destroyed at the end (also on SIGTERM from heavy.sh's watchdog); host snapshots before/after.
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { appendFileSync, chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, readdirSync, readlinkSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import net from "node:net";
import { dirname, resolve, sep, basename } from "node:path";
import { fileURLToPath } from "node:url";
import { summary, until, sleep } from "./measure.mjs";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const HOME = process.env.HOME ?? "/nonexistent";
const SBX = `${ROOT}/scripts/m08-sandbox.sh`;
const CORE_BIN = `${ROOT}/.tools/vendor-core-linux/0.1.22/herdr-core`;
const FAKE = `${ROOT}/scripts/m08/fake-agent.mjs`;
const CUTPROXY = `${ROOT}/scripts/m08/cutproxy.mjs`;
const NEUTRAL_SHELL = `${ROOT}/scripts/m08/neutral-shell.sh`;
const NODE = process.execPath;
const SB_ROOT = process.env.M08_SANDBOX_ROOT;
const RUN = "p", DA = "d", DB = "e", GUI = `${RUN}-${DA}`;
const [port, display, outDir, scaleArg = "full"] = process.argv.slice(2);
if (!port || !display || !outDir || !SB_ROOT) {
  console.error("usage: M08_SANDBOX_ROOT=<repo>/.tools/m08/s19-pf node scripts/m08/s19-perf.mjs <port> <display> <out-dir> [full|half|smoke]");
  process.exit(2);
}
if (resolve(SB_ROOT) !== `${ROOT}/.tools/m08/s19-pf`) { console.error("M08_SANDBOX_ROOT must be <repo>/.tools/m08/s19-pf"); process.exit(2); }
const SCALES = {
  // agents per machine, spaces per machine (A, Hub), output bytes in all, baseline s, cut rounds
  full: { agents: { A: 5, B: 4, H: 5 }, floodTotal: 50 * 1024 * 1024, baselineS: 60, cutRounds: 5 },
  half: { agents: { A: 3, B: 2, H: 2 }, floodTotal: 25 * 1024 * 1024, baselineS: 40, cutRounds: 3 },
  // A short shake-down of the harness itself (not a performance result).
  smoke: { agents: { A: 2, B: 1, H: 1 }, floodTotal: 3 * 1024 * 1024, baselineS: 10, cutRounds: 1, roundMs: 25000, clientCutAtMs: 12000 },
};
const SCALE = SCALES[scaleArg];
if (!SCALE) { console.error("scale must be full, half or smoke"); process.exit(2); }
const ROUND_MS = SCALE.roundMs ?? 65000, CLIENT_CUT_AT_MS = SCALE.clientCutAtMs ?? 30000;
const RUN_ID = `s19perf-${new Date().toISOString().replace(/[-:]/g, "").slice(0, 15)}`;
const APPDIR = `${SB_ROOT}/app`;
const APP = `${APPDIR}/herdr-app`;
const CONN = `${APPDIR}/herdr-rea-connector`;
const GW = `${SB_ROOT}/gw/herdr-rea-gateway`;
const SRC_APP = process.env.GUI_APP ?? `${ROOT}/target/linux/x86_64-unknown-linux-gnu/release/herdr-app`;
const SRC_CONN = process.env.GUI_CONNECTOR ?? `${ROOT}/.tools/m08/s19-perf/bin/herdr-rea-connector`;
const SRC_GW = process.env.GUI_GATEWAY ?? `${ROOT}/.tools/m08/s19-perf/bin/herdr-rea-gateway`;
const GUI_DIR = `${ROOT}/.tools/gui/${GUI}`;
const HOME_A = `${GUI_DIR}/home`;
const HOME_B = `${SB_ROOT}/${RUN}/${DB}/apphome`;
const USERHOME = `${SB_ROOT}/userhome`;
const WORK = `${SB_ROOT}/work`;
const SOCK = `${HOME_A}/herdr-app.sock`;
const PW = "s19 sandbox owner passphrase";
const env = { ...process.env, M08_SANDBOX_ROOT: SB_ROOT };
const APPNAME = "rea-fake-agent";
const AGENT_EVERY_MS = 2000;
mkdirSync(outDir, { recursive: true });

const results = [];
const metrics = {};
const notes = [];
const redact = (s) => String(s).split(ROOT).join("<repo>").split(HOME).join("~")
  .replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{43}(?![A-Za-z0-9_-])/g, "<b64u-key>").replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{86}(?![A-Za-z0-9_-])/g, "<b64u-sig>");
// The command as it really ran: the variables that choose the sandbox and the binaries (when set),
// this script and its argv; the wrapper only when the caller passes it in S19_OUTER_CMD.
const shq = (s) => (/^[A-Za-z0-9_@%+=:,./<>~-]+$/.test(s) ? s : `'${String(s).replace(/'/g, "'\\''")}'`);
const COMMAND = redact([
  ...["M08_SANDBOX_ROOT", "GUI_APP", "GUI_CONNECTOR", "GUI_GATEWAY", "HEAVY_WAIT_LOCK", "RUSTUP_TOOLCHAIN", "CARGO_INCREMENTAL"].filter((k) => process.env[k] !== undefined).map((k) => `${k}=${shq(process.env[k])}`),
  "node", shq(process.argv[1].startsWith(ROOT + "/") ? process.argv[1].slice(ROOT.length + 1) : process.argv[1]), ...process.argv.slice(2).map(shq),
].join(" "));
const OUTER_COMMAND = process.env.S19_OUTER_CMD ? redact(process.env.S19_OUTER_CMD) : null;
/** kind "check": the harness or the product did what it must; kind "target": a figure from the
 *  brief's Phase P (a miss is a FAIL here and is reported as a missed target). */
const record = (name, ok, detail = "", kind = "check") => {
  detail = redact(typeof detail === "string" ? detail : JSON.stringify(detail));
  results.push({ check: name, kind, result: ok ? "PASS" : "FAIL", detail: detail.slice(0, 1500) });
  console.log(`${ok ? "PASS" : "FAIL"}  ${kind === "target" ? "[target] " : ""}${name}${detail ? ": " + detail.slice(0, 400) : ""}`);
};
const CROCK = "0123456789abcdefghjkmnpqrstvwxyz";
const crock = (n) => Array.from(randomBytes(n), (b) => CROCK[b & 31]).join("");
const opId = () => "op_" + crock(26);
const newClientId = () => "cl_" + crock(26);
const docId = (k) => k + randomBytes(16).toString("hex");
const stamp = () => new Date().toISOString();
const log = (s) => console.log(`[${stamp()}] ${s}`);

// ---- phases -------------------------------------------------------------------------------------
let phase = "setup";
const phases = [];
function enter(name) { const at = Date.now(); if (phases.length) phases[phases.length - 1].end = at; phases.push({ phase: name, start: at, end: null }); phase = name; log(`phase ${name}`); }
const phaseAt = (t) => { for (let i = phases.length - 1; i >= 0; i--) if (t >= phases[i].start) return phases[i].phase; return "setup"; };

// ---- the sandbox --------------------------------------------------------------------------------
const sandbox = (args, extra = {}, opts = {}) => execFileSync("bash", [SBX, ...args], { cwd: ROOT, env: { ...env, ...extra }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 120000, ...opts });
/** Async (never blocks the event loop: sockets keep their arrival times). */
const sandboxAsync = (args, extra = {}) => new Promise((res) => {
  const c = spawn("bash", [SBX, ...args], { cwd: ROOT, env: { ...env, ...extra }, stdio: ["ignore", "pipe", "pipe"] });
  let out = "", err = "";
  c.stdout.on("data", (d) => (out += d)); c.stderr.on("data", (d) => (err += d));
  c.on("close", (code) => res({ code, out, err }));
});
const asDevice = (dev, args, opts = {}) => spawnSync("bash", [SBX, "exec", RUN, dev, ...args], { cwd: ROOT, env, encoding: "utf8", timeout: 60000, ...opts });
const devEnvCache = {};
const devEnv = (dev) => (devEnvCache[dev] ??= JSON.parse(sandbox(["env", RUN, dev, "--json"])));
const readJson = (p) => { try { return JSON.parse(readFileSync(p, "utf8")); } catch { return null; } };
function connector(dev, home, args, stdin) {
  const r = asDevice(dev, ["env", `HOME=${USERHOME}`, "SHELL=/bin/bash", CONN, "--home", home, "--session", devEnv(dev).env.HC_SESSION, "--hc", devEnv(dev).hc, ...args, "--json"], { input: stdin, timeout: 30000 });
  let json = null;
  try { json = JSON.parse(String(r.stdout ?? "").trim().split("\n").pop()); } catch {}
  return { code: r.status, json };
}
const sha256 = (p) => createHash("sha256").update(readFileSync(p)).digest("hex");

/** A device's own `hc connect`, framed (the explicit-session guard re-checked here). */
class CoreClient {
  static async open(dev) {
    const j = devEnv(dev);
    const e = { ...process.env };
    for (const k of Object.keys(e)) if (j.unset.includes(k) || j.unset_prefixes.some((p) => k.startsWith(p))) delete e[k];
    Object.assign(e, j.env);
    if (e.HC_SESSION !== `rea-m08-${RUN}-${dev}`) throw new Error(`refusing HC_SESSION ${e.HC_SESSION}`);
    if (!resolve(e.XDG_RUNTIME_DIR).startsWith(resolve(SB_ROOT) + sep)) throw new Error("refusing: runtime dir outside the sandbox");
    if (realpathSync(j.hc) !== realpathSync(CORE_BIN)) throw new Error("refusing: not the vendored core");
    const c = new CoreClient();
    c.buf = Buffer.alloc(0); c.pending = new Map(); c.nextId = 1; c.hello = null;
    c.proc = spawn(j.hc, ["connect"], { env: e, stdio: ["pipe", "pipe", "ignore"] });
    c.proc.stdin.on("error", () => {});
    await new Promise((res, rej) => {
      const t = setTimeout(() => rej(new Error("no hello from hc connect")), 15000);
      c.proc.stdout.on("data", (chunk) => {
        c.buf = Buffer.concat([c.buf, chunk]);
        if (!c.hello) {
          const nl = c.buf.indexOf(10);
          if (nl < 0) return;
          c.hello = JSON.parse(c.buf.subarray(0, nl).toString()).result;
          c.buf = c.buf.subarray(nl + 1);
          clearTimeout(t); res();
        }
        while (c.buf.length >= 9) {
          const ch = c.buf.readUInt32LE(0), len = c.buf.readUInt32LE(5);
          if (c.buf.length < 9 + len) break;
          const payload = c.buf.subarray(9, 9 + len); c.buf = c.buf.subarray(9 + len);
          if (ch !== 0) continue;
          const msg = JSON.parse(payload.toString());
          const w = c.pending.get(msg.id);
          if (w) { c.pending.delete(msg.id); msg.error ? w.rej(new Error(JSON.stringify(msg.error))) : w.res(msg.result); }
        }
      });
      c.proc.stdin.write(JSON.stringify({ jsonrpc: "2.0", id: 0, method: "hello", params: { framed: true } }) + "\n");
    });
    return c;
  }
  call(method, params = {}) {
    const id = this.nextId++;
    const body = Buffer.from(JSON.stringify({ jsonrpc: "2.0", id, method, params }));
    const h = Buffer.alloc(9); h.writeUInt32LE(0, 0); h[4] = 0; h.writeUInt32LE(body.length, 5);
    return new Promise((res, rej) => { this.pending.set(id, { res, rej }); this.proc.stdin.write(Buffer.concat([h, body])); setTimeout(() => rej(new Error(`${method}: no reply`)), 15000); });
  }
  close() { try { this.proc.kill(); } catch {} }
}

// ---- the desktop's control socket ---------------------------------------------------------------
function appCall(cmd, timeout = 35000) {
  return new Promise((res, rej) => {
    const s = net.createConnection(SOCK);
    let buf = "";
    s.setEncoding("utf8");
    s.setTimeout(timeout, () => { s.destroy(); rej(new Error("the window did not answer")); });
    s.on("data", (d) => { buf += d; const nl = buf.indexOf("\n"); if (nl >= 0) { s.destroy(); try { res(JSON.parse(buf.slice(0, nl))); } catch (e) { rej(e); } } });
    s.on("error", rej);
    s.write(JSON.stringify(cmd) + "\n");
  });
}
const app = { do: (command, args) => appCall({ do: command, args }), ls: () => appCall({ ls: true }), status: () => appCall({ status: true }) };

// ---- cutproxy (own process, loopback control API) -----------------------------------------------
async function startProxy(target, name) {
  const child = spawn(NODE, [CUTPROXY, "--target", target, "--control", "127.0.0.1:0"], { stdio: ["pipe", "pipe", "ignore"] });
  const ready = await new Promise((res, rej) => {
    let buf = "";
    const t = setTimeout(() => rej(new Error("cutproxy did not start")), 10000);
    child.stdout.on("data", (d) => { buf += d; const nl = buf.indexOf("\n"); if (nl >= 0) { clearTimeout(t); res(JSON.parse(buf.slice(0, nl))); } });
  });
  const ctl = async (method, path) => (await fetch(`http://127.0.0.1:${ready.control.port}${path}`, { method, headers: { "x-cutproxy-token": ready.token } })).json();
  return {
    name, port: ready.listen.port, pid: child.pid,
    pause: () => ctl("POST", "/pause"),
    resume: () => ctl("POST", "/resume"),
    cut: (mode = "rst") => ctl("POST", `/cut?mode=${mode}`),
    down: () => ctl("POST", "/down?cut=1"),
    up: () => ctl("POST", "/up"),
    status: () => ctl("GET", "/status"),
    close: async () => { try { child.stdin.write("quit\n"); } catch {} await sleep(300); try { child.kill(); } catch {} },
  };
}

// ---- clients ------------------------------------------------------------------------------------
/** The owner's HTTP client: requests go to `base` (the clients' cutproxy), Origin is the Hub's. */
function owner(base, origin) {
  const c = { base, origin, cookie: "", csrf: "" };
  c.call = async (method, path, body) => {
    const h = { origin };
    if (body !== undefined) h["content-type"] = "application/json";
    if (c.cookie) h.cookie = c.cookie;
    if (c.csrf) h["x-csrf-token"] = c.csrf;
    const r = await fetch(base + path, { method, headers: h, body: body === undefined ? undefined : JSON.stringify(body) });
    let json = null;
    try { json = await r.json(); } catch {}
    return { status: r.status, json, headers: r.headers };
  };
  c.login = async () => {
    const r = await c.call("POST", "/api/v1/auth/login", { username: "owner", password: PW });
    c.cookie = (r.headers.get("set-cookie") || "").split(";")[0]; c.csrf = r.json?.csrf;
    return r.status;
  };
  return c;
}

/** The web app's backoffs (web/src/app/core/sync.ts and terminal-socket.ts). */
const syncBackoff = (n) => Math.round(Math.min(30000, 500 * 2 ** n) * (0.8 + 0.4 * Math.random()));
const termBackoff = (n) => Math.min(15000, 500 * 2 ** n);
let stopping = false;

/** rea-sync.v1 with the web app's resume: reconnect with `since`, then a ping (its heartbeat
 *  answer follows the replay, so it marks "caught up"). Keeps compact events only. */
class Sync {
  constructor(o, name) {
    Object.assign(this, { o, name });
    this.term = []; this.mach = []; this.cursor = null; this.attempts = 0; this.sock = null;
    this.opens = []; this.closes = []; this.snapshots = 0; this.resyncs = []; this.caught = [];
    this.snaps = []; // every snapshot: its arrival and the machine states it carried
  }
  /** The first snapshot that arrived at or after `t` (S19-PERF-1 check), or null. */
  firstSnapshotAfter(t) { return this.snaps.find((s) => s.at >= t) ?? null; }
  connect() {
    const sock = new WebSocket(this.o.base.replace(/^http/, "ws") + "/api/v2/events", { protocols: ["rea-sync.v1"], headers: { origin: this.o.origin, cookie: this.o.cookie } });
    this.sock = sock;
    let pinged = false;
    sock.onopen = () => {
      this.opens.push(Date.now());
      sock.send(JSON.stringify({ type: "subscribe", since: this.cursor, topics: ["machines", "terminals", "leases", "workspaces"] }));
      sock.send(JSON.stringify({ type: "ping" }));
      pinged = true;
    };
    sock.onmessage = (e) => {
      if (typeof e.data !== "string") return;
      const at = Date.now();
      const m = JSON.parse(e.data);
      if (m.epoch && typeof m.seq === "number") this.cursor = { epoch: m.epoch, seq: m.seq };
      if (m.type === "snapshot") {
        this.snapshots++; this.lastSnapshot = m; this.lastSnapshotAt = at;
        this.snaps.push({ at, machines: (Array.isArray(m.machines) ? m.machines : []).map((x) => ({ id: x.machine_id, state: x.state ?? null })) });
      }
      if (m.type === "resync") this.resyncs.push({ at, reason: m.reason });
      if (m.type === "heartbeat" && pinged) { pinged = false; this.caught.push(at); this.attempts = 0; }
      if (m.type === "event" && m.topic === "terminals") this.term.push({ at, key: m.key, op: m.op, state: m.value?.status?.state ?? null, live: m.value?.state ?? null });
      if (m.type === "event" && m.topic === "machines") this.mach.push({ at, key: m.key, state: m.value?.state ?? null });
    };
    sock.onclose = (e) => {
      this.closes.push({ at: Date.now(), code: e.code });
      if (this.sock !== sock || stopping) return;
      setTimeout(() => !stopping && this.connect(), syncBackoff(this.attempts++));
    };
    sock.onerror = () => {};
  }
  /** Machine state as this client last heard it (snapshot, then events). */
  machineState(mid) {
    const ev = [...this.mach].reverse().find((x) => x.key === mid);
    const snap = this.lastSnapshot?.machines?.find?.((m) => m.machine_id === mid)?.state ?? null;
    if (ev && (!this.lastSnapshotAt || ev.at >= this.lastSnapshotAt)) return ev.state;
    return snap ?? ev?.state ?? null;
  }
  close() { const s = this.sock; this.sock = null; try { s?.close(); } catch {} }
}

/** A rea-terminal.v2 stream that re-attaches like the web app (500 ms x 2^n). `onData` gets each
 *  binary frame (latin1 text) with its arrival time. */
class Term {
  constructor(o, coreId, address, { name, mode = "observe", onData = null, keep = true, machine = null } = {}) {
    Object.assign(this, { o, coreId, address, name, modeAsked: mode, onData, keep, machine });
    this.clientId = newClientId(); this.attempts = 0; this.hello = null; this.mode = null; this.epoch = null;
    this.hellos = []; this.closes = []; this.bytes = 0; this.sock = null;
  }
  url(resumed) {
    const q = new URLSearchParams({ cols: 100, rows: 30, mode: this.modeAsked, fit: "keep", resumed: resumed ? "1" : "0", client_id: this.clientId });
    if (resumed && this.epoch !== null) q.set("epoch", String(this.epoch));
    return `${this.o.base.replace(/^http/, "ws")}/api/v2/attach/${this.coreId}/${this.address}?${q}`;
  }
  open(resumed = false) {
    const sock = new WebSocket(this.url(resumed), { protocols: ["rea-terminal.v2"], headers: { origin: this.o.origin, cookie: this.o.cookie } });
    sock.binaryType = "arraybuffer";
    this.sock = sock;
    sock.onmessage = (e) => {
      const at = Date.now();
      if (typeof e.data === "string") {
        const m = JSON.parse(e.data);
        if (m.type === "hello") { this.hello = m; this.mode = m.mode; this.epoch = m.lease?.epoch ?? this.epoch; this.hellos.push({ at, mode: m.mode }); this.attempts = 0; }
        if (m.type === "control") { this.mode = m.mode; this.epoch = m.lease?.epoch ?? this.epoch; }
        if (m.type === "lost") this.lostAt = at;
      } else {
        const b = Buffer.from(e.data);
        this.bytes += b.length;
        if (this.onData) this.onData(b.toString("latin1"), at);
      }
    };
    sock.onclose = (e) => {
      this.closes.push({ at: Date.now(), code: e.code });
      this.mode = null;
      if (this.sock !== sock || stopping || !this.keep) return;
      setTimeout(() => !stopping && this.sock === sock && this.open(true), termBackoff(this.attempts++));
    };
    sock.onerror = () => {};
    return until(() => this.hellos.length > 0 || this.closes.length > 0, 15000, 10).then(() => this.hello);
  }
  type(text) { if (this.sock?.readyState === 1 && this.mode === "control") { this.sock.send(Buffer.from(text)); return true; } return false; }
  close() { const s = this.sock; this.sock = null; this.keep = false; try { s?.close(); } catch {} }
}

// ---- programs in the terminals ------------------------------------------------------------------
const FLOOD_JS = `import { appendFileSync, readFileSync } from "node:fs";
const [ctl, logf, total] = [process.argv[2], process.argv[3], Number(process.argv[4])];
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const PAD = "x".repeat(200);
process.stdout.write("[flood] ready\\r\\n");
while (!readFileSync(ctl, "utf8").includes("go")) await sleep(20);
const t0 = Date.now(); let sent = 0, seq = 0;
appendFileSync(logf, JSON.stringify({ t: "start", at: t0 }) + "\\n");
while (sent < total) {
  let buf = "";
  while (buf.length < 65536 && sent + buf.length < total) {
    const head = "F" + (seq++) + " " + Date.now() + " ";
    buf += head + PAD.slice(0, Math.max(1, 99 - head.length)) + "\\n";
  }
  sent += buf.length;
  if (!process.stdout.write(buf)) await new Promise((r) => process.stdout.once("drain", r));
}
const end = "FLOOD-END " + seq + " " + sent + "\\n";
process.stdout.write(end);
appendFileSync(logf, JSON.stringify({ t: "end", at: Date.now(), seq, bytes: sent + end.length }) + "\\n");
// Then, on "pace <bytes/s> <seconds>": the same lines at that rate (one slice every 50 ms).
let m = null;
while (!(m = /pace (\\d+) (\\d+)/.exec(readFileSync(ctl, "utf8")))) await sleep(20);
const rate = Number(m[1]), secs = Number(m[2]);
const p0 = Date.now(); let psent = 0, lines = 0;
appendFileSync(logf, JSON.stringify({ t: "pace-start", at: p0, rate, secs }) + "\\n");
for (let k = 1; Date.now() - p0 < secs * 1000; k++) {
  let buf = "";
  while (buf.length < (rate * k) / 20 - psent) {
    const head = "F" + (seq++) + " " + Date.now() + " ";
    buf += head + PAD.slice(0, Math.max(1, 99 - head.length)) + "\\n"; lines++;
  }
  psent += buf.length;
  if (buf) process.stdout.write(buf);
  await sleep(Math.max(0, p0 + k * 50 - Date.now()));
}
const pend = "PACE-END " + seq + " " + psent + "\\n";
process.stdout.write(pend);
appendFileSync(logf, JSON.stringify({ t: "pace-end", at: Date.now(), bytes: psent + pend.length, lines: lines + 1 }) + "\\n");
setInterval(() => {}, 1 << 30);
`;
function agentFiles(name) {
  const lg = `${WORK}/${name}.jsonl`, ctl = `${WORK}/${name}.ctl`;
  writeFileSync(lg, ""); writeFileSync(ctl, "");
  return { log: lg, ctl };
}
const agentArgv = (f) => [NODE, FAKE, "--app", APPNAME, "--log", f.log, "--ctl", f.ctl];
const tell = (a, steps) => appendFileSync(a.ctl, steps + "\n");
const agentLog = (a) => readFileSync(a.log, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));

// ---- resource sampling (1 s): CPU % and RSS per process group, host load and memory -----------------
const CLK = 100, PAGE = 4096;
const procRole = new Map(); // pid -> {role, start}
function classify(pid) {
  let cmd, envs;
  try { cmd = readFileSync(`/proc/${pid}/cmdline`, "latin1").split("\0").filter(Boolean); } catch { return null; }
  if (!cmd.length) return null;
  if (pid === process.pid) return "harness";
  const exe = basename(cmd[0]);
  if (exe === "node" || cmd[0] === NODE) {
    if (cmd.includes(CUTPROXY)) return "cutproxy";
  }
  try { envs = readFileSync(`/proc/${pid}/environ`, "latin1").split("\0"); } catch { return null; }
  const rt = envs.find((x) => x.startsWith("XDG_RUNTIME_DIR="))?.slice(16) ?? "";
  if (!rt.startsWith(resolve(SB_ROOT) + "/" + RUN + "/")) return null;
  const dev = rt.slice(resolve(SB_ROOT).length + RUN.length + 2).split("/")[0];
  const M = dev === DA ? "A" : dev === DB ? "B" : dev === "hub" ? "hub" : dev;
  if (exe === "herdr-rea-gateway") return "hub";
  if (exe === "herdr-core") return `core-${M}`;
  if (exe === "hc") return `hc-${M}`;
  if (exe === "herdr-rea-connector") return `connector-${M}`;
  if (exe === "herdr-app") return "desktop-A";
  if (exe === "Xvfb") return "xvfb";
  if (cmd.includes(FAKE)) return `agents-${M}`;
  if (cmd.some((x) => x.endsWith("/flood.mjs"))) return `output-${M}`;
  return `other-${M}`;
}
const samples = [];
let prevTicks = new Map(), prevAt = 0, prevHost = null;
function hostCpu() {
  const l = readFileSync("/proc/stat", "utf8").split("\n")[0].split(/\s+/).slice(1).map(Number);
  const idle = l[3] + l[4], total = l.reduce((a, b) => a + b, 0);
  return { idle, total };
}
/** Every classified process's CPU ticks now (utime + stime, all its threads). */
function tickSnap() {
  const t0 = Date.now();
  const procs = new Map();
  for (const d of readdirSync("/proc")) {
    if (!/^\d+$/.test(d)) continue;
    const pid = Number(d);
    let st;
    try { st = readFileSync(`/proc/${pid}/stat`, "latin1"); } catch { continue; }
    const f = st.slice(st.lastIndexOf(")") + 2).split(" ");
    const start = f[19];
    let r = procRole.get(pid);
    if (!r || r.start !== start) { r = { role: classify(pid), start }; procRole.set(pid, r); }
    if (!r.role) continue;
    procs.set(pid, { role: r.role, start, ticks: Number(f[11]) + Number(f[12]) });
  }
  return { at: Date.now(), read_ms: Date.now() - t0, host: hostCpu(), procs };
}
/** CPU used by each process group between two tick snapshots: CPU-seconds and the mean rate
 *  (100 % = one core) over the exact window. A process that started inside the window counts
 *  from 0; one that ended inside it is left out (counted in `ended`). */
function tickDelta(a, b) {
  const s = (b.at - a.at) / 1000;
  const roles = {};
  let ended = 0;
  for (const [pid, x] of b.procs) {
    const base = a.procs.get(pid);
    const d = base && base.start === x.start ? x.ticks - base.ticks : x.ticks;
    const r = (roles[x.role] ??= { cpu_s: 0, procs: 0 });
    r.cpu_s += d / CLK; r.procs++;
  }
  for (const [pid, x] of a.procs) if (!b.procs.has(pid) || b.procs.get(pid).start !== x.start) ended++;
  return {
    window_s: Math.round(s * 1000) / 1000, snapshot_read_ms: [a.read_ms, b.read_ms], processes_ended_inside: ended,
    host_cpu_busy_pct: Math.round((1 - (b.host.idle - a.host.idle) / (b.host.total - a.host.total)) * 1000) / 10,
    by_role: Object.fromEntries(Object.entries(roles).sort().map(([k, v]) => [k, { cpu_s: Math.round(v.cpu_s * 100) / 100, cpu_pct: Math.round((v.cpu_s / s) * 1000) / 10, procs: v.procs }])),
  };
}
// The desktop window's threads (S19 review): CPU per thread group (the thread name without its
// trailing number, e.g. llvmpipe-3 -> llvmpipe), to tell software rendering from the app's own work.
let prevThreadTicks = new Map();
function desktopThreads(pids, at, dt) {
  const now = new Map();
  const groups = {};
  for (const pid of pids) {
    let tids = [];
    try { tids = readdirSync(`/proc/${pid}/task`); } catch { continue; }
    for (const tid of tids) {
      let st;
      try { st = readFileSync(`/proc/${pid}/task/${tid}/stat`, "latin1"); } catch { continue; }
      const comm = st.slice(st.indexOf("(") + 1, st.lastIndexOf(")"));
      const f = st.slice(st.lastIndexOf(")") + 2).split(" ");
      const key = `${tid}:${f[19]}`;
      const t = Number(f[11]) + Number(f[12]);
      now.set(key, t);
      const g = comm.replace(/[-_:#]?\d+$/, "") || comm;
      const x = (groups[g] ??= { cpu: 0, threads: 0 });
      x.threads++;
      const p = prevThreadTicks.get(key);
      if (dt > 0 && p !== undefined) x.cpu += (t - p) / CLK / dt * 100;
    }
  }
  prevThreadTicks = now;
  return Object.fromEntries(Object.entries(groups).map(([k, v]) => [k, { cpu_pct: Math.round(v.cpu * 10) / 10, threads: v.threads }]));
}
function sample() {
  const at = Date.now();
  const roles = {};
  const ticks = new Map();
  const desktopPids = [];
  for (const d of readdirSync("/proc")) {
    if (!/^\d+$/.test(d)) continue;
    const pid = Number(d);
    let st;
    try { st = readFileSync(`/proc/${pid}/stat`, "latin1"); } catch { continue; }
    const f = st.slice(st.lastIndexOf(")") + 2).split(" ");
    const start = f[19];
    let r = procRole.get(pid);
    if (!r || r.start !== start) { r = { role: classify(pid), start }; procRole.set(pid, r); }
    if (!r.role) continue;
    if (r.role === "desktop-A") desktopPids.push(pid);
    const t = Number(f[11]) + Number(f[12]);
    const rss = Number(f[21]) * PAGE;
    ticks.set(pid, t);
    const x = (roles[r.role] ??= { cpu: 0, rss: 0, n: 0 });
    x.rss += rss; x.n++;
    const p = prevTicks.get(pid);
    if (prevAt && p !== undefined) x.cpu += (t - p) / CLK / ((at - prevAt) / 1000) * 100;
  }
  const h = hostCpu();
  const mem = Number(/MemAvailable:\s+(\d+)/.exec(readFileSync("/proc/meminfo", "utf8"))[1]) / 1024;
  const load1 = Number(readFileSync("/proc/loadavg", "utf8").split(" ")[0]);
  const host = { load1, mem_available_mb: Math.round(mem), cpu_busy_pct: prevHost ? Math.round((1 - (h.idle - prevHost.idle) / (h.total - prevHost.total)) * 1000) / 10 : null };
  const threads = desktopPids.length ? desktopThreads(desktopPids, at, prevAt ? (at - prevAt) / 1000 : 0) : null;
  if (prevAt) samples.push({ at, phase, host, roles: Object.fromEntries(Object.entries(roles).map(([k, v]) => [k, { cpu_pct: Math.round(v.cpu * 10) / 10, rss_mb: Math.round(v.rss / 1048576 * 10) / 10, procs: v.n }])), ...(threads ? { desktop_threads: threads } : {}) });
  prevTicks = ticks; prevAt = at; prevHost = h;
}

// ---- the run ------------------------------------------------------------------------------------
let coreA = null, coreB = null, coreH = null, guiStarted = false, pairedA = false, pairedB = false;
let proxyA = null, proxyB = null, proxyC = null, hubInfo = null, sampler = null, echoTimer = null;
const clients = [];
const terms = [];
const agents = [];
const started = stamp();
const host = {};
let tornDown = null;

function teardown(reason) {
  tornDown ??= doTeardown(reason);
  return tornDown;
}
async function doTeardown(reason) {
  stopping = true;
  if (sampler) clearInterval(sampler);
  if (echoTimer) clearInterval(echoTimer);
  const td = [];
  const step = (name, f) => { try { const r = f(); td.push({ step: name, exit: r?.status ?? 0 }); } catch (e) { td.push({ step: name, error: String(e).slice(0, 160) }); } };
  for (const t of terms) t.close();
  for (const c of clients) c.sync?.close();
  coreA?.close(); coreB?.close(); coreH?.close();
  for (const p of [proxyA, proxyB, proxyC]) if (p) { try { await p.close(); td.push({ step: `cutproxy ${p.name} close`, exit: 0 }); } catch (e) { td.push({ step: `cutproxy ${p.name}`, error: String(e) }); } }
  if (pairedA) step("connector A stop", () => asDevice(DA, [CONN, "--home", HOME_A, "stop", "--json"]));
  if (pairedB) step("connector B stop", () => asDevice(DB, [CONN, "--home", HOME_B, "stop", "--json"]));
  if (guiStarted) step("desktop stop", () => asDevice(DA, ["env", `APP=${APP}`, "bash", `${ROOT}/scripts/m06-gui.sh`, "stop", GUI]));
  step("hub stop", () => spawnSync("bash", [SBX, "hub-stop", RUN], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 }));
  for (const d of [DA, DB]) step(`core stop ${d}`, () => spawnSync("bash", [SBX, "core-stop", RUN, d], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 }));
  if (hubInfo) try { copyFileSync(hubInfo.log, `${outDir}/gateway.log`); } catch {}
  step("destroy", () => spawnSync("bash", [SBX, "destroy", RUN], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 }));
  step("gui folder removed", () => rmSync(GUI_DIR, { recursive: true, force: true }));
  step("sandbox files removed", () => { for (const d of [APPDIR, dirname(GW), USERHOME, WORK]) rmSync(d, { recursive: true, force: true }); });
  try { host.after = JSON.parse(sandbox(["snapshot"])); } catch (e) { host.after = { error: String(e) }; }
  const left = spawnSync("bash", ["-c", `pgrep -af 'rea-m08-${RUN}-|${SB_ROOT}/|Xvfb :${display}|cutproxy.mjs' | grep -v pgrep || true`], { encoding: "utf8" }).stdout.trim();
  host.identical = host.before !== undefined && JSON.stringify(host.before) === JSON.stringify(host.after);
  const strictOf = (x) => JSON.stringify({ strict: x?.strict, runtime: x?.person_core_runtime, state: x?.person_core_state });
  host.strict_identical = host.before !== undefined && strictOf(host.before) === strictOf(host.after);
  host.leftover_processes = left ? redact(left).split("\n").length : 0;
  host.leftover = left ? redact(left).slice(0, 2000) : null;
  const passed = results.filter((x) => x.result === "PASS").length, failed = results.length - passed;
  for (const p of phases) if (p.end === null) p.end = Date.now();
  writeFileSync(`${outDir}/resources.json`, JSON.stringify({ what: "1 s samples: CPU % (100 = one core) and RSS per process group, host load, MemAvailable, host CPU busy %; rss_mb and mem_available_mb are MiB (2^20 bytes); desktop_threads = the desktop window's CPU % per thread group", label: "newly executed", run_id: RUN_ID, samples }));
  const doc = {
    slice: "S19", part: "performance", suite: "scripts/m08/s19-perf.mjs", label: "newly executed", run_id: RUN_ID, scale: scaleArg, started, finished: stamp(), end_reason: reason,
    command: COMMAND,
    outer_command: OUTER_COMMAND ?? "not given (the caller did not set S19_OUTER_CMD)",
    binaries: host.binaries, topology: metrics.topology,
    phases: phases.map((p) => ({ ...p, start: new Date(p.start).toISOString(), end: new Date(p.end).toISOString(), seconds: Math.round((p.end - p.start) / 100) / 10 })),
    passed, failed,
    checks: { passed: results.filter((x) => x.kind === "check" && x.result === "PASS").length, failed: results.filter((x) => x.kind === "check" && x.result !== "PASS").length },
    targets: { met: results.filter((x) => x.kind === "target" && x.result === "PASS").length, missed: results.filter((x) => x.kind === "target" && x.result !== "PASS").length },
    results, metrics, notes,
    teardown: td, host_snapshot_identical: host.identical, person_core_sockets_and_state_unchanged: host.strict_identical,
    host_snapshot_diff: host.identical ? null : redact(JSON.stringify({ before: host.before, after: host.after })).slice(0, 3000), leftover_processes: host.leftover_processes, leftover: host.leftover,
  };
  writeFileSync(`${outDir}/run.json`, JSON.stringify(doc, null, 1));
  console.log(`${passed} passed, ${failed} failed (checks ${doc.checks.passed}/${doc.checks.passed + doc.checks.failed}, targets met ${doc.targets.met}/${doc.targets.met + doc.targets.missed}); teardown ${JSON.stringify(td)}; host snapshot identical: ${host.identical} (person's core: ${host.strict_identical}); leftover processes: ${host.leftover_processes}`);
  return failed;
}
for (const sig of ["SIGTERM", "SIGINT"]) process.on(sig, async () => { notes.push(`stopped by ${sig} (heavy.sh watchdog or timeout) during phase ${phase}`); const f = await teardown(`signal ${sig}`); process.exit(f ? 1 : 3); });

try {
  for (const [what, p] of [["desktop (release)", SRC_APP], ["connector", SRC_CONN], ["gateway", SRC_GW]]) if (!existsSync(p)) throw new Error(`no ${what} at ${p}`);
  if (existsSync(`/tmp/.X11-unix/X${display}`)) throw new Error(`display :${display} is in use`);
  try { sandbox(["destroy", RUN]); } catch {}
  rmSync(GUI_DIR, { recursive: true, force: true });
  host.before = JSON.parse(sandbox(["snapshot"]));
  for (const d of [APPDIR, dirname(GW), USERHOME, WORK]) mkdirSync(d, { recursive: true });
  copyFileSync(SRC_APP, APP); copyFileSync(SRC_CONN, CONN); copyFileSync(SRC_GW, GW);
  for (const p of [APP, CONN, GW]) chmodSync(p, 0o755);
  writeFileSync(`${WORK}/flood.mjs`, FLOOD_JS);
  host.binaries = {
    desktop: { source: redact(SRC_APP), sha256: sha256(APP) }, connector: { source: redact(SRC_CONN), sha256: sha256(CONN) },
    gateway: { source: redact(SRC_GW), sha256: sha256(GW) }, core: { source: "<repo>/.tools/vendor-core-linux/0.1.22/herdr-core", sha256: sha256(CORE_BIN) }, node: process.version,
  };
  sampler = setInterval(() => { try { sample(); } catch (e) { notes.push(`sample: ${String(e).slice(0, 120)}`); } }, 1000);

  // ===== the Hub (its cutproxies), the desktop cores, pairing through the link proxies =====
  sandbox(["core-start", RUN, DA]);
  sandbox(["core-start", RUN, DB]);
  hubInfo = JSON.parse(sandbox(["hub-start", RUN, String(port)], { REA_GW_BIN: GW, REA_HUB_CONNECTORS: "1", REA_HUB_NAME: "S19 Perf Hub", SHELL: NEUTRAL_SHELL }).trim().split("\n").pop());
  const HUB = `127.0.0.1:${port}`, ORIGIN = `http://${HUB}`;
  proxyA = await startProxy(HUB, "linkA"); proxyB = await startProxy(HUB, "linkB"); proxyC = await startProxy(HUB, "clients");
  const O = owner(`http://127.0.0.1:${proxyC.port}`, ORIGIN);
  const token = readFileSync(hubInfo.setup_token_file, "utf8").trim();
  const setup = await O.call("POST", "/api/v1/setup", { token, username: "owner", password: PW });
  const login = await O.login();
  const reauth = (await O.call("POST", "/api/v2/auth/reauth", { password: PW })).status;
  const on = (await O.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true })).status;
  record("sandbox Hub up (owner, step-up, desktop connections on); three cutproxies (link A, link B, clients)", setup.status === 200 && login === 200 && reauth === 200 && on === 200, `${setup.status} ${login} ${reauth} ${on}`);
  coreA = await CoreClient.open(DA);
  coreB = await CoreClient.open(DB);
  coreH = await CoreClient.open("hub");
  const CORE_A = coreA.hello.core.id, CORE_B = coreB.hello.core.id, CORE_H = coreH.hello.core.id;
  const pairDevice = async (dev, home, name, proxy) => {
    mkdirSync(home, { recursive: true });
    await O.call("POST", "/api/v2/auth/reauth", { password: PW });
    const win = await O.call("POST", "/api/v2/pairing/windows");
    const pair = connector(dev, home, ["pair", "--hub", `http://127.0.0.1:${proxy.port}`, "--code", win.json?.code ?? "", "--name", name, "--key-store", "file", "--allow-insecure-loopback"]);
    const ap = await O.call("POST", `/api/v2/pairing/requests/${pair.json?.request_id}/approve`, { fingerprint_confirmed: true });
    const mid = ap.json?.machine_id;
    await until(() => readJson(`${home}/connector/device.json`) !== null, 15000, 200);
    const pol = connector(dev, home, ["policy", "set", "capabilities.control=true"]);
    let st = null;
    await until(() => (st = connector(dev, home, ["status"]).json)?.state === "online", 20000, 300);
    const rv = await O.call("POST", `/api/v2/machines/${mid}/review`, { accept: true });
    return { ok: pair.code === 0 && ap.status === 200 && pol.code === 0 && st?.state === "online" && rv.status === 200, mid, detail: `${pair.code} ${ap.status} ${pol.code} ${st?.state} ${rv.status} ${JSON.stringify(pair.json?.error ?? null)}` };
  };
  const pa = await pairDevice(DA, HOME_A, "S19 Desk A", proxyA); pairedA = true;
  const pb = await pairDevice(DB, HOME_B, "S19 Desk B", proxyB); pairedB = true;
  const MA = pa.mid, MB = pb.mid;
  record("both connectors (release build) pair through their own cutproxy, go online with control allowed; the owner reviews both machines", pa.ok && pb.ok, `${pa.detail} | ${pb.detail}`);
  if (!pa.ok || !pb.ok) throw new Error("setup: a connector is not online; stopping");
  const machines = (await O.call("GET", "/api/v2/machines")).json ?? [];
  const MH = (Array.isArray(machines) ? machines : machines.machines ?? []).find((m) => m.role === "hub-container")?.machine_id;

  // ===== desktop A: the release window on Xvfb (connected mode) =====
  writeFileSync(`${HOME_A}/shared.json`, JSON.stringify({ "frame.welcomed": "skipped" }));
  const appVersion = (readFileSync(`${ROOT}/Cargo.toml`, "utf8").match(/^version\s*=\s*"([^"]+)"/m) ?? [])[1] ?? "0.6.0";
  writeFileSync(`${HOME_A}/update-notes.json`, JSON.stringify({ last_run: appVersion, presented: [] }));
  const mediaUrls = [...new Set([...readFileSync(`${ROOT}/CHANGELOG.md`, "utf8").matchAll(/!\[[^\]]*\]\((https?:\/\/[^)\s]+)\)/g)].map((m) => m[1]))];
  mkdirSync(`${HOME_A}/update-notes-media`, { recursive: true });
  for (const u of mediaUrls) writeFileSync(`${HOME_A}/update-notes-media/${createHash("sha256").update(u).digest("hex")}`, "placeholder: not downloaded in tests\n");
  const g = asDevice(DA, ["env", "-u", "HERDR_RELEASES_URL", "-u", "HERDR_NOTES_MEDIA_DIR", `HOME=${USERHOME}`, "SHELL=/bin/bash", `APP=${APP}`, "DO_NOT_TRACK=1", "HERDR_TELEMETRY=0", "bash", `${ROOT}/scripts/m06-gui.sh`, "start", GUI, "x11", "1280x800", "1", String(display)], { timeout: 90000 });
  guiStarted = g.status === 0;
  if (!guiStarted) throw new Error(`gui start: ${redact(g.stderr)}`);
  await until(async () => Array.isArray((await app.ls()).spaces), 60000, 500);
  for (let i = 0; i < 3 && (await app.status()).overlays?.some((o) => o !== "toast"); i++) await app.do("overlay.close", {});
  spawnSync("xdotool", ["search", "--onlyvisible", "--name", ".", "windowfocus", "--sync"], { env: { PATH: process.env.PATH, DISPLAY: `:${display}` }, timeout: 10000 });
  // Control (S19 review): the window on its own, before this run makes any space or agent.
  const lsIdle = await app.ls();
  metrics.window_idle_control = { seconds: 30, spaces_in_window: Array.isArray(lsIdle?.spaces) ? lsIdle.spaces.length : null, terminals_in_window: Array.isArray(lsIdle?.spaces) ? lsIdle.spaces.reduce((n, s) => n + (s.tabs ?? []).reduce((m, t) => m + (t.terminals?.length ?? 0), 0), 0) : null };
  enter("window-idle");
  await sleep(30000);
  enter("setup");

  // ===== the three clients =====
  for (const name of ["C1", "C2", "C3"]) {
    const o = owner(`http://127.0.0.1:${proxyC.port}`, ORIGIN);
    const st = await o.login();
    const sync = new Sync(o, name);
    sync.connect();
    clients.push({ name, o, sync, loginStatus: st });
  }
  const synced = await until(() => clients.every((c) => c.sync.caught.length > 0), 15000, 50);
  record("three clients sign in (own Hub sessions) and hold a rea-sync.v1 socket through the clients' cutproxy", synced && clients.every((c) => c.loginStatus === 200), clients.map((c) => `${c.name}:${c.loginStatus}`).join(" "));
  const [C1, C2, C3] = clients;

  // ===== 10 spaces, 20 terminals =====
  const nA = SCALE.agents.A, nB = SCALE.agents.B, nH = SCALE.agents.H;
  for (let i = 1; i <= nA; i++) {
    const f = agentFiles(`a${i}`);
    const r = await app.do("space.new", { name: `s19 a${i}`, argv: agentArgv(f), focus: i === 1 });
    agents.push({ name: `a${i}`, m: "A", machine: MA, core: CORE_A, ...f, err: r?.error ?? null });
  }
  for (let i = 1; i <= nB; i++) {
    const f = agentFiles(`b${i}`);
    const r = await coreB.call("terminal.run", { argv: agentArgv(f), cwd: WORK, name: `s19b${i}`, keep: true, size: { cols: 100, rows: 30 } });
    agents.push({ name: `b${i}`, m: "B", machine: MB, core: CORE_B, address: r.address, ...f });
  }
  // Hub core: a shell in a new space through the web API, then `exec` the fake agent in it.
  const hubSpaces = [];
  for (let i = 1; i <= nH; i++) {
    const f = agentFiles(`h${i}`);
    const body = { op_id: opId(), issued_at: Date.now(), client_id: newClientId(), kind: "shell", cols: 100, rows: 30, place: { new_space: { space_id: docId("sp"), name: `s19 h${i}`, folder: "", tab_id: docId("tb"), tab_name: "", pane_id: docId("p") } } };
    const r = await O.call("POST", `/api/v2/machines/${MH}/terminals`, body);
    const address = r.json?.ref?.split("/")?.[1];
    hubSpaces.push({ status: r.status, placed: r.json?.placed, space: r.json?.space_id });
    const a = { name: `h${i}`, m: "H", machine: MH, core: CORE_H, address, ...f };
    agents.push(a);
    if (address) {
      const t = new Term(O, CORE_H, address, { name: `exec-h${i}`, mode: "take", keep: false });
      await t.open();
      await until(() => t.mode === "control", 5000, 20);
      t.type(`exec ${agentArgv(f).join(" ")}\r`);
      a.execTyped = t.mode === "control";
      tell(a, "idle");
      await until(() => readFileSync(f.log, "utf8").length > 0, 10000, 50);
      t.close();
    }
  }
  // Echo and output terminals: one each per machine (unplaced), on each core.
  const echo = {}, flood = {};
  for (const [m, core, cid] of [["A", coreA, CORE_A], ["B", coreB, CORE_B], ["H", coreH, CORE_H]]) {
    const e = await core.call("terminal.run", { argv: ["/bin/sh", "-c", "exec cat >/dev/null"], cwd: WORK, name: `s19echo-${m.toLowerCase()}`, keep: true, size: { cols: 100, rows: 30 } });
    echo[m] = { m, core: cid, address: e.address };
    const fl = { ctl: `${WORK}/flood${m}.ctl`, log: `${WORK}/flood${m}.jsonl` };
    writeFileSync(fl.ctl, ""); writeFileSync(fl.log, "");
    const per = Math.floor(SCALE.floodTotal / 3);
    const r = await core.call("terminal.run", { argv: [NODE, `${WORK}/flood.mjs`, fl.ctl, fl.log, String(per)], cwd: WORK, name: `s19out-${m.toLowerCase()}`, keep: true, size: { cols: 100, rows: 30 } });
    flood[m] = { m, core: cid, address: r.address, bytesPlanned: per, ...fl };
  }
  // Desktop A's agent addresses (each in its own space).
  let lsA = null;
  await until(async () => { lsA = await app.ls(); return agents.filter((a) => a.m === "A").every((a) => lsA.spaces.some((s) => s.name === `s19 ${a.name}` && s.tabs?.[0]?.terminals?.length)); }, 20000, 300);
  for (const a of agents.filter((a) => a.m === "A")) a.address = lsA.spaces.find((s) => s.name === `s19 ${a.name}`)?.tabs?.[0]?.terminals?.[0]?.terminal;
  for (const a of agents) a.ref = `${a.core}/${a.address}`;
  const allRefs = [...agents.map((a) => a.ref), ...Object.values(echo).map((e) => `${e.core}/${e.address}`), ...Object.values(flood).map((f) => `${f.core}/${f.address}`)];
  const listed = await until(async () => {
    const v = [];
    for (const m of [MA, MB, MH]) v.push(...((await O.call("GET", `/api/v2/terminals?machine=${m}`)).json ?? []));
    return allRefs.every((r) => v.some((t) => t.ref === r));
  }, 30000, 500);
  const spacesA = lsA.spaces.filter((s) => s.name.startsWith("s19 a")).length;
  const wsH = (await O.call("GET", `/api/v2/machines/${MH}/workspace`)).json;
  const spacesH = new Set(JSON.stringify(wsH?.value ?? null).match(/"name":"s19 h\d+"/g) ?? []).size;
  metrics.topology = {
    clients: 3, desktops: 2, desktop_windows: 1, hub_core: 1,
    spaces: { A: spacesA, H: spacesH, total: spacesA + spacesH }, terminals: { agents: agents.length, echo: 3, output: 3, total: agents.length + 6 },
    agents_per_machine: { A: nA, B: nB, H: nH }, hub_space_starts: hubSpaces.map((x) => x.status), hub_agent_exec_typed: agents.filter((a) => a.m === "H").map((a) => !!a.execTyped),
    output_bytes_planned: SCALE.floodTotal, agent_report_every_ms: AGENT_EVERY_MS,
  };
  record(`${spacesA + spacesH} spaces (A ${spacesA} by its window, Hub ${spacesH} through the web API) and ${agents.length + 6} terminals (${agents.length} fake agents, 3 echo, 3 output); the Hub lists every one`,
    listed && agents.every((a) => a.address) && spacesA === nA && spacesH === nH, JSON.stringify(metrics.topology));
  if (!agents.every((a) => a.address) || !listed) throw new Error("setup: not every terminal started or listed; stopping");

  // ===== streams: C1 (outputs + A's agents), C2 (outputs + Hub agents), C3 (echo) =====
  const floodWatch = {}; // `${client}:${m}` -> {bytes, lat:[], endAt, firstAt}
  const watchFlood = (c, f) => {
    const w = { client: c.name, m: f.m, bytes: 0, byPhase: {}, firstAt: null, endAt: null, paceEndAt: null, lat: [], carry: "" };
    floodWatch[`${c.name}:${f.m}`] = w;
    const t = new Term(c.o, f.core, f.address, { name: `${c.name}-out${f.m}`, mode: "observe", machine: f.m, onData: (txt, at) => {
      if (!floodStartAt) return;
      w.bytes += txt.length;
      w.byPhase[phase] = (w.byPhase[phase] ?? 0) + txt.length;
      if (w.firstAt === null) w.firstAt = at;
      const mm = /F(\d+) (\d{13}) /.exec(txt);
      if (mm) w.lat.push({ at, phase, seq: Number(mm[1]), ms: at - Number(mm[2]) });
      if (w.endAt === null && (w.carry + txt).includes("FLOOD-END")) w.endAt = at;
      if (w.paceEndAt === null && (w.carry + txt).includes("PACE-END")) w.paceEndAt = at;
      w.carry = txt.slice(-16);
    } });
    terms.push(t); return t.open();
  };
  let floodStartAt = null;
  for (const c of [C1, C2]) for (const f of Object.values(flood)) await watchFlood(c, f);
  for (const a of agents.filter((a) => a.m === "A")) { const t = new Term(C1.o, a.core, a.address, { name: `C1-${a.name}`, mode: "observe", machine: "A" }); terms.push(t); await t.open(); }
  for (const a of agents.filter((a) => a.m === "H")) { const t = new Term(C2.o, a.core, a.address, { name: `C2-${a.name}`, mode: "observe", machine: "H" }); terms.push(t); await t.open(); }
  // C3: the echo terminals, in control; a marker every 250 ms each, never resent.
  const probes = []; // {m, seq, sent, at|null}
  const pending = new Map();
  let probeSeq = 0;
  const echoTerms = {};
  for (const e of Object.values(echo)) {
    let carry = "";
    const t = new Term(C3.o, e.core, e.address, { name: `C3-echo${e.m}`, mode: "take", machine: e.m, onData: (txt, at) => {
      const s = carry + txt;
      for (const mm of s.matchAll(/e(\d+)x/g)) { const p = pending.get(Number(mm[1])); if (p && p.at === null) { p.at = at; pending.delete(p.seq); } }
      carry = s.slice(-12);
    } });
    terms.push(t); echoTerms[e.m] = t; await t.open();
  }
  const streamsOpen = terms.filter((t) => t.hellos.length).length;
  const echoInControl = await until(() => Object.values(echoTerms).every((t) => t.mode === "control"), 10000, 50);
  record(`client streams open (${terms.length}): C1 3 outputs + ${nA} A agents, C2 3 outputs + ${nH} Hub agents (observers), C3 3 echo terminals in control`, streamsOpen === terms.length && echoInControl,
    `${streamsOpen}/${terms.length} open; echo modes ${Object.values(echoTerms).map((t) => t.mode).join(",")}`);
  const lastProbe = {};
  echoTimer = setInterval(() => {
    const every = phase === "output" ? 50 : 250;
    for (const [m, t] of Object.entries(echoTerms)) {
      const sent = Date.now();
      if (sent - (lastProbe[m] ?? 0) < every - 5) continue;
      lastProbe[m] = sent;
      const seq = ++probeSeq;
      const ok = t.type(`e${seq}x\r`);
      const p = { m, seq, sent, at: null, typed: ok, phase };
      probes.push(p);
      if (ok) pending.set(seq, p);
    }
  }, 50);

  // Control (S19 review): the window with its 5 agent spaces, the agents running but quiet (no
  // report yet), streams open and C3 typing into the echo terminals (not shown in the window).
  enter("agents-quiet");
  await sleep(30000);
  // Then every agent reports "working" once and holds it for 30 s, then "done" once and holds it:
  // a window that repaints only on a report is cheap in both; one that animates "working" is not.
  for (const a of agents) tell(a, "working");
  enter("agents-working");
  await sleep(30000);
  for (const a of agents) tell(a, "done");
  enter("agents-done");
  await sleep(30000);

  // ===== agents: working/done every 2 s each, staggered, for the whole run =====
  const totalAgentMs = 60 * 60 * 1000;
  agents.forEach((a, i) => tell(a, `sleep:${Math.round((i * AGENT_EVERY_MS) / agents.length)},cycle:${Math.ceil(totalAgentMs / AGENT_EVERY_MS)}:${AGENT_EVERY_MS}`));

  // ===== P1: baseline =====
  enter("baseline");
  await sleep(SCALE.baselineS * 1000);

  // ===== P2: 50 MiB of output, both watchers attached =====
  enter("output");
  const burstTicks0 = tickSnap();
  floodStartAt = Date.now();
  for (const f of Object.values(flood)) appendFileSync(f.ctl, "go\n");
  const allEnded = await until(() => Object.values(floodWatch).every((w) => w.endAt !== null), 300000, 20);
  const burstTicks1 = tickSnap();
  // The burst's CPU over its exact window (S19 review: a 1 s sample is out of step with a ~1 s burst).
  metrics.output_burst_cpu = {
    what: "CPU used by each process group from just before `go` to the moment every watcher had seen every end marker (tick delta of utime+stime over that window; cpu_pct = cpu_s / window_s, 100 = one core)",
    ...tickDelta(burstTicks0, burstTicks1),
    last_end_marker_after_go_ms: allEnded ? Math.max(...Object.values(floodWatch).map((w) => w.endAt)) - floodStartAt : null,
  };
  const floodLogs = Object.fromEntries(Object.values(flood).map((f) => [f.m, readFileSync(f.log, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l))]));
  metrics.output = {
    planned_bytes_total: SCALE.floodTotal, all_end_markers_seen: allEnded,
    per_terminal: Object.values(flood).map((f) => {
      const lg = floodLogs[f.m]; const s = lg.find((x) => x.t === "start"), e = lg.find((x) => x.t === "end");
      // The tty turns each LF into CR LF (ONLCR): seq + 1 lines (the end marker's too).
      return { machine: f.m, written_bytes: e?.bytes ?? null, lines: e ? e.seq + 1 : null, expected_at_client: e ? e.bytes + e.seq + 1 : null, write_s: s && e ? (e.at - s.at) / 1000 : null, write_mib_per_s: s && e ? Math.round((e.bytes / 1048576) / ((e.at - s.at) / 1000) * 100) / 100 : null };
    }),
    per_watcher: Object.values(floodWatch).map((w) => {
      const s = floodLogs[w.m].find((x) => x.t === "start");
      const e = floodLogs[w.m].find((x) => x.t === "end");
      return { client: w.client, machine: w.m, received_bytes: w.byPhase.output ?? 0, byte_exact: e ? (w.byPhase.output ?? 0) === e.bytes + e.seq + 1 : null, until_end_marker_s: w.endAt && s ? (w.endAt - s.at) / 1000 : null, mib_per_s: w.endAt && s ? Math.round(((w.byPhase.output ?? 0) / 1048576) / ((w.endAt - s.at) / 1000) * 100) / 100 : null, delivery_delay_ms: summary(w.lat.filter((x) => x.phase === "output").map((x) => x.ms)) };
    }),
  };
  writeFileSync(`${outDir}/output-delay-samples.json`, JSON.stringify({ what: "output delivery delay: ms from the line's write (its embedded Date.now()) to its arrival at the client, one sample per binary frame (first line in the frame)", label: "newly executed", run_id: RUN_ID, watchers: Object.values(floodWatch).map((w) => ({ client: w.client, machine: w.m, samples: w.lat })) }));
  const recvTotal = Object.values(floodWatch).reduce((s, w) => s + w.bytes, 0);
  record(`output: ${Math.round(SCALE.floodTotal / 1048576)} MiB written into 3 terminals (one per machine) as fast as the path takes it; every watcher (C1, C2) sees each terminal's end marker and receives every byte (written + one CR per line)`, allEnded && metrics.output.per_watcher.every((w) => w.byte_exact === true),
    JSON.stringify({ received_bytes_all_watchers: recvTotal, per_terminal: metrics.output.per_terminal, watchers: metrics.output.per_watcher.map((w) => [w.client, w.machine, w.until_end_marker_s, w.mib_per_s, w.delivery_delay_ms.p95]) }));
  enter("after-output");
  await sleep(10000);
  // ===== P2b: sustained output: 256 KiB/s into each of the 3 terminals for 60 s =====
  const PACE = 256 * 1024, PACE_S = scaleArg === "smoke" ? 10 : 60;
  enter("output-paced");
  const tPace = Date.now();
  for (const f of Object.values(flood)) appendFileSync(f.ctl, `pace ${PACE} ${PACE_S}\n`);
  const paceEnded = await until(() => Object.values(floodWatch).every((w) => w.paceEndAt !== null), PACE_S * 1000 + 60000, 200);
  const paceLogs = Object.fromEntries(Object.values(flood).map((f) => [f.m, readFileSync(f.log, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l))]));
  metrics.output_paced = {
    what: `${PACE / 1024} KiB/s into each of the 3 output terminals for ${PACE_S} s (both watchers attached), while agents report and C3 types`,
    per_terminal: Object.values(flood).map((f) => { const e = paceLogs[f.m].find((x) => x.t === "pace-end"); return { machine: f.m, written_bytes: e?.bytes ?? null, lines: e?.lines ?? null }; }),
    per_watcher: Object.values(floodWatch).map((w) => { const e = paceLogs[w.m].find((x) => x.t === "pace-end"); return { client: w.client, machine: w.m, received_bytes: w.byPhase["output-paced"] ?? 0, byte_exact: e ? (w.byPhase["output-paced"] ?? 0) === e.bytes + e.lines : null, delivery_delay_ms: summary(w.lat.filter((x) => x.phase === "output-paced").map((x) => x.ms)) }; }),
  };
  metrics.output_paced.delivery_delay_ms_all = summary(Object.values(floodWatch).flatMap((w) => w.lat.filter((x) => x.phase === "output-paced").map((x) => x.ms)));
  record(`sustained output: ${PACE / 1024} KiB/s x 3 terminals for ${PACE_S} s; every watcher gets every byte; delivery delay p95 recorded`, paceEnded && metrics.output_paced.per_watcher.every((w) => w.byte_exact === true),
    JSON.stringify({ delay_all: metrics.output_paced.delivery_delay_ms_all, watchers: metrics.output_paced.per_watcher.map((w) => [w.client, w.machine, w.received_bytes, w.byte_exact, w.delivery_delay_ms.p95]) }));
  writeFileSync(`${outDir}/output-delay-samples.json`, JSON.stringify({ what: "output delivery delay: ms from the line's write (its embedded Date.now()) to its arrival at the client, one sample per binary frame (first line in the frame), with the phase (output = 50 MiB burst, output-paced = 256 KiB/s per terminal)", label: "newly executed", run_id: RUN_ID, watchers: Object.values(floodWatch).map((w) => ({ client: w.client, machine: w.m, samples: w.lat })) }));
  enter("after-paced");
  await sleep(5000);

  // ===== P3: network cuts =====
  const linkEvents = (mid, from, state) => {
    for (const c of clients) { const ev = c.sync.mach.find((x) => x.key === mid && x.at >= from && (state === "online" ? x.state === "online" : x.state !== "online")); if (ev) return ev.at; }
    return null;
  };
  const firstEcho = (m, from) => probes.find((p) => p.m === m && p.sent >= from && p.at !== null)?.at ?? null;
  const reattach = (from, machineSet) => terms.filter((t) => t.keep && machineSet.includes(t.machine)).map((t) => {
    const cl = t.closes.find((x) => x.at >= from); const h = cl ? t.hellos.find((x) => x.at >= cl.at) : null;
    return { term: t.name, closed: !!cl, close_code: cl?.code ?? null, reattach_ms: h ? h.at - from : null };
  });
  const linkRounds = [], clientRounds = [];
  enter("cuts");
  for (let r = 1; r <= SCALE.cutRounds; r++) {
    // (a) both connector links reset at once.
    const t0 = Date.now();
    await proxyA.cut("rst"); await proxyB.cut("rst");
    await until(() => [MA, MB].every((m) => { const off = linkEvents(m, t0, "offline"); return off !== null && linkEvents(m, off, "online") !== null; }) && terms.filter((t) => t.keep && ["A", "B"].includes(t.machine)).every((t) => t.closes.some((x) => x.at >= t0) ? t.hellos.some((h) => h.at >= t0) : true), 60000, 50);
    await sleep(1500);
    const row = { round: r, at: new Date(t0).toISOString() };
    for (const [k, mid] of [["A", MA], ["B", MB]]) {
      const off = linkEvents(mid, t0, "offline"); const onl = off ? linkEvents(mid, off, "online") : null;
      row[k] = { offline_ms: off ? off - t0 : null, online_ms: onl ? onl - t0 : null, first_echo_ms: firstEcho(k, t0) ? firstEcho(k, t0) - t0 : null };
    }
    row.streams = reattach(t0, ["A", "B"]);
    linkRounds.push(row);
    log(`link cut ${r}: ${JSON.stringify({ A: row.A, B: row.B })}`);
    // (b) 30 s later: the clients' path reset (sync sockets and every stream of all three clients).
    await sleep(Math.max(0, t0 + CLIENT_CUT_AT_MS - Date.now()));
    const t1 = Date.now();
    await proxyC.cut("rst");
    await until(() => clients.every((c) => c.sync.caught.some((x) => x >= t1)) && terms.filter((t) => t.keep).every((t) => t.hellos.some((h) => h.at >= t1)), 60000, 50);
    await sleep(1000);
    const crow = { round: r, at: new Date(t1).toISOString(), sync: clients.map((c) => ({ client: c.name, resumed_ms: (c.sync.caught.find((x) => x >= t1) ?? NaN) - t1, resync: c.sync.resyncs.filter((x) => x.at >= t1).map((x) => x.reason) })), streams: reattach(t1, ["A", "B", "H"]),
      first_echo_ms: Object.fromEntries(["A", "B", "H"].map((m) => [m, firstEcho(m, t1) ? firstEcho(m, t1) - t1 : null])) };
    clientRounds.push(crow);
    log(`client cut ${r}: sync ${JSON.stringify(crow.sync.map((x) => x.resumed_ms))}`);
    await sleep(Math.max(0, t0 + ROUND_MS - Date.now()));
  }
  // (c) both links refuse connections for 10 s (existing connections reset), then come back.
  enter("outage");
  const tD = Date.now();
  await proxyA.down(); await proxyB.down();
  await sleep(10000);
  const tU = Date.now();
  await proxyA.up(); await proxyB.up();
  // Wait (at most 60 s after `up`) for both links AND every stream the outage closed (S19 review:
  // the streams follow the web app's backoff, so they can come back long after the links).
  const OUTAGE_WAIT_MS = 60000;
  const linksBack = await until(() => [MA, MB].every((m) => linkEvents(m, tU, "online") !== null), OUTAGE_WAIT_MS, 50);
  const outageTerms = terms.filter((t) => t.keep && ["A", "B"].includes(t.machine));
  const streamsBack = await until(() => outageTerms.every((t) => !t.closes.some((x) => x.at >= tD) || t.hellos.some((h) => h.at >= tD)), Math.max(0, tU + OUTAGE_WAIT_MS - Date.now()), 50);
  const tWaitEnd = Date.now();
  await sleep(1500); // a probe or two on the re-attached echo terminals
  metrics.outage_10s = Object.fromEntries([["A", MA], ["B", MB]].map(([k, mid]) => { const off = linkEvents(mid, tD, "offline"); const onl = linkEvents(mid, tU, "online"); return [k, { offline_after_ms: off ? off - tD : null, online_after_up_ms: onl ? onl - tU : null, first_echo_after_up_ms: firstEcho(k, tU) ? firstEcho(k, tU) - tU : null }]; }));
  metrics.outage_10s.streams = reattach(tD, ["A", "B"]).map((s) => ({ ...s, reattach_after_up_ms: s.reattach_ms === null ? null : s.reattach_ms - (tU - tD) }));
  const backAfterUp = metrics.outage_10s.streams.filter((s) => s.closed).map((s) => s.reattach_after_up_ms);
  metrics.outage_10s.wait = {
    bound_after_up_ms: OUTAGE_WAIT_MS, links_back: linksBack, every_closed_stream_back: streamsBack, wait_ended_after_up_ms: tWaitEnd - tU,
    last_stream_back_after_up_ms: backAfterUp.length && backAfterUp.every((x) => x !== null) ? Math.max(...backAfterUp) : null,
    streams_not_back: metrics.outage_10s.streams.filter((s) => s.closed && s.reattach_ms === null).map((s) => s.term),
  };
  log(`outage: ${JSON.stringify(metrics.outage_10s)}`);
  await sleep(Math.max(0, tU + ROUND_MS - Date.now()));
  // (d) both links hold every byte for 5 s (the connections stay open), then deliver.
  enter("pause");
  const tP = Date.now();
  await proxyA.pause(); await proxyB.pause();
  await sleep(5000);
  const tR = Date.now();
  await proxyA.resume(); await proxyB.resume();
  await sleep(8000);
  metrics.pause_5s = {
    went_offline: Object.fromEntries([["A", MA], ["B", MB]].map(([k, mid]) => [k, linkEvents(mid, tP, "offline") !== null])),
    streams_closed: terms.filter((t) => ["A", "B"].includes(t.machine) && t.closes.some((x) => x.at >= tP)).length,
    echo_during_pause: Object.fromEntries(["A", "B"].map((m) => { const ps = probes.filter((p) => p.m === m && p.sent >= tP && p.sent < tR); return [m, { sent: ps.length, answered: ps.filter((p) => p.at !== null).length, max_ms: Math.max(0, ...ps.filter((p) => p.at !== null).map((p) => p.at - p.sent)) }]; })),
  };
  log(`pause: ${JSON.stringify(metrics.pause_5s)}`);
  // (e) the Hub restarts (data kept); clients and connectors come back on their own.
  enter("hub-restart");
  const tH = Date.now();
  const hr = await sandboxAsync(["hub-restart", RUN], { REA_GW_BIN: GW, REA_HUB_CONNECTORS: "1", REA_HUB_NAME: "S19 Perf Hub", SHELL: NEUTRAL_SHELL });
  const tHup = Date.now();
  // Independent of the sync sockets: the machines API (through the clients' path) every 100 ms.
  const apiOnline = {};
  const apiPoll = (async () => {
    const end = Date.now() + 120000;
    while (Date.now() < end && !(apiOnline.A && apiOnline.B)) {
      try {
        const r = await O.call("GET", "/api/v2/machines");
        const list = Array.isArray(r.json) ? r.json : r.json?.machines ?? [];
        for (const [k, mid] of [["A", MA], ["B", MB]]) if (!apiOnline[k] && list.find((x) => x.machine_id === mid)?.state === "online") apiOnline[k] = Date.now() - tH;
      } catch {}
      await sleep(100);
    }
  })();
  await until(() => clients.every((c) => c.sync.caught.some((x) => x >= tHup)) && [MA, MB].every((m) => linkEvents(m, tHup, "online") !== null || clients.some((c) => c.sync.caught.some((x) => x >= tHup) && c.sync.machineState(m) === "online")), 120000, 50);
  await until(() => terms.filter((t) => t.keep).every((t) => t.hellos.some((h) => h.at >= tHup)), 60000, 50);
  await apiPoll;
  await sleep(2000);
  // When the links really came back: the Hub's own log ("connector link <id> online (..., machine <id>").
  const gwLinks = {};
  try {
    for (const line of readFileSync(hubInfo.log, "utf8").replace(/\x1b\[[0-9;]*m/g, "").split("\n")) {
      const mm = /^(\S+Z)\s+INFO\s+connector link \S+ online \(device \S+ machine (\S+?),/.exec(line);
      if (!mm) continue;
      const at = Date.parse(mm[1]);
      for (const [k, mid] of [["A", MA], ["B", MB]]) if (mm[2] === mid && at >= tH && gwLinks[k] === undefined) gwLinks[k] = at - tH;
    }
  } catch (e) { notes.push(`gateway log: ${String(e).slice(0, 120)}`); }
  // What each client's FIRST snapshot after the restart said about the two desktops (S19 review:
  // not the latest one, which a later snapshot would overwrite), and how many arrived since.
  const firstSnap = clients.map((c) => {
    const s = c.sync.firstSnapshotAfter(tH);
    return { client: c.name, at_ms: s ? s.at - tH : null, A: s?.machines.find((m) => m.id === MA)?.state ?? null, B: s?.machines.find((m) => m.id === MB)?.state ?? null, snapshots_since_restart: c.sync.snaps.filter((x) => x.at >= tH).length };
  });
  metrics.hub_restart = {
    restart_command_exit: hr.code, hub_answering_ms: tHup - tH,
    clients: clients.map((c) => ({ client: c.name, resumed_ms: (c.sync.caught.find((x) => x >= tHup) ?? NaN) - tH, resync: c.sync.resyncs.filter((x) => x.at >= tH).map((x) => x.reason) })),
    links: Object.fromEntries([["A", MA], ["B", MB]].map(([k, mid]) => { const onl = linkEvents(mid, tHup, "online"); return [k, { online_event_ms: onl ? onl - tH : null, state_now: clients[0].sync.machineState(mid) }]; })),
    streams: reattach(tH, ["A", "B", "H"]),
    first_echo_ms: Object.fromEntries(["A", "B", "H"].map((m) => [m, firstEcho(m, tH) ? firstEcho(m, tH) - tH : null])),
    links_api_online_ms: apiOnline,
    links_actual_ms: gwLinks,
    first_snapshot_states: firstSnap,
  };
  log(`hub restart: ${JSON.stringify({ hub: metrics.hub_restart.hub_answering_ms, clients: metrics.hub_restart.clients, links: metrics.hub_restart.links })}`);
  await sleep(5000);
  enter("analysis");
  clearInterval(echoTimer); echoTimer = null;

  // ===== analysis =====
  // Status propagation: each report's own event (before the agent's next report), per client.
  const sp = [];
  const missing = [];
  const LATE_MAX_MS = 30000;
  for (const a of agents) {
    const emits = agentLog(a).filter((x) => x.t === "emit" && (x.state === "working" || x.state === "done"));
    for (const c of clients) {
      const evs = c.sync.term.filter((m) => m.key === a.ref && m.op === "upsert");
      // (1) each report's own event: one with its state before the agent's next report.
      const claimed = emits.map((e, k) => {
        const next = k + 1 < emits.length ? emits[k + 1].at : e.at + AGENT_EVERY_MS;
        const j = evs.findIndex((m) => m.state === e.state && m.at >= e.at && m.at < next);
        if (j >= 0) sp.push({ agent: a.name, m: a.m, client: c.name, phase: phaseAt(e.at), at: e.at, ms: evs[j].at - e.at });
        return j;
      });
      // (2) S19 review: a report without one is "late" when an event with its state arrived later
      // (unclaimed, before any event a later report matched, within 30 s), else "not_seen"
      // (coalesced into a later state, or lost: this run cannot tell those two apart).
      const used = new Set(claimed.filter((j) => j >= 0));
      emits.forEach((e, k) => {
        if (claimed[k] >= 0) return;
        const later = claimed.slice(k + 1).filter((j) => j >= 0);
        const bound = later.length ? Math.min(...later) : evs.length;
        let j = -1;
        for (let i = 0; i < bound; i++) if (!used.has(i) && evs[i].state === e.state && evs[i].at >= e.at && evs[i].at < e.at + LATE_MAX_MS) { j = i; break; }
        if (j >= 0) used.add(j);
        missing.push({ agent: a.name, m: a.m, client: c.name, phase: phaseAt(e.at), at: e.at, class: j >= 0 ? "late" : "not_seen", late_ms: j >= 0 ? evs[j].at - e.at : null });
      });
    }
  }
  const byPhase = (rows, f) => Object.fromEntries([...new Set(rows.map((r) => r.phase))].map((p) => [p, f(rows.filter((r) => r.phase === p))]));
  metrics.status_propagation_ms = {
    match: "each working/done report's own terminals event at each client, before the agent's next report (2 s); a report without one counts as missing and is classified: late (an event with its state arrived later, not matched to another report and before any event a later report matched, within 30 s; late_ms) or not_seen (no such event: coalesced into a later state, or lost)",
    all: summary(sp.map((x) => x.ms)), missing: missing.length, missing_late: missing.filter((x) => x.class === "late").length, missing_not_seen: missing.filter((x) => x.class === "not_seen").length,
    by_phase: byPhase([...sp, ...missing.map((x) => ({ ...x, ms: null }))], (rows) => {
      const miss = rows.filter((r) => r.ms === null);
      return { ...summary(rows.filter((r) => r.ms !== null).map((r) => r.ms)), missing: miss.length, late: miss.filter((r) => r.class === "late").length, not_seen: miss.filter((r) => r.class === "not_seen").length, late_ms: summary(miss.filter((r) => r.late_ms !== null).map((r) => r.late_ms)) };
    }),
    by_machine_baseline: Object.fromEntries(["A", "B", "H"].map((m) => [m, summary(sp.filter((x) => x.m === m && x.phase === "baseline").map((x) => x.ms))])),
    by_machine_output_paced: Object.fromEntries(["A", "B", "H"].map((m) => [m, summary(sp.filter((x) => x.m === m && x.phase === "output-paced").map((x) => x.ms))])),
  };
  writeFileSync(`${outDir}/status-samples.json`, JSON.stringify({ what: "status propagation: ms from a fake agent's OSC 7501 report (its log) to the matching rea-sync.v1 terminals event at each client", label: "newly executed", run_id: RUN_ID, samples: sp, missing }));
  // Echo.
  const answered = probes.filter((p) => p.at !== null);
  metrics.echo_ms = {
    what: "keystroke echo: C3 types e<n>x + CR into `cat` (tty echo) and waits for e<n>x in its stream; one probe every 250 ms per terminal; probes while a path was down are unanswered (never resent)",
    by_phase: byPhase(probes.map((p) => ({ ...p, phase: p.phase })), (rows) => ({ ...summary(rows.filter((r) => r.at !== null).map((r) => r.at - r.sent)), sent: rows.filter((r) => r.typed).length, not_typed: rows.filter((r) => !r.typed).length, unanswered: rows.filter((r) => r.typed && r.at === null).length })),
    by_machine_baseline: Object.fromEntries(["A", "B", "H"].map((m) => [m, summary(answered.filter((p) => p.m === m && p.phase === "baseline").map((p) => p.at - p.sent))])),
    by_machine_output: Object.fromEntries(["A", "B", "H"].map((m) => [m, summary(answered.filter((p) => p.m === m && p.phase === "output").map((p) => p.at - p.sent))])),
    by_machine_output_paced: Object.fromEntries(["A", "B", "H"].map((m) => [m, summary(answered.filter((p) => p.m === m && p.phase === "output-paced").map((p) => p.at - p.sent))])),
  };
  writeFileSync(`${outDir}/echo-samples.json`, JSON.stringify({ what: "keystroke echo probes (sent, answered at, phase, machine)", label: "newly executed", run_id: RUN_ID, probes }));
  // Reconnects.
  const lr = (k, f) => linkRounds.map((r) => r[k][f]).filter((x) => x !== null);
  metrics.link_cut = {
    what: "both connector links reset (cutproxy rst) at once; offline/online = the Hub's machines event at a client; rounds 65 s apart (connector backoff 1 s +-20 % each time)",
    rounds: linkRounds.length,
    offline_ms: summary([...lr("A", "offline_ms"), ...lr("B", "offline_ms")]), online_ms: summary([...lr("A", "online_ms"), ...lr("B", "online_ms")]),
    first_echo_ms: summary([...lr("A", "first_echo_ms"), ...lr("B", "first_echo_ms")]),
    stream_reattach_ms: summary(linkRounds.flatMap((r) => r.streams.filter((s) => s.closed).map((s) => s.reattach_ms))),
    streams_not_closed: linkRounds.flatMap((r) => r.streams.filter((s) => !s.closed).map((s) => `${r.round}:${s.term}`)),
  };
  metrics.client_cut = {
    what: "the clients' path reset (cutproxy rst): every sync socket and stream of the three clients drops; resume = the sync socket open again with `since` and caught up (ping answered after the replay); streams re-attach with the web app's schedule (first retry 500 ms)",
    rounds: clientRounds.length,
    sync_resume_ms: summary(clientRounds.flatMap((r) => r.sync.map((s) => s.resumed_ms))), resyncs: clientRounds.flatMap((r) => r.sync.flatMap((s) => s.resync)),
    stream_reattach_ms: summary(clientRounds.flatMap((r) => r.streams.filter((s) => s.closed).map((s) => s.reattach_ms))),
    first_echo_ms: summary(clientRounds.flatMap((r) => Object.values(r.first_echo_ms).filter((x) => x !== null))),
  };
  writeFileSync(`${outDir}/reconnect-samples.json`, JSON.stringify({ what: "network cut rounds: link resets (both desktops), client-path resets, the 10 s outage, the 5 s pause and the Hub restart; ms from the cut (or from `up` / the restart)", label: "newly executed", run_id: RUN_ID, link_rounds: linkRounds, client_rounds: clientRounds, outage_10s: metrics.outage_10s, pause_5s: metrics.pause_5s, hub_restart: metrics.hub_restart }));
  // Resources.
  const roleNames = [...new Set(samples.flatMap((s) => Object.keys(s.roles)))].sort();
  metrics.resources = {
    what: "1 s samples; cpu_pct 100 = one core; rss_mb summed over the group's processes",
    by_role: Object.fromEntries(roleNames.map((r) => [r, byPhase(samples.filter((s) => s.roles[r]).map((s) => ({ phase: s.phase, cpu: s.roles[r].cpu_pct, rss: s.roles[r].rss_mb, procs: s.roles[r].procs })), (rows) => ({ cpu_pct: summary(rows.map((x) => x.cpu)), rss_mb: summary(rows.map((x) => x.rss)), procs_max: Math.max(...rows.map((x) => x.procs)) }))])),
    host: byPhase(samples.map((s) => ({ phase: s.phase, ...s.host })), (rows) => ({ load1: summary(rows.map((x) => x.load1)), cpu_busy_pct: summary(rows.map((x) => x.cpu_busy_pct)), mem_available_mb_min: Math.min(...rows.map((x) => x.mem_available_mb)) })),
  };

  // ===== checks (targets from the brief and the gate table where one exists) =====
  const spB = metrics.status_propagation_ms.by_phase.baseline;
  record("status propagation in the baseline (14 agents on 2 desktops and the Hub core, 3 clients): p95 <= 1 s (gate 18's target) with no report missing",
    spB?.p95 !== null && spB?.p95 <= 1000 && spB?.missing === 0, JSON.stringify(spB));
  const spO = metrics.status_propagation_ms.by_phase.output;
  record("status propagation while 50 MiB of output flows: p95 <= 1 s with no report missing", spO?.p95 !== null && spO?.p95 <= 1000 && spO?.missing === 0, JSON.stringify(spO));
  const spP = metrics.status_propagation_ms.by_phase["output-paced"];
  record("status propagation during the sustained output: p95 <= 1 s with no report missing", spP?.p95 !== null && spP?.p95 <= 1000 && spP?.missing === 0, JSON.stringify(spP));
  const eP = metrics.echo_ms.by_phase["output-paced"];
  record("keystroke echo during the sustained output: every probe answered; p95 recorded", eP?.unanswered === 0 && eP?.n > 0, JSON.stringify(eP));
  const eB = metrics.echo_ms.by_phase.baseline;
  record("keystroke echo in the baseline: every probe answered; p95 recorded (no target in the brief)", eB?.unanswered === 0 && eB?.n > 0, JSON.stringify(eB));
  const eO = metrics.echo_ms.by_phase.output;
  record("keystroke echo while the output flows: every probe answered; p95 recorded", eO?.unanswered === 0 && eO?.n > 0, JSON.stringify(eO));
  record(`link resets (${linkRounds.length} rounds x 2 desktops): every link goes offline and comes back online, every closed stream re-attaches`,
    linkRounds.every((r) => ["A", "B"].every((k) => r[k].offline_ms !== null && r[k].online_ms !== null)) && linkRounds.every((r) => r.streams.every((s) => !s.closed || s.reattach_ms !== null)),
    JSON.stringify({ offline: metrics.link_cut.offline_ms, online: metrics.link_cut.online_ms, reattach: metrics.link_cut.stream_reattach_ms, not_closed: metrics.link_cut.streams_not_closed }));
  record(`client-path resets (${clientRounds.length} rounds x 3 clients): every sync socket resumes (catch-up, no snapshot needed) and every stream re-attaches`,
    clientRounds.every((r) => r.sync.every((s) => Number.isFinite(s.resumed_ms)) && r.streams.every((s) => s.reattach_ms !== null)), JSON.stringify({ sync: metrics.client_cut.sync_resume_ms, resyncs: metrics.client_cut.resyncs, streams: metrics.client_cut.stream_reattach_ms }));
  const ow = metrics.outage_10s.wait;
  record("10 s outage (connections refused) on both links: within 60 s of `up` both links are back online, every closed stream re-attaches and an echo probe is answered on both desktops",
    ["A", "B"].every((k) => metrics.outage_10s[k].online_after_up_ms !== null && metrics.outage_10s[k].first_echo_after_up_ms !== null) && ow.every_closed_stream_back && ow.streams_not_back.length === 0,
    JSON.stringify({ A: metrics.outage_10s.A, B: metrics.outage_10s.B, wait: ow }));
  record("5 s pause (bytes held) on both links: no link goes offline and no stream closes (heartbeat 15 s)", !metrics.pause_5s.went_offline.A && !metrics.pause_5s.went_offline.B && metrics.pause_5s.streams_closed === 0, JSON.stringify(metrics.pause_5s));
  record("Hub restart: every client resyncs, both desktops come back online and every stream re-attaches",
    metrics.hub_restart.restart_command_exit === 0 && metrics.hub_restart.clients.every((c) => Number.isFinite(c.resumed_ms)) && ["A", "B"].every((k) => metrics.hub_restart.links[k].state_now === "online") && metrics.hub_restart.streams.every((s) => !s.closed || s.reattach_ms !== null),
    JSON.stringify({ hub: metrics.hub_restart.hub_answering_ms, clients: metrics.hub_restart.clients, links: metrics.hub_restart.links }));
  // A desktop is online only once its link is back (the Hub's own log): neither the machines API
  // (polled every 100 ms) nor a snapshot taken before that may say "online" (50 ms for the log's clock).
  const hr2 = metrics.hub_restart;
  const early = [];
  for (const k of ["A", "B"]) {
    const link = hr2.links_actual_ms[k];
    if (link === undefined) { early.push(`${k}: no link line in the Hub log`); continue; }
    if (hr2.links_api_online_ms[k] !== undefined && hr2.links_api_online_ms[k] < link - 50) early.push(`${k}: API online at ${hr2.links_api_online_ms[k]} ms, link back at ${link} ms`);
    for (const fs of hr2.first_snapshot_states) {
      if (fs.at_ms === null) { early.push(`${fs.client}: no snapshot after the restart (nothing to check)`); continue; }
      if (fs.at_ms < link - 50 && fs[k] === "online") early.push(`${k}: ${fs.client}'s first snapshot after the restart (at ${fs.at_ms} ms) said online, link back at ${link} ms`);
    }
  }
  record("after the Hub restart no desktop is reported online (machines API, each client's first snapshot after the restart) before its link is back", early.length === 0, early.join("; ") || JSON.stringify({ api: hr2.links_api_online_ms, link: hr2.links_actual_ms, snapshots: hr2.first_snapshot_states }));

  // ===== the brief's Phase P target: reconnection within five seconds (S19 review) =====
  // "where the core and network are available": from the reset (rst: the path is usable at once),
  // from `up` after the outage, and from the moment the restarted Hub answered. A value that never
  // came (null) is a miss.
  const T5 = 5000;
  const hubUp = hr2.hub_answering_ms;
  const legs = {
    link_resets: { from: "the reset", links_ms: linkRounds.flatMap((r) => ["A", "B"].map((k) => r[k].online_ms)), streams_ms: linkRounds.flatMap((r) => r.streams.filter((s) => s.closed).map((s) => s.reattach_ms)) },
    client_path_resets: { from: "the reset", sync_ms: clientRounds.flatMap((r) => r.sync.map((s) => (Number.isFinite(s.resumed_ms) ? s.resumed_ms : null))), streams_ms: clientRounds.flatMap((r) => r.streams.filter((s) => s.closed).map((s) => s.reattach_ms)) },
    outage_10s: { from: "`up` (connections accepted again)", links_ms: ["A", "B"].map((k) => metrics.outage_10s[k].online_after_up_ms), streams_ms: metrics.outage_10s.streams.filter((s) => s.closed).map((s) => s.reattach_after_up_ms) },
    hub_restart: { from: `the restarted Hub answering (${hubUp} ms after the restart began)`, sync_ms: hr2.clients.map((c) => (Number.isFinite(c.resumed_ms) ? c.resumed_ms - hubUp : null)), links_ms: ["A", "B"].map((k) => (hr2.links_actual_ms[k] === undefined ? null : hr2.links_actual_ms[k] - hubUp)), streams_ms: hr2.streams.filter((s) => s.closed).map((s) => (s.reattach_ms === null ? null : s.reattach_ms - hubUp)) },
  };
  metrics.phase_p_reconnect_5s = { target_ms: T5, brief: "Reconnection within five seconds where the core and network are available (Phase P)", legs: {} };
  for (const [leg, v] of Object.entries(legs)) {
    const out = { from: v.from };
    for (const kind of ["links_ms", "sync_ms", "streams_ms"]) {
      if (!v[kind]) continue;
      const xs = v[kind];
      out[kind.replace("_ms", "")] = { n: xs.length, never: xs.filter((x) => x === null).length, max_ms: xs.length && !xs.some((x) => x === null) ? Math.max(...xs) : null, over_5s: xs.filter((x) => x === null || x > T5).length, within: xs.length ? xs.every((x) => x !== null && x <= T5) : null };
    }
    metrics.phase_p_reconnect_5s.legs[leg] = out;
    const parts = Object.entries(out).filter(([k]) => k !== "from");
    record(`Phase P target, ${leg.replace(/_/g, " ")}: ${parts.map(([k]) => k).join(" and ")} back within 5 s of ${v.from}`, parts.every(([, x]) => x.within !== false) && parts.some(([, x]) => x.within === true),
      JSON.stringify(Object.fromEntries(parts.map(([k, x]) => [k, { n: x.n, max_ms: x.max_ms, over_5s: x.over_5s, never: x.never }]))), "target");
  }
  // The desktop window's CPU by phase and by thread group (p50 of the 1 s samples).
  const dPhases = [...new Set(samples.filter((s) => s.desktop_threads).map((s) => s.phase))];
  metrics.desktop_window_cpu = {
    what: "desktop A's window (herdr-app on Xvfb): CPU % p50 per phase, all threads and per thread group (thread name without its number); window-idle = no space or agent of this run yet; agents-quiet = its agent spaces, no reports; agents-working / agents-done = every agent reported that state once and holds it for 30 s; baseline and later = agents alternating working/done every 2 s",
    window_idle_control: metrics.window_idle_control ?? null,
    by_phase: Object.fromEntries(dPhases.map((p) => {
      const rows = samples.filter((s) => s.phase === p && s.desktop_threads);
      const groups = [...new Set(rows.flatMap((s) => Object.keys(s.desktop_threads)))];
      const g = Object.fromEntries(groups.map((k) => [k, { cpu_pct_p50: summary(rows.map((s) => s.desktop_threads[k]?.cpu_pct ?? 0)).p50, threads_max: Math.max(...rows.map((s) => s.desktop_threads[k]?.threads ?? 0)) }]).filter(([, x]) => x.cpu_pct_p50 > 0 || x.threads_max > 0).sort((a, b) => b[1].cpu_pct_p50 - a[1].cpu_pct_p50));
      return [p, { samples: rows.length, total_cpu_pct: summary(rows.map((s) => s.roles["desktop-A"]?.cpu_pct ?? null)), by_thread_group: g }];
    })),
  };
  const wd = metrics.resources.host;
  notes.push("A11-style real agent providers are not used: fake agents only (scripts/m08/fake-agent.mjs).");
  notes.push("Clients are Node stand-ins for browser tabs (same protocols, the web app's reconnect schedules); the browser itself is measured in web/e2e/s19-pane-timing.spec.ts.");
  notes.push("Desktop B has no window (one GUI at a time on this host); desktop A's output and echo terminals are not in a space its window shows, so the window does not render the 50 MiB.");
  metrics.host_peak = { load1_max: Math.max(...samples.map((s) => s.host.load1)), mem_available_mb_min: Math.min(...samples.map((s) => s.host.mem_available_mb)), cpu_busy_pct_max: Math.max(...samples.map((s) => s.host.cpu_busy_pct ?? 0)) };
  void wd;
} catch (e) {
  record("run", false, e?.stack ?? String(e));
} finally {
  const failed = await teardown("end");
  process.exit(failed ? 1 : 0);
}
