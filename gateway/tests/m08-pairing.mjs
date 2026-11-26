// HERDR REA M08 S4: end-to-end test of the Hub identity, step-up, ecosystem settings, pairing,
// devices and the trusted-proxy client address, against real sandbox Hubs started with
// scripts/m08-sandbox.sh (vendored herdr-core 0.1.22, session rea-m08-<run>-hub). The device side
// is simulated here with node:crypto Ed25519, checked first against the crate's auth vectors.
// Node 22 (built-in fetch).
//
//   M08_SANDBOX_ROOT=<repo>/.tools/m08/s4 node gateway/tests/m08-pairing.mjs <port-a> <port-b> [out.json]
//
// Hub A (run p1): REA_HUB_CONNECTORS=1, REA_GW_TRUSTED_PROXIES=127.0.0.1/32 (so tests can play
// several client addresses with X-Forwarded-For, the default REA_GW_CLIENT_IP_HEADER; near the end
// it restarts with REA_GW_CLIENT_IP_HEADER=cf-connecting-ip, the Cloudflare Tunnel setting). Hub B
// (run p2): connectors and trusted proxies off (the defaults). Both are destroyed at the end.
// Covers TM-04, TM-05 (server side), TM-10, TM-14 (S4 routes), TM-20, TM-28, TM-29 and gate 4,
// and the S4 review fixes (poll pacing, re-pairing after expiry, requests outliving their window,
// a lost approval answer, password-change limits, Bearer on /api/v1).
import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, randomBytes, sign } from "node:crypto";
import { execFileSync } from "node:child_process";
import { readFileSync, statSync, writeFileSync, existsSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const SBX = `${ROOT}/scripts/m08-sandbox.sh`;
const [portA, portB, out] = process.argv.slice(2);
if (!portA || !portB) { console.error("usage: m08-pairing.mjs <port-a> <port-b> [out.json]"); process.exit(2); }
const results = [];
const record = (name, ok, detail = "") => {
  results.push({ check: name, result: ok ? "PASS" : "FAIL", detail: String(detail).slice(0, 300) });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? ": " + String(detail).slice(0, 200) : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const PW = "correct horse battery staple";

// ---- device side (Ed25519 with node:crypto) ----------------------------------------------------
const b64u = (buf) => Buffer.from(buf).toString("base64url");
const sha256 = (data) => createHash("sha256").update(data).digest();
const fpr = (raw) => sha256(raw).subarray(0, 8).toString("hex").toUpperCase().match(/.{4}/g).join("-");
const normalize = (code) => code.toUpperCase().replace(/[- ]/g, "").replace(/[IL]/g, "1").replace(/O/g, "0");
function deviceKey(seed) {
  const key = seed
    ? createPrivateKey({ key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), seed]), format: "der", type: "pkcs8" })
    : generateKeyPairSync("ed25519").privateKey;
  const pub = createPublicKey(key).export({ format: "jwk" }).x;
  return { key, pub, raw: Buffer.from(pub, "base64url"), sign: (msg) => b64u(sign(null, Buffer.from(msg, "utf8"), key)) };
}
const pairString = (hubId, code, nonce, ts, pub) => ["rea-pair.v1", hubId, sha256(normalize(code)).toString("hex"), nonce, String(ts), pub].join("\n");
const pollString = (hubId, requestId, ts) => ["rea-pair-poll.v1", hubId, requestId, String(ts)].join("\n");
const selfRevokeString = (hubId, deviceId, ts) => ["rea-self-revoke.v1", hubId, deviceId, String(ts)].join("\n");
const coreId = () => randomBytes(16).toString("hex");
function pairBody(hub, code, dev, { ts = Date.now(), core = coreId(), name = "Sandbox PC", signer = dev, hubId = hub.hub_id } = {}) {
  const nonce = b64u(randomBytes(32));
  return { code, pubkey: dev.pub, nonce, ts, name, kind: "desktop", os: "linux", arch: "x86_64", app_version: "0.8.0", connector_version: "0.8.0",
           key_store: "secret-service", core: { id: core, name: "sandbox", version: "0.1.22" }, sig: signer.sign(pairString(hubId, code, nonce, ts, dev.pub)) };
}
const pollBody = (hub, requestId, dev, ts = Date.now()) => ({ ts, sig: dev.sign(pollString(hub.hub_id, requestId, ts)) });

// ---- the Hub under test --------------------------------------------------------------------------
function sandbox(args, env = {}) {
  return execFileSync("bash", [SBX, ...args], { cwd: ROOT, env: { ...process.env, ...env }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
}
function client(base) {
  const origin = new URL(base).origin;
  const c = { base, origin, cookie: "", csrf: "" };
  c.call = async (method, path, body, { cookie = c.cookie, csrf = c.csrf, originHeader = origin, headers = {}, raw } = {}) => {
    const h = { ...headers };
    if (body !== undefined) h["content-type"] = "application/json";
    if (originHeader) h.origin = originHeader;
    if (cookie) h.cookie = cookie;
    if (csrf) h["x-csrf-token"] = csrf;
    const r = await fetch(base + path, { method, headers: h, body: raw ?? (body === undefined ? undefined : JSON.stringify(body)) });
    let json = null;
    try { json = await r.json(); } catch {}
    return { status: r.status, json, headers: r.headers };
  };
  // A device: no cookie, no CSRF, no Origin; an optional client address through the trusted proxy
  // (X-Forwarded-For, which the default REA_GW_CLIENT_IP_HEADER reads).
  c.device = (method, path, body, { ip, headers = {}, raw } = {}) =>
    c.call(method, path, body, { cookie: "", csrf: "", originHeader: "", headers: { ...(ip ? { "x-forwarded-for": ip } : {}), ...headers }, raw });
  c.login = async (headers = {}) => {
    const r = await c.call("POST", "/api/v1/auth/login", { username: "owner", password: PW }, { cookie: "", csrf: "", headers });
    return { status: r.status, cookie: (r.headers.get("set-cookie") || "").split(";")[0], csrf: r.json?.csrf };
  };
  return c;
}

function startHub(run, port, env) {
  const info = JSON.parse(sandbox(["hub-start", run, String(port)], env).trim().split("\n").pop());
  return info;
}
// hub-restart, then wait until the new process answers several times in a row: fetch keeps
// keep-alive sockets to the old process in its pool, and a dead one fails a request once
// ("fetch failed") before the pool drops it. Those failures are expected here, not results.
async function restartHub(run, env, base) {
  sandbox(["hub-restart", run], env);
  let ok = 0;
  for (let i = 0; i < 100 && ok < 5; i++) {
    try { ok = (await fetch(base + "/api/v1/health")).status === 200 ? ok + 1 : 0; } catch { ok = 0; await sleep(100); }
  }
  if (ok < 5) throw new Error(`the Hub of run ${run} did not come back after a restart`);
}
// REA_GW_CLIENT_IP_HEADER is left out (the default): hub-start writes every REA_GW_* variable it
// sees into the Hub's launch script, and the later restart sets it.
const hubEnvA = { REA_HUB_CONNECTORS: "1", REA_GW_TRUSTED_PROXIES: "127.0.0.1/32", REA_HUB_NAME: "M08 Sandbox Hub" };
const hubEnvB = { REA_HUB_CONNECTORS: "0", REA_GW_TRUSTED_PROXIES: "", REA_HUB_NAME: "" };
if (process.env.REA_GW_CLIENT_IP_HEADER !== undefined) { console.error("unset REA_GW_CLIENT_IP_HEADER first"); process.exit(2); }
// Polls of one request at most once a second (the connector polls every 3 s).
const POLL_GAP = 1100;
// Reads or moves stored values (an UPDATE's "PAST" argument is now - 1 ms: the Hub reads expiry
// times on every request, nothing is cached). Prints a SELECT's first value, an UPDATE's row count.
function sqlite(dataDir, sql, ...args) {
  return execFileSync("python3", ["-I", "-c", `import sqlite3,sys,time
c=sqlite3.connect(sys.argv[1], timeout=10)
past=int(time.time()*1000)-1
cur=c.execute(sys.argv[2], tuple(past if a == "PAST" else a for a in sys.argv[3:]))
n=cur.fetchone()[0] if sys.argv[2].lstrip().upper().startswith("SELECT") else cur.rowcount
c.commit(); c.close()
print(n)`, `${dataDir}/gateway.db`, sql, ...args], { encoding: "utf8" }).trim();
}
const codes = []; // every pairing code seen, for the leak scan at the end

let infoA, infoB;
try {
  // ======================= device-side self-check against the crate's vectors =======================
  const vec = JSON.parse(readFileSync(`${ROOT}/protocol/rea-protocol/fixtures/connector/auth-vectors.json`, "utf8"));
  const vdev = deviceKey(Buffer.from(vec.keys.device.seed_hex, "hex"));
  const vok = ["pair", "pair_poll", "self_revoke"].every((n) => {
    const c = vec.cases.find((x) => x.name === n);
    return c && vdev.sign(c.message) === c.sig;
  });
  const vstr = pairString("hb_01hzx4p0a8m3k6r9t2w5y7z1c5", vec.pairing_code.typed, "WlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlpaWlo", 1764000000000, vdev.pub);
  record("node device signer matches the crate's Ed25519 vectors (pair, pair_poll, self_revoke)",
    vok && vdev.pub === vec.keys.device.pubkey && fpr(vdev.raw) === vec.keys.device.fingerprint && vstr === vec.cases.find((x) => x.name === "pair").message,
    `pub ${vdev.pub.slice(0, 8)}…`);

  // ======================= Hub A: connectors env on, trusted proxy 127.0.0.1 =======================
  infoA = startHub("p1", portA, hubEnvA);
  const A = client(infoA.hub);
  let r = await A.call("GET", "/api/v2/hub", undefined, { originHeader: "" });
  const hub = r.json;
  const hubRaw = Buffer.from(hub?.hub_pubkey ?? "", "base64url");
  record("GET /api/v2/hub is public: id, Ed25519 key, fingerprint, protocols, name",
    r.status === 200 && /^hb_[0-9a-hjkmnp-tv-z]{26}$/.test(hub.hub_id) && hubRaw.length === 32 && hub.hub_fpr === fpr(hubRaw) &&
    ["rea-connector.v1", "rea-sync.v1", "rea-terminal.v2"].every((p) => hub.protocols.includes(p)) && hub.name === "M08 Sandbox Hub" &&
    hub.connectors_enabled === false && hub.pairing_open === false && Math.abs(hub.server_time_ms - Date.now()) < 5000, JSON.stringify(hub));
  const keyStat = statSync(`${infoA.data}/hub.key`);
  const dataStat = statSync(infoA.data);
  record("hub.key is a 32-byte seed, mode 0600, in a 0700 data folder", keyStat.size === 32 && (keyStat.mode & 0o777) === 0o600 && (dataStat.mode & 0o777) === 0o700,
    `${(keyStat.mode & 0o777).toString(8)} ${(dataStat.mode & 0o777).toString(8)}`);

  // Owner setup and two sessions (S1 will step up; S2 never does).
  const token = readFileSync(infoA.setup_token_file, "utf8").trim();
  r = await A.call("POST", "/api/v1/setup", { token, username: "owner", password: PW }, { cookie: "", csrf: "" });
  const l1 = await A.login(), l2 = await A.login();
  A.cookie = l1.cookie; A.csrf = l1.csrf;
  const S2 = { cookie: l2.cookie, csrf: l2.csrf };
  record("owner set up and two sessions signed in (M07 /api/v1 unchanged)", r.status === 200 && l1.status === 200 && l2.status === 200 && !!l1.csrf && !!l2.csrf);

  // Connectors toggle off (env on): every device route is 404.
  const dev0 = deviceKey();
  const gated = [
    ["POST", "/api/v2/pairing/requests", pairBody(hub, "K7QP2-M9XRD", dev0)],
    ["POST", "/api/v2/pairing/requests/pr_0000000000000000000000000a/poll", { ts: Date.now(), sig: "x" }],
    ["POST", "/api/v2/device/self/revoke", { device_id: "dv_0000000000000000000000000a", ts: Date.now(), sig: "x" }],
    ["GET", "/api/v2/connector", undefined],
  ];
  let all404 = true; const seen404 = [];
  for (const [m, p, b] of gated) { const x = await A.device(m, p, b); seen404.push(x.status); all404 &&= x.status === 404; }
  record("owner toggle off: pairing requests, polls, self-revoke and the connector route are 404 (TM-29)", all404, seen404.join(","));

  // CSRF and Origin on every S4 owner mutation (TM-14).
  const mutations = [
    ["POST", "/api/v2/auth/reauth", { password: PW }],
    ["PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true }],
    ["POST", "/api/v2/pairing/windows", undefined],
    ["DELETE", "/api/v2/pairing/windows/current", undefined],
    ["POST", "/api/v2/pairing/requests/pr_0000000000000000000000000a/approve", { fingerprint_confirmed: true }],
    ["POST", "/api/v2/pairing/requests/pr_0000000000000000000000000a/deny", undefined],
    ["PATCH", "/api/v2/devices/dv_0000000000000000000000000a", { name: "x", base_rev: 1 }],
    ["POST", "/api/v2/devices/dv_0000000000000000000000000a/revoke", undefined],
  ];
  let csrfOk = true, originOk = true; const csrfSeen = [];
  for (const [m, p, b] of mutations) {
    const x = await A.call(m, p, b, { csrf: "" });
    csrfSeen.push(`${m} ${p.split("/").slice(3).join("/")}=${x.status}/${x.json?.error?.code}`);
    csrfOk &&= x.status === 403 && x.json?.error?.code === "bad_csrf";
    const y = await A.call(m, p, b, { originHeader: "https://evil.example" });
    originOk &&= y.status === 403 && y.json?.error?.code === "bad_origin";
  }
  record("every v2 owner mutation without x-csrf-token gives 403 bad_csrf (TM-14)", csrfOk, csrfSeen.join("; "));
  record("every v2 owner mutation from another Origin gives 403 bad_origin", originOk);

  // Step-up.
  r = await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true });
  record("settings change without step-up gives 403 reauth_required", r.status === 403 && r.json?.error?.code === "reauth_required", r.json?.error?.code);
  r = await A.call("POST", "/api/v2/auth/reauth", { password: "not the password at all" });
  record("step-up with a wrong password gives 401", r.status === 401 && r.json?.error?.code === "bad_credentials", r.status);
  r = await A.call("POST", "/api/v2/auth/reauth", { password: PW, extra: 1 });
  record("step-up body refuses unknown fields", r.status === 400, r.status);
  const t0 = Date.now();
  r = await A.call("POST", "/api/v2/auth/reauth", { password: PW });
  record("step-up with the password lasts 10 minutes", r.status === 200 && Math.abs(r.json.reauth_until - (t0 + 600000)) < 5000, r.json?.reauth_until - t0);
  r = await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true });
  const hub2 = (await A.call("GET", "/api/v2/hub")).json;
  record("owner turns desktop connections on (step-up)", r.status === 200 && r.json.connectors_enabled && r.json.connectors_env && r.json.connectors_active && hub2.connectors_enabled === true, JSON.stringify(r.json));
  r = await A.call("PUT", "/api/v2/settings/ecosystem", { hub_name: "Other" });
  record("REA_HUB_NAME owns the Hub name (409 set_by_environment)", r.status === 409 && r.json?.error?.code === "set_by_environment", r.status);
  r = await A.device("POST", "/api/v2/pairing/requests", pairBody(hub, "K7QP2-M9XRD", dev0));
  record("connectors on but no window open: pairing requests are 404", r.status === 404, r.status);
  r = await A.call("POST", "/api/v2/pairing/windows", undefined, { cookie: S2.cookie, csrf: S2.csrf });
  record("opening a pairing window without step-up gives 403 reauth_required (TM-05)", r.status === 403 && r.json?.error?.code === "reauth_required", r.json?.error?.code);

  // ---- happy path ----
  r = await A.call("POST", "/api/v2/pairing/windows");
  const w1 = r.json; codes.push(w1?.code);
  record("owner opens a 10-minute window: single-use 10-character code shown once", r.status === 201 && /^[0-9A-HJKMNP-TV-Z]{5}-[0-9A-HJKMNP-TV-Z]{5}$/.test(w1.code) &&
    /^pw_[0-9a-hjkmnp-tv-z]{26}$/.test(w1.window_id) && Math.abs(w1.expires_at - (Date.now() + 600000)) < 5000 && w1.hub_fpr === hub.hub_fpr, w1?.window_id);
  record("GET /api/v2/hub shows pairing_open", (await A.call("GET", "/api/v2/hub")).json.pairing_open === true);
  const dev1 = deviceKey(); const core1 = coreId();
  r = await A.device("POST", "/api/v2/pairing/requests", pairBody(hub, w1.code.toLowerCase().replace(/1/g, "l"), dev1, { core: core1, name: "Studio PC" }), { ip: "198.51.100.21" });
  const req1 = r.json;
  record("desktop request (typed lowercase, look-alikes) → 201 with the key's fingerprint and the Hub's key",
    r.status === 201 && /^pr_[0-9a-hjkmnp-tv-z]{26}$/.test(req1.request_id) && req1.fingerprint === fpr(dev1.raw) && req1.hub_id === hub.hub_id && req1.hub_pubkey === hub.hub_pubkey &&
    Math.abs(req1.expires_at - (Date.now() + 600000)) < 5000, JSON.stringify(req1));
  r = await A.call("GET", "/api/v2/pairing/requests");
  const pend = r.json?.requests?.find((x) => x.request_id === req1.request_id);
  record("the owner's page lists the request: name, versions, core id, key store, source IP (trusted proxy), age, fingerprint",
    r.status === 200 && pend && pend.fingerprint === fpr(dev1.raw) && pend.source_ip === "198.51.100.21" && pend.core_id === core1 && pend.key_store === "secret-service" &&
    pend.name === "Studio PC" && pend.app_version === "0.8.0" && typeof pend.age_ms === "number" && r.json.window.window_id === w1.window_id, JSON.stringify(pend));
  let pts = Date.now();
  r = await A.device("POST", `/api/v2/pairing/requests/${req1.request_id}/poll`, pollBody(hub, req1.request_id, dev1, pts));
  record("signed poll before approval: 200 pending", r.status === 200 && r.json.state === "pending", JSON.stringify(r.json));
  r = await A.call("POST", `/api/v2/pairing/requests/${req1.request_id}/approve`, { fingerprint_confirmed: false });
  record("approve without the fingerprint tick gives 422 (TM-05)", r.status === 422 && r.json?.error?.code === "fingerprint_not_confirmed", r.json?.error?.code);
  r = await A.call("POST", `/api/v2/pairing/requests/${req1.request_id}/approve`, { fingerprint_confirmed: true }, { cookie: S2.cookie, csrf: S2.csrf });
  record("approve without step-up gives 403 reauth_required (TM-05)", r.status === 403 && r.json?.error?.code === "reauth_required", r.json?.error?.code);
  r = await A.call("POST", `/api/v2/pairing/requests/${req1.request_id}/approve`, { fingerprint_confirmed: true });
  const ap1 = r.json;
  record("approve (fingerprint confirmed, step-up) creates the device and its machine",
    r.status === 200 && /^dv_[0-9a-hjkmnp-tv-z]{26}$/.test(ap1.device_id) && /^mc_[0-9a-hjkmnp-tv-z]{26}$/.test(ap1.machine_id) && ap1.state === "approved", JSON.stringify(ap1));
  await sleep(POLL_GAP);
  pts = Date.now() + 1;
  r = await A.device("POST", `/api/v2/pairing/requests/${req1.request_id}/poll`, pollBody(hub, req1.request_id, dev1, pts));
  const approvedAnswer = r.json;
  record("signed poll after approval: 200 approved with device, machine, scopes and a 90-day expiry",
    r.status === 200 && r.json.state === "approved" && r.json.device_id === ap1.device_id && r.json.machine_id === ap1.machine_id &&
    JSON.stringify(r.json.scopes) === '["connector"]' && Math.abs(r.json.expires_at - (Date.now() + 90 * 86400000)) < 10000, JSON.stringify(r.json));
  r = await A.device("POST", `/api/v2/pairing/requests/${req1.request_id}/poll`, pollBody(hub, req1.request_id, dev1, pts + 5));
  record("a poll less than a second after the last one gives 429 rate_limited (review fix: polls were unlimited)", r.status === 429 && r.json?.error?.code === "rate_limited", `${r.status} ${r.json?.error?.code}`);
  await sleep(POLL_GAP);
  r = await A.device("POST", `/api/v2/pairing/requests/${req1.request_id}/poll`, pollBody(hub, req1.request_id, dev1, Date.now() + 10));
  const claimedState = sqlite(infoA.data, "SELECT COUNT(*) FROM pairing_requests WHERE id = ? AND state = 'claimed'", req1.request_id);
  record("a lost approval answer can be fetched again: the request's key gets the same 200 approved, the request stays claimed (review fix)",
    r.status === 200 && JSON.stringify(r.json) === JSON.stringify(approvedAnswer) && claimedState === "1", `${r.status} ${JSON.stringify(r.json)} rowcount=${claimedState}`);
  r = await A.call("GET", "/api/v2/devices");
  const d1 = Array.isArray(r.json) ? r.json.find((d) => d.device_id === ap1.device_id) : null;
  record("GET /api/v2/devices lists it (fingerprint, machine, key store, last IP; no key material)",
    r.status === 200 && d1 && d1.pubkey_fpr === fpr(dev1.raw) && d1.machine_id === ap1.machine_id && d1.kind === "desktop" && d1.key_store === "secret-service" &&
    d1.last_ip === "198.51.100.21" && d1.revoked === null && !JSON.stringify(r.json).includes(dev1.pub), JSON.stringify(d1));
  record("the approved window is consumed (pairing_open false)", (await A.call("GET", "/api/v2/hub")).json.pairing_open === false);
  r = await A.device("POST", "/api/v2/pairing/requests", pairBody(hub, w1.code, deviceKey()), { ip: "198.51.100.22" });
  record("a reused code gives 404 (TM-04)", r.status === 404, r.status);

  // ---- one device per window ----
  r = await A.call("POST", "/api/v2/pairing/windows");
  const w2 = r.json; codes.push(w2?.code);
  const devA = deviceKey(), devB = deviceKey();
  const ra = (await A.device("POST", "/api/v2/pairing/requests", pairBody(hub, w2.code, devA), { ip: "198.51.100.23" })).json;
  const rb = (await A.device("POST", "/api/v2/pairing/requests", pairBody(hub, w2.code, devB), { ip: "198.51.100.24" })).json;
  const apA = (await A.call("POST", `/api/v2/pairing/requests/${ra.request_id}/approve`, { fingerprint_confirmed: true, name: "Laptop" })).json;
  r = await A.call("POST", `/api/v2/pairing/requests/${rb.request_id}/approve`, { fingerprint_confirmed: true });
  record("a second approval in the same window is refused (TM-05)", !!apA?.device_id && r.status === 409 && r.json?.error?.code === "not_pending" && r.json.state === "denied", JSON.stringify(r.json));
  r = await A.device("POST", `/api/v2/pairing/requests/${rb.request_id}/poll`, pollBody(hub, rb.request_id, devB));
  record("the other request of that window is told: 410 denied (window_closed)", r.status === 410 && r.json.state === "denied" && r.json.reason === "window_closed", JSON.stringify(r.json));

  // ---- restart: in-memory limits reset, identity and data kept ----
  await restartHub("p1", hubEnvA, infoA.hub);
  r = await A.call("GET", "/api/v2/hub");
  const devs = (await A.call("GET", "/api/v2/devices")).json;
  record("after a Hub restart: same hub_id and key, devices and sessions kept", r.json.hub_id === hub.hub_id && r.json.hub_pubkey === hub.hub_pubkey && Array.isArray(devs) && devs.length === 2,
    `${r.json.hub_id === hub.hub_id} ${devs?.length}`);

  // ---- replay, signatures, clocks, deny ----
  r = await A.call("POST", "/api/v2/pairing/windows");
  const w3 = r.json; codes.push(w3?.code);
  const dev3 = deviceKey();
  const body3 = pairBody(hub, w3.code, dev3);
  const req3 = await A.device("POST", "/api/v2/pairing/requests", body3, { ip: "198.51.100.31" });
  r = await A.device("POST", "/api/v2/pairing/requests", body3, { ip: "198.51.100.32" });
  record("an identical replayed request gives 409 nonce_seen (TM-04)", req3.status === 201 && r.status === 409 && r.json?.error?.code === "nonce_seen", `${req3.status} ${r.status} ${r.json?.error?.code}`);
  r = await A.device("POST", "/api/v2/pairing/requests", pairBody(hub, w3.code, deviceKey(), { signer: deviceKey() }), { ip: "198.51.100.33" });
  record("a request signed by another key gives 401 bad_signature", r.status === 401 && r.json?.error?.code === "bad_signature", r.json?.error?.code);
  r = await A.device("POST", "/api/v2/pairing/requests", pairBody(hub, w3.code, deviceKey(), { ts: Date.now() - 121000 }), { ip: "198.51.100.34" });
  record("a request 121 s old gives 401 stale_timestamp", r.status === 401 && r.json?.error?.code === "stale_timestamp", r.json?.error?.code);
  r = await A.device("POST", "/api/v2/pairing/requests", { ...pairBody(hub, w3.code, deviceKey()), argv: ["sh"] }, { ip: "198.51.100.35" });
  record("unknown fields in a pairing request give 400", r.status === 400, r.status);
  r = await A.device("POST", "/api/v2/pairing/requests", undefined, { ip: "198.51.100.36", raw: JSON.stringify({ ...body3, name: "x".repeat(5000) }), headers: { "content-type": "application/json" } });
  const big = await A.device("POST", `/api/v2/pairing/requests/${req3.json.request_id}/poll`, undefined, { raw: "x".repeat(200 * 1024), headers: { "content-type": "application/json" } });
  record("a device body over 4 KiB gives 413 too_large, read with the route's 4 KiB limit (TM-20)",
    r.status === 413 && r.json?.error?.code === "too_large" && big.status === 413 && big.json?.error?.code === "too_large", `${r.status}/${r.json?.error?.code} ${big.status}/${big.json?.error?.code}`);
  r = await A.call("POST", "/api/v2/pairing/requests", pairBody(hub, w3.code, deviceKey()), { originHeader: "", csrf: "" });
  record("a browser cookie on a device route gives 403 cookie_refused", r.status === 403 && r.json?.error?.code === "cookie_refused", r.json?.error?.code);
  r = await A.call("POST", "/api/v2/pairing/requests", pairBody(hub, w3.code, deviceKey()), { cookie: "", csrf: "" });
  record("a browser Origin on a device route gives 403 origin_refused", r.status === 403 && r.json?.error?.code === "origin_refused", r.json?.error?.code);
  r = await A.call("GET", "/api/v2/connector", undefined, { originHeader: "" });
  record("the connector route with a cookie gives 403 (TM-13)", r.status === 403, r.status);
  const id3 = req3.json.request_id;
  r = await A.device("POST", `/api/v2/pairing/requests/${id3}/poll`, pollBody(hub, id3, deviceKey()));
  record("a poll signed by another key gives 401 (TM-04)", r.status === 401 && r.json?.error?.code === "bad_signature", r.json?.error?.code);
  const p3 = pollBody(hub, id3, dev3);
  const okPoll = await A.device("POST", `/api/v2/pairing/requests/${id3}/poll`, p3);
  await sleep(POLL_GAP);
  r = await A.device("POST", `/api/v2/pairing/requests/${id3}/poll`, p3);
  const flood = [];
  for (let i = 0; i < 20; i++) flood.push((await A.device("POST", `/api/v2/pairing/requests/${id3}/poll`, p3)).status);
  const replayRows = sqlite(infoA.data, "SELECT COUNT(*) FROM audit WHERE event = 'pairing_replay' AND detail = ?", `${id3} poll`);
  record("a replayed poll gives 409 replayed; a flood of replays gives 429 and is audited once (review fix)",
    okPoll.status === 200 && r.status === 409 && r.json?.error?.code === "replayed" && flood.every((x) => x === 429) && replayRows === "1",
    `${okPoll.status} ${r.status} flood=${[...new Set(flood)].join(",")} audited=${replayRows}`);
  r = await A.device("POST", `/api/v2/pairing/requests/${id3}/poll`, pollBody(hub, id3, dev3, Date.now() - 121000));
  record("a poll 121 s old gives 401 stale_timestamp", r.status === 401 && r.json?.error?.code === "stale_timestamp", r.json?.error?.code);
  r = await A.call("POST", `/api/v2/pairing/requests/${id3}/deny`);
  await sleep(POLL_GAP);
  const pd = await A.device("POST", `/api/v2/pairing/requests/${id3}/poll`, pollBody(hub, id3, dev3));
  record("owner deny → the device's poll gives 410 denied (owner)", r.status === 200 && pd.status === 410 && pd.json.state === "denied" && pd.json.reason === "owner", JSON.stringify(pd.json));
  r = await A.call("DELETE", "/api/v2/pairing/windows/current");
  record("owner closes the window early", r.status === 200 && r.json.closed === true && (await A.call("GET", "/api/v2/hub")).json.pairing_open === false);

  // ---- device credentials on client APIs (TM-10) ----
  const sr = { device_id: ap1.device_id, ts: Date.now(), sig: dev1.sign(selfRevokeString(hub.hub_id, ap1.device_id, Date.now())) };
  const tm10 = [
    await A.device("GET", "/api/v2/devices", undefined, { headers: { authorization: `Bearer ${sr.sig}` } }),
    await A.device("GET", "/api/v2/devices", undefined, { headers: { "x-rea-device-id": ap1.device_id, "x-rea-device-sig": sr.sig } }),
    await A.call("GET", "/api/v2/devices", undefined, { headers: { "x-rea-device-id": ap1.device_id } }),
    await A.device("GET", "/api/v1/terminals", undefined, { headers: { authorization: `Rea-Device ${ap1.device_id} ${sr.sig}` } }),
    await A.device("POST", `/api/v2/devices/${apA.device_id}/revoke`, sr, { headers: { "x-rea-device-id": ap1.device_id } }),
    await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: false }, { headers: { authorization: `Bearer ${sr.sig}` } }),
    await A.device("GET", "/api/v2/pairing/requests", undefined, { headers: { "x-rea-device-sig": sr.sig } }),
  ];
  // A device-signed body alone (no device header, no cookie) on an owner mutation is refused too.
  const bodyOnly = await A.device("POST", `/api/v2/devices/${apA.device_id}/revoke`, sr);
  record("device credentials are refused on client APIs, even next to a valid cookie (401 device_credential_refused)",
    tm10.every((x) => x.status === 401 && x.json?.error?.code === "device_credential_refused") && [401, 403].includes(bodyOnly.status),
    tm10.map((x) => `${x.status}/${x.json?.error?.code}`).join(",") + ` body-only=${bodyOnly.status}/${bodyOnly.json?.error?.code}`);
  record("the device-credential attempts changed nothing (connections still on, the device not revoked)",
    (await A.call("GET", "/api/v2/hub")).json.connectors_enabled === true && (await A.call("GET", "/api/v2/devices")).json.find((d) => d.device_id === apA.device_id).revoked === null);
  const v1Bearer = await A.call("GET", "/api/v1/auth/me", undefined, { headers: { authorization: "Bearer token-from-a-forward-auth-proxy" } });
  const v2Bearer = await A.call("GET", "/api/v2/settings/ecosystem", undefined, { headers: { authorization: "Bearer token-from-a-forward-auth-proxy" } });
  record("a Bearer header next to the cookie: /api/v1 works as in 0.7.0, /api/v2 refuses it (reserved for mobile; review fix)",
    v1Bearer.status === 200 && v1Bearer.json?.username === "owner" && v2Bearer.status === 401 && v2Bearer.json?.error?.code === "device_credential_refused", `${v1Bearer.status} ${v2Bearer.status}`);

  // ---- devices: rename, owner revoke, self-revoke ----
  r = await A.call("PATCH", `/api/v2/devices/${ap1.device_id}`, { name: "Renamed", base_rev: 99 });
  record("device rename with a stale base_rev gives 409 with the current record", r.status === 409 && r.json?.error?.code === "rev_mismatch" && r.json.current?.device_id === ap1.device_id, r.status);
  r = await A.call("PATCH", `/api/v2/devices/${ap1.device_id}`, { name: "Renamed", base_rev: d1.rev }, { cookie: S2.cookie, csrf: S2.csrf });
  const renameNoStep = r.status;
  r = await A.call("PATCH", `/api/v2/devices/${ap1.device_id}`, { name: "Renamed", base_rev: d1.rev });
  record("device rename needs step-up and compares rev", renameNoStep === 403 && r.status === 200 && r.json.name === "Renamed" && r.json.rev === d1.rev + 1, `${renameNoStep} ${r.status}`);
  r = await A.call("POST", `/api/v2/devices/${apA.device_id}/revoke`, undefined, { cookie: S2.cookie, csrf: S2.csrf });
  const revNoStep = r.status;
  r = await A.call("POST", `/api/v2/devices/${apA.device_id}/revoke`);
  const listed = (await A.call("GET", "/api/v2/devices")).json.find((d) => d.device_id === apA.device_id);
  record("owner revoke needs step-up; the device shows revoked (owner)", revNoStep === 403 && r.status === 200 && listed.revoked > 0 && listed.revoked_reason === "owner", `${revNoStep} ${r.status} ${listed?.revoked_reason}`);
  const badSr = { device_id: ap1.device_id, ts: Date.now(), sig: deviceKey().sign(selfRevokeString(hub.hub_id, ap1.device_id, Date.now())) };
  r = await A.device("POST", "/api/v2/device/self/revoke", badSr);
  record("self-revoke signed by another key gives 401", r.status === 401 && r.json?.error?.code === "bad_signature", r.json?.error?.code);
  const ts = Date.now();
  const goodSr = { device_id: ap1.device_id, ts, sig: dev1.sign(selfRevokeString(hub.hub_id, ap1.device_id, ts)) };
  r = await A.device("POST", "/api/v2/device/self/revoke", goodSr);
  const again = await A.device("POST", "/api/v2/device/self/revoke", goodSr);
  const listed1 = (await A.call("GET", "/api/v2/devices")).json.find((d) => d.device_id === ap1.device_id);
  record("self-revoke (device-signed) revokes; repeating it changes nothing", r.status === 200 && r.json.revoked && !r.json.already && again.status === 200 && again.json.already && listed1.revoked_reason === "self",
    `${r.status} ${again.status} ${listed1?.revoked_reason}`);
  r = await A.device("POST", `/api/v2/pairing/requests/${req1.request_id}/poll`, pollBody(hub, req1.request_id, dev1, Date.now() + 20));
  record("once its device is revoked, the claimed request answers 410 claimed", r.status === 410 && r.json?.state === "claimed", `${r.status} ${r.json?.state}`);

  // ---- wrong codes close the window (fresh limits) ----
  await restartHub("p1", hubEnvA, infoA.hub);
  r = await A.call("POST", "/api/v2/pairing/windows");
  const w4 = r.json; codes.push(w4?.code);
  const wrong = w4.code.startsWith("0") ? "11111-11111" : "00000-00000";
  const wrongSeen = [];
  for (let i = 0; i < 5; i++) wrongSeen.push((await A.device("POST", "/api/v2/pairing/requests", pairBody(hub, wrong, deviceKey()), { ip: `198.51.100.${40 + i}` })).json?.error?.code);
  r = await A.device("POST", "/api/v2/pairing/requests", pairBody(hub, w4.code, deviceKey()), { ip: "198.51.100.46" });
  record("five wrong codes close the window: the sixth request, even with the right code, gives 404 (TM-04)",
    wrongSeen.every((c) => c === "bad_code") && r.status === 404 && (await A.call("GET", "/api/v2/hub")).json.pairing_open === false, `${wrongSeen.join(",")} then ${r.status}`);

  // ---- expiry (TM-04 "an injected clock gives expired"): the Hub's clock cannot be moved from
  // outside, so the stored expiry times are moved into the past instead (the Hub reads them on
  // every request; nothing is cached) ----
  r = await A.call("POST", "/api/v2/pairing/windows");
  const w6 = r.json; codes.push(w6?.code);
  const dev6 = deviceKey();
  const req6 = await A.device("POST", "/api/v2/pairing/requests", pairBody(hub, w6.code, dev6), { ip: "198.51.100.47" });
  const id6 = req6.json?.request_id;
  const pendingBefore = await A.device("POST", `/api/v2/pairing/requests/${id6}/poll`, pollBody(hub, id6, dev6));
  // First the window's 10 minutes end; the request (10 minutes from its own creation) lives on.
  const movedW = sqlite(infoA.data, "UPDATE pairing_windows SET expires = ? WHERE id = ?", "PAST", w6.window_id);
  r = await A.device("POST", "/api/v2/pairing/requests", pairBody(hub, w6.code, deviceKey()), { ip: "198.51.100.48" });
  const hubAfterExpiry = (await A.call("GET", "/api/v2/hub")).json;
  record("an expired window: the right code gives 404 and pairing_open is false (TM-04)",
    movedW === "1" && req6.status === 201 && pendingBefore.status === 200 && r.status === 404 && hubAfterExpiry.pairing_open === false, `${req6.status} ${pendingBefore.status} ${r.status}`);
  const listExpiredWindow = (await A.call("GET", "/api/v2/pairing/requests")).json;
  await sleep(POLL_GAP);
  const stillPending = await A.device("POST", `/api/v2/pairing/requests/${id6}/poll`, pollBody(hub, id6, dev6));
  record("a request that outlives its window stays on the owner's list (window.open false, window_expired true) while the device still waits (review fix)",
    listExpiredWindow?.window?.window_id === w6.window_id && listExpiredWindow.window.open === false && listExpiredWindow.window_expired === true &&
    listExpiredWindow.requests.some((x) => x.request_id === id6) && stillPending.status === 200 && stillPending.json?.state === "pending",
    `${JSON.stringify(listExpiredWindow?.window)} ${listExpiredWindow?.requests?.length} poll=${stillPending.status}`);
  // Then the request's own 10 minutes end.
  const movedR = sqlite(infoA.data, "UPDATE pairing_requests SET expires = ? WHERE id = ?", "PAST", id6);
  await sleep(POLL_GAP);
  const expiredPoll = await A.device("POST", `/api/v2/pairing/requests/${id6}/poll`, pollBody(hub, id6, dev6, Date.now() + 1));
  const expiredApprove = await A.call("POST", `/api/v2/pairing/requests/${id6}/approve`, { fingerprint_confirmed: true });
  const listAfterRequestExpiry = (await A.call("GET", "/api/v2/pairing/requests")).json;
  record("an expired request: the device's poll gives 410 expired and approve gives 410 expired (TM-04); it leaves the owner's list",
    movedR === "1" && expiredPoll.status === 410 && expiredPoll.json?.state === "expired" && expiredApprove.status === 410 && expiredApprove.json?.error?.code === "expired" &&
    listAfterRequestExpiry?.window === null && listAfterRequestExpiry.requests.length === 0,
    `${expiredPoll.status}/${expiredPoll.json?.state} ${expiredApprove.status}/${expiredApprove.json?.error?.code}`);

  // ---- a credential that expired after 90 days: the same computer pairs again (step 9) ----
  r = await A.call("POST", "/api/v2/pairing/windows");
  const w7 = r.json; codes.push(w7?.code);
  const dev7 = deviceKey(), core7 = coreId();
  const req7 = (await A.device("POST", "/api/v2/pairing/requests", pairBody(hub, w7.code, dev7, { core: core7, name: "Old PC" }), { ip: "198.51.100.49" })).json;
  const ap7 = (await A.call("POST", `/api/v2/pairing/requests/${req7.request_id}/approve`, { fingerprint_confirmed: true })).json;
  const expiredRows = sqlite(infoA.data, "UPDATE devices SET expires = ? WHERE id = ?", "PAST", ap7.device_id);
  r = await A.call("POST", "/api/v2/pairing/windows");
  const w8 = r.json; codes.push(w8?.code);
  const dev8 = deviceKey();
  const req8 = (await A.device("POST", "/api/v2/pairing/requests", pairBody(hub, w8.code, dev8, { core: core7, name: "Old PC" }), { ip: "198.51.100.49" })).json;
  const ap8r = await A.call("POST", `/api/v2/pairing/requests/${req8.request_id}/approve`, { fingerprint_confirmed: true });
  const devs8 = (await A.call("GET", "/api/v2/devices")).json;
  const old7 = devs8.find((d) => d.device_id === ap7.device_id), new8 = devs8.find((d) => d.device_id === ap8r.json?.device_id);
  record("a device whose credential expired (never revoked): its computer pairs again, keeps its machine, and the old device is revoked as replaced (review fix)",
    expiredRows === "1" && !!ap7.device_id && ap8r.status === 200 && ap8r.json.machine_id === ap7.machine_id && old7?.revoked > 0 && old7?.revoked_reason === "replaced" &&
    new8?.revoked === null && new8?.machine_id === ap7.machine_id, `${ap8r.status} ${ap8r.json?.error?.code ?? ""} old=${old7?.revoked_reason}`);

  // ---- bursts: 5 per 10 min per address, 10 per hour overall (fresh limits) ----
  await restartHub("p1", hubEnvA, infoA.hub);
  r = await A.call("POST", "/api/v2/pairing/windows");
  const w5 = r.json; codes.push(w5?.code);
  const junk = () => ({ ...pairBody(hub, w5.code, deviceKey()), sig: b64u(Buffer.alloc(64)) });
  const perIp = [];
  for (let i = 0; i < 6; i++) perIp.push((await A.device("POST", "/api/v2/pairing/requests", junk(), { ip: "198.51.100.50" })).status);
  record("a burst from one address: the sixth request in 10 minutes gives 429 (TM-04)", perIp.slice(0, 5).every((s) => s === 401) && perIp[5] === 429, perIp.join(","));
  const global = [];
  for (let i = 0; i < 6; i++) global.push((await A.device("POST", "/api/v2/pairing/requests", junk(), { ip: `198.51.100.${60 + i}` })).status);
  record("overall, the eleventh request in an hour gives 429 whatever the address", global.slice(0, 5).every((s) => s === 401) && global[5] === 429, global.join(","));
  r = await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: false });
  const off = await A.device("POST", "/api/v2/pairing/requests", pairBody(hub, w5.code, deviceKey()), { ip: "198.51.100.70" });
  record("the owner turning connections off makes the routes 404 at once, even with a window open (TM-29)", r.status === 200 && off.status === 404, `${r.status} ${off.status}`);
  r = await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true });
  const revived = await A.device("POST", "/api/v2/pairing/requests", pairBody(hub, w5.code, deviceKey()), { ip: "198.51.100.71" });
  const listAfter = (await A.call("GET", "/api/v2/pairing/requests")).json;
  record("turning connections off ended the window: back on, the old code gives 404 and no window is open",
    r.status === 200 && revived.status === 404 && (await A.call("GET", "/api/v2/hub")).json.pairing_open === false && listAfter?.window === null, `${r.status} ${revived.status}`);

  // ---- password change: a session cannot guess the password without limit (review fix) ----
  const pwSeen = [];
  for (let i = 0; i < 6; i++) pwSeen.push((await A.call("POST", "/api/v1/auth/password", { current: "guess number " + i, new: "a brand new passphrase" }, { headers: { "x-forwarded-for": "203.0.113.40" } })).status);
  const pwAudit = sqlite(infoA.data, "SELECT COUNT(*) FROM audit WHERE event = 'password_change_failed' AND ip = ?", "203.0.113.40");
  record("wrong current passwords on POST /api/v1/auth/password count like failed sign-ins: the sixth gives 429, each is audited with the address",
    pwSeen.slice(0, 5).every((s) => s === 403) && pwSeen[5] === 429 && pwAudit === "5", `${pwSeen.join(",")} audit=${pwAudit}`);

  // ---- trusted proxy: per-address login lockout (TM-28) ----
  const lockA = [];
  for (let i = 0; i < 6; i++) lockA.push((await A.call("POST", "/api/v1/auth/login", { username: "owner", password: "wrong " + i }, { cookie: "", csrf: "", headers: { "x-forwarded-for": "203.0.113.10" } })).status);
  const loginB = await A.login({ "x-forwarded-for": "203.0.113.11" });
  const sessions = (await A.call("GET", "/api/v1/sessions", undefined, { cookie: loginB.cookie, csrf: loginB.csrf })).json?.sessions || [];
  record("behind the trusted proxy, 5 failures from address A lock out A but not address B (TM-28)",
    lockA.slice(0, 5).every((s) => s === 401) && lockA[5] === 429 && loginB.status === 200 && sessions.some((s) => s.current && s.address === "203.0.113.11"), `${lockA.join(",")} B=${loginB.status}`);
  // A trusted proxy that is not Cloudflare (Caddy) passes a client's own CF-Connecting-IP through:
  // in the default mode it never picks the address (review fix, TM-05/TM-28).
  const spoofA = [];
  for (let i = 0; i < 6; i++) spoofA.push((await A.call("POST", "/api/v1/auth/login", { username: "owner", password: "wrong " + i }, { cookie: "", csrf: "", headers: { "x-forwarded-for": "203.0.113.30", "cf-connecting-ip": `203.0.113.${100 + i}` } })).status);
  const loginC = await A.login({ "x-forwarded-for": "203.0.113.31", "cf-connecting-ip": "203.0.113.99" });
  const sessionsC = (await A.call("GET", "/api/v1/sessions", undefined, { cookie: loginC.cookie, csrf: loginC.csrf })).json?.sessions || [];
  record("default REA_GW_CLIENT_IP_HEADER (x-forwarded-for): a client-supplied CF-Connecting-IP through the trusted proxy is ignored (rotating it does not dodge the lockout; the session records the XFF address)",
    spoofA.slice(0, 5).every((s) => s === 401) && spoofA[5] === 429 && loginC.status === 200 && sessionsC.some((s) => s.current && s.address === "203.0.113.31"), `${spoofA.join(",")} C=${loginC.status}`);
  // Cloudflare Tunnel in front: REA_GW_CLIENT_IP_HEADER=cf-connecting-ip (fresh limits).
  await restartHub("p1", { ...hubEnvA, REA_GW_CLIENT_IP_HEADER: "cf-connecting-ip" }, infoA.hub);
  const lockCf = [];
  for (let i = 0; i < 6; i++) lockCf.push((await A.call("POST", "/api/v1/auth/login", { username: "owner", password: "wrong " + i }, { cookie: "", csrf: "", headers: { "cf-connecting-ip": "203.0.113.50", "x-forwarded-for": "203.0.113.50" } })).status);
  const loginCf = await A.login({ "cf-connecting-ip": "203.0.113.51", "x-forwarded-for": "198.51.100.200" });
  const sessionsCf = (await A.call("GET", "/api/v1/sessions", undefined, { cookie: loginCf.cookie, csrf: loginCf.csrf })).json?.sessions || [];
  record("REA_GW_CLIENT_IP_HEADER=cf-connecting-ip: CF-Connecting-IP from the trusted peer is the client address (lockout per address; the session records it)",
    lockCf.slice(0, 5).every((s) => s === 401) && lockCf[5] === 429 && loginCf.status === 200 && sessionsCf.some((s) => s.current && s.address === "203.0.113.51"), `${lockCf.join(",")} cf=${loginCf.status}`);

  // ---- audit: events present, no codes or keys ----
  r = await A.call("GET", "/api/v1/admin/info", undefined, { cookie: loginB.cookie, csrf: loginB.csrf });
  const events = new Set((r.json?.audit || []).map((a) => a.event));
  const dbBytes = Buffer.concat([readFileSync(`${infoA.data}/gateway.db`), existsSync(`${infoA.data}/gateway.db-wal`) ? readFileSync(`${infoA.data}/gateway.db-wal`) : Buffer.alloc(0)]);
  const logBytes = readFileSync(infoA.log);
  const leaks = [];
  for (const c of codes.filter(Boolean)) for (const form of [c, c.replace("-", "")]) { if (dbBytes.includes(form)) leaks.push("db:" + form.slice(0, 3)); if (logBytes.includes(form)) leaks.push("log:" + form.slice(0, 3)); }
  const seed = readFileSync(`${infoA.data}/hub.key`);
  if (logBytes.includes(seed.toString("hex")) || logBytes.includes(seed.toString("base64url")) || dbBytes.includes(seed)) leaks.push("hub.key seed");
  for (const t of [l1.cookie, l2.cookie, loginB.cookie].map((c) => c.split("=")[1])) if (t && (dbBytes.includes(t) || logBytes.includes(t))) leaks.push("session token");
  if (logBytes.includes(PW) || dbBytes.includes(PW)) leaks.push("password");
  record("audit and logs: pairing and device events recorded; no codes, seeds, session tokens or passwords in gateway.db or the log (TM-26/27)",
    leaks.length === 0 && r.status === 200 && ["login_failed"].every((e) => events.has(e)), leaks.join(",") || [...events].join(","));
  const auditRows = execFileSync("python3", ["-I", "-c", `import sqlite3,sys,json
c=sqlite3.connect("file:"+sys.argv[1]+"?mode=ro", uri=True)
print(json.dumps([list(r) for r in c.execute("SELECT event, actor, ip FROM audit WHERE event IN ('pairing_window_opened','pairing_requested','pairing_approved','pairing_denied','pairing_replay','pairing_bad_code','pairing_window_closed','connectors_enabled','device_revoked','device_renamed','reauth')")]))`, `${infoA.data}/gateway.db`], { encoding: "utf8" });
  const rows = JSON.parse(auditRows);
  const kinds = new Set(rows.map((x) => x[0]));
  record("audit rows for every pairing and device event, with the client address",
    ["pairing_window_opened", "pairing_requested", "pairing_approved", "pairing_denied", "pairing_replay", "pairing_bad_code", "pairing_window_closed", "connectors_enabled", "device_revoked", "device_renamed", "reauth"].every((k) => kinds.has(k)) &&
    rows.some((x) => x[0] === "pairing_requested" && x[2] === "198.51.100.21") && rows.some((x) => x[0] === "device_revoked" && x[1] === `device:${ap1.device_id}`),
    [...kinds].join(","));

  // ======================= Hub B: defaults (connectors env off, no trusted proxy) =======================
  infoB = startHub("p2", portB, hubEnvB);
  const B = client(infoB.hub);
  const tokenB = readFileSync(infoB.setup_token_file, "utf8").trim();
  await B.call("POST", "/api/v1/setup", { token: tokenB, username: "owner", password: PW }, { cookie: "", csrf: "" });
  const lb = await B.login(); B.cookie = lb.cookie; B.csrf = lb.csrf;
  await B.call("POST", "/api/v2/auth/reauth", { password: PW });
  r = await B.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true });
  const hubB = (await B.call("GET", "/api/v2/hub")).json;
  const wB = await B.call("POST", "/api/v2/pairing/windows");
  const gB = [];
  for (const [m, p, b] of gated) gB.push((await B.device(m, p, b)).status);
  record("default deployment (REA_HUB_CONNECTORS unset/0): toggle on is stored but every device route stays 404 and no window opens (TM-29)",
    r.status === 200 && r.json.connectors_env === false && r.json.connectors_active === false && hubB.connectors_enabled === false && wB.status === 409 &&
    wB.json?.error?.code === "connectors_disabled" && gB.every((s) => s === 404), `${gB.join(",")} window=${wB.status}`);
  record("REA_HUB_NAME unset: the Hub is named after the host", typeof hubB.name === "string" && hubB.name.length > 0 && hubB.name !== "M08 Sandbox Hub", hubB.name);
  const lockB = [];
  for (let i = 0; i < 6; i++) lockB.push((await B.call("POST", "/api/v1/auth/login", { username: "owner", password: "wrong " + i }, { cookie: "", csrf: "", headers: { "cf-connecting-ip": `203.0.113.${20 + i}` } })).status);
  const spoof = await B.login({ "cf-connecting-ip": "203.0.113.99", "x-forwarded-for": "203.0.113.98" });
  record("without trusted proxies a client's CF-Connecting-IP and X-Forwarded-For are ignored (the peer address is the key)", lockB.slice(0, 5).every((s) => s === 401) && lockB[5] === 429 && spoof.status === 429, `${lockB.join(",")} spoof=${spoof.status}`);
} catch (e) {
  record("test run", false, e.stack || String(e));
  // For diagnosis (console only, never the evidence file): the end of each Hub's log.
  for (const info of [infoA, infoB]) {
    try { if (info) console.error(`--- ${info.log} (tail)\n` + readFileSync(info.log, "utf8").split("\n").slice(-15).join("\n")); } catch {}
  }
} finally {
  for (const run of ["p1", "p2"]) {
    try { sandbox(["destroy", run]); } catch (e) { record(`destroy ${run}`, false, String(e)); }
  }
}

const failed = results.filter((x) => x.result === "FAIL");
console.log(`\n${results.length - failed.length} pass, ${failed.length} fail`);
if (out) writeFileSync(out, JSON.stringify({ results }, null, 2) + "\n");
process.exit(failed.length ? 1 : 0);
