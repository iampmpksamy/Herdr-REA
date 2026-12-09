// HERDR REA M08 S4: database migration v1 → the current schema (2 in M08, 3 since M10) and rollback
// with the real binaries.
//   node gateway/tests/m08-migrate.mjs <port> <gateway-0.7.0> <gateway-new> <work-dir> [out.json]
//
// 1. The 0.7.0 gateway creates a v1 database (owner, a session, a failed login).
// 2. The new Hub opens it: verified 0600 backup with its SHA-256, the current schema, the old session and
//    the password still work, GET /api/v2/hub answers.
//    2b. `backup <file>` while it runs writes the database and <file>.hub.key; restoring the
//    database alone is refused, with the key copy the Hub keeps its identity (S4 review).
// 3. 0.7.0 refuses the migrated database (it can never run on a newer schema).
// 4. Rollback: the backup restored into a fresh data folder runs under 0.7.0 (login, old session).
// 5. Roll forward again: the new Hub migrates the restored copy.
// No core is involved (REA_GW_HC points nowhere, so neither gateway starts one); everything
// listens on 127.0.0.1 only and lives in <work-dir>.
import { spawn, execFileSync } from "node:child_process";
import { createHash } from "node:crypto";
import { chmodSync, copyFileSync, mkdirSync, readFileSync, readdirSync, rmSync, statSync, writeFileSync, existsSync } from "node:fs";
import { resolve } from "node:path";

const [port, oldBin, newBin, workArg, out] = process.argv.slice(2);
if (!port || !oldBin || !newBin || !workArg) { console.error("usage: m08-migrate.mjs <port> <old-bin> <new-bin> <work-dir> [out.json]"); process.exit(2); }
const work = resolve(workArg);
const base = `http://127.0.0.1:${port}`;
const results = [];
const record = (name, ok, detail = "") => {
  results.push({ check: name, result: ok ? "PASS" : "FAIL", detail: String(detail).slice(0, 300) });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? ": " + String(detail).slice(0, 200) : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const sha = (p) => createHash("sha256").update(readFileSync(p)).digest("hex");
const PW = "correct horse battery staple";
/** The schema the new Hub writes (gateway/src/db.rs SCHEMA_VERSION). */
const SCHEMA = 3;

function env(data) {
  // A clean environment: no HC_*, no CLAUDE*/CODEX_*; the core path points nowhere.
  return { PATH: "/usr/bin:/bin", HOME: work, REA_GW_BIND: `127.0.0.1:${port}`, REA_GW_DATA: data, REA_GW_HC: `${work}/no-core/hc`,
           REA_GW_CORE_SESSION: "rea-m08-s4-mig", REA_GW_COOKIE_SECURE: "0", REA_GW_LOG: "info" };
}
async function start(bin, data, log) {
  const p = spawn(bin, [], { env: env(data), stdio: ["ignore", "pipe", "pipe"] });
  const chunks = [];
  p.stdout.on("data", (d) => chunks.push(d)); p.stderr.on("data", (d) => chunks.push(d));
  let exited = null;
  p.on("exit", (code) => (exited = code));
  for (let i = 0; i < 100 && exited === null; i++) {
    try { if ((await fetch(base + "/api/v1/health")).status === 200) break; } catch {}
    await sleep(100);
  }
  const text = () => Buffer.concat(chunks).toString("utf8");
  return { p, text, exited: () => exited, stop: async () => {
    if (exited === null) { p.kill("SIGTERM"); for (let i = 0; i < 50 && exited === null; i++) await sleep(100); }
    if (exited === null) p.kill("SIGKILL");
    writeFileSync(log, text());
  } };
}
async function call(method, path, body, cookie = "", csrf = "") {
  const h = { origin: base };
  if (body !== undefined) h["content-type"] = "application/json";
  if (cookie) h.cookie = cookie;
  if (csrf) h["x-csrf-token"] = csrf;
  const r = await fetch(base + path, { method, headers: h, body: body === undefined ? undefined : JSON.stringify(body) });
  let json = null;
  try { json = await r.json(); } catch {}
  return { status: r.status, json, cookie: (r.headers.get("set-cookie") || "").split(";")[0] };
}
const sqlite = (db, sql) => JSON.parse(execFileSync("python3", ["-I", "-c",
  "import sqlite3,sys,json\nc=sqlite3.connect('file:'+sys.argv[1]+'?mode=ro',uri=True)\nprint(json.dumps([list(r) for r in c.execute(sys.argv[2])]))", db, sql], { encoding: "utf8" }));

rmSync(work, { recursive: true, force: true });
mkdirSync(work, { recursive: true });
const data = `${work}/data`, data2 = `${work}/restored`;
let g;
try {
  // 1. A real v1 database from 0.7.0.
  g = await start(oldBin, data, `${work}/old-1.log`);
  const token = readFileSync(`${data}/setup-token`, "utf8").trim();
  let r = await call("POST", "/api/v1/setup", { token, username: "owner", password: PW });
  await call("POST", "/api/v1/auth/login", { username: "owner", password: "wrong password here" });
  const login = await call("POST", "/api/v1/auth/login", { username: "owner", password: PW });
  const cookie = login.cookie;
  await g.stop();
  const v1 = sqlite(`${data}/gateway.db`, "PRAGMA user_version")[0][0];
  const owner1 = sqlite(`${data}/gateway.db`, "SELECT username, hash FROM owner")[0];
  const audit1 = sqlite(`${data}/gateway.db`, "SELECT ts, event, detail FROM audit ORDER BY rowid");
  const sessions1 = sqlite(`${data}/gateway.db`, "SELECT id, revoked FROM sessions ORDER BY id");
  record("0.7.0 created a v1 database with an owner, a session and audit rows", r.status === 200 && login.status === 200 && v1 === 1 && sessions1.length === 1 && audit1.length >= 3,
    `user_version ${v1}, ${sessions1.length} session, ${audit1.length} audit`);

  // 2. The new Hub migrates it.
  g = await start(newBin, data, `${work}/new-1.log`);
  const health = await fetch(base + "/api/v1/health").then((x) => x.status).catch(() => 0);
  const backups = existsSync(`${data}/backups`) ? readdirSync(`${data}/backups`) : [];
  const dbFile = backups.find((f) => /^gateway-v1-\d{8}T\d{6}Z\.db$/.test(f));
  const sumFile = backups.find((f) => f === `${dbFile}.sha256`);
  const bpath = `${data}/backups/${dbFile}`;
  const sumLine = sumFile ? readFileSync(`${data}/backups/${sumFile}`, "utf8") : "";
  record("the new Hub starts on it and writes a verified backup first (gateway-v1-<UTC>.db + .sha256)", health === 200 && !!dbFile && !!sumFile && sumLine === `${sha(bpath)}  ${dbFile}\n`, `${backups.join(",")}`);
  record("backup and sidecar are 0600 in a 0700 folder; hub.key 0600",
    (statSync(bpath).mode & 0o777) === 0o600 && (statSync(`${data}/backups/${sumFile}`).mode & 0o777) === 0o600 && (statSync(`${data}/backups`).mode & 0o777) === 0o700 &&
    (statSync(`${data}/hub.key`).mode & 0o777) === 0o600 && statSync(`${data}/hub.key`).size === 32);
  record("the log names the migration and the backup's SHA-256", g.text().includes(`migrated from schema 1 to ${SCHEMA}`) && g.text().includes(sha(bpath)), "");
  r = await call("GET", "/api/v1/auth/me", undefined, cookie);
  const relog = await call("POST", "/api/v1/auth/login", { username: "owner", password: PW });
  const hub = await call("GET", "/api/v2/hub");
  record("after migration: the 0.7.0 session and the password still work; GET /api/v2/hub answers",
    r.status === 200 && r.json?.username === "owner" && relog.status === 200 && hub.status === 200 && /^hb_/.test(hub.json?.hub_id), `${r.status} ${relog.status} ${hub.status}`);
  // 2b. `herdr-rea-gateway backup <file>` while the Hub runs: the database and its Hub key
  // (S4 review fix: a schema-2 database cannot be restored without the key it was made with).
  const online = `${work}/online.db`;
  const said = execFileSync(newBin, ["backup", online], { env: env(data), encoding: "utf8" });
  const keyCopy = `${online}.hub.key`;
  record("the backup command writes the database and <file>.hub.key (the Hub's key, 0600) while the Hub runs",
    existsSync(online) && existsSync(keyCopy) && (statSync(online).mode & 0o777) === 0o600 && (statSync(keyCopy).mode & 0o777) === 0o600 &&
    readFileSync(keyCopy).equals(readFileSync(`${data}/hub.key`)) && sqlite(online, "PRAGMA user_version")[0][0] === SCHEMA && said.includes(".hub.key"), said.trim());
  await g.stop();
  // The restore drill: the database copy alone is refused; with its key copy the Hub keeps its identity.
  const drill = `${work}/drill`;
  mkdirSync(drill, { recursive: true }); chmodSync(drill, 0o700);
  copyFileSync(online, `${drill}/gateway.db`); chmodSync(`${drill}/gateway.db`, 0o600);
  g = await start(newBin, drill, `${work}/drill-nokey.log`);
  await sleep(500);
  const noKey = { exited: g.exited(), text: g.text() };
  await g.stop();
  copyFileSync(keyCopy, `${drill}/hub.key`); chmodSync(`${drill}/hub.key`, 0o600);
  g = await start(newBin, drill, `${work}/drill.log`);
  const drillHub = await call("GET", "/api/v2/hub");
  const drillLogin = await call("POST", "/api/v1/auth/login", { username: "owner", password: PW });
  await g.stop();
  record("restore drill: the database copy without its key is refused (hub.key is missing); with <file>.hub.key the Hub starts with the same identity and owner",
    noKey.exited !== null && noKey.exited !== 0 && noKey.text.includes("hub.key") && noKey.text.includes("missing") &&
    drillHub.status === 200 && drillHub.json?.hub_id === hub.json?.hub_id && drillHub.json?.hub_pubkey === hub.json?.hub_pubkey && drillLogin.status === 200,
    `${noKey.exited} ${drillHub.status} ${drillLogin.status}`);
  const v2 = sqlite(`${data}/gateway.db`, "PRAGMA user_version")[0][0];
  const owner2 = sqlite(`${data}/gateway.db`, "SELECT username, hash FROM owner")[0];
  const audit2 = sqlite(`${data}/gateway.db`, "SELECT ts, event, detail, actor FROM audit ORDER BY rowid");
  const sessions2 = sqlite(`${data}/gateway.db`, "SELECT id, revoked, reauth_until FROM sessions ORDER BY id");
  record(`schema ${SCHEMA} keeps the owner, every 0.7.0 session and every audit row`,
    v2 === SCHEMA && JSON.stringify(owner2) === JSON.stringify(owner1) && sessions1.every(([id, rev]) => sessions2.some((s) => s[0] === id && s[1] === rev && s[2] === 0)) &&
    audit1.every(([ts, e, d], i) => audit2[i][0] === ts && audit2[i][1] === e && audit2[i][2] === d && audit2[i][3] === "owner"), `v${v2}, ${sessions2.length} sessions, ${audit2.length} audit`);
  const bv = sqlite(bpath, "PRAGMA user_version")[0][0];
  const bOwner = sqlite(bpath, "SELECT username, hash FROM owner")[0];
  const bjournal = sqlite(bpath, "PRAGMA journal_mode")[0][0];
  record("the backup is schema 1 with the same owner, a self-contained file (journal mode delete)", bv === 1 && JSON.stringify(bOwner) === JSON.stringify(owner1) && bjournal === "delete", `${bv} ${bjournal}`);

  // 3. 0.7.0 refuses the newer schema.
  g = await start(oldBin, data, `${work}/old-refuses.log`);
  await sleep(500);
  record(`0.7.0 refuses the migrated database (newer schema ${SCHEMA}) and does not serve`, g.exited() !== null && g.exited() !== 0 && g.text().includes(`newer gateway (schema ${SCHEMA})`), g.text().trim().split("\n").pop());
  await g.stop();

  // 4. Rollback: restore the backup into a fresh data folder and run 0.7.0.
  mkdirSync(data2, { recursive: true }); chmodSync(data2, 0o700);
  copyFileSync(bpath, `${data2}/gateway.db`); chmodSync(`${data2}/gateway.db`, 0o600);
  const before = sha(`${data2}/gateway.db`);
  record("the restored file is the backup byte for byte (SHA-256 from the sidecar)", before === sumLine.split(" ")[0], before.slice(0, 16));
  g = await start(oldBin, data2, `${work}/old-restored.log`);
  r = await call("GET", "/api/v1/auth/me", undefined, cookie);
  const rl = await call("POST", "/api/v1/auth/login", { username: "owner", password: PW });
  const v2api = await call("GET", "/api/v2/hub");
  record("rollback: 0.7.0 runs on the restored backup; the old session and the password work", g.exited() === null && r.status === 200 && rl.status === 200 && v2api.status !== 200,
    `${r.status} ${rl.status} (v2 route: ${v2api.status})`);
  await g.stop();

  // 5. Roll forward again.
  g = await start(newBin, data2, `${work}/new-2.log`);
  const rf = await call("POST", "/api/v1/auth/login", { username: "owner", password: PW });
  const backups2 = readdirSync(`${data2}/backups`).filter((f) => f.endsWith(".db"));
  record("roll forward: the new Hub migrates the restored copy again (with its own backup)", rf.status === 200 && backups2.length === 1 && g.text().includes(`migrated from schema 1 to ${SCHEMA}`), backups2.join(","));
  await g.stop();
  // 6. A newer (v3) database is refused by the new Hub, untouched.
  const data3 = `${work}/future`;
  mkdirSync(data3, { recursive: true }); chmodSync(data3, 0o700);
  copyFileSync(`${data}/gateway.db`, `${data3}/gateway.db`);
  execFileSync("python3", ["-I", "-c", "import sqlite3,sys\nc=sqlite3.connect(sys.argv[1]); c.execute('PRAGMA journal_mode=DELETE'); c.execute('PRAGMA user_version=' + sys.argv[2]); c.commit(); c.close()", `${data3}/gateway.db`, String(SCHEMA + 1)]);
  const s3 = sha(`${data3}/gateway.db`);
  g = await start(newBin, data3, `${work}/new-v3.log`);
  await sleep(500);
  record(`the new Hub refuses a schema ${SCHEMA + 1} database without changing a byte (no backup, no key)`,
    g.exited() !== null && g.exited() !== 0 && g.text().includes(`newer gateway (schema ${SCHEMA + 1})`) && sha(`${data3}/gateway.db`) === s3 && !existsSync(`${data3}/backups`) && !existsSync(`${data3}/hub.key`),
    g.text().trim().split("\n").pop());
  await g.stop();
} catch (e) {
  record("test run", false, e.stack || String(e));
  if (g) await g.stop();
}
const failed = results.filter((x) => x.result === "FAIL");
console.log(`\n${results.length - failed.length} pass, ${failed.length} fail`);
if (out) writeFileSync(out, JSON.stringify({ results }, null, 2) + "\n");
process.exit(failed.length ? 1 : 0);
