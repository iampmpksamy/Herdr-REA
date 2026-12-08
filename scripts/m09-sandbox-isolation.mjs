// OpTermix M09 gate 7: sandboxes stay isolated. Two explicit --home sandboxes of the 0.9.0
// connector, paired with one loopback sandbox Hub through ONE throwaway Secret Service, beside a
// 0.8.0-layout default home:
//
//   1. both pair and go online as two different devices;
//   2. neither migrates anything: no migrated-from.json and no connector/home_tag.pinned in either
//      home, and the 0.8.0 default home ($XDG_CONFIG_HOME/herdr-rea) is untouched (byte-identical,
//      no $XDG_CONFIG_HOME/optermix created);
//   3. each home's key-store items carry the tag of its own canonical path, and the two homes never
//      share an item (no common item path, no common tag).
//
// Same sandbox as scripts/m09-s2-home-move.mjs (scripts/m08-sandbox.sh: throwaway HOME and XDG
// folders, private session bus, throwaway gnome-keyring, the device's own core session). Nothing of
// the person's is used; the snapshot check at the end proves it. Secrets are never requested.
//
//   M08_SANDBOX_ROOT=<repo>/.tools/m09/s7i heavy.sh 1200 node scripts/m09-sandbox-isolation.mjs <port> <connector> <hub> <out.json>
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, realpathSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SBX = `${ROOT}/scripts/m08-sandbox.sh`;
const SB_ROOT = process.env.M08_SANDBOX_ROOT;
const [port, conn, hubBin, out] = process.argv.slice(2);
if (!port || !conn || !hubBin || !out || !SB_ROOT) {
  console.error("usage: M08_SANDBOX_ROOT=<repo>/.tools/m09/s7i node scripts/m09-sandbox-isolation.mjs <port> <connector> <hub> <out.json>");
  process.exit(2);
}
if (resolve(SB_ROOT) !== `${ROOT}/.tools/m09/s7i`) { console.error("M08_SANDBOX_ROOT must be <repo>/.tools/m09/s7i"); process.exit(2); }
const RUN = "a", DEV = "dv";
const PW = "m09 gate 7 sandbox owner passphrase";
const D = `${SB_ROOT}/${RUN}/${DEV}`;
const UH = `${SB_ROOT}/${RUN}/dv-userhome`;
const WORK = `${SB_ROOT}/${RUN}/work`;
const CFG = `${D}/config`;
const OLD = `${CFG}/herdr-rea`, NEW = `${CFG}/optermix`; // name-check: keep (the 0.8.0 default home under test)
const HA = `${SB_ROOT}/${RUN}/sandbox-a`, HB = `${SB_ROOT}/${RUN}/sandbox-b`;
const started = new Date().toISOString();
const checks = [];
const record = (name, ok, detail = "") => { checks.push({ name, ok: !!ok, detail: String(detail).slice(0, 400) }); console.log(`${ok ? "PASS" : "FAIL"} ${name}${detail ? ` (${detail})` : ""}`); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (f, ms, every = 200) => { const end = Date.now() + ms; while (Date.now() < end) { if (await f()) return true; await sleep(every); } return false; };
const redact = (s) => String(s).split(SB_ROOT).join("<sandbox>").split(ROOT).join("<repo>").split(process.env.HOME ?? "\0").join("<home>");
const sha = (b) => createHash("sha256").update(b).digest("hex");

function sandbox(args, env = {}, opts = {}) {
  const r = spawnSync("bash", [SBX, ...args], { env: { ...process.env, M08_SANDBOX_ROOT: SB_ROOT, ...env }, encoding: "utf8", timeout: opts.timeout ?? 60000 });
  if (r.status !== 0 && !opts.allowFail) throw new Error(`m08-sandbox ${args[0]}: ${redact(r.stderr || r.stdout)}`);
  return r.stdout;
}
function keyringPhase(name, script, args) {
  const file = `${WORK}/${name}.sh`;
  writeFileSync(file, script, { mode: 0o700 });
  return spawn("bash", [SBX, "keyring", RUN, DEV, "env", "-u", "HERDR_APP_HOME", `HOME=${UH}`, "SHELL=/bin/bash", "HISTFILE=", "bash", file, ...args], {
    env: { ...process.env, M08_SANDBOX_ROOT: SB_ROOT }, stdio: ["ignore", "pipe", "pipe"],
  });
}
const done = (child) => new Promise((res) => { let err = ""; child.stderr.on("data", (d) => (err += d)); child.stdout.on("data", () => {}); child.on("exit", (code) => res({ code, err })); });

const ITEMS = `items() { for p in $(gdbus call --session --dest org.freedesktop.secrets --object-path /org/freedesktop/secrets --method org.freedesktop.Secret.Service.SearchItems "{'application': 'herdr-rea-connector'}" | grep -o "'/org/freedesktop/secrets/collection/[^']*'" | tr -d "'" | sort -u); do echo "[$p]"; gdbus call --session --dest org.freedesktop.secrets --object-path "$p" --method org.freedesktop.DBus.Properties.GetAll org.freedesktop.Secret.Item; done; }\n`; // name-check: keep (the kept keyring application name, owner decision)
function parseItems(text) {
  const items = [];
  let cur = null;
  for (const line of text.split("\n")) {
    if (line.startsWith("[")) { cur = { path: line.trim(), attrs: {} }; items.push(cur); continue; }
    if (!cur || !line.trim()) continue;
    const a = /'Attributes': <\{([^}]*)\}>/.exec(line);
    if (a) for (const m of a[1].matchAll(/'([^']*)': '([^']*)'/g)) cur.attrs[m[1]] = m[2];
  }
  return items;
}
function owner(base) {
  const origin = new URL(base).origin;
  const c = { cookie: "", csrf: "" };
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
function tree(root) {
  const o = {};
  const walk = (dir) => {
    for (const n of readdirSync(dir).sort()) {
      const p = join(dir, n), rel = p.slice(root.length + 1), st = lstatSync(p);
      if (st.isDirectory()) { o[rel] = { kind: "dir", mode: (st.mode & 0o777).toString(8), mtime: st.mtimeMs }; walk(p); }
      else if (st.isFile()) o[rel] = { kind: "file", size: st.size, mode: (st.mode & 0o777).toString(8), mtime: st.mtimeMs, sha256: sha(readFileSync(p)) };
    }
  };
  walk(root);
  return o;
}

const metrics = {};
let hubUp = false;
const host = {};
try {
  for (const p of [conn, hubBin]) if (!existsSync(p)) throw new Error(`missing ${redact(p)}`);
  metrics.binaries = { connector: sha(readFileSync(conn)), hub: sha(readFileSync(hubBin)) };
  sandbox(["destroy", RUN], {}, { allowFail: true });
  host.before = JSON.parse(sandbox(["snapshot"]));
  sandbox(["core-start", RUN, DEV]);
  sandbox(["core-start", RUN, "dw"]);
  const info = JSON.parse(sandbox(["hub-start", RUN, String(port)], { REA_GW_BIN: hubBin, REA_HUB_CONNECTORS: "1", REA_HUB_NAME: "M09 Gate 7 Sandbox Hub", SHELL: `${ROOT}/scripts/m08/neutral-shell.sh` }).trim().split("\n").pop());
  hubUp = true;
  for (const d of [UH, WORK, HA, HB, `${OLD}/layouts`]) mkdirSync(d, { recursive: true });
  // A 0.8.0-layout default home beside the sandboxes: it must stay exactly as it is.
  writeFileSync(`${OLD}/settings.json`, "{\"theme\": \"dark\"}\n");
  writeFileSync(`${OLD}/layouts/main.json`, "{\"panes\": 2}");
  const oldBefore = tree(OLD);
  const A = owner(info.hub);
  const token = readFileSync(info.setup_token_file, "utf8").trim();
  const setup = await A.call("POST", "/api/v1/setup", { token, username: "owner", password: PW });
  const login = await A.login();
  const reauth = (await A.call("POST", "/api/v2/auth/reauth", { password: PW })).status;
  const on = (await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true })).status;
  record("sandbox Hub up: owner, step-up, desktop connections on", setup.status === 200 && login === 200 && reauth === 200 && on === 200, `${setup.status} ${login} ${reauth} ${on}`);

  // Both sandboxes pair (one after the other) in the same session bus and keyring.
  // The Hub has one pairing window at a time: b's opens after a is approved.
  const wa = await A.call("POST", "/api/v2/pairing/windows");
  const p = keyringPhase("pair", `set -u
cd "${WORK}"
${ITEMS}
for s in a b; do
  if [ $s = a ]; then h="$2"; code="$4"; else h="$3"; for i in $(seq 300); do [ -s code-b.txt ] && break; sleep 0.2; done; code=$(cat code-b.txt); fi
  # b runs on the second device's core (one core is one machine on the Hub), in the SAME keyring.
  if [ $s = b ]; then export XDG_RUNTIME_DIR="$6" HC_SESSION="rea-m08-a-dw"; fi
  "$1" --home "$h" --json pair --hub "$5" --code "$code" --name "Gate7 $s" --allow-insecure-loopback > pair-$s.json 2> pair-$s.err
  for i in $(seq 200); do [ -f "$h/connector/device.json" ] && break; sleep 0.2; done
  for i in $(seq 150); do "$1" --home "$h" --json status > status-$s.json 2>/dev/null; grep -q '"state":"online"' status-$s.json && break; sleep 0.2; done
done
touch online.flag
for i in $(seq 300); do [ -f hubchecked.flag ] && break; sleep 0.2; done
items > items.txt
"$1" --home "$2" --json stop > stop-a.json 2>&1
XDG_RUNTIME_DIR="$6" HC_SESSION=rea-m08-a-dw "$1" --home "$3" --json stop > stop-b.json 2>&1
ls -1a "$XDG_CONFIG_HOME" > config.txt
`, [conn, HA, HB, wa.json?.code ?? "", info.hub, `${SB_ROOT}/${RUN}/dw`]);
  const pdone = done(p);
  for (const s of ["a", "b"]) {
    let pair = null;
    await until(() => { try { pair = JSON.parse(readFileSync(`${WORK}/pair-${s}.json`, "utf8")); return true; } catch { return false; } }, 30000);
    metrics[`approve_${s}`] = (await A.call("POST", `/api/v2/pairing/requests/${pair?.request_id}/approve`, { fingerprint_confirmed: true })).status;
    if (s === "a") writeFileSync(`${WORK}/code-b.txt`, (await A.call("POST", "/api/v2/pairing/windows")).json?.code ?? "");
  }
  await until(() => existsSync(`${WORK}/online.flag`), 60000);
  const devices = (await A.call("GET", "/api/v2/devices")).json ?? [];
  writeFileSync(`${WORK}/hubchecked.flag`, "");
  const r = await pdone;
  const st = Object.fromEntries(["a", "b"].map((s) => [s, JSON.parse(readFileSync(`${WORK}/status-${s}.json`, "utf8"))]));
  const dev = Object.fromEntries([["a", HA], ["b", HB]].map(([s, h]) => [s, JSON.parse(readFileSync(`${h}/connector/device.json`, "utf8"))]));
  metrics.pair = { exit: r.code, approve: [metrics.approve_a, metrics.approve_b], state: [st.a.state, st.b.state], key_store: [st.a.key_store, st.b.key_store], hub_devices: devices.length, online: devices.filter((d) => d.online).length };
  record("1. both explicit --home sandboxes pair with the Secret Service and go online as two different devices", r.code === 0 && st.a.state === "online" && st.b.state === "online" && st.a.key_store === "secret-service" && dev.a.device_id !== dev.b.device_id && devices.length === 2, JSON.stringify(metrics.pair));

  const config = readFileSync(`${WORK}/config.txt`, "utf8").split("\n").filter(Boolean);
  const leftovers = [HA, HB].flatMap((h) => ["migrated-from.json", "connector/home_tag.pinned"].filter((f) => existsSync(`${h}/${f}`)).map((f) => `${h === HA ? "a" : "b"}:${f}`));
  record("2. neither sandbox migrates: no migrated-from.json and no pinned tag in either home", leftovers.length === 0, leftovers.join(","));
  const oldAfter = existsSync(OLD) ? tree(OLD) : null;
  record("2. the 0.8.0 default home is untouched (byte-identical, same times) and no default optermix home is created", !!oldAfter && JSON.stringify(oldAfter) === JSON.stringify(oldBefore) && !existsSync(NEW) && !config.includes("optermix"), JSON.stringify(config));

  const items = parseItems(readFileSync(`${WORK}/items.txt`, "utf8"));
  const tagA = sha(realpathSync(HA)).slice(0, 16), tagB = sha(realpathSync(HB)).slice(0, 16);
  const ia = items.filter((i) => i.attrs.home_tag === tagA), ib = items.filter((i) => i.attrs.home_tag === tagB);
  metrics.items = { total: items.length, a: ia.length, b: ib.length, other: items.length - ia.length - ib.length, tags_differ: tagA !== tagB };
  record("3. each home's key-store items carry its own path's tag; the two homes share no item and no tag", ia.length > 0 && ib.length > 0 && ia.length + ib.length === items.length && tagA !== tagB && ia.every((i) => i.attrs.hub_id === dev.a.hub_id) && !ia.some((x) => ib.some((y) => y.path === x.path)), JSON.stringify(metrics.items));
} catch (e) {
  record("run completed", false, redact(e.stack || e));
} finally {
  const cleanup = {};
  for (const h of [HA, HB]) { try { sandbox(["exec", RUN, DEV, "env", `HOME=${UH}`, conn, "--home", h, "--json", "stop"], {}, { allowFail: true }); } catch {} }
  if (hubUp) cleanup.hub_stop = sandbox(["hub-stop", RUN], {}, { allowFail: true }).trim().slice(0, 200);
  cleanup.core_stop = sandbox(["core-stop", RUN, DEV], {}, { allowFail: true }).trim().slice(0, 300);
  cleanup.core_stop_dw = sandbox(["core-stop", RUN, "dw"], {}, { allowFail: true }).trim().slice(0, 300);
  cleanup.destroy = sandbox(["destroy", RUN], {}, { allowFail: true }).trim();
  cleanup.left = existsSync(`${SB_ROOT}/${RUN}`);
  host.after = JSON.parse(sandbox(["snapshot"]));
  const same = JSON.stringify(host.before?.strict) === JSON.stringify(host.after?.strict) && JSON.stringify(host.before?.info) === JSON.stringify(host.after?.info) && JSON.stringify(host.before?.person_core_runtime) === JSON.stringify(host.after?.person_core_runtime) && JSON.stringify(host.before?.shell_history) === JSON.stringify(host.after?.shell_history);
  record("cleanup: everything started is stopped, the run destroyed; the person's core, keyrings, home folder and shell history unchanged", !cleanup.left && same, JSON.stringify({ left: cleanup.left, same }));
  const summary = {
    label: "newly executed",
    gate: "M09 gate 7",
    command: "M08_SANDBOX_ROOT=<repo>/.tools/m09/s7i scripts/heavy.sh 1200 node scripts/m09-sandbox-isolation.mjs <port> <connector> <hub> <out.json>",
    start: started,
    end: new Date().toISOString(),
    passed: checks.filter((c) => c.ok).length,
    failed: checks.filter((c) => !c.ok).length,
    checks,
    metrics,
    cleanup: { left: cleanup.left, destroy: cleanup.destroy },
  };
  writeFileSync(out, JSON.stringify(JSON.parse(redact(JSON.stringify(summary))), null, 2) + "\n");
  console.log(`${summary.passed} passed, ${summary.failed} failed`);
  process.exit(summary.failed ? 1 : 0);
}
