// HERDR REA M08 S10: cross-client control and session continuity (gate 15) end to end with the
// REAL release desktop (Xvfb, its own sandbox device and core session), its REAL connector (file
// key store, linked to the Hub through cutproxy) and a sandbox Hub. A second client is Node over
// the Hub's v2 API and rea-terminal.v2 sockets (a stand-in for a browser).
//
//   M08_SANDBOX_ROOT=<repo>/.tools/m08/s10 heavy.sh 2400 node scripts/m08/s10-control-e2e.mjs <port> <display> <out.json>
//
// Sandbox run "ga" (gate 15): device d (desktop + connector, core session rea-m08-ga-d, Xvfb :<display>)
// and device hub (the Hub and its own core). Nothing of the person's is used. Programs are copied
// into the sandbox first (GUI_APP, GUI_CONNECTOR, GUI_GATEWAY override them).
//
// Gate 15 (docs/SESSION-CONTINUITY.md "Gate 15 scenario", contract slice S10):
//   G1-G3  a space made on the desktop runs `while :; do date +%s%N; sleep 1; done`; a second
//          client discovers it (GET /api/v2/terminals) and attaches;
//   G4     core_id, address, pid, created_ms and foreground.pid agree with the core;
//   G5     the output marker keeps counting on the client;
//   G6     a rename from the client shows on the desktop (herdr-app ls);
//   G7     the client takes control: the desktop watches (ls control 'theirs');
//   N1     an observer's input is dropped (the Hub's input_refused counter grows, nothing on screen);
//   N2     the demoted desktop cannot type (terminal.paste answers an error, no bytes) or resize
//          (its pane shrinks, the PTY keeps its size);
//   G8     the client types (bytes on screen);
//   N3     a desktop take demotes the client in place (same socket, control frame local_take, its
//          input dropped); the desktop controls again as far as `herdr-app ls` ('mine'),
//          terminal.paste being accepted and the PTY sizing show it. Desktop keystrokes reaching
//          the PTY are NOT verified (the Xvfb clipboard paste never showed on screen; reported in
//          `not_verified`, review S10);
//   N4     settle time, 50 takeovers: client take -> desktop watching (p95 target <= 1 s), and
//          desktop take -> client demoted;
//   N5     the 50-round take race through the connector: both clients take at once, exactly one
//          holder each round, epochs strictly increasing, rea.control names it;
//   N6     input over the Hub's outbound budget is dropped and the client is told (input_dropped);
//   N7     obs-1: the holder's socket closes; the PTY keeps its size while the lease waits (30 s),
//          the lease expires and the desktop is back in control per `herdr-app ls` ('mine'), no
//          headless reflow seen by an observer (no desktop input is sent here);
//   G9     the desktop window closes: the core and the connector keep running, the client keeps
//          controlling, the marker keeps counting, pid and created_ms unchanged;
//   N8     no replay after a cutproxy pause: input typed while the connector link is paused is never
//          delivered after the link is cut and comes back; the client resumes its lease (same
//          epoch, no write) and types again.
// Everything started is stopped and the run destroyed at the end; host snapshots before/after.
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import net from "node:net";
import { dirname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { pct, summary, until, sleep } from "./measure.mjs";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const HOME = process.env.HOME ?? "/nonexistent";
const SBX = `${ROOT}/scripts/m08-sandbox.sh`;
const CORE_BIN = `${ROOT}/.tools/vendor-core-linux/0.1.22/herdr-core`;
const SB_ROOT = process.env.M08_SANDBOX_ROOT;
const RUN = "ga", DEV = "d", GUI = `${RUN}-${DEV}`;
const [port, display, out] = process.argv.slice(2);
if (!port || !display || !out || !SB_ROOT) {
  console.error("usage: M08_SANDBOX_ROOT=<root> node scripts/m08/s10-control-e2e.mjs <port> <display> <out.json>");
  process.exit(2);
}
if (resolve(SB_ROOT) !== `${ROOT}/.tools/m08/s10`) { console.error("M08_SANDBOX_ROOT must be <repo>/.tools/m08/s10"); process.exit(2); }
const APPDIR = `${SB_ROOT}/app`;
const APP = `${APPDIR}/herdr-app`;
const CONN = `${APPDIR}/herdr-rea-connector`;
const GW = `${SB_ROOT}/bin/herdr-rea-gateway`;
const GUI_DIR = `${ROOT}/.tools/gui/${GUI}`;
const APP_HOME = `${GUI_DIR}/home`;
const SOCK = `${APP_HOME}/herdr-app.sock`;
const PW = "s10 sandbox owner passphrase";
const env = { ...process.env, M08_SANDBOX_ROOT: SB_ROOT };
const LOOP = "while :; do date +%s%N; sleep 1; done";

const results = [];
const metrics = {};
const redact = (s) => String(s).split(ROOT).join("<repo>").split(HOME).join("~")
  .replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{43}(?![A-Za-z0-9_-])/g, "<b64u-key>").replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{86}(?![A-Za-z0-9_-])/g, "<b64u-sig>");
const record = (name, ok, detail = "") => {
  detail = redact(typeof detail === "string" ? detail : JSON.stringify(detail));
  results.push({ check: name, result: ok ? "PASS" : "FAIL", detail: detail.slice(0, 700) });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? ": " + detail.slice(0, 300) : ""}`);
};
const CROCK = "0123456789abcdefghjkmnpqrstvwxyz";
const crock = (n) => Array.from(randomBytes(n), (b) => CROCK[b & 31]).join("");
const opId = () => "op_" + crock(26);
const newClientId = () => "cl_" + crock(26);
const stamp = () => new Date().toISOString();
const marker = (tag) => `s10${tag}${crock(6)}`;

// ---- the sandbox --------------------------------------------------------------------------------
const sandbox = (args, extra = {}, opts = {}) => execFileSync("bash", [SBX, ...args], { cwd: ROOT, env: { ...env, ...extra }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 120000, ...opts });
const asDevice = (args, opts = {}) => spawnSync("bash", [SBX, "exec", RUN, DEV, ...args], { cwd: ROOT, env, encoding: "utf8", timeout: 60000, ...opts });
let devEnvCache = null;
const devEnv = () => (devEnvCache ??= JSON.parse(sandbox(["env", RUN, DEV, "--json"])));
const readJson = (p) => { try { return JSON.parse(readFileSync(p, "utf8")); } catch { return null; } };
function connector(args, stdin) {
  const r = asDevice([CONN, "--home", APP_HOME, "--session", devEnv().env.HC_SESSION, "--hc", devEnv().hc, ...args, "--json"], { input: stdin, timeout: 30000 });
  let json = null;
  try { json = JSON.parse(String(r.stdout ?? "").trim().split("\n").pop()); } catch {}
  return { code: r.status, json };
}
/** The X display of the desktop (its clipboard: xsel). */
const xsel = (text) => spawnSync("xsel", ["--clipboard", "--input"], { input: text, env: { PATH: process.env.PATH, DISPLAY: `:${display}` }, timeout: 10000 }).status;

/** The device's own `hc connect`, framed (the explicit-session guard re-checked here). */
class CoreClient {
  static async open() {
    const j = devEnv();
    const e = { ...process.env };
    for (const k of Object.keys(e)) if (j.unset.includes(k) || j.unset_prefixes.some((p) => k.startsWith(p))) delete e[k];
    Object.assign(e, j.env);
    if (e.HC_SESSION !== `rea-m08-${RUN}-${DEV}`) throw new Error(`refusing HC_SESSION ${e.HC_SESSION}`);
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
const deskControl = async (address) => { try { return lsTerm(await app.ls(), address)?.control ?? null; } catch { return null; } };

// ---- the owner's HTTP client and terminal sockets -----------------------------------------------
function owner(base) {
  const origin = new URL(base).origin;
  const c = { base, origin, cookie: "", csrf: "" };
  c.call = async (method, path, body, extraHeaders = {}) => {
    const h = { origin, ...extraHeaders };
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

/** A rea-terminal.v2 client (what a browser tab does). */
class Term {
  constructor(o, coreId, address, { mode = "auto", fit = "keep", resumed = false, epoch = null, clientId = newClientId(), cols = 100, rows = 30, name = "client" } = {}) {
    Object.assign(this, { o, coreId, address, modeAsked: mode, fit, resumed, epochAsked: epoch, clientId, cols, rows, name });
    this.frames = []; this.sizes = []; this.errors = []; this.out = ""; this.hello = null; this.mode = null; this.epoch = null; this.closed = null;
  }
  url() {
    const q = new URLSearchParams({ cols: this.cols, rows: this.rows, mode: this.modeAsked, fit: this.fit, resumed: this.resumed ? "1" : "0", client_id: this.clientId });
    if (this.resumed && this.epochAsked !== null) q.set("epoch", String(this.epochAsked));
    return `${this.o.base.replace(/^http/, "ws")}/api/v2/attach/${this.coreId}/${this.address}?${q}`;
  }
  open() {
    this.sock = new WebSocket(this.url(), { protocols: ["rea-terminal.v2"], headers: { origin: this.o.origin, cookie: this.o.cookie } });
    this.sock.binaryType = "arraybuffer";
    this.sock.onmessage = (e) => {
      if (typeof e.data === "string") {
        const m = JSON.parse(e.data); m._at = Date.now(); this.frames.push(m);
        if (m.type === "hello") { this.hello = m; this.mode = m.mode; this.epoch = m.lease?.epoch ?? null; }
        if (m.type === "control") { this.mode = m.mode; this.epoch = m.lease?.epoch ?? null; }
        if (m.type === "size") this.sizes.push({ cols: m.cols, rows: m.rows, at: m._at });
        if (m.type === "error") this.errors.push(m);
      } else {
        this.out += Buffer.from(e.data).toString("utf8");
        if (this.out.length > 400000) this.out = this.out.slice(-200000);
      }
    };
    this.sock.onclose = (e) => (this.closed = { code: e.code, at: Date.now() });
    this.sock.onerror = () => {};
    return until(() => this.hello !== null || this.closed !== null, 15000, 10).then(() => this.hello);
  }
  type(text) { if (this.sock?.readyState === 1) this.sock.send(Buffer.from(text)); }
  send(m) { if (this.sock?.readyState === 1) this.sock.send(JSON.stringify(m)); }
  take() { this.send({ type: "take" }); }
  release() { this.send({ type: "release" }); }
  close() { try { this.sock?.close(); } catch {} }
  controlFrames(since = 0) { return this.frames.slice(since).filter((f) => f.type === "control"); }
  stamps() { return [...this.out.matchAll(/(?<!\d)1\d{18}(?!\d)/g)].map((m) => BigInt(m[0])); }
}

/** cutproxy (scripts/m08/cutproxy.mjs) as a child process, driven over its loopback control API. */
async function startProxy(target) {
  const child = spawn(process.execPath, [`${ROOT}/scripts/m08/cutproxy.mjs`, "--target", target, "--control", "127.0.0.1:0"], { stdio: ["pipe", "pipe", "ignore"] });
  const ready = await new Promise((res, rej) => {
    let buf = "";
    const t = setTimeout(() => rej(new Error("cutproxy did not start")), 10000);
    child.stdout.on("data", (d) => { buf += d; const nl = buf.indexOf("\n"); if (nl >= 0) { clearTimeout(t); res(JSON.parse(buf.slice(0, nl))); } });
  });
  const ctl = async (method, path) => (await fetch(`http://127.0.0.1:${ready.control.port}${path}`, { method, headers: { "x-cutproxy-token": ready.token } })).json();
  return {
    port: ready.listen.port,
    pause: () => ctl("POST", "/pause"),
    resume: () => ctl("POST", "/resume"),
    cut: (mode) => ctl("POST", `/cut?mode=${mode}`),
    status: () => ctl("GET", "/status"),
    close: async () => { try { child.stdin.write("quit\n"); } catch {} await sleep(500); try { child.kill(); } catch {} },
  };
}

// Which connector build ran (review S11 round 3: target/debug held the test-adapters build after a
// `cargo test --features test-adapters`): its hash and the fake agent's adapter strings (0: default).
function connectorBuild(p) {
  const bin = readFileSync(p), needle = Buffer.from("rea-fake-agentpermission");
  let n = 0;
  for (let i = bin.indexOf(needle); i !== -1; i = bin.indexOf(needle, i + 1)) n++;
  return { sha256: createHash("sha256").update(bin).digest("hex"), test_adapter_strings: n, feature_set: n ? "test-adapters" : "default" };
}
// ---- the run ------------------------------------------------------------------------------------
let core = null, guiStarted = false, guiRunning = false, connectorPaired = false, proxy = null;
const terms = [];
const started = stamp();
const host = {};
try {
  for (const [what, p] of [["desktop (release)", process.env.GUI_APP ?? `${ROOT}/target/linux/x86_64-unknown-linux-gnu/release/herdr-app`], ["connector", process.env.GUI_CONNECTOR ?? `${ROOT}/connector/target/debug/herdr-rea-connector`], ["gateway", process.env.GUI_GATEWAY ?? `${ROOT}/gateway/target/debug/herdr-rea-gateway`]]) {
    if (!existsSync(p)) throw new Error(`no ${what} at ${p}`);
  }
  if (existsSync(`/tmp/.X11-unix/X${display}`)) throw new Error(`display :${display} is in use`);
  try { sandbox(["destroy", RUN]); } catch {}
  rmSync(GUI_DIR, { recursive: true, force: true });
  host.before = JSON.parse(sandbox(["snapshot"]));
  mkdirSync(APPDIR, { recursive: true }); mkdirSync(dirname(GW), { recursive: true });
  copyFileSync(process.env.GUI_APP ?? `${ROOT}/target/linux/x86_64-unknown-linux-gnu/release/herdr-app`, APP);
  copyFileSync(process.env.GUI_CONNECTOR ?? `${ROOT}/connector/target/debug/herdr-rea-connector`, CONN);
  copyFileSync(process.env.GUI_GATEWAY ?? `${ROOT}/gateway/target/debug/herdr-rea-gateway`, GW);
  for (const p of [APP, CONN, GW]) chmodSync(p, 0o755);
  host.connector_build = connectorBuild(CONN);

  // ===== the Hub, cutproxy in front of it for the connector, the desktop's core, pairing =====
  sandbox(["core-start", RUN, DEV]);
  const info = JSON.parse(sandbox(["hub-start", RUN, String(port)], { REA_GW_BIN: GW, REA_HUB_CONNECTORS: "1", REA_HUB_NAME: "S10 Sandbox Hub" }).trim().split("\n").pop());
  const A = owner(info.hub);
  const token = readFileSync(info.setup_token_file, "utf8").trim();
  const setup = await A.call("POST", "/api/v1/setup", { token, username: "owner", password: PW });
  const login = await A.login();
  const reauth = (await A.call("POST", "/api/v2/auth/reauth", { password: PW })).status;
  const on = (await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true })).status;
  // cutproxy in its own process: this script blocks its event loop on every connector command.
  proxy = await startProxy(`127.0.0.1:${new URL(info.hub).port}`);
  const viaProxy = `http://127.0.0.1:${proxy.port}`;
  record("sandbox Hub up (owner, step-up, desktop connections on); cutproxy in front of it for the connector link",
    setup.status === 200 && login === 200 && reauth === 200 && on === 200 && proxy.port > 0, `${setup.status} ${login} ${reauth} ${on}`);
  core = await CoreClient.open();
  const CORE_ID = core.hello.core.id;
  mkdirSync(APP_HOME, { recursive: true });
  const win = await A.call("POST", "/api/v2/pairing/windows");
  const pair = connector(["pair", "--hub", viaProxy, "--code", win.json?.code ?? "", "--name", "S10 Desk", "--key-store", "file", "--allow-insecure-loopback"]);
  connectorPaired = true;
  const ap = await A.call("POST", `/api/v2/pairing/requests/${pair.json?.request_id}/approve`, { fingerprint_confirmed: true });
  const MD = ap.json?.machine_id;
  await until(() => readJson(`${APP_HOME}/connector/device.json`) !== null, 15000, 200);
  const pol = connector(["policy", "set", "capabilities.control=true"]);
  let st = null;
  await until(() => (st = connector(["status"]).json)?.state === "online", 20000, 300);
  const rv = await A.call("POST", `/api/v2/machines/${MD}/review`, { accept: true });
  record("the real connector pairs through the proxy (file key store), goes online with control allowed; the owner reviews the machine",
    pair.code === 0 && ap.status === 200 && st?.state === "online" && pol.code === 0 && rv.status === 200, `${pair.code} ${ap.status} ${st?.state} ${pol.code} ${rv.status} ${JSON.stringify(pair.json?.error ?? null)} ${JSON.stringify(st?.error ?? null)}`);
  if (!(pair.code === 0 && st?.state === "online")) throw new Error("setup: the connector is not online; stopping");

  // ===== the real desktop on Xvfb (connected mode: paired, remote access on) =====
  writeFileSync(`${APP_HOME}/shared.json`, JSON.stringify({ "frame.welcomed": "skipped" }));
  const appVersion = (readFileSync(`${ROOT}/Cargo.toml`, "utf8").match(/^version\s*=\s*"([^"]+)"/m) ?? [])[1] ?? "0.6.0";
  writeFileSync(`${APP_HOME}/update-notes.json`, JSON.stringify({ last_run: appVersion, presented: [] }));
  const mediaUrls = [...new Set([...readFileSync(`${ROOT}/CHANGELOG.md`, "utf8").matchAll(/!\[[^\]]*\]\((https?:\/\/[^)\s]+)\)/g)].map((m) => m[1]))];
  mkdirSync(`${APP_HOME}/update-notes-media`, { recursive: true });
  for (const u of mediaUrls) writeFileSync(`${APP_HOME}/update-notes-media/${createHash("sha256").update(u).digest("hex")}`, "placeholder: not downloaded in tests\n");
  metrics.network = { release_note_media_placeholders: mediaUrls.length, update_check: "off (HERDR_RELEASES_URL unset)", telemetry: "off" };
  const startGui = () => asDevice(["env", "-u", "HERDR_RELEASES_URL", "-u", "HERDR_NOTES_MEDIA_DIR", `APP=${APP}`, "DO_NOT_TRACK=1", "HERDR_TELEMETRY=0", "bash", `${ROOT}/scripts/m06-gui.sh`, "start", GUI, "x11", "1280x800", "1", String(display)], { timeout: 90000 });
  const g = startGui();
  guiStarted = g.status === 0; guiRunning = guiStarted;
  if (!guiStarted) throw new Error(`gui start: ${redact(g.stderr)}`);
  await until(async () => Array.isArray((await app.ls()).spaces), 60000, 500);
  for (let i = 0; i < 3 && (await app.status()).overlays?.some((o) => o !== "toast"); i++) await app.do("overlay.close", {});

  // ===== G1: a space on the desktop running the loop =====
  const made = await app.do("space.new", { name: "s10 gate", argv: ["bash", "-c", LOOP], focus: true });
  let S = null;
  await until(async () => (S = (await app.ls()).spaces.find((s) => s.name === "s10 gate")) && S.tabs?.[0]?.terminals?.length > 0, 15000, 200);
  const T = S?.tabs?.[0]?.terminals?.[0]?.terminal;
  const P = S?.tabs?.[0]?.terminals?.[0]?.pane;
  const mine0 = await until(async () => (await deskControl(T)) === "mine", 10000, 100);
  record("G1. the desktop makes a space running the loop; it controls its terminal (connected mode: ls control 'mine')", !!T && mine0, `${made?.error ?? "ok"} ${T} ${await deskControl(T)}`);
  if (!T || !mine0) throw new Error("setup: the desktop is not in connected mode; stopping");

  // ===== G2: discover from a second client =====
  let views = null;
  await until(async () => (views = (await A.call("GET", `/api/v2/terminals?machine=${MD}`)).json)?.some?.((v) => v.address === T), 10000, 200);
  const view = (Array.isArray(views) ? views : []).find((v) => v.address === T);
  record("G2. a second client discovers it over the Hub (GET /api/v2/terminals?machine=)", view?.core_id === CORE_ID && view?.machine_id === MD, `${view?.ref} space=${view?.space_id === S?.id}`);

  // ===== G3/G4: attach; identity =====
  const W = new Term(A, CORE_ID, T, { name: "W" }); terms.push(W);
  await W.open();
  const rec0 = await core.call("terminal.get", { terminal: T });
  // foreground.pid: the core reports it only while it knows the foreground process (the loop's
  // shell or its `sleep`): sampled until the core and the Hub's view report one, side by side.
  let fgCore = null, fgHub = null, fgTries = 0;
  await until(async () => {
    fgTries++;
    fgCore = (await core.call("terminal.get", { terminal: T }))?.foreground?.pid ?? null;
    fgHub = (await A.call("GET", `/api/v2/terminals/${CORE_ID}/${T}`)).json?.foreground?.pid ?? null;
    return typeof fgCore === "number" && fgCore === fgHub;
  }, 10000, 300);
  record("G3. the client attaches (mode=auto): it watches, the desktop shows the terminal (holder: the desktop)",
    W.hello?.mode === "observe" && W.hello?.lease?.holder === null && W.hello?.lease?.enforced === true, JSON.stringify({ mode: W.hello?.mode, lease: W.hello?.lease }));
  const idOk = W.hello?.terminal?.core_id === CORE_ID && W.hello?.terminal?.address === T && W.hello?.terminal?.pid === rec0.pid && W.hello?.terminal?.created_ms === rec0.created_ms && fgHub === fgCore && typeof fgCore === "number";
  metrics.identity = { core_id: CORE_ID === W.hello?.terminal?.core_id, address: T, pid: rec0.pid, created_ms: rec0.created_ms, foreground_pid_core: fgCore, foreground_pid_hub: fgHub, foreground_samples: fgTries };
  record("G4. core_id, address, pid, created_ms (hello) and foreground.pid (Hub view) equal the core's", idOk, JSON.stringify(metrics.identity));

  // ===== G5: the marker keeps counting on the client =====
  const s0 = W.stamps().length;
  await sleep(3500);
  const st5 = W.stamps();
  const fresh = st5.slice(s0);
  const increasing = fresh.length >= 3 && fresh.every((x, i) => i === 0 || x > fresh[i - 1]);
  const screen5 = (await core.call("terminal.read", { terminal: T, lines: 50 })).text ?? "";
  record("G5. the output marker keeps counting on the client (date +%s%N, increasing) and matches the core's screen",
    increasing && screen5.includes(String(fresh[fresh.length - 1])), `${fresh.length} new stamps`);

  // ===== G6: rename from the client, seen on the desktop =====
  const t6 = Date.now();
  const ren = await A.call("POST", `/api/v2/machines/${MD}/workspace/ops`, { op_id: opId(), issued_at: Date.now(), base_version: null, edits: [{ op: "space.rename", space_id: S.id, name: "s10 renamed on the web" }] });
  const ren6 = await until(async () => (await app.ls()).spaces.some((s) => s.id === S.id && s.name === "s10 renamed on the web"), 5000, 50);
  record("G6. a rename from the client shows on the desktop (herdr-app ls)", ren.status === 200 && ren6, `${ren.status} ${Date.now() - t6} ms`);

  // An observer that never types: it sees every PTY size change (resize_notifications).
  const O = new Term(A, CORE_ID, T, { mode: "observe", name: "O" }); terms.push(O);
  await O.open();
  const ptySize = async () => { const r = await core.call("terminal.get", { terminal: T }); return `${r.cols}x${r.rows}`; };
  const deskSize = await ptySize();

  // ===== G7: the client takes control =====
  const takeOnce = async (who) => {
    const from = who.frames.length;
    const t0 = Date.now();
    who.take();
    const granted = await until(() => who.controlFrames(from).some((f) => f.mode === "control"), 5000, 5);
    const tGrant = who.controlFrames(from).find((f) => f.mode === "control")?._at ?? null;
    let theirs = null;
    await until(async () => { if ((await deskControl(T)) === "theirs") { theirs = Date.now(); return true; } return false; }, 5000, 10);
    return { granted, web_granted_ms: tGrant ? tGrant - t0 : null, desktop_watching_ms: theirs ? theirs - t0 : null };
  };
  const g7 = await takeOnce(W);
  const doc7 = (await core.call("doc.get", { name: "rea.control" })).value;
  record("G7. the client takes control: control frame on the same socket, the desktop watches (ls 'theirs'), rea.control names the client",
    g7.granted && g7.desktop_watching_ms !== null && doc7?.terminals?.[T]?.holder?.client === W.clientId && W.mode === "control", JSON.stringify(g7));

  // ===== N1: observer input dropped =====
  const refusedBefore = (await A.call("GET", "/api/v2/sync/status")).json?.machines?.find((m) => m.machine_id === MD)?.input_refused ?? -1;
  const mObs = marker("obs");
  O.type(mObs);
  await sleep(1500);
  const refusedAfter = (await A.call("GET", "/api/v2/sync/status")).json?.machines?.find((m) => m.machine_id === MD)?.input_refused ?? -1;
  const scrN1 = (await core.call("terminal.read", { terminal: T, lines: 200 })).text ?? "";
  record("N1. an observer's input is dropped: the Hub's input_refused counter grows, the bytes never reach the terminal",
    refusedAfter > refusedBefore && !scrN1.includes(mObs) && !W.out.includes(mObs), `input_refused ${refusedBefore} -> ${refusedAfter}`);

  // ===== N2: the demoted desktop cannot type or resize =====
  const mDesk = marker("desk");
  xsel(mDesk);
  await app.do("pane.focus", { terminal: T });
  const paste = await app.do("terminal.paste", {});
  await sleep(1200);
  const scrN2 = (await core.call("terminal.read", { terminal: T, lines: 200 })).text ?? "";
  const pasteRefused = !!paste?.error && !scrN2.includes(mDesk);
  const sizeBefore = await ptySize();
  const split = await app.do("pane.split", { direction: "right", pane: P, argv: ["bash", "-c", "sleep 100000"] });
  await app.do("pane.focus", { terminal: T });
  for (let i = 0; i < 3; i++) await app.do("pane.resize", { direction: "left", pane: P, px: 80 });
  await sleep(1500);
  const sizeAfter = await ptySize();
  metrics.demoted_desktop = { paste_answer: paste?.error ?? paste, pty_before: sizeBefore, pty_after_pane_shrunk: sizeAfter, split: split?.error ?? "ok", desktop_control: await deskControl(T) };
  record("N2. the demoted desktop cannot type (terminal.paste answers an error, no bytes) or resize (its pane shrinks, the PTY keeps its size)",
    pasteRefused && sizeBefore === sizeAfter && (await deskControl(T)) === "theirs", JSON.stringify(metrics.demoted_desktop));

  // ===== G8: the client types =====
  const mWeb = marker("web");
  W.type(mWeb);
  const g8 = await until(async () => ((await core.call("terminal.read", { terminal: T, lines: 200 })).text ?? "").includes(mWeb), 4000, 100);
  record("G8. the client in control types: its bytes reach the terminal (seen on the core's screen and in its own stream)", g8 && (await until(() => W.out.includes(mWeb), 2000)), mWeb);

  // ===== N3: a desktop take demotes the client in place; the desktop controls again (ls) =====
  const from3 = W.frames.length;
  const t3 = Date.now();
  const tk = await app.do("terminal.take_control", { terminal: T });
  const demoted = await until(() => W.controlFrames(from3).some((f) => f.mode === "observe"), 5000, 5);
  const f3 = W.controlFrames(from3).find((f) => f.mode === "observe");
  const mine3 = await until(async () => (await deskControl(T)) === "mine", 5000, 20);
  const mLate = marker("late");
  W.type(mLate);
  const mDesk2 = marker("desk2");
  xsel(mDesk2);
  await app.do("pane.focus", { terminal: T });
  const paste2 = await app.do("terminal.paste", {});
  const deskTyped = await until(async () => ((await core.call("terminal.read", { terminal: T, lines: 200 })).text ?? "").includes(mDesk2), 4000, 100);
  const scrN3 = (await core.call("terminal.read", { terminal: T, lines: 200 })).text ?? "";
  // The desktop sizes the PTY again: its shrunk pane's size.
  const resized = await until(async () => (await ptySize()) !== sizeBefore, 3000, 100);
  metrics.desktop_take = { pending: tk?.pending ?? null, web_demoted_ms: f3 ? f3._at - t3 : null, reason: f3?.reason, socket_open: W.closed === null, desktop_mine: mine3, client_input_on_screen: scrN3.includes(mLate), paste_after: paste2?.error ?? "ok", desktop_paste_on_screen: deskTyped, pty_now: await ptySize() };
  record("N3. a desktop take demotes the client in place (same socket, control observe local_take), drops the client's input; the desktop is back in control per ls ('mine'), its terminal.paste is accepted and it sizes the PTY (desktop keystrokes on screen: not verified, see not_verified)",
    demoted && f3?.reason === "local_take" && W.closed === null && mine3 && !scrN3.includes(mLate) && !paste2?.error && resized, JSON.stringify(metrics.desktop_take));

  // ===== N4: settle time over 50 takeovers =====
  const rounds = [];
  for (let i = 0; i < 50; i++) {
    // The client takes: how long until the desktop watches.
    if ((await deskControl(T)) !== "mine") await until(async () => (await deskControl(T)) === "mine", 5000, 20);
    await sleep(150);
    const r = await takeOnce(W);
    await sleep(150);
    // The desktop takes back: how long until the client is demoted, and the desktop types.
    const from = W.frames.length;
    const t0 = Date.now();
    await app.do("terminal.take_control", { terminal: T });
    let mineAt = null;
    await until(async () => { if ((await deskControl(T)) === "mine") { mineAt = Date.now(); return true; } return false; }, 5000, 10);
    await until(() => W.controlFrames(from).some((f) => f.mode === "observe"), 3000, 5);
    const fo = W.controlFrames(from).find((f) => f.mode === "observe");
    rounds.push({ round: i, settle_ms: r.desktop_watching_ms, web_granted_ms: r.web_granted_ms, web_demoted_ms: fo ? fo._at - t0 : null, desktop_mine_ms: mineAt ? mineAt - t0 : null, reason: fo?.reason ?? null });
  }
  const headless = (t) => t.sizes.some((s) => s.cols === 200 && s.rows === 120);
  const phase = (name) => { O.sizes.push({ phase: name, at: Date.now() }); };
  metrics.settle = {
    rounds: rounds.length,
    web_take_to_desktop_watching_ms: summary(rounds.map((r) => r.settle_ms)),
    web_take_granted_ms: summary(rounds.map((r) => r.web_granted_ms)),
    desktop_take_to_web_demoted_ms: summary(rounds.map((r) => r.web_demoted_ms)),
    desktop_take_to_desktop_mine_ms: summary(rounds.map((r) => r.desktop_mine_ms)),
    observer_saw_headless_size: headless(O),
    observer_size_frames: O.sizes.length,
  };
  writeFileSync(`${out}.settle-rounds.json`, JSON.stringify(rounds));
  const settleP95 = pct(rounds.map((r) => r.settle_ms), 95);
  record("N4. settle time over 50 takeovers: client take -> desktop watching p95 <= 1 s; every desktop take demotes the client (local_take); no headless reflow",
    rounds.length === 50 && rounds.every((r) => r.settle_ms !== null && r.web_demoted_ms !== null && r.reason === "local_take") && settleP95 !== null && settleP95 <= 1000 && !headless(O),
    JSON.stringify(metrics.settle));

  // ===== N5: the 50-round take race through the connector =====
  phase("N5");
  const B = new Term(A, CORE_ID, T, { name: "B" }); terms.push(B);
  await B.open();
  const race = [];
  let lastEpoch = 0n;
  // Start from "both watch": the client takes, then releases (control back to the desktop).
  for (let i = 0; i < 50; i++) {
    for (const t of [W, B]) if (t.mode === "control") { const f = t.frames.length; t.release(); await until(() => t.controlFrames(f).some((x) => x.mode === "observe"), 3000, 5); }
    await sleep(100);
    const fw = W.frames.length, fb = B.frames.length;
    W.take(); B.take();
    await until(() => [W, B].filter((t) => t.mode === "control").length === 1 && (W.controlFrames(fw).length + B.controlFrames(fb).length) >= 1, 4000, 5);
    await sleep(400);
    const doc = (await core.call("doc.get", { name: "rea.control" })).value;
    const entry = doc?.terminals?.[T];
    const holders = [W, B].filter((t) => t.mode === "control");
    const ep = BigInt(entry?.epoch ?? 0);
    race.push({ round: i, holders: holders.map((h) => h.name), entry_client_is: entry?.holder?.client === W.clientId ? "W" : entry?.holder?.client === B.clientId ? "B" : null, epoch_increased: ep > lastEpoch, w_frames: W.controlFrames(fw).length, b_frames: B.controlFrames(fb).length });
    lastEpoch = ep;
  }
  const raceOk = race.every((r) => r.holders.length === 1 && r.entry_client_is === r.holders[0] && r.epoch_increased);
  metrics.take_race = { rounds: race.length, exactly_one_holder: race.filter((r) => r.holders.length === 1).length, entry_matches: race.filter((r) => r.holders.length === 1 && r.entry_client_is === r.holders[0]).length, epochs_strictly_increasing: race.every((r) => r.epoch_increased), wins: { W: race.filter((r) => r.holders[0] === "W").length, B: race.filter((r) => r.holders[0] === "B").length } };
  writeFileSync(`${out}.race-rounds.json`, JSON.stringify(race));
  record("N5. 50-round take race through the connector: both clients take at once, exactly one holder each round, rea.control names it, epochs strictly increasing",
    raceOk && race.length === 50, JSON.stringify(metrics.take_race));
  for (const t of [W, B]) if (t.mode === "control" && t !== W) { const f = t.frames.length; t.release(); await until(() => t.controlFrames(f).some((x) => x.mode === "observe"), 3000, 5); }
  B.close();
  if (W.mode !== "control") await takeOnce(W);

  // ===== N6: input over the Hub's outbound budget =====
  phase("N6");
  const droppedBefore = (await A.call("GET", "/api/v2/sync/status")).json?.machines?.find((m) => m.machine_id === MD)?.input_dropped ?? 0;
  const e0 = W.errors.length;
  for (let i = 0; i < 1600; i++) W.type("z");
  await sleep(2000);
  const ms6 = (await A.call("GET", "/api/v2/sync/status")).json?.machines?.find((m) => m.machine_id === MD);
  const told = W.errors.slice(e0).filter((e) => e.code === "input_dropped");
  const online6 = connector(["status"]).json?.state === "online";
  metrics.over_budget = { frames_sent: 1600, input_dropped: (ms6?.input_dropped ?? 0) - droppedBefore, told: told.length, link_online: online6, still_control: W.mode === "control" };
  record("N6. input over the Hub's outbound budget (200/s, burst 1000) is dropped, counted (input_dropped) and the client told; never queued; the link stays up",
    metrics.over_budget.input_dropped > 0 && told.length >= 1 && online6 && W.closed === null, JSON.stringify(metrics.over_budget));
  await sleep(1500);

  // ===== N7: obs-1 and expiry: the holder's socket closes =====
  phase("N7");
  if (W.mode !== "control") await takeOnce(W);
  const sizeAtClose = await ptySize();
  const oSizes = O.sizes.length;
  const epochW = W.epoch;
  const tClose = Date.now();
  W.close();
  await sleep(2000);
  const kept = (await ptySize()) === sizeAtClose && (await deskControl(T)) === "theirs";
  let expiredAt = null;
  await until(async () => { const d = (await core.call("doc.get", { name: "rea.control" })).value; if (!d?.terminals?.[T]) { expiredAt = Date.now(); return true; } return false; }, 40000, 100);
  const mine7 = await until(async () => (await deskControl(T)) === "mine", 5000, 50);
  await sleep(1500);
  metrics.holder_gone = { pty_kept_after_close: kept, expiry_ms: expiredAt ? expiredAt - tClose : null, desktop_mine_after_expiry: mine7, observer_sizes_after_close: O.sizes.slice(oSizes), observer_saw_headless: headless(O), epoch_before: epochW };
  record("N7. obs-1: the holder's socket closes; its lease waits 30 s with the PTY at its size (channel kept), then expires and the desktop is back in control per ls ('mine'); no headless reflow (no desktop input sent)",
    kept && expiredAt !== null && expiredAt - tClose >= 29000 && expiredAt - tClose <= 34000 && mine7 && !headless(O), JSON.stringify(metrics.holder_gone));

  // ===== G9: the desktop window closes; the client keeps controlling =====
  phase("G9");
  const W2 = new Term(A, CORE_ID, T, { name: "W2", clientId: W.clientId }); terms.push(W2);
  await W2.open();
  await takeOnce(W2);
  const quit = await app.do("window.close", {}).catch((e) => ({ error: String(e) }));
  const appAlive = () => spawnSync("pgrep", ["-f", `^${APP}( |$)`]).status === 0;
  const gone = await until(() => !appAlive(), 15000, 300);
  guiRunning = !gone;
  const rec9 = await core.call("terminal.get", { terminal: T });
  const conn9 = connector(["status"]).json;
  const s9 = W2.stamps().length;
  const m9 = marker("closed");
  W2.type(m9);
  await sleep(3500);
  const scr9 = (await core.call("terminal.read", { terminal: T, lines: 200 })).text ?? "";
  const new9 = W2.stamps().slice(s9);
  metrics.window_closed = { app_exited: gone, core_terminal_live: rec9?.state, pid_same: rec9?.pid === rec0.pid, created_same: rec9?.created_ms === rec0.created_ms, connector: conn9?.state, client_mode: W2.mode, new_stamps: new9.length, typed_seen: scr9.includes(m9) };
  record("G9. the desktop window closes: the core and the connector keep running; the client keeps controlling (types), the marker keeps counting, pid and created_ms unchanged",
    gone && rec9?.state === "live" && rec9?.pid === rec0.pid && rec9?.created_ms === rec0.created_ms && conn9?.state === "online" && W2.mode === "control" && new9.length >= 2 && scr9.includes(m9),
    JSON.stringify(metrics.window_closed));

  // ===== N8: no replay after a cutproxy pause =====
  const docBefore = await core.call("doc.get", { name: "rea.control" });
  const epoch8 = W2.epoch;
  await proxy.pause();
  await sleep(300);
  const m8 = marker("paused");
  W2.type(m8);
  await sleep(1500);
  const held = await proxy.status();
  await proxy.cut("rst");
  const lostSeen = await until(() => W2.closed !== null || W2.frames.some((f) => f.type === "lost"), 10000, 50);
  await proxy.resume();
  const back = await until(() => connector(["status"]).json?.state === "online", 30000, 500);
  const W3 = new Term(A, CORE_ID, T, { name: "W3", clientId: W2.clientId, resumed: true, epoch: epoch8 }); terms.push(W3);
  await until(async () => { await W3.open(); if (W3.hello) return true; W3.closed = null; await sleep(500); return false; }, 20000, 0);
  await sleep(3000);
  const scr8 = (await core.call("terminal.read", { terminal: T, lines: 300 })).text ?? "";
  const docAfter = await core.call("doc.get", { name: "rea.control" });
  const m8b = marker("resumed");
  W3.type(m8b);
  const typed8 = await until(async () => ((await core.call("terminal.read", { terminal: T, lines: 200 })).text ?? "").includes(m8b), 4000, 100);
  const s8a = W3.stamps().length;
  await sleep(2500);
  metrics.no_replay = { held_in_proxy: held?.connections?.map((c) => ({ held_up: c.held_up, held_down: c.held_down })), client_lost: lostSeen, connector_back: back, resumed_mode: W3.hello?.mode, resumed_epoch_same: W3.hello?.lease?.epoch === epoch8, rea_control_version_same: docAfter.version === docBefore.version, paused_marker_on_screen: scr8.includes(m8), typed_after_resume: typed8, stamps_after_resume: W3.stamps().length - s8a };
  record("N8. no replay after a cutproxy pause: input typed while the connector link was paused never reaches the terminal after the cut; the client resumes its lease (same epoch, no write) and types again",
    lostSeen && back && !scr8.includes(m8) && W3.hello?.mode === "control" && W3.hello?.lease?.epoch === epoch8 && docAfter.version === docBefore.version && typed8 && metrics.no_replay.stamps_after_resume >= 1,
    JSON.stringify(metrics.no_replay));
  metrics.observer_size_frames = O.sizes.slice(0, 400);
  record("platform: Linux sandbox only (no Windows hardware here; the Windows connector is compiled in CI, not run in this gate)", true, "gate 15 Linux-to-web leg");
} catch (e) {
  record("run", false, e?.stack ?? String(e));
} finally {
  const teardown = [];
  const step = (name, f) => { try { const r = f(); teardown.push({ step: name, exit: r?.status ?? 0 }); } catch (e) { teardown.push({ step: name, error: String(e).slice(0, 160) }); } };
  for (const t of terms) t.close();
  core?.close();
  if (connectorPaired) step("connector stop", () => asDevice([CONN, "--home", APP_HOME, "stop", "--json"]));
  if (guiStarted) step("desktop stop", () => asDevice(["env", `APP=${APP}`, "bash", `${ROOT}/scripts/m06-gui.sh`, "stop", GUI]));
  if (proxy) { try { await proxy.close(); teardown.push({ step: "cutproxy close", exit: 0 }); } catch (e) { teardown.push({ step: "cutproxy close", error: String(e).slice(0, 160) }); } }
  step("hub stop", () => spawnSync("bash", [SBX, "hub-stop", RUN], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 }));
  step("core stop", () => spawnSync("bash", [SBX, "core-stop", RUN, DEV], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 }));
  step("destroy", () => spawnSync("bash", [SBX, "destroy", RUN], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 }));
  step("gui folder removed", () => rmSync(GUI_DIR, { recursive: true, force: true }));
  try { host.after = JSON.parse(sandbox(["snapshot"])); } catch (e) { host.after = { error: String(e) }; }
  const left = spawnSync("bash", ["-c", `pgrep -af 'rea-m08-${RUN}-|${SB_ROOT}|Xvfb :${display}' | grep -v pgrep || true`], { encoding: "utf8" }).stdout.trim();
  host.identical = JSON.stringify(host.before) === JSON.stringify(host.after);
  const strictOf = (x) => JSON.stringify({ strict: x?.strict, runtime: x?.person_core_runtime, state: x?.person_core_state });
  host.strict_identical = strictOf(host.before) === strictOf(host.after);
  host.leftover_processes = left ? redact(left).split("\n").length : 0;
  const passed = results.filter((x) => x.result === "PASS").length, failed = results.length - passed;
  const doc = {
    slice: "S10", suite: "scripts/m08/s10-control-e2e.mjs", label: "newly executed", started, finished: stamp(),
    command: `M08_SANDBOX_ROOT=<repo>/.tools/m08/s10 node scripts/m08/s10-control-e2e.mjs ${port} ${display} <out>`,
    desktop: "<repo>/target/linux/x86_64-unknown-linux-gnu/release/herdr-app (copied into the sandbox)", connector: process.env.GUI_CONNECTOR ? "<GUI_CONNECTOR> (copied into the sandbox)" : "<repo>/connector/target/debug/herdr-rea-connector (copied into the sandbox; it holds whichever feature set cargo built last)", connector_build: host.connector_build ?? null, gateway: "<repo>/gateway/target/debug/herdr-rea-gateway",
    platform: "Linux (Xvfb sandbox); no Windows hardware",
    passed, failed, results, metrics,
    not_verified: [
      "gate 15 desktop-typing leg: desktop keystrokes reaching the PTY after a desktop take (N3) or after an expiry (N7). N3 sends terminal.paste with a marker set by xsel; under Xvfb the marker never reached the screen (metrics.desktop_take.desktop_paste_on_screen), so it is reported, not checked. Desktop control is shown only by ls 'mine' and by the PTY sizing.",
    ],
    teardown, host_snapshot_identical: host.identical, person_core_sockets_and_state_unchanged: host.strict_identical, host_snapshot_diff: host.identical ? null : redact(JSON.stringify({ before: host.before, after: host.after })).slice(0, 2000), leftover_processes: host.leftover_processes,
  };
  writeFileSync(out, JSON.stringify(doc, null, 1));
  console.log(`${passed} passed, ${failed} failed; teardown ${JSON.stringify(teardown)}; host snapshot identical: ${host.identical} (person's core: ${host.strict_identical}); leftover processes: ${host.leftover_processes}`);
  process.exit(failed ? 1 : 0);
}
