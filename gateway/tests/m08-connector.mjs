// HERDR REA M08 S7: the Hub's rea-connector.v1 endpoint end to end, with the REAL connector binary
// (connector/target/debug/herdr-rea-connector) on sandbox desktop devices that run their own
// vendored herdr-core 0.1.22, and a real sandbox Hub (gateway/target/debug/herdr-rea-gateway).
//
//   M08_SANDBOX_ROOT=<repo>/.tools/m08/s7 node gateway/tests/m08-connector.mjs <port> [out.json]
//
// Devices of run s7: hub (the Hub and its own core), a (desktop A: core rea-m08-s7-a, connector
// with the file key store), b (desktop B, used for the 4409 hijack and the hold/rebind of a wiped
// core). Every core is read directly through the device's own `hc connect` (its HC_SESSION), so
// pids, created_ms and output are checked against the authority, not against the Hub.
//
// Raw rea-connector.v1 clients (Node crypto Ed25519) cover what the real connector never does:
// an impostor key, a replayed proof, a stale proof, pre-authentication limits and timeout, a
// message flood, re-authentication after revocation. Device keys are read from the sandbox
// device's own 0600 file store, kept in memory only; evidence holds no key material.
// The run is destroyed at the end.
import { execFileSync, spawn } from "node:child_process";
import { createPrivateKey, createPublicKey, randomBytes, sign as edSign, verify as edVerify } from "node:crypto";
import { existsSync, readFileSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { dirname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const SBX = `${ROOT}/scripts/m08-sandbox.sh`;
const CORE_BIN = `${ROOT}/.tools/vendor-core-linux/0.1.22/herdr-core`;
const CONN_BIN = `${ROOT}/connector/target/debug/herdr-rea-connector`;
const SB_ROOT = process.env.M08_SANDBOX_ROOT;
const RUN = "s7";
const [port, out] = process.argv.slice(2);
if (!port || !SB_ROOT) { console.error("usage: M08_SANDBOX_ROOT=<root> m08-connector.mjs <port> [out.json]"); process.exit(2); }
const results = [];
const metrics = {};
const redact = (s) => String(s).replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{43}(?![A-Za-z0-9_-])/g, "<b64u-key>").replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{86}(?![A-Za-z0-9_-])/g, "<b64u-sig>")
  .split(ROOT).join("<repo>");
const record = (name, ok, detail = "") => {
  detail = redact(detail);
  results.push({ check: name, result: ok ? "PASS" : "FAIL", detail: String(detail).slice(0, 400) });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? ": " + String(detail).slice(0, 220) : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const PW = "correct horse battery staple";
const CROCK = "0123456789abcdefghjkmnpqrstvwxyz";
const crock = (n) => Array.from(randomBytes(n), (b) => CROCK[b & 31]).join("");
const clientId = () => "cl_" + crock(26);
const until = async (pred, ms = 5000, step = 50) => { const end = Date.now() + ms; while (Date.now() < end) { if (await pred()) return true; await sleep(step); } return !!(await pred()); };

// ---- Ed25519 (RFC 8032) with Node crypto ------------------------------------------------------------
const PKCS8_ED25519 = Buffer.from("302e020100300506032b657004220420", "hex");
const keyFromSeed = (seed) => createPrivateKey({ key: Buffer.concat([PKCS8_ED25519, seed]), format: "der", type: "pkcs8" });
const pubOf = (key) => createPublicKey(key).export({ format: "jwk" }).x;
const signStr = (key, msg) => edSign(null, Buffer.from(msg, "utf8"), key).toString("base64url");
const verifyStr = (pub, msg, sig) => { try { return edVerify(null, Buffer.from(msg, "utf8"), createPublicKey({ key: { kty: "OKP", crv: "Ed25519", x: pub }, format: "jwk" }), Buffer.from(sig, "base64url")); } catch { return false; } };
const nonce = () => randomBytes(32).toString("base64url");
const S = {
  challenge: (hub, n, ts) => ["rea-connector.v1/challenge", hub, n, String(ts)].join("\n"),
  proof: (hub, hn, dev, dn, ts) => ["rea-connector.v1/proof", hub, hn, dev, dn, String(ts)].join("\n"),
  welcome: (hub, dn, sid, mid) => ["rea-connector.v1/welcome", hub, dn, sid, mid].join("\n"),
  revoked: (hub, dev, dn) => ["rea-connector.v1/revoked", hub, dev, dn].join("\n"),
};

// ---- the sandbox ----------------------------------------------------------------------------------
function sandbox(args, env = {}) {
  return execFileSync("bash", [SBX, ...args], { cwd: ROOT, env: { ...process.env, ...env }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 60000 });
}
const devEnvs = {};
function devEnv(dev) {
  if (!devEnvs[dev]) devEnvs[dev] = JSON.parse(sandbox(["env", RUN, dev, "--json"]));
  return devEnvs[dev];
}
const homeOf = (dev) => devEnv(dev).env.HERDR_APP_HOME;
const sessionOf = (dev) => devEnv(dev).env.HC_SESSION;

/** One connector command run as device `asDev` (its environment and core socket), with the
 *  connector home of `homeDev` and the core session of `asDev`, --json: {code, json}. */
function connector(homeDev, args, asDev = homeDev) {
  let text = "", code = 0;
  try {
    text = execFileSync("bash", [SBX, "exec", RUN, asDev, CONN_BIN, "--home", homeOf(homeDev), "--session", sessionOf(asDev), "--hc", devEnv(asDev).hc, ...args, "--json"],
      { cwd: ROOT, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 25000 });
  } catch (e) { text = e.stdout?.toString() ?? ""; code = e.status ?? -1; }
  let json = null;
  try { json = JSON.parse(text.trim().split("\n").pop()); } catch {}
  return { code, json };
}
const connStatus = (dev) => connector(dev, ["status"]).json;
const readJson = (p) => { try { return JSON.parse(readFileSync(p, "utf8")); } catch { return null; } };
const connFile = (dev, name) => join(homeOf(dev), "connector", name);
/** The device key in the sandbox device's 0600 file store (memory only). */
function deviceKey(dev, slot = "current") {
  const k = readJson(connFile(dev, "device.key"));
  const seed = k?.slots?.[slot];
  return seed ? keyFromSeed(Buffer.from(seed, "base64url")) : null;
}

/** A device's own `hc connect`, framed (the explicit-session guard re-checked here). */
class CoreClient {
  static async open(dev) {
    const j = devEnv(dev);
    const env = { ...process.env };
    for (const k of Object.keys(env)) if (j.unset.includes(k) || j.unset_prefixes.some((p) => k.startsWith(p))) delete env[k];
    Object.assign(env, j.env);
    if (env.HC_SESSION !== `rea-m08-${RUN}-${dev}`) throw new Error(`refusing HC_SESSION ${env.HC_SESSION}`);
    if (!resolve(env.XDG_RUNTIME_DIR).startsWith(resolve(SB_ROOT) + sep)) throw new Error("refusing: runtime dir outside the sandbox");
    if (realpathSync(j.hc) !== realpathSync(CORE_BIN)) throw new Error("refusing: not the vendored core");
    const c = new CoreClient();
    c.buf = Buffer.alloc(0); c.pending = new Map(); c.nextId = 1; c.hello = null;
    c.proc = spawn(j.hc, ["connect"], { env, stdio: ["pipe", "pipe", "ignore"] });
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

// ---- the owner's HTTP and WebSocket clients ------------------------------------------------------------
function client(base) {
  const origin = new URL(base).origin;
  const c = { base, origin, cookie: "", csrf: "" };
  c.call = async (method, path, body, { cookie = c.cookie, csrf = c.csrf, originHeader = origin } = {}) => {
    const h = {};
    if (body !== undefined) h["content-type"] = "application/json";
    if (originHeader) h.origin = originHeader;
    if (cookie) h.cookie = cookie;
    if (csrf) h["x-csrf-token"] = csrf;
    const r = await fetch(base + path, { method, headers: h, body: body === undefined ? undefined : JSON.stringify(body) });
    let json = null;
    try { json = await r.json(); } catch {}
    return { status: r.status, json, headers: r.headers };
  };
  c.login = async () => {
    const r = await c.call("POST", "/api/v1/auth/login", { username: "owner", password: PW }, { cookie: "", csrf: "" });
    c.cookie = (r.headers.get("set-cookie") || "").split(";")[0]; c.csrf = r.json?.csrf;
    return r.status;
  };
  c.reauth = async () => (await c.call("POST", "/api/v2/auth/reauth", { password: PW })).status;
  return c;
}

function syncSocket(c) {
  const sock = new WebSocket(c.base.replace(/^http/, "ws") + "/api/v2/events", { protocols: ["rea-sync.v1"], headers: { origin: c.origin, cookie: c.cookie } });
  const s = { sock, msgs: [], closed: null };
  sock.onmessage = (e) => { if (typeof e.data === "string") { const m = JSON.parse(e.data); m._at = Date.now(); s.msgs.push(m); } };
  sock.onclose = (e) => (s.closed = e.code);
  sock.onerror = () => {};
  s.open = new Promise((res) => { sock.onopen = () => res(true); setTimeout(() => res(false), 8000); });
  s.subscribe = () => sock.send(JSON.stringify({ type: "subscribe", since: null, topics: [] }));
  s.find = (pred) => s.msgs.find(pred);
  s.wait = (pred, ms = 5000) => until(() => s.msgs.some(pred), ms);
  return s;
}

/** A browser terminal socket (v1 or v2): output text and bytes, control messages, close. */
function termSocket(c, url, protocol) {
  const sock = new WebSocket(c.base.replace(/^http/, "ws") + url, { protocols: [protocol], headers: { origin: c.origin, cookie: c.cookie } });
  sock.binaryType = "arraybuffer";
  const t = { sock, text: "", bytes: 0, frames: 0, control: [], closed: null, closedAt: null };
  const dec = new TextDecoder();
  sock.onmessage = (e) => {
    if (typeof e.data === "string") { const m = JSON.parse(e.data); m._at = Date.now(); t.control.push(m); }
    else { t.bytes += e.data.byteLength; t.frames += 1; t.text += dec.decode(e.data, { stream: true }); if (t.text.length > 400000) t.text = t.text.slice(-200000); }
  };
  sock.onclose = (e) => { t.closed = e.code; t.closedAt = Date.now(); };
  sock.onerror = () => {};
  t.open = new Promise((res) => { sock.onopen = () => res(true); setTimeout(() => res(false), 8000); });
  t.hello = () => t.control.find((m) => m.type === "hello");
  t.until = (pred, ms = 8000) => until(() => pred(t), ms);
  t.type = (s) => sock.send(new TextEncoder().encode(s));
  return t;
}
const marks = (text) => [...text.matchAll(/S7MARK-(\d+)/g)].map((m) => Number(m[1]));

// ---- raw rea-connector.v1 clients ---------------------------------------------------------------------
function rawSocket(base, headers = {}) {
  const sock = new WebSocket(base.replace(/^http/, "ws") + "/api/v2/connector", { protocols: ["rea-connector.v1"], headers });
  sock.binaryType = "arraybuffer";
  const r = { sock, msgs: [], closed: null, reason: "", closedAt: null, opened: false };
  sock.onmessage = (e) => { if (typeof e.data === "string") { const m = JSON.parse(e.data); m._at = Date.now(); r.msgs.push(m); } };
  sock.onclose = (e) => { r.closed = e.code; r.reason = e.reason; r.closedAt = Date.now(); };
  sock.onerror = () => {};
  r.open = new Promise((res) => { sock.onopen = () => { r.opened = true; res(true); }; setTimeout(() => res(false), 8000); });
  r.msg = async (t, ms = 5000) => { await until(() => r.msgs.some((m) => m.t === t) || r.closed !== null, ms); return r.msgs.find((m) => m.t === t) ?? null; };
  r.send = (m) => sock.send(typeof m === "string" ? m : JSON.stringify(m));
  r.waitClose = (ms = 5000) => until(() => r.closed !== null, ms);
  return r;
}
function makeProof(key, hubId, hubNonce, deviceId, ts) {
  const dn = nonce();
  return { t: "auth.proof", device_id: deviceId, device_nonce: dn, ts, sig: signStr(key, S.proof(hubId, hubNonce, deviceId, dn, ts)) };
}

/** A raw HTTP upgrade to /api/v2/connector: its status (101 when it upgraded; the socket is
 *  dropped at once). */
function upgradeStatus(base, extra = {}) {
  return new Promise((res) => {
    const u = new URL(base + "/api/v2/connector");
    const req = http.request({ host: u.hostname, port: u.port, path: u.pathname, method: "GET",
      headers: { Connection: "Upgrade", Upgrade: "websocket", "Sec-WebSocket-Version": "13", "Sec-WebSocket-Key": randomBytes(16).toString("base64"), "Sec-WebSocket-Protocol": "rea-connector.v1", ...extra } });
    req.on("response", (r) => { r.resume(); res(r.statusCode); });
    req.on("upgrade", (_r, sock) => { sock.destroy(); res(101); });
    req.on("error", () => res(-1));
    req.setTimeout(5000, () => { req.destroy(); res(-2); });
    req.end();
  });
}

// ---- the run --------------------------------------------------------------------------------------------
let info, coreA, coreB;
const sockets = [];
const started = new Date().toISOString();
try {
  if (!existsSync(CONN_BIN)) throw new Error("build the connector first (connector/target/debug/herdr-rea-connector)");
  // Ed25519 self-check against the crate's vectors (protocol/rea-protocol/fixtures).
  const vec = readJson(`${ROOT}/protocol/rea-protocol/fixtures/connector/auth-vectors.json`);
  record("Ed25519 helper matches the crate's auth vectors", pubOf(keyFromSeed(Buffer.from(vec.keys.device.seed_hex, "hex"))) === vec.keys.device.pubkey);

  try { sandbox(["destroy", RUN]); } catch {}
  info = JSON.parse(sandbox(["hub-start", RUN, String(port)], { REA_HUB_CONNECTORS: "1", REA_HUB_NAME: "S7 Connector Hub" }).trim().split("\n").pop());
  const A = client(info.hub);
  const token = readFileSync(info.setup_token_file, "utf8").trim();
  let r = await A.call("POST", "/api/v1/setup", { token, username: "owner", password: PW }, { cookie: "", csrf: "" });
  const lst = await A.login();
  const re = await A.reauth();
  const on = await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true });
  const hub = (await A.call("GET", "/api/v2/hub")).json;
  record("sandbox Hub up: owner, step-up, connectors on", r.status === 200 && lst === 200 && re === 200 && on.status === 200 && /^hb_/.test(hub?.hub_id ?? ""), `${r.status} ${lst} ${re} ${on.status}`);
  sandbox(["core-start", RUN, "a"]); sandbox(["core-start", RUN, "b"]);
  coreA = await CoreClient.open("a"); coreB = await CoreClient.open("b");
  const CA = coreA.hello.core.id, CB = coreB.hello.core.id;
  record("desktop cores a and b up in the sandbox (own sessions, vendored 0.1.22)", /^[0-9a-f]{32}$/.test(CA) && /^[0-9a-f]{32}$/.test(CB) && CA !== CB && coreA.hello.version === "0.1.22");

  const S1 = syncSocket(A); sockets.push(S1);
  await S1.open; S1.subscribe();
  await S1.wait((m) => m.type === "snapshot");

  // ======================= pair A with the real connector; online =======================
  async function pairDevice(dev, name) {
    const win = await A.call("POST", "/api/v2/pairing/windows");
    const c = connector(dev, ["pair", "--hub", info.hub, "--code", win.json?.code ?? "", "--name", name, "--key-store", "file", "--allow-insecure-loopback"]);
    const ap = await A.call("POST", `/api/v2/pairing/requests/${c.json?.request_id}/approve`, { fingerprint_confirmed: true });
    const approvedAt = Date.now();
    let device = null;
    await until(() => (device = readJson(connFile(dev, "device.json"))) !== null, 15000, 200);
    return { win, pair: c, ap: ap.json, apStatus: ap.status, device, approvedAt };
  }
  let t0 = Date.now();
  const PA = await pairDevice("a", "S7 Desk A");
  const MA = PA.ap?.machine_id, DA = PA.ap?.device_id;
  record("pair A: real connector request, owner approval, signed approval collected (device.json)",
    PA.win.status === 201 && PA.pair.code === 0 && PA.apStatus === 200 && PA.device?.device_id === DA && PA.device?.machine_id === MA, `${PA.win.status} ${PA.apStatus} ${JSON.stringify(PA.pair.json).slice(0, 120)}`);
  let stA = null;
  await until(() => (stA = connStatus("a"))?.state === "online", 20000, 300);
  // Two figures (review S7): from the start of pairing (window, the connector's `pair`, the
  // approval), and from the moment the owner's approval returned.
  metrics.pairing_start_to_online_ms = Date.now() - t0;
  metrics.approval_to_online_ms = Date.now() - PA.approvedAt;
  record("A goes online: mutual authentication, welcome.machine_id = device.json's, hello.ack", stA?.state === "online" && stA.machine_id === MA && !stA.held,
    `${stA?.state}: ${metrics.approval_to_online_ms} ms after the approval returned (${metrics.pairing_start_to_online_ms} ms from the start of pairing)`);
  let devs = (await A.call("GET", "/api/v2/devices")).json;
  let mach = (await A.call("GET", "/api/v2/machines")).json;
  const mA = () => (mach || []).find((m) => m.machine_id === MA);
  record("Devices.online is true and machine A is online (route connector, its core)", devs?.find((d) => d.device_id === DA)?.online === true && mA()?.state === "online" && mA()?.route === "connector" && mA()?.core_id === CA,
    JSON.stringify({ online: devs?.find((d) => d.device_id === DA)?.online, state: mA()?.state, route: mA()?.route }));
  // Unreviewed: nothing of A's core is routed or shown yet.
  r = await A.call("GET", `/api/v2/machines/${MA}/workspace`);
  const hiddenTerms = (await A.call("GET", "/api/v2/terminals")).json;
  record("before the owner's review: A's workspace is not routed (409 pending_review) and none of its terminals are listed",
    r.status === 409 && r.json?.error?.code === "pending_review" && Array.isArray(hiddenTerms) && !hiddenTerms.some((t) => t.core_id === CA), `${r.status} ${r.json?.error?.code}`);
  r = await A.call("POST", `/api/v2/machines/${MA}/review`, { accept: true });
  record("owner review accepts A (reviewed)", r.status === 200 && r.json?.reviewed === true, `${r.status}`);

  // ======================= the sync bus shows A's workspace and terminals =======================
  const home = devEnv("a").env.HERDR_APP_HOME;
  t0 = Date.now();
  const run = await coreA.call("terminal.run", { argv: ["sh", "-c", "i=0; while :; do i=$((i+1)); echo S7MARK-$i; sleep 0.3; done"], cwd: home, name: "s7mark", keep: true, size: { cols: 100, rows: 30 } });
  const TA = run.address;
  const keyT = `${CA}/${TA}`;
  const gotT = await S1.wait((m) => m.type === "event" && m.topic === "terminals" && m.key === keyT && m.op === "upsert" && m.value?.state === "live", 5000);
  metrics.created_event_ms = gotT ? S1.find((m) => m.type === "event" && m.key === keyT)._at - t0 : null;
  const tv = S1.find((m) => m.type === "event" && m.key === keyT)?.value;
  const getA = await coreA.call("terminal.get", { terminal: TA });
  record("a terminal started on desktop A's core reaches the sync bus through the connector (TerminalView with A's machine and core)",
    gotT && tv?.machine_id === MA && tv?.core_id === CA && tv?.address === TA && tv?.pid === getA.pid && tv?.lease?.enforced === true, `${metrics.created_event_ms} ms ${JSON.stringify(tv).slice(0, 200)}`);
  const ws = S1.find((m) => m.type === "event" && m.topic === "workspaces" && m.key === MA);
  record("the sync bus shows A's machine online and its workspace summary", !!S1.find((m) => m.type === "event" && m.topic === "machines" && m.key === MA && m.value?.state === "online") && ws?.value?.core_id === CA,
    JSON.stringify(ws?.value));
  const terms = (await A.call("GET", `/api/v2/terminals?machine=${MA}`)).json;
  r = await A.call("GET", `/api/v2/machines/${MA}/workspace`);
  const docA = await coreA.call("doc.get", { name: "herdr-app" });
  record("GET /terminals?machine and GET /workspace of A are served (workspace live through the link, its core's version)",
    Array.isArray(terms) && terms.some((t) => t.ref === keyT && t.pid === getA.pid) && r.status === 200 && r.json?.source === "live" && r.json?.version === docA.version && r.json?.core_id === CA,
    `${r.status} v${r.json?.version}/${docA.version} ${r.json?.source}`);
  await until(async () => (await A.call("GET", "/api/v2/sync/status")).json?.machines?.find((m) => m.machine_id === MA)?.last_snapshot_ms != null, 5000, 200);
  let ss = (await A.call("GET", "/api/v2/sync/status")).json;
  const ssA = () => ss?.machines?.find((m) => m.machine_id === MA);
  record("GET /api/v2/sync/status: A on route connector, online, rea-connector.v1, versions, a snapshot",
    ssA()?.route === "connector" && ssA()?.online === true && ssA()?.protocol === "rea-connector.v1" && ssA()?.core_version === "0.1.22" && !!ssA()?.connector_version && ssA()?.last_snapshot_ms > 0 && ss.links >= 1,
    JSON.stringify(ssA()).slice(0, 300));
  const reg = readJson(connFile("a", "registry.json"));
  record("the registry push reaches A (connector/registry.json lists machine A and device A)", !!reg?.machines?.some((m) => m.machine_id === MA) && !!reg?.devices?.some((d) => d.device_id === DA));
  const sOut = (await A.call("GET", "/api/v2/sync/status", undefined, { cookie: "", csrf: "" })).status;
  record("sync/status needs the owner's session", sOut === 401, `${sOut}`);

  // ======================= attach through the connector (v2 observe, v1) =======================
  const cid = clientId();
  const W = termSocket(A, `/api/v2/attach/${CA}/${TA}?cols=100&rows=30&mode=observe&fit=keep&resumed=0&client_id=${cid}`, "rea-terminal.v2"); sockets.push(W);
  await W.open;
  await W.until((t) => !!t.hello(), 8000);
  const h = W.hello();
  await W.until((t) => marks(t.text).length >= 2, 6000);
  const m1 = Math.max(...marks(W.text), 0);
  await sleep(1500);
  const m2 = Math.max(...marks(W.text), 0);
  record("v2 attach through the connector: hello pid and created_ms equal terminal.get's, mode observe, the output marker continues",
    h?.terminal?.pid === getA.pid && h?.terminal?.created_ms === getA.created_ms && h?.terminal?.core_id === CA && h?.terminal?.machine_id === MA && h?.mode === "observe" && m2 > m1 && m1 > 0,
    `pid ${h?.terminal?.pid}/${getA.pid} marks ${m1}->${m2} bytes ${W.bytes} closed ${W.closed} ${JSON.stringify(W.control.map((m) => m.type))}`);
  W.type("echo S7HACK-OBSERVER\r");
  await sleep(1500);
  const screen = await coreA.call("terminal.read", { terminal: TA, lines: 200 });
  ss = (await A.call("GET", "/api/v2/sync/status")).json;
  record("observer input is dropped: nothing reaches the PTY, the Hub counts it (input_refused)", !String(screen.text ?? "").includes("S7HACK") && !W.text.includes("S7HACK") && ssA()?.input_refused >= 1,
    `input_refused ${ssA()?.input_refused}`);
  const W2 = termSocket(A, `/api/v2/attach/${CA}/${TA}?cols=100&rows=30&mode=auto&client_id=${clientId()}`, "rea-terminal.v2"); sockets.push(W2);
  await W2.open; await W2.until((t) => !!t.hello(), 8000);
  record("v2 auto on a machine whose policy has control off: capability_disabled, watching only", W2.control.some((m) => m.type === "error" && m.code === "capability_disabled") && W2.hello()?.mode === "observe",
    JSON.stringify(W2.control.map((m) => m.type + ":" + (m.code ?? m.mode))));
  W2.sock.close();
  const V1 = termSocket(A, `/api/v1/attach/${CA}/${TA}?cols=100&rows=30`, "rea-terminal.v1"); sockets.push(V1);
  await V1.open; await V1.until((t) => !!t.hello() && marks(t.text).length >= 2, 8000);
  record("v1 relay: /api/v1/attach/<core_id>/tN of a desktop terminal (hello ref, watching, live output)", V1.hello()?.terminal?.ref === keyT && V1.hello()?.mode === "observe" && marks(V1.text).length >= 2,
    `${JSON.stringify(V1.hello() ?? null)} ${JSON.stringify(V1.control.slice(0, 3))} closed ${V1.closed}`);
  V1.sock.close();
  // The credit chain: 3 MB through one observe stream, nothing dropped, in order.
  const burst = await coreA.call("terminal.run", { argv: ["sh", "-c", "sleep 2; head -c 3000000 /dev/zero | tr '\\0' 'x' | fold -w 100; echo S7BURST-END; sleep 600"], cwd: home, name: "s7burst", keep: true, size: { cols: 120, rows: 30 } });
  const B3 = termSocket(A, `/api/v2/attach/${CA}/${burst.address}?cols=120&rows=30&mode=observe&client_id=${clientId()}`, "rea-terminal.v2"); sockets.push(B3);
  await B3.open; await B3.until((t) => !!t.hello(), 8000);
  t0 = Date.now();
  let xs = 0;
  const countX = () => { xs = B3.bytes; return B3.text.includes("S7BURST-END"); };
  const ended = await until(countX, 60000, 100);
  metrics.burst_ms = Date.now() - t0; metrics.burst_bytes = B3.bytes;
  ss = (await A.call("GET", "/api/v2/sync/status")).json;
  record("credit chain: a 3 MB burst arrives whole through the connector (end marker, >= 3 MB, data_dropped 0)", ended && xs >= 3000000 && ssA()?.data_dropped === 0,
    `${metrics.burst_bytes} bytes in ${metrics.burst_ms} ms, dropped ${ssA()?.data_dropped}`);
  B3.sock.close();
  await coreA.call("terminal.kill", { terminal: burst.address });

  // Review S7 (critical): sustained output. Two terminals running `yes`, each watched through the
  // connector for 30 s: the link must stay up (one stream.credit per DATA frame and one DATA
  // frame per core frame used to exceed the connector's 300 messages per second and cut the link
  // 4429 after about 2 s), nothing is dropped, and the DATA rate follows bandwidth.
  ss = (await A.call("GET", "/api/v2/sync/status")).json;
  const busySince = ssA()?.link_since_ms, dropped0 = ssA()?.data_dropped ?? 0;
  const auditLen0 = readFileSync(connFile("a", "audit.jsonl"), "utf8").length;
  const yesT = [];
  for (const n of [1, 2]) yesT.push(await coreA.call("terminal.run", { argv: ["yes", `S7YES-${n}`], cwd: home, name: `s7yes${n}`, keep: true, size: { cols: 120, rows: 30 } }));
  const Y = yesT.map((t) => termSocket(A, `/api/v2/attach/${CA}/${t.address}?cols=120&rows=30&mode=observe&client_id=${clientId()}`, "rea-terminal.v2"));
  sockets.push(...Y);
  for (const y of Y) { await y.open; await y.until((t) => !!t.hello(), 8000); }
  const yStart = Date.now();
  const yesMs = Number(process.env.S7_BUSY_MS || 30000);
  let half = null;
  while (Date.now() - yStart < yesMs && Y.every((y) => y.closed === null)) {
    await sleep(500);
    if (!half && Date.now() - yStart >= yesMs / 2) half = Y.map((y) => y.bytes);
  }
  const yElapsed = Date.now() - yStart;
  const yBytes = Y.map((y) => y.bytes), yFrames = Y.map((y) => y.frames);
  const stillOpen = Y.every((y) => y.closed === null);
  ss = (await A.call("GET", "/api/v2/sync/status")).json;
  const auditNew = readFileSync(connFile("a", "audit.jsonl"), "utf8").slice(auditLen0);
  metrics.busy_streams = { seconds: Math.round(yElapsed / 100) / 10, bytes: yBytes, browser_frames: yFrames, mb_per_s: yBytes.map((b) => Math.round(b / yElapsed / 10.24) / 100), frames_per_s: yFrames.map((f) => Math.round(f * 1000 / yElapsed)) };
  record("busy streams: two `yes` terminals watched for 30 s through the connector, the link stays up (same link, connector online, no 4429), output keeps flowing in the second half, nothing dropped",
    stillOpen && yElapsed >= yesMs - 1000 && connStatus("a")?.state === "online" && ssA()?.link_since_ms === busySince && ssA()?.online === true && !auditNew.includes("hub_protocol_error") &&
    (ssA()?.data_dropped ?? 0) === dropped0 && yBytes.every((b, i) => b > 1000000 && half && b > half[i]),
    `${JSON.stringify(metrics.busy_streams)} closed ${Y.map((y) => y.closed)} lost ${JSON.stringify(Y.map((y) => y.control.find((m) => m.type === "lost")?.reason ?? null))} link ${ssA()?.link_since_ms === busySince ? "same" : "changed"}`);
  for (const y of Y) y.sock.close();
  for (const t of yesT) await coreA.call("terminal.kill", { terminal: t.address });
  await sleep(500);

  // ======================= restart the connector: a fresh snapshot =======================
  const snaps0 = ssA()?.snapshots ?? 0, lastSnap0 = ssA()?.last_snapshot_ms ?? 0;
  const linkSince0 = ssA()?.link_since_ms;
  const stop = connector("a", ["stop"]);
  await until(async () => (await A.call("GET", "/api/v2/machines")).json?.find((m) => m.machine_id === MA)?.state === "offline", 8000, 200);
  const offlineSeen = !!S1.find((m) => m.type === "event" && m.topic === "machines" && m.key === MA && m.value?.state === "offline");
  const lostW = await W.until((t) => t.closed !== null, 5000);
  const ens = connector("a", ["ensure-running"]);
  await until(() => connStatus("a")?.state === "online", 20000, 300);
  await until(async () => { ss = (await A.call("GET", "/api/v2/sync/status")).json; return ssA()?.online && ssA()?.last_snapshot_ms > lastSnap0; }, 10000, 200);
  const termsAfter = (await A.call("GET", `/api/v2/terminals?machine=${MA}`)).json;
  record("connector restart: the machine went offline (browser streams lost), then online with a fresh snapshot; the terminal is listed again with its pid",
    stop.json?.stopped === true && ens.json?.running === true && offlineSeen && lostW && W.control.some((m) => m.type === "lost" && m.reason === "machine_offline") && ssA()?.last_snapshot_ms > lastSnap0 && ssA()?.link_since_ms !== linkSince0 &&
    termsAfter.some((t) => t.ref === keyT && t.pid === getA.pid),
    `snapshots ${snaps0} -> new link ${ssA()?.snapshots}; lost ${JSON.stringify(W.control.find((m) => m.type === "lost"))}`);

  // ======================= rotation =======================
  const oldKey = deviceKey("a");
  const fpr0 = (await A.call("GET", "/api/v2/devices")).json?.find((d) => d.device_id === DA)?.pubkey_fpr;
  const rot = connector("a", ["rotate"]);
  let fpr1 = fpr0;
  await until(async () => { fpr1 = (await A.call("GET", "/api/v2/devices")).json?.find((d) => d.device_id === DA)?.pubkey_fpr; return fpr1 !== fpr0; }, 10000, 200);
  await until(() => readFileSync(connFile("a", "audit.jsonl"), "utf8").includes("\"device_rotated\""), 5000, 200);
  const slots = Object.keys(readJson(connFile("a", "device.key"))?.slots ?? {});
  const newKey = deviceKey("a");
  record("rotate: device.rotate, rotate.ack, the key promoted, rotate.done (the Hub holds the new key; one slot)",
    rot.json?.ok === true && fpr1 !== fpr0 && slots.join() === "current" && pubOf(newKey) !== pubOf(oldKey) && connStatus("a")?.state === "online", `${fpr0} -> ${fpr1} slots ${slots.join()}`);
  connector("a", ["stop"]);
  connector("a", ["ensure-running"]);
  const backOnline = await until(() => connStatus("a")?.state === "online", 20000, 300);
  record("after rotation the connector authenticates with the new key", backOnline);

  // ======================= authentication negatives (raw clients) =======================
  const hubPub = hub.hub_pubkey, HID = hub.hub_id;
  let R = rawSocket(info.hub); await R.open;
  let ch = await R.msg("auth.challenge");
  record("auth.challenge verifies with the Hub key (v 1, this Hub, 32-byte nonce, fresh ts)", ch?.v === 1 && ch.hub_id === HID && Buffer.from(ch.hub_nonce, "base64url").length === 32 && Math.abs(ch.ts - Date.now()) < 5000 && verifyStr(hubPub, S.challenge(HID, ch.hub_nonce, ch.ts), ch.hub_sig));
  const impostor = keyFromSeed(randomBytes(32));
  R.send(makeProof(impostor, HID, ch.hub_nonce, DA, Date.now()));
  await R.waitClose();
  record("an impostor key for A's device id: 4401 bad_signature, nothing else sent", R.closed === 4401 && R.reason === "bad_signature" && !R.msgs.some((m) => m.t === "welcome" || m.t === "revoked"), `${R.closed} ${R.reason}`);
  // A proof for socket 1's challenge, replayed on socket 2 (socket 1 never answers).
  const R1 = rawSocket(info.hub); await R1.open; const ch1 = await R1.msg("auth.challenge");
  const R2 = rawSocket(info.hub); await R2.open; await R2.msg("auth.challenge");
  R2.send(makeProof(newKey, HID, ch1.hub_nonce, DA, Date.now()));
  await R2.waitClose(); R1.sock.close();
  record("a valid proof replayed on another socket (another challenge): 4401 bad_signature", R2.closed === 4401 && R2.reason === "bad_signature", `${R2.closed} ${R2.reason}`);
  R = rawSocket(info.hub); await R.open; ch = await R.msg("auth.challenge");
  R.send(makeProof(newKey, HID, ch.hub_nonce, DA, Date.now() - 125000));
  await R.waitClose();
  record("a stale proof (ts 125 s old): 4401 bad_signature", R.closed === 4401 && R.reason === "bad_signature", `${R.closed} ${R.reason}`);
  R = rawSocket(info.hub); await R.open; ch = await R.msg("auth.challenge");
  R.send(makeProof(oldKey, HID, ch.hub_nonce, DA, Date.now()));
  await R.waitClose();
  record("the key before the rotation no longer authenticates (rotate.done cleared it): 4401", R.closed === 4401, `${R.closed} ${R.reason}`);
  R = rawSocket(info.hub); await R.open; await R.msg("auth.challenge");
  R.send(JSON.stringify({ t: "auth.proof", pad: "x".repeat(5000) }));
  await R.waitClose();
  const big = R.closed;
  R = rawSocket(info.hub); await R.open; await R.msg("auth.challenge");
  R.sock.send(new Uint8Array([1, 0, 0, 0, 0, 65]));
  await R.waitClose();
  record("pre-auth limits: a text over 4 KiB and a binary frame before authentication close 4401", big === 4401 && R.closed === 4401, `${big} ${R.closed}`);
  t0 = Date.now();
  R = rawSocket(info.hub); await R.open; await R.msg("auth.challenge");
  await R.waitClose(15000);
  metrics.preauth_timeout_ms = R.closedAt - t0;
  record("pre-auth timeout: no proof within 10 s closes 4401", R.closed === 4401 && metrics.preauth_timeout_ms >= 9500 && metrics.preauth_timeout_ms <= 12500, `${R.closed} after ${metrics.preauth_timeout_ms} ms`);
  const withCookie = await upgradeStatus(info.hub, { Cookie: "rea_session=x" });
  const withOrigin = await upgradeStatus(info.hub, { Origin: info.hub });
  const noProto = await upgradeStatus(info.hub, { "Sec-WebSocket-Protocol": "chat" });
  record("the device route refuses a Cookie (403) and an Origin (403); another subprotocol 400", withCookie === 403 && withOrigin === 403 && noProto === 400, `${withCookie} ${withOrigin} ${noProto}`);
  record("A's link was never disturbed by the negatives", connStatus("a")?.state === "online" && (await A.call("GET", "/api/v2/devices")).json?.find((d) => d.device_id === DA)?.online === true);

  // ======================= device B: 4409 hijack of A's core id =======================
  await A.reauth();
  const PB = await pairDevice("b", "S7 Desk B");
  const MB = PB.ap?.machine_id, DB = PB.ap?.device_id;
  await until(() => connStatus("b")?.state === "online", 20000, 300);
  record("pair B on its own core: online", connStatus("b")?.state === "online" && PB.device?.machine_id === MB);
  connector("b", ["stop"]);
  // B's connector, run as device a: its core (A's) answers hello with A's core id.
  const hij = connector("b", ["ensure-running"], "a");
  let stB = null;
  await until(() => (stB = connector("b", ["status"], "a").json)?.state === "identity_conflict", 15000, 300);
  mach = (await A.call("GET", "/api/v2/machines")).json;
  const mB = (mach || []).find((m) => m.machine_id === MB);
  ss = (await A.call("GET", "/api/v2/sync/status")).json;
  // `started`, not `running` (S19): the daemon lives about 50 ms here (start, hello, 4409, stop), so
  // ensure-running's 50 ms poll can miss it. An S19 review rerun showed that race (running=false, every
  // other condition true); that it caused this check's one failure in the S19 security run is an
  // inference (that run's detail did not say which condition failed), so the detail names every
  // condition (S19 review).
  const hijOk = { started: hij.json?.started === true, state: stB?.state === "identity_conflict", coreB: mB?.core_id === CB, onlineA: ssA()?.online === true };
  record("4409 hijack: device B claiming A's core id is closed 4409 identity_conflict and stops; B keeps its own core id",
    Object.values(hijOk).every(Boolean),
    `${JSON.stringify(hijOk)} ensure-running=${JSON.stringify({ code: hij.code, running: hij.json?.running, started: hij.json?.started, error: hij.json?.error })} state=${stB?.state} error=${JSON.stringify(stB?.error)} coreB=${mB?.core_id === CB}${mB ? "" : " (B's machine not listed)"} Aonline=${ssA()?.online}`);
  const auditRows = async () => (await A.call("GET", "/api/v1/admin/info")).json?.audit ?? [];
  let rows = await auditRows();
  record("the hijack is audited (identity_conflict naming B and A's core)", rows.some((r) => r.event === "identity_conflict" && String(r.detail).includes(DB) && String(r.detail).includes(CA)),
    JSON.stringify(rows.slice(0, 5).map((r) => r.event)));
  const W3 = termSocket(A, `/api/v2/attach/${CA}/${TA}?cols=100&rows=30&mode=observe&client_id=${clientId()}`, "rea-terminal.v2"); sockets.push(W3);
  await W3.open; await W3.until((t) => !!t.hello() && marks(t.text).length >= 1, 8000);
  record("after the hijack attempt A keeps its route (online, attach works)", connStatus("a")?.state === "online" && W3.hello()?.terminal?.pid === getA.pid, `${W3.hello()?.terminal?.pid}`);
  W3.sock.close();

  // ======================= message flood (raw client as device B, its own core) =======================
  const keyB = deviceKey("b");
  R = rawSocket(info.hub); await R.open; ch = await R.msg("auth.challenge");
  const pB = makeProof(keyB, HID, ch.hub_nonce, DB, Date.now());
  R.send(pB);
  const wB = await R.msg("welcome");
  const helloFx = readJson(`${ROOT}/protocol/rea-protocol/fixtures/connector/c2h-hello.json`);
  helloFx.core.id = CB; helloFx.core.session = sessionOf("b"); helloFx.key_store = "file";
  R.send(helloFx);
  const ack = await R.msg("hello.ack");
  record("raw client as B: welcome binds B's machine and our nonce (hub_sig2), hello.ack for B's own core",
    wB?.machine_id === MB && verifyStr(hubPub, S.welcome(HID, pB.device_nonce, wB.session_id, wB.machine_id), wB.hub_sig2) && /^cs_/.test(wB.session_id) && !!ack, `${wB?.machine_id === MB} ${!!ack}`);
  for (let i = 0; i < 2600 && R.closed === null; i++) R.send({ t: "ping", ts: Date.now() });
  await R.waitClose(5000);
  record("over 300 messages per second (burst 2000) closes 4429", R.closed === 4429, `${R.closed} ${R.reason}`);
  // TM-20 after authentication: a text over 1 MiB on a live link closes 4413.
  R = rawSocket(info.hub); await R.open; ch = await R.msg("auth.challenge");
  R.send(makeProof(keyB, HID, ch.hub_nonce, DB, Date.now()));
  await R.msg("welcome");
  R.send(helloFx);
  const ack2 = await R.msg("hello.ack");
  R.send(JSON.stringify({ t: "ping", ts: Date.now(), pad: "x".repeat(1100 * 1024) }));
  await R.waitClose(5000);
  record("TM-20: after hello.ack a 1.1 MiB text frame closes 4413", !!ack2 && R.closed === 4413, `${!!ack2} ${R.closed} ${R.reason}`);

  // ======================= hold and rebind (B's core wiped) =======================
  sandbox(["core-stop", RUN, "b"]);
  rmSync(join(devEnv("b").env.XDG_STATE_HOME, "herdr-core", sessionOf("b"), "core.json"), { force: true });
  sandbox(["core-start", RUN, "b"]);
  coreB.close(); coreB = await CoreClient.open("b");
  const CB2 = coreB.hello.core.id;
  connector("b", ["ensure-running"]);
  let stB2 = null;
  await until(() => (stB2 = connStatus("b"))?.state === "online" && !!stB2.held, 20000, 300);
  mach = (await A.call("GET", "/api/v2/machines")).json;
  let mB2 = (mach || []).find((m) => m.machine_id === MB);
  ss = (await A.call("GET", "/api/v2/sync/status")).json;
  const ssB = ss?.machines?.find((m) => m.machine_id === MB);
  record("a wiped core (new core id) is held: hold core_identity_changed, the machine identity_conflict, not routed, sync/status names the core it waits for",
    CB2 !== CB && stB2?.held === "core_identity_changed" && mB2?.state === "identity_conflict" && (await A.call("GET", `/api/v2/machines/${MB}/workspace`)).status === 409 &&
    ssB?.held === "core_identity_changed" && ssB?.online === false && ssB?.pending_core_id === CB2, `${stB2?.state} held=${stB2?.held} ${mB2?.state} ${JSON.stringify({ held: ssB?.held, pending: ssB?.pending_core_id === CB2 })}`);
  r = await A.call("POST", `/api/v2/machines/${MB}/rebind`, { core_id: CB });
  record("rebind to a core id the machine does not wait for: 409 not_held", r.status === 409 && r.json?.error?.code === "not_held", `${r.status} ${r.json?.error?.code}`);
  await A.reauth();
  r = await A.call("POST", `/api/v2/machines/${MB}/rebind`, { core_id: CB2 });
  let stB3 = null;
  await until(() => !(stB3 = connStatus("b"))?.held && stB3?.state === "online", 10000, 200);
  mach = (await A.call("GET", "/api/v2/machines")).json;
  mB2 = (mach || []).find((m) => m.machine_id === MB);
  record("POST /rebind (step-up) binds the new core: the link resumes, the machine is online with the new core id",
    r.status === 200 && r.json?.core_id === CB2 && !stB3?.held && mB2?.state === "online" && mB2?.core_id === CB2, `${r.status} ${mB2?.state} ${stB3?.held}`);

  // ======================= connectors off: 404, links closed =======================
  // A raw socket as B authenticates first and says hello only after connectors went off.
  const RO = rawSocket(info.hub); sockets.push(RO); await RO.open; const chO = await RO.msg("auth.challenge");
  RO.send(makeProof(keyB, HID, chO.hub_nonce, DB, Date.now()));
  const wO = await RO.msg("welcome");
  r = await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: false });
  const helloB2 = { ...helloFx, core: { ...helloFx.core, id: CB2 } };
  RO.send(helloB2);
  await RO.waitClose(5000);
  record("a socket authenticated before connectors were turned off and saying hello after it: closed 4404, no hello.ack",
    !!wO && RO.closed === 4404 && !RO.msgs.some((m) => m.t === "hello.ack" || m.t === "hold"), `${!!wO} ${RO.closed} ${RO.reason}`);
  const offA = await until(() => connStatus("a")?.state === "server_disabled", 8000, 300);
  const off404 = await upgradeStatus(info.hub);
  record("connectors off: the live links close (connector server_disabled) and the endpoint answers 404", r.status === 200 && offA && off404 === 404, `${r.status} ${connStatus("a")?.state} ${off404}`);
  r = await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true });
  connector("a", ["stop"]); connector("a", ["ensure-running"]);
  await until(() => connStatus("a")?.state === "online", 20000, 300);
  record("connectors on again: A reconnects (after its restart)", r.status === 200 && connStatus("a")?.state === "online");

  // ======================= revocation =======================
  const W4 = termSocket(A, `/api/v2/attach/${CA}/${TA}?cols=100&rows=30&mode=observe&client_id=${clientId()}`, "rea-terminal.v2"); sockets.push(W4);
  await W4.open; await W4.until((t) => !!t.hello() && marks(t.text).length >= 1, 8000);
  const before = await coreA.call("terminal.get", { terminal: TA });
  const keyA = deviceKey("a");
  // Two raw sockets as A that authenticate before the revoke and say hello after it (review S7,
  // critical): one with A's core, one with a new core id (a would-be hold).
  const helloA = { ...helloFx, core: { ...helloFx.core, id: CA, session: sessionOf("a") } };
  const race = [];
  for (let i = 0; i < 2; i++) {
    const Rr = rawSocket(info.hub); sockets.push(Rr); await Rr.open; const c = await Rr.msg("auth.challenge");
    const p = makeProof(keyA, HID, c.hub_nonce, DA, Date.now());
    Rr.send(p);
    race.push({ R: Rr, p, welcome: await Rr.msg("welcome") });
  }
  const marksOf = async () => Math.max(0, ...marks(String((await coreA.call("terminal.read", { terminal: TA, lines: 50 })).text ?? "")));
  const markBefore = await marksOf();
  await A.reauth();
  t0 = Date.now();
  r = await A.call("POST", `/api/v2/devices/${DA}/revoke`, {});
  // The race: hello right after the revoke, on the sockets that authenticated before it.
  const pendingCore = randomBytes(16).toString("hex");
  race[0].R.send(helloA);
  race[1].R.send({ ...helloA, core: { ...helloA.core, id: pendingCore } });
  await W4.until((t) => t.closed !== null, 5000);
  metrics.revoke_cut_ms = W4.closedAt ? W4.closedAt - t0 : null;
  let stRev = null;
  await until(() => (stRev = connStatus("a"))?.state === "revoked", 8000, 200);
  const after = await coreA.call("terminal.get", { terminal: TA });
  record("revocation cuts the link within 1 s: the relayed stream gets lost machine_revoked and 4403",
    r.status === 200 && W4.closed === 4403 && W4.control.some((m) => m.type === "lost" && m.reason === "machine_revoked") && metrics.revoke_cut_ms <= 1000, `${r.status} ${W4.closed} in ${metrics.revoke_cut_ms} ms`);
  record("revocation leaves the terminal running: same pid and created_ms (read through A's own HC_SESSION)",
    after.state === "live" && after.pid === before.pid && after.created_ms === before.created_ms && after.pid === getA.pid, `${before.pid}/${after.pid} ${after.state}`);
  for (const x of race) await x.R.waitClose(5000);
  const raceOk = race.map((x) => {
    const rv = x.R.msgs.find((m) => m.t === "revoked");
    return !!x.welcome && x.R.closed === 4403 && !!rv?.sig && verifyStr(hubPub, S.revoked(HID, DA, x.p.device_nonce), rv.sig) && !x.R.msgs.some((m) => ["hello.ack", "hold", "registry", "prefs"].includes(m.t));
  });
  ss = (await A.call("GET", "/api/v2/sync/status")).json;
  mach = (await A.call("GET", "/api/v2/machines")).json;
  record("a socket authenticated before the revoke and saying hello after it gets the signed revoked and 4403 (no hello.ack, registry or prefs), with A's core and with a new core id",
    raceOk.every(Boolean) && ssA()?.online === false && mA()?.state === "revoked", `${JSON.stringify(raceOk)} closes ${race.map((x) => x.R.closed)} A ${mA()?.state} online ${ssA()?.online}`);
  await A.reauth();
  r = await A.call("POST", `/api/v2/machines/${MA}/rebind`, { core_id: pendingCore });
  record("the revoked machine is not held for the new core id and cannot be rebound (409; still revoked, no pending core)",
    r.status === 409 && mA()?.state === "revoked" && ssA()?.pending_core_id == null, `${r.status} ${r.json?.error?.code} ${mA()?.state}`);
  await sleep(1500);
  const markAfter = await marksOf();
  record("after the revoke the marker keeps counting (read through A's own HC_SESSION)", markAfter > markBefore && markBefore > 0, `${markBefore} -> ${markAfter}`);
  rows = await auditRows();
  record("the revocation is audited (device_revoked)", rows.some((x) => x.event === "device_revoked" && String(x.detail).includes(DA)), JSON.stringify(rows.slice(0, 6).map((x) => x.event)));
  devs = (await A.call("GET", "/api/v2/devices")).json;
  record("the connector deletes its credential (revoked, no device.json, no key) and the Hub shows the device revoked and offline",
    stRev?.state === "revoked" && !existsSync(connFile("a", "device.json")) && deviceKey("a") === null && devs?.find((d) => d.device_id === DA)?.revoked !== null && devs?.find((d) => d.device_id === DA)?.online === false,
    `${stRev?.state}`);
  R = rawSocket(info.hub); await R.open; ch = await R.msg("auth.challenge");
  const pR = makeProof(keyA, HID, ch.hub_nonce, DA, Date.now());
  R.send(pR);
  await R.waitClose();
  const rv = R.msgs.find((m) => m.t === "revoked");
  record("re-authentication after revocation is refused: signed revoked over our nonce, then 4403",
    R.closed === 4403 && !!rv?.sig && verifyStr(hubPub, S.revoked(HID, DA, pR.device_nonce), rv.sig) && !R.msgs.some((m) => m.t === "welcome"), `${R.closed} ${R.reason}`);

  // ======================= upgrade rate limit (last: it holds for a minute) =======================
  const statuses = [];
  for (let i = 0; i < 40; i++) { const s = await upgradeStatus(info.hub); statuses.push(s); if (s === 429) break; }
  record("more than 30 upgrades a minute from one address: 429", statuses.at(-1) === 429 && statuses.length <= 31, `${statuses.length} tries, last ${statuses.at(-1)}`);
} catch (e) {
  record("the run completed", false, e.stack || String(e));
} finally {
  for (const s of sockets) { try { s.sock.close(); } catch {} }
  for (const c of [coreA, coreB]) c?.close();
  for (const d of ["a", "b"]) { try { connector(d, ["stop"]); connector(d, ["stop"], "a"); } catch {} }
  // S7_LOG_DIR (debugging only): keep the Hub's and the connectors' logs before the run goes.
  if (process.env.S7_LOG_DIR) {
    for (const [from, to] of [[info?.log, "gateway.log"], [`${SB_ROOT}/${RUN}/a/home/connector/connector.log`, "connector-a.log"], [`${SB_ROOT}/${RUN}/b/home/connector/connector.log`, "connector-b.log"]]) {
      try { if (from && existsSync(from)) writeFileSync(join(process.env.S7_LOG_DIR, to), readFileSync(from)); } catch {}
    }
  }
  try { sandbox(["destroy", RUN]); } catch (e) { console.error("destroy:", e.message); }
  const passed = results.filter((r) => r.result === "PASS").length, failed = results.length - passed;
  const report = { suite: "S7 Hub connector endpoint with the real connector (m08-connector.mjs)", label: "newly executed", started, ended: new Date().toISOString(), passed, failed, metrics, results };
  if (out) writeFileSync(out, JSON.stringify(report, null, 1) + "\n");
  console.log(`\n${passed} passed, ${failed} failed`);
  process.exitCode = failed ? 1 : 0;
}
