// HERDR REA M08 S12: shared preferences end to end with the REAL release desktop (Xvfb, its own
// sandbox device and core session), its REAL connector (file key store), a second desktop device
// with only its core and connector, and a sandbox Hub.
//
//   M08_SANDBOX_ROOT=<repo>/.tools/m08/s12 heavy.sh 2400 node scripts/m08/s12-prefs-e2e.mjs <port> <display> <out.json> [shot-dir]
//
// Sandbox run "pf" (short: the core socket path limit with this root): device d (desktop + connector, core session rea-m08-pf-d, Xvfb :<display>),
// device b (core + connector, no window) and device hub (the Hub and its own core). Nothing of the
// person's (default core, herdr-rea sessions, ~/.config/herdr-rea, the login keyring, the session
// bus) is used. Programs are copied into the sandbox first (GUI_APP, GUI_CONNECTOR, GUI_GATEWAY
// override them). The desktop is driven and read through its own control socket.
//
// Checks (contract slice S12, gate 20):
//   1. a theme set on the web (PATCH /api/v2/prefs, what Settings › Shared preferences sends)
//      reaches d's settings.json within 2 s (20 rounds, p50/p95/max), the running desktop loads it
//      (no settings error; its window turns light and dark: screenshot luminance), and b, which
//      does not share its theme, never gets it;
//   2. topics: a font weight reaches both (b shares fonts);
//   3. device-local keys never sync: 422 for each on the Hub (a mixed batch leaves the Hub's theme
//      value and rev as they were, and d's file too, half a second later); d's zoom and font size,
//      edited by hand in settings.json, never leave d;
//   4. an edit made on d reaches the Hub and, once b shares that topic, b;
//   5. an offline edit on d against a Hub change becomes a listed conflict (status.json) and is
//      resolved both ways with `prefs resolve` (server, then local);
//   6. settings.json members the sync does not own keep their bytes (an unknown key written by hand
//      with odd formatting is still there verbatim at the end);
//   7. audit lines name keys, never values;
//   8. the desktop's own zoom keys (`app.zoom_in`/`app.zoom_out`: it rewrites the whole settings.json
//      from memory, shared keys included), in steady state and within about 150 ms of a web theme
//      change, and right after a "Use server": the theme's Hub value and rev stay the web's, no
//      prefs_published line at all (theme, zoom or any other key), and a stale theme the rewrite put back is
//      listed as a conflict, never published (review S12 round 3; runs after 6, as the rewrite
//      re-serializes the unknown member).
// Device b has no window: its settings.json is the one d's desktop wrote at its first start (the
// connector never creates the file; review S12 round 3).
// Everything started is stopped and the run destroyed at the end; host snapshots before/after.
import { execFileSync, spawnSync } from "node:child_process";
import { createHash, randomBytes } from "node:crypto";
import { chmodSync, copyFileSync, existsSync, mkdirSync, readFileSync, rmSync, writeFileSync } from "node:fs";
import net from "node:net";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";
import zlib from "node:zlib";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const HOME = process.env.HOME ?? "/nonexistent";
const SBX = `${ROOT}/scripts/m08-sandbox.sh`;
const SB_ROOT = process.env.M08_SANDBOX_ROOT;
const RUN = "pf", DEV = "d", DEVB = "b", GUI = `${RUN}-${DEV}`;
const [port, display, out, shotDir] = process.argv.slice(2);
if (!port || !display || !out || !SB_ROOT) {
  console.error("usage: M08_SANDBOX_ROOT=<root> node scripts/m08/s12-prefs-e2e.mjs <port> <display> <out.json> [shot-dir]");
  process.exit(2);
}
if (resolve(SB_ROOT) !== `${ROOT}/.tools/m08/s12`) { console.error("M08_SANDBOX_ROOT must be <repo>/.tools/m08/s12"); process.exit(2); }
const APPDIR = `${SB_ROOT}/app`;
const APP = `${APPDIR}/herdr-app`;
const CONN = `${APPDIR}/herdr-rea-connector`;
const GW = `${SB_ROOT}/bin/herdr-rea-gateway`;
const GUI_DIR = `${ROOT}/.tools/gui/${GUI}`;
const APP_HOME = `${GUI_DIR}/home`; // m06-gui.sh's app home for this run; d's connector home too
const SOCK = `${APP_HOME}/herdr-app.sock`;
const B_HOME = `${SB_ROOT}/${RUN}/${DEVB}/apphome`;
const PW = "s12 sandbox owner passphrase";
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
const pct = (xs, p) => { const s = [...xs].sort((a, b) => a - b); return s.length ? s[Math.min(s.length - 1, Math.ceil((p / 100) * s.length) - 1)] : null; };
const stamp = () => new Date().toISOString();

// ---- the sandbox --------------------------------------------------------------------------------
const sandbox = (args, extra = {}, opts = {}) => execFileSync("bash", [SBX, ...args], { cwd: ROOT, env: { ...env, ...extra }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 120000, ...opts });
const asDevice = (dev, args, opts = {}) => spawnSync("bash", [SBX, "exec", RUN, dev, ...args], { cwd: ROOT, env, encoding: "utf8", timeout: 60000, ...opts });
const devEnvCache = {};
const devEnv = (dev) => (devEnvCache[dev] ??= JSON.parse(sandbox(["env", RUN, dev, "--json"])));
const readJson = (p) => { try { return JSON.parse(readFileSync(p, "utf8")); } catch { return null; } };
const homeOf = (dev) => (dev === DEV ? APP_HOME : B_HOME);
/** A connector command as device `dev`, with its app home: {code, json}. */
function connector(dev, args) {
  const r = asDevice(dev, ["env", `HOME=${SB_ROOT}/${RUN}/${dev}-userhome`, "SHELL=/bin/bash", CONN, "--home", homeOf(dev), "--session", devEnv(dev).env.HC_SESSION, "--hc", devEnv(dev).hc, ...args, "--json"], { timeout: 30000 });
  let json = null;
  try { json = JSON.parse(String(r.stdout ?? "").trim().split("\n").pop()); } catch {}
  return { code: r.status, json };
}
const settingsPath = (dev) => `${homeOf(dev)}/settings.json`;
const settingsText = (dev) => { try { return readFileSync(settingsPath(dev), "utf8"); } catch { return null; } };
const settings = (dev) => { const t = settingsText(dev); try { return t === null ? {} : JSON.parse(t); } catch { return { _unparsable: true }; } };
const status = (dev) => readJson(`${homeOf(dev)}/connector/status.json`);
/** Replaces one top-level member's value in settings.json text (as a person editing it would). */
function editMember(dev, key, valueText) {
  const t = settingsText(dev) ?? "{}\n";
  const re = new RegExp(`("${key.replace(/[.*+?^${}()|[\]\\]/g, "\\$&")}"\\s*:\\s*)("(?:[^"\\\\]|\\\\.)*"|-?[0-9.eE+-]+|true|false|null)`);
  const next = re.test(t) ? t.replace(re, `$1${valueText}`) : t.replace(/\}\s*$/, `,\n  "${key}": ${valueText}\n}\n`);
  writeFileSync(`${settingsPath(dev)}.edit`, next);
  // A rename, as editors and the desktop write it.
  spawnSync("mv", [`${settingsPath(dev)}.edit`, settingsPath(dev)]);
}

// ---- the desktop's control socket ----------------------------------------------------------------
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
const app = { do: (command, args) => appCall({ do: command, args }), ls: () => appCall({ ls: true }), status: () => appCall({ status: true }), shot: (path) => appCall({ shot: path }) };
const settingsErrors = async () => ((await app.status())?.errors ?? []).filter((e) => /setting/i.test(String(e)));

/** Mean luminance (0..1) of an 8-bit RGB/RGBA PNG, every 4th pixel; null for other formats. */
function pngLuma(path) {
  const b = readFileSync(path);
  let off = 8, w = 0, h = 0, ct = -1, bd = 0, il = 0;
  const idat = [];
  while (off + 8 <= b.length) {
    const len = b.readUInt32BE(off), type = b.toString("ascii", off + 4, off + 8), data = b.subarray(off + 8, off + 8 + len);
    if (type === "IHDR") { w = data.readUInt32BE(0); h = data.readUInt32BE(4); bd = data[8]; ct = data[9]; il = data[12]; }
    else if (type === "IDAT") idat.push(data);
    else if (type === "IEND") break;
    off += 12 + len;
  }
  if (bd !== 8 || il !== 0 || (ct !== 2 && ct !== 6)) return null;
  const bpp = ct === 6 ? 4 : 3, stride = w * bpp, raw = zlib.inflateSync(Buffer.concat(idat));
  let prev = Buffer.alloc(stride), sum = 0, n = 0;
  for (let y = 0; y < h; y++) {
    const f = raw[y * (stride + 1)], line = Buffer.from(raw.subarray(y * (stride + 1) + 1, (y + 1) * (stride + 1)));
    for (let x = 0; x < stride; x++) {
      const a = x >= bpp ? line[x - bpp] : 0, up = prev[x], c = x >= bpp ? prev[x - bpp] : 0;
      let v = line[x];
      if (f === 1) v += a; else if (f === 2) v += up; else if (f === 3) v += (a + up) >> 1;
      else if (f === 4) { const p = a + up - c, pa = Math.abs(p - a), pb = Math.abs(p - up), pc = Math.abs(p - c); v += pa <= pb && pa <= pc ? a : pb <= pc ? up : c; }
      line[x] = v & 255;
    }
    for (let x = 0; x < w; x += 4) { const i = x * bpp; sum += 0.2126 * line[i] + 0.7152 * line[i + 1] + 0.0722 * line[i + 2]; n++; }
    prev = line;
  }
  return n ? sum / n / 255 : null;
}

// ---- the owner's HTTP and sync clients ----------------------------------------------------------
function owner(base) {
  const origin = new URL(base).origin;
  const c = { base, origin, cookie: "", csrf: "" };
  c.call = async (method, path, body) => {
    const h = { origin };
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
function connectorBuild(p) {
  const bin = readFileSync(p), needle = Buffer.from("rea-fake-agentpermission");
  let n = 0;
  for (let i = bin.indexOf(needle); i !== -1; i = bin.indexOf(needle, i + 1)) n++;
  return { sha256: createHash("sha256").update(bin).digest("hex"), test_adapter_strings: n, feature_set: n ? "test-adapters" : "default" };
}

// ---- the run ------------------------------------------------------------------------------------
let sync = null, guiStarted = false;
const paired = new Set();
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
  mkdirSync(APPDIR, { recursive: true }); mkdirSync(dirname(GW), { recursive: true });
  copyFileSync(process.env.GUI_APP ?? `${ROOT}/target/linux/x86_64-unknown-linux-gnu/release/herdr-app`, APP);
  copyFileSync(process.env.GUI_CONNECTOR ?? `${ROOT}/connector/target/debug/herdr-rea-connector`, CONN);
  copyFileSync(process.env.GUI_GATEWAY ?? `${ROOT}/gateway/target/debug/herdr-rea-gateway`, GW);
  for (const p of [APP, CONN, GW]) chmodSync(p, 0o755);
  host.connector_build = connectorBuild(CONN);

  // ===== the Hub, both desktops' cores, pairing =====
  sandbox(["core-start", RUN, DEV]); sandbox(["core-start", RUN, DEVB]);
  const info = JSON.parse(sandbox(["hub-start", RUN, String(port)], { REA_GW_BIN: GW, REA_HUB_CONNECTORS: "1", REA_HUB_NAME: "S12 Sandbox Hub", SHELL: `${ROOT}/scripts/m08/neutral-shell.sh` }).trim().split("\n").pop());
  const A = owner(info.hub);
  const token = readFileSync(info.setup_token_file, "utf8").trim();
  const setup = await A.call("POST", "/api/v1/setup", { token, username: "owner", password: PW });
  const login = await A.login();
  const reauth = (await A.call("POST", "/api/v2/auth/reauth", { password: PW })).status;
  const on = (await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true })).status;
  record("sandbox Hub up: owner, step-up, desktop connections on", setup.status === 200 && login === 200 && reauth === 200 && on === 200, `${setup.status} ${login} ${reauth} ${on}`);
  mkdirSync(APP_HOME, { recursive: true }); mkdirSync(B_HOME, { recursive: true });
  for (const dev of [DEV, DEVB]) mkdirSync(`${SB_ROOT}/${RUN}/${dev}-userhome`, { recursive: true });
  const machines = {};
  for (const [dev, name] of [[DEV, "S12 Desk"], [DEVB, "S12 Second"]]) {
    const win = await A.call("POST", "/api/v2/pairing/windows");
    const pair = connector(dev, ["pair", "--hub", info.hub, "--code", win.json?.code ?? "", "--name", name, "--key-store", "file", "--allow-insecure-loopback"]);
    paired.add(dev);
    const ap = await A.call("POST", `/api/v2/pairing/requests/${pair.json?.request_id}/approve`, { fingerprint_confirmed: true });
    machines[dev] = ap.json?.machine_id;
    await until(() => readJson(`${homeOf(dev)}/connector/device.json`) !== null, 15000, 200);
    let st = null;
    await until(() => (st = connector(dev, ["status"]).json)?.state === "online", 20000, 300);
    const rv = await A.call("POST", `/api/v2/machines/${machines[dev]}/review`, { accept: true });
    record(`desktop ${dev}: the real connector pairs (file key store), goes online, the owner reviews it`, pair.code === 0 && ap.status === 200 && st?.state === "online" && rv.status === 200, `${pair.code} ${ap.status} ${st?.state} ${rv.status}`);
  }
  const ver = connector(DEV, ["version"]).json;
  record("the connector lists the prefs feature (the desktop's Use server / Use this computer are offered)", Array.isArray(ver?.features) && ver.features.includes("prefs"), JSON.stringify(ver?.features));

  // ===== the real desktop on Xvfb (device d) =====
  writeFileSync(`${APP_HOME}/shared.json`, JSON.stringify({ "frame.welcomed": "skipped" }));
  const appVersion = (readFileSync(`${ROOT}/Cargo.toml`, "utf8").match(/^version\s*=\s*"([^"]+)"/m) ?? [])[1] ?? "0.6.0";
  writeFileSync(`${APP_HOME}/update-notes.json`, JSON.stringify({ last_run: appVersion, presented: [] }));
  const mediaUrls = [...new Set([...readFileSync(`${ROOT}/CHANGELOG.md`, "utf8").matchAll(/!\[[^\]]*\]\((https?:\/\/[^)\s]+)\)/g)].map((m) => m[1]))];
  mkdirSync(`${APP_HOME}/update-notes-media`, { recursive: true });
  for (const u of mediaUrls) writeFileSync(`${APP_HOME}/update-notes-media/${createHash("sha256").update(u).digest("hex")}`, "placeholder: not downloaded in tests\n");
  metrics.network = { release_note_media_placeholders: mediaUrls.length, update_check: "off (HERDR_RELEASES_URL unset)", telemetry: "off" };
  const g = asDevice(DEV, ["env", "-u", "HERDR_RELEASES_URL", "-u", "HERDR_NOTES_MEDIA_DIR", `APP=${APP}`, "DO_NOT_TRACK=1", "HERDR_TELEMETRY=0", "bash", `${ROOT}/scripts/m06-gui.sh`, "start", GUI, "x11", "1280x800", "1", String(display)], { timeout: 90000 });
  guiStarted = g.status === 0;
  if (!guiStarted) throw new Error(`gui start: ${redact(g.stderr)}`);
  await until(async () => Array.isArray((await app.ls()).spaces), 60000, 500);
  for (let i = 0; i < 3 && (await app.status()).overlays?.some((o) => o !== "toast"); i++) await app.do("overlay.close", {});
  await until(() => settingsText(DEV) !== null, 10000, 200);
  // A key no one syncs, in the person's own formatting, written by hand next to the desktop's own.
  const UNKNOWN = `"x-s12-mod.pref" : {"keep":[1, 2.50, "\\u00e9"],  "n": 1e3}`;
  const t0text = settingsText(DEV);
  // b has no window: the settings.json a desktop writes at its first start (its defaults), as d's
  // did. The connector never creates it (review S12 round 3).
  writeFileSync(settingsPath(DEVB), t0text);
  writeFileSync(`${settingsPath(DEV)}.edit`, t0text.replace(/\}\s*$/, `,\n  ${UNKNOWN}\n}\n`));
  spawnSync("mv", [`${settingsPath(DEV)}.edit`, settingsPath(DEV)]);
  await sleep(1000);
  const baseline = settingsText(DEV);
  const baselineObj = JSON.parse(baseline);
  record("the release desktop runs in its device with its settings.json (plus a hand-written unknown key) and no settings error",
    !!baselineObj["x-s12-mod.pref"] && (await settingsErrors()).length === 0, `keys: ${Object.keys(baselineObj).join(",")}`);

  // Opt-ins: d shares everything; b shares fonts only (no theme, no terminal look).
  const pd = connector(DEV, ["policy", "set", "sync.prefs=true", "sync.theme=true", "sync.fonts=true", "sync.terminal=true"]);
  const pb = connector(DEVB, ["policy", "set", "sync.prefs=true", "sync.fonts=true"]);
  await sleep(1500);
  const prefs0 = (await A.call("GET", "/api/v2/prefs")).json;
  // Review S12 round 2: a published default would be answered ok:true by the Hub's same-value rule
  // (nothing pending, no conflict afterwards), so the check also needs that d published nothing
  // (its audit has no prefs_published line) and that the Hub holds no key at all.
  const published0 = readFileSync(`${APP_HOME}/connector/audit.jsonl`, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l)).filter((l) => l.kind === "prefs_published");
  const hubKeys0 = Object.keys(prefs0?.values ?? { unreadable: true });
  record("opted in: the desktop's own defaults publish nothing (no prefs_published, the Hub holds no key, no conflicts, nothing pending)",
    pd.code === 0 && pb.code === 0 && published0.length === 0 && hubKeys0.length === 0 && status(DEV)?.pending_prefs === 0 && (status(DEV)?.conflicts ?? []).length === 0,
    `published: ${published0.map((l) => l.detail).join(" ") || "nothing"}; hub keys: ${hubKeys0.join(",") || "none"}`);
  sync = syncSocket(A);
  await sync.open; sync.subscribe();
  await sync.wait((m) => m.type === "snapshot", 8000);

  // ===== 1. web theme → d's settings.json within 2 s; b (theme off) never =====
  const rev = async (k) => (await A.call("GET", "/api/v2/prefs")).json?.revs?.[k] ?? 0;
  const patch = async (changes) => A.call("PATCH", "/api/v2/prefs", { op_id: opId(), changes });
  const lat = [];
  const lumas = {};
  let loadErrors = 0;
  const bBefore = settingsText(DEVB);
  for (let i = 0; i < 20; i++) {
    const theme = i % 2 === 0 ? "paper" : "graphite";
    const t0 = Date.now();
    const r = await patch([{ key: "theme", value: theme, base_rev: await rev("theme") }]);
    const ok = r.status === 200 && r.json?.results?.[0]?.ok === true && (await until(() => settings(DEV).theme === theme, 5000, 5));
    lat.push(ok ? Date.now() - t0 : 99999);
    if (i < 2) {
      // The window reloads the file: no settings error, and it turns light (paper) or dark (graphite).
      await sleep(1200);
      loadErrors += (await settingsErrors()).length;
      if (shotDir) {
        mkdirSync(shotDir, { recursive: true });
        const p = join(shotDir, `Desktop-Prefs-${theme}.png`);
        const s = await app.shot(p).catch((e) => ({ error: String(e) }));
        lumas[theme] = !s?.error && existsSync(p) ? pngLuma(p) : null;
      }
    }
  }
  metrics.theme_web_to_settings_ms = { samples: lat, p50: pct(lat, 50), p95: pct(lat, 95), max: Math.max(...lat) };
  record("1a. a theme set on the web reaches d's settings.json within 2 s, 20 of 20 (p50/p95/max)", lat.every((x) => x <= 2000), metrics.theme_web_to_settings_ms);
  metrics.window_luminance = lumas;
  const lumaOk = shotDir ? lumas.paper !== null && lumas.graphite !== null && lumas.paper - lumas.graphite > 0.25 : true;
  record("1b. the running desktop loads it: no settings error, and its window turns light (paper) and dark (graphite)", loadErrors === 0 && lumaOk, `errors ${loadErrors}; luminance ${JSON.stringify(lumas)}`);
  record("1c. b does not share its theme: its settings.json never changed", settingsText(DEVB) === bBefore && settings(DEVB).theme === undefined, `b theme ${settings(DEVB).theme}`);
  const ev = sync.msgs.filter((m) => m.type === "event" && m.topic === "prefs" && m.key === "theme");
  record("1d. each change reaches clients on the sync bus (topic prefs, the value and its rev)", ev.length >= 20 && ev.at(-1)?.value === "graphite" && ev.at(-1)?.rev === (await rev("theme")), `${ev.length} events, last ${JSON.stringify(ev.at(-1)?.value)} rev ${ev.at(-1)?.rev}`);

  // ===== 2. topics: a font weight reaches both =====
  let t0 = Date.now();
  let r = await patch([{ key: "font_weight", value: 600, base_rev: await rev("font_weight") }]);
  const both = await until(() => settings(DEV).font_weight === 600 && settings(DEVB).font_weight === 600, 2000, 5);
  metrics.font_weight_to_both_ms = Date.now() - t0;
  record("2. a font weight reaches d and b (both share fonts) within 2 s", r.status === 200 && both, `${metrics.font_weight_to_both_ms} ms`);

  // ===== 3. device-local keys never sync =====
  const refused = [];
  for (const key of ["zoom", "core", "font_size", "sounds", "option_as_alt", "terminal_scroll_speed", "telemetry", "clipboard_write", "view.json", "window.json", "layouts", "keys.json", "nonsense"]) {
    const x = await patch([{ key, value: key === "sounds" ? { enabled: false } : 2, base_rev: 0 }]);
    refused.push(`${key}:${x.status}:${x.json?.key ?? ""}`);
  }
  // Review S12 round 3: a Hub that stored the theme half would push it to d some 10 ms later, so the
  // Hub's own value and rev are compared, and d's file is read only after half a second.
  const themeOnHub = async () => { const j = (await A.call("GET", "/api/v2/prefs")).json; return JSON.stringify([j?.values?.theme, j?.revs?.theme]); };
  const hubBeforeMixed = await themeOnHub();
  const mixed = await patch([{ key: "theme", value: "ink", base_rev: await rev("theme") }, { key: "zoom", value: 2, base_rev: 0 }]);
  await sleep(500);
  const hubAfterMixed = await themeOnHub();
  record("3a. every device-local key (and any other name) gives 422 on the Hub; a batch with one is refused whole (the Hub's theme value and rev unchanged, d keeps graphite)",
    refused.every((x) => /:422:/.test(x)) && mixed.status === 422 && hubAfterMixed === hubBeforeMixed && hubAfterMixed === JSON.stringify(["graphite", await rev("theme")]) && settings(DEV).theme === "graphite",
    `${refused.join(" ")}; theme on the Hub before/after the mixed batch ${hubBeforeMixed} ${hubAfterMixed}`);
  const bText = settingsText(DEVB);
  editMember(DEV, "zoom", "1.25");
  editMember(DEV, "font_size", "15.0");
  await sleep(2500);
  const hubNow = (await A.call("GET", "/api/v2/prefs")).json;
  // Review S12 round 1: a connector that did publish them would get ok:false and list a conflict
  // (not counted in pending_prefs), so the check also needs no conflict and no prefs_published
  // audit line naming them.
  const published = readFileSync(`${APP_HOME}/connector/audit.jsonl`, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l))
    .filter((l) => l.kind === "prefs_published" && /(^|,)(zoom|font_size)(,|$)/.test(String(l.detail ?? "")));
  const dConflicts = status(DEV)?.conflicts ?? null;
  record("3b. d's zoom and font size, edited by hand in settings.json, never leave d (the Hub holds no such key; b unchanged; nothing pending, no conflict, never published; the desktop's own zoom keys are check 8)",
    !("zoom" in (hubNow?.values ?? {})) && !("font_size" in (hubNow?.values ?? {})) && settingsText(DEVB) === bText && status(DEV)?.pending_prefs === 0 && settings(DEV).zoom === 1.25
      && Array.isArray(dConflicts) && dConflicts.length === 0 && published.length === 0,
    `hub keys ${Object.keys(hubNow?.values ?? {}).join(",")}; conflicts ${JSON.stringify(dConflicts)}; published lines naming them ${published.length}`);

  // ===== 4. an edit made on d reaches the Hub, and b once b shares that topic =====
  t0 = Date.now();
  editMember(DEV, "terminal_line_height", "1.2");
  const onHub = await until(async () => (await A.call("GET", "/api/v2/prefs")).json?.values?.terminal_line_height === 1.2, 5000, 50);
  metrics.desktop_edit_to_hub_ms = Date.now() - t0;
  await sleep(1500);
  // b's file holds the desktop's default line height (1.0) from its first start: "not yet" is "not d's 1.2".
  const bNotYet = settings(DEVB).terminal_line_height !== 1.2;
  const bBeforeLh = settings(DEVB).terminal_line_height ?? null;
  connector(DEVB, ["policy", "set", "sync.terminal=true"]);
  const bGets = await until(() => settings(DEVB).terminal_line_height === 1.2, 4000, 50);
  record("4. an edit on d reaches the Hub (published with its base rev); b gets it once it shares the terminal look, not before",
    onHub && bNotYet && bGets, `${metrics.desktop_edit_to_hub_ms} ms to the Hub; b before: ${!bNotYet ? "had it" : `not d's (${JSON.stringify(bBeforeLh)})`}`);

  // ===== 5. offline edit on d against a Hub change: a listed conflict, resolved both ways =====
  const rounds = [];
  for (const [mine, theirs, use] of [["moss", "ink", "server"], ["moss", "paper", "local"]]) {
    const stop = connector(DEV, ["stop"]);
    const offline = await until(() => connector(DEV, ["status"]).json?.running === false, 8000, 200);
    editMember(DEV, "theme", JSON.stringify(mine));
    const p = await patch([{ key: "theme", value: theirs, base_rev: await rev("theme") }]);
    const serverRev = p.json?.results?.[0]?.rev;
    await sleep(800);
    const stillMine = settings(DEV).theme === mine;
    const er = connector(DEV, ["ensure-running"]);
    let listed = null;
    await until(() => (listed = (status(DEV)?.conflicts ?? []).find((c) => c.key === "theme")) !== undefined && status(DEV)?.state === "online", 20000, 100);
    const shown = listed?.local === mine && listed?.server === theirs && listed?.server_rev === serverRev && settings(DEV).theme === mine;
    const hubKept = (await A.call("GET", "/api/v2/prefs")).json?.values?.theme === theirs;
    const res = connector(DEV, ["prefs", "resolve", "--key", "theme", "--use", use]);
    const want = use === "server" ? theirs : mine;
    const settled = await until(async () => settings(DEV).theme === want && (status(DEV)?.conflicts ?? []).length === 0 && (await A.call("GET", "/api/v2/prefs")).json?.values?.theme === want, 6000, 100);
    rounds.push({ use, stop: stop.code, offline, server_change: p.status, still_mine_offline: stillMine, ensure_running: er.json?.running, listed, hub_kept_its_value: hubKept, resolve: res.json?.ok, by: res.json?.by, settled });
    record(`5${use === "server" ? "a" : "b"}. offline edit on d vs a Hub change: listed as a conflict (never chosen silently), resolved with "${use === "server" ? "Use server" : "Use this computer"}"`,
      stop.code === 0 && offline && p.status === 200 && stillMine && shown && hubKept && res.code === 0 && settled, rounds.at(-1));
  }
  metrics.conflict_rounds = rounds;
  record("5c. the desktop loads every applied value without a settings error", (await settingsErrors()).length === 0, "");

  // ===== 6. bytes the sync does not own =====
  const finalText = settingsText(DEV), finalObj = settings(DEV);
  const synced = new Set(["theme", "font_weight", "terminal_line_height", "zoom", "font_size"]);
  const changedOthers = Object.keys(baselineObj).filter((k) => !synced.has(k) && JSON.stringify(baselineObj[k]) !== JSON.stringify(finalObj[k]));
  record("6. settings.json: the unknown key keeps its exact bytes, every other key the sync does not own is unchanged",
    finalText.includes(UNKNOWN) && changedOthers.length === 0, `changed: ${changedOthers.join(",") || "none"}`);

  // ===== 7. audit: keys, never values =====
  const lines = readFileSync(`${APP_HOME}/connector/audit.jsonl`, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l)).filter((l) => /^prefs_/.test(l.kind));
  const kinds = [...new Set(lines.map((l) => `${l.kind}/${l.result}`))];
  const leaks = lines.filter((l) => /moss|paper|graphite|ink|1\.2|600/.test(JSON.stringify(l.detail ?? "")));
  record("7. d's audit has prefs_applied, prefs_published, prefs_conflict and prefs_resolved lines with keys only", ["prefs_applied/ok", "prefs_published/ok", "prefs_conflict/listed", "prefs_resolved/server", "prefs_resolved/local"].every((k) => kinds.includes(k)) && leaks.length === 0, kinds.join(" "));

  // ===== 8. the desktop's own zoom keys: it rewrites settings.json from memory =====
  // app.zoom_in/zoom_out run write_person (src/window.rs): the whole Person from memory, shared keys
  // included. Before its 500 ms reload of a change the connector wrote, that puts the older theme
  // back. The theme's Hub value and rev must stay the web's, no prefs_published line may appear (it
  // would name theme or zoom, or another key the rewrite re-printed), and a stale theme must be
  // listed as a conflict (review S12 round 3; finding 1: also
  // right after a "Use server"). Check 6 ran before: this rewrite re-serializes the unknown member.
  const auditAll = () => readFileSync(`${APP_HOME}/connector/audit.jsonl`, "utf8").split("\n").filter(Boolean).map((l) => JSON.parse(l));
  // Nothing is published at all in this step: the theme comes from the Hub, zoom is device-local, and
  // the rewrite's other shared keys keep their values (an f32 printed back counts as the same number).
  const publishedSince = (from) => auditAll().slice(from).filter((l) => l.kind === "prefs_published");
  const hubPrefs = async () => (await A.call("GET", "/api/v2/prefs")).json ?? {};
  const themeConflict = () => (status(DEV)?.conflicts ?? []).find((c) => c.key === "theme");
  let zoomStep = 1;
  const zoom = async () => { zoomStep = -zoomStep; return app.do(zoomStep < 0 ? "app.zoom_in" : "app.zoom_out", {}); };
  const zoomRounds = [];
  // 8a. Steady state: zoom changes in d's file only.
  {
    const mark = auditAll().length, h0 = await hubPrefs(), z0 = settings(DEV).zoom, theme0 = settings(DEV).theme;
    const z = await zoom();
    const moved = await until(() => settings(DEV).zoom !== z0, 3000, 20);
    await sleep(1500);
    const h1 = await hubPrefs();
    const pub = publishedSince(mark).map((l) => l.detail);
    zoomRounds.push({ round: "steady", zoom_answer_ok: z?.ok !== false, zoom_before: z0, zoom_after: settings(DEV).zoom, theme: settings(DEV).theme, hub_theme: [h1.values?.theme, h1.revs?.theme], published: pub });
    record("8a. the desktop's own zoom key in steady state (it rewrites settings.json from memory): zoom changes on d only; the theme stays (the Hub's value and rev unchanged), nothing published (no key), no conflict",
      z?.ok !== false && moved && settings(DEV).theme === theme0 && h1.values?.theme === h0.values?.theme && h1.revs?.theme === h0.revs?.theme && !("zoom" in (h1.values ?? {})) && pub.length === 0 && !themeConflict(),
      zoomRounds.at(-1));
  }
  // 8b. A web theme change, then the zoom key 0-150 ms after the PATCH answered; a listed stale
  // theme is resolved with "Use server" and the zoom key pressed again at once.
  const settle = async () => {
    for (let i = 0; i < 4 && themeConflict(); i++) {
      connector(DEV, ["prefs", "resolve", "--key", "theme", "--use", "server"]);
      await sleep(1500);
    }
  };
  const theme8 = ["paper", "ink", "graphite", "paper"];
  for (const [i, delay] of [0, 30, 80, 150].entries()) {
    const target = theme8[i];
    const mark = auditAll().length, before = settings(DEV).theme;
    const p = await patch([{ key: "theme", value: target, base_rev: await rev("theme") }]);
    const pr = p.json?.results?.[0];
    if (delay) await sleep(delay);
    const z = await zoom();
    await sleep(2500);
    const conflict = themeConflict(), file = settings(DEV).theme;
    const outcome = file === target && !conflict ? "applied"
      : conflict?.local === before && conflict?.server === target && conflict?.server_rev === pr?.rev && file === before ? "stale_listed" : "other";
    const round = { round: `web change, zoom +${delay} ms`, patch: p.status, rev: pr?.rev, zoom_answer_ok: z?.ok !== false, outcome };
    if (outcome === "stale_listed") {
      // "Use server", then the zoom key at once (before the desktop reloads the file).
      const res = connector(DEV, ["prefs", "resolve", "--key", "theme", "--use", "server"]);
      const z2 = await zoom();
      await sleep(2500);
      const c2 = themeConflict(), f2 = settings(DEV).theme;
      round.after_use_server = { resolve: res.json?.ok === true, zoom_answer_ok: z2?.ok !== false, outcome: f2 === target && !c2 ? "applied" : c2?.local === before && c2?.server === target && f2 === before ? "stale_listed" : "other" };
    }
    await settle();
    const h = await hubPrefs();
    round.hub_theme = [h.values?.theme, h.revs?.theme];
    round.published = publishedSince(mark).map((l) => l.detail);
    round.final = { file: settings(DEV).theme, conflict: themeConflict() ?? null };
    zoomRounds.push(round);
    record(`8b${i + 1}. the zoom key ${delay} ms after a web theme change${round.after_use_server ? " (and again right after Use server)" : ""}: the Hub keeps the web's theme and rev, nothing published (no key), a stale theme only ever listed (${outcome}${round.after_use_server ? `, then ${round.after_use_server.outcome}` : ""})`,
      p.status === 200 && pr?.ok === true && outcome !== "other" && (round.after_use_server?.outcome ?? "applied") !== "other" && (round.after_use_server?.resolve ?? true)
        && h.values?.theme === target && h.revs?.theme === pr.rev && round.published.length === 0
        && round.final.file === target && round.final.conflict === null && !("zoom" in (h.values ?? {})),
      round);
  }
  metrics.desktop_zoom_rounds = zoomRounds;
  metrics.desktop_zoom_stale_listed = zoomRounds.filter((r) => r.outcome === "stale_listed").length + zoomRounds.filter((r) => r.after_use_server?.outcome === "stale_listed").length;
  record("8c. the desktop loads the final theme without a settings error", (await settingsErrors()).length === 0, `stale rewrites listed in step 8: ${metrics.desktop_zoom_stale_listed}`);
} catch (e) {
  record("run", false, e?.stack ?? String(e));
} finally {
  const teardown = [];
  const step = (name, f) => { try { const r = f(); teardown.push({ step: name, exit: r?.status ?? 0 }); } catch (e) { teardown.push({ step: name, error: String(e).slice(0, 160) }); } };
  try { sync?.sock.close(); } catch {}
  for (const dev of paired) step(`connector stop ${dev}`, () => asDevice(dev, [CONN, "--home", homeOf(dev), "stop", "--json"]));
  if (guiStarted) step("desktop stop", () => asDevice(DEV, ["env", `APP=${APP}`, "bash", `${ROOT}/scripts/m06-gui.sh`, "stop", GUI]));
  step("hub stop", () => spawnSync("bash", [SBX, "hub-stop", RUN], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 }));
  for (const dev of [DEV, DEVB]) step(`core stop ${dev}`, () => spawnSync("bash", [SBX, "core-stop", RUN, dev], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 }));
  step("destroy", () => spawnSync("bash", [SBX, "destroy", RUN], { cwd: ROOT, env, encoding: "utf8", timeout: 60000 }));
  step("gui folder removed", () => rmSync(GUI_DIR, { recursive: true, force: true }));
  step("program copies removed", () => { rmSync(APPDIR, { recursive: true, force: true }); rmSync(dirname(GW), { recursive: true, force: true }); });
  try { host.after = JSON.parse(sandbox(["snapshot"])); } catch (e) { host.after = { error: String(e) }; }
  // This script's own process (its shot folder argument names the sandbox root) is not a leftover.
  const left = spawnSync("bash", ["-c", `pgrep -af 'rea-m08-${RUN}-|${SB_ROOT}|Xvfb :${display}' | grep -v -e pgrep -e s12-prefs-e2e.mjs || true`], { encoding: "utf8" }).stdout.trim();
  host.identical = JSON.stringify(host.before) === JSON.stringify(host.after);
  const strictOf = (x) => JSON.stringify({ strict: x?.strict, runtime: x?.person_core_runtime, state: x?.person_core_state });
  host.strict_identical = strictOf(host.before) === strictOf(host.after);
  host.leftover_processes = left ? redact(left).split("\n").length : 0;
  const passed = results.filter((x) => x.result === "PASS").length, failed = results.length - passed;
  const doc = {
    slice: "S12", suite: "scripts/m08/s12-prefs-e2e.mjs", label: "newly executed", started, finished: stamp(),
    command: `M08_SANDBOX_ROOT=<repo>/.tools/m08/s12 node scripts/m08/s12-prefs-e2e.mjs ${port} ${display} <out> [shots]`,
    desktop: "<repo>/target/linux/x86_64-unknown-linux-gnu/release/herdr-app (copied into the sandbox)", connector: process.env.GUI_CONNECTOR ? "<GUI_CONNECTOR> (copied into the sandbox)" : "<repo>/connector/target/debug/herdr-rea-connector (copied into the sandbox)", connector_build: host.connector_build ?? null, gateway: "<repo>/gateway/target/debug/herdr-rea-gateway",
    passed, failed, results, metrics, teardown, host_snapshot_identical: host.identical, person_core_sockets_and_state_unchanged: host.strict_identical, host_snapshot_diff: host.identical ? null : redact(JSON.stringify({ before: host.before, after: host.after })).slice(0, 2000), leftover_processes: host.leftover_processes,
  };
  writeFileSync(out, JSON.stringify(doc, null, 1));
  console.log(`${passed} passed, ${failed} failed; teardown ${JSON.stringify(teardown)}; host snapshot identical: ${host.identical} (person's core: ${host.strict_identical}); leftover processes: ${host.leftover_processes}`);
  process.exit(failed ? 1 : 0);
}
