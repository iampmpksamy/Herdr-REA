// HERDR REA M09 S2: the one-time home move (design M1) and the pinned home tag (M2) on a REAL
// paired 0.8.0-layout home, in a sandbox: a throwaway HOME and XDG folders, a private session bus
// with a throwaway gnome-keyring (Secret Service, the default key store), a loopback sandbox Hub
// and the device's own core session. Nothing of the person's (their ~/.config/herdr-rea, login
// keyring, session bus, default core, the herdr-rea / herdr-rea-web sessions) is used.
//
//   M08_SANDBOX_ROOT=<repo>/.tools/m09/s2 heavy.sh 1200 node scripts/m09-s2-home-move.mjs <port> <old-connector> <new-connector> <hub> <out.json>
//
// <old-connector> is a connector with the 0.8.0 home rule (the default home is
// $XDG_CONFIG_HOME/herdr-rea, the tag is the canonical path's), <new-connector> the S2 build.
// Sandbox run "a": device dv (connector, core session rea-m08-a-dv) and device hub.
//
// Checks:
//   1. the old connector pairs with the Secret Service (no --key-store) under the default 0.8.0
//      home, goes online; its key-store items carry the tag of the canonical old home path;
//   2. settings, keys, a layout, a mod and the lost-programs record are added (a 0.8.0 desktop's files);
//   3. in a NEW session bus with the same keyring on disk, the new connector's first command (no
//      --home, no HERDR_APP_HOME) moves the home: the new folder exists, the old one is gone,
//      migrated-from.json is written, the pinned tag is the old tag, every file is byte-identical;
//   4. the new connector authenticates to the Hub as the same device (same device_id and key
//      fingerprint, online, no new pairing, no rotation), and the key-store items are unchanged
//      (same count, attributes and modified times): no secret was copied or rewritten.
// Secrets are never requested: only the item attributes, labels and times are read (D-Bus properties).
import { spawn, spawnSync } from "node:child_process";
import { createHash } from "node:crypto";
import { existsSync, lstatSync, mkdirSync, readdirSync, readFileSync, readlinkSync, realpathSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const SBX = `${ROOT}/scripts/m08-sandbox.sh`;
const SB_ROOT = process.env.M08_SANDBOX_ROOT;
const [port, oldConn, newConn, hubBin, out] = process.argv.slice(2);
if (!port || !oldConn || !newConn || !hubBin || !out || !SB_ROOT) {
  console.error("usage: M08_SANDBOX_ROOT=<repo>/.tools/m09/s2 node scripts/m09-s2-home-move.mjs <port> <old-connector> <new-connector> <hub> <out.json>");
  process.exit(2);
}
if (resolve(SB_ROOT) !== `${ROOT}/.tools/m09/s2`) { console.error("M08_SANDBOX_ROOT must be <repo>/.tools/m09/s2"); process.exit(2); }
const RUN = "a", DEV = "dv";
const PW = "m09 s2 sandbox owner passphrase";
const D = `${SB_ROOT}/${RUN}/${DEV}`;
const UH = `${SB_ROOT}/${RUN}/dv-userhome`;
const WORK = `${SB_ROOT}/${RUN}/work`;
const CFG = `${D}/config`;
const OLD = `${CFG}/herdr-rea`, NEW = `${CFG}/optermix`; // name-check: keep (the 0.8.0 folder under test)
const started = new Date().toISOString();
const checks = [];
const record = (name, ok, detail = "") => { checks.push({ name, ok: !!ok, detail: String(detail).slice(0, 300) }); console.log(`${ok ? "PASS" : "FAIL"} ${name}${detail ? ` (${detail})` : ""}`); };
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const until = async (f, ms, every = 200) => { const end = Date.now() + ms; while (Date.now() < end) { if (await f()) return true; await sleep(every); } return false; };
// Personal paths never reach the evidence: the checkout and the sandbox become placeholders.
const redact = (s) => String(s).split(SB_ROOT).join("<sandbox>").split(ROOT).join("<repo>").split(process.env.HOME ?? "\0").join("<home>");
const sha = (b) => createHash("sha256").update(b).digest("hex");

function sandbox(args, env = {}, opts = {}) {
  const r = spawnSync("bash", [SBX, ...args], { env: { ...process.env, M08_SANDBOX_ROOT: SB_ROOT, ...env }, encoding: "utf8", timeout: opts.timeout ?? 60000 });
  if (r.status !== 0 && !opts.allowFail) throw new Error(`m08-sandbox ${args[0]}: ${redact(r.stderr || r.stdout)}`);
  return r.stdout;
}

/** A shell script for the device, in its private session bus and throwaway keyring. */
function keyringPhase(name, script, args) {
  const file = `${WORK}/${name}.sh`;
  writeFileSync(file, script, { mode: 0o700 });
  // No HERDR_APP_HOME: the default home under the sandbox's XDG_CONFIG_HOME is what moves.
  return spawn("bash", [SBX, "keyring", RUN, DEV, "env", "-u", "HERDR_APP_HOME", `HOME=${UH}`, "SHELL=/bin/bash", "HISTFILE=", "bash", file, ...args], {
    env: { ...process.env, M08_SANDBOX_ROOT: SB_ROOT }, stdio: ["ignore", "pipe", "pipe"],
  });
}
const done = (child) => new Promise((res) => { let err = ""; child.stderr.on("data", (d) => (err += d)); child.stdout.on("data", () => {}); child.on("exit", (code) => res({ code, err })); });

// The items' properties over D-Bus (SearchItems, then Properties.GetAll of org.freedesktop.Secret.Item):
// label, attributes and times. The secret is never requested, so it can never be printed.
const ITEMS = `items() { for p in $(gdbus call --session --dest org.freedesktop.secrets --object-path /org/freedesktop/secrets --method org.freedesktop.Secret.Service.SearchItems "{'application': 'herdr-rea-connector'}" | grep -o "'/org/freedesktop/secrets/collection/[^']*'" | tr -d "'" | sort -u); do echo "[$p]"; gdbus call --session --dest org.freedesktop.secrets --object-path "$p" --method org.freedesktop.DBus.Properties.GetAll org.freedesktop.Secret.Item; done; }\n`; // name-check: keep (the kept keyring application name, owner decision)
function parseItems(text) {
  const items = [];
  let cur = null;
  for (const line of text.split("\n")) {
    if (line.startsWith("[")) { cur = { path: line.trim(), attrs: {} }; items.push(cur); continue; }
    if (!cur || !line.trim()) continue;
    const a = /'Attributes': <\{([^}]*)\}>/.exec(line);
    if (a) for (const m of a[1].matchAll(/'([^']*)': '([^']*)'/g)) cur.attrs[m[1]] = m[2];
    cur.label = /'Label': <'([^']*)'>/.exec(line)?.[1];
    cur.created = /'Created': <uint64 (\d+)>/.exec(line)?.[1];
    cur.modified = /'Modified': <uint64 (\d+)>/.exec(line)?.[1];
  }
  return items.sort((a, b) => a.path.localeCompare(b.path));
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

/** path -> {kind, size, sha256} of every entry under a folder (links by target). */
function tree(root) {
  const out = {};
  const walk = (dir) => {
    for (const n of readdirSync(dir).sort()) {
      const p = join(dir, n), rel = p.slice(root.length + 1), st = lstatSync(p);
      if (st.isDirectory()) { out[rel] = { kind: "dir", mode: (st.mode & 0o777).toString(8) }; walk(p); }
      else if (st.isSymbolicLink()) out[rel] = { kind: "link", target: readlinkSync(p) };
      else if (st.isFile()) out[rel] = { kind: "file", size: st.size, mode: (st.mode & 0o777).toString(8), sha256: sha(readFileSync(p)) };
    }
  };
  walk(root);
  return out;
}

const metrics = {};
let hubUp = false;
const host = {};
try {
  for (const p of [oldConn, newConn, hubBin]) if (!existsSync(p)) throw new Error(`missing ${redact(p)}`);
  metrics.binaries = Object.fromEntries([["old_connector", oldConn], ["new_connector", newConn], ["hub", hubBin]].map(([k, p]) => [k, sha(readFileSync(p))]));
  sandbox(["destroy", RUN], {}, { allowFail: true });
  host.before = JSON.parse(sandbox(["snapshot"]));
  // ===== the Hub and the device core =====
  sandbox(["core-start", RUN, DEV]);
  const info = JSON.parse(sandbox(["hub-start", RUN, String(port)], { REA_GW_BIN: hubBin, REA_HUB_CONNECTORS: "1", REA_HUB_NAME: "M09 S2 Sandbox Hub", SHELL: `${ROOT}/scripts/m08/neutral-shell.sh` }).trim().split("\n").pop());
  hubUp = true;
  mkdirSync(UH, { recursive: true }); mkdirSync(WORK, { recursive: true });
  const A = owner(info.hub);
  const token = readFileSync(info.setup_token_file, "utf8").trim();
  const setup = await A.call("POST", "/api/v1/setup", { token, username: "owner", password: PW });
  const login = await A.login();
  const reauth = (await A.call("POST", "/api/v2/auth/reauth", { password: PW })).status;
  const on = (await A.call("PUT", "/api/v2/settings/ecosystem", { connectors_enabled: true })).status;
  record("sandbox Hub up: owner, step-up, desktop connections on", setup.status === 200 && login === 200 && reauth === 200 && on === 200, `${setup.status} ${login} ${reauth} ${on}`);

  // ===== 1. the 0.8.0 layout: pair with the Secret Service under the default old home =====
  const win = await A.call("POST", "/api/v2/pairing/windows");
  const p1 = keyringPhase("phase1", `set -u
cd "${WORK}"
${ITEMS}
"$1" --json pair --hub "$2" --code "$3" --name "M09 S2 Desk" --allow-insecure-loopback > pair.json 2> pair.err
for i in $(seq 200); do [ -f "$XDG_CONFIG_HOME/herdr-rea/connector/device.json" ] && break; sleep 0.2; done # name-check: keep (the 0.8.0 folder under test)
for i in $(seq 150); do "$1" --json status > status1.json 2>/dev/null; grep -q '"state":"online"' status1.json && break; sleep 0.2; done
items > items1.txt
"$1" --json stop > stop1.json 2>&1
ls -1 "$XDG_CONFIG_HOME" > config1.txt
`, [oldConn, info.hub, win.json?.code ?? ""]);
  const p1done = done(p1);
  let pair = null;
  await until(() => { try { pair = JSON.parse(readFileSync(`${WORK}/pair.json`, "utf8")); return true; } catch { return false; } }, 30000);
  const ap = await A.call("POST", `/api/v2/pairing/requests/${pair?.request_id}/approve`, { fingerprint_confirmed: true });
  const r1 = await p1done;
  const status1 = JSON.parse(readFileSync(`${WORK}/status1.json`, "utf8"));
  const items1 = parseItems(readFileSync(`${WORK}/items1.txt`, "utf8"));
  const device1 = JSON.parse(readFileSync(`${OLD}/connector/device.json`, "utf8"));
  const oldTag = sha(realpathSync(OLD)).slice(0, 16);
  metrics.phase1 = { exit: r1.code, pair_ok: pair?.ok, approve: ap.status, state: status1.state, key_store: status1.key_store, items: items1.length, slots: items1.map((i) => i.attrs.slot).sort() };
  record("1. the 0.8.0-layout connector pairs under $XDG_CONFIG_HOME/herdr-rea with the Secret Service and goes online", r1.code === 0 && pair?.ok === true && ap.status === 200 && status1.state === "online" && status1.key_store === "secret-service" && existsSync(`${OLD}/connector/device.json`) && !existsSync(NEW), JSON.stringify(metrics.phase1)); // name-check: keep (the 0.8.0 folder under test)
  record("1. its key-store items carry the canonical old home's tag", items1.length > 0 && items1.every((i) => i.attrs.home_tag === oldTag && i.attrs.hub_id === device1.hub_id && i.attrs.application === "herdr-rea-connector"), `${items1.length} items`); // name-check: keep (the kept keyring application name)
  const devicesBefore = (await A.call("GET", "/api/v2/devices")).json ?? [];

  // ===== 2. a 0.8.0 desktop's files =====
  mkdirSync(`${OLD}/layouts`, { recursive: true }); mkdirSync(`${OLD}/mods/note`, { recursive: true }); mkdirSync(`${OLD}/data`, { recursive: true });
  writeFileSync(`${OLD}/settings.json`, "{\n  \"theme\": \"dark\",\n  \"x-odd\" : [1, 2.50, \"\\u00e9\"]\n}\n");
  writeFileSync(`${OLD}/keys.json`, "{\"ctrl+t\": \"tab.new\"}\n");
  writeFileSync(`${OLD}/layouts/main.json`, "{\"panes\": 2}");
  writeFileSync(`${OLD}/mods/note/main.js`, "export default 1;\n");
  writeFileSync(`${OLD}/data/rea-programs.json`, "[]");
  const before = tree(OLD);
  record("2. the 0.8.0 home holds settings, keys, a layout, a mod, the lost-programs record and the pairing", ["settings.json", "keys.json", "layouts/main.json", "mods/note/main.js", "data/rea-programs.json", "connector/device.json"].every((f) => before[f]?.kind === "file"), `${Object.keys(before).length} entries`);

  // ===== 3 and 4. a new session bus, the same keyring on disk: the new connector =====
  const p2 = keyringPhase("phase2", `set -u
cd "${WORK}"
${ITEMS}
items > items2-before.txt
"$1" --json status > status2-first.json 2> status2-first.err
ls -1a "$XDG_CONFIG_HOME" > config2.txt
"$1" --json ensure-running > ensure2.json 2>&1
for i in $(seq 150); do "$1" --json status > status2.json 2>/dev/null; grep -q '"state":"online"' status2.json && break; sleep 0.2; done
touch online.flag
for i in $(seq 300); do [ -f hubchecked.flag ] && break; sleep 0.2; done
items > items2-after.txt
"$1" --json stop > stop2.json 2>&1
`, [newConn]);
  const p2done = done(p2);
  await until(() => existsSync(`${WORK}/online.flag`), 60000);
  const devicesOnline = (await A.call("GET", "/api/v2/devices")).json ?? [];
  writeFileSync(`${WORK}/hubchecked.flag`, "");
  const r2 = await p2done;
  const first = JSON.parse(readFileSync(`${WORK}/status2-first.json`, "utf8"));
  const status2 = JSON.parse(readFileSync(`${WORK}/status2.json`, "utf8"));
  const config2 = readFileSync(`${WORK}/config2.txt`, "utf8").split("\n").filter(Boolean);
  const itemsBefore2 = parseItems(readFileSync(`${WORK}/items2-before.txt`, "utf8"));
  const itemsAfter2 = parseItems(readFileSync(`${WORK}/items2-after.txt`, "utf8"));
  const migrated = existsSync(`${NEW}/migrated-from.json`) ? JSON.parse(readFileSync(`${NEW}/migrated-from.json`, "utf8")) : null;
  const pin = existsSync(`${NEW}/connector/home_tag.pinned`) ? readFileSync(`${NEW}/connector/home_tag.pinned`, "utf8").trim() : null;
  const after = existsSync(NEW) ? tree(NEW) : {};
  // The files the move and the new run write; everything else must be byte-identical.
  const changing = /^(migrated-from\.json|connector\/(home_tag\.pinned|audit\.jsonl.*|status\.json|connector\.log.*|connector\.lock|inbox(\/.*)?|prefs-applied\.json|prefs-pending\.json|registry\.json|answered\.json|uploads\.json|policy\.json))$/;
  const diff = [...new Set([...Object.keys(before), ...Object.keys(after)])].filter((k) => !changing.test(k) && JSON.stringify(before[k]) !== JSON.stringify(after[k]));
  const audit = existsSync(`${NEW}/connector/audit.jsonl`) ? readFileSync(`${NEW}/connector/audit.jsonl`, "utf8").split("\n").filter(Boolean).map((l) => { try { return JSON.parse(l); } catch { return {}; } }) : [];
  metrics.move = { first_command_ok: first.ok, config_after_first_command: config2, migrated_from: migrated && { ...migrated, from: redact(migrated.from), to: redact(migrated.to) }, pinned_equals_old_tag: pin === oldTag, new_path_tag_differs: sha(realpathSync(NEW)).slice(0, 16) !== oldTag, entries_compared: Object.keys(before).length, differing: diff, audit_home_migrated: audit.filter((l) => l.kind === "home_migrated").length };
  record("3. the first command of the new connector moves the default home: optermix exists, herdr-rea is gone, nothing else is left beside it but the move lock file (kept on purpose, review S2 finding 1)", first.ok === true && existsSync(NEW) && !existsSync(OLD) && config2.includes("optermix") && !config2.some((n) => n.startsWith("herdr-rea") || n.startsWith("optermix.")), JSON.stringify(config2)); // name-check: keep (the 0.8.0 folder under test)
  record("3. migrated-from.json: by the connector, rename, the old tag pinned; one home_migrated audit line", migrated?.method === "rename" && migrated?.pinned_home_tag === oldTag && migrated?.by === "optermix-connector" && pin === oldTag && metrics.move.audit_home_migrated === 1 && metrics.move.new_path_tag_differs, JSON.stringify({ method: migrated?.method, by: migrated?.by, pinned: pin === oldTag }));
  record("3. settings, keys, layout, mod, lost-programs record and device.json are byte-identical (permissions too)", diff.length === 0, diff.join(","));
  const device2 = JSON.parse(readFileSync(`${NEW}/connector/device.json`, "utf8"));
  const d1 = devicesBefore.find((d) => d.device_id === device1.device_id), d2 = devicesOnline.find((d) => d.device_id === device1.device_id);
  metrics.auth = { exit: r2.code, state: status2.state, devices_before: devicesBefore.length, devices_after: devicesOnline.length, same_device_id: device2.device_id === device1.device_id && device2.hub_id === device1.hub_id, online_on_hub: d2?.online, fpr_same: !!d1 && d1.pubkey_fpr === d2?.pubkey_fpr, key_rotated: d2?.key_rotated ?? null, last_seen_advanced: (d2?.last_seen ?? 0) >= (d1?.last_seen ?? 0) };
  record("4. the new connector authenticates to the Hub as the same device: online, same device_id and key, no new pairing, no rotation", r2.code === 0 && status2.state === "online" && metrics.auth.same_device_id && d2?.online === true && metrics.auth.fpr_same && devicesOnline.length === devicesBefore.length && !d2?.key_rotated && !d2?.revoked, JSON.stringify(metrics.auth));
  const sig = (items) => JSON.stringify(items.map((i) => ({ attrs: i.attrs, label: i.label, created: i.created, modified: i.modified })));
  metrics.items = { phase1: items1.length, phase2_before: itemsBefore2.length, phase2_after: itemsAfter2.length, unchanged_across_move: sig(items1) === sig(itemsBefore2) && sig(itemsBefore2) === sig(itemsAfter2), tags: [...new Set(itemsAfter2.map((i) => i.attrs.home_tag))].length };
  record("4. the key-store items are unchanged (count, attributes, label, created and modified times): no secret copied or rewritten", metrics.items.unchanged_across_move && itemsAfter2.length === items1.length && itemsAfter2.every((i) => i.attrs.home_tag === oldTag), JSON.stringify(metrics.items));
} catch (e) {
  record("run completed", false, redact(e.stack || e));
} finally {
  const cleanup = {};
  try { sandbox(["exec", RUN, DEV, "env", "-u", "HERDR_APP_HOME", `HOME=${UH}`, newConn, "--json", "stop"], {}, { allowFail: true }); } catch {}
  if (hubUp) cleanup.hub_stop = sandbox(["hub-stop", RUN], {}, { allowFail: true }).trim().slice(0, 200);
  cleanup.core_stop = sandbox(["core-stop", RUN, DEV], {}, { allowFail: true }).trim().slice(0, 300);
  cleanup.destroy = sandbox(["destroy", RUN], {}, { allowFail: true }).trim();
  cleanup.left = existsSync(`${SB_ROOT}/${RUN}`);
  host.after = JSON.parse(sandbox(["snapshot"]));
  const same = JSON.stringify(host.before?.strict) === JSON.stringify(host.after?.strict) && JSON.stringify(host.before?.info) === JSON.stringify(host.after?.info) && JSON.stringify(host.before?.person_core_runtime) === JSON.stringify(host.after?.person_core_runtime) && JSON.stringify(host.before?.shell_history) === JSON.stringify(host.after?.shell_history);
  record("cleanup: everything started is stopped, the run destroyed; the person's core, keyrings, home folder and shell history unchanged", !cleanup.left && same, JSON.stringify({ left: cleanup.left, same }));
  const summary = {
    label: "newly executed",
    slice: "M09 S2",
    command: "M08_SANDBOX_ROOT=<repo>/.tools/m09/s2 scripts/heavy.sh 1200 node scripts/m09-s2-home-move.mjs <port> <old-connector> <new-connector> <hub> <out.json>",
    start: started,
    end: new Date().toISOString(),
    passed: checks.filter((c) => c.ok).length,
    failed: checks.filter((c) => !c.ok).length,
    checks,
    metrics,
    cleanup: { left: cleanup.left, destroy: cleanup.destroy },
    host_unchanged: { strict: JSON.stringify(host.before?.strict) === JSON.stringify(host.after?.strict), info: JSON.stringify(host.before?.info) === JSON.stringify(host.after?.info), shell_history: JSON.stringify(host.before?.shell_history) === JSON.stringify(host.after?.shell_history) },
  };
  writeFileSync(out, JSON.stringify(JSON.parse(redact(JSON.stringify(summary))), null, 2) + "\n");
  console.log(`${summary.passed} passed, ${summary.failed} failed`);
  process.exit(summary.failed ? 1 : 0);
}
