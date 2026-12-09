// OpTermix M10 (ADR-21): phones and tablets against a real sandbox Hub (its own vendored herdr-core
// 0.1.22), end to end over TCP and real WebSockets. The "phone" is Node crypto: an ECDSA P-256 key
// that signs every request (r || s), as Android Keystore does on a device.
//
//   M08_SANDBOX_ROOT=<repo>/.tools/m08/<root> REA_GW_BIN=<optermix-hub> node gateway/tests/m10-mobile.mjs <port> [out.json]
//
// Sandbox run "mb": device hub (the Hub and its core). Each check names the M10 gate it serves
// (docs/MILESTONE-10-PLAN.md): G2 pairing only with the owner's approval; G3 wrong code, reused
// nonce, stale ts, bad signature, no signature; G4 no cookie, bearer or token, and only listed
// routes; G5 a revoked device; G6 the Hub proves its pinned key; G7 the same lists as the web;
// G8 a live terminal (observe); G9 typing only after Take control; G11 step-up.
// The run is destroyed at the end. Evidence holds no keys, codes or passwords.
import { execFileSync } from "node:child_process";
import { createHash, createPublicKey, generateKeyPairSync, randomBytes, sign as ecSign, verify as edVerify } from "node:crypto";
import { readFileSync, writeFileSync } from "node:fs";
import { dirname, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const SBX = `${ROOT}/scripts/m08-sandbox.sh`;
const RUN = "mb";
const [port, out] = process.argv.slice(2);
if (!port || !process.env.M08_SANDBOX_ROOT) { console.error("usage: M08_SANDBOX_ROOT=<root> m10-mobile.mjs <port> [out.json]"); process.exit(2); }
const HOME = process.env.HOME ?? "";
const HUB_ENV = { REA_HUB_NAME: "M10 Mobile Hub", REA_HUB_CONNECTORS: "0", REA_HUB_MOBILE: "1" };
const results = [];
const metrics = {};
const redact = (s) => String(s).replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{43,}(?![A-Za-z0-9_-])/g, "<b64u>").split(ROOT).join("<repo>").split(HOME).join("~");
const record = (gate, name, ok, detail = "") => {
  detail = redact(typeof detail === "string" ? detail : JSON.stringify(detail));
  results.push({ gate, check: `${gate}: ${name}`, result: ok ? "PASS" : "FAIL", detail: detail.slice(0, 500) });
  console.log(`${ok ? "PASS" : "FAIL"}  ${gate}: ${name}${detail ? ": " + detail.slice(0, 240) : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (pred, ms = 5000, step = 50) => { const end = Date.now() + ms; while (Date.now() < end) { try { if (await pred()) return true; } catch {} await sleep(step); } try { return !!(await pred()); } catch { return false; } };
const PW = "m10 mobile owner passphrase";
const CROCK = "0123456789abcdefghjkmnpqrstvwxyz";
const crock = (n) => Array.from(randomBytes(n), (b) => CROCK[b & 31]).join("");
const clientId = () => "cl_" + crock(26);
const sha256 = (d) => createHash("sha256").update(d).digest();
const fpr = (raw) => sha256(raw).subarray(0, 8).toString("hex").toUpperCase().match(/.{4}/g).join("-");
const normalize = (code) => code.toUpperCase().replace(/[- ]/g, "").replace(/[IL]/g, "1").replace(/O/g, "0");
const nonce = () => randomBytes(32).toString("base64url");
const code = (r) => r.json?.error?.code ?? "";

function sandbox(args, env = {}) {
  return execFileSync("bash", [SBX, ...args], { cwd: ROOT, env: { ...process.env, ...env }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 60000 });
}

// ---- the phone: a P-256 key and the exact signed strings of rea-mobile.v1 ---------------------------
function phone(name, form, model) {
  const { privateKey, publicKey } = generateKeyPairSync("ec", { namedCurve: "prime256v1" });
  const jwk = publicKey.export({ format: "jwk" });
  const raw = Buffer.concat([Buffer.from([4]), Buffer.from(jwk.x, "base64url"), Buffer.from(jwk.y, "base64url")]);
  const p = { name, form, model, raw, pub: raw.toString("base64url"), fingerprint: fpr(raw), device: null };
  p.sign = (msg) => ecSign("sha256", Buffer.from(msg, "utf8"), { key: privateKey, dsaEncoding: "ieee-p1363" }).toString("base64url");
  /** The Authorization value for one request (ts and nonce may be forced for the refusal checks). */
  p.auth = (hubId, method, target, body = "", { ts = Date.now(), n = nonce(), device = p.device } = {}) => {
    const msg = ["rea-mobile-req.v1", hubId, device, method, target, sha256(Buffer.from(body, "utf8")).toString("hex"), String(ts), n].join("\n");
    return `Rea-Mobile v=1,device=${device},ts=${ts},nonce=${n},sig=${p.sign(msg)}`;
  };
  return p;
}
const edOk = (pubB64u, msg, sig) => { try { return edVerify(null, Buffer.from(msg, "utf8"), createPublicKey({ key: { kty: "OKP", crv: "Ed25519", x: pubB64u }, format: "jwk" }), Buffer.from(sig, "base64url")); } catch { return false; } };

// ---- HTTP: the owner's browser, and raw requests for the phone ----------------------------------------
function owner(base) {
  const origin = new URL(base).origin;
  const c = { base, origin, cookie: "", csrf: "" };
  c.call = async (method, path, body, { cookie = c.cookie, csrf = c.csrf } = {}) => {
    const h = { origin };
    if (body !== undefined) h["content-type"] = "application/json";
    if (cookie) h.cookie = cookie;
    if (csrf) h["x-csrf-token"] = csrf;
    const r = await fetch(base + path, { method, headers: h, body: body === undefined ? undefined : JSON.stringify(body) });
    let json = null;
    try { json = await r.json(); } catch {}
    return { status: r.status, json, headers: r.headers };
  };
  return c;
}
async function raw(base, method, path, { headers = {}, body } = {}) {
  const h = { ...headers };
  if (body !== undefined) h["content-type"] = "application/json";
  const r = await fetch(base + path, { method, headers: h, body });
  let json = null;
  try { json = await r.json(); } catch {}
  return { status: r.status, json, headers: r.headers };
}

function socket(base, path, protocol, headers) {
  const sock = new WebSocket(base.replace(/^http/, "ws") + path, { protocols: [protocol], headers });
  sock.binaryType = "arraybuffer";
  const s = { sock, msgs: [], text: "", closed: null, opened: false, closedAt: null };
  const dec = new TextDecoder();
  sock.onmessage = (e) => { if (typeof e.data === "string") s.msgs.push(JSON.parse(e.data)); else s.text += dec.decode(e.data, { stream: true }); };
  sock.onclose = (e) => { s.closed = e.code; s.closedAt = Date.now(); };
  sock.onerror = () => {};
  s.open = new Promise((res) => { sock.onopen = () => { s.opened = true; res(true); }; setTimeout(() => res(false), 8000); });
  s.wait = (pred, ms = 8000) => until(() => s.msgs.some(pred), ms);
  s.sees = (text, ms = 8000) => until(() => s.text.includes(text), ms);
  s.type = (t) => sock.send(new TextEncoder().encode(t));
  s.msg = (m) => sock.send(JSON.stringify(m));
  return s;
}

let info;
const sockets = [];
try {
  info = JSON.parse(sandbox(["hub-start", RUN, String(port)], HUB_ENV).trim().split("\n").pop());
  const base = info.hub;
  const A = owner(base);
  const token = readFileSync(info.setup_token_file, "utf8").trim();
  let r = await A.call("POST", "/api/v1/setup", { token, username: "owner", password: PW });
  r = await A.call("POST", "/api/v1/auth/login", { username: "owner", password: PW });
  A.cookie = (r.headers.get("set-cookie") || "").split(";")[0]; A.csrf = r.json?.csrf;
  await A.call("POST", "/api/v2/auth/reauth", { password: PW });
  const hub = (await raw(base, "GET", "/api/v2/hub")).json;
  record("setup", "sandbox Hub up with REA_HUB_MOBILE=1; phones off until the owner turns them on; rea-mobile.v1 announced",
    !!A.csrf && hub?.mobile_enabled === false && hub.protocols.includes("rea-mobile.v1"), JSON.stringify({ mobile_enabled: hub?.mobile_enabled, protocols: hub?.protocols }));
  const P = phone("Sandbox Phone", "phone", "SM-TEST1");

  // ======================= off by default =======================
  P.device = "dv_" + crock(26);
  r = await raw(base, "POST", "/api/v2/mobile/pairing/requests", { body: "{}" });
  const offSigned = await raw(base, "GET", "/api/v2/machines", { headers: { authorization: P.auth(hub.hub_id, "GET", "/api/v2/machines") } });
  const offWindow = await A.call("POST", "/api/v2/pairing/windows");
  record("G2", "phones off: the mobile pairing route is 404, a signed request 403 mobile_disabled, no window opens",
    r.status === 404 && offSigned.status === 403 && code(offSigned) === "mobile_disabled" && offWindow.status === 409, `${r.status} ${offSigned.status} ${code(offSigned)} ${offWindow.status}`);
  r = await A.call("PUT", "/api/v2/settings/ecosystem", { mobile_enabled: true });
  const hub2 = (await raw(base, "GET", "/api/v2/hub")).json;
  record("G2", "the owner turns phones and tablets on (step-up)", r.status === 200 && r.json?.mobile_active === true && r.json?.connectors_active === false && hub2.mobile_enabled === true, JSON.stringify(r.json).slice(0, 200));

  // ======================= pairing =======================
  const w = (await A.call("POST", "/api/v2/pairing/windows")).json;
  const pairBody = (p, codeText, { ts = Date.now(), n = nonce(), sigOf } = {}) => {
    const msg = ["rea-mobile-pair.v1", hub.hub_id, sha256(normalize(codeText)).toString("hex"), n, String(ts), p.pub].join("\n");
    return JSON.stringify({ code: codeText, pubkey: p.pub, nonce: n, ts, name: p.name, form: p.form, os: "android", os_version: "14", model: p.model, app_version: "0.10.0", key_store: "android-tee", sig: (sigOf ?? p).sign(msg) });
  };
  const submit = (body, headers = {}) => raw(base, "POST", "/api/v2/mobile/pairing/requests", { body, headers });
  const wrong = await submit(pairBody(P, "00000-00000"));
  const stale = await submit(pairBody(P, w.code, { ts: Date.now() - 125000 }));
  const forged = await submit(pairBody(P, w.code, { sigOf: phone("x", "phone", "x") }));
  const browser = await submit(pairBody(P, w.code), { cookie: A.cookie });
  const withOrigin = await submit(pairBody(P, w.code), { origin: A.origin });
  record("G3", "pairing refuses a wrong code (403 bad_code), a stale ts (401), another key's signature (401), a cookie (403) and an Origin (403)",
    wrong.status === 403 && code(wrong) === "bad_code" && stale.status === 401 && code(stale) === "stale_timestamp" && forged.status === 401 && code(forged) === "bad_signature" &&
    browser.status === 403 && code(browser) === "cookie_refused" && withOrigin.status === 403 && code(withOrigin) === "origin_refused",
    [wrong, stale, forged, browser, withOrigin].map((x) => `${x.status} ${code(x)}`).join(", "));
  const first = pairBody(P, w.code);
  const created = await submit(first);
  const again = await submit(first);
  record("G2", "a signed pairing request is taken once: 201 with the key's fingerprint and the Hub's key; the same body again is 409 nonce_seen",
    created.status === 201 && created.json.fingerprint === P.fingerprint && created.json.hub_id === hub.hub_id && created.json.hub_pubkey === hub.hub_pubkey && again.status === 409 && code(again) === "nonce_seen",
    `${created.status} ${created.json?.fingerprint === P.fingerprint} ${again.status} ${code(again)}`);
  const reqId = created.json.request_id;
  const pend = (await A.call("GET", "/api/v2/pairing/requests")).json?.requests?.[0];
  record("G2", "the owner sees a phone: kind mobile, form, model, Android version, key store and the same fingerprint",
    pend?.kind === "mobile" && pend.form === "phone" && pend.model === "SM-TEST1" && pend.os === "android" && pend.os_version === "14" && pend.key_store === "android-tee" && pend.fingerprint === P.fingerprint, JSON.stringify(pend).slice(0, 300));
  const poll = (p, { ts = Date.now() } = {}) => raw(base, "POST", `/api/v2/mobile/pairing/requests/${reqId}/poll`, { body: JSON.stringify({ ts, sig: p.sign(["rea-mobile-pair-poll.v1", hub.hub_id, reqId, String(ts)].join("\n")) }) });
  const p1 = await poll(P);
  const unpaired = await raw(base, "GET", "/api/v2/machines", { headers: { authorization: P.auth(hub.hub_id, "GET", "/api/v2/machines") } });
  record("G2", "before approval the poll says pending and the key opens nothing (401 unknown_device)", p1.status === 200 && p1.json.state === "pending" && unpaired.status === 401 && code(unpaired) === "unknown_device", `${p1.json?.state} ${unpaired.status} ${code(unpaired)}`);
  const noStep = await A.call("POST", `/api/v2/pairing/requests/${reqId}/approve`, { fingerprint_confirmed: false });
  const ap = await A.call("POST", `/api/v2/pairing/requests/${reqId}/approve`, { fingerprint_confirmed: true });
  await sleep(1100);
  const p2 = await poll(P);
  const approvedMsg = ["rea-mobile-pair-approved.v1", hub.hub_id, reqId, P.pub, p2.json?.device_id].join("\n");
  record("G2", "approval needs the fingerprint confirmed; then the poll is approved, signed by the Hub's Ed25519 key, with scope mobile and no machine",
    noStep.status === 422 && ap.status === 200 && !("machine_id" in ap.json) && p2.status === 200 && p2.json.state === "approved" && p2.json.device_id === ap.json.device_id &&
    JSON.stringify(p2.json.scopes) === '["mobile"]' && edOk(hub.hub_pubkey, approvedMsg, p2.json.hub_sig), `${noStep.status} ${ap.status} ${p2.json?.state} sig ${edOk(hub.hub_pubkey, approvedMsg, p2.json?.hub_sig)}`);
  P.device = p2.json.device_id;
  const sig = (method, target, body, o) => ({ authorization: P.auth(hub.hub_id, method, target, body, o) });

  // ======================= signed requests =======================
  const mine = await raw(base, "GET", "/api/v2/machines", { headers: sig("GET", "/api/v2/machines") });
  const theirs = await A.call("GET", "/api/v2/machines");
  const ids = (v) => JSON.stringify((v ?? []).map((m) => [m.machine_id, m.core_id, m.state]).sort());
  await until(async () => (await A.call("GET", "/api/v2/machines")).json?.length >= 1, 10000, 200);
  const mine2 = await raw(base, "GET", "/api/v2/machines", { headers: sig("GET", "/api/v2/machines") });
  const theirs2 = await A.call("GET", "/api/v2/machines");
  record("G7", "a signed GET /machines answers what the owner's browser gets", mine.status === 200 && theirs.status === 200 && mine2.json.length >= 1 && ids(mine2.json) === ids(theirs2.json), `${mine2.json?.length} machine(s)`);
  const setCookie = [mine, mine2].some((x) => x.headers.get("set-cookie"));
  const bare = await raw(base, "GET", "/api/v2/machines");
  const bearer = await raw(base, "GET", "/api/v2/machines", { headers: { authorization: "Bearer " + P.device } });
  const mixed = await raw(base, "GET", "/api/v2/machines", { headers: { ...sig("GET", "/api/v2/machines"), cookie: A.cookie } });
  const origin = await raw(base, "GET", "/api/v2/machines", { headers: { ...sig("GET", "/api/v2/machines"), origin: A.origin } });
  record("G4", "no cookie is ever set for a phone; no credential is 401, a bearer 401, a signature beside the owner's cookie 403, with an Origin 403",
    !setCookie && bare.status === 401 && bearer.status === 401 && code(bearer) === "device_credential_refused" && mixed.status === 403 && code(mixed) === "cookie_refused" && origin.status === 403 && code(origin) === "origin_refused",
    [bare, bearer, mixed, origin].map((x) => `${x.status} ${code(x)}`).join(", "));
  const once = sig("GET", "/api/v2/terminals");
  const ok1 = await raw(base, "GET", "/api/v2/terminals", { headers: once });
  const replay = await raw(base, "GET", "/api/v2/terminals", { headers: once });
  const moved = await raw(base, "GET", "/api/v2/agents", { headers: sig("GET", "/api/v2/terminals") });
  const query = await raw(base, "GET", "/api/v2/terminals?machine=x", { headers: sig("GET", "/api/v2/terminals") });
  const old = await raw(base, "GET", "/api/v2/terminals", { headers: sig("GET", "/api/v2/terminals", "", { ts: Date.now() - 125000 }) });
  const other = phone("x", "phone", "x"); other.device = P.device;
  const foreign = await raw(base, "GET", "/api/v2/terminals", { headers: { authorization: other.auth(hub.hub_id, "GET", "/api/v2/terminals") } });
  const v1 = await raw(base, "GET", "/api/v1/machines", { headers: sig("GET", "/api/v1/machines") });
  record("G3", "a request is taken once (409 nonce_seen); signed for another route or query 401; a stale clock 401 with the Hub's time; another key 401; /api/v1 never",
    ok1.status === 200 && replay.status === 409 && code(replay) === "nonce_seen" && code(moved) === "bad_signature" && code(query) === "bad_signature" && old.status === 401 && code(old) === "stale_timestamp" &&
    Math.abs(old.json.server_time_ms - Date.now()) < 5000 && foreign.status === 401 && code(foreign) === "bad_signature" && v1.status === 401 && code(v1) === "device_credential_refused",
    [replay, moved, query, old, foreign, v1].map((x) => `${x.status} ${code(x)}`).join(", "));
  const closed = [
    ["POST", "/api/v2/pairing/windows", ""], ["PUT", "/api/v2/settings/ecosystem", '{"mobile_enabled":false}'], ["GET", "/api/v2/devices", ""], ["POST", `/api/v2/devices/${P.device}/revoke`, ""],
    ["GET", "/api/v2/pairing/requests", ""], ["POST", `/api/v2/pairing/requests/${reqId}/approve`, '{"fingerprint_confirmed":true}'], ["POST", "/api/v2/auth/reauth", `{"password":"x"}`],
    ["PATCH", "/api/v2/prefs", "{}"], ["POST", "/api/v2/machines", "{}"], ["GET", "/api/v2/settings/ecosystem", ""], ["GET", "/api/v2/sync/status", ""],
    // S9: a phone may mark a Needs You item seen, never answer it (Approve/Deny) or pin a terminal.
    ["POST", `/api/v2/inbox/ib${"0".repeat(32)}/answer`, '{"action":"approve"}'], ["POST", "/api/v2/terminals/x/t1/pin", '{"pinned":true}'],
  ];
  const refusals = [];
  for (const [m, path, body] of closed) {
    const x = await raw(base, m, path, { headers: sig(m, path, body), body: body || undefined });
    refusals.push(`${m} ${path.replace(/dv_\w+|pr_\w+/, "<id>")} ${x.status} ${code(x)}`);
  }
  const seenPath = `/api/v2/inbox/ib${"0".repeat(32)}/seen`;
  const markSeen = await raw(base, "POST", seenPath, { headers: { ...sig("POST", seenPath, "{}"), "content-type": "application/json" }, body: "{}" });
  record("G12", "Mark seen is open to a phone: an item that does not exist answers 404 not_found (not 403)", markSeen.status === 404 && code(markSeen) === "not_found", `${markSeen.status} ${code(markSeen)}`);
  const still = (await raw(base, "GET", "/api/v2/hub")).json;
  record("G4", `${closed.length} routes that are not on the list answer 403 mobile_not_allowed and change nothing (phones are still on)`,
    refusals.every((x) => x.endsWith("403 mobile_not_allowed")) && still.mobile_enabled === true, refusals.filter((x) => !x.endsWith("403 mobile_not_allowed")).join("; ") || "all 403 mobile_not_allowed");

  // ======================= the Hub proves its key =======================
  const hn = nonce();
  const helloBody = JSON.stringify({ nonce: hn });
  const hello = await raw(base, "POST", "/api/v2/mobile/hello", { headers: sig("POST", "/api/v2/mobile/hello", helloBody), body: helloBody });
  const helloMsg = (n) => ["rea-mobile-hello.v1", hub.hub_id, P.device, n, String(hello.json?.ts)].join("\n");
  const tampered = await raw(base, "POST", "/api/v2/mobile/hello", { headers: sig("POST", "/api/v2/mobile/hello", helloBody), body: JSON.stringify({ nonce: nonce() }) });
  record("G6", "hello: the Hub signs the phone's fresh nonce with the key pinned at pairing (a recorded answer does not verify); the body is part of the signature",
    hello.status === 200 && hello.json.hub_id === hub.hub_id && hello.json.device_name === "Sandbox Phone" && edOk(created.json.hub_pubkey, helloMsg(hn), hello.json.hub_sig) && !edOk(created.json.hub_pubkey, helloMsg(nonce()), hello.json.hub_sig) &&
    tampered.status === 401 && code(tampered) === "bad_signature", `${hello.status} ${tampered.status} ${code(tampered)}`);

  // ======================= step-up from the phone =======================
  const pwBad = JSON.stringify({ password: "not the owner's passphrase" });
  const pwOk = JSON.stringify({ password: PW });
  const badPw = await raw(base, "POST", "/api/v2/mobile/reauth", { headers: sig("POST", "/api/v2/mobile/reauth", pwBad), body: pwBad });
  const goodPw = await raw(base, "POST", "/api/v2/mobile/reauth", { headers: sig("POST", "/api/v2/mobile/reauth", pwOk), body: pwOk });
  record("G11", "step-up from the phone: a wrong password is 401, the right one gives 10 minutes", badPw.status === 401 && code(badPw) === "bad_credentials" && goodPw.status === 200 && Math.abs(goodPw.json.reauth_until - (Date.now() + 600000)) < 5000, `${badPw.status} ${goodPw.status}`);

  // ======================= the two sockets =======================
  const ws = (path, protocol, headers) => { const s = socket(base, path, protocol, headers); sockets.push(s); return s; };
  const noSig = ws("/api/v2/events", "rea-sync.v1", {});
  const sigOrigin = ws("/api/v2/events", "rea-sync.v1", { ...sig("GET", "/api/v2/events"), origin: A.origin });
  const forOther = ws("/api/v2/events", "rea-sync.v1", sig("GET", "/api/v2/terminals"));
  const usedOnce = sig("GET", "/api/v2/events");
  const E = ws("/api/v2/events", "rea-sync.v1", usedOnce);
  await Promise.all([noSig.open, sigOrigin.open, forOther.open, E.open]);
  const reused = ws("/api/v2/events", "rea-sync.v1", usedOnce);
  await reused.open;
  record("G3", "the events socket opens only for a fresh signed upgrade: unsigned, with an Origin, signed for another route, and a replayed upgrade are refused",
    E.opened && !noSig.opened && !sigOrigin.opened && !forOther.opened && !reused.opened, `signed ${E.opened}; unsigned ${noSig.opened}, origin ${sigOrigin.opened}, other route ${forOther.opened}, replay ${reused.opened}`);
  // The owner opens a pairing window: the phone's stream must not show it (nor other devices).
  const wHidden = await A.call("POST", "/api/v2/pairing/windows");
  E.msg({ type: "subscribe", since: null, topics: [] });
  await E.wait((m) => m.type === "snapshot");
  const snap = E.msgs.find((m) => m.type === "snapshot");
  const me = snap?.devices?.find((d) => d.device_id === P.device);
  record("G7", "rea-sync.v1 for a phone: a snapshot with the Hub's machines and this phone as a mobile device, online",
    !!snap && snap.machines.length >= 1 && me?.kind === "mobile" && me.form === "phone" && me.model === "SM-TEST1" && me.online === true && me.machine_id == null, JSON.stringify(me ?? {}).slice(0, 240));
  const ownerPending = (await A.call("GET", "/api/v2/pairing/requests")).json;
  await A.call("DELETE", "/api/v2/pairing/windows/current");
  await A.call("PATCH", `/api/v2/devices/${P.device}`, { name: "Sandbox Phone", base_rev: me?.rev });
  await sleep(700);
  const hiddenEvents = E.msgs.filter((m) => m.type === "event" && (m.topic === "devices" || m.topic === "pairing"));
  record("G4", "the phone's event stream (all topics asked) carries no pairing state and no device but itself, in the snapshot and afterwards",
    wHidden.status === 201 && ownerPending?.window?.open === true && snap.devices.length === 1 && snap.pairing?.window == null && snap.pairing?.requests?.length === 0 && hiddenEvents.length === 0,
    `owner sees a window: ${ownerPending?.window?.open}; phone snapshot devices ${snap?.devices?.length}, window ${JSON.stringify(snap?.pairing?.window ?? null)}; devices/pairing events ${hiddenEvents.length}`);

  // A terminal the owner starts on the Hub's core; the phone observes it.
  const MID = theirs2.json.find((m) => m.role === "hub-container")?.machine_id;
  const coreId = theirs2.json.find((m) => m.role === "hub-container")?.core_id;
  r = await A.call("POST", "/api/v1/terminals", { kind: "shell", cwd: info.workspace, name: "m10term" });
  const addr = r.json?.address;
  await E.wait((m) => m.type === "event" && m.topic === "terminals" && m.key === `${coreId}/${addr}`, 5000);
  const listed = await raw(base, "GET", "/api/v2/terminals", { headers: sig("GET", "/api/v2/terminals") });
  record("G7", "a terminal the owner starts reaches the phone's event stream and its signed terminal list", !!addr && E.msgs.some((m) => m.type === "event" && m.topic === "terminals" && m.key === `${coreId}/${addr}`) && listed.json?.some((t) => t.address === addr && t.core_id === coreId), `${coreId?.slice(0, 8)}/${addr}`);
  const attachPath = (q) => `/api/v2/attach/${coreId}/${addr}?${new URLSearchParams(q)}`;
  const ownerPath = attachPath({ cols: 80, rows: 24, mode: "take", fit: "keep", client_id: clientId() });
  const O = ws(ownerPath, "rea-terminal.v2", { origin: A.origin, cookie: A.cookie });
  const phoneClient = clientId();
  const phonePath = attachPath({ cols: 80, rows: 24, mode: "observe", fit: "keep", client_id: phoneClient });
  const T = ws(phonePath, "rea-terminal.v2", sig("GET", phonePath));
  await Promise.all([O.open, T.open]);
  await T.wait((m) => m.type === "hello");
  O.type("echo M10-$((6*7))-seen\r");
  const seen = await T.sees("M10-42-seen");
  record("G8", "a phone's signed terminal socket shows the live output of a terminal the owner types into (observe)", O.opened && T.opened && seen && T.msgs.find((m) => m.type === "hello")?.mode === "observe", `hello ${JSON.stringify(T.msgs.find((m) => m.type === "hello") ?? {}).slice(0, 160)}`);
  T.type("echo M10-$((5*5))-observer\r");
  await sleep(1200);
  const leaked = O.text.includes("M10-25-observer") || T.text.includes("M10-25-observer");
  T.msg({ type: "take" });
  const took = await T.wait((m) => m.type === "control" && m.mode === "control", 8000);
  T.type("echo M10-$((7*7))-phone\r");
  const typed = await O.sees("M10-49-phone");
  const view = (await A.call("GET", `/api/v2/terminals/${coreId}/${addr}`)).json;
  record("G9", "typing from the phone reaches the terminal only after Take control; the lease then names the phone",
    !leaked && took && typed && view?.lease?.holder?.label === "Sandbox Phone · phone" && view.lease.holder.you === false, `observer input ${leaked ? "LEAKED" : "dropped"}; took ${took}; holder ${JSON.stringify(view?.lease?.holder ?? null)}`);
  T.msg({ type: "release" });
  const released = await until(async () => (await A.call("GET", `/api/v2/terminals/${coreId}/${addr}`)).json?.lease?.holder === null, 5000, 100);
  record("G9", "Release gives control back (no holder)", released);

  // ======================= a restart keeps the device, the toggle and the nonces =======================
  const before = sig("GET", "/api/v2/inbox");
  const b1 = await raw(base, "GET", "/api/v2/inbox", { headers: before });
  for (const s of sockets) { try { s.sock.close(); } catch {} }
  sandbox(["hub-restart", RUN], HUB_ENV);
  await until(async () => (await fetch(base + "/api/v1/health")).status === 200, 15000, 100);
  const b2 = await raw(base, "GET", "/api/v2/inbox", { headers: before });
  const b3 = await raw(base, "GET", "/api/v2/inbox", { headers: sig("GET", "/api/v2/inbox") });
  const hub3 = (await raw(base, "GET", "/api/v2/hub")).json;
  record("G3", "after a Hub restart a request recorded before it is still refused (409 nonce_seen); the device and the owner's toggle are kept",
    b1.status === 200 && b2.status === 409 && code(b2) === "nonce_seen" && b3.status === 200 && hub3.mobile_enabled === true && hub3.hub_id === hub.hub_id, `${b1.status} ${b2.status} ${code(b2)} ${b3.status}`);
  r = await A.call("POST", "/api/v1/auth/login", { username: "owner", password: PW }, { cookie: "", csrf: "" });
  A.cookie = (r.headers.get("set-cookie") || "").split(";")[0]; A.csrf = r.json?.csrf;
  await A.call("POST", "/api/v2/auth/reauth", { password: PW });

  // ======================= revocation =======================
  // The phone holds control of the terminal when the owner revokes it (a lost phone).
  const E2 = ws("/api/v2/events", "rea-sync.v1", sig("GET", "/api/v2/events"));
  const takePath = attachPath({ cols: 80, rows: 24, mode: "take", fit: "keep", client_id: clientId() });
  const T2 = ws(takePath, "rea-terminal.v2", sig("GET", takePath));
  const watchPath = attachPath({ cols: 80, rows: 24, mode: "observe", fit: "keep", client_id: clientId() });
  const O2 = ws(watchPath, "rea-terminal.v2", { origin: A.origin, cookie: A.cookie });
  await Promise.all([E2.open, T2.open, O2.open]);
  await T2.wait((m) => (m.type === "hello" || m.type === "control") && m.mode === "control", 8000);
  T2.type("echo M10-$((9*9))-before\r");
  const beforeRevoke = await O2.sees("M10-81-before");
  const devs = (await A.call("GET", "/api/v2/devices")).json;
  const row = devs?.find((d) => d.device_id === P.device);
  const t0 = Date.now();
  const rv = await A.call("POST", `/api/v2/devices/${P.device}/revoke`);
  // Whatever the phone still sends after the revocation is taken by nobody.
  for (let i = 0; i < 5; i++) { try { T2.type("echo M10-$((8*8))-revoked\r"); } catch {} await sleep(20); }
  const after = await raw(base, "GET", "/api/v2/machines", { headers: sig("GET", "/api/v2/machines") });
  await until(() => E2.closed !== null && T2.closed !== null, 35000, 50);
  metrics.revoked_sockets_closed_ms = Math.max(E2.closedAt ?? Infinity, T2.closedAt ?? Infinity) - t0;
  await sleep(1500);
  const typedAfter = O2.text.includes("M10-64-revoked");
  record("G5", "the owner's device list shows the phone; revoking it while it holds control: its next request is 403 revoked, its sockets close (4401) within 2 s, and nothing it types afterwards reaches the terminal",
    E2.opened && T2.opened && beforeRevoke && row?.kind === "mobile" && rv.status === 200 && rv.json.revoked === true && after.status === 403 && code(after) === "revoked" && E2.closed === 4401 && T2.closed === 4401 &&
    metrics.revoked_sockets_closed_ms <= 2000 && !typedAfter,
    `typed before: ${beforeRevoke}; request ${after.status} ${code(after)}; events ${E2.closed}, terminal ${T2.closed} after ${metrics.revoked_sockets_closed_ms} ms; typed after revoke: ${typedAfter ? "REACHED THE TERMINAL" : "dropped"}`);
  const freed = await until(async () => (await A.call("GET", `/api/v2/terminals/${coreId}/${addr}`)).json?.lease?.holder === null, 35000, 200);
  record("G5", "the revoked phone's lease is released (no holder) once its socket is gone", freed);

  // ======================= Forget this Hub =======================
  const Q = phone("Sandbox Tablet", "tablet", "SM-TEST2");
  const w2 = (await A.call("POST", "/api/v2/pairing/windows")).json;
  const c2 = await submit(pairBody(Q, w2.code));
  const a2 = await A.call("POST", `/api/v2/pairing/requests/${c2.json.request_id}/approve`, { fingerprint_confirmed: true, name: "Kitchen tablet" });
  Q.device = a2.json?.device_id;
  const q1 = await raw(base, "GET", "/api/v2/machines", { headers: { authorization: Q.auth(hub.hub_id, "GET", "/api/v2/machines") } });
  const revokeBody = (signer, ts = Date.now()) => JSON.stringify({ device_id: Q.device, ts, sig: signer.sign(["rea-mobile-self-revoke.v1", hub.hub_id, Q.device, String(ts)].join("\n")) });
  const notMine = await raw(base, "POST", "/api/v2/mobile/self/revoke", { body: revokeBody(P) });
  const forget = await raw(base, "POST", "/api/v2/mobile/self/revoke", { body: revokeBody(Q) });
  const q2 = await raw(base, "GET", "/api/v2/machines", { headers: { authorization: Q.auth(hub.hub_id, "GET", "/api/v2/machines") } });
  record("G5", "a second device (a tablet) pairs and works; Forget this Hub is a signed self-revoke that only its own key can make",
    c2.status === 201 && a2.status === 200 && q1.status === 200 && notMine.status === 401 && forget.status === 200 && forget.json.revoked === true && q2.status === 403 && code(q2) === "revoked",
    `${c2.status} ${a2.status} ${q1.status}; other key ${notMine.status}; forget ${forget.status}; then ${q2.status} ${code(q2)}`);

  // ======================= what is stored and audited =======================
  const dump = execFileSync("python3", ["-I", "-c", `import sqlite3,sys,json
c = sqlite3.connect("file:" + sys.argv[1] + "?mode=ro", uri=True)
print(json.dumps({
  "version": c.execute("PRAGMA user_version").fetchone()[0],
  "mobile": [list(r) for r in c.execute("SELECT form, alg, length(pubkey), key_store, scopes, revoked_reason FROM mobile_devices ORDER BY created")],
  "desktop_devices": c.execute("SELECT COUNT(*) FROM devices").fetchone()[0],
  "machines_owned": c.execute("SELECT COUNT(*) FROM machines WHERE owner_device IS NOT NULL").fetchone()[0],
  "sessions": c.execute("SELECT COUNT(*) FROM sessions").fetchone()[0],
  "audit": [list(r) for r in c.execute("SELECT event, actor, detail FROM audit WHERE event IN ('mobile_enabled','pairing_requested','pairing_approved','device_revoked','reauth','reauth_failed','mobile_bad_signature')")],
  "dump": "\\n".join(c.iterdump()),
}))`, `${info.data}/gateway.db`], { encoding: "utf8", maxBuffer: 64 << 20 });
  const db = JSON.parse(dump);
  const ev = (name, pred = () => true) => db.audit.some(([e, actor, detail]) => e === name && pred(actor, detail));
  const logText = readFileSync(info.log, "utf8");
  const secrets = [PW, w.code, normalize(w.code), w2.code, normalize(w2.code)];
  record("G4", "gateway.db: schema 3; two mobile devices (p256, 65-byte public keys, scope mobile), no desktop device, no machine, no session for a phone",
    db.version === 3 && db.mobile.length === 2 && db.mobile.every(([, alg, len, ks, scopes]) => alg === "p256" && len === 65 && ks === "android-tee" && scopes === '["mobile"]') &&
    db.mobile[0][5] === "owner" && db.mobile[1][5] === "self" && db.desktop_devices === 0 && db.machines_owned === 0 && db.sessions === 2, JSON.stringify({ ...db, dump: undefined, audit: undefined }));
  record("G4", "audit: the toggle, both requests and approvals (mobile), both revocations, the phone's step-up as device:<id>, the bad signatures; no password or pairing code in the database or the Hub log",
    ev("mobile_enabled", (a, d) => d === "on") && ev("pairing_requested", (a, d) => d.endsWith(" mobile")) && ev("pairing_approved", (a, d) => d.endsWith(" mobile")) &&
    ev("device_revoked", (a, d) => d.includes("owner mobile")) && ev("device_revoked", (a, d) => a.startsWith("device:dv_") && d.includes("self mobile")) && ev("reauth", (a) => a.startsWith("device:dv_")) &&
    ev("reauth_failed", (a) => a.startsWith("device:dv_")) && ev("mobile_bad_signature") && secrets.every((s) => !db.dump.includes(s) && !logText.includes(s)), `${db.audit.length} audit rows`);
} catch (e) {
  record("run", "test run", false, e.stack || String(e));
  try { if (info) console.error(`--- ${info.log} (tail)\n` + readFileSync(info.log, "utf8").split("\n").slice(-25).join("\n")); } catch {}
} finally {
  for (const s of sockets) { try { s.sock.close(); } catch {} }
  try { sandbox(["destroy", RUN]); } catch (e) { record("run", `destroy ${RUN}`, false, String(e)); }
}

const failed = results.filter((x) => x.result === "FAIL");
console.log(`\n${results.length - failed.length} pass, ${failed.length} fail`);
console.log(JSON.stringify(metrics));
if (out) writeFileSync(out, JSON.stringify({ results, metrics }, null, 2) + "\n");
process.exit(failed.length ? 1 : 0);
