#!/usr/bin/env node
// HERDR REA M08 S17: the desktop connector end to end, the same checks on Linux and on Windows.
//
// A real Hub (herdr-rea-gateway), the real connector binary and the real herdr-core 0.1.22
// (hc / hc.exe). Each desktop "device" has its own app home and core session rea-m08-<run>-<dev>.
//
//   flow       owner setup, connectors on, a pairing window, `pair`, approval, online, review; a
//              marker terminal on the device core attached through the Hub (pid and marker);
//              observer input dropped; take control; a space made and renamed through the Hub's
//              workspace ops and read back with doc.get on the device core; revocation (link cut,
//              credential deleted) while the terminal's process stays alive.
//   survival   the daemon started by `ensure-running` from a launcher outlives the launcher, killed
//              with its process tree (Linux: its process group); `stop` only detaches.
//   job        Windows only: the launcher runs in a kill-on-close Job object
//              (scripts/ci/job-survival.ps1); the daemon breaks away (CREATE_BREAKAWAY_FROM_JOB)
//              and survives the job's end while a control process in the job is ended.
//   autostart  `autostart enable/status/disable` for the (non-default) device home: a systemd user
//              unit or XDG autostart file under the device's XDG_CONFIG_HOME, or the HKCU Run value.
//
//   node scripts/ci/connector-harness.mjs --port <port> --hub-bin <gateway> --connector-bin <connector>
//     --environment "<label>" [--run <name>] [--key-store file|os] [--out <results.json>]
//     [--logs <dir>] [--phases flow,survival,job,autostart] [--require-take] [--watchdog-minutes <n>]
//     ( --sandbox | --root <dir> --hc <hc> )
//
// Linux runs use --sandbox: devices, cores and the Hub come from scripts/m08-sandbox.sh
// (M08_SANDBOX_ROOT set; isolated XDG_RUNTIME_DIR, socket checks, destroy at the end). Windows
// (GitHub-hosted runner) runs use --root and --hc: the harness gives every device its own folder,
// app home and session itself. --self allows that mode on Linux too.
//
// Results: PASS, FAIL, PENDING (a step this build does not implement yet, named with its slice),
// KNOWN (an open issue that is reported with its owner, not hidden), SKIP (not possible here,
// explained) or INFO (an observation). Exit code 1 when anything FAILs.
// Every exit stops what the run started: the watchdog (default 20 minutes), an uncaught exception
// and an unhandled rejection record a FAIL, run the cleanup once (bounded) and then exit 1.
// Output and copied logs never hold keys, tokens, cookies or pairing codes: key-shaped strings
// are redacted, the setup token is never logged (REA_GW_LOG_SETUP_TOKEN=0), the repository path
// reads <repo> and the home folder ~.
import { execFileSync, spawn } from "node:child_process";
import { randomBytes } from "node:crypto";
import fs from "node:fs";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";

const REPO = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const WIN = process.platform === "win32";
const PW = "correct horse battery staple";
const SBX = path.join(REPO, "scripts", "m08-sandbox.sh");

// ---- options ---------------------------------------------------------------------------------------
function usage(why) {
  console.error(`connector-harness: ${why}\nusage: see the header of scripts/ci/connector-harness.mjs`);
  process.exit(2);
}
const opt = { run: "ci", phases: "flow,survival,job,autostart", keyStore: WIN ? "os" : "file" };
{
  const argv = process.argv.slice(2);
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    const val = () => (i + 1 < argv.length ? argv[++i] : usage(`${a} needs a value`));
    switch (a) {
      case "--root": opt.root = val(); break;
      case "--run": opt.run = val(); break;
      case "--port": opt.port = Number(val()); break;
      case "--hub-bin": opt.hubBin = val(); break;
      case "--connector-bin": opt.connBin = val(); break;
      case "--hc": opt.hc = val(); break;
      case "--key-store": opt.keyStore = val(); break;
      case "--environment": opt.environment = val(); break;
      case "--out": opt.out = val(); break;
      case "--logs": opt.logs = val(); break;
      case "--phases": opt.phases = val(); break;
      case "--require-take": opt.requireTake = true; break;
      case "--watchdog-minutes": opt.watchdogMinutes = Number(val()); break;
      case "--sandbox": opt.sandbox = true; break;
      case "--self": opt.self = true; break;
      default: usage(`unknown argument ${a}`);
    }
  }
}
if (!/^[a-z0-9]{1,8}$/.test(opt.run)) usage("--run is 1-8 of a-z 0-9");
if (!Number.isInteger(opt.port) || opt.port < 1024 || opt.port > 65535) usage("--port 1024-65535");
if (!opt.environment || opt.environment.length > 80 || /user\s*pc/i.test(opt.environment)) usage("--environment names where this runs (for example 'GitHub-hosted Windows runner')");
if (!["file", "os"].includes(opt.keyStore)) usage("--key-store file|os");
opt.watchdogMinutes ??= 20;
if (!Number.isFinite(opt.watchdogMinutes) || opt.watchdogMinutes < 0.05 || opt.watchdogMinutes > 120) usage("--watchdog-minutes 0.05-120");
const PHASES = new Set(opt.phases.split(",").map((s) => s.trim()).filter(Boolean));
for (const p of PHASES) if (!["flow", "survival", "job", "autostart"].includes(p)) usage(`unknown phase ${p}`);
if (WIN && opt.sandbox) usage("--sandbox is Linux only");
if (!WIN && !opt.sandbox && !opt.self) usage("on Linux use --sandbox (scripts/m08-sandbox.sh), or --self on a disposable CI runner");
if (opt.sandbox && !process.env.M08_SANDBOX_ROOT) usage("--sandbox needs M08_SANDBOX_ROOT");
if (!opt.sandbox && (!opt.root || !opt.hc)) usage("--root and --hc are required without --sandbox");
for (const k of ["hubBin", "connBin"]) {
  if (!opt[k] || !fs.existsSync(opt[k])) usage(`--${k === "hubBin" ? "hub-bin" : "connector-bin"} does not exist`);
  opt[k] = path.resolve(opt[k]);
}
if (!opt.sandbox) {
  if (!fs.existsSync(opt.hc)) usage("--hc does not exist");
  opt.hc = path.resolve(opt.hc);
  opt.root = path.resolve(opt.root);
  if (opt.root === path.parse(opt.root).root || opt.root === path.resolve(os.homedir())) usage("--root must be a folder of its own");
  if (fs.existsSync(opt.root) && fs.readdirSync(opt.root).length) usage("--root must be empty or not exist");
  fs.mkdirSync(opt.root, { recursive: true });
}

// ---- results ---------------------------------------------------------------------------------------
const results = [];
const metrics = {};
const observed = {};
const HOME_DIR = os.homedir();
const redact = (s) => {
  let t = String(s)
    .replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{86}(?![A-Za-z0-9_-])/g, "<b64u-sig>")
    .replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{43}(?![A-Za-z0-9_-])/g, "<b64u-key>")
    .replace(/(rea_session|__Host-rea_session)=[^;\s"]+/g, "$1=<cookie>");
  // The connector prints paths under the home folder as `~/...` (paths.rs display_path).
  const repoTilde = REPO.startsWith(HOME_DIR + path.sep) ? "~" + REPO.slice(HOME_DIR.length).replaceAll("\\", "/") : null;
  for (const [from, to] of [[REPO, "<repo>"], [REPO.replaceAll("\\", "\\\\"), "<repo>"], [repoTilde, "<repo>"], [HOME_DIR, "~"], [HOME_DIR.replaceAll("\\", "\\\\"), "~"]]) {
    if (from && from.length > 3) t = t.split(from).join(to);
  }
  return t;
};
function record(check, result, detail = "") {
  const d = redact(detail).slice(0, 500);
  results.push({ check, result, detail: d });
  console.log(`${result.padEnd(7)} ${check}${d ? ": " + d.slice(0, 240) : ""}`);
}
const check = (name, ok, detail = "") => record(name, ok ? "PASS" : "FAIL", detail);
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (pred, ms = 5000, step = 100) => {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    if (await pred()) return true;
    await sleep(step);
  }
  return !!(await pred());
};
const CROCK = "0123456789abcdefghjkmnpqrstvwxyz";
const crock = (n) => Array.from(randomBytes(n), (b) => CROCK[b & 31]).join("");
const clientId = () => "cl_" + crock(26);
const opId = () => "op_" + crock(26);
const hex = (n) => randomBytes(n).toString("hex");
const pidAlive = (pid) => {
  if (!Number.isInteger(pid) || pid <= 0) return false;
  try {
    process.kill(pid, 0);
    return true;
  } catch (e) {
    return e.code === "EPERM";
  }
};
const readJson = (p) => {
  try {
    return JSON.parse(fs.readFileSync(p, "utf8"));
  } catch {
    return null;
  }
};
// Paths as the device sees them: Windows compares case-insensitively and without \\?\.
const samePath = (a, b) => {
  const n = (p) => String(p ?? "").replace(/^\\\\\?\\/, "").replace(/[\\/]+$/, "");
  return WIN ? n(a).toLowerCase() === n(b).toLowerCase() : n(a) === n(b);
};

// ---- processes -------------------------------------------------------------------------------------
/** Runs a program to its exit: {code, out, err, ms, closedLate}. `closedLate` is true when its
 *  stdout stayed open after it exited (a process it started inherited the pipe), which would make
 *  a caller that reads to the end wait; the harness then stops reading after 2 s. */
function runProgram(file, args, { env, cwd, timeoutMs = 25000 } = {}) {
  return new Promise((resolve) => {
    const t0 = Date.now();
    let out = "", err = "", exited = null, settled = false, closedLate = false;
    const child = spawn(file, args, { env, cwd, stdio: ["ignore", "pipe", "pipe"], windowsHide: true });
    child.stdout.on("data", (b) => (out += b));
    child.stderr.on("data", (b) => (err += b));
    const finish = () => {
      if (settled) return;
      settled = true;
      clearTimeout(kill);
      child.stdout.destroy();
      child.stderr.destroy();
      resolve({ code: exited ?? -1, out, err, ms: Date.now() - t0, closedLate });
    };
    const kill = setTimeout(() => {
      try {
        child.kill();
      } catch {}
      err += `\n[harness] timed out after ${timeoutMs} ms`;
      finish();
    }, timeoutMs);
    child.on("error", (e) => {
      err += String(e);
      finish();
    });
    child.on("exit", (code) => {
      exited = code;
      setTimeout(() => {
        if (!settled) closedLate = true;
        finish();
      }, 2000);
    });
    child.on("close", () => finish());
  });
}
const lastJson = (text) => {
  for (const line of String(text).trim().split(/\r?\n/).reverse()) {
    try {
      return JSON.parse(line);
    } catch {}
  }
  return null;
};

// ---- devices -------------------------------------------------------------------------------------
const SCRUB = ["DBUS_SESSION_BUS_ADDRESS", "DISPLAY", "WAYLAND_DISPLAY", "XAUTHORITY", "SSH_AUTH_SOCK", "GNOME_KEYRING_CONTROL"];
const SCRUB_PREFIXES = ["HC_", "CLAUDE", "CODEX_"];
function sandbox(args, extra = {}) {
  return execFileSync("bash", [SBX, ...args], { cwd: REPO, env: { ...process.env, ...extra }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 120000 });
}
function guardSession(session) {
  if (!/^rea-m08-[a-z0-9]+-[a-z0-9]+$/.test(session ?? "") || ["default", "herdr-rea", "herdr-rea-web"].includes(session)) throw new Error(`refusing core session ${session}`);
}
const devices = {};
function device(dev) {
  if (devices[dev]) return devices[dev];
  let d;
  if (opt.sandbox) {
    const j = JSON.parse(sandbox(["env", opt.run, dev, "--json"]));
    const env = { ...process.env };
    for (const k of Object.keys(env)) if (j.unset.includes(k) || j.unset_prefixes.some((p) => k.startsWith(p))) delete env[k];
    Object.assign(env, j.env);
    d = { dev, env, hc: j.hc, home: j.env.HERDR_APP_HOME, session: j.env.HC_SESSION, dir: j.env.M08_DEVICE_DIR };
  } else {
    const dir = path.join(opt.root, dev);
    for (const sub of ["home", "config", "data", "state", "cache", "ws"]) fs.mkdirSync(path.join(dir, sub), { recursive: true });
    const session = `rea-m08-${opt.run}-${dev}`;
    const env = { ...process.env };
    for (const k of Object.keys(env)) if (SCRUB.includes(k.toUpperCase()) || SCRUB_PREFIXES.some((p) => k.toUpperCase().startsWith(p))) delete env[k];
    Object.assign(env, {
      HC_SESSION: session,
      HERDR_APP_HOME: path.join(dir, "home"),
      XDG_CONFIG_HOME: path.join(dir, "config"),
      XDG_DATA_HOME: path.join(dir, "data"),
      XDG_STATE_HOME: path.join(dir, "state"),
      XDG_CACHE_HOME: path.join(dir, "cache"),
    });
    if (!WIN) {
      // The device folder is its private runtime folder (the core's socket lives there).
      fs.chmodSync(dir, 0o700);
      env.XDG_RUNTIME_DIR = dir;
      const budget = dir.length + 12 + session.length + 24;
      if (budget > 107) throw new Error(`socket path would be ${budget} bytes: shorten --root or --run`);
    }
    d = { dev, env, hc: opt.hc, home: env.HERDR_APP_HOME, session, dir };
  }
  guardSession(d.session);
  d.ws = path.join(d.dir, "ws");
  fs.mkdirSync(d.ws, { recursive: true });
  devices[dev] = d;
  return d;
}
async function coreStart(d) {
  if (opt.sandbox) return sandbox(["core-start", opt.run, d.dev]);
  const r = await runProgram(d.hc, ["server", "start", "--json"], { env: d.env, cwd: d.dir, timeoutMs: 30000 });
  if (r.code !== 0) throw new Error(`hc server start (${d.dev}): ${r.code} ${r.err}`);
  return r.out;
}
async function coreStop(d) {
  return runProgram(d.hc, ["server", "stop", "--json"], { env: d.env, cwd: d.dir, timeoutMs: 30000 });
}
/** One connector command as device `d`, with --json: {code, json, ms, closedLate}. */
async function connector(d, args, timeoutMs = 25000) {
  const r = await runProgram(opt.connBin, ["--home", d.home, "--session", d.session, "--hc", d.hc, ...args, "--json"], { env: d.env, cwd: d.dir, timeoutMs });
  return { code: r.code, json: lastJson(r.out), ms: r.ms, closedLate: r.closedLate, err: r.err };
}
const connStatus = async (d) => (await connector(d, ["status"])).json;
const connFile = (d, name) => path.join(d.home, "connector", name);

/** The device's own `hc connect`, framed (reads the authority, not the Hub). */
class CoreClient {
  static async open(d) {
    guardSession(d.env.HC_SESSION);
    const c = new CoreClient();
    c.buf = Buffer.alloc(0);
    c.pending = new Map();
    c.nextId = 1;
    c.hello = null;
    c.proc = spawn(d.hc, ["connect"], { env: d.env, cwd: d.dir, stdio: ["pipe", "pipe", "ignore"], windowsHide: true });
    c.proc.stdin.on("error", () => {});
    await new Promise((res, rej) => {
      const t = setTimeout(() => rej(new Error(`no hello from hc connect (${d.dev})`)), 20000);
      c.proc.on("error", (e) => rej(e));
      c.proc.stdout.on("data", (chunk) => {
        c.buf = Buffer.concat([c.buf, chunk]);
        if (!c.hello) {
          const nl = c.buf.indexOf(10);
          if (nl < 0) return;
          let hello;
          try {
            hello = JSON.parse(c.buf.subarray(0, nl).toString());
          } catch {
            clearTimeout(t);
            c.close();
            return rej(new Error(`hc connect (${d.dev}) answered a hello that is not JSON`));
          }
          c.hello = hello?.result ?? {};
          c.buf = c.buf.subarray(nl + 1);
          clearTimeout(t);
          res();
        }
        while (c.buf.length >= 9) {
          const ch = c.buf.readUInt32LE(0), len = c.buf.readUInt32LE(5);
          if (c.buf.length < 9 + len) break;
          const payload = c.buf.subarray(9, 9 + len);
          c.buf = c.buf.subarray(9 + len);
          if (ch !== 0) continue;
          let msg;
          try {
            msg = JSON.parse(payload.toString());
          } catch {
            console.error(`hc connect (${d.dev}): a frame that is not JSON was skipped (${payload.length} bytes)`);
            continue;
          }
          const w = c.pending.get(msg.id);
          if (w) {
            c.pending.delete(msg.id);
            msg.error ? w.rej(new Error(JSON.stringify(msg.error))) : w.res(msg.result);
          }
        }
      });
      c.proc.stdin.write(JSON.stringify({ jsonrpc: "2.0", id: 0, method: "hello", params: { framed: true } }) + "\n");
    });
    return c;
  }
  call(method, params = {}) {
    const id = this.nextId++;
    const body = Buffer.from(JSON.stringify({ jsonrpc: "2.0", id, method, params }));
    const h = Buffer.alloc(9);
    h.writeUInt32LE(0, 0);
    h[4] = 0;
    h.writeUInt32LE(body.length, 5);
    return new Promise((res, rej) => {
      this.pending.set(id, { res, rej });
      this.proc.stdin.write(Buffer.concat([h, body]));
      setTimeout(() => rej(new Error(`${method}: no reply`)), 15000);
    });
  }
  close() {
    try {
      this.proc.stdout.destroy();
      this.proc.kill();
    } catch {}
  }
}

// ---- the Hub -------------------------------------------------------------------------------------------
let hub = null;
async function hubStart() {
  const extra = { REA_HUB_CONNECTORS: "1", REA_HUB_NAME: "S17 CI Hub", REA_GW_LOG_SETUP_TOKEN: "0", REA_GW_COOKIE_SECURE: "0" };
  if (opt.sandbox) {
    const info = JSON.parse(sandbox(["hub-start", opt.run, String(opt.port)], { ...extra, REA_GW_BIN: opt.hubBin }).trim().split("\n").pop());
    return { url: info.hub, tokenFile: info.setup_token_file, log: info.log };
  }
  const d = device("hub");
  const data = path.join(d.dir, "hubdata");
  fs.mkdirSync(data, { recursive: true });
  const log = path.join(d.dir, "gateway.log");
  const fd = fs.openSync(log, "a");
  const env = { ...d.env, ...extra, REA_GW_BIND: `127.0.0.1:${opt.port}`, REA_GW_DATA: data, REA_GW_HC: d.hc, REA_GW_CORE_SESSION: d.session, REA_GW_LOG: "info" };
  delete env.REA_GW_ROOTS;
  const proc = spawn(opt.hubBin, [], { env, cwd: d.dir, stdio: ["ignore", fd, fd], windowsHide: true });
  fs.closeSync(fd);
  const url = `http://127.0.0.1:${opt.port}`;
  const up = await until(async () => {
    try {
      return (await fetch(url + "/api/v1/health")).ok;
    } catch {
      return false;
    }
  }, 60000, 250);
  if (!up) throw new Error("the Hub did not answer /api/v1/health in 60 s");
  return { url, tokenFile: path.join(data, "setup-token"), log, proc };
}
async function hubStop() {
  if (!hub) return;
  if (opt.sandbox) {
    try {
      sandbox(["hub-stop", opt.run]);
    } catch {}
    return;
  }
  if (hub.proc && hub.proc.exitCode === null) {
    if (WIN) await runProgram("taskkill", ["/PID", String(hub.proc.pid), "/T", "/F"], { timeoutMs: 15000 });
    else hub.proc.kill("SIGTERM");
    await until(() => hub.proc.exitCode !== null || hub.proc.signalCode !== null, 8000);
  }
  await coreStop(device("hub"));
}

// ---- the owner's HTTP and WebSocket clients ---------------------------------------------------------------
function client(base) {
  const origin = new URL(base).origin;
  const c = { base, origin, cookie: "", csrf: "" };
  c.call = async (method, p, body, { cookie = c.cookie, csrf = c.csrf } = {}) => {
    const h = { origin };
    if (body !== undefined) h["content-type"] = "application/json";
    if (cookie) h.cookie = cookie;
    if (csrf) h["x-csrf-token"] = csrf;
    const r = await fetch(base + p, { method, headers: h, body: body === undefined ? undefined : JSON.stringify(body) });
    let json = null;
    try {
      json = await r.json();
    } catch {}
    return { status: r.status, json, headers: r.headers };
  };
  c.login = async () => {
    const r = await c.call("POST", "/api/v1/auth/login", { username: "owner", password: PW }, { cookie: "", csrf: "" });
    c.cookie = (r.headers.get("set-cookie") || "").split(";")[0];
    c.csrf = r.json?.csrf;
    return r.status;
  };
  c.reauth = async () => (await c.call("POST", "/api/v2/auth/reauth", { password: PW })).status;
  return c;
}
/** A browser terminal socket (rea-terminal.v2): output text, control messages, close code. */
function termSocket(c, url) {
  const sock = new WebSocket(c.base.replace(/^http/, "ws") + url, { protocols: ["rea-terminal.v2"], headers: { origin: c.origin, cookie: c.cookie } });
  sock.binaryType = "arraybuffer";
  const t = { sock, text: "", control: [], closed: null, closedAt: null };
  const dec = new TextDecoder();
  sock.onmessage = (e) => {
    if (typeof e.data === "string") {
      try {
        t.control.push(JSON.parse(e.data));
      } catch {}
    } else {
      t.text += dec.decode(e.data, { stream: true });
      if (t.text.length > 400000) t.text = t.text.slice(-200000);
    }
  };
  sock.onclose = (e) => {
    t.closed = e.code;
    t.closedAt = Date.now();
  };
  sock.onerror = () => {};
  t.open = new Promise((res) => {
    sock.onopen = () => res(true);
    setTimeout(() => res(false), 10000);
  });
  t.hello = () => t.control.find((m) => m.type === "hello");
  t.until = (pred, ms = 10000) => until(() => pred(t), ms);
  t.type = (s) => sock.send(new TextEncoder().encode(s));
  t.close = () => {
    try {
      sock.close();
    } catch {}
  };
  return t;
}
const marks = (text) => [...String(text).matchAll(/S17MARK-(\d+)/g)].map((m) => Number(m[1]));
const maxMark = (text) => Math.max(0, ...marks(text));

// A marker program for the device's PTY: counts every 300 ms and echoes what it reads.
const MARKER_JS = "let i=0;setInterval(function(){i++;process.stdout.write('S17MARK-'+i+'\\r\\n')},300);process.stdin.on('data',function(d){process.stdout.write('S17IN:'+String(d).trim()+'\\r\\n')})";

// ---- shared steps ---------------------------------------------------------------------------------------
let A = null, hubId = null;
const cores = {};
const sockets = [];

async function credmanTargets() {
  if (!WIN) return [];
  const r = await runProgram("cmdkey", ["/list"], { timeoutMs: 15000 });
  return r.out.split(/\r?\n/).filter((l) => l.includes(`herdr-rea-connector/${hubId}/`)).map((l) => l.trim());
}
async function keyStored(d) {
  if (opt.keyStore === "file") {
    const k = readJson(connFile(d, "device.key"));
    return !!k?.slots?.current;
  }
  if (WIN) return (await credmanTargets()).some((l) => l.endsWith("/current"));
  return null; // Linux Secret Service: not checked here
}
/** Whether device `d` holds no key any more (null: not checkable here). Device a is revoked
 *  before device b pairs, so no Credential Manager item of this Hub may be left at that point. */
async function keyGone(d) {
  if (opt.keyStore === "file") {
    const k = readJson(connFile(d, "device.key"));
    return !k || !Object.keys(k.slots ?? {}).length;
  }
  if (WIN) return (await credmanTargets()).length === 0;
  return null;
}

/** Pairs device `d` with the Hub through the real connector; returns {device_id, machine_id, ok}. */
async function pairDevice(d, name) {
  await A.reauth();
  const win = await A.call("POST", "/api/v2/pairing/windows");
  const code = win.json?.code ?? "";
  const args = ["pair", "--hub", hub.url, "--code", code, "--name", name, "--allow-insecure-loopback"];
  if (opt.keyStore === "file") args.push("--key-store", "file");
  const p = await connector(d, args);
  check(`${d.dev}: a pairing window opens and the connector sends a signed request (pair)`, win.status === 201 && /^[A-Za-z0-9]/.test(code) && p.code === 0 && !!p.json?.request_id,
    `window ${win.status}; pair exit ${p.code} in ${p.ms} ms; ${JSON.stringify(p.json ?? p.err).slice(0, 160)}`);
  check(`${d.dev}: pair returns within 15 s and closes its output (the daemon it starts holds no inherited pipe)`, p.ms <= 15000 && !p.closedLate, `${p.ms} ms, output closed late: ${p.closedLate}`);
  await A.reauth();
  const ap = await A.call("POST", `/api/v2/pairing/requests/${p.json?.request_id}/approve`, { fingerprint_confirmed: true });
  const approvedAt = Date.now();
  let dev = null;
  await until(() => (dev = readJson(connFile(d, "device.json"))) !== null, 20000, 200);
  check(`${d.dev}: owner approval; the daemon collects the signed approval (device.json)`, ap.status === 200 && dev?.device_id === ap.json?.device_id && dev?.machine_id === ap.json?.machine_id,
    `approve ${ap.status}; device.json ${!!dev}`);
  let st = null;
  await until(async () => (st = await connStatus(d))?.state === "online", 30000, 400);
  metrics[`${d.dev}_approval_to_online_ms`] = Date.now() - approvedAt;
  check(`${d.dev}: the connector goes online (mutual authentication, hello.ack)`, st?.state === "online" && st?.machine_id === ap.json?.machine_id,
    `${st?.state} after ${metrics[`${d.dev}_approval_to_online_ms`]} ms; key store ${st?.key_store}`);
  const stored = await keyStored(d);
  if (stored === null) record(`${d.dev}: the device key is in the OS key store`, "SKIP", "Secret Service is not available on this runner (file store used)");
  else check(`${d.dev}: the device key is in the ${opt.keyStore === "file" ? "opt-in file store (device.key)" : "Credential Manager (herdr-rea-connector/<hub_id>/<home_tag>/current)"}`, stored, `key_store ${st?.key_store}`);
  const rv = await A.call("POST", `/api/v2/machines/${ap.json?.machine_id}/review`, { accept: true });
  check(`${d.dev}: the owner reviews the new machine`, rv.status === 200 && rv.json?.reviewed === true, `${rv.status}`);
  return { device_id: ap.json?.device_id, machine_id: ap.json?.machine_id, ok: st?.state === "online" };
}

/** Starts the marker program on the device core; waits until the Hub lists it. */
async function markerTerminal(d, machineId, name) {
  const core = cores[d.dev];
  // A script file, not `-e`: the core builds a Windows command line from argv, and a file path
  // needs no quoting there.
  const script = path.join(d.dir, "s17-marker.js");
  fs.writeFileSync(script, MARKER_JS + "\n");
  const run = await core.call("terminal.run", { argv: [process.execPath, script], cwd: d.ws, name, keep: true, size: { cols: 100, rows: 30 } });
  const get = await core.call("terminal.get", { terminal: run.address });
  const ref = `${core.hello.core.id}/${run.address}`;
  let listed = null;
  await until(async () => (listed = ((await A.call("GET", `/api/v2/terminals?machine=${machineId}`)).json ?? []).find((t) => t.ref === ref)) !== undefined, 15000, 250);
  return { address: run.address, pid: get.pid, created_ms: get.created_ms, ref, listed };
}

// ---- phases ---------------------------------------------------------------------------------------------
async function phaseFlow() {
  const d = device("a");
  await coreStart(d);
  cores.a = await CoreClient.open(d);
  const CA = cores.a.hello.core.id;
  check("a: device core up (herdr-core 0.1.22, its own session)", cores.a.hello.version === "0.1.22" && /^[0-9a-f]{32}$/.test(CA), `version ${cores.a.hello.version}`);
  const P = await pairDevice(d, "S17 Desk A");
  const MA = P.machine_id;
  observed.devices = { a: { machine_id: MA } };
  let devs = (await A.call("GET", "/api/v2/devices")).json ?? [];
  check("a: Devices lists the device online", devs.find((x) => x.device_id === P.device_id)?.online === true);

  // Local consent for the next steps: control (take), start (the space), a start root.
  const pol = await connector(d, ["policy", "set", "capabilities.control=true", "capabilities.start=true", `start_roots=${JSON.stringify([d.ws])}`]);
  check("a: local policy set (control, start, start root) with `policy set`", pol.code === 0 && pol.json?.ok !== false, JSON.stringify(pol.json ?? pol.err).slice(0, 200));
  // The daemon notices policy.json within 2 s and tells the Hub (policy.changed).
  let caps = null;
  await until(async () => {
    caps = (await A.call("GET", `/api/v2/machines/${MA}`)).json?.capabilities ?? null;
    return caps?.control === true && caps?.start === true;
  }, 12000, 300);
  check("a: the policy change reaches the Hub (machine capabilities control and start)", caps?.control === true && caps?.start === true, JSON.stringify(caps).slice(0, 200));

  // ---- attach with pid and marker ----
  const T = await markerTerminal(d, MA, "s17mark");
  check("a: a terminal on the desktop core is listed by the Hub through the connector (same pid)", T.listed?.pid === T.pid, `pid ${T.listed?.pid}/${T.pid}`);
  const W = termSocket(A, `/api/v2/attach/${CA}/${T.address}?cols=100&rows=30&mode=observe&fit=keep&resumed=0&client_id=${clientId()}`);
  sockets.push(W);
  await W.open;
  await W.until((t) => !!t.hello() && marks(t.text).length >= 2, 15000);
  const h = W.hello();
  const m1 = maxMark(W.text);
  await sleep(1500);
  const m2 = maxMark(W.text);
  check("a: attach through the Hub and the connector: hello pid and created_ms equal terminal.get's, the marker counts",
    h?.terminal?.pid === T.pid && h?.terminal?.created_ms === T.created_ms && h?.mode === "observe" && m2 > m1 && m1 > 0, `pid ${h?.terminal?.pid}/${T.pid}, marks ${m1} -> ${m2}, closed ${W.closed}`);

  // ---- observe, then take ----
  W.type("S17HACK\r");
  await sleep(1500);
  let screen = await cores.a.call("terminal.read", { terminal: T.address, lines: 200 });
  check("a: an observer's input never reaches the PTY", !String(screen.text).includes("S17IN:S17HACK"), "");
  const TK = termSocket(A, `/api/v2/attach/${CA}/${T.address}?cols=100&rows=30&mode=take&fit=keep&resumed=0&client_id=${clientId()}`);
  sockets.push(TK);
  await TK.open;
  await TK.until((t) => !!t.hello(), 15000);
  const th = TK.hello();
  const terr = TK.control.find((m) => m.type === "error");
  if (th?.mode === "control") {
    TK.type("S17TAKE\r");
    const got = await until(async () => String((await cores.a.call("terminal.read", { terminal: T.address, lines: 200 })).text).includes("S17IN:S17TAKE"), 8000, 300);
    check("a: take control through the connector: hello mode control, the input reaches the PTY", got, `mode ${th.mode}`);
  } else if (!opt.requireTake && terr && takeNotBuilt(terr)) {
    record("a: take control through the connector", "PENDING", `the connector answers lease.take '${terr.code}': ${String(terr.message ?? "").slice(0, 120)} (connector lease arbiter: S10); watching only`);
  } else {
    check("a: take control through the connector", false, `hello ${JSON.stringify(th ?? null).slice(0, 120)} error ${JSON.stringify(terr ?? null).slice(0, 160)}`);
  }
  TK.close();

  // ---- a space through the Hub, renamed through workspace ops, read back with doc.get ----
  const sp = "sp" + hex(16), tb = "tb" + hex(16), pn = "p" + hex(16);
  const st = await A.call("POST", `/api/v2/machines/${MA}/terminals`, { op_id: opId(), issued_at: Date.now(), client_id: clientId(), kind: "shell", cwd: d.ws, cols: 90, rows: 28,
    place: { new_space: { space_id: sp, name: "S17 Space", folder: d.ws, tab_id: tb, tab_name: "Main", pane_id: pn } } });
  let doc = await cores.a.call("doc.get", { name: "herdr-app" }).catch((e) => ({ error: String(e) }));
  const space = doc.value?.spaces?.find((s) => s.id === sp);
  check("a: a space with a new terminal made through the Hub lands in the desktop core's herdr-app (doc.get)", st.status === 200 && st.json?.placed === true && space?.name === "S17 Space",
    `${st.status} ${JSON.stringify(st.json).slice(0, 200)}`);
  const started = st.json?.ref?.split("/")[1];
  if (started) {
    const tg = await cores.a.call("terminal.get", { terminal: started });
    observed.started_terminal_cwd = tg.cwd;
    check("a: the terminal started through the Hub runs in the requested folder", samePath(tg.cwd, d.ws), `cwd ${tg.cwd}`);
    record("a: the started terminal's cwd as the core reports it", "INFO", /^\\\\\?\\/.test(String(tg.cwd)) ? "carries a \\\\?\\ prefix (canonical Windows path)" : "plain path");
  }
  const ren = await A.call("POST", `/api/v2/machines/${MA}/workspace/ops`, { op_id: opId(), issued_at: Date.now(), base_version: doc.version ?? null,
    edits: [{ op: "space.rename", space_id: sp, name: "S17 Renamed", expect_name: "S17 Space" }] });
  const doc2 = await cores.a.call("doc.get", { name: "herdr-app" }).catch((e) => ({ error: String(e) }));
  check("a: rename through the Hub's workspace ops (space.rename) is read back with doc.get on the desktop core",
    ren.status === 200 && ren.json?.results?.[0]?.outcome === "applied" && doc2.value?.spaces?.find((s) => s.id === sp)?.name === "S17 Renamed" && doc2.version === ren.json?.applied_version,
    `${ren.status} ${JSON.stringify(ren.json).slice(0, 200)} doc v${doc2.version}`);

  // ---- revocation: the link is cut, the credential deleted, the process lives ----
  const W4 = termSocket(A, `/api/v2/attach/${CA}/${T.address}?cols=100&rows=30&mode=observe&fit=keep&resumed=0&client_id=${clientId()}`);
  sockets.push(W4);
  await W4.open;
  await W4.until((t) => !!t.hello() && marks(t.text).length >= 1, 15000);
  const before = await cores.a.call("terminal.get", { terminal: T.address });
  const markBefore = maxMark((await cores.a.call("terminal.read", { terminal: T.address, lines: 50 })).text);
  await A.reauth();
  const t0 = Date.now();
  const rv = await A.call("POST", `/api/v2/devices/${P.device_id}/revoke`, {});
  await W4.until((t) => t.closed !== null, 8000);
  metrics.revoke_cut_ms = W4.closedAt ? W4.closedAt - t0 : null;
  let stRev = null;
  await until(async () => (stRev = await connStatus(d))?.state === "revoked", 15000, 300);
  check("a: revocation cuts the relayed stream (4403) and the connector reports revoked", rv.status === 200 && W4.closed === 4403 && stRev?.state === "revoked",
    `revoke ${rv.status}; stream closed ${W4.closed} after ${metrics.revoke_cut_ms} ms; connector ${stRev?.state}`);
  const after = await cores.a.call("terminal.get", { terminal: T.address });
  await sleep(1200);
  const markAfter = maxMark((await cores.a.call("terminal.read", { terminal: T.address, lines: 50 })).text);
  check("a: after the revoke the terminal still runs: same pid and created_ms, the process is alive, the marker counts",
    after.state === "live" && after.pid === before.pid && after.created_ms === before.created_ms && pidAlive(after.pid) && markAfter > markBefore,
    `pid ${before.pid}/${after.pid} alive ${pidAlive(after.pid)} marks ${markBefore} -> ${markAfter}`);
  const gone = await keyGone(d);
  devs = (await A.call("GET", "/api/v2/devices")).json ?? [];
  const dv = devs.find((x) => x.device_id === P.device_id);
  check("a: the connector deleted its credential (no device.json, no key) and the Hub lists the device revoked and offline",
    !fs.existsSync(connFile(d, "device.json")) && gone !== false && dv?.revoked != null && dv?.online === false, `key gone ${gone}; revoked ${dv?.revoked != null}; online ${dv?.online}`);
  W.close();
}

async function phaseSurvival() {
  const d = device("b");
  await coreStart(d);
  cores.b = await CoreClient.open(d);
  const CB = cores.b.hello.core.id;
  const P = await pairDevice(d, "S17 Desk B");
  observed.devices = { ...(observed.devices ?? {}), b: { machine_id: P.machine_id } };
  const T = await markerTerminal(d, P.machine_id, "s17surv");
  devices.b.marker = T;
  devices.b.pair = P;
  // `stop` only detaches: the terminal keeps running.
  const stop = await connector(d, ["stop"]);
  const stopped = await until(async () => (await connStatus(d))?.running === false, 10000, 300);
  check("b: `stop` ends the daemon gracefully and the terminal keeps running", stop.code === 0 && stopped && pidAlive(T.pid), `stop ${JSON.stringify(stop.json)}; pid ${T.pid} alive ${pidAlive(T.pid)}`);

  // A launcher (like the desktop) runs `ensure-running` and is then killed with its process tree.
  const launcherJs = "const {spawn}=require('node:child_process');const c=spawn(process.argv[1],process.argv.slice(2),{stdio:['ignore','pipe','ignore'],windowsHide:true});let o='';c.stdout.on('data',function(b){o+=b});c.on('exit',function(){setTimeout(function(){process.stdout.write(o.trim().split('\\n').pop()+'\\n')},300)});setInterval(function(){},1000)";
  const L = spawn(process.execPath, ["-e", launcherJs, opt.connBin, "--home", d.home, "--session", d.session, "--hc", d.hc, "ensure-running", "--json"],
    { env: d.env, cwd: d.dir, stdio: ["ignore", "pipe", "ignore"], detached: !WIN, windowsHide: true });
  let lout = "";
  L.stdout.on("data", (b) => (lout += b));
  await until(() => lastJson(lout) !== null, 20000, 200);
  const ens = lastJson(lout);
  let st = null;
  await until(async () => (st = await connStatus(d))?.state === "online" && Number.isInteger(st?.pid) && st.pid > 0, 30000, 400);
  const daemon = st?.pid;
  check("b: `ensure-running` from a launcher starts the daemon, which goes online", ens?.ok === true && ens?.started === true && st?.state === "online", `ensure ${JSON.stringify(ens)}; ${st?.state} pid ${daemon}`);
  if (!WIN && ens?.pid && ens.pid !== daemon) record("b: ensure-running reports the daemon's pid", "INFO", `ensure-running ${ens.pid}, status.json ${daemon}`);
  if (WIN && ens?.pid === 0) record("b: ensure-running reports the daemon's pid", "INFO", "pid 0: connector.lock cannot be read while the daemon holds its lock on Windows; status.json has the pid");
  if (WIN) await runProgram("taskkill", ["/PID", String(L.pid), "/T", "/F"], { timeoutMs: 15000 });
  else {
    try {
      process.kill(-L.pid, "SIGKILL");
    } catch {}
  }
  L.stdout.destroy();
  await sleep(3000);
  const st2 = await connStatus(d);
  const devs = (await A.call("GET", "/api/v2/devices")).json ?? [];
  check("b: detached survival: the daemon outlives its launcher killed with its process tree (still online, same pid, the Hub sees the device online)",
    pidAlive(daemon) && !pidAlive(L.pid) && st2?.state === "online" && st2?.pid === daemon && devs.find((x) => x.device_id === P.device_id)?.online === true,
    `daemon ${daemon} alive ${pidAlive(daemon)}; launcher alive ${pidAlive(L.pid)}; ${st2?.state} pid ${st2?.pid}`);
  const W = termSocket(A, `/api/v2/attach/${CB}/${T.address}?cols=100&rows=30&mode=observe&fit=keep&resumed=0&client_id=${clientId()}`);
  sockets.push(W);
  await W.open;
  await W.until((t) => !!t.hello() && marks(t.text).length >= 2, 15000);
  check("b: after the launcher is gone the surviving daemon still relays the terminal (pid, marker)", W.hello()?.terminal?.pid === T.pid && marks(W.text).length >= 2 && pidAlive(T.pid),
    `pid ${W.hello()?.terminal?.pid}/${T.pid}`);
  W.close();
}

async function phaseJob() {
  if (!WIN) return record("job: the daemon breaks away from a kill-on-close Job object", "SKIP", "Windows only");
  const d = device("b");
  if (!d.pair) return record("job: the daemon breaks away from a kill-on-close Job object", "SKIP", "needs the survival phase (device b paired)");
  const old = (await connStatus(d))?.pid ?? 0;
  await connector(d, ["stop"]);
  await until(async () => (await connStatus(d))?.running === false, 10000, 300);
  const r = await runProgram("pwsh", ["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-File", path.join(REPO, "scripts", "ci", "job-survival.ps1"),
    "-Connector", opt.connBin, "-AppHome", d.home, "-Session", d.session, "-Hc", d.hc, "-OldPid", String(old)], { env: d.env, cwd: d.dir, timeoutMs: 150000 });
  const j = lastJson(r.out);
  observed.job = j;
  if (!j) return check("job: the daemon breaks away from a kill-on-close Job object", false, `helper exit ${r.code}: ${(r.err || r.out).slice(-400)}`);
  check("job: a control process in the kill-on-close job is ended when the job closes", (j.job_pids_before_close ?? []).length >= 1 && (j.job_pids_alive_after_close ?? []).length === 0,
    `job pids ${JSON.stringify(j.job_pids_before_close)} alive after ${JSON.stringify(j.job_pids_alive_after_close)}`);
  check("job: the daemon started inside the job broke away (CREATE_BREAKAWAY_FROM_JOB) and survives the job's end",
    j.daemon_pid > 0 && j.daemon_in_job === false && j.daemon_alive_after_close === true && pidAlive(j.daemon_pid), JSON.stringify(j).slice(0, 400));
  const st = await connStatus(d);
  check("job: after the job ended the daemon is online and the terminal process alive", st?.state === "online" && st?.pid === j.daemon_pid && pidAlive(d.marker?.pid), `${st?.state} pid ${st?.pid}`);
}

// This connector build's stub for ops it does not have yet (connector/src/ops.rs): `internal`
// with "<op> is not available in this connector build". Any other `internal` (a crash on take)
// is a FAIL, so PENDING cannot hide a real error once the lease arbiter (S10) is in.
function takeNotBuilt(e) {
  if (["unsupported", "not_implemented"].includes(e.code)) return true;
  return e.code === "internal" && /not available in this connector build/.test(String(e.message ?? ""));
}

async function phaseAutostart() {
  // Windows writes HKCU\...\Run: only on a disposable GitHub-hosted runner, never on a PC.
  if (WIN && !(process.env.GITHUB_ACTIONS === "true" && process.env.RUNNER_ENVIRONMENT === "github-hosted")) {
    return record("autostart: HKCU Run value", "SKIP", "writes the user's Run key: only on a GitHub-hosted runner");
  }
  // The device's HERDR_APP_HOME is its --home, so this is the default home by the desktop's
  // rule: the entry has the plain name (systemd unit / desktop file `herdr-rea-connector`, Run
  // value `HerdrREAConnector`), the one a person's desktop writes.
  const d = device(devices.b ? "b" : "a");
  const RUN_KEY = "HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run";
  if (WIN && (await runProgram("reg", ["query", RUN_KEY, "/v", "HerdrREAConnector"], { timeoutMs: 15000 })).code === 0) {
    // A fresh GitHub-hosted VM has none (this phase runs only there): it leaked from an earlier step.
    return record("autostart: HKCU Run value", "FAIL", "a HerdrREAConnector value already exists on a fresh GitHub-hosted runner (leaked by an earlier step); not touched");
  }
  const before = await connector(d, ["autostart", "status"]);
  const en = await connector(d, ["autostart", "enable"]);
  const st = await connector(d, ["autostart", "status"]);
  const entry = en.json?.entry ?? {};
  check("autostart: enable writes the entry and status reports it", before.json?.autostart === false && en.code === 0 && en.json?.autostart === true && st.json?.autostart === true,
    JSON.stringify(entry).slice(0, 200));
  const exe = fs.realpathSync(opt.connBin);
  const cfg = d.env.XDG_CONFIG_HOME;
  let text = "";
  if (WIN) {
    const q = await runProgram("reg", ["query", RUN_KEY, "/v", entry.value ?? "-"], { timeoutMs: 15000 });
    text = q.out;
    check("autostart: the HKCU Run value HerdrREAConnector (REG_SZ) starts `<connector> run --home <home> --session <session>`",
      entry.kind === "hkcu-run" && entry.value === "HerdrREAConnector" && q.code === 0 && /REG_SZ/.test(text) && text.includes(" run --home ") && text.includes(`--session "${d.session}"`),
      text.trim().split(/\r?\n/).pop());
    record("autostart: how the Run value spells its paths", "INFO", /\\\\\?\\/.test(text) ? "canonical \\\\?\\ paths (program and --home)" : "plain paths");
  } else if (entry.kind === "systemd") {
    const unit = path.join(cfg, "systemd", "user", "herdr-rea-connector.service");
    text = fs.existsSync(unit) ? fs.readFileSync(unit, "utf8") : "";
    const wants = fs.lstatSync(path.join(cfg, "systemd", "user", "default.target.wants", "herdr-rea-connector.service"), { throwIfNoEntry: false })?.isSymbolicLink();
    check("autostart: a systemd user unit under the device's XDG_CONFIG_HOME (enabled link; no restart after a deliberate stop; detach only)",
      text.includes(`ExecStart="${exe}" run --home `) && text.includes(`--session "${d.session}"`) && text.includes("RestartPreventExitStatus=3") && text.includes("KillMode=process") && wants === true,
      fs.existsSync(unit) ? "herdr-rea-connector.service" : "no unit");
  } else {
    const file = path.join(cfg, "autostart", "herdr-rea-connector.desktop");
    text = fs.existsSync(file) ? fs.readFileSync(file, "utf8") : "";
    check("autostart: an XDG autostart entry under the device's XDG_CONFIG_HOME", text.includes(`Exec="${exe}" run --home `), fs.existsSync(file) ? "herdr-rea-connector.desktop" : "none");
  }
  // The daemon the entry starts gets exactly that --home: it must find (and on revocation remove)
  // the same entry.
  const m = /--home "((?:[^"\\]|\\.)*)"/.exec(text);
  const startedHome = m ? (WIN ? m[1] : m[1].replace(/\\(.)/g, "$1").replace(/%%/g, "%")) : null;
  if (startedHome) {
    const seen = await runProgram(opt.connBin, ["--home", startedHome, "autostart", "status", "--json"], { env: d.env, cwd: d.dir, timeoutMs: 15000 });
    const found = lastJson(seen.out)?.autostart === true;
    if (found) check("autostart: the daemon started by the entry (its --home) finds that entry", true, "");
    else if (WIN && /^\\\\\?\\/.test(startedHome)) record("autostart: the daemon started by the entry (its --home) finds that entry", "KNOWN",
      "the Run value's --home is the canonical \\\\?\\ path, which is not the default home's spelling: that daemon looks for HerdrREAConnector-<tag> (connector autostart.rs; S17 report)");
    else check("autostart: the daemon started by the entry (its --home) finds that entry", false, JSON.stringify(lastJson(seen.out)).slice(0, 200));
  } else check("autostart: the entry names its --home", false, text.slice(0, 200));
  const dis = await connector(d, ["autostart", "disable"]);
  const st2 = await connector(d, ["autostart", "status"]);
  let left = false;
  if (WIN) left = (await runProgram("reg", ["query", RUN_KEY, "/v", "HerdrREAConnector"], { timeoutMs: 15000 })).code === 0;
  else {
    for (const sub of ["systemd/user", "systemd/user/default.target.wants", "autostart"]) {
      const dir = path.join(cfg, sub);
      if (fs.existsSync(dir) && fs.readdirSync(dir).some((n) => n.startsWith("herdr-rea-connector"))) left = true;
    }
  }
  check("autostart: disable removes the entry", dis.code === 0 && st2.json?.autostart === false && !left, JSON.stringify(dis.json?.entry ?? dis.json).slice(0, 200));
}

// ---- the run ---------------------------------------------------------------------------------------------
const started = new Date().toISOString();
const versions = {};
let fatal = null;
const CLEANUP_LIMIT_MS = 3 * 60 * 1000;
let cleanupRun = null;
let aborting = false;
let finished = false;
// The cleanup runs once, whoever asks first (the normal end, the watchdog, a crash handler).
function cleanupOnce() {
  cleanupRun ??= cleanup().catch((e) => record("cleanup", "FAIL", String(e?.stack || e)));
  return cleanupRun;
}
// A FAIL, then the bounded cleanup, then exit 1; a hard exit 60 s after the cleanup limit.
async function abort(check, detail) {
  if (aborting || finished) return;
  aborting = true;
  record(check, "FAIL", detail);
  fatal ??= detail;
  setTimeout(() => {
    console.error("connector-harness: the cleanup did not end; exiting");
    process.exit(1);
  }, CLEANUP_LIMIT_MS + 60 * 1000);
  let timer;
  await Promise.race([
    cleanupOnce(),
    new Promise((r) => (timer = setTimeout(() => r(record(`the cleanup finished within ${CLEANUP_LIMIT_MS / 60000} minutes`, "FAIL", "timed out")), CLEANUP_LIMIT_MS))),
  ]);
  clearTimeout(timer);
  finish(1);
}
const watchdog = setTimeout(() => abort(`the run finished within ${opt.watchdogMinutes} minutes`, "watchdog"), opt.watchdogMinutes * 60 * 1000);
process.on("uncaughtException", (e) => abort("no uncaught exception", String(e?.stack || e)));
process.on("unhandledRejection", (e) => abort("no unhandled promise rejection", String(e?.stack || e)));

async function cleanup() {
  for (const s of sockets) s.close();
  for (const d of Object.values(devices)) {
    if (d.dev === "hub") continue;
    try {
      await connector(d, ["stop"], 15000);
    } catch {}
    if (d.dev === "b") {
      // forget: the Hub is told (best effort) and every key of this home is deleted.
      const f = await connector(d, ["forget"], 20000).catch(() => null);
      if (f && PHASES.has("survival")) {
        const left = WIN && opt.keyStore === "os" ? await credmanTargets() : [];
        if (WIN && opt.keyStore === "os") check("cleanup: forget leaves no Credential Manager item of this Hub", f.code === 0 && left.length === 0, `${left.length} left`);
      }
    }
  }
  for (const c of Object.values(cores)) c.close();
  if (opt.logs) copyLogs();
  if (opt.sandbox) {
    try {
      sandbox(["destroy", opt.run]);
    } catch (e) {
      console.error(`destroy failed: ${e}`);
    }
    return;
  }
  for (const d of Object.values(devices)) if (d.dev !== "hub") await coreStop(d);
  await hubStop();
}

function copyLogs() {
  try {
    fs.mkdirSync(opt.logs, { recursive: true });
    const put = (src, name) => {
      if (src && fs.existsSync(src)) fs.writeFileSync(path.join(opt.logs, name), redact(fs.readFileSync(src, "utf8")));
    };
    put(hub?.log, "hub-gateway.log");
    for (const d of Object.values(devices)) {
      if (d.dev === "hub") continue;
      for (const f of ["connector.log", "audit.jsonl", "status.json", "policy.json"]) put(connFile(d, f), `device-${d.dev}-${f}`);
    }
  } catch (e) {
    console.error(`copying logs failed: ${e}`);
  }
}

function finish(code) {
  if (finished) return;
  finished = true;
  clearTimeout(watchdog);
  const counts = {};
  for (const r of results) counts[r.result] = (counts[r.result] ?? 0) + 1;
  const report = {
    harness: "scripts/ci/connector-harness.mjs",
    label: "newly executed",
    environment: opt.environment,
    platform: { os: process.platform, arch: process.arch, node: process.version, runner_os: process.env.RUNNER_OS ?? null, runner_environment: process.env.RUNNER_ENVIRONMENT ?? null, image: process.env.ImageOS ?? null, image_version: process.env.ImageVersion ?? null },
    mode: opt.sandbox ? "sandbox (scripts/m08-sandbox.sh)" : "self (own device folders)",
    key_store: opt.keyStore,
    phases: [...PHASES],
    started,
    finished: new Date().toISOString(),
    versions,
    metrics,
    observed: JSON.parse(redact(JSON.stringify(observed))),
    counts,
    fatal: fatal ? redact(fatal).slice(0, 800) : null,
    results,
  };
  if (opt.out) {
    fs.mkdirSync(path.dirname(path.resolve(opt.out)), { recursive: true });
    fs.writeFileSync(opt.out, JSON.stringify(report, null, 2) + "\n");
  }
  console.log(`\n${opt.environment}: ${JSON.stringify(counts)}${fatal ? " (stopped early)" : ""}`);
  process.exit(code);
}

try {
  if (opt.sandbox) {
    try {
      sandbox(["destroy", opt.run]);
    } catch {}
  }
  versions.connector = (await runProgram(opt.connBin, ["version", "--json"], { timeoutMs: 15000 }).then((r) => lastJson(r.out))) ?? null;
  hub = await hubStart();
  A = client(hub.url);
  const token = fs.readFileSync(hub.tokenFile, "utf8").trim();
  const setup = await A.call("POST", "/api/v1/setup", { token, username: "owner", password: PW }, { cookie: "", csrf: "" });
  const login = await A.login();
  const re = await A.reauth();
  const on = await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true });
  const info = (await A.call("GET", "/api/v2/hub")).json;
  hubId = info?.hub_id ?? null;
  versions.hub = { version: info?.version ?? null, protocols: info?.protocols ?? info?.protocol ?? null };
  check("Hub up: owner set up, signed in, step-up, connectors turned on", setup.status === 200 && login === 200 && re === 200 && on.status === 200 && /^hb_/.test(hubId ?? ""),
    `setup ${setup.status} login ${login} reauth ${re} ecosystem ${on.status}`);
  if (PHASES.has("flow")) await phaseFlow();
  if (PHASES.has("survival")) await phaseSurvival();
  if (PHASES.has("job")) await phaseJob();
  if (PHASES.has("autostart")) await phaseAutostart();
} catch (e) {
  fatal = e?.stack || String(e);
  record("the run completed", "FAIL", fatal);
}
// After an abort (watchdog, crash handler) that path ends the run; otherwise the normal end.
if (!aborting) {
  await cleanupOnce();
  finish(results.some((r) => r.result === "FAIL") ? 1 : 0);
}
