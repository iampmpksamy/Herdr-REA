// HERDR REA M08 (S15): Settings > Ecosystem in the REAL release desktop, with the REAL connector
// beside a copy of it, against a sandbox Hub (prebuilt gateway, REA_HUB_CONNECTORS=1), all in the
// M08 sandbox run "e5" (root .tools/m08/s15): device d1 (desktop + its own core session rea-m08-e5-d1, Xvfb) and device
// hub. Nothing of the person's (default core, herdr-rea sessions, ~/.config/herdr-rea, the login
// keyring, the session bus) is used; the Hub and the window listen on 127.0.0.1 / a private Xvfb.
//
//   heavy.sh 3600 node scripts/ecosystem-gui.mjs hold <port> <display>   everything up, then waits
//        for <state>/stop, then stops and destroys it all (run it in the background: it holds the
//        heavy lock for the GUI's whole life, so only one GUI runs on the host)
//   node scripts/ecosystem-gui.mjs code                a new pairing window on the Hub: its code
//   node scripts/ecosystem-gui.mjs pending             the Hub's pending pairing requests
//   node scripts/ecosystem-gui.mjs approve <fpr>       the owner approves the request with <fpr>
//   node scripts/ecosystem-gui.mjs deny <fpr>          the owner denies the request with <fpr>
//   node scripts/ecosystem-gui.mjs devices             GET /api/v2/devices
//   node scripts/ecosystem-gui.mjs app <args...>       herdr-app <args> as device d1 (do, ls, shot)
//   node scripts/ecosystem-gui.mjs x <xdotool args...> xdotool on the run's display
//   node scripts/ecosystem-gui.mjs connector <args...> the connector CLI for the window's app home
//   node scripts/ecosystem-gui.mjs stop                asks `hold` to tear everything down
//
// Environment: GUI_APP (default target/linux/x86_64-unknown-linux-gnu/release/herdr-app),
// GUI_CONNECTOR (default connector/target/debug/optermix-connector),
// GUI_GATEWAY (default .tools/m08/s16/bin/herdr-rea-gateway). Both programs are copied into the
// device (.tools/m08/s15/app/) so a rebuild elsewhere never changes them mid-run.
import { execFileSync, spawnSync } from "node:child_process";
import { chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SB = `${ROOT}/.tools/m08/s15`;
const SBX = `${ROOT}/scripts/m08-sandbox.sh`;
const RUN = "e5", DEV = "d1", GUI = `${RUN}-${DEV}`;
const STATE = `${SB}/gui`;
const APPDIR = `${SB}/app`;
const APP = `${APPDIR}/herdr-app`;
const APP_HOME = `${ROOT}/.tools/gui/${GUI}/home`; // m06-gui.sh's app home for this run
const PW = "s15 sandbox owner passphrase";
const env = { ...process.env, M08_SANDBOX_ROOT: SB };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const sandbox = (args, extra = {}, opts = {}) => execFileSync("bash", [SBX, ...args], { cwd: ROOT, env: { ...env, ...extra }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 120000, ...opts });
const asDevice = (args, opts = {}) => spawnSync("bash", [SBX, "exec", RUN, DEV, ...args], { cwd: ROOT, env, encoding: "utf8", timeout: 60000, ...opts });
const readJson = (p) => { try { return JSON.parse(readFileSync(p, "utf8")); } catch { return null; } };
const log = (...a) => console.error(new Date().toISOString(), ...a);

function owner() {
  const s = readJson(`${STATE}/owner.json`);
  if (!s) throw new Error("no owner session: run hold first");
  const origin = new URL(s.hub).origin;
  return async (method, path, body) => {
    const h = { origin, cookie: s.cookie, "x-csrf-token": s.csrf };
    if (body !== undefined) h["content-type"] = "application/json";
    const r = await fetch(s.hub + path, { method, headers: h, body: body === undefined ? undefined : JSON.stringify(body) });
    let json = null;
    try { json = await r.json(); } catch {}
    return { status: r.status, json };
  };
}

async function setupOwner(hub, tokenFile) {
  const origin = new URL(hub).origin;
  const call = async (method, path, body, h = {}) => {
    const r = await fetch(hub + path, { method, headers: { origin, "content-type": "application/json", ...h }, body: body === undefined ? undefined : JSON.stringify(body) });
    let json = null;
    try { json = await r.json(); } catch {}
    return { status: r.status, json, headers: r.headers };
  };
  const token = readFileSync(tokenFile, "utf8").trim();
  const setup = await call("POST", "/api/v1/setup", { token, username: "owner", password: PW });
  const login = await call("POST", "/api/v1/auth/login", { username: "owner", password: PW });
  const cookie = (login.headers.get("set-cookie") || "").split(";")[0];
  const csrf = login.json?.csrf;
  const auth = { cookie, "x-csrf-token": csrf };
  const re = await call("POST", "/api/v2/auth/reauth", { password: PW }, auth);
  const on = await call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true }, auth);
  if (setup.status !== 200 || login.status !== 200 || re.status !== 200 || on.status !== 200) throw new Error(`owner setup: ${setup.status} ${login.status} ${re.status} ${on.status}`);
  mkdirSync(STATE, { recursive: true, mode: 0o700 });
  writeFileSync(`${STATE}/owner.json`, JSON.stringify({ hub, cookie, csrf }), { mode: 0o600 });
}

async function hold(port, display) {
  rmSync(STATE, { recursive: true, force: true });
  mkdirSync(STATE, { recursive: true, mode: 0o700 });
  const steps = [];
  const step = (s) => { steps.push({ at: new Date().toISOString(), step: s }); log(s); };
  let ok = false;
  try {
    // The programs, copied into the device: the connector beside the desktop (R1 puts this folder on PATH).
    mkdirSync(APPDIR, { recursive: true });
    copyFileSync(process.env.GUI_APP ?? `${ROOT}/target/linux/x86_64-unknown-linux-gnu/release/herdr-app`, APP);
    copyFileSync(process.env.GUI_CONNECTOR ?? `${ROOT}/connector/target/debug/optermix-connector`, `${APPDIR}/optermix-connector`);
    chmodSync(APP, 0o755); chmodSync(`${APPDIR}/optermix-connector`, 0o755);
    step("programs copied into the device (desktop + connector beside it)");
    sandbox(["core-start", RUN, DEV]);
    step(`device core started (session rea-m08-${RUN}-${DEV})`);
    const gw = process.env.GUI_GATEWAY ?? `${ROOT}/.tools/m08/s16/bin/herdr-rea-gateway`; // name-check: keep (the M08 S16 sandbox Hub build; GUI_GATEWAY overrides)
    const info = JSON.parse(sandbox(["hub-start", RUN, String(port)], { REA_GW_BIN: gw, REA_HUB_CONNECTORS: "1", REA_HUB_NAME: "S15 Sandbox Hub" }).trim().split("\n").pop());
    step(`sandbox Hub up at ${info.hub}`);
    await setupOwner(info.hub, info.setup_token_file);
    step("owner set up; desktop connections on");
    const r = asDevice(["env", `APP=${APP}`, "bash", `${ROOT}/scripts/m06-gui.sh`, "start", GUI, "x11", "1280x800", "1", String(display)], { timeout: 90000 });
    if (r.status !== 0) throw new Error(`gui start: ${r.stderr}`);
    step(`desktop up on :${display} (${r.stdout.trim()})`);
    writeFileSync(`${STATE}/ready.json`, JSON.stringify({ hub: info.hub, display, app_home: APP_HOME, steps }, null, 1));
    ok = true;
    const t0 = Date.now();
    while (!existsSync(`${STATE}/stop`) && Date.now() - t0 < 3300 * 1000) await sleep(1000);
  } catch (e) {
    log("hold failed:", e?.message ?? e);
  } finally {
    await down();
  }
  process.exit(ok ? 0 : 1);
}

async function down() {
  const tries = [
    ["connector stop", () => asDevice([`${APPDIR}/optermix-connector`, "--home", APP_HOME, "stop", "--json"])],
    ["desktop stop", () => asDevice(["env", `APP=${APP}`, "bash", `${ROOT}/scripts/m06-gui.sh`, "stop", GUI])],
    ["hub stop", () => spawnSync("bash", [SBX, "hub-stop", RUN], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 })],
    ["core stop", () => spawnSync("bash", [SBX, "core-stop", RUN, DEV], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 })],
    ["destroy", () => spawnSync("bash", [SBX, "destroy", RUN], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 })],
  ];
  for (const [name, f] of tries) {
    const r = f();
    log(`${name}: exit ${r.status} ${String(r.stdout ?? "").trim().slice(0, 200)} ${String(r.stderr ?? "").trim().slice(-200)}`);
  }
}

const [cmd, ...rest] = process.argv.slice(2);
switch (cmd) {
  case "hold": await hold(Number(rest[0]), Number(rest[1])); break;
  case "code": {
    const call = owner();
    await call("POST", "/api/v2/auth/reauth", { password: PW });
    const w = await call("POST", "/api/v2/pairing/windows");
    console.log(JSON.stringify({ status: w.status, code: w.json?.code, expires_at: w.json?.expires_at }));
    break;
  }
  case "pending": {
    const r = await owner()("GET", "/api/v2/pairing/requests");
    console.log(JSON.stringify((r.json?.requests ?? []).map(({ request_id, name, fingerprint, key_store, state, os, kind }) => ({ request_id, name, fingerprint, key_store, state, os, kind }))));
    break;
  }
  case "approve": {
    const call = owner();
    const reqs = (await call("GET", "/api/v2/pairing/requests")).json?.requests ?? [];
    const req = reqs.find((x) => x.fingerprint === rest[0]);
    if (!req) { console.log(JSON.stringify({ ok: false, error: "no pending request with that fingerprint", seen: reqs.map((x) => x.fingerprint) })); process.exit(1); }
    await call("POST", "/api/v2/auth/reauth", { password: PW });
    const r = await call("POST", `/api/v2/pairing/requests/${req.request_id}/approve`, { fingerprint_confirmed: true });
    console.log(JSON.stringify({ status: r.status, ...r.json }));
    break;
  }
  case "deny": {
    const call = owner();
    const reqs = (await call("GET", "/api/v2/pairing/requests")).json?.requests ?? [];
    const req = reqs.find((x) => x.fingerprint === rest[0]);
    if (!req) { console.log(JSON.stringify({ ok: false, error: "no pending request with that fingerprint" })); process.exit(1); }
    const r = await call("POST", `/api/v2/pairing/requests/${req.request_id}/deny`);
    console.log(JSON.stringify({ status: r.status, ...r.json }));
    break;
  }
  case "devices": {
    const r = await owner()("GET", "/api/v2/devices");
    console.log(JSON.stringify(r.json));
    break;
  }
  case "app": {
    const r = asDevice(["env", `APP=${APP}`, "bash", `${ROOT}/scripts/m06-gui.sh`, "do", GUI, ...rest]);
    process.stdout.write(r.stdout ?? ""); process.stderr.write(r.stderr ?? "");
    process.exit(r.status ?? 1);
  }
  case "x": {
    const ready = readJson(`${STATE}/ready.json`);
    const r = spawnSync("xdotool", rest, { env: { PATH: "/usr/bin:/bin", DISPLAY: `:${ready.display}` }, encoding: "utf8" });
    process.stdout.write(r.stdout ?? ""); process.stderr.write(r.stderr ?? "");
    process.exit(r.status ?? 1);
  }
  case "connector": {
    const r = asDevice([`${APPDIR}/optermix-connector`, "--home", APP_HOME, ...rest, "--json"]);
    process.stdout.write(r.stdout ?? ""); process.stderr.write(r.stderr ?? "");
    process.exit(r.status ?? 1);
  }
  case "stop": writeFileSync(`${STATE}/stop`, ""); break;
  default:
    console.error("usage: node scripts/ecosystem-gui.mjs hold <port> <display> | code | pending | approve <fpr> | devices | app <args> | x <args> | connector <args> | stop");
    process.exit(2);
}
