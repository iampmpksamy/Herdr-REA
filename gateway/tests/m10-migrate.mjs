// OpTermix M10: database migration v2 → v3 with the real binaries (gate 15): a 0.9.x Hub with an
// owner, a session, desktop connections on and a paired desktop becomes a 0.10 Hub.
//   node gateway/tests/m10-migrate.mjs <port> <optermix-hub-0.9.x> <optermix-hub-new> <work-dir> [out.json]
//
// 1. The 0.9.x Hub creates a schema-2 database: owner, session, a paired desktop (Ed25519, Node crypto).
// 2. The new Hub opens it: a verified 0600 backup `gateway-v2-<UTC>.db` with its SHA-256 first, then
//    schema 3. The Hub id and key, the session, the password, the desktop device and its machine are
//    unchanged; phones and tablets are off; nothing mobile exists.
// 3. 0.9.x refuses the migrated database (a newer schema).
// 4. Rollback: the backup (with hub.key) restored into a fresh folder runs under 0.9.x with the same
//    Hub identity and device.
// No core is involved (REA_GW_HC points nowhere); everything listens on 127.0.0.1 and lives in <work-dir>.
import { spawn, execFileSync } from "node:child_process";
import { createHash, createPrivateKey, createPublicKey, randomBytes, sign as edSign } from "node:crypto";
import { copyFileSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync } from "node:fs";
import { resolve } from "node:path";

const [port, oldBin, newBin, workArg, out] = process.argv.slice(2);
if (!port || !oldBin || !newBin || !workArg) { console.error("usage: m10-migrate.mjs <port> <old-bin> <new-bin> <work-dir> [out.json]"); process.exit(2); }
const work = resolve(workArg);
const base = `http://127.0.0.1:${port}`;
const results = [];
const record = (name, ok, detail = "") => {
  // Evidence names no folder of this host and carries no terminal colour codes.
  detail = String(detail).split(work).join("<work>").split(process.env.HOME ?? "\0").join("~").replace(/\x1b\[[0-9;]*m/g, "");
  results.push({ check: name, result: ok ? "PASS" : "FAIL", detail: String(detail).slice(0, 300) });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? ": " + String(detail).slice(0, 220) : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const sha = (p) => createHash("sha256").update(readFileSync(p)).digest("hex");
const sha256 = (d) => createHash("sha256").update(d).digest();
const PW = "m10 migrate owner passphrase";

function env(data) {
  return { PATH: "/usr/bin:/bin", HOME: work, REA_GW_BIND: `127.0.0.1:${port}`, REA_GW_DATA: data, REA_GW_HC: `${work}/no-core/hc`, REA_GW_CORE_SESSION: "rea-m10-mig",
           REA_GW_COOKIE_SECURE: "0", REA_GW_LOG: "info", REA_HUB_CONNECTORS: "1", REA_HUB_MOBILE: "1", REA_HUB_NAME: "M10 Migrate Hub" };
}
async function start(bin, data) {
  const p = spawn(bin, [], { env: env(data), stdio: ["ignore", "pipe", "pipe"] });
  const chunks = [];
  p.stdout.on("data", (d) => chunks.push(d)); p.stderr.on("data", (d) => chunks.push(d));
  let exited = null;
  p.on("exit", (c) => (exited = c ?? -1));
  for (let i = 0; i < 100 && exited === null; i++) {
    try { if ((await fetch(base + "/api/v1/health")).status === 200) break; } catch {}
    await sleep(100);
  }
  return { p, text: () => Buffer.concat(chunks).toString(), exited: () => exited };
}
async function stop(g) {
  if (g.exited() !== null) return;
  g.p.kill("SIGTERM");
  for (let i = 0; i < 80 && g.exited() === null; i++) await sleep(50);
}
const sqlite = (file, sql) => JSON.parse(execFileSync("python3", ["-I", "-c", "import sqlite3,sys,json\nc=sqlite3.connect('file:'+sys.argv[1]+'?mode=ro',uri=True)\nprint(json.dumps([list(r) for r in c.execute(sys.argv[2])]))", file, sql], { encoding: "utf8" }));
const digest = (file) => JSON.stringify({
  hub: sqlite(file, "SELECT hub_id, name, hex(pubkey), connectors_enabled FROM hub"),
  owner: sqlite(file, "SELECT username, hash FROM owner"),
  sessions: sqlite(file, "SELECT id, revoked FROM sessions ORDER BY id"),
  devices: sqlite(file, "SELECT id, kind, name, hex(pubkey), key_store, scopes, expires, revoked, rev FROM devices ORDER BY id"),
  machines: sqlite(file, "SELECT id, role, route, owner_device, core_id FROM machines ORDER BY id"),
  requests: sqlite(file, "SELECT id, state, device_id, machine_id FROM pairing_requests ORDER BY id"),
});
async function call(method, path, body, { cookie = "", csrf = "" } = {}) {
  const h = { origin: base };
  if (body !== undefined) h["content-type"] = "application/json";
  if (cookie) h.cookie = cookie;
  if (csrf) h["x-csrf-token"] = csrf;
  const r = await fetch(base + path, { method, headers: h, body: body === undefined ? undefined : JSON.stringify(body) });
  let json = null;
  try { json = await r.json(); } catch {}
  return { status: r.status, json, headers: r.headers };
}

rmSync(work, { recursive: true, force: true });
mkdirSync(work, { recursive: true });
const data = `${work}/data`;
let g;
try {
  // 1. A 0.9.x Hub with an owner, a session and a paired desktop.
  g = await start(oldBin, data);
  const token = readFileSync(`${data}/setup-token`, "utf8").trim();
  let r = await call("POST", "/api/v1/setup", { token, username: "owner", password: PW });
  const login = await call("POST", "/api/v1/auth/login", { username: "owner", password: PW });
  const A = { cookie: (login.headers.get("set-cookie") || "").split(";")[0], csrf: login.json?.csrf };
  await call("POST", "/api/v2/auth/reauth", { password: PW }, A);
  await call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true }, A);
  const hub = (await call("GET", "/api/v2/hub")).json;
  const w = (await call("POST", "/api/v2/pairing/windows", undefined, A)).json;
  const seed = randomBytes(32);
  const key = createPrivateKey({ key: Buffer.concat([Buffer.from("302e020100300506032b657004220420", "hex"), seed]), format: "der", type: "pkcs8" });
  const pub = createPublicKey(key).export({ format: "jwk" }).x;
  const normalized = w.code.toUpperCase().replace(/[- ]/g, "");
  const n = randomBytes(32).toString("base64url"), ts = Date.now();
  const sig = edSign(null, Buffer.from(["rea-pair.v1", hub.hub_id, sha256(normalized).toString("hex"), n, String(ts), pub].join("\n")), key).toString("base64url");
  const req = await fetch(base + "/api/v2/pairing/requests", { method: "POST", headers: { "content-type": "application/json" }, body: JSON.stringify({
    code: w.code, pubkey: pub, nonce: n, ts, name: "Old Desktop", kind: "desktop", os: "linux", arch: "x86_64", app_version: "0.9.1", connector_version: "0.9.1",
    key_store: "secret-service", core: { id: randomBytes(16).toString("hex"), name: "old", version: "0.1.22" }, sig }) });
  const reqJson = await req.json();
  const ap = await call("POST", `/api/v2/pairing/requests/${reqJson.request_id}/approve`, { fingerprint_confirmed: true }, A);
  const devs1 = (await call("GET", "/api/v2/devices", undefined, A)).json;
  await stop(g);
  const v2 = sqlite(`${data}/gateway.db`, "PRAGMA user_version")[0][0];
  const before = digest(`${data}/gateway.db`);
  const keySha = sha(`${data}/hub.key`);
  record("the 0.9.x Hub made a schema-2 database: owner, session, desktop connections on, one paired desktop with its machine",
    r.status === 200 && login.status === 200 && req.status === 201 && ap.status === 200 && v2 === 2 && devs1?.length === 1 && devs1[0].kind === "desktop" && !!ap.json.machine_id,
    `user_version ${v2}; ${hub.version}; device ${devs1?.[0]?.device_id?.slice(0, 9)}…`);

  // 2. The new Hub migrates it.
  g = await start(newBin, data);
  const health = (await fetch(base + "/api/v1/health").catch(() => ({ status: 0 }))).status;
  const backups = readdirSync(`${data}/backups`).sort();
  const dbFile = backups.find((f) => /^gateway-v2-\d{8}T\d{6}Z\.db$/.test(f));
  const sumFile = backups.find((f) => f === `${dbFile}.sha256`);
  const bpath = `${data}/backups/${dbFile}`;
  const mode = (p) => (statSync(p).mode & 0o777).toString(8);
  record("the new Hub starts on it and writes a verified backup first (gateway-v2-<UTC>.db + .sha256, 0600 in a 0700 folder)",
    health === 200 && !!dbFile && !!sumFile && readFileSync(`${data}/backups/${sumFile}`, "utf8") === `${sha(bpath)}  ${dbFile}\n` && mode(bpath) === "600" && mode(`${data}/backups`) === "700", backups.join(","));
  record("the log names the migration (schema 2 to 3) and the backup's SHA-256", g.text().includes("migrated from schema 2 to 3") && g.text().includes(sha(bpath)), g.text().split("\n").find((l) => l.includes("migrated")) ?? "");
  const hub2 = (await call("GET", "/api/v2/hub")).json;
  const me = await call("GET", "/api/v1/auth/me", undefined, A);
  const relog = await call("POST", "/api/v1/auth/login", { username: "owner", password: PW });
  const devs2 = (await call("GET", "/api/v2/devices", undefined, A)).json;
  const set = (await call("GET", "/api/v2/settings/ecosystem", undefined, A)).json;
  record("after migration: the same Hub id, key and name; the 0.9.x session and the password work; the desktop device is unchanged; phones and tablets are off",
    hub2.hub_id === hub.hub_id && hub2.hub_pubkey === hub.hub_pubkey && hub2.name === hub.name && hub2.connectors_enabled === true && hub2.mobile_enabled === false && me.status === 200 && relog.status === 200 &&
    devs2?.length === 1 && devs2[0].device_id === devs1[0].device_id && devs2[0].pubkey_fpr === devs1[0].pubkey_fpr && devs2[0].rev === devs1[0].rev && devs2[0].machine_id === ap.json.machine_id &&
    set.mobile_env === true && set.mobile_enabled === false && set.mobile_active === false, `${hub2.version}; me ${me.status}, login ${relog.status}, devices ${devs2?.length}`);
  await stop(g);
  const v3 = sqlite(`${data}/gateway.db`, "PRAGMA user_version")[0][0];
  const mobile = sqlite(`${data}/gateway.db`, "SELECT (SELECT COUNT(*) FROM mobile_devices), (SELECT COUNT(*) FROM mobile_nonces), (SELECT mobile_enabled FROM hub), (SELECT COUNT(*) FROM pairing_requests WHERE mobile IS NOT NULL OR mobile_device_id IS NOT NULL)")[0];
  const sessionsKept = JSON.parse(before).sessions.every(([id]) => JSON.parse(digest(`${data}/gateway.db`)).sessions.some(([i]) => i === id));
  const same = (a, b, keys) => keys.every((k) => JSON.stringify(JSON.parse(a)[k]) === JSON.stringify(JSON.parse(b)[k]));
  record("schema 3 at rest: hub, owner, devices, machines and pairing rows byte-equal to schema 2; hub.key the same file; nothing mobile",
    v3 === 3 && same(before, digest(`${data}/gateway.db`), ["hub", "owner", "devices", "machines", "requests"]) && sessionsKept && sha(`${data}/hub.key`) === keySha && JSON.stringify(mobile) === "[0,0,0,0]",
    `user_version ${v3}; mobile ${JSON.stringify(mobile)}`);
  record("the backup is schema 2 with the same rows (what 0.9.x wrote)", sqlite(bpath, "PRAGMA user_version")[0][0] === 2 && digest(bpath) === before);

  // 3. 0.9.x refuses the migrated database.
  const pre = sha(`${data}/gateway.db`);
  g = await start(oldBin, data);
  await sleep(300);
  record("0.9.x refuses the migrated database (newer schema 3) and leaves it unchanged", g.exited() !== null && g.exited() !== 0 && g.text().includes("newer gateway (schema 3)") && sha(`${data}/gateway.db`) === pre,
    g.text().trim().split("\n").pop());
  await stop(g);

  // 4. Rollback: the backup and hub.key in a fresh folder, under 0.9.x.
  const data2 = `${work}/rollback`;
  mkdirSync(data2, { recursive: true, mode: 0o700 });
  copyFileSync(bpath, `${data2}/gateway.db`);
  copyFileSync(`${data}/hub.key`, `${data2}/hub.key`);
  g = await start(oldBin, data2);
  const hub3 = (await call("GET", "/api/v2/hub")).json;
  const me3 = await call("GET", "/api/v1/auth/me", undefined, A);
  const devs3 = (await call("GET", "/api/v2/devices", undefined, A)).json;
  record("rollback: 0.9.x runs on the restored backup with the same Hub identity, session and device",
    g.exited() === null && hub3?.hub_id === hub.hub_id && hub3.hub_pubkey === hub.hub_pubkey && me3.status === 200 && devs3?.length === 1 && devs3[0].device_id === devs1[0].device_id, `${hub3?.version}; me ${me3.status}; devices ${devs3?.length}`);
  await stop(g);
} catch (e) {
  record("test run", false, e.stack || String(e));
  if (g) console.error(g.text().split("\n").slice(-15).join("\n"));
} finally {
  if (g) await stop(g);
}

const failed = results.filter((x) => x.result === "FAIL");
console.log(`\n${results.length - failed.length} pass, ${failed.length} fail`);
if (out) writeFileSync(out, JSON.stringify({ results }, null, 2) + "\n");
process.exit(failed.length ? 1 : 0);
