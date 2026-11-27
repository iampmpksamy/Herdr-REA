// HERDR REA M08 S13: machine import, duplicates and the migration review, end to end, with the
// sshd fixture (scripts/m06-ssh-fixture.sh, one container), a real sandbox Hub
// (gateway/target/debug/herdr-rea-gateway) and a sandbox desktop (its own vendored herdr-core
// 0.1.22 and the REAL connector, connector/target/debug/herdr-rea-connector or REA_S13_CONNECTOR).
//
//   M08_SANDBOX_ROOT=<repo>/.tools/m08/s13 node gateway/tests/m08-machines.mjs \
//     <hub port> <fixture container> <fixture port> <hub ssh dir> <desk ssh dir> [out.json]
//
// <hub ssh dir> and <desk ssh dir> each hold an isolated ssh wrapper (bin/ssh: `ssh -F config`),
// its config (StrictHostKeyChecking yes, the fixture's test key, never ~/.ssh) and known_hosts:
// the Hub's starts empty (the Hub must trust the key only through the owner's confirmation), the
// desktop's holds the fixture's key (as a person who used ssh there before). The Hub runs with the
// first on PATH, the desktop core with the second.
//
// Checks (MILESTONE-08-PLAN gate 10, TM-18, open items 9 and 12): the host key preview and the
// confirmation (none: 422; another fingerprint: 409; the confirmed key written to known_hosts);
// the same server seen through the desktop and through the Hub is `certain` by core id (linked);
// the same host with another core (another hc session there) is only `possible` and never merged
// or linked automatically; a forgotten Hub-SSH machine comes back as `pending_review` and is never
// bound until the review (then its terminals are read again); a forgotten desktop machine comes
// back as `pending_review` with the same id when its connector reconnects, and its review preview
// shows its spaces, live terminals, space names used elsewhere and the preferences it sets
// otherwise; an alias that answers with a wiped core is held (`identity_conflict`, never bound)
// until the rebind; a changed host key is refused (the machine goes unreachable, nothing
// reconnects, known_hosts is never touched, adding the new key is 409). S13 review (finding 3): an
// import `add_to_hub` that reaches another core than the sighting names is undone (409
// core_mismatch, no alias left on the Hub core, no row); the same server added under a second
// spelling of its target (`fxalias`, a Host entry of the Hub's ssh config) is refused by herdr-core
// itself (already_added); a known server whose name the Hub core lost, added under another name,
// is undone by the Hub (409 already_known); after the rebind the Hub core has exactly one name for
// the server. S13 review round 2: an add that fails after its key was confirmed takes back the key
// it appended (finding 5); an import `add_to_hub` names the target and core it was checked for and
// is refused (409 sighting_changed) for another target (finding 1); a rebind to the core a wiped
// machine waits for is refused while its host key changed (409 host_key_changed, the Hub core and
// known_hosts unchanged; finding 9).
import { execFileSync, spawn } from "node:child_process";
import { randomBytes, createHash } from "node:crypto";
import { existsSync, mkdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join, resolve, sep } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "../..");
const SBX = `${ROOT}/scripts/m08-sandbox.sh`;
const FIXTURE = `${ROOT}/scripts/m06-ssh-fixture.sh`;
const CORE_BIN = `${ROOT}/.tools/vendor-core-linux/0.1.22/herdr-core`;
const CONN_BIN = process.env.REA_S13_CONNECTOR || `${ROOT}/connector/target/debug/herdr-rea-connector`;
const SB_ROOT = process.env.M08_SANDBOX_ROOT;
const RUN = "mc";
const [port, CONTAINER, FPORT, HUB_SSH, DESK_SSH, out] = process.argv.slice(2);
if (!port || !SB_ROOT || !CONTAINER || !FPORT || !HUB_SSH || !DESK_SSH) {
  console.error("usage: M08_SANDBOX_ROOT=<root> m08-machines.mjs <port> <container> <fixture port> <hub ssh dir> <desk ssh dir> [out.json]");
  process.exit(2);
}
if (!/^rea-m06-[a-z0-9-]+$/.test(CONTAINER)) throw new Error("the fixture container must be rea-m06-*");
const TARGET = `rea@127.0.0.1:${FPORT}`;
const results = [];
const metrics = {};
const redact = (s) => String(s).split(ROOT).join("<repo>").split(process.env.HOME || "\u0000").join("~");
const record = (name, ok, detail = "") => {
  detail = redact(detail);
  results.push({ check: name, result: ok ? "PASS" : "FAIL", detail: String(detail).slice(0, 500) });
  console.log(`${ok ? "PASS" : "FAIL"}  ${name}${detail ? ": " + String(detail).slice(0, 240) : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const PW = "correct horse battery staple";
const CROCK = "0123456789abcdefghjkmnpqrstvwxyz";
const crock = (n) => Array.from(randomBytes(n), (b) => CROCK[b & 31]).join("");
const until = async (pred, ms = 5000, step = 250) => { const end = Date.now() + ms; while (Date.now() < end) { if (await pred()) return true; await sleep(step); } return !!(await pred()); };
const sha = (p) => createHash("sha256").update(readFileSync(p)).digest("hex");
/** The names the Hub's own core lists for its machines. */
const hubAliases = async () => ((await coreH.call("machine.list")).machines ?? []).map((m) => m.name);
const pathWith = (dir) => `${dir}/bin:${process.env.PATH}`;

// ---- the sandbox -------------------------------------------------------------------------------------
function sandbox(args, env = {}) {
  return execFileSync("bash", [SBX, ...args], { cwd: ROOT, env: { ...process.env, ...env }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 90000 });
}
const devEnvs = {};
function devEnv(dev) {
  if (!devEnvs[dev]) devEnvs[dev] = JSON.parse(sandbox(["env", RUN, dev, "--json"]));
  return devEnvs[dev];
}
/** The desktop core's own CLI (as that device; the core dials with the desktop's ssh wrapper). */
function hcDesk(args) {
  let text = "", code = 0;
  try {
    text = execFileSync("bash", [SBX, "hc", RUN, "d1", ...args], { cwd: ROOT, env: { ...process.env, PATH: pathWith(DESK_SSH) }, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 90000 });
  } catch (e) { text = (e.stdout?.toString() ?? "") + (e.stderr?.toString() ?? ""); code = e.status ?? -1; }
  let json = null;
  try { json = JSON.parse(text.trim().split("\n").pop()); } catch {}
  return { code, json, text };
}
const appHome = () => `${SB_ROOT}/${RUN}/d1/apphome`;
const userHome = () => `${SB_ROOT}/${RUN}/d1-userhome`;
/** One connector command as device d1 (a throwaway HOME, SHELL=/bin/bash: no shell files of the person). */
function connector(args) {
  let text = "", code = 0;
  mkdirSync(appHome(), { recursive: true }); mkdirSync(userHome(), { recursive: true });
  try {
    text = execFileSync("bash", [SBX, "exec", RUN, "d1", "env", `HOME=${userHome()}`, "SHELL=/bin/bash", CONN_BIN, "--home", appHome(), "--session", devEnv("d1").env.HC_SESSION, "--hc", devEnv("d1").hc, ...args, "--json"],
      { cwd: ROOT, encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 30000 });
  } catch (e) { text = e.stdout?.toString() ?? ""; code = e.status ?? -1; }
  let json = null;
  try { json = JSON.parse(text.trim().split("\n").pop()); } catch {}
  return { code, json };
}
/** Inside the fixture container, as its user (the disposable remote machine). */
const remote = (cmd) => execFileSync("docker", ["exec", "-u", "rea", CONTAINER, "sh", "-c", cmd], { encoding: "utf8", timeout: 30000 });
const fixtureFpr = () => execFileSync("docker", ["exec", CONTAINER, "ssh-keygen", "-lf", "/keys/ssh_host_ed25519_key.pub"], { encoding: "utf8" }).split(/\s+/)[1];

/** A device's own `hc connect`, framed (explicit session re-checked). */
class CoreClient {
  static async open(dev) {
    const j = devEnv(dev);
    const env = { ...process.env };
    for (const k of Object.keys(env)) if (j.unset.includes(k) || j.unset_prefixes.some((p) => k.startsWith(p))) delete env[k];
    Object.assign(env, j.env);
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
  async setDoc(name, value) {
    const cur = await this.call("doc.get", { name });
    return this.call("doc.set", { name, version: cur.version ?? 0, value });
  }
  close() { try { this.proc.kill(); } catch {} }
}

// ---- the owner's HTTP client ------------------------------------------------------------------------
function client(base) {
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
    return { status: r.status, json };
  };
  c.login = async () => {
    const r = await fetch(base + "/api/v1/auth/login", { method: "POST", headers: { origin, "content-type": "application/json" }, body: JSON.stringify({ username: "owner", password: PW }) });
    c.cookie = (r.headers.get("set-cookie") || "").split(";")[0]; c.csrf = (await r.json())?.csrf;
    return r.status;
  };
  c.reauth = async () => (await c.call("POST", "/api/v2/auth/reauth", { password: PW })).status;
  return c;
}

let info, coreD, coreH;
const started = new Date().toISOString();
const hubKnown = `${HUB_SSH}/known_hosts`;
try {
  if (!existsSync(CONN_BIN)) throw new Error(`no connector binary at ${CONN_BIN}`);
  try { sandbox(["destroy", RUN]); } catch {}
  info = JSON.parse(sandbox(["hub-start", RUN, String(port)], { PATH: pathWith(HUB_SSH), REA_HUB_CONNECTORS: "1", REA_HUB_NAME: "S13 Hub", SHELL: `${ROOT}/scripts/m08/neutral-shell.sh` }).trim().split("\n").pop());
  const A = client(info.hub);
  const token = readFileSync(info.setup_token_file, "utf8").trim();
  let r = await fetch(info.hub + "/api/v1/setup", { method: "POST", headers: { origin: A.origin, "content-type": "application/json" }, body: JSON.stringify({ token, username: "owner", password: PW }) });
  const lst = await A.login();
  const re = await A.reauth();
  const on = await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true });
  const hubM = async () => (await A.call("GET", "/api/v2/machines")).json ?? [];
  await until(async () => (await hubM()).some((m) => m.route === "hub-core" && m.state === "online"), 20000);
  record("sandbox Hub up (its ssh: the isolated wrapper, known_hosts empty): owner, step-up, connectors on",
    r.status === 200 && lst === 200 && re === 200 && on.status === 200 && readFileSync(hubKnown, "utf8") === "", `${r.status} ${lst} ${re} ${on.status}`);
  const keyFpr = fixtureFpr();

  // ======================= host key preview and confirmation (open item 12, TM-18) =================
  r = await A.call("POST", "/api/v2/machines/host-key", { target: TARGET });
  const pv = r.json;
  record("host-key preview: the key the machine shows (as ssh-keygen -lf prints it inside the container), unknown to the Hub, StrictHostKeyChecking on",
    r.status === 200 && pv?.fingerprint === keyFpr && pv?.trust === "unknown" && pv?.known_as === `[127.0.0.1]:${FPORT}` && pv?.key_type === "ssh-ed25519" && pv?.strict === "true" && pv?.known?.length === 0,
    `${r.status} ${pv?.fingerprint} ${pv?.trust} ${pv?.known_as} ${pv?.strict}`);
  const knownBefore = sha(hubKnown);
  r = await A.call("POST", "/api/v2/machines", { target: TARGET, name: "fx" });
  const noFpr = r;
  r = await A.call("POST", "/api/v2/machines", { target: TARGET, name: "fx", host_key_fpr_confirmed: true });
  record("TM-18: adding without a confirmed fingerprint (none, or `true`) is 422 fingerprint_required; known_hosts untouched, nothing added",
    noFpr.status === 422 && noFpr.json?.error?.code === "fingerprint_required" && r.status === 422 && r.json?.error?.code === "fingerprint_required" && sha(hubKnown) === knownBefore && !(await hubM()).some((m) => m.route === "hub-ssh"),
    `${noFpr.status} ${noFpr.json?.error?.code} / ${r.status} ${r.json?.error?.code}`);
  r = await A.call("POST", "/api/v2/machines", { target: TARGET, name: "fx", host_key_fpr_confirmed: "SHA256:NIOG5/RC/oATynQz0KrmdEyjezpFi0VQTJ66Ichu+2o" });
  record("another fingerprint than the machine shows is 409 fingerprint_mismatch; known_hosts untouched",
    r.status === 409 && r.json?.error?.code === "fingerprint_mismatch" && r.json?.fingerprint === keyFpr && sha(hubKnown) === knownBefore, `${r.status} ${r.json?.error?.code}`);
  let t0 = Date.now();
  r = await A.call("POST", "/api/v2/machines", { target: TARGET, name: "fx", host_key_fpr_confirmed: keyFpr });
  const FX = r.json?.machine_id, CX = r.json?.core_id;
  metrics.add_ms = Date.now() - t0;
  const known = readFileSync(hubKnown, "utf8");
  record("adding with the confirmed fingerprint: a hub-ssh row, and exactly that key written to the Hub's known_hosts",
    r.status === 200 && r.json?.route === "hub-ssh" && /^[0-9a-f]{32}$/.test(CX ?? "") && known.trim().split("\n").length === 1 && known.startsWith(`[127.0.0.1]:${FPORT} ssh-ed25519 `),
    `${r.status} ${r.json?.route} ${r.json?.state} ${metrics.add_ms} ms`);
  record("the add is bound at once (online within 10 s)", await until(async () => (await A.call("GET", `/api/v2/machines/${FX}`)).json?.state === "online", 10000), "");
  r = await A.call("POST", "/api/v2/machines/host-key", { target: TARGET });
  record("host-key preview now says trusted", r.json?.trust === "trusted" && r.json?.known?.[0]?.fingerprint === keyFpr, `${r.json?.trust}`);
  // A terminal on the Hub-SSH machine (routed through the Hub core).
  const hubNow = async () => (await A.call("GET", "/api/v2/hub")).json.server_time_ms;
  const start = async (mid) => A.call("POST", `/api/v2/machines/${mid}/terminals`, { op_id: "op_" + crock(26), issued_at: await hubNow(), client_id: "cl_" + crock(26), kind: "shell", cols: 100, rows: 30, place: { none: {} } });
  r = await start(FX);
  const T1 = r.json?.ref;
  record("a terminal starts on the Hub-SSH machine (routed through the Hub core)", r.status === 200 && T1?.startsWith(`${CX}/`), `${r.status} ${T1 ?? JSON.stringify(r.json)}`);
  await until(async () => ((await A.call("GET", `/api/v2/terminals?machine=${FX}`)).json ?? []).some((t) => t.ref === T1), 8000);

  // ======================= the desktop: pair its connector, review =================================
  sandbox(["core-start", RUN, "d1"], { PATH: pathWith(DESK_SSH) });
  coreD = await CoreClient.open("d1");
  const CD = coreD.hello.core.id;
  // Its layout (two spaces; one named like a space of the Hub's own core) and its settings.
  coreH = await CoreClient.open("hub");
  await coreH.setDoc("herdr-app", { spaces: [{ id: "sp" + "1".repeat(32), name: "API", tabs: [] }] });
  await coreD.setDoc("herdr-app", JSON.parse(readFileSync(`${ROOT}/protocol/rea-protocol/fixtures/herdr-app/desktop-split.json`, "utf8")));
  const deskDoc = (await coreD.call("doc.get", { name: "herdr-app" })).value;
  await coreD.call("terminal.run", { argv: ["sh", "-c", "sleep 3600"], cwd: devEnv("d1").env.HERDR_APP_HOME, name: "s13live", keep: true, size: { cols: 80, rows: 24 } });
  const deskSpaces = (deskDoc.spaces ?? []).map((s) => s.name);
  mkdirSync(appHome(), { recursive: true });
  writeFileSync(`${appHome()}/settings.json`, JSON.stringify({ theme: "moss", zoom: 1.0, font_ligatures: false, terminal_line_height: 1.0 }, null, 2) + "\n");
  const hubRow = (await hubM()).find((m) => m.route === "hub-core");
  const win = await A.call("POST", "/api/v2/pairing/windows");
  const pair = connector(["pair", "--hub", info.hub, "--code", win.json?.code ?? "", "--name", "S13 Desk", "--key-store", "file", "--allow-insecure-loopback"]);
  const ap = await A.call("POST", `/api/v2/pairing/requests/${pair.json?.request_id}/approve`, { fingerprint_confirmed: true });
  const MD = ap.json?.machine_id;
  connector(["policy", "set", "sync.prefs=true", "sync.theme=true"]);
  await until(() => connector(["status"]).json?.state === "online", 30000, 400);
  await until(async () => (await A.call("GET", `/api/v2/machines/${MD}`)).json?.state === "pending_review", 15000);
  r = await A.call("GET", `/api/v2/machines/${MD}/review-preview`);
  const p1 = r.json;
  record("a newly paired desktop's review preview: its spaces and live terminals (from its link, not bound), the space name the Hub's core uses too, the theme it sets otherwise than the Hub",
    r.status === 200 && p1?.source === "live" && p1?.spaces?.length === deskSpaces.length && p1?.spaces?.every((s, i) => s.name === deskSpaces[i]) && p1?.prefs_known === true &&
      p1?.prefs_differences?.some((d) => d.key === "theme" && d.here === "moss" && d.hub === null) && JSON.stringify(p1?.conflicting_space_names) === JSON.stringify(["api"]) &&
      p1?.terminals_live === 1 &&
      // The sandbox Hub runs on this same host: its own row shares the desktop's host name (a hint
      // only; another core, never merged automatically).
      p1?.duplicates?.every((x) => x.reason === "same_hostname" && x.machine_id === hubRow?.machine_id),
    JSON.stringify({ spaces: p1?.spaces?.map((s) => s.name), live: p1?.terminals_live, names: p1?.conflicting_space_names, prefs: p1?.prefs_differences, duplicates: p1?.duplicates }));
  r = await A.call("POST", `/api/v2/machines/${MD}/review`, { accept: true });
  record("the owner accepts the desktop; it goes online", r.status === 200 && (await until(async () => (await A.call("GET", `/api/v2/machines/${MD}`)).json?.state === "online", 15000)), `${r.status}`);

  // ======================= certain: the same server through the desktop and the Hub ================
  let add = hcDesk(["machine", "add", TARGET, "--name", "fxd", "--json"]);
  record("the desktop's own core adds the same server (default session there)", add.code === 0 && add.json?.id === CX, `${add.code} ${add.json?.id}`);
  r = await A.call("GET", "/api/v2/machines/import/preview");
  let cand = (alias) => (r.json?.candidates ?? []).find((c) => c.alias === alias);
  record("import preview asks the online desktop for its machine list; the same core is `certain`, matched to the Hub-SSH machine",
    r.status === 200 && r.json?.asked >= 1 && r.json?.answered >= 1 && cand("fxd")?.classification === "certain" && cand("fxd")?.match_machine_id === FX && cand("fxd")?.reason === "same_core_id" && cand("fxd")?.seen_by === MD,
    JSON.stringify(cand("fxd")));
  const sFxd = cand("fxd")?.sighting_id;
  const item = (c, extra = {}) => ({ sighting_id: c?.sighting_id, action: "add_to_hub", host_key_fpr_confirmed: keyFpr, target: c?.target, core_id: c?.core_id ?? null, ...extra });
  r = await A.call("POST", "/api/v2/machines/import/commit", { items: [item(cand("fxd"))] });
  record("add_to_hub of a `certain` sighting is refused (422 already_known): link it instead", r.status === 422 && r.json?.error?.code === "already_known", `${r.status} ${r.json?.error?.code}`);
  r = await A.call("POST", "/api/v2/machines/import/commit", { items: [{ sighting_id: sFxd, action: "link" }] });
  const rowsAfterLink = await hubM();
  record("link: the sighting is that machine; no row is added or merged", r.status === 200 && r.json?.results?.[0]?.ok === true && r.json?.results?.[0]?.machine_id === FX && rowsAfterLink.length === 3,
    `${r.status} ${JSON.stringify(r.json?.results)} rows=${rowsAfterLink.length}`);

  // ======================= possible: same host, another core (another hc session there) ============
  add = hcDesk(["machine", "add", TARGET, "--name", "fxo", "--session", "rea-m08-s13-o", "--json"]);
  const CO = add.json?.id;
  r = await A.call("GET", "/api/v2/machines/import/preview");
  cand = (alias) => (r.json?.candidates ?? []).find((c) => c.alias === alias);
  record("same host name with another core is only `possible` (a hint), matched by host name",
    add.code === 0 && /^[0-9a-f]{32}$/.test(CO ?? "") && CO !== CX && cand("fxo")?.classification === "possible" && cand("fxo")?.match_machine_id === FX && cand("fxo")?.reason === "same_hostname" && !cand("fxd"),
    JSON.stringify(cand("fxo")));
  const cFxo = cand("fxo");
  const sFxo = cFxo?.sighting_id;
  r = await A.call("POST", "/api/v2/machines/import/commit", { items: [{ sighting_id: sFxo, action: "link" }] });
  const linkPossible = r;
  await sleep(6000);
  const rows = await hubM();
  const fxRow = rows.find((m) => m.machine_id === FX);
  record("a `possible` sighting is never linked or merged: link is 422 not_certain, and after a poll the registry is unchanged (3 rows, the Hub-SSH machine keeps its core)",
    linkPossible.status === 422 && linkPossible.json?.error?.code === "not_certain" && rows.length === 3 && fxRow?.core_id === CX && !rows.some((m) => m.core_id === CO),
    `${linkPossible.status} ${linkPossible.json?.error?.code} rows=${rows.length}`);
  r = await A.call("POST", "/api/v2/machines/import/commit", { items: [item(cFxo)] });
  const addPossible = r.json?.results?.[0];
  record("add_to_hub of the `possible` sighting while the Hub core already has that target: herdr-core refuses it before dialling (already_added), nothing added",
    r.status === 200 && addPossible?.ok === false && addPossible?.error?.code === "already_added" && (await hubM()).length === 3 && JSON.stringify(await hubAliases()) === JSON.stringify(["fx"]),
    `${r.status} ${JSON.stringify(addPossible)}`);
  metrics.possible_add_outcome = addPossible?.error?.code;

  // ======================= forget a Hub-SSH machine; it returns only for review ====================
  r = await A.call("DELETE", `/api/v2/machines/${FX}?confirm=forget`);
  const gone = await A.call("GET", `/api/v2/machines/${FX}`);
  const remoteTerms = JSON.parse(remote("HC_SESSION=default hc ls --json") || "{}");
  record("forget a Hub-SSH machine: tombstone (410), its alias leaves the Hub core, its terminal keeps running there",
    r.status === 200 && r.json?.alias_removed === "fx" && gone.status === 410 && !(await hubM()).some((m) => m.machine_id === FX) &&
      (remoteTerms.terminals ?? []).some((t) => t.address === T1.split("/")[1] && t.state === "live"),
    `${r.status} ${JSON.stringify(r.json)} get=${gone.status}`);
  record("its terminals leave the sync state", await until(async () => !((await A.call("GET", "/api/v2/terminals")).json ?? []).some((t) => t.ref === T1), 8000), "");

  // The Hub core no longer holds the target: the `possible` sighting's add now dials, reaches the
  // default core there (CX), not the core the sighting names (CO), and is undone.
  const rowsBefore = (await hubM()).length;
  // S13 review round 2 (finding 1): the item names another target than the sighting's (the key
  // checked for one destination never adds another): 409 sighting_changed, nothing done.
  const knownMid = readFileSync(hubKnown, "utf8");
  r = await A.call("POST", "/api/v2/machines/import/commit", { items: [item(cFxo, { target: `other@127.0.0.1:${FPORT}`, name: "fxq" })] });
  record("add_to_hub naming another target than the sighting's: 409 sighting_changed with what it names, nothing done (no alias, no row, known_hosts unchanged)",
    r.status === 409 && r.json?.error?.code === "sighting_changed" && r.json?.sighting_id === sFxo && r.json?.target === cFxo?.target &&
      (await hubAliases()).length === 0 && (await hubM()).length === rowsBefore && readFileSync(hubKnown, "utf8") === knownMid,
    `${r.status} ${r.json?.error?.code} ${r.json?.target}`);
  r = await A.call("POST", "/api/v2/machines/import/commit", { items: [item(cFxo, { name: "fxp" })] });
  const mismatch = r.json?.results?.[0];
  await sleep(6000);
  const aliasesAfterMismatch = await hubAliases();
  record("add_to_hub of the `possible` sighting reaching another core than it names: 409 core_mismatch, the alias removed again (machine.list has no fxp), no row added after a poll, the sighting still new",
    r.status === 200 && mismatch?.ok === false && mismatch?.error?.code === "core_mismatch" && /nothing was added$/.test(mismatch?.error?.message ?? "") &&
      !aliasesAfterMismatch.includes("fxp") && (await hubM()).length === rowsBefore && !(await hubM()).some((m) => m.core_id === CX || m.core_id === CO) &&
      ((await A.call("GET", "/api/v2/machines/import/preview")).json?.candidates ?? []).some((c) => c.sighting_id === sFxo),
    `${r.status} ${JSON.stringify(mismatch)} aliases=${JSON.stringify(aliasesAfterMismatch)}`);
  metrics.possible_add_after_forget = mismatch?.error?.code;
  r = await A.call("POST", "/api/v2/machines", { target: TARGET, name: "fx2", host_key_fpr_confirmed: keyFpr });
  const FX2 = r.json?.machine_id;
  record("added again, the forgotten core comes back as a NEW row in pending_review (known_hosts unchanged: the key was trusted)",
    r.status === 200 && FX2 && FX2 !== FX && r.json?.state === "pending_review" && r.json?.reviewed === false && r.json?.core_id === CX && readFileSync(hubKnown, "utf8") === known,
    `${r.status} ${r.json?.state} ${r.json?.machine_id}`);
  await sleep(6000);
  const heldTerms = (await A.call("GET", `/api/v2/terminals?machine=${FX2}`)).json ?? [];
  const heldWs = await A.call("GET", `/api/v2/machines/${FX2}/workspace`);
  const heldStart = await start(FX2);
  record("held for review, the line is never bound: no terminals in the sync state, workspace and starts answer 409 pending_review (S5 SshUpsert::Held)",
    heldTerms.length === 0 && heldWs.status === 409 && heldWs.json?.error?.code === "pending_review" && heldStart.status === 409 && heldStart.json?.error?.code === "pending_review",
    `${heldTerms.length} ${heldWs.status} ${heldStart.status}`);
  r = await A.call("GET", `/api/v2/machines/${FX2}/review-preview`);
  record("its review preview reads the machine through the Hub core without binding it: the live terminal there, no duplicates (the old record is a tombstone)",
    r.status === 200 && r.json?.source === "live" && r.json?.terminals_live >= 1 && Array.isArray(r.json?.duplicates) && r.json.duplicates.length === 0, JSON.stringify(r.json).slice(0, 300));
  t0 = Date.now();
  r = await A.call("POST", `/api/v2/machines/${FX2}/review`, { accept: true });
  const reread = await until(async () => ((await A.call("GET", `/api/v2/terminals?machine=${FX2}`)).json ?? []).some((t) => t.ref === T1 && t.state === "live"), 15000);
  metrics.review_to_terminals_ms = Date.now() - t0;
  record("open item 9: after the review the line is bound and its terminals are read again (terminal.list through the alias): the terminal started before the forget is back",
    r.status === 200 && reread, `${metrics.review_to_terminals_ms} ms`);

  // The same server under a second spelling of its target (`fxalias`: HostName/Port/User/
  // HostKeyAlias in the Hub's ssh config, so its key is the trusted one). Found here: herdr-core
  // 0.1.22 refuses it itself (already_added), so no second alias of one core reaches the Hub this way.
  const knownNow = readFileSync(hubKnown, "utf8");
  const rowsNow = (await hubM()).length;
  r = await A.call("POST", "/api/v2/machines", { target: "fxalias", name: "fxk", host_key_fpr_confirmed: keyFpr });
  const secondSpelling = r;
  const aliasesAfterSpelling = await hubAliases();
  record("the same server added again under a second target spelling (fxalias): herdr-core refuses it itself (409 already_added); no second alias on the Hub core (fx2 only), FX2 online, known_hosts unchanged",
    secondSpelling.status === 409 && secondSpelling.json?.error?.code === "already_added" && JSON.stringify(aliasesAfterSpelling) === JSON.stringify(["fx2"]) &&
      (await hubM()).length === rowsNow && (await A.call("GET", `/api/v2/machines/${FX2}`)).json?.state === "online" && readFileSync(hubKnown, "utf8") === knownNow,
    `${secondSpelling.status} ${JSON.stringify(secondSpelling.json)} aliases=${JSON.stringify(aliasesAfterSpelling)}`);
  metrics.second_spelling_outcome = secondSpelling.json?.error?.code;
  // A server the registry knows whose name the Hub core lost (removed outside the Hub), added under
  // another name: herdr-core adds it; the Hub finds its core in the registry (FX2) and removes the
  // new alias again. Then fx2 is put back on the Hub core and FX2 comes back online.
  await coreH.call("machine.rm", { machine: "fx2" });
  const lost = await until(async () => (await A.call("GET", `/api/v2/machines/${FX2}`)).json?.state === "no_route", 15000, 500);
  r = await A.call("POST", "/api/v2/machines", { target: TARGET, name: "fxk", host_key_fpr_confirmed: keyFpr });
  const alreadyKnown = r;
  await sleep(6000);
  const aliasesAfterKnown = await hubAliases();
  const rowsAfterKnown = (await hubM()).length;
  await coreH.call("machine.add", { target: TARGET, name: "fx2" });
  const backOnline = await until(async () => (await A.call("GET", `/api/v2/machines/${FX2}`)).json?.state === "online", 20000, 500);
  record("a known server whose name the Hub core lost, added under another name: 409 already_known naming FX2, the new alias removed again (machine.list empty), no row added after a poll; fx2 put back, FX2 online again",
    lost && alreadyKnown.status === 409 && alreadyKnown.json?.error?.code === "already_known" && alreadyKnown.json?.machine_id === FX2 && /nothing was added$/.test(alreadyKnown.json?.error?.message ?? "") &&
      aliasesAfterKnown.length === 0 && rowsAfterKnown === rowsNow && backOnline && readFileSync(hubKnown, "utf8") === knownNow,
    `lost=${lost} ${alreadyKnown.status} ${JSON.stringify(alreadyKnown.json)} aliases=${JSON.stringify(aliasesAfterKnown)} rows=${rowsAfterKnown}/${rowsNow} back=${backOnline}`);
  metrics.already_known_outcome = alreadyKnown.json?.error?.code;

  // ======================= forget the desktop: it returns for review with the same id ==============
  r = await A.call("DELETE", `/api/v2/machines/${MD}?confirm=forget`);
  const forgotDesk = r;
  t0 = Date.now();
  const back = await until(async () => { const m = (await A.call("GET", `/api/v2/machines/${MD}`)).json; return m?.state === "pending_review" && m?.reviewed === false; }, 40000, 500);
  metrics.desktop_back_for_review_ms = Date.now() - t0;
  record("forget a paired desktop's machine: its link closes, the connector reconnects and the machine is back as pending_review with the same id",
    forgotDesk.status === 200 && forgotDesk.json?.returns_on_connect === true && back, `${forgotDesk.status} ${JSON.stringify(forgotDesk.json)} ${metrics.desktop_back_for_review_ms} ms`);
  await until(async () => (await A.call("GET", `/api/v2/machines/${MD}/review-preview`)).json?.source === "live", 15000);
  r = await A.call("GET", `/api/v2/machines/${MD}/review-preview`);
  const deskHidden = (await A.call("GET", `/api/v2/machines/${MD}/workspace`)).status;
  const hubPrefs = (await A.call("GET", "/api/v2/prefs")).json;
  record("while back for review it is not routed (409); its preview shows its spaces again, and no preference difference: at the first review its theme (set only there) went to the Hub (first-sync rule)",
    deskHidden === 409 && r.json?.spaces?.length === deskSpaces.length && r.json?.prefs_known === true && r.json?.prefs_differences?.length === 0 && hubPrefs?.values?.theme === "moss",
    `${deskHidden} ${JSON.stringify(r.json?.spaces?.map((s) => s.name))} ${JSON.stringify(r.json?.prefs_differences)} hub theme=${hubPrefs?.values?.theme}`);
  r = await A.call("POST", `/api/v2/machines/${MD}/review`, { accept: true });
  record("accepted again, online", r.status === 200 && (await until(async () => (await A.call("GET", `/api/v2/machines/${MD}`)).json?.state === "online", 15000)), "");

  // ======================= a wiped core behind the alias: held until the rebind ====================
  remote("HC_SESSION=default hc server stop --json >/dev/null 2>&1; rm -rf ~/.local/state/herdr-core/default");
  let pending = null, heldWhy = "";
  t0 = Date.now();
  const held = await until(async () => {
    const m = (await A.call("GET", `/api/v2/machines/${FX2}`)).json;
    heldWhy = m?.why ?? "";
    pending = (await A.call("GET", "/api/v2/sync/status")).json?.machines?.find((x) => x.machine_id === FX2)?.pending_core_id;
    return m?.state === "identity_conflict" && /^[0-9a-f]{32}$/.test(pending ?? "");
  }, 90000, 1000);
  metrics.wipe_to_identity_conflict_ms = Date.now() - t0;
  const heldIds = (await A.call("GET", `/api/v2/terminals?machine=${FX2}`)).json ?? [];
  const heldStart2 = await start(FX2);
  record("a wiped core behind the alias (herdr-core refuses it: 'a different core answers there'): identity_conflict naming the new core, never bound (no terminals, starts 409 identity_conflict)",
    held && pending !== CX && heldIds.length === 0 && heldStart2.status === 409 && heldStart2.json?.error?.code === "identity_conflict",
    `${pending} "${heldWhy}" ${heldStart2.status} ${heldStart2.json?.error?.code} ${metrics.wipe_to_identity_conflict_ms} ms`);
  r = await A.call("POST", `/api/v2/machines/${FX2}/rebind`, { core_id: "f".repeat(32) });
  record("a rebind to another core than the one it waits for is 409 not_held (nothing changed on the Hub core)", r.status === 409 && r.json?.error?.code === "not_held", `${r.status} ${r.json?.error?.code}`);
  r = await A.call("POST", `/api/v2/machines/${FX2}/rebind`, { core_id: pending });
  const rebound = await until(async () => (await A.call("GET", `/api/v2/machines/${FX2}`)).json?.state === "online", 20000);
  const after = await start(FX2);
  const aliasesAfterRebind = await hubAliases();
  record("rebind (step-up) to the core it waits for: the same machine id, online, routed again; the Hub core has one name for the server (fx2, no second alias)",
    r.status === 200 && r.json?.core_id === pending && rebound && after.status === 200 && after.json?.ref?.startsWith(`${pending}/`) && JSON.stringify(aliasesAfterRebind) === JSON.stringify(["fx2"]),
    `${r.status} ${after.status} ${after.json?.ref} aliases=${JSON.stringify(aliasesAfterRebind)}`);

  // ======================= a changed host key is refused (TM-18) ===================================
  // The key the Hub trusts, kept to put back later (S13 review round 2, finding 9).
  const keptKey = ["ssh_host_ed25519_key", "ssh_host_ed25519_key.pub"].map((f) => [f, execFileSync("docker", ["exec", CONTAINER, "cat", `/keys/${f}`], { timeout: 30000 })]);
  execFileSync("bash", [FIXTURE, "rekey", CONTAINER], { cwd: ROOT, encoding: "utf8", timeout: 60000 });
  const newFpr = fixtureFpr();
  t0 = Date.now();
  let why = "";
  const unreachable = await until(async () => { const m = (await A.call("GET", `/api/v2/machines/${FX2}`)).json; why = m?.why ?? ""; return m && m.state !== "online" && m.state !== "connecting" && /host key/i.test(why); }, 90000, 1000);
  metrics.rekey_to_unreachable_ms = Date.now() - t0;
  const fx2 = (await A.call("GET", `/api/v2/machines/${FX2}`)).json;
  record("after the fixture's host key rotates the machine goes unreachable with a host-key reason",
    newFpr !== keyFpr && unreachable && fx2?.state === "unreachable", `${fx2?.state} "${why}" ${metrics.rekey_to_unreachable_ms} ms`);
  r = await A.call("POST", `/api/v2/machines/${FX2}/connect`, {});
  record("reconnect now (machine.connect through the Hub core) is refused by ssh too: the line stays unreachable", r.status === 200 && r.json?.state === "unreachable", `${r.status} ${JSON.stringify(r.json)}`);
  let everOnline = false;
  await until(async () => { if ((await A.call("GET", `/api/v2/machines/${FX2}`)).json?.state === "online") everOnline = true; return false; }, 20000, 1000);
  record("nothing reconnects silently: never online again over 20 s, the Hub's known_hosts unchanged (one line, the old key)", !everOnline && readFileSync(hubKnown, "utf8") === known, "");
  r = await A.call("POST", "/api/v2/machines/host-key", { target: TARGET });
  record("host-key preview: `changed`, the new key shown with the key the Hub trusts", r.status === 200 && r.json?.trust === "changed" && r.json?.fingerprint === newFpr && r.json?.known?.[0]?.fingerprint === keyFpr,
    `${r.json?.trust} ${r.json?.fingerprint === newFpr}`);
  r = await A.call("POST", "/api/v2/machines", { target: TARGET, name: "fx3", host_key_fpr_confirmed: newFpr });
  const addChanged = r;
  // The desktop's sightings were dropped with its forgotten record and listed again since.
  r = await A.call("GET", "/api/v2/machines/import/preview");
  const cFxo2 = (r.json?.candidates ?? []).find((c) => c.alias === "fxo");
  r = await A.call("POST", "/api/v2/machines/import/commit", { items: [item(cFxo2, { host_key_fpr_confirmed: newFpr })] });
  record("adding with the new key confirmed is refused (409 host_key_changed), by import too; known_hosts still unchanged, no row added",
    addChanged.status === 409 && addChanged.json?.error?.code === "host_key_changed" && r.json?.results?.[0]?.error?.code === "host_key_changed" && readFileSync(hubKnown, "utf8") === known && !(await hubM()).some((m) => m.display_name === "fx3"),
    `${addChanged.status} ${addChanged.json?.error?.code} ${JSON.stringify(r.json?.results?.[0])}`);

  // ======================= S13 review round 2 (finding 9): no rebind over a changed host key =======
  // The fixture gets the key the Hub trusts back (FX2 online again), its core is wiped (FX2 waits
  // for the new core), then its host key rotates: the rebind to exactly the core FX2 waits for is
  // refused before the Hub core changes (the re-add would remove fx2 and then fail to add it).
  for (const [f, buf] of keptKey) execFileSync("docker", ["exec", "-i", CONTAINER, "sh", "-c", `cat > /keys/${f} && chmod ${f.endsWith(".pub") ? 644 : 600} /keys/${f}`], { input: buf, timeout: 30000 });
  execFileSync("docker", ["restart", CONTAINER], { timeout: 60000 });
  const keyBack = fixtureFpr() === keyFpr;
  const onlineAgain = await until(async () => { await A.call("POST", `/api/v2/machines/${FX2}/connect`, {}); return (await A.call("GET", `/api/v2/machines/${FX2}`)).json?.state === "online"; }, 60000, 2000);
  remote("HC_SESSION=default hc server stop --json >/dev/null 2>&1; rm -rf ~/.local/state/herdr-core/default");
  let pending2 = null;
  const held2 = await until(async () => {
    pending2 = (await A.call("GET", "/api/v2/sync/status")).json?.machines?.find((x) => x.machine_id === FX2)?.pending_core_id;
    return (await A.call("GET", `/api/v2/machines/${FX2}`)).json?.state === "identity_conflict" && /^[0-9a-f]{32}$/.test(pending2 ?? "") && pending2 !== pending;
  }, 90000, 1000);
  execFileSync("bash", [FIXTURE, "rekey", CONTAINER], { cwd: ROOT, encoding: "utf8", timeout: 60000 });
  const rekeyed = fixtureFpr() !== keyFpr;
  await A.reauth();
  const knownBeforeRebind = readFileSync(hubKnown, "utf8");
  r = await A.call("POST", `/api/v2/machines/${FX2}/rebind`, { core_id: pending2 });
  const aliasesAfterRefused = await hubAliases();
  const fx2After = (await A.call("GET", `/api/v2/machines/${FX2}`)).json;
  record("a wiped machine whose host key then changed: the rebind to the core it waits for is 409 host_key_changed; fx2 stays the Hub core's only name, known_hosts unchanged, FX2 still waits (identity_conflict)",
    keyBack && onlineAgain && held2 && rekeyed && r.status === 409 && r.json?.error?.code === "host_key_changed" && JSON.stringify(aliasesAfterRefused) === JSON.stringify(["fx2"]) &&
      readFileSync(hubKnown, "utf8") === knownBeforeRebind && knownBeforeRebind === known && fx2After?.state === "identity_conflict",
    `key back=${keyBack} online=${onlineAgain} held=${held2} rekeyed=${rekeyed} ${r.status} ${r.json?.error?.code} aliases=${JSON.stringify(aliasesAfterRefused)} state=${fx2After?.state}`);

  // ======================= S13 review round 2 (finding 5): a failed add takes back the key it trusted =
  // `fxnouser` (the Hub's ssh config): the fixture as a user it refuses, its key looked up under a
  // name known_hosts does not have. The add confirms the key shown (appended), herdr-core's
  // machine.add then fails: the appended line is taken back, known_hosts byte for byte as before.
  // (Last: herdr-core's failed dial of the same host and port disturbed the next steps' line when
  // this ran first, see review-2-runs.json.)
  const knownBeforeFailed = readFileSync(hubKnown, "utf8");
  r = await A.call("POST", "/api/v2/machines/host-key", { target: "fxnouser" });
  const nouserKey = r.json;
  r = await A.call("POST", "/api/v2/machines", { target: "fxnouser", name: "fxn", host_key_fpr_confirmed: nouserKey?.fingerprint });
  const failedAliases = await hubAliases();
  record("an add that fails after its key was confirmed and appended (a user the machine refuses): the line is taken back (known_hosts byte for byte as before), nothing added",
    nouserKey?.trust === "unknown" && nouserKey?.known_as === "fxnouser-key" && r.status >= 400 && !!r.json?.error?.code && readFileSync(hubKnown, "utf8") === knownBeforeFailed &&
      JSON.stringify(failedAliases) === JSON.stringify(["fx2"]) && !(await hubM()).some((m) => m.display_name === "fxn"),
    `${nouserKey?.trust} ${nouserKey?.known_as} ${r.status} ${r.json?.error?.code} "${String(r.json?.error?.message ?? "").slice(0, 160)}" aliases=${JSON.stringify(failedAliases)}`);
  metrics.failed_add_outcome = r.json?.error?.code;
} catch (e) {
  record("suite ran to the end", false, e.stack || String(e));
} finally {
  try { connector(["stop"]); } catch {}
  try { coreD?.close(); coreH?.close(); } catch {}
  try { sandbox(["destroy", RUN]); } catch (e) { console.error("destroy:", e.message); }
}
const failed = results.filter((x) => x.result !== "PASS").length;
const summary = { suite: "m08-machines (S13)", label: "newly executed", started, ended: new Date().toISOString(), passed: results.length - failed, failed, metrics, results };
if (out) writeFileSync(out, JSON.stringify(summary, null, 1));
console.log(`\n${summary.passed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
