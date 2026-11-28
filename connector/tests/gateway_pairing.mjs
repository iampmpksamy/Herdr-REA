// HERDR REA M08 S6: the connector's own CLI and daemon against the real S4 Hub (gateway) in an M08
// sandbox: `probe`, `pair` (the signed request made by the connector), the owner's approval
// through the step-up API, the daemon's signed polls until device.json, the Hub's device list,
// then `forget` with a signed self-revoke the Hub accepts.
//
// Since S7 the Hub serves the rea-connector.v1 link: the device core runs, and after the approval
// the daemon goes online (mutual authentication, hello.ack); the poll answers carry the Hub's
// signature (open item S6R-11). Restart, snapshot, rotation, streams and revocation against the
// real Hub are gateway/tests/m08-connector.mjs.
//
//   M08_SANDBOX_ROOT=<repo>/.tools/m08/<slice> node connector/tests/gateway_pairing.mjs <port> [out.json]
//
// Needs gateway/target/debug/herdr-rea-gateway (S4's build, used as is) and
// connector/target/debug/herdr-rea-connector. The Hub runs on sandbox device s6/hub, the
// connector on s6/c1 (its own core session rea-m08-s6-c1, file key store). Node 22.
import { execFileSync } from "node:child_process";
import { existsSync, readFileSync, readdirSync, statSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const SBX = `${ROOT}/scripts/m08-sandbox.sh`;
const BIN = `${ROOT}/connector/target/debug/herdr-rea-connector`;
const RUN = "s6", DEV = "c1";
const [port, out] = process.argv.slice(2);
if (!port) { console.error("usage: gateway_pairing.mjs <port> [out.json]"); process.exit(2); }
const PW = "correct horse battery staple";
const results = [];
// Evidence holds no key material: base64url key-shaped strings (32-byte keys) are redacted.
const redact = (s) => String(s).replace(/(?<![A-Za-z0-9_-])[A-Za-z0-9_-]{43}(?![A-Za-z0-9_-])/g, "<b64u-key>");
const record = (name, ok, detail = "") => {
  detail = redact(detail);
  results.push({ check: name, result: ok ? "PASS" : "FAIL", detail: String(detail).slice(0, 300) });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? ": " + String(detail).slice(0, 200) : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const sandbox = (args, env = {}) => execFileSync("bash", [SBX, ...args], { cwd: ROOT, env: { ...process.env, ...env }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });

const devEnv = JSON.parse(sandbox(["env", RUN, DEV, "--json"]));
const HOME = devEnv.env.HERDR_APP_HOME;
const SESSION = devEnv.env.HC_SESSION;
const HC = devEnv.hc;
const CONN = join(HOME, "connector");
const timings = [];

// One connector command as device c1, with --json: {code, ms, json}.
function connector(args) {
  const t = Date.now();
  let text = "", code = 0;
  try {
    text = execFileSync("bash", [SBX, "exec", RUN, DEV, BIN, "--home", HOME, "--session", SESSION, "--hc", HC, ...args, "--json"],
      { cwd: ROOT, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 20000 });
  } catch (e) { text = e.stdout?.toString() ?? ""; code = e.status ?? -1; }
  const ms = Date.now() - t;
  timings.push({ cmd: args[0], ms });
  let json = null;
  try { json = JSON.parse(text.trim().split("\n").pop()); } catch {}
  return { code, ms, json };
}
const readJson = (p) => { try { return JSON.parse(readFileSync(p, "utf8")); } catch { return null; } };

function owner(base) {
  const origin = new URL(base).origin;
  const c = { cookie: "", csrf: "" };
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

let info, started = new Date().toISOString(), code;
try {
  info = JSON.parse(sandbox(["hub-start", RUN, String(port)], { REA_HUB_CONNECTORS: "1", REA_HUB_NAME: "S6 Sandbox Hub" }).trim().split("\n").pop());
  sandbox(["core-start", RUN, DEV]);
  const A = owner(info.hub);
  const token = readFileSync(info.setup_token_file, "utf8").trim();
  let r = await A.call("POST", "/api/v1/setup", { token, username: "owner", password: PW }, { cookie: "", csrf: "" });
  const login = await A.call("POST", "/api/v1/auth/login", { username: "owner", password: PW }, { cookie: "", csrf: "" });
  A.cookie = (login.headers.get("set-cookie") || "").split(";")[0]; A.csrf = login.json?.csrf;
  const re = await A.call("POST", "/api/v2/auth/reauth", { password: PW });
  const on = await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true });
  const win = await A.call("POST", "/api/v2/pairing/windows");
  code = win.json?.code;
  const hub = (await A.call("GET", "/api/v2/hub")).json;
  record("owner setup, step-up, connectors on, a pairing window open (real S4 Hub)",
    r.status === 200 && login.status === 200 && re.status === 200 && on.status === 200 && win.status === 201 && /^[0-9A-Z]{5}-[0-9A-Z]{5}$/.test(code ?? "") && hub.pairing_open === true,
    `${r.status} ${login.status} ${re.status} ${on.status} ${win.status}`);

  // ---- the connector: probe, then pair ----
  let c = connector(["probe", "--hub", info.hub, "--allow-insecure-loopback"]);
  record("probe: the Hub's id, key fingerprint and protocols, compatible, pairing open",
    c.code === 0 && c.json?.ok && c.json.hub.hub_id === hub.hub_id && c.json.hub.hub_fpr === hub.hub_fpr && c.json.compatible === true && c.json.hub.pairing_open === true,
    JSON.stringify(c.json));
  c = connector(["pair", "--hub", info.hub, "--code", code.toLowerCase(), "--name", "S6 Sandbox PC", "--key-store", "file", "--allow-insecure-loopback"]);
  const pair = c.json;
  record("pair: the signed request is accepted (201): request id, key fingerprint, the daemon started",
    c.code === 0 && pair?.ok && /^pr_[0-9a-z]{26}$/.test(pair.request_id) && /^[0-9A-F]{4}(-[0-9A-F]{4}){3}$/.test(pair.fingerprint) && pair.daemon_running === true && pair.key_store === "file",
    JSON.stringify(pair));
  const pend = (await A.call("GET", "/api/v2/pairing/requests")).json?.requests?.find((x) => x.request_id === pair?.request_id);
  record("the owner's page lists it: same fingerprint, name, key store, the device core's id",
    !!pend && pend.fingerprint === pair.fingerprint && pend.name === "S6 Sandbox PC" && pend.key_store === "file" && /^[0-9a-f]{32}$/.test(pend.core_id ?? ""), JSON.stringify(pend));
  c = connector(["status"]);
  record("status while pending: pairing_pending with the fingerprint and the Hub's fpr", c.json?.state === "pairing_pending" && c.json.fingerprint === pair.fingerprint && c.json.hub?.fpr === hub.hub_fpr,
    `${c.json?.state} ${c.json?.fingerprint}`);
  const pairingFile = readJson(join(CONN, "pairing.json"));
  record("pairing.json pins the Hub key from GET /api/v2/hub", pairingFile?.hub_pubkey === hub.hub_pubkey && pairingFile.request_id === pair.request_id);

  // ---- the owner approves; the daemon's signed poll collects it ----
  r = await A.call("POST", `/api/v2/pairing/requests/${pair.request_id}/approve`, { fingerprint_confirmed: true });
  const ap = r.json;
  record("the owner approves (fingerprint confirmed, step-up)", r.status === 200 && /^dv_/.test(ap?.device_id ?? "") && /^mc_/.test(ap?.machine_id ?? ""), JSON.stringify(ap));
  const t0 = Date.now();
  let device = null;
  while (Date.now() - t0 < 15000 && !(device = readJson(join(CONN, "device.json")))) await sleep(200);
  record("the daemon's signed poll collects the approval: device.json within 15 s (polls every 3 s)",
    !!device && device.device_id === ap.device_id && device.machine_id === ap.machine_id && device.hub_id === hub.hub_id && device.hub_pubkey === hub.hub_pubkey && device.key_store === "file",
    `${Date.now() - t0} ms ${JSON.stringify(device)}`);
  record("pairing.json removed; the default policy written (remote access, view, layout_edit on; the rest off)",
    !existsSync(join(CONN, "pairing.json")) && (() => { const p = readJson(join(CONN, "policy.json")); return p?.remote_access === true && p.capabilities.view && p.capabilities.layout_edit && !p.capabilities.control && !p.capabilities.start; })());
  const keyFile = join(CONN, "device.key");
  record("the device key is in the 0600 file store, slot current only", existsSync(keyFile) && (statSync(keyFile).mode & 0o777) === 0o600 && (() => { const k = readJson(keyFile); return Object.keys(k?.slots ?? {}).join() === "current"; })());
  const devs = (await A.call("GET", "/api/v2/devices")).json;
  const d = Array.isArray(devs) ? devs.find((x) => x.device_id === ap.device_id) : null;
  record("GET /api/v2/devices lists it with the connector's key fingerprint", !!d && d.pubkey_fpr === pair.fingerprint && d.revoked === null && d.key_store === "file", JSON.stringify(d));
  // S7: the daemon dials the link and goes online.
  let st = null;
  const t1 = Date.now();
  while (Date.now() - t1 < 15000) { st = connector(["status"]).json; if (st?.state === "online") break; await sleep(500); }
  record("after approval the daemon dials the link (S7) and goes online: running, paired, its machine",
    st?.state === "online" && st.running === true && st.paired === true && st.machine_id === ap.machine_id, `${st?.state} ${JSON.stringify(st?.error)}`);
  const devOnline = ((await A.call("GET", "/api/v2/devices")).json || []).find((x) => x.device_id === ap.device_id);
  record("the Hub lists the device online", devOnline?.online === true, JSON.stringify(devOnline?.online));

  // ---- forget: stop, files, a signed self-revoke the real Hub accepts, keys ----
  c = connector(["forget"]);
  record("forget: daemon stopped, the Hub accepts the signed self-revoke (200), keys and device.json deleted",
    c.code === 0 && c.json?.ok && c.json.daemon_stopped === true && c.json.hub?.revoked === true && c.json.hub.status === 200 && c.json.keys_deleted === true &&
    !existsSync(join(CONN, "device.json")) && !existsSync(keyFile), JSON.stringify(c.json));
  const d2 = ((await A.call("GET", "/api/v2/devices")).json || []).find((x) => x.device_id === ap.device_id);
  record("the Hub shows the device revoked", !!d2 && d2.revoked !== null, JSON.stringify(d2));
  c = connector(["status"]);
  record("status after forget: local, not paired, not running", c.json?.state === "local" && c.json.paired === false && c.json.running === false, `${c.json?.state}`);

  // ---- nothing secret in the connector's files ----
  const norm = code.replace("-", "");
  const leaks = [];
  for (const f of readdirSync(CONN)) {
    const p = join(CONN, f);
    if (statSync(p).isDirectory()) continue;
    const text = readFileSync(p, "utf8");
    if (text.includes(code) || text.includes(norm) || text.includes(code.toLowerCase())) leaks.push(f);
  }
  record("the pairing code is in none of the connector's files (status, audit, log, policy)", leaks.length === 0, leaks.join(","));
  record("every connector command answered within the 15 s CLI budget", timings.every((t) => t.ms < 15000), JSON.stringify(timings));
} catch (e) {
  record("the run completed", false, e?.stack ?? e);
} finally {
  try { connector(["stop"]); } catch {}
  try { sandbox(["hub-stop", RUN]); } catch (e) { console.error(`hub-stop: ${e.stderr ?? e}`); }
  try { sandbox(["core-stop", RUN, DEV]); } catch (e) { console.error(`core-stop: ${e.stderr ?? e}`); }
}
const failed = results.filter((x) => x.result !== "PASS").length;
const summary = { suite: "S6 connector against the real S4 Hub (gateway) in the M08 sandbox", label: "newly executed", started, ended: new Date().toISOString(),
  passed: results.length - failed, failed, results, timings };
if (out) writeFileSync(out, JSON.stringify(summary, null, 1) + "\n");
console.log(`${results.length - failed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
