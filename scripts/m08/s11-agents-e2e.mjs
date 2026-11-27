// HERDR REA M08 S11: Agents and Needs You end to end, with the REAL release desktop (Xvfb, its own
// sandbox device and core session), two REAL connectors built with the cargo feature
// `test-adapters` (the fake agent's verified adapter only; release builds hold none), the Hub
// core, and a sandbox Hub. Clients are Node over the Hub's v2 API, rea-sync.v1 and
// rea-terminal.v2 (stand-ins for browser tabs). Agents are scripts/m08/fake-agent.mjs, which
// reports through OSC 7501 only.
//
//   M08_SANDBOX_ROOT=<repo>/.tools/m08/s11 heavy.sh 2400 node scripts/m08/s11-agents-e2e.mjs <port> <display> <out.json>
//
// Sandbox run "ag": device d = desktop A (core rea-m08-ag-d, connector, release window on Xvfb
// :<display>), device e = desktop B (core rea-m08-ag-e and connector, no window: one GUI at a time
// on this host), device hub = the Hub and its own core. Connectors and the desktop run with a
// throwaway HOME (their login-shell agent check never reads the person's shell files); the Hub and
// its core run with SHELL=scripts/m08/neutral-shell.sh (bash with no profile or rc file), so the
// Hub core's agent check and terminals read none of them either (review S11: run f1 and earlier
// gave the Hub the person's SHELL, so A10's Hub check ran their login shell files).
//
//   A1  20 fake agents, 10 on desktop A (each in its own desktop space) and 10 on desktop B,
//       alternate working/done 8 times each: report -> Hub rea-sync.v1 terminals event, p95 <= 1 s.
//   A2  inbox derivation: blocked with its kind (permission, question, auth), error, done with an
//       unseen turn; seen done turns, working agents and finished terminals are not items;
//       an unreported known agent (a `claude` stub) is in GET /agents `running`, not the inbox.
//   A3  Mark seen on the web (POST /inbox/{id}/seen) clears desktop A's "done" attention
//       (herdr-app ls status done -> idle) and writes herdr.seen = turn on its core.
//   A4  The desktop looks at an agent (space.select): its herdr.seen write clears the Hub's item.
//   A5  The answer: only the tab holding control answers, on its own stream; delivered once (one
//       key at the agent); a replay of the op_id gets the stored answer; another op_id for the
//       same prompt is refused (stale_prompt), the agent got one key.
//   A6  stale_prompt (the agent asked again), a non-holder (observer tab, and a tab with no stream),
//       a stale issued_at (409 expired), "always" (400) refused; nothing reaches the agent.
//   A7  An offline machine answers 503 machine_offline; nothing is stored (op_log, audit) or
//       delivered after the connector comes back, also once the answering client holds control
//       again on a new stream.
//   A8  Answers off in the desktop's policy: Approve/Deny leave the item, the answer is refused.
//   A9  The Hub core: no verified adapter, so no Approve/Deny and 403 capability_disabled; Mark
//       seen works there through terminal.label.
//   A10 GET /agents: every registry id answered for both desktops and the Hub (login-shell check).
//   A11 A real Claude Code status check: not run (it needs a login and the network).
//   A12 TM-25: agent starts through desktop B's connector and on the Hub core: an unknown agent,
//       a registry agent that is not installed (connector route), the task
//       --dangerously-skip-permissions and a one-word task are refused, nothing starts, and each
//       refusal is audited (the connector's audit.jsonl, or the Hub's audit table for what the
//       Hub refuses itself); the task text is in neither.
// Everything started is stopped and the run destroyed at the end; host snapshots before/after.
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { appendFileSync, chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import net from "node:net";
import { dirname, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { summary, until, sleep } from "./measure.mjs";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const HOME = process.env.HOME ?? "/nonexistent";
const SBX = `${ROOT}/scripts/m08-sandbox.sh`;
const CORE_BIN = `${ROOT}/.tools/vendor-core-linux/0.1.22/herdr-core`;
const FAKE = `${ROOT}/scripts/m08/fake-agent.mjs`;
const NEUTRAL_SHELL = `${ROOT}/scripts/m08/neutral-shell.sh`;
const RUN_ID = `s11-${new Date().toISOString().replace(/[-:]/g, "").slice(0, 15)}`;
const NODE = process.execPath;
const SB_ROOT = process.env.M08_SANDBOX_ROOT;
const RUN = "ag", DA = "d", DB = "e", GUI = `${RUN}-${DA}`;
const [port, display, out] = process.argv.slice(2);
if (!port || !display || !out || !SB_ROOT) {
  console.error("usage: M08_SANDBOX_ROOT=<root> node scripts/m08/s11-agents-e2e.mjs <port> <display> <out.json>");
  process.exit(2);
}
if (resolve(SB_ROOT) !== `${ROOT}/.tools/m08/s11`) { console.error("M08_SANDBOX_ROOT must be <repo>/.tools/m08/s11"); process.exit(2); }
const APPDIR = `${SB_ROOT}/app`;
const APP = `${APPDIR}/herdr-app`;
const CONN = `${APPDIR}/herdr-rea-connector`;
const GW = `${SB_ROOT}/gw/herdr-rea-gateway`;
const SRC_APP = process.env.GUI_APP ?? `${ROOT}/target/linux/x86_64-unknown-linux-gnu/release/herdr-app`;
const SRC_CONN = process.env.GUI_CONNECTOR ?? `${ROOT}/.tools/m08/s11/build/herdr-rea-connector-test-adapters`;
const SRC_GW = process.env.GUI_GATEWAY ?? `${ROOT}/gateway/target/debug/herdr-rea-gateway`;
const GUI_DIR = `${ROOT}/.tools/gui/${GUI}`;
const HOME_A = `${GUI_DIR}/home`;
const HOME_B = `${SB_ROOT}/${RUN}/${DB}/apphome`;
const USERHOME = `${SB_ROOT}/userhome`;
const WORK = `${SB_ROOT}/work`;
const SOCK = `${HOME_A}/herdr-app.sock`;
const PW = "s11 sandbox owner passphrase";
const env = { ...process.env, M08_SANDBOX_ROOT: SB_ROOT };
const APPNAME = "rea-fake-agent";

const results = [];
const metrics = {};
const notRun = [];
const redact = (s) => String(s).split(ROOT).join("<repo>").split(HOME).join("~")
  .replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{43}(?![A-Za-z0-9_-])/g, "<b64u-key>").replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{86}(?![A-Za-z0-9_-])/g, "<b64u-sig>");
const record = (name, ok, detail = "") => {
  detail = redact(typeof detail === "string" ? detail : JSON.stringify(detail));
  results.push({ check: name, result: ok ? "PASS" : "FAIL", detail: detail.slice(0, 900) });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? ": " + detail.slice(0, 400) : ""}`);
};
const CROCK = "0123456789abcdefghjkmnpqrstvwxyz";
const crock = (n) => Array.from(randomBytes(n), (b) => CROCK[b & 31]).join("");
const opId = () => "op_" + crock(26);
const newClientId = () => "cl_" + crock(26);
const stamp = () => new Date().toISOString();

// ---- the sandbox --------------------------------------------------------------------------------
const sandbox = (args, extra = {}, opts = {}) => execFileSync("bash", [SBX, ...args], { cwd: ROOT, env: { ...env, ...extra }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 120000, ...opts });
const asDevice = (dev, args, opts = {}) => spawnSync("bash", [SBX, "exec", RUN, dev, ...args], { cwd: ROOT, env, encoding: "utf8", timeout: 60000, ...opts });
const devEnvCache = {};
const devEnv = (dev) => (devEnvCache[dev] ??= JSON.parse(sandbox(["env", RUN, dev, "--json"])));
const readJson = (p) => { try { return JSON.parse(readFileSync(p, "utf8")); } catch { return null; } };
/** The connector CLI of a device, with the throwaway HOME. */
function connector(dev, home, args, stdin) {
  const r = asDevice(dev, ["env", `HOME=${USERHOME}`, "SHELL=/bin/bash", CONN, "--home", home, "--session", devEnv(dev).env.HC_SESSION, "--hc", devEnv(dev).hc, ...args, "--json"], { input: stdin, timeout: 30000 });
  let json = null;
  try { json = JSON.parse(String(r.stdout ?? "").trim().split("\n").pop()); } catch {}
  return { code: r.status, json };
}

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
const lsTerm = (ls, address) => { for (const s of ls?.spaces ?? []) for (const t of s.tabs ?? []) for (const x of t.terminals ?? []) if (x.terminal === address) return x; return null; };
const deskStatus = async (address) => { try { return lsTerm(await app.ls(), address)?.status ?? null; } catch { return null; } };

// ---- the owner's HTTP client, sync socket and terminal sockets ----------------------------------
function owner(base) {
  const origin = new URL(base).origin;
  const c = { base, origin, cookie: "", csrf: "" };
  c.call = async (method, path, body, extraHeaders = {}) => {
    const h = { origin, ...extraHeaders };
    if (body !== undefined) h["content-type"] = "application/json";
    if (c.cookie) h.cookie = c.cookie;
    if (c.csrf) h["x-csrf-token"] = c.csrf;
    const r = await fetch(base + path, { method, headers: h, body: body === undefined ? undefined : typeof body === "string" ? body : JSON.stringify(body) });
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

/** rea-sync.v1: every message with its arrival time. */
function syncSocket(o) {
  const sock = new WebSocket(o.base.replace(/^http/, "ws") + "/api/v2/events", { protocols: ["rea-sync.v1"], headers: { origin: o.origin, cookie: o.cookie } });
  const s = { sock, msgs: [], closed: null };
  sock.onmessage = (e) => { if (typeof e.data === "string") { const m = JSON.parse(e.data); m._at = Date.now(); s.msgs.push(m); } };
  sock.onclose = (e) => (s.closed = e.code);
  sock.onerror = () => {};
  s.open = new Promise((res) => { sock.onopen = () => res(true); setTimeout(() => res(false), 8000); });
  s.subscribe = (topics) => sock.send(JSON.stringify({ type: "subscribe", since: null, topics }));
  s.events = (topic) => s.msgs.filter((m) => m.type === "event" && (!topic || m.topic === topic));
  s.close = () => { try { sock.close(); } catch {} };
  return s;
}

/** A rea-terminal.v2 client (what a browser tab does). */
class Term {
  constructor(o, coreId, address, { mode = "auto", clientId = newClientId(), name = "client" } = {}) {
    Object.assign(this, { o, coreId, address, modeAsked: mode, clientId, name });
    this.frames = []; this.hello = null; this.mode = null; this.epoch = null; this.closed = null; this.out = "";
  }
  open() {
    const q = new URLSearchParams({ cols: 100, rows: 30, mode: this.modeAsked, fit: "keep", resumed: "0", client_id: this.clientId });
    this.sock = new WebSocket(`${this.o.base.replace(/^http/, "ws")}/api/v2/attach/${this.coreId}/${this.address}?${q}`, { protocols: ["rea-terminal.v2"], headers: { origin: this.o.origin, cookie: this.o.cookie } });
    this.sock.binaryType = "arraybuffer";
    this.sock.onmessage = (e) => {
      if (typeof e.data === "string") {
        const m = JSON.parse(e.data); m._at = Date.now(); this.frames.push(m);
        if (m.type === "hello") { this.hello = m; this.mode = m.mode; this.epoch = m.lease?.epoch ?? null; }
        if (m.type === "control") { this.mode = m.mode; this.epoch = m.lease?.epoch ?? null; }
      } else {
        this.out += Buffer.from(e.data).toString("utf8");
        if (this.out.length > 200000) this.out = this.out.slice(-100000);
      }
    };
    this.sock.onclose = (e) => (this.closed = { code: e.code, at: Date.now() });
    this.sock.onerror = () => {};
    return until(() => this.hello !== null || this.closed !== null, 15000, 10).then(() => this.hello);
  }
  close() { try { this.sock?.close(); } catch {} }
}

// ---- fake agents --------------------------------------------------------------------------------
const agents = [];
/** A fake agent's files: its event log and its command file. */
function agentFiles(name) {
  const log = `${WORK}/${name}.jsonl`, ctl = `${WORK}/${name}.ctl`;
  writeFileSync(log, ""); writeFileSync(ctl, "");
  return { log, ctl };
}
const agentArgv = (f) => [NODE, FAKE, "--app", APPNAME, "--log", f.log, "--ctl", f.ctl];
const tell = (a, steps) => appendFileSync(a.ctl, steps + "\n");
const agentLog = (a) => readFileSync(a.log, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
const keysOf = (a) => agentLog(a).filter((x) => x.t === "key");
const emitsOf = (a, state, kind) => agentLog(a).filter((x) => x.t === "emit" && x.state === state && (kind === undefined || x.kind === kind));

// ---- the run ------------------------------------------------------------------------------------
let coreA = null, coreB = null, guiStarted = false, pairedA = false, pairedB = false, S = null, hubInfo = null;
const terms = [];
const started = stamp();
const host = {};
try {
  for (const [what, p] of [["desktop (release)", SRC_APP], ["connector (test-adapters)", SRC_CONN], ["gateway", SRC_GW]]) if (!existsSync(p)) throw new Error(`no ${what} at ${p}`);
  if (existsSync(`/tmp/.X11-unix/X${display}`)) throw new Error(`display :${display} is in use`);
  try { sandbox(["destroy", RUN]); } catch {}
  rmSync(GUI_DIR, { recursive: true, force: true });
  host.before = JSON.parse(sandbox(["snapshot"]));
  for (const d of [APPDIR, dirname(GW), USERHOME, WORK, `${WORK}/stub`]) mkdirSync(d, { recursive: true });
  copyFileSync(SRC_APP, APP); copyFileSync(SRC_CONN, CONN); copyFileSync(SRC_GW, GW);
  for (const p of [APP, CONN, GW]) chmodSync(p, 0o755);
  // A known agent program that never reports (an "unreported" agent): a stub named claude.
  writeFileSync(`${WORK}/stub/claude`, "#!/bin/sh\nwhile :; do sleep 1; done\n");
  chmodSync(`${WORK}/stub/claude`, 0o755);

  // ===== the Hub, both desktop cores, pairing =====
  sandbox(["core-start", RUN, DA]);
  sandbox(["core-start", RUN, DB]);
  hubInfo = JSON.parse(sandbox(["hub-start", RUN, String(port)], { REA_GW_BIN: GW, REA_HUB_CONNECTORS: "1", REA_HUB_NAME: "S11 Sandbox Hub", SHELL: NEUTRAL_SHELL }).trim().split("\n").pop());
  const O = owner(hubInfo.hub);
  const token = readFileSync(hubInfo.setup_token_file, "utf8").trim();
  const setup = await O.call("POST", "/api/v1/setup", { token, username: "owner", password: PW });
  const login = await O.login();
  const reauth = (await O.call("POST", "/api/v2/auth/reauth", { password: PW })).status;
  const on = (await O.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true })).status;
  record("sandbox Hub up (owner, step-up, desktop connections on)", setup.status === 200 && login === 200 && reauth === 200 && on === 200, `${setup.status} ${login} ${reauth} ${on}`);
  coreA = await CoreClient.open(DA);
  coreB = await CoreClient.open(DB);
  const CORE_A = coreA.hello.core.id, CORE_B = coreB.hello.core.id;
  const pairDevice = async (dev, home, name) => {
    mkdirSync(home, { recursive: true });
    await O.call("POST", "/api/v2/auth/reauth", { password: PW });
    const win = await O.call("POST", "/api/v2/pairing/windows");
    const pair = connector(dev, home, ["pair", "--hub", hubInfo.hub, "--code", win.json?.code ?? "", "--name", name, "--key-store", "file", "--allow-insecure-loopback"]);
    const ap = await O.call("POST", `/api/v2/pairing/requests/${pair.json?.request_id}/approve`, { fingerprint_confirmed: true });
    const mid = ap.json?.machine_id;
    await until(() => readJson(`${home}/connector/device.json`) !== null, 15000, 200);
    const pol = connector(dev, home, ["policy", "set", "capabilities.control=true", "capabilities.agent_answer=true"]);
    let st = null;
    await until(() => (st = connector(dev, home, ["status"]).json)?.state === "online", 20000, 300);
    const rv = await O.call("POST", `/api/v2/machines/${mid}/review`, { accept: true });
    return { ok: pair.code === 0 && ap.status === 200 && pol.code === 0 && st?.state === "online" && rv.status === 200, mid, detail: `${pair.code} ${ap.status} ${pol.code} ${st?.state} ${rv.status} ${JSON.stringify(pair.json?.error ?? null)}` };
  };
  const pa = await pairDevice(DA, HOME_A, "S11 Desk A"); pairedA = true;
  const pb = await pairDevice(DB, HOME_B, "S11 Desk B"); pairedB = true;
  const MA = pa.mid, MB = pb.mid;
  record("both test-adapters connectors pair (file key store), go online with control and answers allowed; the owner reviews both machines", pa.ok && pb.ok, `${pa.detail} | ${pb.detail}`);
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
  metrics.network = { release_note_media_placeholders: mediaUrls.length, update_check: "off (HERDR_RELEASES_URL unset)", telemetry: "off" };
  const g = asDevice(DA, ["env", "-u", "HERDR_RELEASES_URL", "-u", "HERDR_NOTES_MEDIA_DIR", `HOME=${USERHOME}`, "SHELL=/bin/bash", `APP=${APP}`, "DO_NOT_TRACK=1", "HERDR_TELEMETRY=0", "bash", `${ROOT}/scripts/m06-gui.sh`, "start", GUI, "x11", "1280x800", "1", String(display)], { timeout: 90000 });
  guiStarted = g.status === 0;
  if (!guiStarted) throw new Error(`gui start: ${redact(g.stderr)}`);
  await until(async () => Array.isArray((await app.ls()).spaces), 60000, 500);
  for (let i = 0; i < 3 && (await app.status()).overlays?.some((o) => o !== "toast"); i++) await app.do("overlay.close", {});
  // A bare Xvfb runs no window manager: give the window the input focus, as a person's desktop
  // would (the desktop shares what the person looks at only while its window is active).
  const xfocus = () => spawnSync("xdotool", ["search", "--onlyvisible", "--name", ".", "windowfocus", "--sync"], { env: { PATH: process.env.PATH, DISPLAY: `:${display}` }, timeout: 10000 }).status;
  metrics.window_focus = xfocus();

  // The sync socket (a browser's), subscribed before any agent starts.
  S = syncSocket(O);
  await S.open; S.subscribe(["terminals", "inbox", "leases"]);
  await until(() => S.msgs.some((m) => m.type === "snapshot"), 10000);

  // ===== 20 fake agents: 10 in their own spaces on desktop A, 10 on desktop B =====
  const home = await app.do("space.new", { name: "s11 home", argv: ["bash", "-c", "exec sleep 100000"], focus: true });
  for (let i = 1; i <= 10; i++) {
    const f = agentFiles(`a${i}`);
    await app.do("space.new", { name: `s11 a${i}`, argv: agentArgv(f), focus: false });
    agents.push({ name: `a${i}`, machine: MA, core: CORE_A, dev: DA, ...f });
  }
  for (let i = 1; i <= 10; i++) {
    const f = agentFiles(`b${i}`);
    const r = await coreB.call("terminal.run", { argv: agentArgv(f), cwd: WORK, name: `s11b${i}`, keep: true, size: { cols: 100, rows: 30 } });
    agents.push({ name: `b${i}`, machine: MB, core: CORE_B, dev: DB, address: r.address, ...f });
  }
  let lsA = null;
  await until(async () => { lsA = await app.ls(); return agents.filter((a) => a.dev === DA).every((a) => lsA.spaces.some((s) => s.name === `s11 ${a.name}` && s.tabs?.[0]?.terminals?.length)); }, 20000, 300);
  for (const a of agents.filter((a) => a.dev === DA)) {
    const sp = lsA.spaces.find((s) => s.name === `s11 ${a.name}`);
    a.address = sp?.tabs?.[0]?.terminals?.[0]?.terminal; a.space = sp?.id;
  }
  const homeSpace = lsA.spaces.find((s) => s.name === "s11 home")?.id;
  await app.do("space.select", { id: homeSpace });
  for (const a of agents) a.ref = `${a.core}/${a.address}`;
  const allKnown = await until(async () => {
    const v = [...((await O.call("GET", `/api/v2/terminals?machine=${MA}`)).json ?? []), ...((await O.call("GET", `/api/v2/terminals?machine=${MB}`)).json ?? [])];
    return agents.every((a) => v.some((t) => t.ref === a.ref));
  }, 20000, 300);
  record("20 fake agents run: 10 on desktop A (each in its own space, the desktop shows another one), 10 on desktop B; the Hub lists all 20",
    !home?.error && allKnown && agents.every((a) => a.address), agents.map((a) => `${a.name}=${a.address}`).join(" "));

  // ===== A1: status propagation, 20 agents x 8 reports =====
  const tCycle = Date.now();
  for (const a of agents) tell(a, "cycle:8:1200");
  await sleep(8 * 1200 + 3000);
  const lat = [];
  const missing = [];
  const termEvents = S.events("terminals");
  // Each report must arrive before the agent's next one (the reports alternate, so a lost report
  // would otherwise be matched by the same state's event two reports later and count as a
  // latency sample, review S11 round 2); the last one within one report interval.
  const INTERVAL = 1200;
  for (const a of agents) {
    const emits = agentLog(a).filter((x) => x.t === "emit" && x.at >= tCycle);
    emits.forEach((e, k) => {
      const until = k + 1 < emits.length ? emits[k + 1].at : e.at + INTERVAL;
      const ev = termEvents.find((m) => m.key === a.ref && m.op === "upsert" && m.value?.status?.state === e.state && m._at >= e.at && m._at < until);
      if (ev) lat.push(ev._at - e.at); else missing.push(`${a.name}:${e.state}@${e.at}`);
    });
  }
  metrics.status_propagation_ms = summary(lat);
  metrics.status_propagation_ms.missing = missing.length;
  metrics.status_propagation_ms.match_window = "each report's event before the agent's next report (the last: within 1200 ms)";
  writeFileSync(`${out}.propagation.json`, JSON.stringify({
    what: "A1 raw samples: ms from a fake agent's OSC 7501 report to the Hub's rea-sync.v1 terminals event (20 agents x 8 reports)",
    label: "newly executed", run_id: RUN_ID, command: `M08_SANDBOX_ROOT=<repo>/.tools/m08/s11 node scripts/m08/s11-agents-e2e.mjs ${port} ${display} <out>`,
    start: new Date(tCycle).toISOString(), end: stamp(), count: lat.length, missing: missing.length, samples: lat,
  }));
  record("A1. status propagation, 20 agents x 8 OSC 7501 reports (working/done): report -> Hub rea-sync.v1 terminals event p95 <= 1 s, max <= 1.2 s (one report interval), none missing (each report's own event, before the next report)",
    lat.length === 160 && missing.length === 0 && metrics.status_propagation_ms.p95 <= 1000 && metrics.status_propagation_ms.max <= INTERVAL, JSON.stringify(metrics.status_propagation_ms));

  // ===== A2: inbox derivation =====
  const inbox = async () => (await O.call("GET", "/api/v2/inbox")).json ?? [];
  const itemOf = async (a) => (await inbox()).find((i) => i.ref === a.ref) ?? null;
  const [b1, b2, b3, b4, b5, b6] = agents.filter((a) => a.dev === DB);
  tell(b1, "ask:permission"); tell(b2, "ask:question"); tell(b3, "blocked:auth"); tell(b4, "error"); tell(b5, "working");
  await coreB.call("terminal.label", { terminal: b6.address, labels: { "herdr.seen": String((await coreB.call("terminal.get", { terminal: b6.address })).turn) } });
  const stub = await coreB.call("terminal.run", { argv: [`${WORK}/stub/claude`], cwd: WORK, name: "s11stub", keep: true, size: { cols: 80, rows: 24 } });
  // A finished terminal keeps its last report: never an item.
  const gone = agentFiles("gone");
  const fin = await coreB.call("terminal.run", { argv: [NODE, FAKE, "--app", APPNAME, "--log", gone.log, "--steps", "working,blocked:permission,sleep:400,exit:0"], cwd: WORK, name: "s11gone", keep: true, size: { cols: 80, rows: 24 } });
  let items = [];
  const derived = await until(async () => {
    items = await inbox();
    const k = (a) => items.find((i) => i.ref === a.ref)?.kind;
    return k(b1) === "permission" && k(b2) === "question" && k(b3) === "auth" && k(b4) === "error" && !k(b5) && !k(b6) && k(agents[0]) === "done";
  }, 15000, 300);
  await sleep(1500);
  items = await inbox();
  const byRef = (a) => items.find((i) => i.ref === a.ref);
  const finRef = `${CORE_B}/${fin.address}`;
  const finState = (await coreB.call("terminal.get", { terminal: fin.address })).state;
  const agentsB = (await O.call("GET", `/api/v2/agents?machine=${MB}`)).json;
  const stubView = agentsB?.running?.find((t) => t.address === stub.address);
  const actionsOk = items.every((i) => i.actions.every((x) => ["open", "mark_seen", "approve", "deny"].includes(x)));
  metrics.inbox_derivation = { kinds: Object.fromEntries([b1, b2, b3, b4, b5, b6].map((a) => [a.name, byRef(a)?.kind ?? null])), b1_actions: byRef(b1)?.actions, b3_actions: byRef(b3)?.actions, done_actions: byRef(agents[0])?.actions, finished_state: finState, finished_listed: items.some((i) => i.ref === finRef), stub_running: !!stubView, stub_reported: stubView?.reported, stub_status: stubView?.status ?? null, stub_listed: items.some((i) => i.ref === `${CORE_B}/${stub.address}`), every_action_known: actionsOk };
  record("A2. inbox derivation: blocked with its kind (permission/question/auth), error, done with an unseen turn; no item for working, a seen done turn, a finished terminal or an unreported agent; Approve/Deny only for the adapter's kinds; never an Always",
    derived && JSON.stringify(byRef(b1)?.actions) === '["open","approve","deny"]' && JSON.stringify(byRef(b3)?.actions) === '["open"]' && JSON.stringify(byRef(agents[0])?.actions) === '["open","mark_seen"]'
      && finState !== "live" && !metrics.inbox_derivation.finished_listed && stubView && stubView.reported === false && stubView.status === null && !metrics.inbox_derivation.stub_listed && actionsOk,
    JSON.stringify(metrics.inbox_derivation));

  // ===== A3: Mark seen on the web clears desktop A's attention =====
  const a1 = agents[0], a2 = agents[1];
  const deskBefore = await deskStatus(a1.address);
  const it1 = await itemOf(a1);
  const t3 = Date.now();
  const seen3 = await O.call("POST", `/api/v2/inbox/${it1?.id}/seen`, {});
  let idleAt = null;
  await until(async () => { if ((await deskStatus(a1.address)) === "idle") { idleAt = Date.now(); return true; } return false; }, 5000, 20);
  const rec3 = await coreA.call("terminal.get", { terminal: a1.address });
  const gone3 = await until(async () => !(await itemOf(a1)), 3000, 50);
  metrics.web_mark_seen = { desktop_before: deskBefore, http: seen3.status, desktop_idle_ms: idleAt ? idleAt - t3 : null, core_label_seen: rec3?.labels?.["herdr.seen"] ?? null, turn: rec3?.turn, hub_item_gone: gone3 };
  record("A3. Mark seen on the web (POST /inbox/{id}/seen) clears desktop A's attention: herdr-app ls done -> idle, herdr.seen = turn on its core, the Hub's item is gone",
    deskBefore === "done" && seen3.status === 200 && idleAt !== null && rec3?.labels?.["herdr.seen"] === String(rec3?.turn) && gone3, JSON.stringify(metrics.web_mark_seen));

  // ===== A4: the desktop looks at an agent: its herdr.seen write clears the Hub's item =====
  const before4 = await itemOf(a2);
  const t4 = Date.now();
  await app.do("space.select", { id: a2.space });
  let goneAt = null;
  await until(async () => { if (!(await itemOf(a2))) { goneAt = Date.now(); return true; } return false; }, 6000, 50);
  let how = "space.select (window focused at start)";
  if (goneAt === null) {
    how = `space.select after a second xdotool windowfocus (${xfocus()})`;
    await app.do("space.select", { id: homeSpace }); await sleep(300); await app.do("space.select", { id: a2.space });
    await until(async () => { if (!(await itemOf(a2))) { goneAt = Date.now(); return true; } return false; }, 6000, 50);
  }
  const rec4 = await coreA.call("terminal.get", { terminal: a2.address });
  await app.do("space.select", { id: homeSpace });
  metrics.desktop_mark_seen = { hub_item_before: before4?.kind ?? null, how, hub_item_gone_ms: goneAt ? goneAt - t4 : null, core_label_seen: rec4?.labels?.["herdr.seen"] ?? null, turn: rec4?.turn, desktop_now: await deskStatus(a2.address) };
  record("A4. the desktop looks at a done agent (space.select): it writes herdr.seen = turn and the Hub's item is gone within 1 s (and the desktop shows it idle)",
    before4?.kind === "done" && goneAt !== null && goneAt - t4 <= 1000 && rec4?.labels?.["herdr.seen"] === String(rec4?.turn), JSON.stringify(metrics.desktop_mark_seen));

  // ===== A5/A6: the answer =====
  const ib1 = await itemOf(b1);
  const C1 = new Term(O, CORE_B, b1.address, { name: "C1" }); terms.push(C1);
  await C1.open();
  const C2 = new Term(O, CORE_B, b1.address, { name: "C2" }); terms.push(C2);
  await C2.open();
  await until(() => C2.mode === "observe", 3000);
  const ans = (item, client, action, over = {}) => O.call("POST", `/api/v2/inbox/${item?.id}/answer`, { op_id: opId(), issued_at: Date.now(), client_id: client, action, epoch: C1.epoch, turn: item?.turn, status_ms: item?.since, ...over });
  // Wait until the Hub's mirror shows C1's grant (the lease the connector wrote).
  await until(async () => (await O.call("GET", `/api/v2/terminals/${CORE_B}/${b1.address}`)).json?.lease?.epoch === C1.epoch, 5000, 50);
  const nonHolder = await ans(ib1, C2.clientId, "approve");
  const noStream = await ans(ib1, newClientId(), "approve");
  const old = await ans(ib1, C1.clientId, "approve", { issued_at: Date.now() - 20000 });
  const always = await ans(ib1, C1.clientId, "always");
  const wrongPrompt = await ans(ib1, C1.clientId, "approve", { status_ms: ib1?.since - 1 });
  await sleep(800);
  const keysBefore = keysOf(b1).length;
  record("A6. refused before anything reaches the agent: an observing tab (403 not_holder), a tab with no stream (403 not_holder), issued_at 20 s old (409 expired), action always (400), another status_ms (409 stale_prompt)",
    C1.mode === "control" && nonHolder.status === 403 && nonHolder.json?.error?.code === "not_holder" && noStream.status === 403 && noStream.json?.error?.code === "not_holder"
      && old.status === 409 && old.json?.error?.code === "expired" && always.status === 400 && wrongPrompt.status === 409 && wrongPrompt.json?.error?.code === "stale_prompt" && keysBefore === 0,
    JSON.stringify({ c1: C1.mode, c2: C2.mode, non_holder: [nonHolder.status, nonHolder.json?.error?.code], no_stream: [noStream.status, noStream.json?.error?.code], old: [old.status, old.json?.error?.code], always: always.status, wrong_prompt: [wrongPrompt.status, wrongPrompt.json?.error?.code], keys_at_agent: keysBefore }));
  // The holder answers.
  const op5 = opId();
  const body5 = { op_id: op5, issued_at: Date.now(), client_id: C1.clientId, action: "approve", epoch: C1.epoch, turn: ib1?.turn, status_ms: ib1?.since };
  const t5 = Date.now();
  const sent = await O.call("POST", `/api/v2/inbox/${ib1?.id}/answer`, body5);
  const got = await until(() => agentLog(b1).some((x) => x.t === "answer"), 5000, 20);
  const answeredMs = got ? agentLog(b1).find((x) => x.t === "answer").at - t5 : null;
  const replay = await O.call("POST", `/api/v2/inbox/${ib1?.id}/answer`, body5);
  const again = await ans(ib1, C1.clientId, "deny");
  await sleep(2000);
  const keys5 = keysOf(b1);
  const screen5 = (await coreB.call("terminal.read", { terminal: b1.address, lines: 30 })).text ?? "";
  metrics.answer = { http: [sent.status, sent.json], answer_to_agent_ms: answeredMs, replay: [replay.status, replay.json], another_op_id: [again.status, again.json?.error?.code], keys_at_agent: keys5.map((k) => k.hex), screen_answer: /ANSWER=y/.test(screen5) };
  record("A5. the holder's answer is delivered once: 200 {sent:true}, the agent reads exactly one key (y); the same op_id again gets the stored answer; another op_id for the same prompt is refused (409 stale_prompt)",
    sent.status === 200 && sent.json?.sent === true && keys5.length === 1 && keys5[0].hex === "79" && replay.status === 200 && replay.json?.sent === true && again.status === 409 && again.json?.error?.code === "stale_prompt" && /ANSWER=y/.test(screen5),
    JSON.stringify(metrics.answer));

  // stale_prompt: the agent asks again; the old item is gone, the new one is answered with Deny.
  tell(b1, "working,sleep:300,ask:question");
  let ib1b = null;
  await until(async () => { ib1b = await itemOf(b1); return ib1b && ib1b.id !== ib1?.id && ib1b.kind === "question"; }, 8000, 100);
  const staleOld = await ans(ib1, C1.clientId, "approve", { epoch: C1.epoch });
  const deny = await ans(ib1b, C1.clientId, "deny", { epoch: C1.epoch });
  await until(() => keysOf(b1).length >= 2, 4000, 20);
  await sleep(1000);
  const keys6 = keysOf(b1).map((k) => k.hex);
  record("A6. stale_prompt: after the agent asks again, an answer to the old prompt is refused (409 stale_prompt, nothing sent); Deny on the new prompt sends one n",
    staleOld.status === 409 && staleOld.json?.error?.code === "stale_prompt" && deny.status === 200 && JSON.stringify(keys6) === '["79","6e"]', JSON.stringify({ old: [staleOld.status, staleOld.json?.error?.code], deny: deny.status, keys: keys6 }));

  // ===== A8: answers off in the desktop's policy =====
  tell(b1, "ask:permission");
  let ib1c = null;
  await until(async () => { ib1c = await itemOf(b1); return ib1c && ib1c.id !== ib1b?.id && ib1c.actions.includes("approve"); }, 8000, 100);
  connector(DB, HOME_B, ["policy", "set", "capabilities.agent_answer=false"]);
  const offActions = await until(async () => JSON.stringify((await itemOf(b1))?.actions) === '["open"]', 8000, 100);
  const offAns = await ans(ib1c, C1.clientId, "approve");
  connector(DB, HOME_B, ["policy", "set", "capabilities.agent_answer=true"]);
  const onActions = await until(async () => (await itemOf(b1))?.actions?.includes("approve"), 8000, 100);
  await sleep(500);
  record("A8. answers off in desktop B's policy: Approve/Deny leave the item at once, an answer is refused (403 capability_disabled) and nothing is sent; back on, they return",
    offActions && offAns.status === 403 && offAns.json?.error?.code === "capability_disabled" && onActions && keysOf(b1).length === 2, JSON.stringify({ off_actions: offActions, answer: [offAns.status, offAns.json?.error?.code], on_actions: onActions, keys: keysOf(b1).length }));

  // ===== A7: an offline machine: 503, nothing stored or delivered later =====
  const stopB = connector(DB, HOME_B, ["stop"]);
  const offline = await until(async () => ((await O.call("GET", `/api/v2/machines/${MB}`)).json?.state ?? "") === "offline", 15000, 200);
  const op7 = opId(), op7b = opId();
  const off7 = await O.call("POST", `/api/v2/inbox/${ib1c?.id}/answer`, { op_id: op7, issued_at: Date.now(), client_id: C1.clientId, action: "approve", epoch: C1.epoch, turn: ib1c?.turn, status_ms: ib1c?.since });
  const offAnswerLater = await O.call("POST", `/api/v2/inbox/${ib1c?.id}/answer`, { op_id: op7b, issued_at: Date.now(), client_id: C1.clientId, action: "deny", epoch: C1.epoch, turn: ib1c?.turn, status_ms: ib1c?.since });
  const dbFile = `${hubInfo.data}/gateway.db`;
  const startB = connector(DB, HOME_B, ["ensure-running"]);
  const back = await until(() => connector(DB, HOME_B, ["status"]).json?.state === "online", 30000, 500);
  // Review S11 round 2: the link's end closed C1's socket (1011), so a queued or replayed answer
  // would have had no stream to go on. C1's client takes control again on a new stream, as its
  // tab would: an answer kept anywhere would now find the holder's own stream. Nothing may come.
  const C1b = new Term(O, CORE_B, b1.address, { name: "C1b", clientId: C1.clientId, mode: "take" }); terms.push(C1b);
  await C1b.open();
  const retaken = await until(() => C1b.mode === "control", 8000, 50);
  await sleep(4000);
  const sqlite = (q, ...args) => spawnSync("python3", ["-I", "-c", `import sqlite3,sys,json; c=sqlite3.connect('file:'+sys.argv[1]+'?mode=ro', uri=True); print(json.dumps([list(r) for r in c.execute(sys.argv[2], sys.argv[3:])]))`, dbFile, q, ...args], { encoding: "utf8" });
  const opRows = JSON.parse(String(sqlite("SELECT op_id FROM op_log WHERE op_id IN (?, ?)", op7, op7b).stdout || "null"));
  const hubSent = JSON.parse(String(sqlite("SELECT detail FROM audit WHERE event = 'answer_sent' AND (detail LIKE ? OR detail LIKE ?)", `${op7} %`, `${op7b} %`).stdout || "null"));
  const auditB7 = readFileSync(`${HOME_B}/connector/audit.jsonl`, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
  const connLines = auditB7.filter((l) => String(l.kind).startsWith("answer_") && [op7, op7b].includes(l.op_id)).length;
  const connAnyLine = auditB7.filter((l) => [op7, op7b].includes(l.op_id)).length;
  const stillAsks = (await itemOf(b1))?.id === ib1c?.id;
  metrics.offline = { stop: stopB.code, hub_offline: offline, http: [off7.status, off7.json?.error?.code], second_answer: [offAnswerLater.status, offAnswerLater.json?.error?.code], restart: startB.code, back_online: back,
    c1_control_again: [retaken, C1b.mode, C1b.epoch], waited_ms_after_control: 4000, op_log_rows: opRows, hub_answer_sent_rows: hubSent, connector_answer_lines: connLines, connector_lines_for_those_ops: connAnyLine, keys_after: keysOf(b1).length, item_still_waiting: stillAsks };
  record("A7. desktop B offline: both answers are 503 machine_offline; once the connector is back and C1's client holds control again on a new stream (4 s), the agent got no key, op_log has no row for either op_id, the Hub audit no answer_sent and B's connector audit no line for them (the prompt still waits)",
    offline && off7.status === 503 && off7.json?.error?.code === "machine_offline" && offAnswerLater.status === 503 && offAnswerLater.json?.error?.code === "machine_offline" && back && retaken
      && Array.isArray(opRows) && opRows.length === 0 && Array.isArray(hubSent) && hubSent.length === 0 && connLines === 0 && connAnyLine === 0 && keysOf(b1).length === 2 && stillAsks, JSON.stringify(metrics.offline));
  C1b.close();

  // ===== A9: the Hub core: no adapter; Mark seen through terminal.label =====
  const h = agentFiles("h1");
  const hr = JSON.parse(sandbox(["hc", RUN, "hub", "run", "--bg", "--json", "--name", "s11h1", "--", ...agentArgv(h)]).trim().split("\n").pop());
  const hubCore = JSON.parse(sandbox(["hc", RUN, "hub", "server", "status", "--json"]).trim().split("\n").pop())?.core?.id;
  const hAgent = { name: "h1", ref: `${hubCore}/${hr.address}`, ...h };
  tell(hAgent, "working,sleep:200,ask:permission");
  let ih = null;
  await until(async () => (ih = await itemOf(hAgent))?.kind === "permission", 10000, 200);
  const hAns = await O.call("POST", `/api/v2/inbox/${ih?.id}/answer`, { op_id: opId(), issued_at: Date.now(), client_id: newClientId(), action: "approve", epoch: 1, turn: ih?.turn, status_ms: ih?.since });
  // Answered in its terminal by the person (a tab in control types y), then done: Mark seen.
  const HT = new Term(O, hubCore, hr.address, { name: "HT" }); terms.push(HT);
  await HT.open();
  await until(() => HT.mode === "control", 5000);
  HT.sock.send(Buffer.from("y"));
  const hTyped = await until(() => agentLog(hAgent).some((x) => x.t === "answer"), 5000, 50);
  tell(hAgent, "working,sleep:200,done");
  let ihd = null;
  await until(async () => (ihd = await itemOf(hAgent))?.kind === "done", 10000, 200);
  const hSeen = await O.call("POST", `/api/v2/terminals/${hubCore}/${hr.address}/seen`, { turn: ihd?.turn });
  const hGone = await until(async () => !(await itemOf(hAgent)), 5000, 100);
  const hRec = JSON.parse(sandbox(["hc", RUN, "hub", "get", hr.address, "--json"]).trim().split("\n").pop());
  record("A9. the Hub core: no verified adapter (actions open only, answer 403 capability_disabled); Mark seen there writes herdr.seen = turn through terminal.label and clears the item",
    JSON.stringify(ih?.actions) === '["open"]' && hAns.status === 403 && hAns.json?.error?.code === "capability_disabled" && hTyped && hSeen.status === 200 && hGone && hRec?.labels?.["herdr.seen"] === String(hRec?.turn),
    JSON.stringify({ actions: ih?.actions, answer: [hAns.status, hAns.json?.error?.code], typed_in_terminal: hTyped, seen: hSeen.status, gone: hGone, label: hRec?.labels?.["herdr.seen"], turn: hRec?.turn }));

  // ===== A10: agents.detect on both desktops and the Hub =====
  const registry = Object.entries(JSON.parse(readFileSync(`${ROOT}/defaults/programs.json`, "utf8")).programs).filter(([, p]) => Array.isArray(p.run) && p.run.length).map(([id]) => id).sort();
  const det = {};
  for (const [k, m] of [["A", MA], ["B", MB], ["hub", MH]]) {
    const r = await O.call("GET", `/api/v2/agents?machine=${m}`);
    det[k] = { status: r.status, ids: Object.keys(r.json?.installed ?? {}).sort(), values: [...new Set(Object.values(r.json?.installed ?? {}).map(String))], running: (r.json?.running ?? []).length };
  }
  record("A10. GET /api/v2/agents answers every registry agent for both desktops (agents.detect, login shell) and the Hub core (its shell check), with the running agents",
    ["A", "B", "hub"].every((k) => det[k].status === 200 && JSON.stringify(det[k].ids) === JSON.stringify(registry)) && det.A.running >= 10 && det.B.running >= 10, JSON.stringify(det));

  // ===== A12: TM-25 agent starts refused and audited on both routes =====
  // Desktop B allows starts for this leg (the refusals must come from the agent checks, not the
  // capability); which registry agent B's login shell does not find is read from A10's answer.
  const startOn = connector(DB, HOME_B, ["policy", "set", "capabilities.start=true"]);
  // The connector reports its new policy to the Hub once it applies it.
  const startAllowed = await until(async () => (await O.call("GET", `/api/v2/machines/${MB}`)).json?.capabilities?.start === true, 10000, 200);
  const absent = Object.entries((await O.call("GET", `/api/v2/agents?machine=${MB}`)).json?.installed ?? {}).find(([, v]) => v === false)?.[0] ?? null;
  const startAs = async (mid, agent, task) => {
    const b = { op_id: opId(), issued_at: Date.now(), client_id: newClientId(), kind: "agent", agent_id: agent, cols: 80, rows: 24, place: { none: {} } };
    if (task) b.task = task;
    const r = await O.call("POST", `/api/v2/machines/${mid}/terminals`, b);
    return { status: r.status, code: r.json?.error?.code ?? null, op: b.op_id };
  };
  const TASK_FLAG = "--dangerously-skip-permissions";
  // A one-word task (it could be one of the CLI's own commands, `claude update`); unique, so the
  // audit check below can look for it.
  const ONE_WORD = `s11word${crock(6)}`;
  const viaB = {
    unknown: await startAs(MB, "no-such-agent"),
    not_installed: absent ? await startAs(MB, absent) : null,
    task_flag: await startAs(MB, "claude", TASK_FLAG),
    one_word: await startAs(MB, "claude", ONE_WORD),
  };
  const viaHub = {
    unknown: await startAs(MH, "no-such-agent"),
    task_flag: await startAs(MH, "claude", TASK_FLAG),
    one_word: await startAs(MH, "claude", ONE_WORD),
  };
  connector(DB, HOME_B, ["policy", "set", "capabilities.start=false"]);
  const startedOnB = [];
  for (const v of Object.values(viaB).filter(Boolean)) if ((await coreB.call("terminal.list", { labels: { "rea.op": v.op } })).terminals?.length) startedOnB.push(v.op);
  const auditB = readFileSync(`${HOME_B}/connector/audit.jsonl`, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
  const connAudited = (v, why) => auditB.some((l) => l.kind === "op_refused" && l.result === "invalid" && l.op_id === v.op && l.detail === `terminal.start agent: ${why}`);
  const hubRows = spawnSync("python3", ["-I", "-c", "import sqlite3,sys,json; c=sqlite3.connect('file:'+sys.argv[1]+'?mode=ro', uri=True); print(json.dumps([r[0] for r in c.execute(\"SELECT detail FROM audit WHERE event='terminal_start_refused'\")]))", `${hubInfo.data}/gateway.db`], { encoding: "utf8" });
  const hubAudit = JSON.parse(String(hubRows.stdout || "[]"));
  const hubAudited = (v, why) => hubAudit.some((d) => d.startsWith(`${v.op} `) && d.endsWith(` ${why}`));
  const hubTerms = (await O.call("GET", `/api/v2/terminals?machine=${MH}`)).json ?? [];
  const startedOnHub = Object.values(viaHub).filter((v) => hubTerms.some((t) => t.labels?.["rea.op"] === v.op)).map((v) => v.op);
  const refused = (v) => v && v.status === 422 && v.code === "invalid";
  const leaked = [...auditB.map((l) => JSON.stringify(l)), ...hubAudit].some((x) => x.includes(TASK_FLAG) || x.includes(ONE_WORD));
  metrics.tm25 = {
    connector_route: Object.fromEntries(Object.entries(viaB).map(([k, v]) => [k, v && [v.status, v.code]])), not_installed_agent: absent,
    hub_core_route: Object.fromEntries(Object.entries(viaHub).map(([k, v]) => [k, [v.status, v.code]])),
    connector_audit: { unknown: connAudited(viaB.unknown, "unknown agent"), not_installed: viaB.not_installed ? connAudited(viaB.not_installed, "not installed") : null, one_word: connAudited(viaB.one_word, "one-word task") },
    hub_audit: { b_task_flag: hubAudited(viaB.task_flag, "task flag"), unknown: hubAudited(viaHub.unknown, "unknown agent"), task_flag: hubAudited(viaHub.task_flag, "task flag"), one_word: hubAudited(viaHub.one_word, "one-word task") },
    start_allowed_on_b: [startOn.code, startAllowed], started_on_b: startedOnB.length, started_on_hub: startedOnHub.length, task_text_in_audit: leaked,
    hub_core_not_installed: "not checked on a Hub-owned machine (the agent starts inside that machine's login shell; one that is not installed launches nothing): open-items row 23",
  };
  if (!absent) notRun.push("A12 not-installed leg: every registry agent was found by desktop B's login shell on this host, so no not-installed agent could be named");
  record("A12. TM-25: through desktop B's connector an unknown agent, a registry agent its login shell does not find, the task --dangerously-skip-permissions and a one-word task, and on the Hub core an unknown agent, the task flag and a one-word task are each refused (422 invalid), nothing starts, and every refusal is audited (connector audit.jsonl / Hub audit table) without the task text",
    startAllowed && Object.values(viaB).filter(Boolean).every(refused) && Object.values(viaHub).every(refused) && startedOnB.length === 0 && startedOnHub.length === 0
      && Object.values(metrics.tm25.connector_audit).every((x) => x !== false) && Object.values(metrics.tm25.hub_audit).every(Boolean) && !leaked,
    JSON.stringify(metrics.tm25));

  notRun.push("A11. a real Claude Code status check: not run (Claude Code needs a signed-in account and the network; the sandbox gives it neither)");
} catch (e) {
  record("run", false, e?.stack ?? String(e));
} finally {
  const teardown = [];
  const step = (name, f) => { try { const r = f(); teardown.push({ step: name, exit: r?.status ?? 0 }); } catch (e) { teardown.push({ step: name, error: String(e).slice(0, 160) }); } };
  for (const t of terms) t.close();
  S?.close();
  coreA?.close(); coreB?.close();
  if (pairedA) step("connector A stop", () => asDevice(DA, [CONN, "--home", HOME_A, "stop", "--json"]));
  if (pairedB) step("connector B stop", () => asDevice(DB, [CONN, "--home", HOME_B, "stop", "--json"]));
  if (guiStarted) step("desktop stop", () => asDevice(DA, ["env", `APP=${APP}`, "bash", `${ROOT}/scripts/m06-gui.sh`, "stop", GUI]));
  step("hub stop", () => spawnSync("bash", [SBX, "hub-stop", RUN], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 }));
  for (const d of [DA, DB]) step(`core stop ${d}`, () => spawnSync("bash", [SBX, "core-stop", RUN, d], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 }));
  step("destroy", () => spawnSync("bash", [SBX, "destroy", RUN], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 }));
  step("gui folder removed", () => rmSync(GUI_DIR, { recursive: true, force: true }));
  step("sandbox files removed", () => { for (const d of [APPDIR, dirname(GW), USERHOME, WORK]) rmSync(d, { recursive: true, force: true }); });
  try { host.after = JSON.parse(sandbox(["snapshot"])); } catch (e) { host.after = { error: String(e) }; }
  const left = spawnSync("bash", ["-c", `pgrep -af 'rea-m08-${RUN}-|${SB_ROOT}/|Xvfb :${display}' | grep -v pgrep || true`], { encoding: "utf8" }).stdout.trim();
  host.identical = host.before !== undefined && JSON.stringify(host.before) === JSON.stringify(host.after);
  const strictOf = (x) => JSON.stringify({ strict: x?.strict, runtime: x?.person_core_runtime, state: x?.person_core_state });
  host.strict_identical = host.before !== undefined && strictOf(host.before) === strictOf(host.after);
  host.leftover_processes = left ? redact(left).split("\n").length : 0;
  const passed = results.filter((x) => x.result === "PASS").length, failed = results.length - passed;
  const doc = {
    slice: "S11", suite: "scripts/m08/s11-agents-e2e.mjs", label: "newly executed", run_id: RUN_ID, started, finished: stamp(),
    command: `M08_SANDBOX_ROOT=<repo>/.tools/m08/s11 node scripts/m08/s11-agents-e2e.mjs ${port} ${display} <out>`,
    desktop: "<repo>/target/linux/x86_64-unknown-linux-gnu/release/herdr-app (copied into the sandbox)",
    connector: "<repo>/connector built with --features test-adapters (copied into the sandbox; release builds hold no adapter)",
    gateway: "<repo>/gateway/target/debug/herdr-rea-gateway",
    topology: "desktop A = real window + connector + core; desktop B = connector + core without a window (one GUI at a time on this host); the Hub core",
    shells: "connectors and the desktop: throwaway HOME, SHELL=/bin/bash; the Hub and its core: SHELL=<repo>/scripts/m08/neutral-shell.sh (no profile or rc file)",
    platform: "Linux (Xvfb sandbox); no Windows hardware",
    passed, failed, results, metrics, not_run: notRun,
    teardown, host_snapshot_identical: host.identical, person_core_sockets_and_state_unchanged: host.strict_identical, host_snapshot_diff: host.identical ? null : redact(JSON.stringify({ before: host.before, after: host.after })).slice(0, 2000), leftover_processes: host.leftover_processes,
  };
  writeFileSync(out, JSON.stringify(doc, null, 1));
  console.log(`${passed} passed, ${failed} failed; teardown ${JSON.stringify(teardown)}; host snapshot identical: ${host.identical} (person's core: ${host.strict_identical}); leftover processes: ${host.leftover_processes}`);
  process.exit(failed ? 1 : 0);
}
