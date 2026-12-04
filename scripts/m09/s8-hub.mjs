// OpTermix M09 S8: the owner's side of a sandbox Hub for scripts/m09/upgrade.sh. One command per
// call, one JSON object on stdout. The owner's cookie and CSRF token live in $S8_OWNER (a 0600
// file inside the sandbox); the Hub is $S8_HUB (http://127.0.0.1:<port> only).
//
//   setup <setup-token-file>        first owner, sign-in, step-up, desktop connections on
//   hub | devices | machines | sync | inbox | terminals <machine_id>
//   window                          a pairing window: {code}
//   approve <request_id>            {device_id, machine_id}
//   review <machine_id>             accept a newly paired machine
//   cookie-check                    the stored cookie, never renewed: {status} of GET /api/v2/devices
//   attach <core_id> <address> <regex>  a rea-terminal.v2 observer: {pid, created_ms, matched}
//   wait-online <device_id> <ms>    until the Hub lists the device online
//   wait-conn <machine_id> <version> <ms>  until the Hub's sync status shows that machine online with that connector version
import { readFileSync, writeFileSync, existsSync } from "node:fs";

const HUB = process.env.S8_HUB ?? "";
const OWNER = process.env.S8_OWNER ?? "";
// Inside this checkout's .tools/m09/s8, or (scripts/m09/upgrade.ps1 on a GitHub-hosted runner,
// S8_CI=1) inside the runner's temporary folder.
const ownerOk = OWNER.replaceAll("\\", "/").includes("/.tools/m09/s8/")
  || (process.env.S8_CI === "1" && process.env.GITHUB_ACTIONS === "true" && !!process.env.RUNNER_TEMP && OWNER.startsWith(process.env.RUNNER_TEMP));
if (!/^http:\/\/127\.0\.0\.1:\d{4,5}$/.test(HUB) || !ownerOk) {
  console.error("s8-hub: S8_HUB must be http://127.0.0.1:<port> and S8_OWNER inside .tools/m09/s8");
  process.exit(2);
}
const PW = "s8 correct horse battery staple";
const origin = new URL(HUB).origin;
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const load = () => (existsSync(OWNER) ? JSON.parse(readFileSync(OWNER, "utf8")) : { cookie: "", csrf: "" });
const save = (s) => writeFileSync(OWNER, JSON.stringify(s), { mode: 0o600 });
let st = load();

async function call(method, path, body, { cookie = st.cookie, csrf = st.csrf } = {}) {
  const h = { origin };
  if (body !== undefined) h["content-type"] = "application/json";
  if (cookie) h.cookie = cookie;
  if (csrf) h["x-csrf-token"] = csrf;
  const r = await fetch(HUB + path, { method, headers: h, body: body === undefined ? undefined : JSON.stringify(body) });
  let json = null;
  try { json = await r.json(); } catch {}
  return { status: r.status, json, headers: r.headers };
}
async function login() {
  const r = await call("POST", "/api/v1/auth/login", { username: "owner", password: PW }, { cookie: "", csrf: "" });
  st = { cookie: (r.headers.get("set-cookie") || "").split(";")[0], csrf: r.json?.csrf ?? "" };
  save(st);
  return r.status;
}
const reauth = async () => (await call("POST", "/api/v2/auth/reauth", { password: PW })).status;
/** An owner call; a lapsed sign-in is renewed once (not for cookie-check). */
async function owner(method, path, body, stepUp = false) {
  if (!st.cookie) await login();
  if (stepUp) { if ((await reauth()) === 401) { await login(); await reauth(); } }
  let r = await call(method, path, body);
  if (r.status === 401) { await login(); if (stepUp) await reauth(); r = await call(method, path, body); }
  return r;
}
const out = (v) => { console.log(JSON.stringify(v)); };

const [cmd, ...a] = process.argv.slice(2);
switch (cmd) {
  case "setup": {
    const token = readFileSync(a[0], "utf8").trim();
    const r = await call("POST", "/api/v1/setup", { token, username: "owner", password: PW }, { cookie: "", csrf: "" });
    const l = await login();
    const re = await reauth();
    const on = await call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true });
    const hub = (await call("GET", "/api/v2/hub")).json;
    out({ ok: r.status === 200 && l === 200 && re === 200 && on.status === 200, setup: r.status, login: l, reauth: re, connectors: on.status, hub_id: hub?.hub_id, hub_fpr: hub?.hub_fpr ?? hub?.pubkey_fpr ?? null, version: hub?.version });
    break;
  }
  case "hub": out((await call("GET", "/api/v2/hub")).json); break;
  case "devices": out((await owner("GET", "/api/v2/devices")).json); break;
  case "machines": out((await owner("GET", "/api/v2/machines")).json); break;
  case "sync": out((await owner("GET", "/api/v2/sync/status")).json); break;
  case "inbox": out((await owner("GET", "/api/v2/inbox")).json); break;
  case "terminals": out((await owner("GET", `/api/v2/terminals?machine=${encodeURIComponent(a[0])}`)).json); break;
  case "window": {
    const r = await owner("POST", "/api/v2/pairing/windows", undefined, true);
    out({ ok: r.status === 201, status: r.status, code: r.json?.code ?? null });
    break;
  }
  case "approve": {
    const r = await owner("POST", `/api/v2/pairing/requests/${encodeURIComponent(a[0])}/approve`, { fingerprint_confirmed: true }, true);
    out({ ok: r.status === 200, status: r.status, device_id: r.json?.device_id ?? null, machine_id: r.json?.machine_id ?? null });
    break;
  }
  case "review": {
    const r = await owner("POST", `/api/v2/machines/${encodeURIComponent(a[0])}/review`, { accept: true }, true);
    out({ ok: r.status === 200 && r.json?.reviewed === true, status: r.status });
    break;
  }
  case "cookie-check": {
    const r = await call("GET", "/api/v2/devices");
    out({ ok: r.status === 200, status: r.status });
    break;
  }
  case "wait-online": {
    const [dev, ms] = a;
    const end = Date.now() + Number(ms || 20000);
    let d = null;
    while (Date.now() < end) {
      d = ((await owner("GET", "/api/v2/devices")).json ?? []).find((x) => x.device_id === dev);
      if (d?.online === true) break;
      await sleep(300);
    }
    out({ ok: d?.online === true, online: d?.online ?? null, waited_ms: Number(ms || 20000) - Math.max(0, end - Date.now()) });
    break;
  }
  case "wait-conn": {
    // The Hub's own view of a machine's link (from the connector's authenticated hello): online,
    // route connector, and the connector version it reported.
    const [mach, ver, ms] = a;
    const end = Date.now() + Number(ms || 30000);
    let m = null;
    while (Date.now() < end) {
      m = ((await owner("GET", "/api/v2/sync/status")).json?.machines ?? []).find((x) => x.machine_id === mach);
      if (m?.online === true && m?.connector_version === ver) break;
      await sleep(300);
    }
    out({ ok: m?.online === true && m?.connector_version === ver, online: m?.online ?? null, route: m?.route ?? null, protocol: m?.protocol ?? null, connector_version: m?.connector_version ?? null });
    break;
  }
  case "attach": {
    const [core, addr, re] = a;
    if (!st.cookie) await login();
    const ws = new WebSocket(HUB.replace(/^http/, "ws") + `/api/v2/attach/${core}/${addr}?cols=100&rows=30&mode=observe&fit=keep&resumed=0&client_id=cl_${"s8".padEnd(26, "0")}`,
      { protocols: ["rea-terminal.v2"], headers: { origin, cookie: st.cookie } });
    ws.binaryType = "arraybuffer";
    let text = "", hello = null, closed = null;
    const dec = new TextDecoder();
    ws.onmessage = (e) => { if (typeof e.data === "string") { const m = JSON.parse(e.data); if (m.type === "hello") hello = m; } else text += dec.decode(e.data, { stream: true }); };
    ws.onclose = (e) => (closed = e.code);
    ws.onerror = () => {};
    const rx = new RegExp(re, "g");
    const end = Date.now() + 12000;
    let first = 0;
    while (Date.now() < end && closed === null) {
      const n = [...text.matchAll(rx)].length;
      if (n && !first) first = n;
      if (n >= first + 2 && first) break;
      await sleep(100);
    }
    const matches = [...text.matchAll(rx)].length;
    try { ws.close(); } catch {}
    out({ ok: !!hello && matches >= 2, pid: hello?.terminal?.pid ?? null, created_ms: hello?.terminal?.created_ms ?? null, mode: hello?.mode ?? null, machine_id: hello?.terminal?.machine_id ?? null, matches, closed });
    break;
  }
  default:
    console.error("s8-hub: unknown command " + cmd);
    process.exit(2);
}
