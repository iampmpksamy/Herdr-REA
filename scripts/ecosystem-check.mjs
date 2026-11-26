// HERDR REA M08 (S15): `herdr-app check` on the Settings mod with its Ecosystem section in each
// state and on each page, in the real QuickJS host (so every element method the page calls exists).
// No connector, core or Hub is used: each scenario sets the page's state after init (as the Rust
// render tests' wrapper does), and `checking()` keeps the page from running anything.
//
//   node scripts/ecosystem-check.mjs <herdr-app> <work dir> [out.json]
// Run it inside an M08 sandbox device (scripts/m08-sandbox.sh exec <run> <dev> ...) through heavy.sh.
import { execFileSync } from "node:child_process";
import { cpSync, mkdirSync, readdirSync, renameSync, rmSync, writeFileSync } from "node:fs";
import { dirname, join, resolve } from "node:path";
import { homedir } from "node:os";
import { fileURLToPath } from "node:url";

const ROOT = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const [bin, work, out] = process.argv.slice(2);
if (!bin || !work) { console.error("usage: ecosystem-check.mjs <herdr-app> <work dir> [out.json]"); process.exit(2); }

const now = Date.now();
const hub = { url: "https://hub.example.test", id: "hb_0123456789abcdefghjkmnpqrs", name: "Test Hub", version: "0.8.0", fpr: "3F2A-91C0-7B4E-D815" };
const base = (state, extra = {}) => ({ v: 1, state, sync: "up_to_date", since_ms: now - 1000, last_sync_ms: null, rtt_ms: null, hub: null, device: null, machine_id: null, protocol: "rea-connector.v1", connector_version: "0.8.0", pending_prefs: 0, conflicts: [], error: null, ...extra });
const online = (extra = {}) => base("online", { hub, device: { id: "dv_0123456789abcdefghjkmnpqrs", name: "Test PC" }, machine_id: "mc_0123456789abcdefghjkmnpqrs", last_sync_ms: now - 4000, rtt_ms: 18, running: true, paired: true, key_store: "file", pid: 4242, ...extra });
const policy = { v: 1, remote_access: true, capabilities: { view: true, layout_edit: true, control: true, start: false, end: false, files: false, git: false, agent_answer: false }, roots: [{ id: "r1", label: "work", path: "/work" }], start_roots: ["/work/start"], sync: { prefs: true, theme: false, fonts: false, terminal: false }, autostart: false };
const registry = { machines: [{ machine_id: "mc_0123456789abcdefghjkmnpqrs", display_name: "test-pc", role: "desktop", state: "online", os: "linux", last_seen: now }, { machine_id: "mc_zzzzzzzzzzzzzzzzzzzzzzzzzz", display_name: "nas", role: "ssh", state: "pending_review", os: null, last_seen: null }], devices: [{ device_id: "dv_0123456789abcdefghjkmnpqrs", name: "Test PC", os: "linux", online: true, last_seen: now }, { device_id: "dv_zzzzzzzzzzzzzzzzzzzzzzzzzz", name: "Pixel 8", os: "android", online: false, last_seen: now - 7200000 }] };
const probed = { ok: true, json: { ok: true, hub: { hub_id: hub.id, name: hub.name, version: hub.version, hub_fpr: hub.fpr, protocols: ["rea-connector.v1"], connectors_enabled: true, pairing_open: false }, tls: { verified: true, issuer: "CN=Test CA", subject: "CN=hub", not_after: "2027-01-01", spki_sha256: "c3BraQ==" }, compatible: true, url: hub.url } };
const conflicts = [{ key: "theme", local: "atom-one-dark", server: "graphite", server_rev: 7 }];

// name -> the lines run after Settings.init (the page's state; nothing is executed).
const scenarios = {
  "look": null,
  "eco-local": { status: base("local") },
  "eco-not-installed": { installed: false, status: null },
  "eco-local-http": { status: base("local"), setup: "e.urlInput.set_value('http://127.0.0.1:18080'); e.probed = { ok: false, code: 'unreachable', message: 'The Hub didn\\'t answer.' }; e.needFileStore = true; e.caFile = '/etc/ssl/lan-ca.pem'; e.message = { ok: false, text: 'Enter a device name.' };" },
  "eco-probed": { status: base("local"), setup: `e.probed = ${JSON.stringify(probed)};` },
  "eco-pending": { status: base("pairing_pending", { hub, device: { id: "", name: "Test PC" }, fingerprint: "7F3A-91C2-0BD4-55E1", expires_at: now + 500000, running: false, paired: false }) },
  "eco-denied": { status: base("denied", { hub, paired: false }) },
  "eco-claimed": { status: base("error", { hub, paired: false, error: { code: "claimed", message: "lost" } }) },
  "eco-account": { status: online(), page: "account" },
  "eco-server": { status: online({ running: false, stale: true, state: "offline" }), page: "server", setup: `e.confirm = 'forget'; e.probed = ${JSON.stringify(probed)};` },
  "eco-devices": { status: online(), page: "devices" },
  "eco-machines": { status: online(), page: "machines" },
  "eco-sync": { status: online({ conflicts, pending_prefs: 1 }), page: "sync", setup: "e.plan = ['re-read herdr-app', 'send a fresh snapshot'];" },
  "eco-sync-prefs": { status: online({ conflicts, sync: "synchronizing" }), page: "sync", setup: "e.version = { connector_version: '0.8.0', protocol: 'rea-connector.v1', features: ['prefs'] };" },
  "eco-prefs": { status: online(), page: "prefs", setup: "e.applied = { revs: { theme: 3 }, values: { theme: 'graphite', favorites: ['mc_0123456789abcdefghjkmnpqrs:sp1'] } };" },
  "eco-security": { status: online({ autostart: true }), page: "security" },
  "eco-security-off": { status: online({ state: "disabled" }), page: "security", setup: "e.policy = { ...e.policy, remote_access: false }; e.busy = 'policy:capabilities.control';" },
  "eco-audit": { status: online(), page: "audit", setup: `e.audit = [{ ts: ${now}, kind: 'stream_open', client_label: 'Chrome', address: 't1', result: 'ok' }, { ts: ${now}, kind: 'lease_take', result: 'refused' }];` },
  "eco-diagnostics": { status: online({ error: { code: "offline", message: "x" }, held: "pending_review", core: "up" }), page: "diagnostics", setup: "e.log = { lines: ['2026-11-26 INFO link up'], note: 'tail' }; e.copied = true;" },
  "eco-privacy": { status: online(), page: "privacy" },
  "eco-revoked": { status: online({ state: "revoked", error: { code: "revoked_unconfirmed", message: "x" } }), page: "account", setup: "e.message = { ok: true, text: 'done' };" },
  "eco-revoked-final": { status: base("revoked", { hub, paired: false }) },
  "eco-held": { status: online({ held: "core_identity_changed" }), page: "machines" },
  "eco-access": { status: base("local"), setup: "e.urlInput.set_value('https://hub.example.test'); e.probed = { ok: false, code: 'bad_hub', message: e.errorText({ code: 'bad_hub', message: 'GET /api/v2/hub answered 302' }) };" },
  // Review fixes (S15 review): a stopped connector, remote access off with no daemon, Pair again
  // on a refused credential, a certificate failure on the paired page, a log over 1 MiB, a wrong code.
  "eco-stopped": { status: online({ state: "offline", running: false, error: { code: "stopped", message: "stop" } }), page: "server" },
  "eco-remote-off": { status: online({ state: "offline", running: false }), page: "diagnostics", setup: "e.policy = { ...e.policy, remote_access: false };" },
  "eco-pair-again": { status: online({ state: "auth_required", error: { code: "credential_expired", message: "x" } }), page: "server", setup: "e.confirm = 'pair-again';" },
  "eco-paired-tls": { status: online(), page: "server", setup: "e.probed = { ok: false, code: 'unreachable', message: e.errorText({ code: 'unreachable', message: 'TLS with hub.example.test:443 failed: invalid peer certificate: UnknownIssuer' }) };" },
  "eco-log-big": { status: online(), page: "diagnostics", setup: "e.log = { lines: [new Date().toLocaleString() + ' info link up'], note: 'The last 60 lines (connector.log is over 1 MiB).' };" },
  "eco-bad-code": { status: base("local"), setup: "e.message = { ok: false, text: e.errorText({ code: 'bad_code', message: 'the Hub refused the pairing request (403)' }) };" },
};

// Evidence carries no personal paths.
const clean = (t) => String(t).replaceAll(resolve(work), "<work>").replaceAll(work, "<work>").replaceAll(ROOT, "<repo>").replaceAll(homedir(), "~");

rmSync(work, { recursive: true, force: true });
mkdirSync(work, { recursive: true });
const results = [];
const started = new Date().toISOString();
for (const [name, sc] of Object.entries(scenarios)) {
  const dir = join(work, name);
  cpSync(join(ROOT, "defaults/frame/settings"), dir, { recursive: true });
  if (sc) {
    renameSync(join(dir, "main.js"), join(dir, "real.js"));
    const lines = [
      "this.section = 'ecosystem';",
      "const e = this.ecosystem();",
      `e.installed = ${sc.installed === false ? "false" : "true"};`,
      `e.status = ${JSON.stringify(sc.status)};`,
      `e.policy = ${JSON.stringify(policy)};`,
      `e.registry = ${JSON.stringify(registry)};`,
      `e.version = { connector_version: '0.8.0', protocol: 'rea-connector.v1' };`,
      sc.page ? `e.page = '${sc.page}';` : "",
      sc.setup ?? "",
    ];
    writeFileSync(join(dir, "main.js"), `import Real from './real.js';\nexport default class Scenario extends Real {\n  init(props, cx) {\n    super.init(props, cx);\n    ${lines.filter(Boolean).join("\n    ")}\n  }\n}\n`);
  }
  let code = 0, text = "";
  try {
    text = execFileSync(bin, ["check", dir], { encoding: "utf8", stdio: ["ignore", "pipe", "pipe"], timeout: 60000 });
  } catch (e) {
    code = e.status ?? -1;
    text = `${e.stdout ?? ""}${e.stderr ?? ""}`;
  }
  const pass = code === 0 && /check passed/i.test(text);
  results.push({ scenario: name, result: pass ? "PASS" : "FAIL", exit: code, output: clean(text.trim().split("\n").slice(-6).join("\n")).slice(0, 1500) });
  console.log(`${pass ? "PASS" : "FAIL"}  ${name}${pass ? "" : `\n${text.trim().slice(-1500)}`}`);
}
const failed = results.filter((r) => r.result !== "PASS").length;
const summary = { suite: "herdr-app check: Settings with the Ecosystem section in each state and page", label: "newly executed", started, ended: new Date().toISOString(), passed: results.length - failed, failed, results };
if (out) writeFileSync(out, `${JSON.stringify(summary, null, 1)}\n`);
console.log(`${results.length - failed} passed, ${failed} failed`);
process.exit(failed ? 1 : 0);
