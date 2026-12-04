// HERDR REA M08 S19: the security pass (threat model docs/ECOSYSTEM-SECURITY.md, gate 28). The rows
// the earlier suites left open, end to end, with a real sandbox Hub (gateway/target/debug), the REAL
// connector (connector/target/debug, file key store) on two sandbox desktops that run their own
// vendored herdr-core 0.1.22, and raw rea-connector.v1 clients (Node crypto Ed25519) for what the
// real connector never sends.
//
//   M08_SANDBOX_ROOT=<repo>/.tools/m08/<root> node gateway/tests/m08-security.mjs <port> [out.json]
//
// Sandbox run "sc": hub (the Hub, its own core), a (desktop A: core rea-m08-sc-a, connector), b
// (desktop B: core rea-m08-sc-b, connector, then raw clients with B's key). Cores and connectors run
// with SHELL=scripts/m08/neutral-shell.sh and a throwaway HOME inside the device, so no shell file
// of the person is ever read. Each check names its threat row (TM-nn):
//
//   static TM-02 no certificate-verification bypass in connector/src (the pattern is self-tested on
//          plain and path-qualified forms first); TM-15 no raw-HTML sink in the
//          web app; TM-16 no xterm clipboard addon or OSC 52 handler (source scans, no runtime).
//
//   TM-12  the session cookie (__Host-, HttpOnly, Secure, SameSite=Strict, Path=/, no Domain); the
//          database holds the token's SHA-256 only; every step-up route without a step-up is 403
//          reauth_required and changes nothing; a revoked session's cookie is 401.
//   TM-13  Origin https://evil.example, "null", another port of the Hub's address and no Origin, each
//          on /api/v2/events, /api/v2/attach and /api/v1/attach: exactly 403, the upgrade never
//          happens; /api/v2/connector with Origin https://evil.example or "null": 403.
//   TM-15  a hostile program on desktop A sets a 10 KB title with markup and U+202E: the Hub's view
//          keeps the markup as text, strips the override and caps the length.
//   TM-10  device credentials on /api/v2/machines: 401; with layout_edit turned off locally, the
//          workspace is read-only (capability_disabled) and a workspace op through /api/v2 is 403
//          capability_disabled, nothing written (doc version unchanged); on again, the op applies.
//   TM-30  (AR-2, a documented negative test, not a control) while a web client holds control of a
//          desktop terminal, `hc send` on the owning machine still types into it.
//   TM-27  markers typed by the holder, by an observer and by `hc send` never reach the Hub's audit
//          table, the connector's audit.jsonl, the Hub log, connector.log or status.json; every
//          destructive op of the run (terminals ended by space.remove, a session revoked, a machine
//          forgotten, a device revoked) has its audit entry (Hub, and the connector for the op).
//   TM-01  raw proofs: for another hub_id, with a ts 125 s in the future, for an unknown device: 4401.
//   TM-31  a hello with desktop_lease_support=false (app 0.8.0) gives lease_enforced=false on the
//          Machines API and the sync bus (controls: app 0.7.9 false, a supporting 0.8.0 hello true).
//   TM-20  on an authenticated link: a binary frame over 64 KiB closes 4413; another binary kind or
//          a short frame 4400; exactly 64 KiB passes (the link stays and answers a ping).
//   TM-06  a device whose credential expired (expiry moved in the sandbox database): a raw proof is
//          4401 credential_expired and the real connector stops in auth_required credential_expired.
//   TM-21  an event storm: 50 terminals on A's core relabelled about 1000 times a second for
//          SEC_STORM_S seconds (default 60): the Hub's memory, a stale client's resync, the Hub's
//          view against the core afterwards, the link, the core's answers during the storm.
//   TM-22  SIGKILL of A's connector while a web client holds a lease: the rea.control entry is
//          cleared within 40 s of the connector being online again.
//   TM-11  the local kill switch (remote_access=false written on A) cuts the real Hub's link within
//          2 s (machine offline, the relayed stream lost); audit.jsonl survives wiping the Hub DB.
//   TM-26  a scan of every file the run made (Hub data with a full SQL dump of gateway.db, the Hub
//          log, connector homes, app homes, core state): no owner password, setup token, pairing
//          code, session token, device seed or Hub seed outside their own key files.
// The run is destroyed at the end. Evidence holds no key material, codes or tokens.
import { execFileSync, spawn } from "node:child_process";
import { createHash, createPrivateKey, createPublicKey, randomBytes, sign as edSign, verify as edVerify } from "node:crypto";
import { existsSync, lstatSync, mkdirSync, readFileSync, readdirSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import http from "node:http";
import { dirname, join, relative, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const SBX = `${ROOT}/scripts/m08-sandbox.sh`;
const CORE_BIN = `${ROOT}/.tools/vendor-core-linux/0.1.22/herdr-core`;
const CONN_BIN = process.env.REA_SEC_CONNECTOR ?? `${ROOT}/connector/target/debug/optermix-connector`;
const NEUTRAL_SHELL = `${ROOT}/scripts/m08/neutral-shell.sh`;
const SB_ROOT = process.env.M08_SANDBOX_ROOT;
const RUN = "sc";
const [port, out] = process.argv.slice(2);
if (!port || !SB_ROOT) { console.error("usage: M08_SANDBOX_ROOT=<root> m08-security.mjs <port> [out.json]"); process.exit(2); }
const HOME = process.env.HOME ?? "";
const results = [];
const metrics = {};
const redact = (s) => String(s).replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{43}(?![A-Za-z0-9_-])/g, "<b64u-key>").replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{86}(?![A-Za-z0-9_-])/g, "<b64u-sig>")
  .split(ROOT).join("<repo>").split(HOME).join("~");
const record = (tm, name, ok, detail = "", result = ok ? "PASS" : "FAIL") => {
  detail = redact(typeof detail === "string" ? detail : JSON.stringify(detail));
  results.push({ tm, check: `${tm}: ${name}`, result, detail: detail.slice(0, 500) });
  console.log(`${result}  ${tm}: ${name}${detail ? ": " + detail.slice(0, 240) : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const PW = "s19 security owner passphrase";
const CROCK = "0123456789abcdefghjkmnpqrstvwxyz";
const crock = (n) => Array.from(randomBytes(n), (b) => CROCK[b & 31]).join("");
const clientId = () => "cl_" + crock(26);
const opId = () => "op_" + crock(26);
const hex = (n) => randomBytes(n).toString("hex");
const until = async (pred, ms = 5000, step = 50) => { const end = Date.now() + ms; while (Date.now() < end) { try { if (await pred()) return true; } catch {} await sleep(step); } try { return !!(await pred()); } catch { return false; } };
const EVIL = "https://evil.example";

// ---- Ed25519 (RFC 8032) with Node crypto ------------------------------------------------------------
const PKCS8_ED25519 = Buffer.from("302e020100300506032b657004220420", "hex");
const keyFromSeed = (seed) => createPrivateKey({ key: Buffer.concat([PKCS8_ED25519, seed]), format: "der", type: "pkcs8" });
const pubOf = (key) => createPublicKey(key).export({ format: "jwk" }).x;
const signStr = (key, msg) => edSign(null, Buffer.from(msg, "utf8"), key).toString("base64url");
const verifyStr = (pub, msg, sig) => { try { return edVerify(null, Buffer.from(msg, "utf8"), createPublicKey({ key: { kty: "OKP", crv: "Ed25519", x: pub }, format: "jwk" }), Buffer.from(sig, "base64url")); } catch { return false; } };
const nonce = () => randomBytes(32).toString("base64url");
const S = {
  proof: (hub, hn, dev, dn, ts) => ["rea-connector.v1/proof", hub, hn, dev, dn, String(ts)].join("\n"),
  welcome: (hub, dn, sid, mid) => ["rea-connector.v1/welcome", hub, dn, sid, mid].join("\n"),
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
const devDir = (dev) => devEnv(dev).env.M08_DEVICE_DIR;
/** A throwaway HOME inside the device and the neutral shell: no shell file of the person is read. */
const isolation = (dev) => {
  const h = join(devDir(dev), "fakehome");
  mkdirSync(h, { recursive: true });
  return { HOME: h, SHELL: NEUTRAL_SHELL };
};

/** One connector command as device `dev` (its environment, core socket and app home), --json. */
function connector(dev, args) {
  let text = "", code = 0;
  try {
    text = execFileSync("bash", [SBX, "exec", RUN, dev, CONN_BIN, "--home", homeOf(dev), "--session", sessionOf(dev), "--hc", devEnv(dev).hc, ...args, "--json"],
      { cwd: ROOT, env: { ...process.env, ...isolation(dev) }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 25000 });
  } catch (e) { text = e.stdout?.toString() ?? ""; code = e.status ?? -1; }
  let json = null;
  try { json = JSON.parse(text.trim().split("\n").pop()); } catch {}
  return { code, json };
}
const connStatus = (dev) => connector(dev, ["status"]).json;
const readJson = (p) => { try { return JSON.parse(readFileSync(p, "utf8")); } catch { return null; } };
const connFile = (dev, name) => join(homeOf(dev), "connector", name);
function deviceKey(dev, slot = "current") {
  const k = readJson(connFile(dev, "device.key"));
  const seed = k?.slots?.[slot];
  return seed ? keyFromSeed(Buffer.from(seed, "base64url")) : null;
}
const auditLines = (dev) => { try { return readFileSync(connFile(dev, "audit.jsonl"), "utf8").split("\n").filter(Boolean).map((l) => { try { return JSON.parse(l); } catch { return { raw: l }; } }); } catch { return []; } };

/** A device's own `hc connect`, framed (the explicit-session guard re-checked here). */
class CoreClient {
  static async open(dev) {
    const j = devEnv(dev);
    const env = { ...process.env };
    for (const k of Object.keys(env)) if (j.unset.includes(k) || j.unset_prefixes.some((p) => k.startsWith(p))) delete env[k];
    Object.assign(env, j.env, isolation(dev));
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
const cookieName = "__Host-rea_session";
function client(base) {
  const origin = new URL(base).origin;
  const c = { base, origin, cookie: "", csrf: "", token: "" };
  c.call = async (method, path, body, { cookie = c.cookie, csrf = c.csrf, originHeader = origin, headers = {} } = {}) => {
    const h = { ...headers };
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
    c.setCookie = r.headers.get("set-cookie") || "";
    c.cookie = c.setCookie.split(";")[0]; c.csrf = r.json?.csrf; c.token = c.cookie.slice(c.cookie.indexOf("=") + 1);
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
  s.last = (pred) => [...s.msgs].reverse().find(pred);
  s.wait = (pred, ms = 5000) => until(() => s.msgs.some(pred), ms);
  return s;
}

function termSocket(c, url, protocol = "rea-terminal.v2") {
  const sock = new WebSocket(c.base.replace(/^http/, "ws") + url, { protocols: [protocol], headers: { origin: c.origin, cookie: c.cookie } });
  sock.binaryType = "arraybuffer";
  const t = { sock, text: "", bytes: 0, control: [], closed: null, closedAt: null };
  const dec = new TextDecoder();
  sock.onmessage = (e) => {
    if (typeof e.data === "string") { const m = JSON.parse(e.data); m._at = Date.now(); t.control.push(m); }
    else { t.bytes += e.data.byteLength; t.text += dec.decode(e.data, { stream: true }); if (t.text.length > 400000) t.text = t.text.slice(-200000); }
  };
  sock.onclose = (e) => { t.closed = e.code; t.closedAt = Date.now(); };
  sock.onerror = () => {};
  t.open = new Promise((res) => { sock.onopen = () => res(true); setTimeout(() => res(false), 8000); });
  t.hello = () => t.control.find((m) => m.type === "hello");
  t.until = (pred, ms = 8000) => until(() => pred(t), ms);
  t.type = (s) => sock.send(new TextEncoder().encode(s));
  return t;
}

// ---- raw rea-connector.v1 clients ---------------------------------------------------------------------
function rawSocket(base, headers = {}) {
  const sock = new WebSocket(base.replace(/^http/, "ws") + "/api/v2/connector", { protocols: ["rea-connector.v1"], headers });
  sock.binaryType = "arraybuffer";
  const r = { sock, msgs: [], closed: null, reason: "", closedAt: null };
  sock.onmessage = (e) => { if (typeof e.data === "string") { const m = JSON.parse(e.data); m._at = Date.now(); r.msgs.push(m); } };
  sock.onclose = (e) => { r.closed = e.code; r.reason = e.reason; r.closedAt = Date.now(); };
  sock.onerror = () => {};
  r.open = new Promise((res) => { sock.onopen = () => res(true); setTimeout(() => res(false), 8000); });
  r.msg = async (t, ms = 5000) => { await until(() => r.msgs.some((m) => m.t === t) || r.closed !== null, ms); return r.msgs.find((m) => m.t === t) ?? null; };
  r.send = (m) => sock.send(typeof m === "string" ? m : JSON.stringify(m));
  r.waitClose = (ms = 5000) => until(() => r.closed !== null, ms);
  return r;
}
function makeProof(key, hubId, hubNonce, deviceId, ts) {
  const dn = nonce();
  return { t: "auth.proof", device_id: deviceId, device_nonce: dn, ts, sig: signStr(key, S.proof(hubId, hubNonce, deviceId, dn, ts)) };
}
/** A raw HTTP upgrade: its status (101 when it upgraded; the socket is dropped at once). */
function upgradeStatus(base, path, protocol, extra = {}) {
  return new Promise((res) => {
    const u = new URL(base + path);
    const req = http.request({ host: u.hostname, port: u.port, path: u.pathname + u.search, method: "GET",
      headers: { Connection: "Upgrade", Upgrade: "websocket", "Sec-WebSocket-Version": "13", "Sec-WebSocket-Key": randomBytes(16).toString("base64"), "Sec-WebSocket-Protocol": protocol, ...extra } });
    req.on("response", (r) => { r.resume(); res(r.statusCode); });
    req.on("upgrade", (_r, sock) => { sock.destroy(); res(101); });
    req.on("error", () => res(-1));
    req.setTimeout(5000, () => { req.destroy(); res(-2); });
    req.end();
  });
}

/** Python's sqlite3 on the sandbox Hub's database: a SELECT's rows as JSON, an UPDATE's row count. */
function sqlite(dataDir, sql, ...args) {
  return JSON.parse(execFileSync("python3", ["-I", "-c", `import sqlite3,sys,time,json
c=sqlite3.connect(sys.argv[1], timeout=10)
past=int(time.time()*1000)-1
cur=c.execute(sys.argv[2], tuple(past if a == "PAST" else a for a in sys.argv[3:]))
out=[list(r) for r in cur.fetchall()] if sys.argv[2].lstrip().upper().startswith("SELECT") else cur.rowcount
c.commit(); c.close()
print(json.dumps(out))`, `${dataDir}/gateway.db`, sql, ...args], { encoding: "utf8" }).trim());
}
/** The whole database as SQL text (python's iterdump), for the leak scans. */
function sqlDump(dataDir) {
  return execFileSync("python3", ["-I", "-c", `import sqlite3,sys
c=sqlite3.connect("file:"+sys.argv[1]+"?mode=ro", uri=True)
sys.stdout.write("\\n".join(c.iterdump()))`, `${dataDir}/gateway.db`], { encoding: "utf8", maxBuffer: 256 * 1024 * 1024 });
}
/** Every regular file under `dir` (links not followed), minus `skip(path)`. */
function filesUnder(dir, skip) {
  const outFiles = [];
  const walk = (d) => {
    let names = [];
    try { names = readdirSync(d); } catch { return; }
    for (const n of names) {
      const p = join(d, n);
      let st;
      try { st = lstatSync(p); } catch { continue; }
      if (skip(p)) continue;
      if (st.isDirectory()) walk(p);
      else if (st.isFile()) outFiles.push(p);
    }
  };
  walk(dir);
  return outFiles;
}

// ---- the run --------------------------------------------------------------------------------------------
let info, coreA, coreB;
const sockets = [];
const started = new Date().toISOString();
const secrets = []; // [label, Buffer|string] for the TM-26 scan (memory only)
const markers = {}; // TM-27: unique strings typed during the run
try {
  if (!existsSync(CONN_BIN)) throw new Error("build the connector first (connector/target/debug/optermix-connector)");
  const vec = readJson(`${ROOT}/protocol/rea-protocol/fixtures/connector/auth-vectors.json`);
  record("setup", "Ed25519 helper matches the crate's auth vectors", pubOf(keyFromSeed(Buffer.from(vec.keys.device.seed_hex, "hex"))) === vec.keys.device.pubkey);

  // ======================= static checks of code properties the threat table claims =======================
  const srcFiles = (dir, ext) => filesUnder(join(ROOT, dir), (p) => /[\\/](node_modules|target|dist)$/.test(p)).filter((f) => ext.test(f));
  const codeLines = (f) => readFileSync(f, "utf8").split("\n").map((l, i) => [i + 1, l]).filter(([, l]) => !/^\s*(\/\/|\*|\/\*)/.test(l));
  const scan = (files, re) => files.flatMap((f) => codeLines(f).filter(([, l]) => re.test(l)).map(([n]) => `${relative(ROOT, f)}:${n}`));
  const rustConn = srcFiles("connector/src", /\.rs$/);
  // S19 review: path-qualified impls (`impl rustls::client::danger::ServerCertVerifier for X`) and
  // rustls's DangerousClientConfig count too; the pattern is tested against those forms first.
  const tlsBypass = /\bimpl\b[^{;]*\bServerCertVerifier\b|DangerousClientConfig|\bdanger::|\.dangerous\(|danger_accept|NoCertificateVerification|accept_invalid/;
  const tlsMust = ["impl ServerCertVerifier for Skip {", "impl rustls::client::danger::ServerCertVerifier for Skip {", "impl danger::ServerCertVerifier for Skip {",
    "impl<T> rustls::client::danger::ServerCertVerifier for Skip<T> {", "let d = DangerousClientConfig { cfg: &mut cfg };", "cfg.dangerous().set_certificate_verifier(v);",
    "use rustls::client::danger::{HandshakeSignatureValid, ServerCertVerified};", "builder.danger_accept_invalid_certs(true)"];
  const tlsMustNot = ["let cfg = ClientConfig::builder().with_root_certificates(roots).with_no_client_auth();", "let cfg = ClientConfig::with_platform_verifier();"];
  const tlsSelf = tlsMust.filter((l) => !tlsBypass.test(l)).concat(tlsMustNot.filter((l) => tlsBypass.test(l)));
  const tlsHits = scan(rustConn, tlsBypass);
  const tlsSrc = readFileSync(join(ROOT, "connector/src/tls.rs"), "utf8");
  record("TM-02", "static: the connector never skips certificate verification (no rustls dangerous(), danger:: path, DangerousClientConfig or custom ServerCertVerifier impl, plain or path-qualified, in connector/src; tls.rs builds with a CA file's roots or the platform verifier only; the pattern first catches 8 bypass forms and passes 2 safe ones)",
    tlsSelf.length === 0 && rustConn.length > 10 && tlsHits.length === 0 && /with_root_certificates\(/.test(tlsSrc) && /with_platform_verifier\(/.test(tlsSrc),
    tlsSelf.length ? `pattern self-test failed on: ${tlsSelf.join(" | ")}` : (tlsHits.join(", ") || `${rustConn.length} files; pattern self-test ${tlsMust.length}/${tlsMust.length} caught, 2/2 safe passed`));
  const webSrc = srcFiles("web/src", /\.(ts|html)$/).filter((f) => !/\.spec\.ts$/.test(f));
  const htmlHits = scan(webSrc, /innerHTML|outerHTML|insertAdjacentHTML|bypassSecurityTrust|DomSanitizer|\[innerHtml\]/i);
  record("TM-15", "static: the web app has no raw-HTML sink (innerHTML, outerHTML, insertAdjacentHTML, [innerHtml], bypassSecurityTrust, DomSanitizer) outside comments and specs",
    webSrc.length > 20 && htmlHits.length === 0, htmlHits.join(", ") || `${webSrc.length} files`);
  const pkg = readJson(join(ROOT, "web/package.json")) ?? {};
  const deps = Object.keys({ ...pkg.dependencies, ...pkg.devDependencies });
  const oscHits = scan(webSrc, /addon-clipboard|ClipboardAddon|registerOscHandler\(\s*52/);
  record("TM-16", "static: no xterm clipboard addon (package.json) and no OSC 52 handler in the web app",
    deps.length > 5 && !deps.some((d) => /clipboard/.test(d)) && oscHits.length === 0, oscHits.join(", ") || deps.filter((d) => /xterm/.test(d)).join(" "));

  try { sandbox(["destroy", RUN]); } catch {}
  // Secure cookies as deployed behind HTTPS (CasaOS sets REA_GW_COOKIE_SECURE=1): the __Host- name.
  info = JSON.parse(sandbox(["hub-start", RUN, String(port)], { REA_HUB_CONNECTORS: "1", REA_HUB_NAME: "S19 Security Hub", REA_GW_COOKIE_SECURE: "1", ...{ SHELL: NEUTRAL_SHELL } }).trim().split("\n").pop());
  const A = client(info.hub);
  const setupToken = readFileSync(info.setup_token_file, "utf8").trim();
  secrets.push(["setup token", setupToken], ["owner password", PW]);
  let r = await A.call("POST", "/api/v1/setup", { token: setupToken, username: "owner", password: PW }, { cookie: "", csrf: "" });
  const l1 = await A.login();
  secrets.push(["session token (owner)", A.token]);
  record("setup", "sandbox Hub up, owner made, signed in", r.status === 200 && l1 === 200, `${r.status} ${l1}`);

  // ======================= TM-12: the session cookie and its storage =======================
  const attrs = A.setCookie.split(";").map((s) => s.trim());
  const lower = attrs.slice(1).map((s) => s.toLowerCase());
  record("TM-12", "the session cookie is __Host-rea_session with HttpOnly, Secure, SameSite=Strict and Path=/ and no Domain (REA_GW_COOKIE_SECURE=1)",
    attrs[0].startsWith(`${cookieName}=`) && A.token.length >= 32 && lower.includes("httponly") && lower.includes("secure") && lower.includes("samesite=strict") && lower.includes("path=/") && !lower.some((x) => x.startsWith("domain")),
    attrs.slice(1).join("; "));
  const tokenSha = createHash("sha256").update(A.token).digest("hex");
  const dbRows = sqlite(info.data, "SELECT id FROM sessions");
  const dbBytes0 = Buffer.concat([readFileSync(`${info.data}/gateway.db`), existsSync(`${info.data}/gateway.db-wal`) ? readFileSync(`${info.data}/gateway.db-wal`) : Buffer.alloc(0)]);
  record("TM-12", "the database holds the session token's SHA-256 only (sessions.id), never the token", dbRows.some((x) => x[0] === tokenSha) && !dbBytes0.includes(A.token) && !sqlDump(info.data).includes(A.token),
    `${dbRows.length} session row(s)`);
  record("TM-26", "the setup token file is gone once the owner exists", !existsSync(info.setup_token_file), existsSync(info.setup_token_file) ? "still there" : "removed");

  // ======================= TM-12: every step-up route refuses without a step-up =======================
  const L2 = client(info.hub);
  await L2.login();
  secrets.push(["session token (second)", L2.token]);
  const fakeDev = "dv_" + crock(26), fakeMach = "mc_" + crock(26), fakeReq = "pr_" + crock(26);
  const stepUp = [
    ["PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true }],
    ["POST", "/api/v2/pairing/windows", undefined],
    ["POST", `/api/v2/pairing/requests/${fakeReq}/approve`, { fingerprint_confirmed: true }],
    ["PATCH", `/api/v2/devices/${fakeDev}`, { name: "x", rev: 1 }],
    ["POST", `/api/v2/devices/${fakeDev}/revoke`, {}],
    ["POST", `/api/v2/machines/${fakeMach}/rebind`, { core_id: hex(16) }],
    ["POST", "/api/v2/machines", { target: "rea@127.0.0.1:1", host_key_fpr_confirmed: "SHA256:FsVT/wXdkTDnosKVBCs/A8NrGGKRnxkiSTM688/RPIk" }],
    ["DELETE", `/api/v2/machines/${fakeMach}?confirm=forget`, undefined],
    ["POST", "/api/v2/machines/import/commit", { items: [{ sighting_id: "sg_x", action: "ignore" }] }],
    ["POST", `/api/v2/machines/${fakeMach}/merge`, { into: "mc_" + crock(26), base_rev: 1 }],
  ];
  const stepRes = [];
  for (const [m, p, b] of stepUp) {
    const x = await L2.call(m, p, b);
    stepRes.push({ route: `${m} ${p.replace(/[a-z]{2}_[0-9a-z]{26}/g, "<id>")}`, status: x.status, code: x.json?.error?.code });
  }
  const hub0 = (await A.call("GET", "/api/v2/hub")).json;
  const stepBad = stepRes.filter((x) => !(x.status === 403 && x.code === "reauth_required"));
  record("TM-12", `all ${stepUp.length} step-up routes of /api/v2 without a step-up give 403 reauth_required (settings, pairing window and approval, device rename and revoke, rebind, add, forget, import, merge); nothing changed (connections still off)`,
    stepBad.length === 0 && hub0?.connectors_enabled === false, stepBad.length ? JSON.stringify(stepBad) : `${stepRes.length} x 403 reauth_required`);
  r = await A.call("POST", "/api/v2/auth/reauth", { password: "not the password" });
  record("TM-12", "step-up with a wrong password is refused (401)", r.status === 401, `${r.status} ${r.json?.error?.code}`);

  // ======================= pairing: two desktops with the real connector =======================
  await A.reauth();
  r = await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true });
  const hub = (await A.call("GET", "/api/v2/hub")).json;
  const HID = hub.hub_id, hubPub = hub.hub_pubkey;
  for (const d of ["a", "b"]) sandbox(["core-start", RUN, d], isolation(d));
  coreA = await CoreClient.open("a"); coreB = await CoreClient.open("b");
  const CA = coreA.hello.core.id, CB = coreB.hello.core.id;
  const S1 = syncSocket(A); sockets.push(S1);
  await S1.open; S1.subscribe();
  await S1.wait((m) => m.type === "snapshot");
  async function pairDevice(dev, name) {
    const win = await A.call("POST", "/api/v2/pairing/windows");
    const code = win.json?.code;
    if (code) for (const form of new Set([code, code.replace(/-/g, ""), code.toLowerCase(), code.replace(/-/g, "").toLowerCase(), code.toUpperCase(), code.replace(/-/g, "").toUpperCase()])) secrets.push([`pairing code (${dev})`, form]);
    const c = connector(dev, ["pair", "--hub", info.hub, "--code", win.json?.code ?? "", "--name", name, "--key-store", "file", "--allow-insecure-loopback"]);
    const ap = await A.call("POST", `/api/v2/pairing/requests/${c.json?.request_id}/approve`, { fingerprint_confirmed: true });
    let device = null;
    await until(() => (device = readJson(connFile(dev, "device.json"))) !== null, 15000, 200);
    let st = null;
    await until(() => (st = connStatus(dev))?.state === "online", 20000, 300);
    return { win, pair: c, ap: ap.json, apStatus: ap.status, device, st };
  }
  const PA = await pairDevice("a", "S19 Desk A");
  await A.reauth();
  const PB = await pairDevice("b", "S19 Desk B");
  const MA = PA.ap?.machine_id, DA = PA.ap?.device_id, MB = PB.ap?.machine_id, DB = PB.ap?.device_id;
  for (const [dev, p] of [["a", PA], ["b", PB]]) {
    const k = readJson(connFile(dev, "device.key"))?.slots?.current;
    if (k) secrets.push([`device seed ${dev}`, k], [`device seed ${dev} (hex)`, Buffer.from(k, "base64url").toString("hex")], [`device seed ${dev} (raw)`, Buffer.from(k, "base64url")]);
    void p;
  }
  const hubSeed = readFileSync(`${info.data}/hub.key`);
  secrets.push(["hub.key seed (hex)", hubSeed.toString("hex")], ["hub.key seed (b64u)", hubSeed.toString("base64url")], ["hub.key seed (raw)", hubSeed]);
  for (const m of [MA, MB]) await A.call("POST", `/api/v2/machines/${m}/review`, { accept: true });
  record("setup", "desktops a and b paired with the real connector (file key store), online and reviewed",
    PA.st?.state === "online" && PB.st?.state === "online" && /^mc_/.test(MA ?? "") && /^mc_/.test(MB ?? "") && CA !== CB, `${PA.st?.state} ${PB.st?.state}`);

  // Local consent on A for the next steps (the person's own `policy set`): control, start, end, a start root.
  const ws = join(devDir("a"), "ws");
  mkdirSync(ws, { recursive: true });
  const pol = connector("a", ["policy", "set", "capabilities.control=true", "capabilities.start=true", "capabilities.end=true", `start_roots=${JSON.stringify([ws])}`]);
  let caps = null;
  await until(async () => { caps = (await A.call("GET", `/api/v2/machines/${MA}`)).json?.capabilities ?? null; return caps?.control === true && caps?.start === true && caps?.end === true; }, 12000, 300);
  record("setup", "A's local policy (control, start, end, a start root) reaches the Hub", pol.code === 0 && caps?.control === true && caps?.end === true, JSON.stringify(caps));

  // A space with a shell, made through the Hub (the desktop's core gets the herdr-app document).
  const sp = "sp" + hex(16), tb = "tb" + hex(16), pn = "p" + hex(16);
  r = await A.call("POST", `/api/v2/machines/${MA}/terminals`, { op_id: opId(), issued_at: Date.now(), client_id: clientId(), kind: "shell", cwd: ws, cols: 100, rows: 30,
    place: { new_space: { space_id: sp, name: "S19 Space", folder: ws, tab_id: tb, tab_name: "Main", pane_id: pn } } });
  const T = r.json?.ref?.split("/")[1];
  record("setup", "a shell in a new space on desktop A, started through the Hub", r.status === 200 && /^t[0-9a-z]+$/.test(T ?? ""), `${r.status} ${JSON.stringify(r.json).slice(0, 160)}`);

  // ======================= TM-15: a hostile title from a program on desktop A =======================
  // The program sets its own title (OSC 2): markup, U+202E, then x's (10 KB, and 700 characters in
  // case the core's own parser keeps only shorter OSC strings).
  const hostile = async (name, n) => coreA.call("terminal.run", { argv: ["sh", "-c", `t='<img src=x onerror=alert(1)>'; printf '\\033]2;%s\\342\\200\\256S19TITLE%s\\007' "$t" "$(head -c ${n} /dev/zero | tr '\\0' x)"; echo S19-TITLE-SET; sleep 600`],
    cwd: ws, name, keep: true, size: { cols: 100, rows: 30 } });
  const titles = { big: await hostile("s19title", 10240), mid: await hostile("s19title2", 700) };
  const clean = (s) => !/[\u0000-\u001f\u007f-\u009f\u202a-\u202e\u2066-\u2069\u200e\u200f]/.test(s);
  const views = {};
  await until(async () => {
    const list = (await A.call("GET", `/api/v2/terminals?machine=${MA}`)).json ?? [];
    for (const [k, t] of Object.entries(titles)) views[k] = list.find((x) => x.address === t.address);
    return /S19TITLE/.test(views.mid?.title ?? "") && /S19TITLE/.test(views.big?.title ?? "");
  }, 10000, 300);
  const titleOk = (v) => !!v && v.title.includes("<img src=x onerror=alert(1)>") && v.title.includes("S19TITLE") && clean(v.title) && [...v.title].length <= 256;
  const busOf = (t) => S1.last((m) => m.type === "event" && m.topic === "terminals" && m.key === `${CA}/${t.address}`)?.value?.title ?? null;
  const bigSeen = /S19TITLE/.test(views.big?.title ?? "");
  record("TM-15", "a hostile title (OSC 2: markup and U+202E, 700 characters) from a program on desktop A: the Hub's view keeps the markup as text, strips the override, caps it at 256 characters; the sync bus carries the same text",
    titleOk(views.mid) && busOf(titles.mid) === views.mid.title, `length ${[...(views.mid?.title ?? "")].length}, bus ${busOf(titles.mid) === views.mid?.title ? "same" : "differs"}`);
  record("TM-15", "the same with a 10 KB title", bigSeen ? titleOk(views.big) : true,
    bigSeen ? `length ${[...views.big.title].length}` : `the core kept no title from the 10 KB OSC string (title ${JSON.stringify((views.big?.title ?? "").slice(0, 40))}): nothing reached the Hub`, bigSeen ? (titleOk(views.big) ? "PASS" : "FAIL") : "INFO");

  // ======================= TM-13: origins on the browser and device sockets =======================
  const v2 = `/api/v2/attach/${CA}/${T}?cols=80&rows=24&mode=observe&client_id=${clientId()}`;
  const v1 = `/api/v1/attach/${CA}/${T}?cols=80&rows=24`;
  const ck = { Cookie: A.cookie };
  // S19 review: every refused Origin form on every browser socket, each exactly 403 (a connection error
  // or a timeout is not a refusal).
  const routes = { events: ["/api/v2/events", "rea-sync.v1"], v2: [v2, "rea-terminal.v2"], v1: [v1, "rea-terminal.v1"] };
  const bad = { Evil: { Origin: EVIL }, Null: { Origin: "null" }, None: {}, Port: { Origin: `http://127.0.0.1:${Number(port) + 1}` } };
  const o = {};
  for (const [rn, [path, proto]] of Object.entries(routes)) {
    for (const [bn, h] of Object.entries(bad)) o[rn + bn] = await upgradeStatus(info.hub, path, proto, { ...ck, ...h });
  }
  const refused = Object.keys(o);
  o.eventsOk = await upgradeStatus(info.hub, "/api/v2/events", "rea-sync.v1", { ...ck, Origin: A.origin });
  o.v2Ok = await upgradeStatus(info.hub, v2, "rea-terminal.v2", { ...ck, Origin: A.origin });
  record("TM-13", "Origin https://evil.example, Origin null, another port of the Hub's address and no Origin on /api/v2/events, /api/v2/attach and /api/v1/attach: each exactly 403, never an upgrade (the Hub's own Origin upgrades events and v2 attach: control)",
    refused.length === 12 && refused.every((k) => o[k] === 403) && o.eventsOk === 101 && o.v2Ok === 101, JSON.stringify(o));
  const c1 = await upgradeStatus(info.hub, "/api/v2/connector", "rea-connector.v1", { Origin: EVIL });
  const c2 = await upgradeStatus(info.hub, "/api/v2/connector", "rea-connector.v1", { Origin: "null" });
  const c3 = await upgradeStatus(info.hub, "/api/v2/connector", "rea-connector.v1", {});
  record("TM-13", "the device route /api/v2/connector with Origin https://evil.example or null is 403 (without an Origin it upgrades: control)", c1 === 403 && c2 === 403 && c3 === 101, `${c1} ${c2} ${c3}`);

  // ======================= TM-10: device credentials and layout_edit =======================
  const keyA = deviceKey("a");
  const devSig = signStr(keyA, `rea-security-probe\n${Date.now()}`);
  const dc1 = await A.call("GET", "/api/v2/machines", undefined, { headers: { "x-rea-device-id": DA, "x-rea-device-sig": devSig } });
  const dc2 = await A.call("GET", "/api/v2/machines", undefined, { cookie: "", csrf: "", headers: { "x-rea-device-id": DA, "x-rea-device-sig": devSig } });
  const dc3 = await A.call("GET", "/api/v2/machines", undefined, { headers: { authorization: `Bearer ${A.token}` } });
  record("TM-10", "a device signature on /api/v2/machines is 401 device_credential_refused (with and without the owner's cookie); a Bearer header too",
    [dc1, dc2, dc3].every((x) => x.status === 401 && x.json?.error?.code === "device_credential_refused"), `${dc1.status} ${dc2.status} ${dc3.status}`);
  const docBefore = await coreA.call("doc.get", { name: "herdr-app" });
  r = await A.call("POST", `/api/v2/machines/${MA}/workspace/ops`, { op_id: opId(), issued_at: Date.now(), base_version: docBefore.version, edits: [{ op: "space.rename", space_id: sp, name: "S19 Renamed", expect_name: "S19 Space" }] });
  const docOn = await coreA.call("doc.get", { name: "herdr-app" });
  const renamedOn = r.status === 200 && docOn.value?.spaces?.find((s) => s.id === sp)?.name === "S19 Renamed";
  connector("a", ["policy", "set", "capabilities.layout_edit=false"]);
  let wsOff = null;
  await until(async () => { wsOff = await A.call("GET", `/api/v2/machines/${MA}/workspace`); return wsOff.json?.editable === false; }, 12000, 300);
  const v0 = (await coreA.call("doc.get", { name: "herdr-app" })).version;
  const offOp = await A.call("POST", `/api/v2/machines/${MA}/workspace/ops`, { op_id: opId(), issued_at: Date.now(), base_version: v0, edits: [{ op: "space.rename", space_id: sp, name: "S19 Not Allowed" }] });
  const docOff = await coreA.call("doc.get", { name: "herdr-app" });
  record("TM-10", "with layout_edit off in A's local policy, its workspace is read-only (capability_disabled) and a workspace op through /api/v2 is 403 capability_disabled; nothing written (doc version unchanged); with it on, the same op applied (control)",
    renamedOn && wsOff?.json?.read_only_reason === "capability_disabled" && offOp.status === 403 && offOp.json?.error?.code === "capability_disabled" && docOff.version === v0 && docOff.value?.spaces?.find((s) => s.id === sp)?.name === "S19 Renamed",
    `on ${r.status}; off ${wsOff?.json?.read_only_reason} ${offOp.status} ${offOp.json?.error?.code} v${v0}->${docOff.version}`);
  connector("a", ["policy", "set", "capabilities.layout_edit=true"]);
  await until(async () => (await A.call("GET", `/api/v2/machines/${MA}/workspace`)).json?.editable === true, 12000, 300);

  // ======================= TM-30 (AR-2) and TM-27: typing =======================
  markers.holder = `S19HOLD${crock(10).toUpperCase()}`;
  markers.observer = `S19OBS${crock(10).toUpperCase()}`;
  markers.local = `S19LOCAL${crock(10).toUpperCase()}`;
  const TK = termSocket(A, `/api/v2/attach/${CA}/${T}?cols=100&rows=30&mode=take&fit=keep&client_id=${clientId()}`); sockets.push(TK);
  await TK.open; await TK.until((t) => !!t.hello(), 10000);
  const W = termSocket(A, `/api/v2/attach/${CA}/${T}?cols=100&rows=30&mode=observe&fit=keep&client_id=${clientId()}`); sockets.push(W);
  await W.open; await W.until((t) => !!t.hello(), 10000);
  const screen = async () => String((await coreA.call("terminal.read", { terminal: T, lines: 300 })).text ?? "");
  TK.type(`echo ${markers.holder}-$((6*7))\r`);
  const holderOk = await until(async () => (await screen()).includes(`${markers.holder}-42`), 8000, 200);
  W.type(`echo ${markers.observer}-$((6*7))\r`);
  await sleep(1200);
  const obsDropped = !(await screen()).includes(markers.observer);
  record("TM-27", "control: the holder's typed marker reaches the desktop's PTY; an observer's never does", TK.hello()?.mode === "control" && holderOk && obsDropped, `mode ${TK.hello()?.mode} ${holderOk} ${obsDropped}`);
  const leaseBefore = (await A.call("GET", `/api/v2/terminals/${CA}/${T}`)).json?.lease;
  let sendOut = "";
  try { sendOut = sandbox(["hc", RUN, "a", "send", T, `echo ${markers.local}-$((6*7))`], isolation("a")); } catch (e) { sendOut = String(e.stderr ?? e.message); }
  const localTyped = await until(async () => (await screen()).includes(`${markers.local}-42`), 8000, 200);
  const leaseAfter = (await A.call("GET", `/api/v2/terminals/${CA}/${T}`)).json?.lease;
  // S19 review: OBSERVED only when the whole statement holds (typed, the web client still in control,
  // the lease's epoch and holder unchanged).
  const ar2 = TK.hello()?.mode === "control" && localTyped && leaseBefore?.epoch != null && leaseAfter?.epoch === leaseBefore?.epoch && leaseAfter?.holder?.label === leaseBefore?.holder?.label;
  record("TM-30", "AR-2 (documented negative test, not a control): while a web client holds control of a desktop terminal, `hc send` on the owning machine still types into it (the lease is unchanged)",
    ar2, `typed ${localTyped}; mode ${TK.hello()?.mode}; lease epoch ${leaseBefore?.epoch} -> ${leaseAfter?.epoch}; holder ${leaseAfter?.holder?.label === leaseBefore?.holder?.label ? "same" : "changed"}`, ar2 ? "OBSERVED" : "FAIL");
  W.sock.close();

  // ======================= destructive ops (audited) =======================
  const audit0 = auditLines("a").length;
  const hubAudit0 = sqlite(info.data, "SELECT COUNT(*) FROM audit")[0][0];
  const vRm = (await coreA.call("doc.get", { name: "herdr-app" })).version;
  const rm = await A.call("POST", `/api/v2/machines/${MA}/workspace/ops`, { op_id: opId(), issued_at: Date.now(), base_version: vRm, edits: [{ op: "space.remove", space_id: sp, terminals: "end" }] });
  const ended = await until(async () => { const g = await coreA.call("terminal.get", { terminal: T }).catch(() => null); return !g || g.state !== "live"; }, 8000, 200);
  await TK.until((t) => t.closed !== null || t.control.some((m) => m.type === "lost" || m.type === "exit"), 5000);
  const L2sessions = (await L2.call("GET", "/api/v1/sessions")).json?.sessions ?? [];
  const L2id = L2sessions.find((s) => s.current)?.id;
  const rv = await A.call("DELETE", `/api/v1/sessions/${L2id}`);
  const afterRevoke = await L2.call("GET", "/api/v2/machines");
  record("TM-12", "a revoked session's cookie is refused at once (401)", [200, 204].includes(rv.status) && afterRevoke.status === 401, `${rv.status} ${afterRevoke.status}`);
  record("TM-27", "destructive op: space.remove with terminals end through /api/v2 ended the shell on desktop A", rm.status === 200 && ended, `${rm.status} ${JSON.stringify(rm.json?.results ?? rm.json).slice(0, 160)}`);

  // ======================= device B: raw clients (TM-01, TM-31, TM-20, TM-06) =======================
  connector("b", ["stop"]);
  await until(async () => (await A.call("GET", `/api/v2/machines/${MB}`)).json?.state === "offline", 8000, 200);
  const keyB = deviceKey("b");
  const helloFx = readJson(`${ROOT}/protocol/rea-protocol/fixtures/connector/c2h-hello.json`);
  helloFx.core.id = CB; helloFx.core.session = sessionOf("b"); helloFx.key_store = "file";
  const rawAuth = async (key, deviceId, { hubId = HID, ts = () => Date.now() } = {}) => {
    const R = rawSocket(info.hub); sockets.push(R); await R.open;
    const ch = await R.msg("auth.challenge");
    const p = makeProof(key, hubId, ch?.hub_nonce ?? "", deviceId, ts());
    R.send(p);
    R.proof = p;
    return R;
  };
  // TM-01 negatives.
  let R = await rawAuth(keyB, DB, { hubId: "hb_" + crock(26) });
  await R.waitClose();
  const otherHub = [R.closed, R.reason, R.msgs.some((m) => m.t === "welcome")];
  R = await rawAuth(keyB, DB, { ts: () => Date.now() + 125000 });
  await R.waitClose();
  const future = [R.closed, R.reason, R.msgs.some((m) => m.t === "welcome")];
  R = await rawAuth(keyFromSeed(randomBytes(32)), "dv_" + crock(26));
  await R.waitClose();
  const unknown = [R.closed, R.reason, R.msgs.some((m) => m.t === "welcome")];
  record("TM-01", "raw proofs with B's real key for another hub_id, with a ts 125 s in the future, and a proof for an unknown device id: each 4401, no welcome",
    [otherHub, future, unknown].every((x) => x[0] === 4401 && x[2] === false), JSON.stringify({ otherHub, future, unknown }));
  // A good handshake (control) with a hello that has no desktop lease support.
  const helloWith = async (patch) => {
    const X = await rawAuth(keyB, DB);
    const w = await X.msg("welcome");
    X.send({ ...helloFx, ...patch });
    const ack = await X.msg("hello.ack");
    return { X, w, ack };
  };
  const machineLease = async () => (await A.call("GET", `/api/v2/machines/${MB}`)).json?.lease_enforced;
  let h = await helloWith({ desktop_lease_support: false, app_version: "0.8.0" });
  const welcomeOk = !!h.w && h.w.machine_id === MB && verifyStr(hubPub, S.welcome(HID, h.X.proof.device_nonce, h.w.session_id, h.w.machine_id), h.w.hub_sig2);
  await sleep(400);
  const noSupport = await machineLease();
  const busNoSupport = S1.last((m) => m.type === "event" && m.topic === "machines" && m.key === MB)?.value?.lease_enforced;
  h.X.sock.close(); await h.X.waitClose(3000); await sleep(300);
  h = await helloWith({ desktop_lease_support: true, app_version: "0.7.9" });
  await sleep(400);
  const oldApp = await machineLease();
  h.X.sock.close(); await h.X.waitClose(3000); await sleep(300);
  h = await helloWith({ desktop_lease_support: true, app_version: "0.8.0" });
  await sleep(400);
  const supported = await machineLease();
  record("TM-31", "a hello with desktop_lease_support=false (app 0.8.0) makes the Hub report lease_enforced=false for that machine (Machines API and sync bus); controls: app 0.7.9 false, a supporting 0.8.0 hello true",
    welcomeOk && !!h.ack && noSupport === false && busNoSupport === false && oldApp === false && supported === true, `no support: api ${noSupport} bus ${busNoSupport}; app 0.7.9: ${oldApp}; supported 0.8.0: ${supported}`);
  // TM-20 on the authenticated link (h.X is past hello.ack).
  const frame = (sid, kind, n) => { const b = Buffer.alloc(5 + n, 0x61); b.writeUInt32LE(sid, 0); b[4] = kind; return b; };
  h.X.sock.send(frame(999, 0, 64 * 1024));
  await sleep(800);
  const pingTs = Date.now();
  h.X.send({ t: "ping", ts: pingTs });
  const pong = await until(() => h.X.msgs.some((m) => m.t === "pong" && m.ts === pingTs), 3000);
  const exactOk = h.X.closed === null && pong;
  h.X.sock.send(frame(999, 0, 64 * 1024 + 1));
  await h.X.waitClose(5000);
  const tooBig = [h.X.closed, h.X.reason];
  await sleep(300);
  h = await helloWith({});
  h.X.sock.send(frame(1, 7, 16));
  await h.X.waitClose(5000);
  const badKind = [h.X.closed, h.X.reason];
  await sleep(300);
  h = await helloWith({});
  h.X.sock.send(Buffer.from([1, 0, 0]));
  await h.X.waitClose(5000);
  const short = [h.X.closed, h.X.reason];
  record("TM-20", "after hello.ack: a binary DATA frame of exactly 64 KiB passes (the link stays, a ping is answered); 64 KiB + 1 closes 4413; another binary kind and a 3-byte frame close 4400",
    exactOk && tooBig[0] === 4413 && badKind[0] === 4400 && short[0] === 4400, JSON.stringify({ exactOk, tooBig, badKind, short }));
  await sleep(300);
  // TM-06: the credential expires (moved in the sandbox database: the Hub reads expires on every connect).
  const moved = sqlite(info.data, "UPDATE devices SET expires = ? WHERE id = ?", "PAST", DB);
  R = await rawAuth(keyB, DB);
  await R.waitClose();
  const expiredRaw = [R.closed, R.reason, R.msgs.some((m) => m.t === "welcome")];
  connector("b", ["ensure-running"]);
  let stB = null;
  await until(() => (stB = connStatus("b"))?.state === "auth_required", 15000, 300);
  record("TM-06", "an expired credential (never revoked): a raw proof with B's key is 4401 credential_expired, and B's real connector stops in auth_required credential_expired (no retry loop)",
    moved === 1 && expiredRaw[0] === 4401 && expiredRaw[1] === "credential_expired" && !expiredRaw[2] && stB?.state === "auth_required" && stB?.error?.code === "credential_expired",
    `${JSON.stringify(expiredRaw)} connector ${stB?.state} ${stB?.error?.code}`);
  await A.reauth();
  const fg = await A.call("DELETE", `/api/v2/machines/${MB}?confirm=forget`);
  record("TM-27", "destructive op: forgetting machine B (step-up) answers forgotten", fg.status === 200 && fg.json?.forgotten === true, `${fg.status} ${fg.json?.error?.code ?? ""}`);

  // ======================= TM-21: an event storm from desktop A's core =======================
  // 50 terminals relabelled 1000 times a second for SEC_STORM_S seconds (default 60) through the
  // core itself (a hostile or busy core), at most 64 writes in flight. The Hub's resident memory,
  // a stale client's resume (the ring is bounded: resync and a snapshot), the Hub's final view
  // against the core, the link, and the core's answers to a second client during the storm.
  const STORM_S = Number(process.env.SEC_STORM_S || 60), N = 50;
  const storm = [];
  for (let i = 0; i < N; i++) storm.push(await coreA.call("terminal.run", { argv: ["sh", "-c", "sleep 1800"], cwd: ws, name: `s19st${i}`, keep: true, size: { cols: 80, rows: 24 } }));
  await until(async () => ((await A.call("GET", `/api/v2/terminals?machine=${MA}`)).json ?? []).filter((t) => /^s19st\d+$/.test(t.name ?? "")).length === N, 20000, 300);
  const gwPid = Number(readFileSync(join(dirname(info.data), "gw.pid"), "utf8").trim());
  let gwExe = "";
  try { gwExe = realpathSync(`/proc/${gwPid}/exe`); } catch {}
  const rss = () => { try { return Number(/VmRSS:\s+(\d+)/.exec(readFileSync(`/proc/${gwPid}/status`, "utf8"))[1]) * 1024; } catch { return NaN; } };
  await sleep(1000);
  const rss0 = rss();
  const SX = syncSocket(A); sockets.push(SX);
  await SX.open; SX.subscribe();
  await SX.wait((m) => m.type === "snapshot", 8000);
  await sleep(300);
  const lastSeen = [...SX.msgs].reverse().find((m) => m.type === "event" || m.type === "snapshot");
  const staleCursor = lastSeen ? { epoch: lastSeen.epoch ?? SX.msgs.find((m) => m.type === "snapshot")?.epoch, seq: lastSeen.seq } : null;
  SX.sock.close();
  let ssLink = (await A.call("GET", "/api/v2/sync/status")).json?.machines?.find((m) => m.machine_id === MA);
  const linkSince = ssLink?.link_since_ms;
  const probe = await CoreClient.open("a");
  let sent = 0, done = 0, errs = 0, peak = rss0;
  const probeMs = [];
  const tS = Date.now();
  let nextProbe = tS;
  while (Date.now() - tS < STORM_S * 1000) {
    const due = Math.floor(Date.now() - tS);
    while (sent < due && sent - done < 64) {
      const t = storm[sent % N];
      coreA.call("terminal.label", { terminal: t.address, labels: { "herdr.seen": String(sent) } }).then(() => done++, () => { errs++; done++; });
      sent++;
    }
    if (Date.now() >= nextProbe) {
      nextProbe += 1000;
      const p0 = Date.now();
      probe.call("terminal.get", { terminal: storm[0].address }).then(() => probeMs.push(Date.now() - p0), () => probeMs.push(99999));
      peak = Math.max(peak, rss());
    }
    await sleep(2);
  }
  const stormMs = Date.now() - tS;
  await until(() => done >= sent, 20000, 50);
  probe.close();
  await sleep(5000);
  const rss1 = rss();
  peak = Math.max(peak, rss1);
  const SY = syncSocket(A); sockets.push(SY);
  await SY.open;
  SY.sock.send(JSON.stringify({ type: "subscribe", since: staleCursor, topics: [] }));
  await SY.wait((m) => m.type === "snapshot", 8000);
  const resync = SY.msgs.find((m) => m.type === "resync");
  // The Hub's view after the storm against the core (five terminals).
  const sample = [0, 13, 26, 39, 49].map((i) => storm[i]);
  let converged = false;
  await until(async () => {
    const list = (await A.call("GET", `/api/v2/terminals?machine=${MA}`)).json ?? [];
    const core = await Promise.all(sample.map((t) => coreA.call("terminal.get", { terminal: t.address })));
    converged = sample.every((t, i) => (list.find((x) => x.address === t.address)?.labels?.["herdr.seen"] ?? null) === (core[i]?.labels?.["herdr.seen"] ?? null));
    return converged;
  }, 10000, 500);
  ssLink = (await A.call("GET", "/api/v2/sync/status")).json?.machines?.find((m) => m.machine_id === MA);
  const p95 = probeMs.length ? [...probeMs].sort((x, y) => x - y)[Math.min(probeMs.length - 1, Math.ceil(probeMs.length * 0.95) - 1)] : null;
  metrics.storm = { terminals: N, seconds: Math.round(stormMs / 100) / 10, label_writes: sent, writes_per_s: Math.round(sent / (stormMs / 1000)), errors: errs, hub_rss_mb: { before: Math.round(rss0 / 1048576), peak: Math.round(peak / 1048576), after: Math.round(rss1 / 1048576) },
    core_probe_ms: { n: probeMs.length, p95, max: probeMs.length ? Math.max(...probeMs) : null }, stale_client: resync ? `resync ${resync.reason}` : "no resync", link_same: ssLink?.link_since_ms === linkSince, link_online: ssLink?.online === true, hub_process: /(?:optermix-hub|herdr-rea-gateway)$/.test(gwExe) };
  record("TM-21", `an event storm: ${N} terminals on desktop A's core relabelled about 1000 times a second for ${STORM_S} s: the Hub's resident memory grows by less than 50 MB, a client resuming from before the storm gets resync and a snapshot, the Hub's view matches the core afterwards, the link stays up, the core answers a second client throughout (p95 under 1 s)`,
    /(?:optermix-hub|herdr-rea-gateway)$/.test(gwExe) && rss1 - rss0 < 50 * 1048576 && peak - rss0 < 50 * 1048576 && !!resync && converged && ssLink?.online === true && errs === 0 && sent / (stormMs / 1000) >= 900 && p95 !== null && p95 < 1000,
    JSON.stringify(metrics.storm));
  for (const t of storm) await coreA.call("terminal.kill", { terminal: t.address }).catch(() => {});

  // ======================= TM-22: SIGKILL of the connector while a web client holds a lease =======================
  const T2 = await coreA.call("terminal.run", { argv: ["sh", "-c", "while :; do echo S19TICK; sleep 0.5; done"], cwd: ws, name: "s19tick", keep: true, size: { cols: 80, rows: 24 } });
  const TK2 = termSocket(A, `/api/v2/attach/${CA}/${T2.address}?cols=80&rows=24&mode=take&fit=keep&client_id=${clientId()}`); sockets.push(TK2);
  await TK2.open; await TK2.until((t) => !!t.hello(), 10000);
  const ctlEntry = async () => (await coreA.call("doc.get", { name: "rea.control" }).catch(() => null))?.value?.terminals?.[T2.address] ?? null;
  const heldBefore = TK2.hello()?.mode === "control" && (await until(async () => !!(await ctlEntry()), 5000, 100));
  const dpid = connector("a", ["ensure-running"]).json?.pid;
  let ours = false;
  try { ours = readFileSync(`/proc/${dpid}/cmdline`, "utf8").split("\0").includes(homeOf("a")); } catch {}
  if (ours) process.kill(dpid, "SIGKILL");
  const wentOffline = await until(async () => (await A.call("GET", `/api/v2/machines/${MA}`)).json?.state === "offline", 8000, 100);
  await sleep(1000);
  const keptAfterKill = !!(await ctlEntry());
  connector("a", ["ensure-running"]);
  const backOnline = await until(() => connStatus("a")?.state === "online", 20000, 200);
  const tBack = Date.now();
  let clearedAt = null;
  await until(async () => { if (!(await ctlEntry())) { clearedAt = Date.now(); return true; } return false; }, 45000, 250);
  metrics.lease_after_connector_sigkill = { entry_kept_after_kill: keptAfterKill, cleared_ms_after_back_online: clearedAt ? clearedAt - tBack : null };
  record("TM-22", "SIGKILL of desktop A's connector while a web client holds a lease: nothing cleans up (the rea.control entry stays, the machine goes offline); after the restart the entry is cleared within 40 s of the connector being online again, so control is never blocked for good",
    heldBefore && ours && wentOffline && keptAfterKill && backOnline && clearedAt !== null && clearedAt - tBack <= 40000, JSON.stringify(metrics.lease_after_connector_sigkill));

  // ======================= TM-11: the local kill switch with the real Hub =======================
  const W2 = termSocket(A, `/api/v2/attach/${CA}/${T2.address}?cols=80&rows=24&mode=observe&client_id=${clientId()}`); sockets.push(W2);
  await W2.open; await W2.until((t) => !!t.hello() && t.text.includes("S19TICK"), 10000);
  const t0 = Date.now();
  const ks = connector("a", ["policy", "set", "remote_access=false"]);
  const offline = await until(async () => (await A.call("GET", `/api/v2/machines/${MA}`)).json?.state === "offline", 5000, 50);
  metrics.kill_switch_offline_ms = Date.now() - t0;
  await W2.until((t) => t.closed !== null, 3000);
  const stA = connStatus("a");
  const stillRuns = (await coreA.call("terminal.get", { terminal: T2.address }))?.state === "live";
  record("TM-11", "remote_access=false written on desktop A: the real Hub sees the machine offline within 2 s, the relayed stream is lost, the connector stops; the terminal keeps running",
    ks.code === 0 && offline && metrics.kill_switch_offline_ms <= 2000 && W2.control.some((m) => m.type === "lost") && stA?.state !== "online" && stillRuns,
    `${metrics.kill_switch_offline_ms} ms; stream ${W2.closed} ${JSON.stringify(W2.control.find((m) => m.type === "lost") ?? null)}; connector ${stA?.state}`);
  await A.reauth();
  const rvA = await A.call("POST", `/api/v2/devices/${DA}/revoke`, {});
  record("TM-27", "destructive op: revoking device A (step-up) answers 200", rvA.status === 200, `${rvA.status}`);

  // ======================= TM-27: audit entries and no typed input in either audit store =======================
  const hubRows = sqlite(info.data, "SELECT event, detail, actor, COALESCE(machine_id, '') FROM audit");
  const newConn = auditLines("a").slice(audit0);
  const has = (ev, pred = () => true) => hubRows.some((x) => x[0] === ev && pred(x));
  const destructive = {
    space_remove_hub: has("workspace_op", (x) => x[3] === MA && /space\.remove/.test(x[1])),
    space_remove_connector: newConn.some((l) => l.kind === "workspace_op" && l.result === "ok" && /space\.remove/.test(String(l.detail ?? ""))),
    session_revoked: has("revoke"),
    machine_forgotten: has("machine_forgotten", (x) => x[3] === MB || String(x[1]).includes(MB)),
    device_revoked: has("device_revoked", (x) => String(x[1]).includes(DA)),
    lease_taken_connector: auditLines("a").some((l) => l.kind === "lease_taken"),
  };
  record("TM-27", "every destructive op of the run has its audit entry: space.remove (Hub workspace_op and the connector's workspace_op line), the session revoke, the forgotten machine, the revoked device (and the connector logged the lease taken)",
    Object.values(destructive).every(Boolean) && hubRows.length > hubAudit0, JSON.stringify(destructive));
  const hubLog = existsSync(info.log) ? readFileSync(info.log, "utf8") : "";
  const stores = {
    "hub audit table": hubRows.map((x) => x.join(" ")).join("\n"),
    "connector audit.jsonl (a)": existsSync(connFile("a", "audit.jsonl")) ? readFileSync(connFile("a", "audit.jsonl"), "utf8") : "",
    "connector audit.jsonl (b)": existsSync(connFile("b", "audit.jsonl")) ? readFileSync(connFile("b", "audit.jsonl"), "utf8") : "",
  };
  const logs = {
    "hub log": hubLog,
    "connector.log (a)": existsSync(connFile("a", "connector.log")) ? readFileSync(connFile("a", "connector.log"), "utf8") : "",
    "status.json (a)": existsSync(connFile("a", "status.json")) ? readFileSync(connFile("a", "status.json"), "utf8") : "",
  };
  const markerHits = (bag) => Object.entries(bag).flatMap(([where, text]) => Object.entries(markers).filter(([, m]) => text.includes(m)).map(([k]) => `${k} in ${where}`));
  const auditHits = markerHits(stores), logHits = markerHits(logs);
  record("TM-27", "the markers typed during the run (by the holder, by an observer, by `hc send`) are in neither audit store (the Hub's audit table, the connectors' audit.jsonl)",
    auditHits.length === 0 && stores["connector audit.jsonl (a)"].length > 0 && hubRows.length > 0, auditHits.join(", ") || `${Object.keys(markers).length} markers, ${hubRows.length} Hub rows, ${auditLines("a").length} connector lines`);
  record("TM-27", "nor in the Hub log, connector.log or status.json (input bytes are never logged)", logHits.length === 0 && hubLog.length > 0, logHits.join(", ") || "none");

  // ======================= TM-26: every file of the run, scanned for secrets =======================
  const runDir = join(SB_ROOT, RUN);
  const skip = (p) => {
    const rel = relative(runDir, p).split(sep);
    return rel[1] === "bin" || p.endsWith(`${sep}hub.key`) || p.endsWith(`${sep}connector${sep}device.key`) || p.endsWith(".sock");
  };
  const files = filesUnder(runDir, skip);
  const dump = sqlDump(info.data);
  const hits = [];
  let bytes = 0;
  const kinds = new Set();
  for (const f of files) {
    let data;
    try { data = readFileSync(f); } catch { continue; }
    bytes += data.length;
    kinds.add(relative(runDir, f).split(sep).slice(1, 3).join("/"));
    for (const [label, s] of secrets) if (s && s.length >= 8 && data.includes(s)) hits.push(`${label} in ${relative(runDir, f).split(sep).slice(0, 4).join("/")}`);
  }
  for (const [label, s] of secrets) if (typeof s === "string" && s.length >= 8 && dump.includes(s)) hits.push(`${label} in the gateway.db SQL dump`);
  // Controls: the scan does read the database (the token's hash and A's public key are there).
  const controls = dump.includes(tokenSha) && dump.includes(PA.device?.device_id ?? "none");
  record("TM-26", "a scan of every file the run made (Hub data and a full SQL dump of gateway.db, the Hub log, both connector homes with connector.log, audit.jsonl, status.json and registry.json, the app homes and the cores' state): no owner password, setup token, pairing code, session token, device seed or Hub seed outside their own key files",
    hits.length === 0 && controls && files.length > 10, hits.join("; ") || `${files.length} files, ${Math.round(bytes / 1024)} KiB, ${secrets.length} secret forms; controls ${controls}`);
  metrics.scan = { files: files.length, kib: Math.round(bytes / 1024), secret_forms: secrets.length, areas: [...kinds].sort().slice(0, 40) };

  // ======================= TM-11: audit.jsonl survives wiping the Hub DB =======================
  const before = readFileSync(connFile("a", "audit.jsonl"));
  const shaBefore = createHash("sha256").update(before).digest("hex");
  sandbox(["hub-stop", RUN]);
  for (const f of ["gateway.db", "gateway.db-wal", "gateway.db-shm"]) rmSync(join(info.data, f), { force: true });
  const after = readFileSync(connFile("a", "audit.jsonl"));
  record("TM-11", "wiping the Hub's database leaves the desktop's audit.jsonl untouched (same SHA-256, every line)", !existsSync(join(info.data, "gateway.db")) && createHash("sha256").update(after).digest("hex") === shaBefore && before.length > 0,
    `${before.toString("utf8").split("\n").filter(Boolean).length} lines`);
} catch (e) {
  record("run", "the run completed", false, e.stack || String(e));
} finally {
  for (const s of sockets) { try { s.sock.close(); } catch {} }
  for (const c of [coreA, coreB]) c?.close();
  for (const d of ["a", "b"]) { try { connector(d, ["stop"]); } catch {} }
  if (process.env.SEC_LOG_DIR) {
    for (const [from, to] of [[info?.log, "gateway.log"], [`${SB_ROOT}/${RUN}/a/home/connector/connector.log`, "connector-a.log"], [`${SB_ROOT}/${RUN}/b/home/connector/connector.log`, "connector-b.log"]]) {
      try { if (from && existsSync(from)) writeFileSync(join(process.env.SEC_LOG_DIR, to), readFileSync(from)); } catch {}
    }
  }
  try { sandbox(["destroy", RUN]); } catch (e) { console.error("destroy:", e.message); }
  const passed = results.filter((r) => r.result === "PASS").length;
  const observed = results.filter((r) => r.result === "OBSERVED").length;
  const failed = results.filter((r) => r.result === "FAIL").length;
  const infos = results.filter((r) => r.result === "INFO").length;
  const report = { suite: "S19 security pass (gateway/tests/m08-security.mjs)", label: "newly executed", started, ended: new Date().toISOString(), passed, observed, info: infos, failed, metrics, results };
  if (out) writeFileSync(out, JSON.stringify(report, null, 1) + "\n");
  console.log(`\n${passed} passed, ${observed} observed (AR-2), ${failed} failed`);
  process.exitCode = failed ? 1 : 0;
}
