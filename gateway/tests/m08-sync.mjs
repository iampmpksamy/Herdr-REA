// HERDR REA M08 S5: end-to-end test of the Hub's sync bus (rea-sync.v1), the Hub-core watcher,
// the machine registry, Hub-core leases (rea-terminal.v1 and v2) and workspace edits on the Hub
// core, against a real sandbox Hub and its sandbox core (vendored herdr-core 0.1.22, session
// rea-m08-<run>-hub) started with scripts/m08-sandbox.sh. Node 22 (built-in fetch and WebSocket).
//
//   M08_SANDBOX_ROOT=<repo>/.tools/m08/s5 node gateway/tests/m08-sync.mjs <port> [out.json]
//
// The core is also read directly (doc.get) through the sandbox device's own `hc connect`, so
// round trips are checked against the authority, not against the Hub's answers. Run sy is
// destroyed at the end. The Hub process is stopped twice: once gracefully (hub-restart) and
// once with SIGKILL (a crash), both on the sandbox Hub's own pid only.
import { execFileSync, spawn } from "node:child_process";
import { existsSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { randomBytes } from "node:crypto";
import { dirname, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const SBX = `${ROOT}/scripts/m08-sandbox.sh`;
const CORE_BIN = `${ROOT}/.tools/vendor-core-linux/0.1.22/herdr-core`;
const SB_ROOT = process.env.M08_SANDBOX_ROOT;
const RUN = "sy";
const [port, out] = process.argv.slice(2);
if (!port || !SB_ROOT) { console.error("usage: M08_SANDBOX_ROOT=<root> m08-sync.mjs <port> [out.json]"); process.exit(2); }
const results = [];
const metrics = {};
const record = (name, ok, detail = "") => {
  results.push({ check: name, result: ok ? "PASS" : "FAIL", detail: String(detail).slice(0, 400) });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? ": " + String(detail).slice(0, 220) : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const now = () => performance.now();
const PW = "correct horse battery staple";
const CROCK = "0123456789abcdefghjkmnpqrstvwxyz";
const crock = (n) => Array.from(randomBytes(n), (b) => CROCK[b & 31]).join("");
const clientId = () => "cl_" + crock(26);
const opId = () => "op_" + crock(26);
const hex = (n) => randomBytes(n).toString("hex");
const until = async (pred, ms = 5000, step = 20) => { const end = Date.now() + ms; while (Date.now() < end) { if (await pred()) return true; await sleep(step); } return !!(await pred()); };

// ---- the sandbox Hub and its core -----------------------------------------------------------------
function sandbox(args, env = {}) {
  return execFileSync("bash", [SBX, ...args], { cwd: ROOT, env: { ...process.env, ...env }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"] });
}

/** The hub device's own `hc connect`, framed (the explicit-session guard re-checked here). */
class CoreClient {
  static async open() {
    const j = JSON.parse(sandbox(["env", RUN, "hub", "--json"]));
    const env = { ...process.env };
    for (const k of Object.keys(env)) if (j.unset.includes(k) || j.unset_prefixes.some((p) => k.startsWith(p))) delete env[k];
    Object.assign(env, j.env);
    if (env.HC_SESSION !== `rea-m08-${RUN}-hub`) throw new Error(`refusing HC_SESSION ${env.HC_SESSION}`);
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

// ---- HTTP and WebSocket clients ---------------------------------------------------------------------
function client(base) {
  const origin = new URL(base).origin;
  const c = { base, origin, cookie: "", csrf: "" };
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
    return { cookie: (r.headers.get("set-cookie") || "").split(";")[0], csrf: r.json?.csrf };
  };
  return c;
}

/** A rea-sync.v1 socket: every message with its arrival time. */
function syncSocket(c, { cookie = c.cookie, originHeader = c.origin } = {}) {
  const headers = { origin: originHeader };
  if (cookie) headers.cookie = cookie;
  const sock = new WebSocket(c.base.replace(/^http/, "ws") + "/api/v2/events", { protocols: ["rea-sync.v1"], headers });
  const s = { sock, msgs: [], closed: null, opened: false };
  sock.onmessage = (e) => { if (typeof e.data === "string") { const m = JSON.parse(e.data); m._at = now(); s.msgs.push(m); } };
  sock.onclose = (e) => (s.closed = e.code);
  sock.onerror = () => {};
  s.open = new Promise((res) => { sock.onopen = () => { s.opened = true; res(true); }; setTimeout(() => res(false), 8000); });
  s.subscribe = (since = null, topics = ["machines", "devices", "workspaces", "terminals", "leases", "inbox", "prefs", "pairing", "sync"]) => sock.send(JSON.stringify({ type: "subscribe", since, topics }));
  s.events = () => s.msgs.filter((m) => m.type === "event");
  s.last = () => { const ev = s.events(); const snap = s.msgs.filter((m) => m.type === "snapshot").at(-1); return ev.length ? { epoch: ev.at(-1).epoch, seq: ev.at(-1).seq } : snap ? { epoch: snap.epoch, seq: snap.seq } : null; };
  s.wait = (pred, ms = 5000) => until(() => s.msgs.some(pred), ms);
  return s;
}

/** A terminal socket (v1 or v2): output text, control messages, close code. */
function termSocket(c, url, protocol, { cookie = c.cookie } = {}) {
  const sock = new WebSocket(c.base.replace(/^http/, "ws") + url, { protocols: [protocol], headers: { origin: c.origin, cookie } });
  sock.binaryType = "arraybuffer";
  const t = { sock, text: "", control: [], closed: null, opened: false };
  const dec = new TextDecoder();
  sock.onmessage = (e) => {
    if (typeof e.data === "string") { const m = JSON.parse(e.data); m._at = now(); t.control.push(m); }
    else t.text += dec.decode(e.data, { stream: true });
  };
  sock.onclose = (e) => (t.closed = e.code);
  sock.onerror = () => {};
  t.open = new Promise((res) => { sock.onopen = () => { t.opened = true; res(true); }; setTimeout(() => res(false), 8000); });
  t.hello = () => t.control.find((m) => m.type === "hello");
  t.lastMode = () => { const c2 = t.control.filter((m) => m.type === "control" || m.type === "hello"); return c2.at(-1); };
  t.until = (pred, ms = 8000) => until(() => pred(t), ms);
  t.type = (s) => sock.send(new TextEncoder().encode(s));
  t.msg = (m) => sock.send(JSON.stringify(m));
  return t;
}

const v1 = (c, address, mode = "", opts = {}) => termSocket(c, `/api/v1/attach/${address}?cols=100&rows=30${mode ? `&mode=${mode}` : ""}`, "rea-terminal.v1", opts);
const v2 = (c, core, address, q, opts = {}) => termSocket(c, `/api/v2/attach/${core}/${address}?${new URLSearchParams(q)}`, "rea-terminal.v2", opts);

async function restartHub(base) {
  sandbox(["hub-restart", RUN]);
  let ok = 0;
  for (let i = 0; i < 100 && ok < 5; i++) {
    try { ok = (await fetch(base + "/api/v1/health")).status === 200 ? ok + 1 : 0; } catch { ok = 0; await sleep(100); }
  }
  if (ok < 5) throw new Error("the Hub did not come back after a restart");
}

let info, core;
const sockets = [];
try {
  info = JSON.parse(sandbox(["hub-start", RUN, String(port)], { REA_HUB_NAME: "S5 Sync Hub", REA_HUB_CONNECTORS: "0" }).trim().split("\n").pop());
  const ws = info.workspace;
  const A = client(info.hub);
  const token = readFileSync(info.setup_token_file, "utf8").trim();
  let r = await A.call("POST", "/api/v1/setup", { token, username: "owner", password: PW }, { cookie: "", csrf: "" });
  const l1 = await A.login(), l2 = await A.login(), l3 = await A.login();
  A.cookie = l1.cookie; A.csrf = l1.csrf;
  const B = client(info.hub); B.cookie = l2.cookie; B.csrf = l2.csrf;
  const C = client(info.hub); C.cookie = l3.cookie; C.csrf = l3.csrf;
  record("sandbox Hub up, owner set up, three sessions", r.status === 200 && !!l1.csrf && !!l2.csrf && !!l3.csrf);
  core = await CoreClient.open();
  const coreId = core.hello.core.id;

  // ======================= registry =======================
  let machines = null;
  await until(async () => { machines = (await A.call("GET", "/api/v2/machines")).json; return Array.isArray(machines) && machines.length >= 1; }, 10000, 100);
  const hubM = (machines || []).find((m) => m.role === "hub-container");
  record("registry: the Hub container core is a machine keyed by its core_id (route hub-core, online, lease enforced)",
    !!hubM && hubM.route === "hub-core" && hubM.core_id === coreId && hubM.state === "online" && hubM.lease_enforced === true && /^mc_[0-9a-hjkmnp-tv-z]{26}$/.test(hubM.machine_id),
    JSON.stringify(hubM ?? machines).slice(0, 300));
  const MID = hubM?.machine_id;
  r = await A.call("PATCH", `/api/v2/machines/${MID}`, { display_name: "S5 Hub core", base_rev: hubM?.rev });
  const r2 = await A.call("PATCH", `/api/v2/machines/${MID}`, { display_name: "stale", base_rev: hubM?.rev });
  const r3 = await A.call("PATCH", `/api/v2/machines/${MID}`, { display_name: "x" }, { csrf: "" });
  record("registry: PATCH is CAS on rev (409 rev_mismatch with current) and needs CSRF",
    r.status === 200 && r.json.display_name === "S5 Hub core" && r2.status === 409 && r2.json?.error?.code === "rev_mismatch" && r2.json?.current?.rev === r.json.rev && r3.status === 403, `${r.status} ${r2.status} ${r3.status}`);

  // ======================= rea-sync.v1: guards and snapshot =======================
  const evil = syncSocket(A, { originHeader: "https://evil.example" });
  const anon = syncSocket(A, { cookie: "" });
  await Promise.all([evil.open, anon.open]);
  await sleep(300);
  record("rea-sync.v1 refuses another Origin and a missing session", !evil.opened && !anon.opened, `evil ${evil.closed} anon ${anon.closed}`);
  const S = syncSocket(A); sockets.push(S);
  await S.open; S.subscribe();
  await S.wait((m) => m.type === "snapshot");
  const snap = S.msgs.find((m) => m.type === "snapshot");
  record("rea-sync.v1 snapshot: schema 1, string epoch, seq, hub, the Hub machine, workspaces, terminals, leases, pairing",
    snap?.schema === 1 && typeof snap.epoch === "string" && Number.isInteger(snap.seq) && snap.hub?.name === "S5 Sync Hub" && snap.machines.some((m) => m.machine_id === MID) &&
    typeof snap.workspaces === "object" && Array.isArray(snap.terminals) && Array.isArray(snap.leases) && "window" in snap.pairing && Math.abs(snap.server_time_ms - Date.now()) < 5000,
    JSON.stringify({ epoch: snap?.epoch, seq: snap?.seq, machines: snap?.machines?.length }));
  const epoch1 = snap.epoch;

  // ======================= terminal lifecycle within 1 s =======================
  const created = [], ended = [];
  const addrs = [];
  for (let i = 0; i < 5; i++) {
    const t0 = now();
    r = await A.call("POST", "/api/v1/terminals", { kind: "shell", cwd: ws, name: `s5life${i}` });
    const a = r.json?.address; addrs.push(a);
    const key = `${coreId}/${a}`;
    const got = await S.wait((m) => m.type === "event" && m.topic === "terminals" && m.key === key && m.op === "upsert" && m.value?.state === "live", 3000);
    const ev = S.msgs.find((m) => m.type === "event" && m.topic === "terminals" && m.key === key && m.op === "upsert");
    created.push(got && ev ? ev._at - t0 : Infinity);
  }
  for (const a of addrs) {
    const key = `${coreId}/${a}`;
    const t0 = now();
    await A.call("DELETE", `/api/v1/terminals/${a}?confirm=end`);
    const isEnd = (m) => m.type === "event" && m.topic === "terminals" && m.key === key && m._at >= t0 && (m.op === "delete" || m.value?.state === "finished");
    const got = await S.wait(isEnd, 3000);
    const ev = S.msgs.find(isEnd);
    ended.push(got && ev ? ev._at - t0 : Infinity);
  }
  metrics.created_ms = created.map((x) => Math.round(x)); metrics.ended_ms = ended.map((x) => Math.round(x));
  const views = S.events().filter((m) => m.topic === "terminals" && m.key === `${coreId}/${addrs[0]}`);
  const v0 = views.find((m) => m.value?.state === "live")?.value;
  record("terminal lifecycle: created and ended events reach a sync client within 1 s (5 + 5 terminals)",
    created.every((x) => x < 1000) && ended.every((x) => x < 1000), `created ${metrics.created_ms.join(",")} ms; ended ${metrics.ended_ms.join(",")} ms`);
  record("terminal events carry a TerminalView: ref, machine_id, core_id, canonical address, pid, lease",
    v0?.ref === `${coreId}/${addrs[0]}` && v0.machine_id === MID && v0.core_id === coreId && /^t[1-9]/.test(v0.address) && v0.pid > 0 && v0.lease?.enforced === true && v0.lease.holder === null, JSON.stringify(v0).slice(0, 300));
  const seqs = S.events().map((m) => m.seq);
  record("events are totally ordered: seq increases by 1 per event on one socket", seqs.length > 5 && seqs.every((s, i) => i === 0 || s === seqs[i - 1] + 1) && seqs[0] === snap.seq + 1 && S.events().every((m) => m.epoch === epoch1), `${seqs[0]}..${seqs.at(-1)}`);

  // ======================= resume inside the epoch =======================
  const cursor = S.last();
  S.sock.close();
  await sleep(200);
  r = await A.call("POST", "/api/v1/terminals", { kind: "shell", cwd: ws, name: "s5resume" });
  const resumeAddr = r.json?.address;
  await sleep(600);
  const S2 = syncSocket(A); sockets.push(S2);
  await S2.open; S2.subscribe(cursor);
  await S2.wait((m) => m.type === "event" && m.key === `${coreId}/${resumeAddr}`, 3000);
  const firstS2 = S2.msgs[0];
  record("resume with since {epoch, seq} in the ring: exactly the missed events, no snapshot, no resync, no duplicate",
    firstS2?.type === "event" && firstS2.seq === cursor.seq + 1 && !S2.msgs.some((m) => m.type === "snapshot" || m.type === "resync") && S2.events().some((m) => m.key === `${coreId}/${resumeAddr}`),
    `cursor ${cursor.seq} first ${firstS2?.type} ${firstS2?.seq}`);
  S2.sock.send(JSON.stringify({ type: "ping" }));
  await S2.wait((m) => m.type === "heartbeat", 2000);
  const hb = S2.msgs.find((m) => m.type === "heartbeat");
  record("ping gets a heartbeat {epoch, seq}", hb?.epoch === epoch1 && hb.seq >= cursor.seq, JSON.stringify(hb));
  const old = S2.last();
  S2.sock.send(JSON.stringify({ type: "subscribe", since: { epoch: epoch1, seq: old.seq + 50 }, topics: ["terminals"] }));
  await S2.wait((m) => m.type === "snapshot", 3000);
  record("a cursor this Hub never sent gets resync gap and a snapshot", S2.msgs.some((m) => m.type === "resync" && m.reason === "gap") && S2.msgs.filter((m) => m.type === "snapshot").length === 1);
  S2.sock.close();

  // ======================= v1 alias bypass (M07 bug) is closed =======================
  r = await A.call("POST", "/api/v1/terminals", { kind: "shell", cwd: ws, name: "s5byp" });
  const byp = r.json?.address;
  const a1 = v1(A, byp); sockets.push(a1);
  await a1.open; await a1.until((t) => !!t.hello());
  const b1 = v1(A, "s5byp"); sockets.push(b1);
  await b1.open; await b1.until((t) => !!t.hello());
  b1.type("touch BYPASS_RAN\r");
  await b1.until((t) => t.control.some((m) => m.type === "error"), 3000);
  await sleep(800);
  record("v1: /attach/tN controls; /attach/<its name> is the same terminal and only watches (alias bypass closed)",
    a1.hello()?.mode === "control" && b1.hello()?.mode === "observe" && b1.hello()?.terminal?.ref === `${coreId}/${byp}` && !existsSync(`${ws}/BYPASS_RAN`),
    `${a1.hello()?.mode} / ${b1.hello()?.mode} file=${existsSync(`${ws}/BYPASS_RAN`)}`);
  a1.type("touch CTL_V1_RAN\r");
  await until(() => existsSync(`${ws}/CTL_V1_RAN`), 3000);
  const c1 = v1(A, "s5byp", "take"); sockets.push(c1);
  await c1.open; await c1.until((t) => !!t.hello());
  await a1.until((t) => t.closed !== null, 3000);
  record("v1: the controller types; take by name moves control off /attach/tN (control message, close 4001)",
    existsSync(`${ws}/CTL_V1_RAN`) && c1.hello()?.mode === "control" && a1.control.some((m) => m.type === "control" && m.mode === "observe") && a1.closed === 4001, `closed ${a1.closed}`);
  const leaseDoc = await core.call("doc.get", { name: "rea.control" });
  const ent = leaseDoc.value?.terminals?.[byp];
  record("v1 leases live in the core's rea.control, keyed by the canonical address", !!ent && ent.holder.kind === "remote" && Object.keys(leaseDoc.value.terminals).every((k) => /^t[1-9]/.test(k)), JSON.stringify(Object.keys(leaseDoc.value?.terminals ?? {})));
  for (const t of [b1, c1]) t.sock.close();
  await until(async () => !(await core.call("doc.get", { name: "rea.control" })).value?.terminals?.[byp], 3000, 100);
  record("v1: closing the controller releases its lease (the next viewer controls, as in M07)", !(await core.call("doc.get", { name: "rea.control" })).value?.terminals?.[byp]);

  // ======================= rea-terminal.v2: take race 50 rounds =======================
  r = await A.call("POST", "/api/v1/terminals", { kind: "shell", cwd: ws, name: "s5race" });
  const race = r.json?.address;
  const cx = clientId(), cy = clientId();
  const X = v2(A, coreId, race, { cols: 80, rows: 24, mode: "observe", fit: "keep", client_id: cx }); sockets.push(X);
  const Y = v2(B, coreId, race, { cols: 80, rows: 24, mode: "observe", fit: "keep", client_id: cy }, { cookie: B.cookie }); sockets.push(Y);
  await Promise.all([X.open, Y.open]);
  await X.until((t) => !!t.hello()); await Y.until((t) => !!t.hello());
  const h = X.hello();
  record("v2 hello: protocol, terminal {core_id, canonical address, machine_id, cols, rows, pid, created_ms}, mode, lease, fit",
    h?.protocol === "rea-terminal.v2" && h.terminal.core_id === coreId && h.terminal.address === race && h.terminal.machine_id === MID && h.terminal.pid > 0 && h.terminal.created_ms > 0 && h.mode === "observe" && h.lease.enforced === true && h.fit === "keep",
    JSON.stringify(h).slice(0, 300));
  let rounds = 0, single = 0, increasing = 0, docOk = 0, lastEpoch = 0, bothWrote = 0;
  const settle = [];
  for (let i = 0; i < 50; i++) {
    // Both observe before every round (the holder releases), so both takes write: a real race
    // between two writers at the Hub, not a holder's no-op take.
    const holderSock = [X, Y].find((t) => t.lastMode()?.mode === "control");
    if (holderSock) {
      holderSock.msg({ type: "release" });
      await until(() => X.lastMode()?.mode === "observe" && Y.lastMode()?.mode === "observe", 3000, 10);
    }
    const ctlBefore = [X.control.length, Y.control.length];
    const t0 = now();
    X.msg({ type: "take" }); Y.msg({ type: "take" });
    let E = null;
    const conv = await until(async () => {
      const g = await A.call("GET", `/api/v2/terminals/${coreId}/${race}`);
      E = g.json?.lease?.epoch ?? null;
      return E !== null && E > lastEpoch && X.lastMode()?.lease?.epoch === E && Y.lastMode()?.lease?.epoch === E;
    }, 5000, 15);
    settle.push(now() - t0);
    rounds++;
    const modes = [X.lastMode()?.mode, Y.lastMode()?.mode];
    if (conv && modes.filter((m) => m === "control").length === 1) single++;
    // Each socket was granted control at least once this round: both takes wrote an epoch.
    if ([X, Y].every((t, k) => t.control.slice(ctlBefore[k]).some((m) => m.type === "control" && m.mode === "control" && m.reason === "granted"))) bothWrote++;
    if (E !== null && E > lastEpoch) increasing++;
    const d = (await core.call("doc.get", { name: "rea.control" })).value;
    const holder = modes[0] === "control" ? cx : cy;
    if (Object.keys(d?.terminals ?? {}).filter((k) => k === race).length === 1 && d.terminals[race].holder.client === holder && d.terminals[race].epoch === E) docOk++;
    lastEpoch = E ?? lastEpoch;
  }
  settle.sort((a, b) => a - b);
  metrics.take_race = { rounds, settle_p50_ms: Math.round(settle[24]), settle_p95_ms: Math.round(settle[47]) };
  metrics.take_race.both_wrote_rounds = bothWrote;
  record("two observing Node clients take at once, 50 rounds: both takes write, exactly one holds after every round", rounds === 50 && single === 50 && bothWrote >= 45,
    `${single}/50 single holder; both wrote in ${bothWrote}/50; settle p50 ${metrics.take_race.settle_p50_ms} ms p95 ${metrics.take_race.settle_p95_ms} ms`);
  record("…epochs strictly increase every round and the core's rea.control names exactly that holder and epoch", increasing === 50 && docOk === 50, `increasing ${increasing}/50, doc ${docOk}/50`);
  record("…demotion and promotion stay in place: neither socket closed", X.closed === null && Y.closed === null && X.control.filter((m) => m.type === "control").length >= 25);
  const ctl = X.lastMode()?.mode === "control" ? X : Y, obs = ctl === X ? Y : X;
  obs.type("touch OBS_V2_RAN\r");
  await sleep(800);
  ctl.type("touch CTL_V2_RAN\r");
  await until(() => existsSync(`${ws}/CTL_V2_RAN`), 3000);
  record("v2: an observer's input never runs (dropped at the Hub, and the core attaches it observe-only); the holder's input arrives", !existsSync(`${ws}/OBS_V2_RAN`) && existsSync(`${ws}/CTL_V2_RAN`));
  // A take through the REST lease route promotes that client's observing stream in place.
  const obsClient = obs === X ? cx : cy, obsHttp = obs === X ? A : B;
  r = await obsHttp.call("POST", `/api/v2/terminals/${coreId}/${race}/lease`, { action: "take", client_id: obsClient, op_id: opId(), issued_at: Date.now() });
  const restEpoch = r.json?.epoch;
  await until(() => obs.lastMode()?.mode === "control" && ctl.lastMode()?.mode === "observe", 3000);
  record("REST lease take: {epoch}; the client's observing stream is promoted, the holder demoted, in place",
    r.status === 200 && restEpoch > lastEpoch && obs.lastMode()?.mode === "control" && obs.lastMode()?.lease?.holder?.you === true && ctl.lastMode()?.mode === "observe" && ctl.lastMode()?.reason === "taken", `${r.status} ${JSON.stringify(r.json)}`);
  obs.msg({ type: "release" });
  await until(() => obs.lastMode()?.mode === "observe" && obs.lastMode()?.reason === "released", 3000);
  const afterRel = (await core.call("doc.get", { name: "rea.control" })).value;
  record("release by the holder: demoted in place, the entry removed from rea.control", obs.lastMode()?.reason === "released" && !afterRel?.terminals?.[race]);
  r = await A.call("POST", `/api/v2/terminals/${coreId}/${race}/lease`, { action: "release", client_id: cx, op_id: opId(), issued_at: Date.now() - 60000, epoch: 1 });
  const r4 = await A.call("POST", `/api/v2/terminals/${coreId}/${race}/lease`, { action: "take", client_id: cx, op_id: opId(), issued_at: Date.now() }, { csrf: "" });
  record("lease route: a stale issued_at is 409 expired; no CSRF is 403", r.status === 409 && r.json?.error?.code === "expired" && r4.status === 403, `${r.status} ${r4.status}`);
  // v1 and v2 share one lease: a v2 holder makes a v1 viewer watch.
  const X2 = v2(A, coreId, race, { cols: 80, rows: 24, mode: "take", fit: "keep", client_id: cx }); sockets.push(X2);
  await X2.open; await X2.until((t) => !!t.hello());
  const v1w = v1(A, race); sockets.push(v1w);
  await v1w.open; await v1w.until((t) => !!t.hello());
  record("v1 and v2 share one LeaseBook: a v2 holder makes a v1 viewer watch", X2.hello()?.mode === "control" && v1w.hello()?.mode === "observe", `${X2.hello()?.mode} / ${v1w.hello()?.mode}`);
  // Only canonical addresses on v2.
  // (Node's WebSocket reports no close code for a refused handshake: "never opened" is the check.)
  const bad = v2(A, coreId, "s5race", { cols: 80, rows: 24, client_id: cx }); sockets.push(bad);
  const badOrigin = termSocket({ ...A, origin: "https://evil.example" }, `/api/v2/attach/${coreId}/${race}?cols=80&rows=24&client_id=${cx}`, "rea-terminal.v2"); sockets.push(badOrigin);
  await Promise.all([bad.open, badOrigin.open]);
  record("v2 refuses a name instead of the canonical tN, and another Origin (the upgrade never happens)", !bad.opened && !bad.hello() && !badOrigin.opened, `name opened=${bad.opened}, origin opened=${badOrigin.opened}`);
  for (const t of [X, Y, X2, v1w]) t.sock.close();

  // ======================= Hub gating of a stale controller (controller_lease ENFORCEMENT 2) =======================
  // B takes through REST with a client that has no stream: the take is announced only after the
  // 2 s grace, so G keeps its non-observe core channel meanwhile. Its input and resizes must be
  // dropped by the Hub itself (the core would apply them).
  r = await A.call("POST", "/api/v1/terminals", { kind: "shell", cwd: ws, name: "s5gate" });
  const gate = r.json?.address;
  const G = v2(A, coreId, gate, { cols: 100, rows: 30, mode: "auto", fit: "reflow", client_id: clientId() }); sockets.push(G);
  await G.open; await G.until((t) => !!t.hello());
  await sleep(300);
  const sizeBefore = await core.call("terminal.get", { terminal: gate });
  const tTake = now();
  r = await B.call("POST", `/api/v2/terminals/${coreId}/${gate}/lease`, { action: "take", client_id: clientId(), op_id: opId(), issued_at: Date.now() });
  G.type("touch GATE_STALE_RAN\r");
  G.msg({ type: "resize", cols: 77, rows: 19 });
  G.msg({ type: "fit", mode: "reflow" });
  await sleep(400);
  const sizeWindow = await core.call("terminal.get", { terminal: gate });
  const stillCtl = G.lastMode()?.mode === "control";
  await G.until((t) => t.lastMode()?.mode === "observe", 5000);
  const demotedAfter = now() - tTake;
  await sleep(500);
  record("a stale controller (REST take by another client, not announced yet) still holds its core channel, but its input and resize are dropped by the Hub",
    r.status === 200 && G.hello()?.mode === "control" && stillCtl && sizeBefore.cols === 100 && sizeBefore.rows === 30 && sizeWindow.cols === 100 && sizeWindow.rows === 30 && !existsSync(`${ws}/GATE_STALE_RAN`),
    `take ${r.status}; size ${sizeBefore.cols}x${sizeBefore.rows} -> ${sizeWindow.cols}x${sizeWindow.rows} in the window; control then: ${stillCtl}; file=${existsSync(`${ws}/GATE_STALE_RAN`)}`);
  metrics.rest_take_without_stream_demoted_ms = Math.round(demotedAfter);
  record("…a take whose client has no stream is announced after the 2 s grace (the holder then demotes, reason taken)",
    G.lastMode()?.mode === "observe" && G.lastMode()?.reason === "taken" && demotedAfter >= 1500 && demotedAfter < 5000, `${Math.round(demotedAfter)} ms`);
  G.sock.close();

  // ======================= workspace round trip on the Hub core =======================
  const S3 = syncSocket(A); sockets.push(S3);
  await S3.open; S3.subscribe(); await S3.wait((m) => m.type === "snapshot");
  const sp = "sp" + hex(16), tb = "tb" + hex(16), pn = "p" + hex(16);
  const startOp = opId();
  const startBody = { op_id: startOp, issued_at: Date.now(), client_id: cx, kind: "shell", cwd: ws, cols: 90, rows: 28,
    place: { new_space: { space_id: sp, name: "S5 Space", folder: ws, tab_id: tb, tab_name: "Main", pane_id: pn } } };
  const t0 = now();
  r = await A.call("POST", `/api/v2/machines/${MID}/terminals`, startBody);
  const started = r.json;
  const startedAddr = started?.ref?.split("/")[1];
  let doc = await core.call("doc.get", { name: "herdr-app" });
  const space = doc.value?.spaces?.find((s) => s.id === sp);
  const tab = space?.tabs?.find((t) => t.id === tb);
  record("web space create (POST /machines/{id}/terminals, place new_space) lands in the core's herdr-app (doc.get)",
    r.status === 200 && started.placed === true && started.space_id === sp && started.tab_id === tb && space?.name === "S5 Space" && space?.folder === ws && JSON.stringify(tab?.root ?? {}).includes(`"${startedAddr}"`),
    `${r.status} ${JSON.stringify(started)} space=${!!space}`);
  const placedView = await until(async () => (await A.call("GET", `/api/v2/terminals/${coreId}/${startedAddr}`)).json?.space_id === sp, 3000, 50);
  const tget = await core.call("terminal.get", { terminal: startedAddr });
  record("the started terminal is labelled (rea.client hub, rea.op, rea.by, herdr.space/tab) and its view is placed",
    placedView && tget.labels?.["rea.client"] === "hub" && tget.labels?.["rea.op"] === startOp && tget.labels?.["rea.by"] === cx && tget.labels?.["herdr.space"] === sp && tget.labels?.["herdr.tab"] === tb, JSON.stringify(tget.labels));
  const wsEv = await S3.wait((m) => m.type === "event" && m.topic === "workspaces" && m.key === MID && m.value?.version === doc.version, 3000);
  const wsAt = S3.msgs.find((m) => m.type === "event" && m.topic === "workspaces" && m.key === MID && m.value?.version === doc.version)?._at;
  metrics.workspace_event_after_create_ms = wsAt ? Math.round(wsAt - t0) : null;
  record("a workspaces event {machine_id, core_id, version, stale, editable} follows the write", wsEv, `version ${doc.version}, ${metrics.workspace_event_after_create_ms} ms after the request`);
  // A client retrying a lost reply sends the same request again.
  r = await A.call("POST", `/api/v2/machines/${MID}/terminals`, startBody);
  const reused = await A.call("POST", `/api/v2/machines/${MID}/terminals`, { ...startBody, cwd: "/" });
  const list = await core.call("terminal.list", { labels: { "rea.op": startOp } });
  record("a repeated op_id gets the stored answer and starts nothing; the same op_id with another body is 422",
    r.status === 200 && r.json?.ref === started.ref && reused.status === 422 && list.terminals.length === 1, `${r.status} ${reused.status} ${list.terminals.length}`);
  let g = await A.call("GET", `/api/v2/machines/${MID}/workspace`);
  const etag = g.headers.get("etag");
  const g304 = await A.call("GET", `/api/v2/machines/${MID}/workspace`, undefined, { headers: { "if-none-match": etag } });
  record("GET workspace: live document, editable, ETag \"<core_id>:<version>\", If-None-Match → 304",
    g.status === 200 && g.json.source === "live" && g.json.editable === true && g.json.version === doc.version && etag === `"${coreId}:${doc.version}"` && g304.status === 304, `${g.status} ${etag} ${g304.status}`);
  const renameOp = opId();
  const body = { op_id: renameOp, issued_at: Date.now(), base_version: doc.version, edits: [{ op: "space.rename", space_id: sp, name: "Renamed S5", expect_name: "S5 Space" }] };
  const t1 = now();
  r = await A.call("POST", `/api/v2/machines/${MID}/workspace/ops`, body);
  doc = await core.call("doc.get", { name: "herdr-app" });
  record("web rename (workspace/ops space.rename) round-trips through doc.get", r.status === 200 && r.json.applied_version === doc.version && r.json.results?.[0]?.outcome === "applied" && doc.value.spaces.find((s) => s.id === sp)?.name === "Renamed S5",
    `${r.status} ${JSON.stringify(r.json)}`);
  const renEv = await S3.wait((m) => m.type === "event" && m.topic === "workspaces" && m.value?.version === doc.version, 3000);
  metrics.workspace_event_after_rename_ms = renEv ? Math.round(S3.msgs.find((m) => m.type === "event" && m.topic === "workspaces" && m.value?.version === doc.version)._at - t1) : null;
  record("…and a workspaces event with the new version reaches the sync client", renEv, `${metrics.workspace_event_after_rename_ms} ms`);
  const again = await A.call("POST", `/api/v2/machines/${MID}/workspace/ops`, body);
  const docAgain = await core.call("doc.get", { name: "herdr-app" });
  record("a repeated op_id returns the stored result and writes nothing", again.status === 200 && again.json.applied_version === r.json.applied_version && docAgain.version === doc.version);
  r = await A.call("POST", `/api/v2/machines/${MID}/workspace/ops`, { op_id: opId(), issued_at: Date.now(), base_version: null, edits: [{ op: "space.rename", space_id: sp, name: "Nope", expect_name: "S5 Space" }] });
  const r5 = await A.call("POST", `/api/v2/machines/${MID}/workspace/ops`, { op_id: opId(), issued_at: Date.now() - 20000, base_version: null, edits: [{ op: "space.rename", space_id: sp, name: "Late" }] });
  const r6 = await A.call("POST", `/api/v2/machines/${MID}/workspace/ops`, { op_id: opId(), issued_at: Date.now(), base_version: null, edits: [{ op: "space.rename", space_id: "sp" + hex(16), name: "Ghost" }] });
  const r7 = await A.call("POST", `/api/v2/machines/${MID}/workspace/ops`, { op_id: opId(), issued_at: Date.now(), base_version: null, edits: [{ op: "space.set_folder", space_id: sp, folder: "/etc" }] });
  const r8 = await A.call("POST", `/api/v2/machines/${MID}/workspace/ops`, { op_id: opId(), issued_at: Date.now(), base_version: null, value: { spaces: [] }, edits: [] });
  const docEnd = await core.call("doc.get", { name: "herdr-app" });
  record("workspace ops refusals: name_changed 409 (current_version), stale issued_at 409 expired, target_missing 409, folder outside roots 403, a whole document 400; nothing written",
    r.status === 409 && r.json?.error?.code === "name_changed" && r.json.error.current_version === doc.version && r5.status === 409 && r5.json?.error?.code === "expired" &&
    r6.status === 409 && r6.json?.error?.code === "target_missing" && r7.status === 403 && r8.status === 400 && docEnd.version === doc.version,
    `${r.status}/${r.json?.error?.code} ${r5.status}/${r5.json?.error?.code} ${r6.status}/${r6.json?.error?.code} ${r7.status} ${r8.status}`);
  // Removal with detach: the terminal keeps running, unplaced, keep=false.
  r = await A.call("POST", `/api/v2/machines/${MID}/workspace/ops`, { op_id: opId(), issued_at: Date.now(), base_version: null, edits: [{ op: "space.remove", space_id: sp, terminals: "detach" }] });
  const parked = await core.call("terminal.get", { terminal: startedAddr });
  doc = await core.call("doc.get", { name: "herdr-app" });
  record("space.remove with detach: the space is gone, the terminal runs on unplaced (labels cleared, keep=false)",
    r.status === 200 && !doc.value.spaces.some((s) => s.id === sp) && parked.state === "live" && parked.pid === tget.pid && !parked.labels?.["herdr.space"] && parked.keep === false,
    `${r.status} state=${parked.state} keep=${parked.keep}`);

  // ======================= Hub restart: new epoch, resync, continuity =======================
  const S4 = syncSocket(A); sockets.push(S4);
  await S4.open; S4.subscribe(); await S4.wait((m) => m.type === "snapshot");
  const before = S4.last();
  const pidBefore = (await core.call("terminal.get", { terminal: race })).pid;
  // An M07 (v1) controller across the restart: its lease must not outlive the process. The Hub
  // logs each removal of a v1 lease an earlier process left: none may follow a graceful stop.
  const orphanLogs = () => (readFileSync(info.log, "utf8").match(/rea-terminal\.v1 connections of an earlier Hub process/g) || []).length;
  const logs0 = orphanLogs();
  r = await A.call("POST", "/api/v1/terminals", { kind: "shell", cwd: ws, name: "s5v1r" });
  const v1r = r.json?.address;
  const v1old = termSocket(A, `/api/v1/attach/${v1r}?cols=100&rows=30`, "rea-terminal.v1"); sockets.push(v1old);
  await v1old.open; await v1old.until((t) => !!t.hello());
  await restartHub(info.hub);
  await until(() => S4.closed !== null, 3000);
  await until(() => v1old.closed !== null, 3000);
  const leftAfterStop = (await core.call("doc.get", { name: "rea.control" })).value?.terminals?.[v1r];
  const v1back = termSocket(A, `/api/v1/attach/${v1r}?cols=100&rows=30&resumed=true`, "rea-terminal.v1"); sockets.push(v1back);
  await v1back.open; await v1back.until((t) => !!t.hello());
  const logs1 = orphanLogs();
  record("v1 across a graceful Hub restart: the closed controller's lease is released before the Hub exits (nothing left for the next process to remove); the M07 client reconnecting (resumed=true, auto) controls again",
    v1old.hello()?.mode === "control" && !leftAfterStop && logs1 === logs0 && v1back.hello()?.mode === "control", `before ${v1old.hello()?.mode}; entry left: ${!!leftAfterStop}; orphan removals logged ${logs1 - logs0}; after ${v1back.hello()?.mode}`);
  const S5 = syncSocket(A); sockets.push(S5);
  await S5.open; S5.subscribe(before);
  await S5.wait((m) => m.type === "snapshot", 5000);
  const resync = S5.msgs.find((m) => m.type === "resync");
  const snap2 = S5.msgs.find((m) => m.type === "snapshot");
  record("Hub restart: the old socket closes (1001); resuming with the old cursor gives resync epoch and a snapshot with a new epoch",
    S4.closed === 1001 && resync?.reason === "epoch" && snap2 && snap2.epoch !== before.epoch && S5.msgs.indexOf(resync) < S5.msgs.indexOf(snap2), `close ${S4.closed}; ${before.epoch} -> ${snap2?.epoch}`);
  const raceRef = `${coreId}/${race}`;
  const cont = await until(() => S5.msgs.some((m) => (m.type === "snapshot" && m.terminals.some((t) => t.ref === raceRef && t.pid === pidBefore)) || (m.type === "event" && m.key === raceRef && m.value?.pid === pidBefore)), 5000);
  record("after the restart the same terminal (same pid) is in the new snapshot or follows at once", cont, `pid ${pidBefore}`);

  // ======================= a Hub crash with a v1 controller =======================
  // SIGKILL: no socket closes cleanly, the v1 entry stays in rea.control; the next Hub process
  // removes it on its first read, so the M07 client controls again at once (no 30 s grace).
  const pidFile = resolve(info.data, "..", "gw.pid");
  const hubPid = Number(readFileSync(pidFile, "utf8").trim());
  const cmd = readFileSync(`/proc/${hubPid}/cmdline`, "utf8");
  const env = readFileSync(`/proc/${hubPid}/environ`, "utf8").split("\0");
  const xdg = env.find((e) => e.startsWith("XDG_RUNTIME_DIR="))?.slice(16) ?? "";
  if (!(cmd.includes("optermix-hub") || cmd.includes("herdr-rea-gateway")) || !resolve(xdg).startsWith(resolve(SB_ROOT) + sep)) throw new Error("refusing: the pid is not this sandbox's Hub");
  const v1crashOld = v1back;
  const tCrash = Date.now();
  process.kill(hubPid, "SIGKILL");
  await until(() => v1crashOld.closed !== null, 3000);
  const orphan = (await core.call("doc.get", { name: "rea.control" })).value?.terminals?.[v1r];
  await restartHub(info.hub);
  const v1crash = termSocket(A, `/api/v1/attach/${v1r}?cols=100&rows=30&resumed=true`, "rea-terminal.v1"); sockets.push(v1crash);
  await v1crash.open; await v1crash.until((t) => !!t.hello());
  const afterCrash = (await core.call("doc.get", { name: "rea.control" })).value?.terminals?.[v1r];
  const logs2 = orphanLogs();
  record("v1 across a Hub crash (SIGKILL): the orphaned v1 entry is removed on the next Hub's first read; the reconnecting M07 client controls",
    !!orphan && /\(v1\)$/.test(orphan.holder.label) && logs2 === logs1 + 1 && v1crash.hello()?.mode === "control" && !!afterCrash && afterCrash.holder.client !== orphan.holder.client,
    `orphan ${!!orphan} (${orphan?.holder?.label}); removals logged ${logs2 - logs1}; reconnect ${v1crash.hello()?.mode} ${Date.now() - tCrash} ms after the kill`);
  v1crash.sock.close();

  // ======================= TM-12, TM-20, 4429: guards of the S5 sockets and routes =======================
  // A start whose reply is "lost": the identical body is sent again more than 15 s later (below).
  const lateOp = { op_id: opId(), issued_at: Date.now(), client_id: clientId(), kind: "shell", cwd: ws, cols: 80, rows: 24, place: { none: {} } };
  const lateFirst = await A.call("POST", `/api/v2/machines/${MID}/terminals`, lateOp);
  // TM-12: revoking session B closes its sync socket and its v2 terminal socket with 4401 within 30 s.
  const SB = syncSocket(B); sockets.push(SB);
  const VB = v2(B, coreId, race, { cols: 80, rows: 24, mode: "observe", fit: "keep", client_id: clientId() }, { cookie: B.cookie }); sockets.push(VB);
  await Promise.all([SB.open, VB.open]);
  SB.subscribe(); await SB.wait((m) => m.type === "snapshot"); await VB.until((t) => !!t.hello());
  const bSessions = (await B.call("GET", "/api/v1/sessions")).json?.sessions ?? [];
  const bId = bSessions.find((x) => x.current)?.id;
  const tRevoke = now();
  const rv = await A.call("DELETE", `/api/v1/sessions/${bId}`);
  // Meanwhile, with session C:
  // the per-session cap on sync sockets (8): a 9th closes with 4429;
  const capped = [];
  for (let i = 0; i < 9; i++) { const k = syncSocket(C); sockets.push(k); capped.push(k); }
  await Promise.all(capped.map((k) => k.open));
  // The nine upgrades race, so which one the Hub refuses depends on arrival order: exactly one
  // of the nine must close with 4429 and the other eight must stay open.
  await until(() => capped.some((k) => k.closed !== null), 3000);
  await sleep(300);
  const cappedClosed = capped.filter((k) => k.closed !== null);
  record("rea-sync.v1: of nine sockets of one session exactly one closes with 4429; eight stay open", cappedClosed.length === 1 && cappedClosed[0].closed === 4429, `closed ${cappedClosed.map((k) => k.closed).join(",") || "none"}; open ${capped.filter((k) => k.closed === null).length}/9`);
  for (const k of capped) k.sock.close();
  await until(() => capped.every((k) => k.closed !== null), 3000);
  await sleep(300);
  // a client sending faster than 10 messages a second (burst 20) closes with 4429;
  const RL = syncSocket(C); sockets.push(RL);
  await RL.open;
  for (let i = 0; i < 40; i++) RL.sock.send(JSON.stringify({ type: "ping" }));
  await until(() => RL.closed !== null, 3000);
  record("rea-sync.v1: 40 messages at once close the socket with 4429 (rate)", RL.closed === 4429, `close ${RL.closed}`);
  // TM-20: a sync message over 64 KiB closes with 4413, a v2 terminal frame over 65 KiB too.
  const BIG = syncSocket(C); sockets.push(BIG);
  await BIG.open;
  BIG.sock.send("x".repeat(65 * 1024));
  await until(() => BIG.closed !== null, 3000);
  const VBIG = v2(C, coreId, race, { cols: 80, rows: 24, mode: "observe", fit: "keep", client_id: clientId() }, { cookie: C.cookie }); sockets.push(VBIG);
  await VBIG.open; await VBIG.until((t) => !!t.hello());
  VBIG.sock.send(new Uint8Array(70 * 1024));
  await until(() => VBIG.closed !== null, 3000);
  record("TM-20: a 65 KiB sync message closes with 4413; a 70 KiB rea-terminal.v2 frame closes with 4413", BIG.closed === 4413 && VBIG.closed === 4413, `sync ${BIG.closed}; v2 ${VBIG.closed}`);
  // TM-20: over-limit bodies are 413 too_large; a request without a session is refused before its body is read.
  const raw = async (path, size, headers) => {
    const res = await fetch(info.hub + path, { method: "POST", headers: { "content-type": "application/json", ...headers }, body: "x".repeat(size) });
    let j = null; try { j = await res.json(); } catch {}
    return { status: res.status, code: j?.error?.code ?? null };
  };
  const owner = { origin: C.origin, cookie: C.cookie, "x-csrf-token": C.csrf };
  const opsBig = await raw(`/api/v2/machines/${MID}/workspace/ops`, 1.25 * 1024 * 1024 + 1, owner);
  const leaseBig = await raw(`/api/v2/terminals/${coreId}/${race}/lease`, 256 * 1024 + 1, owner);
  const startBig = await raw(`/api/v2/machines/${MID}/terminals`, 256 * 1024 + 1, owner);
  const anonBig = await raw(`/api/v2/machines/${MID}/workspace/ops`, 1024 * 1024, { origin: C.origin });
  const patchBig = await fetch(info.hub + `/api/v2/machines/${MID}`, { method: "PATCH", headers: { "content-type": "application/json", ...owner }, body: "x".repeat(256 * 1024 + 1) });
  record("TM-20: 1.25 MiB + 1 to workspace/ops, 256 KiB + 1 to the lease and terminal routes are 413 too_large, PATCH machines 413; no session is 401 before the body is read",
    opsBig.status === 413 && opsBig.code === "too_large" && leaseBig.status === 413 && leaseBig.code === "too_large" && startBig.status === 413 && startBig.code === "too_large" && patchBig.status === 413 && anonBig.status === 401,
    `ops ${opsBig.status}/${opsBig.code} lease ${leaseBig.status}/${leaseBig.code} start ${startBig.status}/${startBig.code} patch ${patchBig.status} anon ${anonBig.status}`);
  // Back to the revoked session B.
  await until(() => SB.closed !== null && VB.closed !== null, 36000, 200);
  const revokedIn = now() - tRevoke;
  metrics.revoked_sockets_closed_ms = Math.round(revokedIn);
  record("TM-12: revoking a session closes its rea-sync.v1 and rea-terminal.v2 sockets with 4401 within 30 s",
    rv.status === 200 && rv.json?.revoked === true && SB.closed === 4401 && VB.closed === 4401 && revokedIn <= 31000, `sync ${SB.closed}, v2 ${VB.closed} after ${Math.round(revokedIn)} ms`);
  // The lost-reply retry, well over 15 s after issued_at: the stored answer, nothing started twice.
  while (Date.now() - lateOp.issued_at < 16500) await sleep(250);
  const lateAgain = await A.call("POST", `/api/v2/machines/${MID}/terminals`, lateOp);
  const lateList = await core.call("terminal.list", { labels: { "rea.op": lateOp.op_id } });
  const freshLate = await A.call("POST", `/api/v2/machines/${MID}/terminals`, { ...lateOp, op_id: opId() });
  record("op_log: the identical body sent again more than 15 s after issued_at gets the stored answer (one terminal); a new op_id that late is 409 expired",
    lateFirst.status === 200 && lateAgain.status === 200 && lateAgain.json?.ref === lateFirst.json?.ref && lateList.terminals.length === 1 && freshLate.status === 409 && freshLate.json?.error?.code === "expired",
    `${lateFirst.status} -> ${lateAgain.status} after ${Date.now() - lateOp.issued_at} ms; terminals ${lateList.terminals.length}; new op ${freshLate.status}`);
} catch (e) {
  record("test run", false, e.stack || String(e));
  try { if (info) console.error(`--- ${info.log} (tail)\n` + readFileSync(info.log, "utf8").split("\n").slice(-25).join("\n")); } catch {}
} finally {
  for (const s of sockets) { try { s.sock.close(); } catch {} }
  if (core) core.close();
  try { sandbox(["destroy", RUN]); } catch (e) { record(`destroy ${RUN}`, false, String(e)); }
}

const failed = results.filter((x) => x.result === "FAIL");
console.log(`\n${results.length - failed.length} pass, ${failed.length} fail`);
console.log(JSON.stringify(metrics));
if (out) writeFileSync(out, JSON.stringify({ results, metrics }, null, 2) + "\n");
process.exit(failed.length ? 1 : 0);
