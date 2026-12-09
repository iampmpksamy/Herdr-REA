// HERDR REA M08 (S15): Settings > Ecosystem without a window, a core or a Hub.
// The real settings mod (main.js + ecosystem.js) runs against fake gpui elements, a mocked `exec`
// that answers like `optermix-connector --json`, and a fake <app home>/connector/ folder on disk.
//   bun test scripts/ecosystem.test.ts
import { afterEach, expect, test } from "bun:test";
import { existsSync } from "node:fs";
import { mkdir, mkdtemp, readFile, rm, writeFile } from "node:fs/promises";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";

const ecoSource = await readFile(new URL("../defaults/frame/settings/ecosystem.js", import.meta.url), "utf8");
const mainSource = await readFile(new URL("../defaults/frame/settings/main.js", import.meta.url), "utf8");
const CONNECTOR_BIN = new URL("../connector/target/debug/optermix-connector", import.meta.url).pathname;

// ---- fake gpui elements ---------------------------------------------------------------------

type Node = { kind: string; id?: string; texts: string[]; kids: Node[]; click?: Function; disabled?: boolean; tooltip?: string; input?: any; parent?: Node; text?: string; actions?: Record<string, Function> };

function el(kind: string, extra: Partial<Node> = {}): any {
  const node: Node = { kind, texts: [], kids: [], ...extra };
  const proxy: any = new Proxy(node, {
    get(target, prop) {
      if (prop === "__node") return target;
      if (prop === "then") return undefined;
      return (...args: any[]) => {
        switch (prop) {
          case "id": target.id = String(args[0]); break;
          case "child": add(target, args[0]); break;
          case "children": for (const c of args[0]) add(target, c); break;
          case "on_click": target.click = args[0]; break;
          case "when": return args[0] ? args[1](proxy) : proxy;
          case "map": return args[0](proxy);
          case "hover": args[0](el("style")); break;
          case "disabled": target.disabled = Boolean(args[0]); break;
          case "tooltip": target.tooltip = String(args[0]); break;
          // Like materialize.rs: the first handler registered for an action id is the one that runs.
          case "on_action": target.actions ??= {}; target.actions[String(args[0])] ??= args[1]; break;
          default: break;
        }
        return proxy;
      };
    },
  });
  return proxy;
}

function add(target: Node, c: any) {
  if (c === undefined || c === null) throw new Error(`a null child in ${target.kind}#${target.id ?? ""}`);
  if (typeof c === "string" || typeof c === "number" || typeof c === "boolean") {
    target.kids.push({ kind: "text", text: String(c), texts: [], kids: [] });
    return;
  }
  const n: Node = c.__node;
  if (!n) throw new Error(`not an element: ${String(c)}`);
  if (n.parent) throw new Error(`element already added to a parent: ${n.kind}#${n.id ?? ""}`);
  n.parent = target;
  target.kids.push(n);
}

const walk = (n: Node, f: (n: Node) => void) => { f(n); n.kids.forEach((k) => walk(k, f)); };
const textOf = (n: Node) => { const out: string[] = []; walk(n, (x) => { if (x.kind === "text") out.push(x.text!); }); return out.join("\n"); };
const findId = (n: Node, id: string) => { let found: Node | undefined; walk(n, (x) => { if (x.id === id) found = x; }); return found; };
const ids = (n: Node) => { const out: string[] = []; walk(n, (x) => { if (x.id) out.push(x.id); }); return out; };

function inputState(options: any = {}) {
  const handlers: Record<string, Function> = {};
  let value = options.value ?? "";
  return { value: () => value, set_value: (v: string) => { value = v; }, on: (e: string, f: Function) => { handlers[e] = f; return true; }, focus() {}, blur() {}, set_selected_range() {}, handlers, placeholder: options.placeholder };
}

// ---- the fake connector (CLI + folder) ------------------------------------------------------

const FPR = "7F3A-91C2-0BD4-55E1";
const HUB = { url: "https://hub.example.test", id: "hb_0123456789abcdefghjkmnpqrs", name: "Test Hub", version: "0.8.0", fpr: "3F2A-91C0-7B4E-D815" };
const MACHINE = "mc_0123456789abcdefghjkmnpqrs";
const DEVICE = "dv_0123456789abcdefghjkmnpqrs";
const CODE = "K7QP2-M9XRD";
const SECRET_MARKER = "SEED-MARKER-never-shown-4c1f";
// connector.log lines as log.rs writes them: "<ms> <level> <message>".
const LOG_MS = Date.now() - 5000;
const MiB = 1024 * 1024;
const PROBE = {
  ok: true,
  hub: { hub_id: HUB.id, name: HUB.name, version: HUB.version, hub_fpr: HUB.fpr, protocols: ["rea-connector.v1", "rea-sync.v1"], connectors_enabled: true, pairing_open: true },
  tls: { verified: true, issuer: "CN=Test CA", subject: "CN=hub.example.test", not_after: "2027-01-01T00:00:00Z", spki_sha256: "c3BraQ==" },
  compatible: true,
  url: HUB.url,
};

function baseStatus(state: string, extra: any = {}) {
  return { v: 1, state, sync: "up_to_date", since_ms: Date.now() - 1000, last_sync_ms: null, rtt_ms: null, hub: null, device: null, machine_id: null, protocol: "rea-connector.v1", connector_version: "0.8.0", pending_prefs: 0, conflicts: [], error: null, ...extra };
}
const online = (extra: any = {}) => baseStatus("online", { hub: HUB, device: { id: DEVICE, name: "Test PC" }, machine_id: MACHINE, last_sync_ms: Date.now() - 12000, rtt_ms: 18, core: "up", pid: 4242, ...extra });

class FakeConnector {
  calls: { args: string[]; options: any }[] = [];
  others: { cmd: string; args: string[] }[] = [];
  reads: string[] = [];
  features: string[] = [];
  installed = true;
  running = true;
  keyStore = "secret-service";
  autostart = false;
  answers: Record<string, any> = {};
  policy: any = { v: 1, remote_access: true, capabilities: { view: true, layout_edit: true, control: false, start: false, end: false, files: false, git: false, agent_answer: false }, roots: [], start_roots: [], sync: { prefs: false, theme: false, fonts: false, terminal: false }, autostart: false };
  constructor(public home: string) {}
  get dir() { return join(this.home, "connector"); }
  async put(name: string, value: any) { await mkdir(this.dir, { recursive: true }); await writeFile(join(this.dir, name), typeof value === "string" ? value : JSON.stringify(value)); }
  async status(s: any) { await this.put("status.json", s); }
  async drop(name: string) { await rm(join(this.dir, name), { force: true }); }
  async json(name: string) { try { return JSON.parse(await readFile(join(this.dir, name), "utf8")); } catch { return null; } }
  words() { return this.calls.map((c) => c.args.slice(2, -1).join(" ")); }
  pid = 4242;
  /** A daemon starts: a new pid, and (paired) it dials out and writes online. */
  async start() {
    if (this.running) return;
    this.running = true;
    this.pid += 1;
    const s = await this.json("status.json");
    if (s && existsSync(join(this.dir, "device.json"))) await this.status({ ...s, state: "online", error: null, pid: this.pid });
  }

  async exec(cmd: string, args: string[] = [], options: any = {}) {
    if (cmd !== "optermix-connector") {
      this.others.push({ cmd, args });
      expect(options.timeout).toBe(15000);
      if (cmd === "hostname") return { code: 0, stdout: "test-pc\n", stderr: "" };
      if (cmd === "xdg-open") return { code: 0, stdout: "", stderr: "" };
      if (cmd === "tail") {
        // Only ever the end of connector.log, with no shell.
        expect(args).toEqual(["-n", "60", join(this.dir, "connector.log")]);
        const lines = (await readFile(args[2], "utf8")).split("\n").filter(Boolean);
        return { code: 0, stdout: `${lines.slice(-60).join("\n")}\n`, stderr: "" };
      }
      throw new Error(`unexpected program ${cmd}`);
    }
    this.calls.push({ args, options });
    if (!this.installed) throw new Error("cannot run optermix-connector: No such file or directory (os error 2)");
    // Every connector command: this app home, JSON, the 15 s limit.
    expect(args.slice(0, 2)).toEqual(["--home", this.home]);
    expect(args.at(-1)).toBe("--json");
    expect(options).toEqual({ timeout: 15000 });
    const out = await this.answer(args.slice(2, -1));
    const code = out.ok === false ? (out.error?.code === "usage" ? 2 : 1) : 0;
    return { code, stdout: `${JSON.stringify(out)}\n`, stderr: "" };
  }

  async answer(w: string[]): Promise<any> {
    const key = ["policy", "audit", "autostart", "prefs"].includes(w[0]) ? `${w[0]} ${w[1]}` : w[0];
    const given = this.answers[key];
    if (given) return typeof given === "function" ? given(w) : given;
    const flag = (f: string) => { const i = w.indexOf(f); return i >= 0 ? w[i + 1] : undefined; };
    const paired = existsSync(join(this.dir, "device.json"));
    switch (key) {
      case "status": {
        const s = (await this.json("status.json")) ?? baseStatus(existsSync(join(this.dir, "pairing.json")) ? "pairing_pending" : "local");
        const stale = !this.running && ["online", "connecting"].includes(s.state);
        return { ...s, ...(stale ? { state: "offline" } : {}), ok: true, running: this.running, paired, stale, key_store: paired ? this.keyStore : null, autostart: this.autostart };
      }
      case "version": return { ok: true, connector_version: "0.8.0", protocol: "rea-connector.v1", min_core: "0.1.22", ...(this.features.length ? { features: this.features } : {}) };
      case "policy get": return { ok: true, exists: true, policy: this.policy };
      case "policy set": {
        for (const a of w.slice(2)) {
          const [k, v] = [a.slice(0, a.indexOf("=")), a.slice(a.indexOf("=") + 1)];
          const [top, sub] = k.split(".");
          if (sub) this.policy[top][sub] = v === "true";
          else this.policy[top] = ["roots", "start_roots"].includes(top) ? JSON.parse(v) : v === "true";
        }
        await this.put("policy.json", this.policy);
        return { ok: true, policy: this.policy };
      }
      case "probe": return { ...PROBE, url: flag("--hub") };
      case "pair": {
        const expires = Date.now() + 600000;
        await this.put("pairing.json", { v: 1, hub_url: flag("--hub"), hub_id: HUB.id, hub_pubkey: "x", hub_name: HUB.name, request_id: "pr_0123456789abcdefghjkmnpqrs", fingerprint: FPR, expires_at: expires, key_store: "secret-service" });
        await this.status(baseStatus("pairing_pending", { fingerprint: FPR, expires_at: expires, hub: { ...HUB, url: flag("--hub") }, device: { id: "", name: flag("--name") } }));
        return { ok: true, request_id: "pr_0123456789abcdefghjkmnpqrs", fingerprint: FPR, expires_at: expires, key_store: w.includes("--key-store") ? "file" : "secret-service", daemon_running: true };
      }
      case "forget": {
        for (const f of ["device.json", "pairing.json", "registry.json"]) await this.drop(f);
        await this.status(baseStatus("local"));
        return { ok: true, daemon_stopped: true, hub: paired ? { revoked: true, status: 200 } : null, keys_deleted: true, key_error: null };
      }
      // As cli.rs: `disable` writes policy.json; a running daemon then writes `disabled` and exits.
      // With no daemon nobody rewrites status.json. `enable` starts one (it dials out: online).
      case "disable": {
        this.policy.remote_access = false;
        await this.put("policy.json", this.policy);
        if (this.running) { await this.status({ ...(await this.json("status.json")), state: "disabled", error: null }); this.running = false; }
        return { ok: true, remote_access: false, running: false };
      }
      case "enable": {
        this.policy.remote_access = true;
        await this.put("policy.json", this.policy);
        await this.start();
        return { ok: true, remote_access: true, running: true };
      }
      case "sync-now": case "rotate": return this.running ? { ok: true, requested: key } : { ok: false, error: { code: "not_running", message: "the connector is not running" } };
      case "repair": return w.includes("--dry-run") ? { ok: true, dry_run: true, running: true, would: ["re-read herdr-app and rea.control from the local core", "send the Hub a fresh snapshot", "keep every terminal, layout and key as it is"] } : { ok: true, dry_run: false, requested: true, did: [] };
      case "audit tail": return { ok: true, lines: [{ ts: Date.now() - 60000, kind: "pairing_approved", result: "ok" }, { ts: Date.now(), kind: "stream_open", client_label: "Chrome on Linux", address: "t1", result: "ok" }] };
      case "autostart enable": this.autostart = true; return { ok: true, autostart: true, entry: "unit" };
      case "autostart disable": this.autostart = false; return { ok: true, autostart: false, entry: "unit" };
      // The daemon's graceful stop (daemon.rs): offline, error {code: stopped, message: stop}.
      case "stop": {
        const was = this.running;
        if (was) { await this.status({ ...(await this.json("status.json")), state: "offline", error: { code: "stopped", message: "stop" } }); this.running = false; }
        return { ok: true, was_running: was, stopped: was };
      }
      case "ensure-running":
        if (!this.policy.remote_access) return { ok: true, running: false, started: false, reason: "disabled" };
        await this.start();
        return { ok: true, running: true, started: true, pid: this.pid };
      case "prefs resolve":
        return this.features.includes("prefs") ? { ok: true, key: flag("--key"), use: flag("--use") } : { ok: false, error: { code: "usage", message: 'unknown command "prefs"' } };
      default: return { ok: false, error: { code: "usage", message: `unknown command ${JSON.stringify(w[0])}` } };
    }
  }
}

// ---- loading the real mod ---------------------------------------------------------------------

function importNames(source: string) {
  return [...source.matchAll(/^import \{([^}]*)\} from "([^"]+)";/gm)].flatMap((m) => m[1].split(",").map((n) => n.trim()).filter(Boolean));
}

function loadEcosystem(values: Record<string, any>) {
  const names = importNames(ecoSource);
  const exported = [...ecoSource.matchAll(/^export (?:class|function|const) (\w+)/gm)].map((m) => m[1]);
  const body = ecoSource.replace(/^import .*;\r?\n/gm, "").replace(/^export (class|function|const) /gm, "$1 ");
  return new Function(...names, `${body}\nreturn { ${exported.join(", ")} };`)(...names.map((n) => { if (!(n in values)) throw new Error(`no mock for ${n}`); return values[n]; }));
}

function loadSettings(values: Record<string, any>) {
  const names = importNames(mainSource);
  const body = mainSource.replace(/^import .*;\r?\n/gm, "").replace("export default class Settings", "return class Settings");
  return new Function(...names, body)(...names.map((n) => { if (!(n in values)) throw new Error(`no mock for ${n}`); return values[n]; }));
}

// The window the settings overlay measures itself against (a gpui global in the app; since the
// 0.9.1 sync of herdr-app the Settings render reads its size).
(globalThis as any).window ??= { viewport_size: () => ({ width: 1280, height: 800 }) };

const homes: string[] = [];
afterEach(async () => { for (const h of homes.splice(0)) await rm(h, { recursive: true, force: true }); });

async function setup(opts: { section?: string; checking?: boolean; prepare?: (f: FakeConnector) => Promise<void> | void } = {}) {
  const home = await mkdtemp(join(tmpdir(), "rea-eco-"));
  homes.push(home);
  const fake = new FakeConnector(home);
  await opts.prepare?.(fake);
  const toasts: any[] = [];
  const watches: { resolve: (v: string[]) => void; path: string }[] = [];
  let watchWaiting = 0;
  let active = 0;
  const picks: (string | null)[] = [];
  const closed: string[] = [];
  const t = new Proxy({}, { get: (_t, k) => `#${String(k)}` });
  const values: Record<string, any> = {
    // gpui-kit / gpui-base
    View: class {}, div: () => el("div"), svg: (p: string) => el("svg", { tooltip: p }), image: () => el("image"),
    v_flex: () => el("v_flex"), h_flex: () => el("h_flex"),
    Scrollbar: { vertical: () => el("scrollbar") }, Popup: { new: () => el("popup") },
    InputState: { new: (o: any) => inputState(o) }, Input: { new: (state: any) => el("input", { input: state }) },
    // herdr
    exec: (cmd: string, args: string[], options: any) => fake.exec(cmd, args, options),
    readTextFile: async (path: string) => {
      if (path !== join(home, "settings.json")) fake.reads.push(path); // settings.json is the Settings window's own
      let text: string;
      try { text = await readFile(path, "utf8"); } catch { return null; }
      if (Buffer.byteLength(text) > MiB) throw new Error("Text file exceeds 1 MiB"); // src/mod_files.rs
      return text;
    },
    watchFolder: (path: string) => {
      let resolve!: (v: string[]) => void;
      watchWaiting++;
      const p: any = new Promise<string[]>((r) => { resolve = (v) => { watchWaiting--; r(v); }; });
      const entry = { resolve, path };
      watches.push(entry);
      p.cancel = () => { const i = watches.indexOf(entry); if (i >= 0) { watches.splice(i, 1); resolve([]); } };
      if (!existsSync(path)) { watches.splice(watches.indexOf(entry), 1); watchWaiting--; return Object.assign(Promise.reject(new Error("no such folder")), { cancel() {} }); }
      return p;
    },
    pickFolder: async () => picks.shift() ?? null,
    pickFiles: async () => null,
    appHome: () => home, home: () => "/home/test",
    checking: () => Boolean(opts.checking),
    window: () => ({ platform: "linux" }),
    updates: () => ({ app: { version: "0.8.0", ready: null, updates: false }, core: { version: "0.1.22", managed: null, ready: null, updating: false, error: null }, checked: null, checks: false, checking: false, notes: [] }),
    theme: () => t, themes: () => [], fonts: () => [], telemetry: () => null, settings: () => ({ zoom: 1 }), layouts: () => ["main"], shared: () => null,
    // Settings imports these since the 0.9.1 sync of herdr-app (Look): the layout in use and its options.
    layout: () => "main", layoutOptions: () => [], unavailableLayoutOptions: () => [],
    hc: async () => ({ code: 0, stdout: '{"machines":[]}', stderr: "" }), run: () => null, writeTextFile: async () => null, playSound: () => null,
    props: () => ({ section: opts.section ?? "ecosystem", overlay: "o1" }), closeOverlay: (id: string) => { closed.push(id); },
    notify: (n: any) => { toasts.push(n); return "toast"; }, knownAgents: async () => [], keys: () => [],
  };
  const eco = loadEcosystem(values);
  values.Ecosystem = eco.Ecosystem;
  const Settings = loadSettings(values);
  const timers: [number, Function][] = [];
  const cx: any = {
    notified: 0,
    notify() { cx.notified++; },
    focus_handle: () => ({ focus() {} }),
    spawn(fn: Function) {
      active++;
      const p = Promise.resolve().then(() => fn(cx)).finally(() => { active--; });
      p.catch((e) => { cx.errors.push(e); });
      return p;
    },
    errors: [] as any[],
    timer: { every(ms: number, fn: Function) { timers.push([ms, fn]); }, after() {} },
    stop_propagation() {},
    write_to_clipboard(text: string) { cx.clipboard = text; },
  };
  // Waits until every spawned task finished or waits on a folder watch.
  const settle = async () => {
    for (let i = 0; i < 2000; i++) {
      await new Promise((r) => setTimeout(r, 0));
      if (active <= watchWaiting) { await new Promise((r) => setTimeout(r, 0)); if (active <= watchWaiting) break; }
    }
    if (cx.errors.length) throw cx.errors[0];
  };
  const view = new Settings();
  view.init({}, cx);
  await settle();
  const s = {
    view, cx, fake, home, toasts, eco, picks, watches, settle, closed,
    get e() { return view.eco; },
    tree(): Node {
      const root = view.render(cx).__node;
      const all = ids(root);
      expect(all.length).toBe(new Set(all).size); // ids are unique in one render
      return root;
    },
    text() { return textOf(s.tree()); },
    find(id: string) { return findId(s.tree(), id); },
    async click(id: string) {
      const n = s.find(id);
      if (!n) throw new Error(`no element ${id} in:\n${s.text()}`);
      if (!n.click) throw new Error(`${id} has no click handler`);
      n.click({}, cx);
      await settle();
    },
    /** Esc in the real app: the host's `escape -> overlay.close` binding (Overlay context) runs
     * before any on_key_down, so the action goes to the Settings root's overlay.close handler,
     * or (none, or it lets the action through) the host closes the overlay. */
    esc(): "handled" | "closed" {
      const handler = s.tree().actions?.["overlay.close"];
      let through = !handler;
      if (handler) handler({}, { ...cx, propagate() { through = true; } });
      if (through) closed.push("o1");
      return through ? "closed" : "handled";
    },
    async tick(n = 1) { for (let i = 0; i < n; i++) { for (const [ms, fn] of timers) if (ms === 1000) fn(cx); await settle(); } },
    /** The connector wrote files: what watchFolder reports. */
    async changed(name = "status.json") { for (const w of watches.splice(0)) w.resolve([join(fake.dir, name)]); await settle(); },
    type(input: "url" | "code" | "name", value: string) { view.eco[`${input}Input`].set_value(value); },
  };
  return s;
}

// ---- tests ------------------------------------------------------------------------------------

test("Ecosystem sits after Machines; Machines and the other sections stay", async () => {
  const s = await setup({ section: "about" });
  const nav = ids(s.tree()).filter((id) => id.startsWith("st-s-"));
  expect(nav).toEqual(["st-s-look", "st-s-machines", "st-s-ecosystem", "st-s-agents", "st-s-alerts", "st-s-updates", "st-s-privacy", "st-s-shortcuts", "st-s-about"]);
  // Another section shown: the connector is not asked anything.
  expect(s.fake.calls).toEqual([]);
  expect(s.fake.reads).toEqual([]);
  await s.click("st-s-ecosystem");
  expect(s.fake.words().slice(0, 2)).toEqual(["status", "version"]);
  expect(s.text()).toContain("Local mode");
  // Leaving the section stops following status.json.
  await s.click("st-s-about");
  expect(s.watches.length).toBe(0);
});

const CHIPS: [string, any, string[]][] = [
  ["local", {}, ["Local mode"]],
  ["pairing_pending", {}, ["Waiting for approval"]],
  ["connecting", { paired: true }, ["Connecting…"]],
  ["online", { paired: true }, ["Online", "Up to date"]],
  ["online", { paired: true, sync: "synchronizing" }, ["Online", "Synchronizing"]],
  ["online", { paired: true, conflicts: [{ key: "theme", local: "a", server: "b", server_rev: 3 }] }, ["Online", "Conflict"]],
  ["online", { paired: true, conflicts: [{ key: "theme" }, { key: "font" }] }, ["Online", "Conflicts · 2"]],
  // The Hub holds the link (owner review, or the core's identity changed): Connected, nothing shared yet.
  ["online", { paired: true, held: "core_identity_changed" }, ["Connected", "Held for review"]],
  ["online", { paired: true, held: "pending_review" }, ["Connected", "Held for review"]],
  ["offline", { paired: true }, ["Offline"]],
  ["offline", { paired: true, stale: true }, ["Offline"]],
  // Stop connector, SIGTERM or logout: the daemon wrote offline + stopped and exited.
  ["offline", { paired: true, running: false, error: { code: "stopped", message: "stop" } }, ["Offline"]],
  // It died during a backoff wait: the last link error is still there, but nothing retries.
  ["offline", { paired: true, running: false, error: { code: "offline", message: "Http(501)" } }, ["Offline"]],
  ["offline", { paired: true, error: { code: "auth_failed", message: "auth" } }, ["Offline"]],
  ["offline", { paired: true, conflicts: [{ key: "theme" }] }, ["Offline", "Conflict"]],
  ["disabled", { paired: true }, ["Remote access off"]],
  ["revoked", { paired: true }, ["Revoked device"]],
  ["revoked", { paired: true, error: { code: "revoked_unconfirmed", message: "x" } }, ["Revoked device"]],
  // A proven revocation deletes device.json: no longer paired.
  ["revoked", {}, ["Revoked device"]],
  ["auth_required", { paired: true }, ["Authentication required"]],
  ["auth_required", { paired: true, error: { code: "server_identity_changed", message: "x" } }, ["Authentication required"]],
  ["auth_required", { paired: true, error: { code: "credential_expired", message: "x" } }, ["Authentication required"]],
  ["server_disabled", { paired: true }, ["Server disabled"]],
  ["identity_conflict", { paired: true }, ["Identity conflict"]],
  ["update_needed", { paired: true }, ["Update needed"]],
  ["denied", {}, ["Request denied"]],
  ["expired", {}, ["Request expired"]],
  ["error", {}, ["Error"]],
  ["error", { error: { code: "claimed", message: "lost" } }, ["Error"]],
];

test("status.json maps to the contract's chips for every state", async () => {
  const s = await setup({ section: "about" });
  const { statusChips, STATES, explain } = s.eco;
  expect(new Set(CHIPS.map(([state]) => state))).toEqual(new Set(STATES));
  for (const [state, extra, labels] of CHIPS) {
    expect(statusChips({ state, ...extra }).map((c: any) => c.label)).toEqual(labels);
    expect(explain({ state, ...extra }, "Test Hub").length).toBeGreaterThan(10);
  }
  expect(statusChips(null).map((c: any) => c.label)).toEqual(["Local mode"]);
  expect(statusChips({ state: "warp_drive" })[0].label).toContain("Unknown state");
  // The explanations that need the error code.
  expect(explain({ state: "revoked", error: { code: "revoked_unconfirmed" } })).toContain("device key is kept");
  expect(explain({ state: "auth_required", error: { code: "server_identity_changed" } })).toContain("identity changed");
  expect(explain({ state: "error", error: { code: "claimed" } })).toContain("answer was lost");
  expect(explain({ state: "offline", stale: true })).toContain("isn't running");
  // A stopped or dead daemon is not "keeps trying".
  expect(explain({ state: "offline", running: false, stale: false, error: { code: "stopped", message: "stop" } }, "Test Hub")).toBe("The connector is stopped, so the Hub can't reach this computer. Start it under Server connection.");
  expect(explain({ state: "offline", running: false, stale: false, error: { code: "stopped", message: "signal" } }, "Test Hub")).toContain("The connector is stopped");
  expect(explain({ state: "offline", running: false, stale: false, error: { code: "offline", message: "Http(501)" } }, "Test Hub")).toBe("The connector isn't running, so the Hub can't reach this computer. Start it under Server connection.");
  for (const st of [{ state: "offline", running: false, error: { code: "stopped", message: "stop" } }, { state: "offline", running: false, error: { code: "offline", message: "Io(x)" } }]) expect(explain(st, "Test Hub")).not.toContain("keeps trying");
  // The Hub refused the proof (retried AUTH_RETRIES times before auth_required): not "can't be reached".
  expect(explain({ state: "offline", running: true, error: { code: "auth_failed", message: "auth" } }, "Test Hub")).toBe("Test Hub refused this computer's credential; the connector tries again a few times. (auth)");
  expect(explain({ state: "offline", error: { code: "core_unavailable" } })).toContain("herdr-core");
  // The daemon reports an HTTP answer to its link upgrade as Http(<status>): said in words.
  expect(explain({ state: "offline", error: { code: "offline", message: "Http(501)" } }, "Test Hub")).toContain("the Hub answered HTTP 501: this Hub version doesn't accept desktop links yet; update the Hub");
  expect(explain({ state: "offline", error: { code: "offline", message: "Http(502)" } }, "Test Hub")).toContain("(the Hub answered HTTP 502)");
  expect(explain({ state: "offline", error: { code: "offline", message: "Io(timed out)" } }, "Test Hub")).toContain("(Io(timed out))");
  expect(explain({ state: "online", held: "core_identity_changed" })).toContain("isn't the one that was paired");
  expect(explain({ state: "online", held: "pending_review" })).toContain("holds this computer for review (pending review)");
  // Every label the contract lists is one of the chips.
  const all = new Set(CHIPS.flatMap(([state, extra]) => statusChips({ state, ...extra }).map((c: any) => c.label)));
  for (const label of ["Local mode", "Connected", "Online", "Synchronizing", "Up to date", "Offline", "Conflict", "Revoked device", "Authentication required", "Server disabled"]) expect(all.has(label)).toBe(true);
});

test("every status value renders on the page with its chip and explanation", async () => {
  for (const [state, extra, labels] of CHIPS) {
    const paired = Boolean(extra.paired);
    const s = await setup({
      prepare: async (f) => {
        // The CLI reports a daemon that is not running as offline + stale.
        const st = paired ? online({ ...extra, state: extra.stale ? "online" : state }) : baseStatus(state, { hub: HUB, device: { id: "", name: "Test PC" }, fingerprint: state === "pairing_pending" ? FPR : undefined, expires_at: state === "pairing_pending" ? Date.now() + 300000 : undefined, ...extra });
        delete st.paired;
        delete st.stale;
        delete st.running; // the CLI's verdict (lock file), not a status.json field
        await f.status(st);
        if (paired) await f.put("device.json", { v: 1 });
        if (extra.stale || extra.running === false) f.running = false;
      },
    });
    const text = s.text();
    for (const label of labels) expect(text).toContain(label);
    expect(s.e.status.state).toBe(state);
    expect(text).toContain(s.eco.explain(s.e.status, HUB.name));
    if (extra.stale) expect(text).toContain("The connector isn't running");
    // Paired pages offer Disconnect / Forget server; the others the pairing form or its answer.
    expect(Boolean(s.find("eco-forget"))).toBe(paired);
    if (state === "disabled") expect(s.find("eco-enable")).toBeTruthy();
    // DEVICE-PAIRING 9: a refused credential (or an unproven revocation) offers Pair again.
    if (paired) expect(Boolean(s.find("eco-pair-again"))).toBe(state === "auth_required" || extra.error?.code === "revoked_unconfirmed");
  }
});

test("without the connector the page stays in Local mode and says why", async () => {
  const s = await setup({ prepare: (f) => { f.installed = false; } });
  const text = s.text();
  expect(text).toContain("Local mode");
  expect(text).toContain("isn't installed");
  expect(s.find("eco-pair")).toBeUndefined();
  expect(s.fake.words()).toEqual(["status"]); // nothing else is tried
  await s.tick(10);
  expect(s.fake.calls.length).toBe(1 + 2); // one status every 5 s, nothing more
});

test("herdr-app check: opening the section starts nothing", async () => {
  const s = await setup({ checking: true });
  expect(s.fake.calls).toEqual([]);
  expect(s.fake.others).toEqual([]);
  expect(s.fake.reads).toEqual([]);
  await s.tick(6);
  expect(s.fake.calls).toEqual([]);
});

test("pairing: code entry is checked before anything is sent", async () => {
  const s = await setup();
  expect(s.e.nameInput.value()).toBe("test-pc"); // the computer's name, from `hostname`
  const tries: [string, string, string, string][] = [
    ["", CODE, "PC", "Enter the Hub's address"],
    ["ftp://hub", CODE, "PC", "isn't a Hub address"],
    ["http://hub.example.test", CODE, "PC", "only for a Hub on this computer"],
    ["http://127.0.0.1:18080", CODE, "PC", "test Hubs only"],
    [HUB.url, "", "PC", "Enter the pairing code"],
    [HUB.url, "K7QP2-M9XR", "PC", "10 letters and digits"],
    [HUB.url, "K7QP2-M9XR!", "PC", "10 letters and digits"],
    // Crockford base32 as the connector reads it: no U (I, L and O are read as 1, 1 and 0).
    [HUB.url, "K7QU2-M9XRD", "PC", "never contain the letter U"],
    [HUB.url, CODE, "", "Enter a device name"],
    [HUB.url, CODE, "x".repeat(65), "64 characters or fewer"],
  ];
  for (const [url, code, name, problem] of tries) {
    s.type("url", url); s.type("code", code); s.type("name", name);
    await s.click("eco-pair");
    expect(s.text()).toContain(problem);
  }
  expect(s.fake.words().filter((w) => w.startsWith("pair"))).toEqual([]);
  const { codeProblem } = s.eco;
  for (const ok of ["K7QP2-M9XRD", "k7qp2 m9xrd", "OIL00-11111", "0123456789"]) expect(codeProblem(ok)).toBeNull();
});

test("pairing: the Hub's refusals are explained (wrong code, window closed)", async () => {
  const s = await setup();
  s.type("url", HUB.url); s.type("code", CODE); s.type("name", "Test PC");
  // The Hub's 403 bad_code: the code was well formed but wrong.
  s.fake.answers.pair = { ok: false, error: { code: "bad_code", message: "the Hub refused the pairing request (403)" } };
  await s.click("eco-pair");
  let text = s.text();
  expect(text).toContain("The Hub didn't accept this pairing code. Check it, or get a new one on the Hub: after 5 wrong codes the Hub closes pairing.");
  expect(text).not.toContain("10 letters and digits");
  // The window closed between the probe and the request: the Hub's 404 not_found.
  s.fake.answers.pair = { ok: false, error: { code: "not_found", message: "the Hub refused the pairing request (404)" } };
  await s.click("eco-pair");
  expect(s.text()).toContain("Pairing isn't open on the Hub. On the Hub, open Devices and choose Pair a device.");
  s.fake.answers.pair = { ok: false, error: { code: "refused", message: "the Hub refused the pairing request (400)" } };
  await s.click("eco-pair");
  expect(s.text()).toContain("The Hub refused the pairing request. (the Hub refused the pairing request (400))");
  // The connector's own bad_code (a code it can't read) still says what a code looks like.
  s.fake.answers.pair = { ok: false, error: { code: "bad_code", message: "the pairing code is 10 characters like K7QP2-M9XRD" } };
  await s.click("eco-pair");
  expect(s.text()).toContain("The pairing code is 10 letters and digits, like K7QP2-M9XRD.");
  expect(s.e.codeInput.value()).toBe(CODE); // a refused code stays for correction
});

test("pairing: Test connection shows the Hub, its certificate and fingerprint", async () => {
  const s = await setup();
  s.type("url", "hub.example.test/");
  await s.click("eco-test");
  const probes = () => s.fake.calls.filter((c) => c.args[2] === "probe");
  expect(probes().at(-1)!.args.slice(2)).toEqual(["probe", "--hub", "https://hub.example.test", "--json"]);
  const text = s.text();
  expect(text).toContain("HTTPS certificate valid · Hub identity 3F2A…D815");
  for (const fact of [HUB.name, "compatible (rea-connector.v1)", HUB.fpr, "on · pairing open", "CN=Test CA", "2027-01-01T00:00:00Z", "c3BraQ=="]) expect(text).toContain(fact);
  const probeText = () => textOf(s.find("eco-probe")!);
  // A refusal is shown with the probe. An untrusted certificate, as the real connector reports it:
  // tls::connect's error under hub_identity's `unreachable` (pairing.rs).
  s.fake.answers.probe = { ok: false, error: { code: "unreachable", message: "TLS with hub.example.test:443 failed: invalid peer certificate: UnknownIssuer" } };
  await s.click("eco-test");
  expect(probeText()).toContain("The Hub's certificate couldn't be verified");
  expect(probeText()).toContain("needs its CA file");
  expect(probeText()).toContain("UnknownIssuer");
  expect(probeText()).not.toContain("didn't answer");
  expect(probeText()).not.toContain("Cloudflare Access");
  expect(probeText()).not.toContain("doesn't use it yet"); // not paired: the form's own CA file is used
  // A CA file the connector can't load (tls::client_config): `tls`.
  s.fake.answers.probe = { ok: false, error: { code: "tls", message: "the CA file holds no certificate" } };
  await s.click("eco-test");
  expect(probeText()).toContain("the chosen CA file can't be used");
  // A handshake that fails for another reason (no TLS on that port): not a certificate problem.
  s.fake.answers.probe = { ok: false, error: { code: "unreachable", message: "TLS with 127.0.0.1:47815 failed: received corrupt message of type InvalidContentType" } };
  await s.click("eco-test");
  expect(probeText()).toContain("A secure (TLS) connection with that address couldn't be made. Check the address and port.");
  expect(probeText()).not.toContain("certificate couldn't be verified");
  // Nothing answered at all.
  s.fake.answers.probe = { ok: false, error: { code: "unreachable", message: "timed out connecting to hub.example.test:443" } };
  await s.click("eco-test");
  expect(probeText()).toContain("The Hub didn't answer.");
  expect(probeText()).not.toContain("certificate");
  // Open item 8: a Hub behind Cloudflare Access redirects GET /api/v2/hub to its sign-in page.
  for (const status of [302, 403]) {
    s.fake.answers.probe = { ok: false, error: { code: "bad_hub", message: `GET /api/v2/hub answered ${status}` } };
    await s.click("eco-test");
    expect(probeText()).toContain(`answered ${status}`);
    expect(probeText()).toContain("If this Hub is behind Cloudflare Access: pairing through Access isn't supported yet.");
  }
  s.fake.answers.probe = { ok: false, error: { code: "bad_hub", message: "GET /api/v2/hub answered 500" } };
  await s.click("eco-test");
  expect(probeText()).toContain("not as an OpTermix Hub");
  expect(probeText()).not.toContain("Cloudflare Access");
});

test("pairing: code, fingerprint and countdown, waiting, then approved and Online", async () => {
  const s = await setup();
  s.type("url", HUB.url); s.type("code", CODE.toLowerCase()); s.type("name", "Test PC");
  await s.click("eco-pair");
  expect(s.fake.calls.find((c) => c.args[2] === "pair")!.args.slice(2)).toEqual(["pair", "--hub", HUB.url, "--code", CODE.toLowerCase(), "--name", "Test PC", "--json"]);
  // The code worked once: it is gone from the page and the mod's state.
  expect(s.e.codeInput.value()).toBe("");
  let text = s.text();
  expect(text).toContain("Waiting for approval on the Hub…");
  expect(text).toContain("The owner approves Test PC on Test Hub, under Devices.");
  expect(FPR.split("-").every((g) => s.find(`eco-fpr-${FPR.split("-").indexOf(g)}`) && text.includes(g))).toBe(true);
  expect(text).toContain("Check that the Hub shows the same fingerprint");
  expect(text).toMatch(/Code expires in (10:00|09:5\d)/);
  expect(text).not.toContain(CODE);
  expect(text.toLowerCase()).not.toContain(CODE.toLowerCase());
  // The mod's own state (not its inputs, not the Settings window it renders into).
  const state = JSON.stringify(s.e, (k, v) => (k === "ui" || k.endsWith("Input") ? undefined : v));
  expect(state.toLowerCase()).not.toContain(CODE.toLowerCase());
  // The countdown moves: every tick re-renders while pending.
  const before = s.cx.notified;
  await s.tick(1);
  expect(s.cx.notified).toBeGreaterThan(before);
  // The daemon collects the approval: device.json, then online. status.json changes are followed.
  await s.fake.put("device.json", { v: 1 });
  await s.fake.status(baseStatus("connecting", { hub: HUB, device: { id: DEVICE, name: "Test PC" }, machine_id: MACHINE }));
  await s.changed();
  expect(s.text()).toContain("Connecting…");
  await s.fake.status(online());
  await s.changed();
  text = s.text();
  expect(text).toContain("Online");
  expect(text).toContain("Up to date");
  expect(text).toContain("Test Hub");
  expect(text).toMatch(/Hub 0\.8\.0 · protocol rea-connector\.v1 · last sync \d+ s ago/);
  expect(s.find("eco-disconnect")).toBeTruthy();
  expect(s.find("eco-forget")).toBeTruthy();
  expect(s.toasts).toEqual([]);
});

for (const [state, extra, heading, says] of [
  ["denied", {}, "The request was denied", "denied this request"],
  ["expired", {}, "The request expired", "expired before anyone approved it"],
  ["error", { error: { code: "claimed", message: "the Hub approved this computer but the approval did not arrive" } }, "The approval didn't arrive", "answer was lost"],
  ["revoked", {}, "This device was revoked", "pair again with a new code"],
] as [string, any, string, string][]) {
  test(`pairing: ${state} ends the wait and offers Pair again`, async () => {
    const s = await setup();
    s.type("url", HUB.url); s.type("code", CODE); s.type("name", "Test PC");
    await s.click("eco-pair");
    expect(s.text()).toContain("Waiting for approval");
    await s.fake.status(baseStatus(state, { hub: HUB, device: { id: "", name: "Test PC" }, ...extra }));
    await s.changed();
    const text = s.text();
    expect(text).toContain(heading);
    expect(text).toContain(says);
    expect(text).not.toContain("Code expires");
    // The card explains it once.
    const explanation = s.eco.explain(s.e.status, HUB.name);
    expect(text.split(explanation).length - 1).toBe(1);
    expect(s.find("eco-cancel")).toBeUndefined();
    await s.click("eco-pair-again");
    expect(s.find("eco-pair")).toBeTruthy();
    expect(s.e.codeInput.value()).toBe("");
  });
}

test("pairing: Cancel forgets the pending request; a missing key store offers a key file", async () => {
  const s = await setup();
  s.type("url", HUB.url); s.type("code", CODE); s.type("name", "Test PC");
  s.fake.answers.pair = { ok: false, error: { code: "no_secure_store", message: "no Secret Service" } };
  await s.click("eco-pair");
  expect(s.text()).toContain("No secure key store");
  expect(s.e.codeInput.value()).toBe(CODE); // not consumed: the request was never sent
  delete s.fake.answers.pair;
  await s.click("eco-pair-file");
  expect(s.fake.calls.filter((c) => c.args[2] === "pair").at(-1)!.args.slice(2)).toEqual(["pair", "--hub", HUB.url, "--code", CODE, "--name", "Test PC", "--key-store", "file", "--json"]);
  expect(s.text()).toContain("Waiting for approval");
  await s.click("eco-cancel");
  expect(s.fake.words()).toContain("forget");
  expect(s.text()).toContain("Pairing cancelled");
  expect(s.find("eco-pair")).toBeTruthy();
});

test("pairing to a test Hub on this computer needs the plain-http switch", async () => {
  const s = await setup();
  s.type("url", "http://127.0.0.1:18080"); s.type("code", CODE); s.type("name", "Test PC");
  await s.click("eco-insecure");
  await s.click("eco-test");
  expect(s.fake.calls.filter((c) => c.args[2] === "probe").at(-1)!.args.slice(2)).toEqual(["probe", "--hub", "http://127.0.0.1:18080", "--allow-insecure-loopback", "--json"]);
  await s.click("eco-pair");
  expect(s.fake.calls.find((c) => c.args[2] === "pair")!.args.slice(2)).toEqual(["pair", "--hub", "http://127.0.0.1:18080", "--code", CODE, "--name", "Test PC", "--allow-insecure-loopback", "--json"]);
});

async function pairedSetup(extra: any = {}, prepare?: (f: FakeConnector) => Promise<void> | void) {
  return setup({
    prepare: async (f) => {
      await f.put("device.json", { v: 1, hub_url: HUB.url, device_id: DEVICE, machine_id: MACHINE });
      await f.status(online(extra));
      await f.put("registry.json", {
        machines: [{ machine_id: MACHINE, display_name: "test-pc", role: "desktop", state: "online", os: "linux", last_seen: Date.now() }, { machine_id: "mc_zzzzzzzzzzzzzzzzzzzzzzzzzz", display_name: "nas", role: "ssh", state: "offline", os: "linux", last_seen: Date.now() - 7200000 }],
        devices: [{ device_id: DEVICE, name: "Test PC", os: "linux", online: true, last_seen: Date.now() }, { device_id: "dv_zzzzzzzzzzzzzzzzzzzzzzzzzz", name: "Pixel 8", os: "android", online: false, last_seen: Date.now() - 7200000 }],
      });
      await f.put("device.key", SECRET_MARKER);
      await f.put("connector.log", `${LOG_MS} info link up\n${LOG_MS + 1000} info snapshot sent\n`);
      await prepare?.(f);
    },
  });
}

test("conflicts: Use server / Use this computer stay disabled with the reason until the connector has prefs", async () => {
  const conflicts = [{ key: "theme", local: "atom-one-dark", server: "graphite", server_rev: 7 }];
  const s = await pairedSetup({ conflicts, pending_prefs: 1 });
  await s.click("eco-p-sync");
  let text = s.text();
  expect(text).toContain("Changed elsewhere: use the server's or this computer's?");
  expect(text).toContain("Server (rev 7): graphite · This computer: atom-one-dark");
  for (const which of ["server", "local"]) {
    const b = s.find(`eco-resolve-${which}-0`)!;
    expect(b.disabled).toBe(true);
    expect(b.click).toBeUndefined();
    expect(b.tooltip).toContain("shared preferences");
  }
  expect(text).toContain("Needs a connector with shared preferences");
  expect(s.fake.words().some((w) => w.startsWith("prefs"))).toBe(false);

  // A connector that lists "prefs": the buttons run `prefs resolve`.
  const t = await pairedSetup({ conflicts }, (f) => { f.features = ["prefs"]; });
  await t.click("eco-p-sync");
  expect(t.find("eco-resolve-server-0")!.disabled).toBeUndefined();
  await t.click("eco-resolve-server-0");
  expect(t.fake.calls.find((c) => c.args[2] === "prefs")!.args.slice(2)).toEqual(["prefs", "resolve", "--key", "theme", "--use", "server", "--json"]);
  expect(t.text()).toContain("theme: the server's value is used.");
  await t.click("eco-resolve-local-0");
  expect(t.fake.calls.filter((c) => c.args[2] === "prefs").at(-1)!.args.slice(2)).toEqual(["prefs", "resolve", "--key", "theme", "--use", "local", "--json"]);
  // S12 review round 3: settings.json changed after the listing; the connector wrote nothing.
  t.fake.answers["prefs resolve"] = { ok: false, error: { code: "changed", message: 'settings.json changed since the conflict of "theme" was listed; look at it again, then choose' } };
  await t.click("eco-resolve-server-0");
  expect(t.text()).toContain("settings.json changed after that conflict was listed, so nothing was written. Look at the conflict again, then choose.");
  expect(t.text()).not.toContain("theme: the server's value is used.");
});

// S12 review: why shared preferences wait, and keys this computer cannot share, are shown.
test("synchronization: a waiting reason and unshareable keys are shown", async () => {
  const s = await pairedSetup({ prefs_error: "settings.json cannot be read as one JSON object; shared preferences wait until it can", prefs_unsupported: ["theme", "font_weight"] });
  await s.click("eco-p-sync");
  expect(s.text()).toContain("Shared preferences wait: settings.json cannot be read as one JSON object");
  expect(s.text()).toContain("Not shared from this computer (its value is not one the Hub accepts): theme, font_weight.");
  const t = await pairedSetup();
  await t.click("eco-p-sync");
  expect(t.text()).not.toContain("Shared preferences wait");
  expect(t.text()).not.toContain("Not shared from this computer");
});

test("synchronization: topic toggles, Sync now and Repair (dry run first)", async () => {
  const s = await pairedSetup();
  await s.click("eco-p-sync");
  await s.click("eco-sync-theme");
  expect(s.fake.calls.filter((c) => c.args[3] === "set").at(-1)!.args.slice(2)).toEqual(["policy", "set", "sync.theme=true", "--json"]);
  expect(s.fake.policy.sync.theme).toBe(true);
  expect(s.text()).toContain("This connector doesn't sync preferences yet");
  await s.click("eco-sync-now");
  expect(s.fake.words()).toContain("sync-now");
  await s.click("eco-repair");
  expect(s.fake.words()).toContain("repair --dry-run");
  expect(s.fake.words()).not.toContain("repair");
  expect(s.text()).toContain("send the Hub a fresh snapshot");
  // Esc (the host's overlay.close) closes the plan, not Settings.
  expect(s.esc()).toBe("handled");
  expect(s.find("eco-repair-plan")).toBeUndefined();
  expect(s.closed).toEqual([]);
  // A plan left behind on another page doesn't keep Esc from closing Settings.
  await s.click("eco-repair");
  await s.click("eco-p-account");
  await s.click("eco-p-sync");
  expect(s.find("eco-repair-plan")).toBeUndefined();
  await s.click("eco-repair");
  expect(s.fake.words().filter((w) => w === "repair").length).toBe(0);
  await s.click("eco-repair-now");
  expect(s.fake.words()).toContain("repair");
  expect(s.text()).toContain("Nothing was removed");
});

test("security: remote access, capabilities, roots, sign-in, and the local-typing caveat", async () => {
  const s = await pairedSetup();
  await s.click("eco-p-security");
  let text = s.text();
  expect(text).toContain("Local programs on this computer can still type");
  for (const k of ["control", "start", "end", "files", "git", "agent_answer"]) expect(text).toContain("Off until you turn it on");
  // S14 narrowing: git writes are their own switch, off in a policy without the key.
  expect(s.fake.policy.capabilities.git_write).toBeUndefined();
  expect(text).toContain("Git: commits and branches");
  expect(text).toContain("Read-only.");
  expect(text).toContain("whose names start with '.'");
  await s.click("eco-cap-git_write");
  expect(s.fake.calls.filter((c) => c.args[3] === "set").at(-1)!.args.slice(2)).toEqual(["policy", "set", "capabilities.git_write=true", "--json"]);
  expect(s.fake.policy.capabilities.git_write).toBe(true);
  await s.click("eco-cap-git_write");
  expect(s.fake.policy.capabilities.git_write).toBe(false);
  await s.click("eco-cap-control");
  expect(s.fake.policy.capabilities.control).toBe(true);
  await s.click("eco-cap-view");
  expect(s.fake.policy.capabilities.view).toBe(false);
  s.picks.push("/work/my project");
  await s.click("eco-root-add");
  expect(s.fake.calls.filter((c) => c.args[3] === "set").at(-1)!.args.slice(2)).toEqual(["policy", "set", 'roots=[{"id":"r1","label":"my project","path":"/work/my project"}]', "--json"]);
  expect(s.text()).toContain("my project · /work/my project");
  s.picks.push("/work/other");
  await s.click("eco-root-add");
  expect(s.fake.policy.roots.map((r: any) => r.id)).toEqual(["r1", "r2"]);
  await s.click("eco-root-rm-r1");
  expect(s.fake.policy.roots.map((r: any) => r.id)).toEqual(["r2"]);
  s.picks.push("/work/start");
  await s.click("eco-start-root-add");
  expect(s.fake.policy.start_roots).toEqual(["/work/start"]);
  await s.click("eco-autostart");
  expect(s.fake.words()).toContain("autostart enable");
  await s.click("eco-sec-remote");
  expect(s.fake.words()).toContain("disable");
  text = s.text();
  expect(text).toContain("Remote access off");
  expect(text).toContain("no device can open its terminals");
  await s.click("eco-enable");
  expect(s.fake.words()).toContain("enable");
});

test("security: the connector's warnings about the shared folders stay next to the roots, as warnings (S14 review rounds 3 and 4)", async () => {
  const warning = "/home/me holds your home folder: with Files on, a client of the Hub can read everything in it and change your other dotfiles.";
  const gitWarning = "/home/me/.config holds this app's own folder (/home/me/.config/herdr-rea): nothing in that folder is read or written from the Hub, and Git is not offered for /home/me/.config.";
  // An existing policy: its warnings show when the page loads (policy get), not only after a change.
  const s = await pairedSetup({}, (f) => {
    f.policy.roots = [{ id: "r1", label: "me", path: "/home/me" }];
    f.answers["policy get"] = () => ({ ok: true, exists: true, policy: f.policy, warnings: [warning] });
  });
  await s.click("eco-p-security");
  const shown = () => [0, 1, 2].map((i) => s.find(`eco-root-warning-${i}`)).filter(Boolean).map((n) => textOf(n!));
  // The real connector answers the same warnings to policy set and to the next policy get.
  const warn = (list: string[]) => {
    s.fake.answers["policy set"] = () => ({ ok: true, policy: s.fake.policy, warnings: list });
    s.fake.answers["policy get"] = () => ({ ok: true, exists: true, policy: s.fake.policy, warnings: list });
  };
  expect(shown()).toEqual([warning]);
  expect(s.find("eco-message")).toBeUndefined();
  // A capability change answers the warnings again (Git on: the app home's folder is not offered).
  warn([warning, gitWarning]);
  await s.click("eco-cap-git");
  expect(shown()).toEqual([warning, gitWarning]);
  expect(s.find("eco-message")).toBeUndefined();
  // A root added: still next to the roots, and no passing "ok" message.
  s.picks.push("/home/me/.config");
  await s.click("eco-root-add");
  expect(shown()).toEqual([warning, gitWarning]);
  expect(s.find("eco-message")).toBeUndefined();
  // No warnings any more: none shown.
  warn([]);
  await s.click("eco-root-rm-r1");
  expect(shown()).toEqual([]);
  // A refused root (the connector's default for a home folder): the refusal is the message.
  s.fake.answers["policy set"] = () => ({ ok: false, error: { code: "invalid", message: "/home/me is your home folder or holds it, which is not shared by default" } });
  s.picks.push("/home/me");
  await s.click("eco-root-add");
  expect(textOf(s.find("eco-message")!)).toContain("not shared by default");
});

test("forget asks first; Esc closes the question; confirming returns to Local mode", async () => {
  const s = await pairedSetup();
  // Nothing open: Esc is the host's overlay.close and closes Settings.
  expect(s.esc()).toBe("closed");
  expect(s.closed).toEqual(["o1"]);
  s.closed.length = 0;
  await s.click("eco-forget");
  expect(s.text()).toContain("Forget Test Hub?");
  // Esc closes the question first (the Settings root takes overlay.close), not Settings.
  expect(s.esc()).toBe("handled");
  expect(s.closed).toEqual([]);
  expect(s.find("eco-confirm")).toBeUndefined();
  expect(s.fake.words()).not.toContain("forget");
  // From the Server page's own button too.
  await s.click("eco-unpair");
  expect(s.find("eco-confirm")).toBeTruthy();
  expect(s.esc()).toBe("handled");
  expect(s.find("eco-confirm")).toBeUndefined();
  expect(s.closed).toEqual([]);
  await s.click("eco-forget");
  await s.click("eco-forget-confirm");
  expect(s.fake.words()).toContain("forget");
  const text = s.text();
  expect(text).toContain("Local mode");
  expect(text).toContain("This computer left the Hub");
  // What just happened is on top, above the pairing form.
  expect(text.indexOf("This computer left the Hub")).toBeLessThan(text.indexOf("Hub URL"));
  expect(s.find("eco-pair")).toBeTruthy();
  // A form problem stays by the Pair button.
  await s.click("eco-pair");
  const after = s.text();
  expect(after.indexOf("Enter the Hub's address")).toBeGreaterThan(after.indexOf("Device name"));
});

test("a crashed daemon stays Offline when files change; a new daemon's pid counts as running", async () => {
  // The daemon died (SIGKILL, panic): status.json still says online with its pid, no lock is held.
  const s = await pairedSetup({}, (f) => { f.running = false; });
  const chips = () => { const root = s.tree(); const out: string[] = []; for (let i = 0; findId(root, `eco-chip-${i}`); i++) out.push(textOf(findId(root, `eco-chip-${i}`)!)); return out; };
  expect(chips()).toEqual(["Offline"]);
  expect(s.text()).toContain("The connector isn't running");
  // The mod's own policy edit writes policy.json and audit.jsonl: a folder event re-reads status.json.
  await s.changed("audit.jsonl");
  expect(chips()).toEqual(["Offline"]);
  expect(s.e.status).toMatchObject({ state: "offline", stale: true, running: false });
  expect(s.text()).not.toContain("Up to date");
  await s.changed("status.json");
  expect(chips()).toEqual(["Offline"]);
  // The 2 s fallback (no folder watch) reads the same way.
  s.view.eco.watch?.cancel();
  await s.settle();
  await s.tick(2);
  expect(chips()).toEqual(["Offline"]);
  // A daemon started elsewhere (autostart, the app at start) writes its own pid: running.
  s.fake.running = true;
  await s.fake.status(online({ pid: 5151 }));
  await s.changed();
  expect(chips()).toEqual(["Online", "Up to date"]);
  expect(s.e.status).toMatchObject({ state: "online", stale: false, running: true });
});

test("Stop connector says stopped; Disconnect with no daemon shows Remote access off", async () => {
  const s = await pairedSetup();
  await s.click("eco-p-server");
  await s.click("eco-stop");
  let text = s.text();
  expect(s.e.status).toMatchObject({ state: "offline", running: false, error: { code: "stopped" } });
  expect(text).toContain("The connector is stopped, so the Hub can't reach this computer. Start it under Server connection.");
  expect(text).not.toContain("keeps trying");
  expect(text).toContain("Not running");
  // disable with no daemon writes only policy.json (cli.rs): status.json still says offline.
  await s.click("eco-disconnect");
  expect(s.fake.words()).toContain("disable");
  expect((await s.fake.json("status.json")).state).toBe("offline");
  text = s.text();
  expect(text).toContain("Remote access off");
  expect(text).not.toContain("Offline");
  expect(text).toContain("Remote access is off: no device can reach this computer's terminals.");
  expect(s.find("eco-enable")).toBeTruthy();
  expect(s.find("eco-disconnect")).toBeUndefined();
  await s.click("eco-p-diagnostics");
  expect(s.text()).toContain("offline · remote access off in policy.json");
  // Connect again starts the daemon (enable = policy + ensure-running).
  await s.click("eco-enable");
  text = s.text();
  expect(text).toContain("Online");
  expect(s.find("eco-disconnect")).toBeTruthy();
  // Start connector with remote access off says so instead of starting.
  await s.click("eco-disconnect");
  await s.click("eco-p-server");
  await s.click("eco-start");
  expect(s.text()).toContain("Remote access is off: turn it on first.");
});

test("remote access off in policy.json: Connect again in every paired state, and the chip says so", async () => {
  for (const state of ["offline", "online", "server_disabled", "update_needed", "auth_required"]) {
    const s = await pairedSetup({ state }, (f) => { f.policy.remote_access = false; f.running = false; });
    expect(s.find("eco-enable")).toBeTruthy();
    expect(s.find("eco-disconnect")).toBeUndefined();
    // A state that needs an action of its own keeps its chip; a plain connection state reads "Remote access off".
    expect(s.text()).toContain(["offline", "online"].includes(state) ? "Remote access off" : s.eco.statusChips({ state })[0].label);
  }
});

test("a refused credential offers Pair again: it asks, forgets, then shows the form for the same Hub", async () => {
  const s = await pairedSetup({ state: "auth_required", error: { code: "credential_expired", message: "the Hub refused this computer's credential" } });
  let text = s.text();
  expect(text).toContain("Authentication required");
  expect(text).toContain("This device's credential expired. Pair again with a new code from the Hub.");
  await s.click("eco-pair-again");
  expect(s.text()).toContain("Pair again with Test Hub?");
  expect(s.fake.words()).not.toContain("forget");
  // Esc closes the question.
  expect(s.esc()).toBe("handled");
  expect(s.find("eco-confirm")).toBeUndefined();
  await s.click("eco-pair-again");
  await s.click("eco-forget-confirm");
  expect(s.fake.words()).toContain("forget");
  text = s.text();
  expect(text).toContain("Local mode");
  expect(text).toContain("Get a new pairing code on the Hub and enter it below.");
  expect(s.find("eco-pair")).toBeTruthy();
  expect(s.e.urlInput.value()).toBe(HUB.url);
  expect(s.e.codeInput.value()).toBe("");
  // An unproven revocation offers it too; a proven one ends unpaired with its own Pair again card.
  const r = await pairedSetup({ state: "revoked", error: { code: "revoked_unconfirmed", message: "x" } });
  expect(r.find("eco-pair-again")).toBeTruthy();
  expect(r.find("eco-forget")).toBeTruthy();
});

test("Test connection on the paired Server page: a certificate failure says the pairing CA file isn't used", async () => {
  const s = await pairedSetup();
  await s.click("eco-p-server");
  s.fake.answers.probe = { ok: false, error: { code: "unreachable", message: "TLS with hub.example.test:443 failed: invalid peer certificate: UnknownIssuer" } };
  await s.click("eco-test");
  expect(s.fake.calls.filter((c) => c.args[2] === "probe").at(-1)!.args.slice(2)).toEqual(["probe", "--hub", HUB.url, "--json"]);
  const probe = textOf(s.find("eco-probe")!);
  expect(probe).toContain("The Hub's certificate couldn't be verified");
  expect(probe).toContain(s.eco.PAIRED_CA_NOTE);
  s.fake.answers.probe = { ok: false, error: { code: "unreachable", message: "timed out connecting to hub.example.test:443" } };
  await s.click("eco-test");
  expect(textOf(s.find("eco-probe")!)).not.toContain(s.eco.PAIRED_CA_NOTE);
});

test("Diagnostics shows the end of a connector.log over 1 MiB (readTextFile's limit) through tail", async () => {
  const filler = `${LOG_MS} info ${"x".repeat(200)}\n`.repeat(Math.ceil((1.2 * MiB) / 210));
  const s = await pairedSetup({}, (f) => f.put("connector.log", `${filler}${LOG_MS + 2000} info the last line\n`));
  await s.click("eco-p-diagnostics");
  const text = s.text();
  expect(text).toContain("The last 60 lines (connector.log is over 1 MiB).");
  expect(text).toContain(`${new Date(LOG_MS + 2000).toLocaleString()} info the last line`);
  expect(s.fake.others.filter((o) => o.cmd === "tail")).toEqual([{ cmd: "tail", args: ["-n", "60", join(s.fake.dir, "connector.log")] }]);
  expect(s.find("eco-log")!.kids.filter((k) => k.id?.startsWith("eco-log-")).length).toBe(60);
});

test("devices, machines, audit and diagnostics read the connector's files and CLI only", async () => {
  const s = await pairedSetup();
  await s.click("eco-p-devices");
  let text = s.text();
  expect(text).toContain("Test PC · this device");
  expect(text).toContain("Pixel 8");
  await s.click("eco-manage-devices");
  expect(s.fake.others.at(-1)).toEqual({ cmd: "xdg-open", args: [`${HUB.url}/settings/devices`] });
  await s.click("eco-p-machines");
  text = s.text();
  expect(text).toContain("test-pc · This computer");
  expect(text).toContain("nas");
  await s.click("eco-m-mc_zzzzzzzzzzzzzzzzzzzzzzzzzz");
  expect(s.fake.others.at(-1)).toEqual({ cmd: "xdg-open", args: [`${HUB.url}/machines/mc_zzzzzzzzzzzzzzzzzzzzzzzzzz`] });
  await s.click("eco-p-audit");
  expect(s.fake.words()).toContain("audit tail --n 200");
  expect(s.text()).toContain("stream_open · Chrome on Linux · t1");
  // A command run while the audit list is shown reloads it.
  const tails = () => s.fake.words().filter((w) => w === "audit tail --n 200").length;
  const before = tails();
  await s.click("eco-disconnect");
  expect(tails()).toBe(before + 1);
  await s.click("eco-enable");
  await s.click("eco-p-diagnostics");
  text = s.text();
  expect(text).toContain("18 ms");
  // connector.log's millisecond timestamps in local time.
  expect(text).toContain(`${new Date(LOG_MS).toLocaleString()} info link up`);
  expect(text).toContain(`${new Date(LOG_MS + 1000).toLocaleString()} info snapshot sent`);
  expect(text).not.toContain(`${LOG_MS} info`);
  await s.click("eco-diag-copy");
  expect(s.cx.clipboard).toContain("state: online");
  await s.click("eco-p-prefs");
  expect(s.text()).toContain("minimum_contrast");
  await s.click("eco-p-privacy");
  expect(s.text()).toContain("SSH keys");
  await s.click("eco-p-account");
  expect(s.text()).toContain("key in the Secret Service");
});

test("Get the apps: every app is a file of this app's release, opened in the browser; paired or not", async () => {
  const fx = JSON.parse(await readFile(new URL("../protocol/rea-protocol/fixtures/downloads/files.json", import.meta.url), "utf8"));
  const s = await pairedSetup();
  const { downloadUrl, RELEASES, DOWNLOADS } = s.eco;
  // The names are the ones the web app and the Android app use (the contract's fixture).
  expect(RELEASES).toBe(fx.releases);
  expect(DOWNLOADS.map((d: string[]) => d[0]).sort()).toEqual(Object.keys(fx.files).sort());
  for (const [file, url] of Object.entries(fx.files)) expect(downloadUrl(file, fx.version)).toBe(url);
  for (const odd of [...fx.not_a_version, null, undefined, 7]) expect(downloadUrl("android_apk", odd)).toBe(fx.latest);
  expect(downloadUrl("__proto__", fx.version)).toBe(fx.latest);
  // Paired: a tab. Every button opens exactly its file of this app's version (0.8.0 in this harness).
  await s.click("eco-p-apps");
  expect(s.text()).toContain("Android");
  for (const [file] of DOWNLOADS) {
    await s.click(`eco-dl-${file}`);
    expect(s.fake.others.at(-1)).toEqual({ cmd: "xdg-open", args: [downloadUrl(file, "0.8.0")] });
    expect(s.fake.others.at(-1)!.args[0].startsWith(`${fx.releases}/download/v0.8.0/`)).toBe(true);
  }
  await s.click("eco-dl-all");
  expect(s.fake.others.at(-1)).toEqual({ cmd: "xdg-open", args: [fx.latest] });
  await s.click("eco-dl-web");
  expect(s.fake.others.at(-1)).toEqual({ cmd: "xdg-open", args: [HUB.url] });
  // Not paired: the same list behind "Show", without the Hub button; nothing was asked of the connector for it.
  const local = await setup();
  expect(local.find("eco-apps")).toBeUndefined();
  await local.click("eco-apps-show");
  expect(local.find("eco-dl-windows_msi")).toBeDefined();
  expect(local.find("eco-dl-web")).toBeUndefined();
  const before = local.fake.others.length;
  await local.click("eco-dl-linux_deb");
  expect(local.fake.others.slice(before)).toEqual([{ cmd: "xdg-open", args: [downloadUrl("linux_deb", "0.8.0")] }]);
});

test("the mod never reads secrets: no key file, no key store, no Access token", async () => {
  const s = await pairedSetup();
  for (const page of ["account", "server", "devices", "machines", "sync", "prefs", "security", "audit", "diagnostics", "privacy", "apps"]) {
    await s.click(`eco-p-${page}`);
    await s.tick(5);
    expect(s.text()).not.toContain(SECRET_MARKER);
  }
  await s.click("eco-p-diagnostics");
  await s.click("eco-diag-copy");
  expect(s.cx.clipboard).not.toContain(SECRET_MARKER);
  // Only these files, all in connector/, none of them secret.
  const allowed = new Set(["status.json", "registry.json", "prefs-applied.json", "connector.log"]);
  expect(s.fake.reads.length).toBeGreaterThan(0);
  for (const p of s.fake.reads) {
    expect(p.startsWith(`${s.fake.dir}/`)).toBe(true);
    expect(allowed.has(basename(p))).toBe(true);
  }
  // Only these programs; the connector never with a key-handling command.
  for (const o of s.fake.others) expect(["hostname", "xdg-open", "tail"]).toContain(o.cmd);
  for (const c of s.fake.calls) {
    const w = c.args.slice(2);
    expect(["access", "--client-secret-stdin", "--client-id"].some((x) => w.includes(x))).toBe(false);
  }
  // The source never names a key file or a key store tool, and reads files only through dir().
  expect(ecoSource).not.toMatch(/device\.key|secret-tool|\.ssh|keyring\//i);
  expect([...ecoSource.matchAll(/readTextFile\(([^\n]*?)\);/g)].map((m) => m[1])).toEqual(["`${this.dir()}/${name}`", "path"]);
  expect(ecoSource).toContain("const path = `${this.dir()}/connector.log`;");
});

test("Every connector command carries --home, --json and the 15 s limit (asserted in the fake)", async () => {
  const s = await pairedSetup();
  for (const page of ["server", "sync", "security", "audit"]) await s.click(`eco-p-${page}`);
  await s.click("eco-p-server");
  await s.click("eco-rotate");
  await s.click("eco-stop");
  expect(s.text()).toContain("Not running");
  await s.click("eco-start");
  expect(s.fake.words()).toEqual(expect.arrayContaining(["status", "version", "policy get", "audit tail --n 200", "rotate", "stop", "ensure-running"]));
  expect(s.fake.calls.every((c) => c.options.timeout === 15000)).toBe(true);
});

// The real connector binary (S6) for the read-only commands, against an empty app home: the
// shapes the mod parses are the ones the CLI prints.
test.skipIf(!existsSync(CONNECTOR_BIN))("the real connector's status, version, policy, repair and audit output parse", async () => {
  const home = await mkdtemp(join(tmpdir(), "rea-eco-real-"));
  homes.push(home);
  const env = { PATH: "/usr/bin:/bin", HOME: join(home, "user"), XDG_CONFIG_HOME: join(home, "xdg"), HC_SESSION: "rea-m08-s15-t1" };
  const run = (...args: string[]) => {
    const p = Bun.spawnSync([CONNECTOR_BIN, "--home", home, ...args, "--json"], { env, stdout: "pipe", stderr: "pipe" });
    return { code: p.exitCode, stdout: p.stdout.toString(), stderr: p.stderr.toString() };
  };
  const s = await setup({ section: "about" });
  const { parseResult, statusChips, isPaired } = s.eco;
  const status = parseResult(run("status"));
  expect(status.ok).toBe(true);
  expect(status.json.state).toBe("local");
  expect(isPaired(status.json)).toBe(false);
  expect(statusChips(status.json).map((c: any) => c.label)).toEqual(["Local mode"]);
  const version = parseResult(run("version"));
  expect(version.ok && typeof version.json.connector_version === "string" && version.json.protocol === "rea-connector.v1").toBe(true);
  // S12: the connector lists "prefs", so Use server / Use this computer are offered.
  expect(version.json.features).toContain("prefs");
  const policy = parseResult(run("policy", "get"));
  expect(policy.ok && policy.json.policy.remote_access === false && policy.json.exists === false).toBe(true);
  const repair = parseResult(run("repair", "--dry-run"));
  expect(repair.ok && Array.isArray(repair.json.would)).toBe(true);
  const audit = parseResult(run("audit", "tail", "--n", "5"));
  expect(audit.ok && Array.isArray(audit.json.lines)).toBe(true);
  // S12: `prefs resolve` exists; with nothing listed it says so (the page only offers it for a
  // listed conflict), and a side other than server/local is a usage error.
  const none = parseResult(run("prefs", "resolve", "--key", "theme", "--use", "server"));
  expect(none).toMatchObject({ ok: false, code: "no_conflict" });
  expect(parseResult(run("prefs", "resolve", "--key", "theme", "--use", "both"))).toMatchObject({ ok: false, code: "usage" });
  const prefsStatus = parseResult(run("prefs", "status"));
  expect(prefsStatus.ok && Array.isArray(prefsStatus.json.conflicts) && prefsStatus.json.pending === 0).toBe(true);
  const notRunning = parseResult(run("sync-now"));
  expect(notRunning).toMatchObject({ ok: false, code: "not_running" });
  // A pending pairing as the connector writes it (status.rs field names) reads back the same.
  await mkdir(join(home, "connector"), { recursive: true });
  const pending = baseStatus("pairing_pending", { fingerprint: FPR, expires_at: Date.now() + 600000, hub: HUB, device: { id: "", name: "Test PC" } });
  await writeFile(join(home, "connector", "status.json"), JSON.stringify(pending));
  const back = parseResult(run("status"));
  expect(back.ok && back.json.state === "pairing_pending" && back.json.fingerprint === FPR && back.json.paired === false && back.json.running === false).toBe(true);
  expect(statusChips(back.json).map((c: any) => c.label)).toEqual(["Waiting for approval"]);
});
