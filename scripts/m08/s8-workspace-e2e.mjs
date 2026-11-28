// HERDR REA M08 S8: workspace sync end to end with the REAL release desktop (Xvfb, its own sandbox
// device and core session), its REAL connector (file key store) and a sandbox Hub.
//
//   M08_SANDBOX_ROOT=<repo>/.tools/m08/s8 heavy.sh 2400 node scripts/m08/s8-workspace-e2e.mjs <port> <display> <out.json> [shot.png]
//
// Sandbox run "s8": device d (desktop + connector, core session rea-m08-s8-d, Xvfb :<display>) and
// device hub (the Hub and its own core). Nothing of the person's (default core, herdr-rea sessions,
// ~/.config/herdr-rea, the login keyring, the session bus) is used. Programs are copied into the
// sandbox first (GUI_APP, GUI_CONNECTOR, GUI_GATEWAY override them) so a rebuild elsewhere never
// changes them mid-run. The desktop is driven through its own control socket (what `herdr-app do`
// uses); its core is read through the device's own `hc connect`, the authority.
//
// Checks (contract slice S8):
//   1. a desktop rename reaches the web (sync event, then GET workspace shows it): p95 < 1 s over 50;
//   2. web rename, new space, new tab and split appear on the desktop (`ls`), plus a screenshot;
//   3. removing a space from the web with 'detach' while its terminals run: the desktop does not
//      re-create it within 10 s, and every terminal still runs, unplaced (labels cleared, keep off);
//   4. desktop and web edit the same space 100 times concurrently: nothing is lost silently (an
//      edit is either in the document or its loss was shown: a web 409, a desktop toast "Layout
//      changed elsewhere"); the conflict rate is recorded;
//   5. a document with an unknown node is read-only on the web API (editable:false, 423), the
//      desktop recovers when it is put back;
//   6. with the connector stopped, the Hub serves its workspace_cache (stale, read-only) and ops
//      answer 503 machine_offline.
// Everything started is stopped and the run destroyed at the end; host snapshots before/after.
import { execFileSync, spawn, spawnSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import net from "node:net";
import { dirname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const HOME = process.env.HOME ?? "/nonexistent";
const SBX = `${ROOT}/scripts/m08-sandbox.sh`;
const CORE_BIN = `${ROOT}/.tools/vendor-core-linux/0.1.22/herdr-core`;
const SB_ROOT = process.env.M08_SANDBOX_ROOT;
const RUN = "s8", DEV = "d", GUI = `${RUN}-${DEV}`;
const [port, display, out, shotOut] = process.argv.slice(2);
if (!port || !display || !out || !SB_ROOT) {
  console.error("usage: M08_SANDBOX_ROOT=<root> node scripts/m08/s8-workspace-e2e.mjs <port> <display> <out.json> [shot.png]");
  process.exit(2);
}
if (resolve(SB_ROOT) !== `${ROOT}/.tools/m08/s8`) { console.error("M08_SANDBOX_ROOT must be <repo>/.tools/m08/s8"); process.exit(2); }
const APPDIR = `${SB_ROOT}/app`;
const APP = `${APPDIR}/herdr-app`;
const CONN = `${APPDIR}/herdr-rea-connector`;
const GW = `${SB_ROOT}/bin/herdr-rea-gateway`;
const GUI_DIR = `${ROOT}/.tools/gui/${GUI}`;
const APP_HOME = `${GUI_DIR}/home`; // m06-gui.sh's app home for this run; the connector's home too
const SOCK = `${APP_HOME}/herdr-app.sock`;
const PW = "s8 sandbox owner passphrase";
const env = { ...process.env, M08_SANDBOX_ROOT: SB_ROOT };

const results = [];
const metrics = {};
const redact = (s) => String(s).split(ROOT).join("<repo>").split(HOME).join("~")
  .replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{43}(?![A-Za-z0-9_-])/g, "<b64u-key>").replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{86}(?![A-Za-z0-9_-])/g, "<b64u-sig>");
const record = (name, ok, detail = "") => {
  detail = redact(typeof detail === "string" ? detail : JSON.stringify(detail));
  results.push({ check: name, result: ok ? "PASS" : "FAIL", detail: detail.slice(0, 600) });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? ": " + detail.slice(0, 260) : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (pred, ms = 5000, step = 50) => { const end = Date.now() + ms; while (Date.now() < end) { try { if (await pred()) return true; } catch {} await sleep(step); } try { return !!(await pred()); } catch { return false; } };
const CROCK = "0123456789abcdefghjkmnpqrstvwxyz";
const crock = (n) => Array.from(randomBytes(n), (b) => CROCK[b & 31]).join("");
const opId = () => "op_" + crock(26);
const clientId = () => "cl_" + crock(26);
const hexId = (p) => p + randomBytes(16).toString("hex");
const pct = (xs, p) => { const s = [...xs].sort((a, b) => a - b); return s.length ? s[Math.min(s.length - 1, Math.ceil((p / 100) * s.length) - 1)] : null; };
const stamp = () => new Date().toISOString();
/** JSON with object keys sorted (the core may store a document with another key order). */
const canon = (v) => JSON.stringify(v, (_k, x) => (x && typeof x === "object" && !Array.isArray(x) ? Object.fromEntries(Object.keys(x).sort().map((k) => [k, x[k]])) : x));

// ---- the sandbox --------------------------------------------------------------------------------
const sandbox = (args, extra = {}, opts = {}) => execFileSync("bash", [SBX, ...args], { cwd: ROOT, env: { ...env, ...extra }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 120000, ...opts });
const asDevice = (args, opts = {}) => spawnSync("bash", [SBX, "exec", RUN, DEV, ...args], { cwd: ROOT, env, encoding: "utf8", timeout: 60000, ...opts });
let devEnvCache = null;
const devEnv = () => (devEnvCache ??= JSON.parse(sandbox(["env", RUN, DEV, "--json"])));
const readJson = (p) => { try { return JSON.parse(readFileSync(p, "utf8")); } catch { return null; } };
/** A connector command as device d, with the window's app home: {code, json}. */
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

// ---- the desktop's control socket (what `herdr-app do|ls|status|shot` sends) ---------------------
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
const app = {
  do: (command, args) => appCall({ do: command, args }),
  ls: () => appCall({ ls: true }),
  status: () => appCall({ status: true }),
  shot: (path) => appCall({ shot: path }),
};
const toasts = (st) => (st?.overlays ?? []).filter((o) => o === "toast").length;
// The desktop's own log (m06-gui.sh): every other layout toast this run could raise ("Layout
// unavailable") is logged there, "Layout changed elsewhere" is not. A desktop that reports the
// titles of its notices in `status` (`notices`, .tools/m08/s8/desktop-notice-titles.patch) is
// read directly instead.
const APP_LOG = `${GUI_DIR}/app.log`;
const logSize = () => { try { return readFileSync(APP_LOG).length; } catch { return 0; } };
const logSince = (from) => { try { return readFileSync(APP_LOG).subarray(from).toString("utf8"); } catch { return ""; } };
const CONFLICT_TOAST = "Layout changed elsewhere";
const lsSpace = (ls, id) => (ls?.spaces ?? []).find((s) => s.id === id);

// ---- the owner's HTTP and sync clients ----------------------------------------------------------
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
function syncSocket(c) {
  const sock = new WebSocket(c.base.replace(/^http/, "ws") + "/api/v2/events", { protocols: ["rea-sync.v1"], headers: { origin: c.origin, cookie: c.cookie } });
  const s = { sock, msgs: [], closed: null };
  sock.onmessage = (e) => { if (typeof e.data === "string") { const m = JSON.parse(e.data); m._at = Date.now(); s.msgs.push(m); if (s.msgs.length > 20000) s.msgs.splice(0, 10000); } };
  sock.onclose = (e) => (s.closed = e.code);
  sock.onerror = () => {};
  s.open = new Promise((res) => { sock.onopen = () => res(true); setTimeout(() => res(false), 8000); });
  s.subscribe = () => sock.send(JSON.stringify({ type: "subscribe", since: null, topics: [] }));
  s.wait = (pred, ms = 5000) => until(() => s.msgs.some(pred), ms, 10);
  return s;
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
let core = null, sync = null, guiStarted = false, connectorPaired = false;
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
  // The programs, copied into the sandbox: the connector beside the desktop (R1 puts that folder on PATH).
  mkdirSync(APPDIR, { recursive: true }); mkdirSync(dirname(GW), { recursive: true });
  copyFileSync(process.env.GUI_APP ?? `${ROOT}/target/linux/x86_64-unknown-linux-gnu/release/herdr-app`, APP);
  copyFileSync(process.env.GUI_CONNECTOR ?? `${ROOT}/connector/target/debug/herdr-rea-connector`, CONN);
  copyFileSync(process.env.GUI_GATEWAY ?? `${ROOT}/gateway/target/debug/herdr-rea-gateway`, GW);
  for (const p of [APP, CONN, GW]) chmodSync(p, 0o755);
  host.connector_build = connectorBuild(CONN);

  // ===== the Hub, the desktop's core, pairing =====
  sandbox(["core-start", RUN, DEV]);
  const info = JSON.parse(sandbox(["hub-start", RUN, String(port)], { REA_GW_BIN: GW, REA_HUB_CONNECTORS: "1", REA_HUB_NAME: "S8 Sandbox Hub" }).trim().split("\n").pop());
  const A = owner(info.hub);
  const token = readFileSync(info.setup_token_file, "utf8").trim();
  const setup = await A.call("POST", "/api/v1/setup", { token, username: "owner", password: PW });
  const login = await A.login();
  const reauth = (await A.call("POST", "/api/v2/auth/reauth", { password: PW })).status;
  const on = (await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true })).status;
  record("sandbox Hub up: owner, step-up, desktop connections on", setup.status === 200 && login === 200 && reauth === 200 && on === 200, `${setup.status} ${login} ${reauth} ${on}`);
  core = await CoreClient.open();
  const CORE_ID = core.hello.core.id;
  record("desktop device core up (own session, vendored 0.1.22)", /^[0-9a-f]{32}$/.test(CORE_ID) && core.hello.version === "0.1.22", core.hello.version);
  mkdirSync(APP_HOME, { recursive: true });
  const win = await A.call("POST", "/api/v2/pairing/windows");
  const pair = connector(["pair", "--hub", info.hub, "--code", win.json?.code ?? "", "--name", "S8 Desk", "--key-store", "file", "--allow-insecure-loopback"]);
  connectorPaired = true;
  const ap = await A.call("POST", `/api/v2/pairing/requests/${pair.json?.request_id}/approve`, { fingerprint_confirmed: true });
  const MD = ap.json?.machine_id;
  await until(() => readJson(`${APP_HOME}/connector/device.json`) !== null, 15000, 200);
  const pol = connector(["policy", "set", "capabilities.start=true", "capabilities.end=true"]);
  let st = null;
  await until(() => (st = connector(["status"]).json)?.state === "online", 20000, 300);
  const rv = await A.call("POST", `/api/v2/machines/${MD}/review`, { accept: true });
  record("the real connector pairs with the file key store, goes online, the owner reviews the machine (start and end allowed)",
    pair.code === 0 && ap.status === 200 && st?.state === "online" && pol.code === 0 && rv.status === 200, `${pair.code} ${ap.status} ${st?.state} ${pol.code} ${rv.status}`);

  // ===== the real desktop on Xvfb =====
  // A fresh app home opens the first-run welcome (and What's new on a version change) over the
  // layout: mark both as seen, as a person who had used the app would have them. Nothing leaves
  // the host: this build has no update check unless HERDR_RELEASES_URL is set (it is not set
  // here; build-linux.sh leaves HERDR_APP_RELEASE unset), no telemetry, and the release notes'
  // media (CHANGELOG.md, fetched with curl at launch: src/update_notes.rs fetch_media) are
  // already "cached" as placeholder files, so none is downloaded (review S8).
  writeFileSync(`${APP_HOME}/shared.json`, JSON.stringify({ "frame.welcomed": "skipped" }));
  const appVersion = (readFileSync(`${ROOT}/Cargo.toml`, "utf8").match(/^version\s*=\s*"([^"]+)"/m) ?? [])[1] ?? "0.6.0";
  writeFileSync(`${APP_HOME}/update-notes.json`, JSON.stringify({ last_run: appVersion, presented: [] }));
  const mediaUrls = [...new Set([...readFileSync(`${ROOT}/CHANGELOG.md`, "utf8").matchAll(/!\[[^\]]*\]\((https?:\/\/[^)\s]+)\)/g)].map((m) => m[1]))];
  mkdirSync(`${APP_HOME}/update-notes-media`, { recursive: true });
  for (const u of mediaUrls) writeFileSync(`${APP_HOME}/update-notes-media/${createHash("sha256").update(u).digest("hex")}`, "placeholder: not downloaded in tests\n");
  metrics.network = { release_note_media_placeholders: mediaUrls.length, update_check: "off (HERDR_RELEASES_URL unset)", telemetry: "off" };
  const g = asDevice(["env", "-u", "HERDR_RELEASES_URL", "-u", "HERDR_NOTES_MEDIA_DIR", `APP=${APP}`, "DO_NOT_TRACK=1", "HERDR_TELEMETRY=0", "bash", `${ROOT}/scripts/m06-gui.sh`, "start", GUI, "x11", "1280x800", "1", String(display)], { timeout: 90000 });
  guiStarted = g.status === 0;
  if (!guiStarted) throw new Error(`gui start: ${redact(g.stderr)}`);
  let ls0 = null;
  await until(async () => Array.isArray((ls0 = await app.ls()).spaces), 60000, 500);
  // The first-run welcome dialog would cover the screenshot: close the overlays a fresh home opens.
  metrics.overlays_at_start = (await app.status()).overlays;
  for (let i = 0; i < 3 && (await app.status()).overlays?.some((o) => o !== "toast"); i++) await app.do("overlay.close", {});
  metrics.overlays_after_close = (await app.status()).overlays;
  // A space of our own for the rename and concurrency runs, made on the desktop.
  const made = await app.do("space.new", { name: "s8 desk", focus: true });
  let S = null;
  await until(async () => (S = (await app.ls()).spaces.find((s) => s.name === "s8 desk")) && S.tabs?.[0]?.terminals?.length > 0, 15000, 200);
  const T1 = S?.tabs?.[0]?.id;
  // It reached the core (the desktop writes within 400 ms) and the Hub through the connector.
  sync = syncSocket(A);
  await sync.open; sync.subscribe();
  await sync.wait((m) => m.type === "snapshot", 8000);
  const docHas = async (pred) => pred((await core.call("doc.get", { name: "herdr-app" })).value);
  const inDoc = await until(() => docHas((v) => (v?.spaces ?? []).some((s) => s.id === S?.id)), 5000, 100);
  const ws0 = await A.call("GET", `/api/v2/machines/${MD}/workspace`);
  record("the release desktop runs in its device; its new space is in its core and in the Hub's live workspace (editable)",
    !!S && !!T1 && inDoc && ws0.status === 200 && ws0.json?.source === "live" && ws0.json?.editable === true && (ws0.json?.value?.spaces ?? []).some((s) => s.id === S.id),
    `${made?.error ?? "ok"} ${ws0.status} ${ws0.json?.source} editable=${ws0.json?.editable}`);
  const desktopSpaceIds = new Set((ws0.json?.value?.spaces ?? []).map((s) => s.id));

  // ===== 1. desktop rename → web, 50 runs =====
  const lastVersion = () => { let v = -1; for (const m of sync.msgs) if (m.type === "event" && m.topic === "workspaces" && m.key === MD && typeof m.value?.version === "number") v = Math.max(v, m.value.version); return v; };
  const evLat = [], visLat = [];
  let misses = 0;
  for (let i = 0; i < 50; i++) {
    const name = `s8 rename ${i}`;
    const v0 = lastVersion();
    const from = sync.msgs.length;
    const t0 = Date.now();
    const r = await app.do("space.rename", { id: S.id, name });
    if (r?.error) { misses++; continue; }
    let seenEvent = null, seen = null;
    const deadline = t0 + 5000;
    let checked = from;
    while (Date.now() < deadline && seen === null) {
      const evs = sync.msgs.slice(checked).filter((m) => m.type === "event" && m.topic === "workspaces" && m.key === MD && m.value?.version > v0);
      checked = sync.msgs.length;
      if (evs.length) {
        seenEvent ??= evs[0]._at;
        const w = await A.call("GET", `/api/v2/machines/${MD}/workspace`);
        if ((w.json?.value?.spaces ?? []).some((s) => s.id === S.id && s.name === name)) seen = Date.now();
      } else await sleep(5);
    }
    if (seen === null) { misses++; continue; }
    evLat.push(seenEvent - t0); visLat.push(seen - t0);
    await sleep(120);
  }
  metrics.desktop_rename_to_web = { runs: 50, measured: visLat.length, misses, event_ms: { p50: pct(evLat, 50), p95: pct(evLat, 95), max: Math.max(...evLat) }, visible_ms: { p50: pct(visLat, 50), p95: pct(visLat, 95), max: Math.max(...visLat) } };
  record("1. a desktop rename reaches the web in under 1 s at p95 over 50 runs (sync event, then GET workspace shows the name)",
    visLat.length === 50 && pct(visLat, 95) < 1000, JSON.stringify(metrics.desktop_rename_to_web));

  // ===== 2. web edits → desktop =====
  const ops = (edits, base = null) => A.call("POST", `/api/v2/machines/${MD}/workspace/ops`, { op_id: opId(), issued_at: Date.now(), base_version: base, edits });
  const startT = (place, name) => A.call("POST", `/api/v2/machines/${MD}/terminals`, { op_id: opId(), issued_at: Date.now(), client_id: clientId(), kind: "shell", cols: 100, rows: 30, name, place });
  const onDesktop = async (pred, ms = 5000) => { const t0 = Date.now(); const ok = await until(async () => pred(await app.ls()), ms, 100); return { ok, ms: Date.now() - t0 }; };
  // What the desktop does after a web placement: toasts it shows, extra layout writes it makes.
  const placementTrace = [];
  const traceAfter = async (what, versionAfterReply) => {
    let toast = 0;
    const end = Date.now() + 2000;
    while (Date.now() < end) { toast = Math.max(toast, toasts(await app.status())); await sleep(100); }
    const v = (await core.call("doc.get", { name: "herdr-app" })).version;
    placementTrace.push({ what, toasts_within_2s: toast, layout_writes_after_reply: v - versionAfterReply });
  };
  const docVersion = async () => (await core.call("doc.get", { name: "herdr-app" })).version;
  let t0 = Date.now();
  let r = await ops([{ op: "space.rename", space_id: S.id, name: "s8 renamed on the web" }]);
  let d = await onDesktop((ls) => lsSpace(ls, S.id)?.name === "s8 renamed on the web");
  metrics.web_rename_to_desktop_ms = Date.now() - t0;
  await traceAfter("web rename", r.json?.applied_version ?? 0);
  record("2a. web rename appears on the desktop (herdr-app ls)", r.status === 200 && d.ok, `${r.status} ${JSON.stringify(r.json).slice(0, 120)} ${metrics.web_rename_to_desktop_ms} ms`);
  const SW = hexId("sp"), TW1 = hexId("tb"), PW1 = hexId("p"), TW2 = hexId("tb"), PW2 = hexId("p"), PW3 = hexId("p"), CW = hexId("s");
  t0 = Date.now();
  r = await startT({ new_space: { space_id: SW, name: "s8 web space", folder: "", tab_id: TW1, tab_name: "web one", pane_id: PW1 } }, "s8web1");
  const a1 = r.json?.ref?.split("/")[1];
  let vReply = await docVersion();
  d = await onDesktop((ls) => lsSpace(ls, SW)?.tabs?.[0]?.terminals?.some((t) => t.terminal === a1 && t.pane === PW1));
  metrics.web_new_space_to_desktop_ms = Date.now() - t0;
  await traceAfter("web new space", vReply);
  record("2b. web new space (POST /terminals place new_space) appears on the desktop with its live terminal",
    r.status === 200 && r.json?.placed === true && r.json?.space_id === SW && d.ok, `${r.status} ${JSON.stringify(r.json).slice(0, 160)} ${metrics.web_new_space_to_desktop_ms} ms`);
  t0 = Date.now();
  r = await startT({ new_tab: { space_id: SW, tab_id: TW2, tab_name: "web two", pane_id: PW2 } }, "s8web2");
  const a2 = r.json?.ref?.split("/")[1];
  vReply = await docVersion();
  d = await onDesktop((ls) => lsSpace(ls, SW)?.tabs?.length === 2 && lsSpace(ls, SW).tabs[1].id === TW2 && lsSpace(ls, SW).tabs[1].terminals?.some((t) => t.terminal === a2));
  metrics.web_new_tab_to_desktop_ms = Date.now() - t0;
  await traceAfter("web new tab", vReply);
  record("2c. web new tab appears on the desktop", r.status === 200 && r.json?.placed === true && r.json?.tab_id === TW2 && d.ok, `${r.status} ${metrics.web_new_tab_to_desktop_ms} ms`);
  t0 = Date.now();
  r = await startT({ split: { tab_id: TW2, target_pane_id: PW2, direction: "right", pane_id: PW3, container_id: CW } }, "s8web3");
  const a3 = r.json?.ref?.split("/")[1];
  vReply = await docVersion();
  d = await onDesktop((ls) => { const t = lsSpace(ls, SW)?.tabs?.[1]; return t?.terminals?.length === 2 && t.terminals.some((x) => x.terminal === a3 && x.pane === PW3); });
  metrics.web_split_to_desktop_ms = Date.now() - t0;
  await traceAfter("web split", vReply);
  metrics.after_web_edits = placementTrace;
  record("2d. web split appears on the desktop (two panes in the tab)", r.status === 200 && r.json?.placed === true && d.ok, `${r.status} ${metrics.web_split_to_desktop_ms} ms`);
  // The placement order on the real core: started with rea.* labels, then placed, then labelled.
  const g3 = await core.call("terminal.get", { terminal: a3 });
  record("2e. web-started terminals carry rea.client=hub, rea.op and their placement labels; keep is on",
    g3?.labels?.["rea.client"] === "hub" && /^op_/.test(g3?.labels?.["rea.op"] ?? "") && g3?.labels?.["herdr.space"] === SW && g3?.labels?.["herdr.tab"] === TW2 && g3?.keep === true,
    JSON.stringify(g3?.labels));
  await app.do("space.select", { id: SW });
  await app.do("tab.select", { id: TW2 });
  await sleep(1500);
  let shotOk = false;
  if (shotOut) {
    const tmp = `${GUI_DIR}/s8-web-layout.png`;
    const s = await app.shot(tmp).catch((e) => ({ error: String(e) }));
    if (!s?.error && existsSync(tmp)) { mkdirSync(dirname(shotOut), { recursive: true }); copyFileSync(tmp, shotOut); shotOk = true; }
    record("2f. screenshot of the web-made space on the desktop", shotOk, shotOk ? redact(shotOut) : JSON.stringify(s));
  }
  const lsAfter2 = await app.ls();
  metrics.desktop_ls_after_web_edits = (lsSpace(lsAfter2, SW)?.tabs ?? []).map((t) => ({ name: t.name, terminals: t.terminals.map((x) => x.terminal) }));

  // ===== 3. remove a space from the web with 'detach' while its terminals run =====
  const live3 = [a1, a2, a3];
  const pids = {};
  for (const a of live3) pids[a] = (await core.call("terminal.get", { terminal: a })).pid;
  r = await ops([{ op: "space.remove", space_id: SW, terminals: "detach" }]);
  const removedAt = Date.now();
  let back = [], gone = false;
  gone = await until(async () => !lsSpace(await app.ls(), SW), 5000, 100);
  const goneMs = Date.now() - removedAt;
  while (Date.now() - removedAt < 10000) {
    const [ls, doc] = await Promise.all([app.ls(), core.call("doc.get", { name: "herdr-app" })]);
    if (lsSpace(ls, SW) || (doc.value?.spaces ?? []).some((s) => s.id === SW) || (ls.spaces ?? []).some((s) => s.tabs.some((t) => t.terminals.some((x) => live3.includes(x.terminal))))) back.push(Date.now() - removedAt);
    await sleep(250);
  }
  const after3 = [];
  for (const a of live3) after3.push(await core.call("terminal.get", { terminal: a }));
  const views3 = (await A.call("GET", `/api/v2/terminals?machine=${MD}`)).json ?? [];
  const unplacedOnWeb = live3.every((a) => { const v = views3.find((x) => x.address === a); return v && v.space_id === null && v.state === "live"; });
  record("3. a web 'detach' removal of a space with live terminals: gone from the desktop and never re-created within 10 s",
    r.status === 200 && gone && back.length === 0, `${r.status} gone after ${goneMs} ms; re-created at ${JSON.stringify(back.slice(0, 5))}`);
  record("3b. its terminals still run (same pid), unplaced: labels cleared, keep off; the web lists them with no space",
    after3.every((t) => t.state === "live" && pids[t.address] === t.pid && !t.labels?.["herdr.space"] && !t.labels?.["herdr.tab"] && t.keep === false) && unplacedOnWeb,
    JSON.stringify(after3.map((t) => ({ a: t.address, state: t.state, same_pid: pids[t.address] === t.pid, space: t.labels?.["herdr.space"] ?? null, keep: t.keep }))));

  // ===== 4. desktop and web edit the same space concurrently, 100 rounds =====
  await app.do("space.select", { id: S.id });
  const rounds = [];
  let webConflicts = 0, deskConflicts = 0, silent = 0, inconsistent = 0;
  for (let i = 0; i < 100; i++) {
    await until(async () => toasts(await app.status()) === 0, 8000, 150);
    const webName = `w${i} space`, deskName = `d${i} tab`;
    const jitter = Math.floor(Math.random() * 401) - 200; // > 0: the web goes later
    // A toast counts for this round only if more toasts show than when it started, and only as
    // the conflict toast: its title when the desktop reports it, else no other layout toast
    // ("Layout unavailable", logged) in the desktop log during the round.
    const st0 = await app.status();
    const baseToasts = toasts(st0);
    const baseNotices = Array.isArray(st0?.notices) ? st0.notices.length : null;
    const logFrom = logSize();
    let toastSeen = false, stop = false, toastText = null;
    const watcher = (async () => {
      while (!stop) {
        try {
          const st = await app.status();
          if (baseNotices !== null && Array.isArray(st.notices)) {
            const fresh = st.notices.slice(baseNotices);
            if (fresh.length) toastText = fresh.join(" | ");
            if (fresh.includes(CONFLICT_TOAST)) toastSeen = true;
          } else if (toasts(st) > baseToasts) toastSeen = true;
        } catch {}
        await sleep(80);
      }
    })();
    const roundStart = Date.now();
    const [w, dr] = await Promise.all([
      (async () => { if (jitter > 0) await sleep(jitter); return ops([{ op: "space.rename", space_id: S.id, name: webName }]); })(),
      (async () => { if (jitter < 0) await sleep(-jitter); return app.do("tab.rename", { id: T1, name: deskName }); })(),
    ]);
    // Settled: both names in the core's document, or the desktop showed its conflict; then quiet.
    // The desktop lists a tab without a name by its place in its space (src/model.rs tab_name:
    // "1", "2", ...), so an empty name in the core is compared as that number (review S11: a
    // desktop rename that lost in the first rounds, before any had landed, left the tab unnamed
    // and was counted as a desktop/core mismatch).
    const names = async () => {
      const v = (await core.call("doc.get", { name: "herdr-app" })).value;
      const sp = (v?.spaces ?? []).find((s) => s.id === S.id);
      const at = (sp?.tabs ?? []).findIndex((t) => t.id === T1);
      const tab = at < 0 ? undefined : sp.tabs[at].name || String(at + 1);
      return { space: sp?.name, tab };
    };
    await until(async () => { const n = await names(); return (n.tab === deskName || toastSeen) && (w.status !== 200 || n.space === webName); }, 4000, 100);
    await sleep(900);
    stop = true; await watcher;
    const otherToastLogged = /layout on .* unavailable/i.test(logSince(logFrom));
    const toastEvidence = baseNotices !== null ? "title" : "count+log";
    if (baseNotices === null && toastSeen && otherToastLogged) toastSeen = false; // another layout toast: not proof of the conflict toast
    if (baseNotices === null && toastSeen) toastText = `${CONFLICT_TOAST} (inferred: a new toast, no other layout toast in the desktop log)`;
    // The desktop shows what its core holds: checked until they agree (3 s at most); a lasting
    // difference would be an edit kept on one side only.
    let n = await names(), shown = null;
    const agreeStart = Date.now();
    const agree = async () => {
      n = await names();
      const dsp = lsSpace(await app.ls(), S.id);
      shown = { space: dsp?.name, tab: dsp?.tabs?.find((t) => t.id === T1)?.name };
      return shown.space === n.space && shown.tab === n.tab;
    };
    const consistent = await until(agree, 3000, 100);
    const agreeMs = Date.now() - agreeStart;
    const webOk = w.status === 200, webIn = n.space === webName, deskIn = n.tab === deskName;
    const kind = webOk && !webIn ? "silent_web_loss" : !deskIn && !toastSeen ? "silent_desktop_loss" : !webOk ? "web_conflict_shown" : !deskIn ? "desktop_conflict_shown" : "both_applied";
    if (kind === "web_conflict_shown") webConflicts++;
    if (kind === "desktop_conflict_shown") deskConflicts++;
    if (kind.startsWith("silent")) silent++;
    if (!consistent) inconsistent++;
    rounds.push({ i, jitter_ms: jitter, web: w.status === 200 ? 200 : `${w.status} ${w.json?.error?.code}`, desktop: dr?.error ? "error" : "ok", toast: toastSeen, toast_text: toastText, toast_evidence: toastEvidence, other_layout_toast_logged: otherToastLogged, outcome: kind, consistent, agree_ms: agreeMs, ...(consistent ? {} : { core: n, desktop_shows: shown }), ms: Date.now() - roundStart });
  }
  const outcomes = rounds.reduce((m, x) => ((m[x.outcome] = (m[x.outcome] ?? 0) + 1), m), {});
  metrics.concurrent_edits = { rounds: 100, toast_evidence: rounds[0]?.toast_evidence ?? null, other_layout_toasts_logged: rounds.filter((x) => x.other_layout_toast_logged).length, outcomes, conflict_rate: (webConflicts + deskConflicts) / 100, web_conflicts: webConflicts, desktop_conflicts_shown: deskConflicts, silent_losses: silent, desktop_core_mismatch_after_settle: inconsistent, desktop_core_agree_ms_max: Math.max(...rounds.map((x) => x.agree_ms)) };
  record("4. desktop and web edit the same space 100 times concurrently: nothing lost silently, desktop and core agree after each round",
    silent === 0 && inconsistent === 0 && rounds.length === 100, JSON.stringify(metrics.concurrent_edits));
  writeFileSync(`${out}.rounds.json`, JSON.stringify(rounds, null, 0));

  // ===== 5. a document with an unknown node is read-only on the web =====
  const cur = await core.call("doc.get", { name: "herdr-app" });
  const bad = JSON.parse(JSON.stringify(cur.value));
  const tab0 = bad.spaces.find((s) => s.id === S.id).tabs[0];
  tab0.root.children.push({ id: hexId("p"), type: "grid", children: [] });
  const set = await core.call("doc.set", { name: "herdr-app", version: cur.version, value: bad });
  const evRO = await sync.wait((m) => m.type === "event" && m.topic === "workspaces" && m.key === MD && m.value?.version === set.version && m.value?.editable === false, 5000);
  const ro = await A.call("GET", `/api/v2/machines/${MD}/workspace`);
  const roOp = await ops([{ op: "space.rename", space_id: S.id, name: "never written" }]);
  await sleep(3000); // time for the desktop (blocked on an undecodable layout) to write, if it ever did
  const still = await core.call("doc.get", { name: "herdr-app" });
  metrics.unknown_node = { written_version: set.version, version_3s_later: still.version, same_value: canon(still.value) === canon(bad), same_text: JSON.stringify(still.value) === JSON.stringify(bad) };
  record("5. a document with an unknown node type: the web API reports editable:false (unknown_node_type), edits answer 423 read_only and nothing is rewritten",
    evRO && ro.status === 200 && ro.json?.editable === false && ro.json?.read_only_reason === "unknown_node_type" && roOp.status === 423 && roOp.json?.error?.code === "read_only" && still.version === set.version && canon(still.value) === canon(bad),
    `event=${evRO} ${ro.status} editable=${ro.json?.editable} ${ro.json?.read_only_reason} op=${roOp.status} ${roOp.json?.error?.code} ${JSON.stringify(metrics.unknown_node)}`);
  const now5 = await core.call("doc.get", { name: "herdr-app" });
  await core.call("doc.set", { name: "herdr-app", version: now5.version, value: cur.value });
  const recovered = await until(async () => (await A.call("GET", `/api/v2/machines/${MD}/workspace`)).json?.editable === true, 5000, 200);
  const deskBack = await onDesktop((ls) => !!lsSpace(ls, S.id), 8000);
  record("5b. put back: editable again on the web, the desktop shows the layout", recovered && deskBack.ok, `${recovered} ${deskBack.ms} ms`);

  // ===== 6. connector stopped: the Hub's workspace_cache, read-only; ops 503 =====
  const lastLive = (await A.call("GET", `/api/v2/machines/${MD}/workspace`)).json;
  await sleep(500);
  const stop = connector(["stop"]);
  const offline = await until(async () => (await A.call("GET", "/api/v2/machines")).json?.find?.((m) => m.machine_id === MD)?.state === "offline", 10000, 200);
  const cached = await A.call("GET", `/api/v2/machines/${MD}/workspace`);
  const off = await ops([{ op: "space.rename", space_id: S.id, name: "offline" }]);
  record("6. connector stopped: the Hub serves its workspace_cache (source cache, stale, read-only, last live version) and an edit answers 503 machine_offline",
    stop.code === 0 && offline && cached.status === 200 && cached.json?.source === "cache" && cached.json?.stale === true && cached.json?.editable === false && cached.json?.version === lastLive?.version && off.status === 503 && off.json?.error?.code === "machine_offline",
    `${stop.code} offline=${offline} ${cached.status} ${cached.json?.source} stale=${cached.json?.stale} v${cached.json?.version}/${lastLive?.version} op=${off.status} ${off.json?.error?.code}`);
  // The desktop's own spaces were never touched by the run's web removals.
  const finalDoc = (await core.call("doc.get", { name: "herdr-app" })).value;
  record("the desktop's own spaces are still there (the run removed only the space the web made)", [...desktopSpaceIds].every((id) => (finalDoc?.spaces ?? []).some((s) => s.id === id)), `${desktopSpaceIds.size} spaces`);
} catch (e) {
  record("run", false, e?.stack ?? String(e));
} finally {
  const teardown = [];
  const step = (name, f) => { try { const r = f(); teardown.push({ step: name, exit: r?.status ?? 0 }); } catch (e) { teardown.push({ step: name, error: String(e).slice(0, 160) }); } };
  try { sync?.sock.close(); } catch {}
  core?.close();
  if (connectorPaired) step("connector stop", () => asDevice([CONN, "--home", APP_HOME, "stop", "--json"]));
  if (guiStarted) step("desktop stop", () => asDevice(["env", `APP=${APP}`, "bash", `${ROOT}/scripts/m06-gui.sh`, "stop", GUI]));
  step("hub stop", () => spawnSync("bash", [SBX, "hub-stop", RUN], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 }));
  step("core stop", () => spawnSync("bash", [SBX, "core-stop", RUN, DEV], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 }));
  step("destroy", () => spawnSync("bash", [SBX, "destroy", RUN], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 }));
  // The window's app home holds the throwaway file-store key: removed with the run.
  step("gui folder removed", () => rmSync(GUI_DIR, { recursive: true, force: true }));
  try { host.after = JSON.parse(sandbox(["snapshot"])); } catch (e) { host.after = { error: String(e) }; }
  const left = spawnSync("bash", ["-c", `pgrep -af 'rea-m08-${RUN}-|${SB_ROOT}|Xvfb :${display}' | grep -v pgrep || true`], { encoding: "utf8" }).stdout.trim();
  host.identical = JSON.stringify(host.before) === JSON.stringify(host.after);
  // The person's core sockets and state (strict); `info` (the keyring folder) is listed apart: something
  // on the host rewrites login.keyring on its own schedule (S7 host-safety note).
  const strictOf = (x) => JSON.stringify({ strict: x?.strict, runtime: x?.person_core_runtime, state: x?.person_core_state });
  host.strict_identical = strictOf(host.before) === strictOf(host.after);
  host.leftover_processes = left ? redact(left).split("\n").length : 0;
  const passed = results.filter((x) => x.result === "PASS").length, failed = results.length - passed;
  const doc = {
    slice: "S8", suite: "scripts/m08/s8-workspace-e2e.mjs", label: "newly executed", started, finished: stamp(),
    command: `M08_SANDBOX_ROOT=<repo>/.tools/m08/s8 node scripts/m08/s8-workspace-e2e.mjs ${port} ${display} <out>`,
    desktop: "<repo>/target/linux/x86_64-unknown-linux-gnu/release/herdr-app (copied into the sandbox)", connector: process.env.GUI_CONNECTOR ? "<GUI_CONNECTOR> (copied into the sandbox)" : "<repo>/connector/target/debug/herdr-rea-connector (copied into the sandbox; it holds whichever feature set cargo built last)", connector_build: host.connector_build ?? null, gateway: "<repo>/gateway/target/debug/herdr-rea-gateway",
    passed, failed, results, metrics, teardown, host_snapshot_identical: host.identical, person_core_sockets_and_state_unchanged: host.strict_identical, host_snapshot_diff: host.identical ? null : redact(JSON.stringify({ before: host.before, after: host.after })).slice(0, 2000), leftover_processes: host.leftover_processes,
  };
  writeFileSync(out, JSON.stringify(doc, null, 1));
  console.log(`${passed} passed, ${failed} failed; teardown ${JSON.stringify(teardown)}; host snapshot identical: ${host.identical} (person's core: ${host.strict_identical}); leftover processes: ${host.leftover_processes}`);
  process.exit(failed ? 1 : 0);
}
