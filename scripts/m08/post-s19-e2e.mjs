// HERDR REA M08 post-S19: the gate 13, 21 and 22 legs S19 left untested, end to end with the REAL
// release desktop (Xvfb, its own sandbox device and core session), its REAL connector (file key
// store, linked to the Hub through cutproxy) and a sandbox Hub. Pattern: s8-workspace-e2e.mjs and
// s10-control-e2e.mjs (same sandbox guards, same teardown and host snapshots).
//
//   M08_SANDBOX_ROOT=<repo>/.tools/m08/ps heavy.sh 2400 node scripts/m08/post-s19-e2e.mjs <port> <display> <out.json>
//
// Sandbox run "ps": device d (desktop + connector, core session rea-m08-ps-d, Xvfb :<display>) and
// device hub (the Hub and its own core). Shells started here use scripts/m08/neutral-shell.sh
// (no rc files, empty HISTFILE). Nothing of the person's is used.
//
// Gate 13 (shared tabs and panes):
//   13a  a web "split down" (POST /terminals place.split direction down) appears on the desktop
//        (two terminals in the tab), as a column in the core's document, and the desktop keeps it a
//        column when it writes its own layout next (a desktop rename of that tab);
//   13b  desktop changes reach the web (GET /api/v2/machines/{id}/workspace, what the web renders,
//        after a sync event): a new space, a new tab, a split down, a split right, a tab rename, a
//        pane close and a tab close.
// Gate 22 (TM-23 counted marker, Hub and connector layers; the browser layer is
//   web/e2e/m08-replay.spec.ts): a marker command `echo <M> >> <file>` typed ONCE by a
//   rea-terminal.v2 client into a desktop terminal; then
//   22a  connector link: cutproxy paused, a second marker typed and a terminal.start sent while
//        paused, the link cut (rst) and resumed: nothing paused is delivered or started later;
//   22b  Hub: the Hub restarts; the stored terminal.start op_id is sent again (stored answer, no
//        second terminal) and with a stale issued_at (409 expired);
//   22c  client: the stream is dropped and re-attached (resumed=1, same client_id and epoch) like
//        a browser reconnect, then like a reload (new client);
//   after each: the marker occurs exactly once in the file; a fresh marker typed at the end lands
//   once (the path still works).
// Gate 21 (offline recovery):
//   21a  offline desktop layout edits: the connector stops; a web edit answers 503 machine_offline
//        (not queued); the desktop renames a space, makes a tab and splits it while offline; the
//        Hub keeps its stale cache; on reconnect the snapshot replaces the cache (the desktop's
//        edits shown, the refused web edit never applied), desktop and core agree, the web can
//        edit again (docs/SYNC-CONFLICT-RESOLUTION.md "Offline cases");
//   21b  core restart: the device core stops (lost: connector core 'down', the attached stream
//        gets `lost`, the Hub drops the core's terminals, ops answer 503) and starts again
//        (restarted: same core id, no identity conflict, re-snapshot, the kept terminal back with
//        a new pid and nothing re-run, the marker still once), the desktop window kept.
// Everything started is stopped and the run destroyed at the end; host snapshots before/after
// (the snapshot holds ~/.bash_history's size and mtime).
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, realpathSync, rmSync, symlinkSync, writeFileSync } from "node:fs";
import net from "node:net";
import { dirname, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";
import { pct, until, sleep } from "./measure.mjs";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const HOME = process.env.HOME ?? "/nonexistent";
const SBX = `${ROOT}/scripts/m08-sandbox.sh`;
const CORE_BIN = `${ROOT}/.tools/vendor-core-linux/0.1.22/herdr-core`;
const NEUTRAL = `${ROOT}/scripts/m08/neutral-shell.sh`;
const SB_ROOT = process.env.M08_SANDBOX_ROOT;
const RUN = "ps", DEV = "d", GUI = `${RUN}-${DEV}`;
const [port, display, out] = process.argv.slice(2);
if (!port || !display || !out || !SB_ROOT) {
  console.error("usage: M08_SANDBOX_ROOT=<root> node scripts/m08/post-s19-e2e.mjs <port> <display> <out.json>");
  process.exit(2);
}
if (resolve(SB_ROOT) !== `${ROOT}/.tools/m08/ps`) { console.error("M08_SANDBOX_ROOT must be <repo>/.tools/m08/ps"); process.exit(2); }
const APPDIR = `${SB_ROOT}/app`;
const APP = `${APPDIR}/herdr-app`;
const CONN = `${APPDIR}/herdr-rea-connector`;
const GW = `${SB_ROOT}/bin/herdr-rea-gateway`;
const DEVDIR = `${SB_ROOT}/${RUN}/${DEV}`;
const GUI_DIR = `${ROOT}/.tools/gui/${GUI}`;
const APP_HOME = `${GUI_DIR}/home`;
const SOCK = `${APP_HOME}/herdr-app.sock`;
const PW = "post-s19 sandbox owner passphrase";
const env = { ...process.env, M08_SANDBOX_ROOT: SB_ROOT, SHELL: NEUTRAL, HISTFILE: "" };

const results = [];
const metrics = {};
const redact = (s) => String(s).split(ROOT).join("<repo>").split(HOME).join("~")
  .replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{43}(?![A-Za-z0-9_-])/g, "<b64u-key>").replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{86}(?![A-Za-z0-9_-])/g, "<b64u-sig>");
const record = (name, ok, detail = "") => {
  detail = redact(typeof detail === "string" ? detail : JSON.stringify(detail));
  results.push({ check: name, result: ok ? "PASS" : "FAIL", detail: detail.slice(0, 900) });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? ": " + detail.slice(0, 300) : ""}`);
};
const CROCK = "0123456789abcdefghjkmnpqrstvwxyz";
const crock = (n) => Array.from(randomBytes(n), (b) => CROCK[b & 31]).join("");
const opId = () => "op_" + crock(26);
const newClientId = () => "cl_" + crock(26);
const hexId = (p) => p + randomBytes(16).toString("hex");
const stamp = () => new Date().toISOString();

// ---- the sandbox --------------------------------------------------------------------------------
const sandbox = (args, extra = {}, opts = {}) => execFileSync("bash", [SBX, ...args], { cwd: ROOT, env: { ...env, ...extra }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 120000, ...opts });
const sandboxRc = (args, extra = {}) => spawnSync("bash", [SBX, ...args], { cwd: ROOT, env: { ...env, ...extra }, encoding: "utf8", timeout: 120000 });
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
    c.buf = Buffer.alloc(0); c.pending = new Map(); c.nextId = 1; c.hello = null; c.dead = false;
    c.proc = spawn(j.hc, ["connect"], { env: e, stdio: ["pipe", "pipe", "ignore"] });
    c.proc.stdin.on("error", () => {});
    c.proc.on("exit", () => { c.dead = true; for (const w of c.pending.values()) w.rej(new Error("hc connect ended")); c.pending.clear(); });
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
    if (this.dead) return Promise.reject(new Error("hc connect ended"));
    const id = this.nextId++;
    const body = Buffer.from(JSON.stringify({ jsonrpc: "2.0", id, method, params }));
    const h = Buffer.alloc(9); h.writeUInt32LE(0, 0); h[4] = 0; h.writeUInt32LE(body.length, 5);
    return new Promise((res, rej) => { this.pending.set(id, { res, rej }); this.proc.stdin.write(Buffer.concat([h, body])); setTimeout(() => { if (this.pending.delete(id)) rej(new Error(`${method}: no reply`)); }, 15000); });
  }
  close() { try { this.proc.kill(); } catch {} }
}

// ---- the desktop's control socket (what `herdr-app do|ls|status` sends) -------------------------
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
const lsSpace = (ls, id) => (ls?.spaces ?? []).find((s) => s.id === id);
const lsTab = (ls, sid, tid) => lsSpace(ls, sid)?.tabs?.find((t) => t.id === tid);

// ---- layout documents ---------------------------------------------------------------------------
const findNode = (n, id) => { if (!n || typeof n !== "object") return null; if (n.id === id) return n; for (const c of n.children ?? []) { const f = findNode(c, id); if (f) return f; } return null; };
const panesOf = (n, acc = []) => { if (!n || typeof n !== "object") return acc; if (n.type === "block") acc.push(n); for (const c of n.children ?? []) panesOf(c, acc); return acc; };
/** Panes are "block" nodes (protocol herdr_app.rs pane()). The containers (non-block nodes below the tab root) and their axis, outermost first. */
const containersOf = (n, acc = [], depth = 0) => { if (!n || typeof n !== "object") return acc; if (depth > 0 && n.type !== "block") acc.push({ id: n.id, type: n.type, panes: panesOf(n).map((p) => p.id) }); for (const c of n.children ?? []) containersOf(c, acc, depth + 1); return acc; };
const docSpace = (v, sid) => (v?.spaces ?? []).find((s) => s.id === sid);
const docTab = (v, sid, tid) => docSpace(v, sid)?.tabs?.find((t) => t.id === tid);

// ---- the owner's HTTP client, the sync socket and terminal sockets -------------------------------
function owner(base) {
  const origin = new URL(base).origin;
  const c = { base, origin, cookie: "", csrf: "" };
  c.call = async (method, path, body, extraHeaders = {}) => {
    const h = { origin, ...extraHeaders };
    if (body !== undefined) h["content-type"] = "application/json";
    if (c.cookie) h.cookie = c.cookie;
    if (c.csrf) h["x-csrf-token"] = c.csrf;
    try {
      const r = await fetch(base + path, { method, headers: h, body: body === undefined ? undefined : JSON.stringify(body), signal: AbortSignal.timeout(90000) });
      let json = null;
      try { json = await r.json(); } catch {}
      return { status: r.status, json, headers: r.headers };
    } catch (e) { return { status: 0, json: { error: { code: "fetch_failed", message: String(e).slice(0, 120) } }, headers: new Headers() }; }
  };
  c.login = async () => {
    const r = await c.call("POST", "/api/v1/auth/login", { username: "owner", password: PW });
    c.cookie = (r.headers.get("set-cookie") || "").split(";")[0]; c.csrf = r.json?.csrf;
    return r.status;
  };
  return c;
}
function syncSocket(c) {
  const sock = new WebSocket(c.base.replace(/^http/, "ws") + "/api/v2/events", { protocols: ["rea-sync.v1"], headers: { origin: c.origin, cookie: c.cookie } });
  const s = { sock, msgs: [], closed: null };
  sock.onmessage = (e) => { if (typeof e.data === "string") { const m = JSON.parse(e.data); m._at = Date.now(); s.msgs.push(m); if (s.msgs.length > 20000) s.msgs.splice(0, 10000); } };
  sock.onclose = (e) => (s.closed = e.code);
  sock.onerror = () => {};
  s.open = new Promise((res) => { sock.onopen = () => res(true); setTimeout(() => res(false), 8000); });
  s.subscribe = () => sock.send(JSON.stringify({ type: "subscribe", since: null, topics: [] }));
  return s;
}
/** A rea-terminal.v2 client (what a browser tab does). */
class Term {
  constructor(o, coreId, address, { mode = "auto", fit = "keep", resumed = false, epoch = null, clientId = newClientId(), cols = 100, rows = 30 } = {}) {
    Object.assign(this, { o, coreId, address, modeAsked: mode, fit, resumed, epochAsked: epoch, clientId, cols, rows });
    this.frames = []; this.out = ""; this.hello = null; this.mode = null; this.epoch = null; this.closed = null; this.sentBytes = 0;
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
      } else {
        this.out += Buffer.from(e.data).toString("utf8");
        if (this.out.length > 400000) this.out = this.out.slice(-200000);
      }
    };
    this.sock.onclose = (e) => (this.closed = { code: e.code, reason: e.reason, at: Date.now() });
    this.sock.onerror = () => {};
    return until(() => this.hello !== null || this.closed !== null, 15000, 10).then(() => this.hello);
  }
  type(text) { if (this.sock?.readyState === 1) { this.sock.send(Buffer.from(text)); this.sentBytes += Buffer.byteLength(text); return true; } return false; }
  send(m) { if (this.sock?.readyState === 1) this.sock.send(JSON.stringify(m)); }
  take() { this.send({ type: "take" }); }
  close() { try { this.sock?.close(); } catch {} }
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
function connectorBuild(p) {
  const bin = readFileSync(p), needle = Buffer.from("rea-fake-agentpermission");
  let n = 0;
  for (let i = bin.indexOf(needle); i !== -1; i = bin.indexOf(needle, i + 1)) n++;
  return { sha256: createHash("sha256").update(bin).digest("hex"), test_adapter_strings: n, feature_set: n ? "test-adapters" : "default" };
}
const sha = (p) => createHash("sha256").update(readFileSync(p)).digest("hex");
/** What the connector and the Hub say at a point of the run (for a failed check's diagnosis). */
const tail = (p, n) => { try { return redact(readFileSync(p, "utf8").split("\n").slice(-n).join("\n")); } catch { return null; } };
const diag = (label) => {
  const st = connector(["status"]).json;
  metrics.diagnostics ??= {};
  metrics.diagnostics[label] = { at: stamp(), connector_status: st ? { state: st.state, core: st.core ?? null, running: st.running, error: st.error ?? null, held: st.held ?? null, since_ms: st.since_ms } : null,
    connector_log_tail: tail(`${APP_HOME}/connector/connector.log`, 25), hub_log_tail: tail(`${SB_ROOT}/${RUN}/hub/hub/gateway.log`, 25) };
};

// ---- the run ------------------------------------------------------------------------------------
let core = null, sync = null, guiStarted = false, connectorPaired = false, proxy = null;
const terms = [];
const started = stamp();
const host = {};
const srcApp = process.env.GUI_APP ?? `${ROOT}/target/linux/x86_64-unknown-linux-gnu/release/herdr-app`;
const srcConn = process.env.GUI_CONNECTOR ?? `${ROOT}/connector/target/debug/herdr-rea-connector`;
const srcGw = process.env.GUI_GATEWAY ?? `${ROOT}/gateway/target/debug/herdr-rea-gateway`;
try {
  for (const [what, p] of [["desktop (release)", srcApp], ["connector", srcConn], ["gateway", srcGw]]) if (!existsSync(p)) throw new Error(`no ${what} at ${p}`);
  if (existsSync(`/tmp/.X11-unix/X${display}`)) throw new Error(`display :${display} is in use`);
  try { sandbox(["destroy", RUN]); } catch {}
  rmSync(GUI_DIR, { recursive: true, force: true });
  host.before = JSON.parse(sandbox(["snapshot"]));
  mkdirSync(APPDIR, { recursive: true }); mkdirSync(dirname(GW), { recursive: true });
  copyFileSync(srcApp, APP); copyFileSync(srcConn, CONN); copyFileSync(srcGw, GW);
  for (const p of [APP, CONN, GW]) chmodSync(p, 0o755);
  host.programs = { desktop_sha256: sha(APP), gateway_sha256: sha(GW) };
  host.connector_build = connectorBuild(CONN);

  // ===== the Hub, cutproxy in front of it for the connector, the desktop's core, pairing =====
  sandbox(["core-start", RUN, DEV]);
  const info = JSON.parse(sandbox(["hub-start", RUN, String(port)], { REA_GW_BIN: GW, REA_HUB_CONNECTORS: "1", REA_HUB_NAME: "Post-S19 Sandbox Hub" }).trim().split("\n").pop());
  const A = owner(info.hub);
  const token = readFileSync(info.setup_token_file, "utf8").trim();
  const setup = await A.call("POST", "/api/v1/setup", { token, username: "owner", password: PW });
  const login = await A.login();
  const reauth = (await A.call("POST", "/api/v2/auth/reauth", { password: PW })).status;
  const on = (await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true })).status;
  proxy = await startProxy(`127.0.0.1:${new URL(info.hub).port}`);
  const viaProxy = `http://127.0.0.1:${proxy.port}`;
  record("sandbox Hub up (owner, step-up, desktop connections on); cutproxy in front of it for the connector link",
    setup.status === 200 && login === 200 && reauth === 200 && on === 200 && proxy.port > 0, `${setup.status} ${login} ${reauth} ${on}`);
  core = await CoreClient.open();
  const CORE_ID = core.hello.core.id;
  mkdirSync(APP_HOME, { recursive: true });
  const win = await A.call("POST", "/api/v2/pairing/windows");
  const pair = connector(["pair", "--hub", viaProxy, "--code", win.json?.code ?? "", "--name", "PS Desk", "--key-store", "file", "--allow-insecure-loopback"]);
  connectorPaired = true;
  const ap = await A.call("POST", `/api/v2/pairing/requests/${pair.json?.request_id}/approve`, { fingerprint_confirmed: true });
  const MD = ap.json?.machine_id;
  await until(() => readJson(`${APP_HOME}/connector/device.json`) !== null, 15000, 200);
  const pol = connector(["policy", "set", "capabilities.start=true", "capabilities.end=true", "capabilities.control=true"]);
  let st = null;
  await until(() => (st = connector(["status"]).json)?.state === "online", 20000, 300);
  const rv = await A.call("POST", `/api/v2/machines/${MD}/review`, { accept: true });
  record("the real connector pairs through the proxy (file key store), goes online (start, end and control allowed); the owner reviews the machine",
    pair.code === 0 && ap.status === 200 && st?.state === "online" && pol.code === 0 && rv.status === 200, `${pair.code} ${ap.status} ${st?.state} ${pol.code} ${rv.status} ${JSON.stringify(pair.json?.error ?? null)}`);
  if (!(pair.code === 0 && st?.state === "online")) throw new Error("setup: the connector is not online; stopping");

  // ===== the real desktop on Xvfb =====
  writeFileSync(`${APP_HOME}/shared.json`, JSON.stringify({ "frame.welcomed": "skipped" }));
  const appVersion = (readFileSync(`${ROOT}/Cargo.toml`, "utf8").match(/^version\s*=\s*"([^"]+)"/m) ?? [])[1] ?? "0.6.0";
  writeFileSync(`${APP_HOME}/update-notes.json`, JSON.stringify({ last_run: appVersion, presented: [] }));
  const mediaUrls = [...new Set([...readFileSync(`${ROOT}/CHANGELOG.md`, "utf8").matchAll(/!\[[^\]]*\]\((https?:\/\/[^)\s]+)\)/g)].map((m) => m[1]))];
  mkdirSync(`${APP_HOME}/update-notes-media`, { recursive: true });
  for (const u of mediaUrls) writeFileSync(`${APP_HOME}/update-notes-media/${createHash("sha256").update(u).digest("hex")}`, "placeholder: not downloaded in tests\n");
  // The window and the device core share one set of XDG folders, as on a real computer: m06-gui.sh
  // gives the window its own, so they are linked to the device's. Otherwise a core the window starts
  // again (after 21b's stop) would read another state folder and come back as a new core identity.
  mkdirSync(`${GUI_DIR}/xdg`, { recursive: true });
  for (const x of ["config", "data", "state", "cache"]) { mkdirSync(`${DEVDIR}/${x}`, { recursive: true }); symlinkSync(`${DEVDIR}/${x}`, `${GUI_DIR}/xdg/${x}`); }
  const g = asDevice(["env", "-u", "HERDR_RELEASES_URL", "-u", "HERDR_NOTES_MEDIA_DIR", `APP=${APP}`, `SHELL=${NEUTRAL}`, "HISTFILE=", "DO_NOT_TRACK=1", "HERDR_TELEMETRY=0", "bash", `${ROOT}/scripts/m06-gui.sh`, "start", GUI, "x11", "1280x800", "1", String(display)], { timeout: 90000 });
  guiStarted = g.status === 0;
  if (!guiStarted) throw new Error(`gui start: ${redact(g.stderr)}`);
  await until(async () => Array.isArray((await app.ls()).spaces), 60000, 500);
  for (let i = 0; i < 3 && (await app.status()).overlays?.some((o) => o !== "toast"); i++) await app.do("overlay.close", {});
  await app.do("space.new", { name: "ps desk", focus: true });
  let S = null;
  await until(async () => (S = (await app.ls()).spaces.find((s) => s.name === "ps desk")) && S.tabs?.[0]?.terminals?.length > 0, 15000, 200);
  sync = syncSocket(A);
  await sync.open; sync.subscribe();
  await until(() => sync.msgs.some((m) => m.type === "snapshot"), 8000, 20);
  const ws = async () => (await A.call("GET", `/api/v2/machines/${MD}/workspace`)).json;
  const ws0 = await ws();
  record("the release desktop runs in its device; its new space reaches the Hub's live workspace (editable)",
    !!S && ws0?.source === "live" && ws0?.editable === true && !!docSpace(ws0?.value, S.id), `${ws0?.source} editable=${ws0?.editable}`);
  const ops = (edits) => A.call("POST", `/api/v2/machines/${MD}/workspace/ops`, { op_id: opId(), issued_at: Date.now(), base_version: null, edits });
  const startBody = (place, name, op = opId(), issued = Date.now()) => ({ op_id: op, issued_at: issued, client_id: newClientId(), kind: "shell", cols: 100, rows: 30, name, place });
  const startT = (body) => A.call("POST", `/api/v2/machines/${MD}/terminals`, body);
  const docNow = async () => (await core.call("doc.get", { name: "herdr-app" })).value;
  const onDesktop = async (pred, ms = 5000) => { const t0 = Date.now(); const ok = await until(async () => pred(await app.ls()), ms, 100); return { ok, ms: Date.now() - t0 }; };
  /** Desktop change -> web: the sync event for this machine's workspace, then GET workspace shows it. */
  const onWeb = async (pred, ms = 5000) => {
    const t0 = Date.now(), from = sync.msgs.length;
    let ev = null, ok = false;
    ok = await until(async () => {
      if (ev === null) { const e = sync.msgs.slice(from).find((m) => m.type === "event" && m.topic === "workspaces" && m.key === MD); if (e) ev = e._at - t0; }
      return ev !== null && pred((await ws())?.value);
    }, ms, 40);
    return { ok, event_ms: ev, visible_ms: Date.now() - t0 };
  };

  // ================================ GATE 13 ================================
  // 13a. web split down -> desktop
  const SW = hexId("sp"), TW = hexId("tb"), P1 = hexId("p"), P2 = hexId("p"), CW = hexId("s");
  let r = await startT(startBody({ new_space: { space_id: SW, name: "ps web space", folder: "", tab_id: TW, tab_name: "web tab", pane_id: P1 } }, "psweb1"));
  const w1 = r.json?.ref?.split("/")[1];
  let d = await onDesktop((ls) => lsTab(ls, SW, TW)?.terminals?.some((t) => t.terminal === w1 && t.pane === P1));
  record("13a-0. web new space appears on the desktop", r.status === 200 && r.json?.placed === true && d.ok, `${r.status} ${d.ms} ms`);
  let t0 = Date.now();
  r = await startT(startBody({ split: { tab_id: TW, target_pane_id: P1, direction: "down", pane_id: P2, container_id: CW } }, "psweb2"));
  const w2 = r.json?.ref?.split("/")[1];
  d = await onDesktop((ls) => { const t = lsTab(ls, SW, TW); return t?.terminals?.length === 2 && t.terminals.some((x) => x.terminal === w2 && x.pane === P2) && t.terminals.some((x) => x.terminal === w1 && x.pane === P1); });
  metrics.web_split_down_to_desktop_ms = Date.now() - t0;
  let doc = await docNow();
  let cw = findNode(docTab(doc, SW, TW)?.root, CW);
  record("13a. web 'split down' (place.split direction down) appears on the desktop: two terminals in the tab (herdr-app ls)",
    r.status === 200 && r.json?.placed === true && d.ok, `${r.status} ${JSON.stringify(r.json).slice(0, 140)} ${metrics.web_split_down_to_desktop_ms} ms`);
  record("13a-2. the core's document holds the split as a column container with both panes (down = column)",
    cw?.type === "column" && JSON.stringify(panesOf(cw).map((p) => p.id)) === JSON.stringify([P1, P2]), JSON.stringify(containersOf(docTab(doc, SW, TW)?.root)));
  // The desktop writes its own model of that tab next: a column stays a column.
  const v0 = (await core.call("doc.get", { name: "herdr-app" })).version;
  await app.do("tab.rename", { id: TW, name: "split down kept" });
  await until(async () => docTab(await docNow(), SW, TW)?.name === "split down kept", 5000, 100);
  const after = await core.call("doc.get", { name: "herdr-app" });
  cw = findNode(docTab(after.value, SW, TW)?.root, CW);
  const deskTab = lsTab(await app.ls(), SW, TW);
  record("13a-3. after the desktop writes its own layout (a desktop tab rename), the split is still a column of the same two panes: the desktop shows it down, not right",
    after.version > v0 && cw?.type === "column" && JSON.stringify(panesOf(cw).map((p) => p.id)) === JSON.stringify([P1, P2]) && deskTab?.terminals?.length === 2,
    `version ${v0}->${after.version} ${JSON.stringify(containersOf(docTab(after.value, SW, TW)?.root))}`);
  const webAfter = await ws();
  record("13a-4. the web sees the desktop's rename of the web-made tab and the column", docTab(webAfter?.value, SW, TW)?.name === "split down kept" && findNode(docTab(webAfter?.value, SW, TW)?.root, CW)?.type === "column", `${docTab(webAfter?.value, SW, TW)?.name}`);

  // 13b. desktop tab and pane changes -> web
  const desk = {};
  await app.do("space.select", { id: S.id });
  let res = await app.do("tab.new", { space: S.id, name: "desk tab two", focus: true });
  let T2 = null, T2pane = null, T2term = null;
  await until(async () => { const t = lsSpace(await app.ls(), S.id)?.tabs?.find((x) => x.name === "desk tab two"); if (t?.terminals?.length) { T2 = t.id; T2pane = t.terminals[0].pane; T2term = t.terminals[0].terminal; return true; } return false; }, 10000, 100);
  let wv = await onWeb((v) => docTab(v, S.id, T2)?.name === "desk tab two" && panesOf(docTab(v, S.id, T2)?.root).length === 1);
  desk.new_tab = wv;
  const views = (await A.call("GET", `/api/v2/terminals?machine=${MD}`)).json ?? [];
  const tv = Array.isArray(views) ? views.find((x) => x.address === T2term) : null;
  record("13b-1. a desktop new tab appears on the web (sync event, then the workspace has the tab with its pane) and its terminal is listed there",
    !!T2 && wv.ok && !!tv, `${JSON.stringify(res).slice(0, 80)} ${JSON.stringify(wv)} view=${tv?.state ?? null}`);
  res = await app.do("pane.split", { direction: "down", pane: T2pane });
  wv = await onWeb((v) => { const c = containersOf(docTab(v, S.id, T2)?.root); return panesOf(docTab(v, S.id, T2)?.root).length === 2 && c.some((x) => x.type === "column" && x.panes.length === 2); });
  desk.split_down = wv;
  const lsT2 = lsTab(await app.ls(), S.id, T2);
  record("13b-2. a desktop split down appears on the web as a column of two panes", wv.ok && lsT2?.terminals?.length === 2, `${JSON.stringify(res).slice(0, 80)} ${JSON.stringify(wv)} ${JSON.stringify(containersOf(docTab((await ws())?.value, S.id, T2)?.root))}`);
  const P3 = lsT2?.terminals?.find((t) => t.pane !== T2pane)?.pane;
  res = await app.do("pane.split", { direction: "right", pane: P3 });
  wv = await onWeb((v) => { const c = containersOf(docTab(v, S.id, T2)?.root); return panesOf(docTab(v, S.id, T2)?.root).length === 3 && c.some((x) => x.type === "row" && x.panes.includes(P3) && x.panes.length === 2); });
  desk.split_right = wv;
  record("13b-3. a desktop split right of the lower pane appears on the web as a row inside the column (three panes)", wv.ok, `${JSON.stringify(res).slice(0, 80)} ${JSON.stringify(wv)} ${JSON.stringify(containersOf(docTab((await ws())?.value, S.id, T2)?.root))}`);
  res = await app.do("tab.rename", { id: T2, name: "desk tab renamed" });
  wv = await onWeb((v) => docTab(v, S.id, T2)?.name === "desk tab renamed");
  desk.tab_rename = wv;
  record("13b-4. a desktop tab rename appears on the web", wv.ok, JSON.stringify(wv));
  const lsT2b = lsTab(await app.ls(), S.id, T2);
  const P4 = lsT2b?.terminals?.find((t) => t.pane !== T2pane && t.pane !== P3)?.pane;
  const T4term = lsT2b?.terminals?.find((t) => t.pane === P4)?.terminal;
  res = await app.do("pane.close", { pane: P4 });
  wv = await onWeb((v) => { const ps = panesOf(docTab(v, S.id, T2)?.root).map((p) => p.id); return ps.length === 2 && !ps.includes(P4); }, 8000);
  desk.pane_close = wv;
  record("13b-5. a desktop pane close appears on the web (two panes left, the closed one gone)", !!P4 && wv.ok, `${JSON.stringify(res).slice(0, 120)} ${JSON.stringify(wv)} closed terminal ${T4term}`);
  res = await app.do("tab.close", { id: T2, confirmed: true });
  wv = await onWeb((v) => !!docSpace(v, S.id) && !docTab(v, S.id, T2), 8000);
  desk.tab_close = wv;
  record("13b-6. a desktop tab close appears on the web (the tab is gone from the space)", wv.ok, `${JSON.stringify(res).slice(0, 120)} ${JSON.stringify(wv)}`);
  res = await app.do("space.new", { name: "ps desk two", focus: false });
  let S2 = null;
  await until(async () => !!(S2 = (await app.ls()).spaces.find((s) => s.name === "ps desk two")), 10000, 100);
  wv = await onWeb((v) => !!docSpace(v, S2?.id));
  desk.new_space = wv;
  record("13b-7. a desktop new space appears on the web", !!S2 && wv.ok, JSON.stringify(wv));
  metrics.desktop_to_web = desk;
  const vis = Object.values(desk).map((x) => x.visible_ms);
  metrics.desktop_to_web_visible_ms = { n: vis.length, max: Math.max(...vis), p50: pct(vis, 50) };

  // ================================ GATE 22: TM-23 counted marker ================================
  const F = `${DEVDIR}/tm23-${crock(6)}.txt`;
  const MA = `tm23a${crock(8)}`, MB = `tm23b${crock(8)}`, MC = `tm23c${crock(8)}`, MD2 = `tm23d${crock(8)}`;
  const count = (m) => { try { return readFileSync(F, "utf8").split("\n").filter((l) => l === m).length; } catch { return 0; } };
  const counts = () => ({ A: count(MA), B: count(MB), C: count(MC), D: count(MD2) });
  const ST = hexId("sp"), TT = hexId("tb"), PT = hexId("p");
  const OPX = opId(), startX = startBody({ new_space: { space_id: ST, name: "ps tm23", folder: "", tab_id: TT, tab_name: "tm23", pane_id: PT } }, "pstm23", OPX);
  r = await startT(startX);
  const X = r.json?.ref?.split("/")[1];
  const startXAnswer = { status: r.status, placed: r.json?.placed, ref: r.json?.ref };
  let W = new Term(A, CORE_ID, X); terms.push(W);
  await W.open();
  if (W.mode !== "control") { W.take(); await until(() => W.mode === "control", 8000, 50); }
  await sleep(800);
  W.type(`echo ${MA} >> ${F}\r`);
  const aOnce = await until(() => count(MA) === 1, 8000, 100);
  await sleep(1500);
  const tm23 = { file: "<sandbox device>/tm23-<id>.txt", typed_once: { marker: "A", bytes: W.sentBytes, mode: W.mode, after_typing: counts() } };
  record("22-0. the marker command is typed once by a controlling client (rea-terminal.v2) into a desktop terminal through the Hub and the connector: it ran once",
    r.status === 200 && W.mode === "control" && aOnce && count(MA) === 1, JSON.stringify({ start: startXAnswer, mode: W.mode, counts: counts() }));
  const epochA = W.epoch;

  // 22a. connector link: paused, typed and started while paused, cut, resumed.
  await proxy.pause();
  await sleep(300);
  W.type(`echo ${MB} >> ${F}\r`);
  const OPS = opId();
  const pausedBody = startBody({ new_tab: { space_id: ST, tab_id: hexId("tb"), tab_name: "paused", pane_id: hexId("p") } }, "pspaused", OPS);
  const pausedStartP = startT(pausedBody);
  await sleep(2000);
  const held = await proxy.status();
  await proxy.cut("rst");
  const lostA = await until(() => W.closed !== null || W.frames.some((f) => f.type === "lost"), 15000, 50);
  await proxy.resume();
  const backA = await until(() => connector(["status"]).json?.state === "online", 40000, 500);
  const pausedStart = await pausedStartP;
  let W2 = new Term(A, CORE_ID, X, { clientId: W.clientId, resumed: true, epoch: epochA }); terms.push(W2);
  await until(async () => { await W2.open(); if (W2.hello) return true; W2.closed = null; await sleep(500); return false; }, 20000, 0);
  await sleep(4000);
  const listOp = async (op) => { try { const l = await core.call("terminal.list", { labels: { "rea.op": op } }); return (l?.terminals ?? []).length; } catch { return null; } };
  const pausedStartTerminals = await listOp(OPS);
  // The client's own resend of the identical body (what a client does after a lost reply): the stored answer or 409 expired; never a second run.
  const pausedAgain = await startT(pausedBody);
  await sleep(1500);
  const pausedAfterResend = await listOp(OPS);
  tm23.connector_leg = { held_in_proxy: held?.connections?.map((c) => ({ held_up: c.held_up, held_down: c.held_down })), client_lost: lostA, connector_back: backA, paused_start_answer: { status: pausedStart.status, code: pausedStart.json?.error?.code ?? null, placed: pausedStart.json?.placed ?? null }, terminals_with_paused_op: pausedStartTerminals, identical_body_resent: { status: pausedAgain.status, code: pausedAgain.json?.error?.code ?? null }, terminals_with_paused_op_after_resend: pausedAfterResend, resumed_mode: W2.hello?.mode, resumed_epoch_same: W2.hello?.lease?.epoch === epochA, counts: counts() };
  record("22a. connector layer (cutproxy paused, a second marker typed and a terminal.start sent while paused, link cut and resumed): marker A still exactly once, the paused marker B never delivered, the paused start never run",
    lostA && backA && count(MA) === 1 && count(MB) === 0 && pausedStartTerminals === 0 && (pausedAfterResend ?? 9) <= 1, JSON.stringify(tm23.connector_leg));

  // 22b. Hub restart; the stored op_id sent again; a stale issued_at.
  // launch.sh keeps only REA_GW_* settings: the desktop-connections environment switch is given again.
  const hr = sandboxRc(["hub-restart", RUN], { REA_HUB_CONNECTORS: "1" });
  const lostB = await until(() => W2.closed !== null, 20000, 50);
  const hubUp = await until(async () => (await A.call("GET", "/api/v1/health")).status === 200, 20000, 200);
  let meB = await A.call("GET", "/api/v1/auth/me");
  if (meB.status === 401) await A.login();
  const backB = await until(async () => (await A.call("GET", "/api/v2/machines")).json?.find?.((m) => m.machine_id === MD)?.state === "online", 60000, 500);
  try { sync?.sock.close(); } catch {}
  sync = syncSocket(A); await sync.open; sync.subscribe();
  diag("22b_after_hub_restart");
  const replaySame = await startT(startX);
  const replayNewIssued = await startT({ ...startX, issued_at: Date.now() });
  const replayStale = await startT({ ...startX, op_id: opId(), issued_at: Date.now() - 60000 });
  await sleep(2500);
  const xTerminals = await listOp(OPX);
  let W3 = new Term(A, CORE_ID, X, { clientId: W.clientId, resumed: true, epoch: epochA }); terms.push(W3);
  await until(async () => { await W3.open(); if (W3.hello) return true; W3.closed = null; await sleep(500); return false; }, 30000, 0);
  await sleep(3000);
  tm23.hub_leg = { hub_restart_rc: hr.status, client_lost: lostB, hub_up: hubUp, machine_back_online: backB, identical_body_again_after_restart: { status: replaySame.status, ref_same: replaySame.json?.ref === startXAnswer.ref, code: replaySame.json?.error?.code ?? null }, same_op_id_new_issued_at: { status: replayNewIssued.status, code: replayNewIssued.json?.error?.code ?? null, ref_same: replayNewIssued.json?.ref === startXAnswer.ref }, new_op_id_stale_issued_at: { status: replayStale.status, code: replayStale.json?.error?.code ?? null }, terminals_with_op_x: xTerminals, resumed_mode: W3.hello?.mode, counts: counts() };
  record("22b. Hub layer (the Hub restarts; the terminal.start body sent again gets the stored answer from the persisted op_log, a new op_id with a stale issued_at is 409 expired): one terminal for the op, marker A still exactly once",
    hr.status === 0 && hubUp && backB && replaySame.status === 200 && replaySame.json?.ref === startXAnswer.ref && replayStale.status === 409 && replayStale.json?.error?.code === "expired" && xTerminals === 1 && count(MA) === 1 && count(MB) === 0,
    JSON.stringify(tm23.hub_leg));

  // 22c. the client side: a dropped stream re-attached (resumed), then a reload (a new client).
  W3.close();
  await until(() => W3.closed !== null, 5000, 20);
  let W4 = new Term(A, CORE_ID, X, { clientId: W.clientId, resumed: true, epoch: W3.epoch ?? epochA }); terms.push(W4);
  await W4.open();
  await sleep(2500);
  const c4 = counts();
  W4.close();
  let W5 = new Term(A, CORE_ID, X); terms.push(W5);
  await W5.open();
  await sleep(2500);
  const c5 = counts();
  if (W5.mode !== "control") { W5.take(); await until(() => W5.mode === "control", 8000, 50); }
  W5.type(`echo ${MC} >> ${F}\r`);
  const cOnce = await until(() => count(MC) === 1, 8000, 100);
  await sleep(1500);
  tm23.client_leg = { resumed_reattach: { mode: W4.hello?.mode, counts: c4 }, reload_new_client: { mode_before_take: W5.hello?.mode, counts: c5 }, fresh_marker_after: counts() };
  record("22c. client layer (a dropped stream re-attached with resumed=1, then a new client as after a reload): nothing re-sent, marker A exactly once; a fresh marker typed once lands once",
    c4.A === 1 && c5.A === 1 && c4.B === 0 && c5.B === 0 && cOnce && count(MC) === 1 && count(MA) === 1, JSON.stringify(tm23.client_leg));
  metrics.tm23 = tm23;

  // ================================ GATE 21a: offline desktop layout edits ================================
  const lastLive = await ws();
  const baseName = docSpace(lastLive?.value, S.id)?.name;
  const stopC = connector(["stop"]);
  const offline = await until(async () => (await A.call("GET", "/api/v2/machines")).json?.find?.((m) => m.machine_id === MD)?.state === "offline", 15000, 200);
  const webOffline = await ops([{ op: "space.rename", space_id: S.id, name: "ps web while offline" }]);
  await app.do("space.rename", { id: S.id, name: "ps renamed offline" });
  await app.do("tab.new", { space: S.id, name: "offline tab", focus: true });
  let TO = null, TOpane = null;
  await until(async () => { const t = lsSpace(await app.ls(), S.id)?.tabs?.find((x) => x.name === "offline tab"); if (t?.terminals?.length) { TO = t.id; TOpane = t.terminals[0].pane; return true; } return false; }, 10000, 100);
  await app.do("pane.split", { direction: "down", pane: TOpane });
  const deskOk = await until(async () => { const v = await docNow(); const t = docTab(v, S.id, TO); return docSpace(v, S.id)?.name === "ps renamed offline" && panesOf(t?.root).length === 2; }, 8000, 100);
  const docOff = await docNow();
  metrics.offline_desktop_doc = { space_name: docSpace(docOff, S.id)?.name, offline_tab: TO, offline_tab_panes: panesOf(docTab(docOff, S.id, TO)?.root).length, containers: containersOf(docTab(docOff, S.id, TO)?.root) };
  const cache = await ws();
  const cacheOk = cache?.source === "cache" && cache?.stale === true && cache?.editable === false && cache?.version === lastLive?.version && docSpace(cache?.value, S.id)?.name === baseName && !docTab(cache?.value, S.id, TO);
  record("21a-1. connector stopped: the web edit answers 503 machine_offline; the desktop keeps working on its core (rename, new tab, split down); the Hub keeps its stale read-only cache",
    stopC.code === 0 && offline && webOffline.status === 503 && webOffline.json?.error?.code === "machine_offline" && deskOk && cacheOk,
    `${stopC.code} offline=${offline} web=${webOffline.status} ${webOffline.json?.error?.code} desktop=${deskOk} cache=${cache?.source} stale=${cache?.stale} editable=${cache?.editable} v${cache?.version}/${lastLive?.version} name=${docSpace(cache?.value, S.id)?.name === baseName}`);
  diag("21a_offline");
  const t21 = Date.now();
  const ens = connector(["ensure-running"]);
  const back = await until(async () => { const w = await ws(); return w?.source === "live" && w?.editable === true; }, 30000, 200);
  const backMs = Date.now() - t21;
  diag("21a_after_reconnect");
  const live = await ws();
  const lv = live?.value;
  const coreNow = await core.call("doc.get", { name: "herdr-app" });
  const lsNow = await app.ls();
  const agree = lsSpace(lsNow, S.id)?.name === docSpace(coreNow.value, S.id)?.name && (lsSpace(lsNow, S.id)?.tabs ?? []).map((t) => t.id).join() === (docSpace(coreNow.value, S.id)?.tabs ?? []).map((t) => t.id).join();
  record("21a-2. on reconnect the snapshot replaces the Hub's cache: the desktop's offline rename, tab and split are on the web, the refused web edit was never applied (nothing queued or replayed), desktop and core agree",
    ens.code === 0 && back && live?.version > lastLive?.version && docSpace(lv, S.id)?.name === "ps renamed offline" && panesOf(docTab(lv, S.id, TO)?.root).length === 2 && containersOf(docTab(lv, S.id, TO)?.root).some((c) => c.type === "column") && !JSON.stringify(lv).includes("ps web while offline") && live?.version === coreNow.version && agree,
    `${ens.code} back=${back} after ${backMs} ms v${lastLive?.version}->${live?.version} (core v${coreNow.version}) name=${docSpace(lv, S.id)?.name} panes=${panesOf(docTab(lv, S.id, TO)?.root).length} agree=${agree}`);
  metrics.offline_layout_edits = { reconnect_to_live_editable_ms: backMs };
  r = await ops([{ op: "space.rename", space_id: S.id, name: "ps web after reconnect" }]);
  d = await onDesktop((ls) => lsSpace(ls, S.id)?.name === "ps web after reconnect");
  record("21a-3. after reconnect a web edit applies again and reaches the desktop", r.status === 200 && d.ok, `${r.status} ${d.ms} ms`);

  // ================================ GATE 21b: core restart ================================
  const recX0 = await core.call("terminal.get", { terminal: X });
  const Wk = new Term(A, CORE_ID, X); terms.push(Wk);
  await Wk.open();
  const syncFrom = sync.msgs.length;
  const docBefore = await core.call("doc.get", { name: "herdr-app" });
  core.close(); core = null;
  const tStop = Date.now();
  const cs = sandboxRc(["core-stop", RUN, DEV]);
  const downSeen = await until(() => connector(["status"]).json?.status?.core === "down" || connector(["status"]).json?.core === "down", 15000, 300);
  const statusDown = connector(["status"]).json;
  // The window may start its core again within a second, quicker than a status poll: the daemon's own log line counts too.
  const logDown = (() => { try { return readFileSync(`${APP_HOME}/connector/connector.log`, "utf8").split("\n").some((l) => Number(l.split(" ")[0]) >= tStop - 1000 && l.includes("core link down")); } catch { return false; } })();
  const lostK = await until(() => Wk.frames.some((f) => f.type === "lost") || Wk.closed !== null, 15000, 50);
  const lostFrame = Wk.frames.find((f) => f.type === "lost") ?? null;
  const goneOnHub = await until(async () => { const v = (await A.call("GET", `/api/v2/terminals?machine=${MD}`)).json; return Array.isArray(v) && !v.some((x) => x.address === X && x.state === "live"); }, 15000, 300);
  const opDown = await ops([{ op: "space.rename", space_id: S.id, name: "ps while core down" }]);
  const wsDown = await ws();
  const windowAlive = await app.status().then((x) => !!x).catch(() => false);
  // Did anything start the core again by itself (the window)? If not, start it as a person would.
  await sleep(1500);
  const selfStarted = sandboxRc(["core-status", RUN, DEV]).status === 0;
  const cst = selfStarted ? { status: 0, note: "already running" } : sandboxRc(["core-start", RUN, DEV]);
  core = await CoreClient.open();
  const sameCore = core.hello.core.id === CORE_ID;
  const upAgain = await until(async () => { const w = await ws(); return w?.source === "live" && w?.editable === true; }, 40000, 300);
  const restartMs = Date.now() - tStop;
  diag("21b_after_core_start");
  const machineState = (await A.call("GET", "/api/v2/machines")).json?.find?.((m) => m.machine_id === MD);
  let recX1 = null;
  await until(async () => { recX1 = await core.call("terminal.get", { terminal: X }).catch(() => null); return recX1?.state === "live"; }, 15000, 300);
  const viewX = await until(async () => { const v = (await A.call("GET", `/api/v2/terminals?machine=${MD}`)).json; return Array.isArray(v) && v.some((x) => x.address === X && x.state === "live"); }, 20000, 300);
  const docAfter = await core.call("doc.get", { name: "herdr-app" });
  const evKinds = sync.msgs.slice(syncFrom).filter((m) => m.type === "event").reduce((m, e) => { const k = `${e.topic}:${e.op ?? e.value?.state ?? (e.value === null ? "delete" : "upsert")}`; m[k] = (m[k] ?? 0) + 1; return m; }, {});
  const lsAfter = await app.ls().catch(() => null);
  record("21b-1. core stopped (lost): the connector reports core down, the attached web stream is told `lost` (core_lost, 1011: it re-attaches; never 4000 ended), the Hub drops the core's live terminals, a web edit is refused (not queued); the desktop window stays up",
    cs.status === 0 && (downSeen || logDown) && lostK && (lostFrame?.reason === "core_lost" || Wk.closed?.code === 1011) && Wk.closed?.code !== 4000 && goneOnHub && opDown.status >= 400 && windowAlive,
    JSON.stringify({ core_stop_rc: cs.status, connector_core: statusDown?.status?.core ?? statusDown?.core ?? null, connector_status_poll_saw_down: downSeen, connector_log_core_link_down: logDown, lost_frame: lostFrame ? { reason: lostFrame.reason } : null, stream_closed: Wk.closed, hub_terminal_gone: goneOnHub, op_while_down: `${opDown.status} ${opDown.json?.error?.code}`, workspace_while_down: { source: wsDown?.source, editable: wsDown?.editable, reason: wsDown?.read_only_reason ?? null }, window_alive: windowAlive }));
  record("21b-2. core started again (restarted): same core id (no identity conflict), the machine online and its workspace live and editable with the same document, the kept terminal back with a new pid",
    (cst.status === 0) && sameCore && upAgain && machineState?.state === "online" && recX1?.state === "live" && recX1?.pid !== recX0?.pid && viewX && docAfter.version >= docBefore.version && !!docSpace(docAfter.value, S.id) && !!lsSpace(lsAfter, S.id),
    JSON.stringify({ started_by: selfStarted ? "the desktop (already running)" : "m08-sandbox core-start", same_core_id: sameCore, back_live_ms: restartMs, machine: machineState?.state, pid_before: recX0?.pid, pid_after: recX1?.pid, hub_lists_it_live: viewX, doc_version: `${docBefore.version}->${docAfter.version}`, desktop_shows_space: !!lsSpace(lsAfter, S.id), sync_events: evKinds }));
  // Nothing re-run: the marker file is unchanged, and the restarted terminal takes a fresh marker once.
  const W6 = new Term(A, CORE_ID, X); terms.push(W6);
  await W6.open();
  if (W6.mode !== "control") { W6.take(); await until(() => W6.mode === "control", 8000, 50); }
  await sleep(800);
  W6.type(`echo ${MD2} >> ${F}\r`);
  const dOnce = await until(() => count(MD2) === 1, 8000, 100);
  await sleep(1500);
  metrics.core_restart = { back_live_ms: restartMs, counts_after: counts() };
  record("21b-3. after the core restart nothing was run again (markers A and C still once each, B never) and the restarted terminal takes a fresh marker once (22: core layer too)",
    count(MA) === 1 && count(MB) === 0 && count(MC) === 1 && dOnce && count(MD2) === 1, JSON.stringify(counts()));
  const machines = (await A.call("GET", "/api/v2/machines")).json;
  record("no identity conflict or held machine after all legs", Array.isArray(machines) && machines.every((m) => m.state !== "identity_conflict" && m.state !== "pending_review"), JSON.stringify((machines ?? []).map?.((m) => m.state)));
  record("platform: Linux sandbox only (no Windows hardware here)", true, "Linux desktop, Linux connector, loopback Hub");
} catch (e) {
  record("run", false, e?.stack ?? String(e));
} finally {
  const teardown = [];
  const step = (name, f) => { try { const r = f(); teardown.push({ step: name, exit: r?.status ?? 0 }); } catch (e) { teardown.push({ step: name, error: String(e).slice(0, 160) }); } };
  for (const t of terms) t.close();
  try { sync?.sock.close(); } catch {}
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
  const histOf = (x) => JSON.stringify(x?.shell_history ?? null);
  host.history_identical = histOf(host.before) === histOf(host.after);
  host.leftover_processes = left ? redact(left).split("\n").length : 0;
  const passed = results.filter((x) => x.result === "PASS").length, failed = results.length - passed;
  const doc = {
    slice: "post-S19", suite: "scripts/m08/post-s19-e2e.mjs", label: "newly executed", started, finished: stamp(),
    command: `M08_SANDBOX_ROOT=<repo>/.tools/m08/ps node scripts/m08/post-s19-e2e.mjs ${port} ${display} <out>`,
    desktop: process.env.GUI_APP ? "<GUI_APP> (copied into the sandbox)" : "<repo>/target/linux/x86_64-unknown-linux-gnu/release/herdr-app (copied into the sandbox)",
    connector: process.env.GUI_CONNECTOR ? "<GUI_CONNECTOR> (copied into the sandbox)" : "<repo>/connector/target/debug/herdr-rea-connector (copied into the sandbox)", connector_build: host.connector_build ?? null,
    gateway: process.env.GUI_GATEWAY ? "<GUI_GATEWAY>" : "<repo>/gateway/target/debug/herdr-rea-gateway", programs: host.programs ?? null,
    platform: "Linux (Xvfb sandbox); no Windows hardware",
    passed, failed, results, metrics, teardown,
    host_snapshot_identical: host.identical, person_core_sockets_and_state_unchanged: host.strict_identical, bash_history_size_and_mtime_unchanged: host.history_identical,
    host_snapshot_diff: host.identical ? null : redact(JSON.stringify({ before: host.before, after: host.after })).slice(0, 2000), leftover_processes: host.leftover_processes,
  };
  mkdirSync(dirname(out), { recursive: true });
  writeFileSync(out, JSON.stringify(doc, null, 1));
  console.log(`${passed} passed, ${failed} failed; teardown ${JSON.stringify(teardown)}; host snapshot identical: ${host.identical} (person's core: ${host.strict_identical}; bash history: ${host.history_identical}); leftover processes: ${host.leftover_processes}`);
  process.exit(failed ? 1 : 0);
}
