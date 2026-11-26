#!/usr/bin/env node
// HERDR REA M08 slice S1: the core-fact spike against the REAL vendored herdr-core 0.1.22.
//
//   node scripts/m08/spike.mjs [--remote] [--keep] [--out <file>] [--root <dir>] [--run <name>]
//
// Run it through the heavy-job wrapper (it starts cores, and with --remote a Docker sshd fixture).
// Every core it talks to is a sandbox device of scripts/m08-sandbox.sh (S0): an explicit
// HC_SESSION=rea-m08-<run>-<dev> (run defaults to "spike"), its own XDG_STATE_HOME and a private
// XDG_RUNTIME_DIR under .tools/m08/s1/. It never touches the person's default core, the
// herdr-rea / herdr-rea-web sessions, ~/.local/bin/herdr-core or /run/user/<uid>/herdr-core, and
// --remote uses only the isolated ssh wrapper of scripts/m06-ssh-fixture.sh (never ~/.ssh).
//
// Transport: `hc connect` as a child process, the same as gateway/src/core.rs and the desktop's
// src/hc.rs. After hello{framed:true} (answered as one plain line) every message is a frame:
// [u32 LE channel][u8 kind][u32 LE len][payload]; channel 0 carries JSON-RPC, one message per
// frame; attach and events.subscribe streams get their own channels with credit flow control.
// Kinds (herdr-core crates/herdr-core/src/wire.rs): DATA 0, CREDIT 1, CLOSE 2, RESIZE 3,
// FOCUS 4, FACTS 5, AUTOMATIC_INPUT 6.
//
// Output: one JSON file (default docs/evidence/m08/spike.json) with one entry per check
// {id, title, result: confirmed|refuted|not_tested, evidence, fallback?}. No npm dependencies.
import { spawn, spawnSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import fs from 'node:fs';
import net from 'node:net';
import os from 'node:os';
import path from 'node:path';
import { fileURLToPath } from 'node:url';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, '..', '..');
const SANDBOX = path.join(ROOT, 'scripts', 'm08-sandbox.sh');
const FIXTURE = path.join(ROOT, 'scripts', 'm06-ssh-fixture.sh');
const CORE_BIN = path.join(ROOT, '.tools', 'vendor-core-linux', '0.1.22', 'herdr-core');

const DATA = 0, CREDIT = 1, CLOSE = 2, RESIZE = 3, AUTOMATIC_INPUT = 6;
const KIND = ['DATA', 'CREDIT', 'CLOSE', 'RESIZE', 'FOCUS', 'FACTS', 'AUTOMATIC_INPUT'];

// ---------------------------------------------------------------------------------------------
// options

function parseArgs(argv) {
  const o = { remote: false, keep: false, out: path.join(ROOT, 'docs', 'evidence', 'm08', 'spike.json'),
    root: path.join(ROOT, '.tools', 'm08', 's1'), run: 'spike', fixture: 'rea-m06-s1spk' };
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (a === '--remote') o.remote = true;
    else if (a === '--keep') o.keep = true;
    else if (a === '--out') o.out = path.resolve(argv[++i]);
    else if (a === '--root') o.root = path.resolve(argv[++i]);
    else if (a === '--run') o.run = argv[++i];
    else if (a === '--help' || a === '-h') {
      process.stdout.write(fs.readFileSync(fileURLToPath(import.meta.url), 'utf8').split('\n').slice(1, 20).join('\n') + '\n');
      process.exit(0);
    } else throw new Error(`unknown argument ${a}`);
  }
  if (!/^spike[a-z0-9]{0,1}$/.test(o.run)) throw new Error('--run must be "spike" or spike<one a-z0-9> (sessions rea-m08-spike*-<dev>)');
  return o;
}

// ---------------------------------------------------------------------------------------------
// small helpers

const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const now = () => performance.now();
const round = (x) => Math.round(x * 100) / 100;
const u32 = (n) => { const b = Buffer.alloc(4); b.writeUInt32LE(n, 0); return b; };

async function until(fn, ms, step = 50) {
  const end = Date.now() + ms;
  for (;;) {
    const v = await fn();
    if (v) return v;
    if (Date.now() > end) return null;
    await sleep(step);
  }
}

function stats(xs) {
  if (!xs.length) return { n: 0 };
  const v = [...xs].sort((a, b) => a - b);
  const q = (p) => v[Math.min(v.length - 1, Math.max(0, Math.ceil(p * v.length) - 1))];
  return { n: v.length, min_ms: round(v[0]), p50_ms: round(q(0.5)), p95_ms: round(q(0.95)), max_ms: round(v[v.length - 1]),
    mean_ms: round(v.reduce((a, b) => a + b, 0) / v.length) };
}

function screenLines(text) {
  return String(text ?? '').split('\n').map((l) => l.trimEnd()).filter((l) => l.length);
}

function sha256(file) {
  return createHash('sha256').update(fs.readFileSync(file)).digest('hex');
}

function listDir(dir) {
  try { return fs.readdirSync(dir).sort(); } catch { return null; }
}

function freePort() {
  return new Promise((resolve, reject) => {
    const s = net.createServer();
    s.once('error', reject);
    s.listen(0, '127.0.0.1', () => { const { port } = s.address(); s.close(() => resolve(port)); });
  });
}

// ---------------------------------------------------------------------------------------------
// the S0 sandbox

let SB_ROOT = '';
let RUN = 'spike';

function sh(cmd, args, { env, timeout = 60000, input } = {}) {
  const r = spawnSync(cmd, args, { env: env ?? process.env, encoding: 'utf8', timeout, input, cwd: ROOT, maxBuffer: 16 << 20 });
  return { status: r.status, signal: r.signal, stdout: r.stdout ?? '', stderr: r.stderr ?? '', error: r.error?.message };
}

function sandbox(args, timeout = 60000) {
  return sh('bash', [SANDBOX, ...args], { env: { ...process.env, M08_SANDBOX_ROOT: SB_ROOT }, timeout });
}

function sandboxJson(args) {
  const r = sandbox(args);
  // inode/mtime/ctime in nanoseconds do not fit a double: keep them as exact strings.
  const line = r.stdout.trim().split('\n').pop().replace(/("(?:mtime_ns|ctime_ns|inode)":\s*)(\d+)/g, '$1"$2"');
  try { return { status: r.status, json: JSON.parse(line) }; } catch {
    return { status: r.status, raw: r.stdout.trim(), stderr: r.stderr.trim() };
  }
}

/** The device's environment as the sandbox defines it, with the guard re-checked here. */
function device(dev, prependPath) {
  const r = sandbox(['env', RUN, dev, '--json']);
  if (r.status !== 0) throw new Error(`sandbox env ${RUN} ${dev} failed (${r.status}): ${r.stderr.trim()}`);
  const j = JSON.parse(r.stdout);
  const env = { ...process.env };
  for (const k of Object.keys(env)) {
    if (j.unset.includes(k) || j.unset_prefixes.some((p) => k.startsWith(p))) delete env[k];
  }
  Object.assign(env, j.env);
  if (prependPath) env.PATH = `${prependPath}:${env.PATH}`;
  const session = env.HC_SESSION;
  // The explicit-session guard (contract S1/S3): never the default, herdr-rea or herdr-rea-web core.
  if (!/^rea-m08-spike[a-z0-9]?-[a-z0-9]+$/.test(session ?? '') || session !== `rea-m08-${RUN}-${dev}`) {
    throw new Error(`refusing: HC_SESSION=${session} is not rea-m08-${RUN}-${dev}`);
  }
  const runtime = env.XDG_RUNTIME_DIR;
  if (!runtime || !path.resolve(runtime).startsWith(SB_ROOT + path.sep)) throw new Error(`refusing: XDG_RUNTIME_DIR ${runtime} is outside ${SB_ROOT}`);
  if (!env.XDG_STATE_HOME?.startsWith(SB_ROOT + path.sep)) throw new Error(`refusing: XDG_STATE_HOME ${env.XDG_STATE_HOME} is outside ${SB_ROOT}`);
  if (fs.realpathSync(j.hc) !== fs.realpathSync(CORE_BIN)) throw new Error(`refusing: ${j.hc} is not the vendored core`);
  return { name: dev, env, hc: j.hc, dir: j.env.M08_DEVICE_DIR, runtime, state: env.XDG_STATE_HOME, session };
}

// ---------------------------------------------------------------------------------------------
// one `hc connect` connection, framed

class Core {
  constructor(label, dev) {
    Object.assign(this, { label, dev, buf: Buffer.alloc(0), hello: null, pending: new Map(), nextId: 1,
      handlers: new Map(), early: new Map(), stderr: '', exited: null, unsolicited: [] });
  }

  static async open(label, dev) {
    const c = new Core(label, dev);
    await c.start();
    return c;
  }

  start() {
    return new Promise((resolve, reject) => {
      const p = spawn(this.dev.hc, ['connect'], { env: this.dev.env, cwd: this.dev.dir, stdio: ['pipe', 'pipe', 'pipe'] });
      this.proc = p;
      const timer = setTimeout(() => reject(new Error(`${this.label}: no hello in 20 s; stderr: ${this.stderr.trim()}`)), 20000);
      p.stdin.on('error', () => {});
      p.stderr.on('data', (d) => { this.stderr = (this.stderr + d.toString()).slice(-20000); });
      p.on('exit', (code, signal) => {
        this.exited = { code, signal };
        clearTimeout(timer);
        for (const [, w] of this.pending) w.reject(new Error(`${this.label}: hc connect exited`));
        this.pending.clear();
        if (!this.hello) reject(new Error(`${this.label}: hc connect exited before hello (${code ?? signal}): ${this.stderr.trim()}`));
      });
      p.stdout.on('data', (chunk) => {
        this.buf = this.buf.length ? Buffer.concat([this.buf, chunk]) : chunk;
        if (!this.hello) {
          const nl = this.buf.indexOf(10);
          if (nl < 0) return;
          const line = this.buf.subarray(0, nl).toString();
          this.buf = this.buf.subarray(nl + 1);
          clearTimeout(timer);
          let msg;
          try { msg = JSON.parse(line); } catch { reject(new Error(`${this.label}: bad hello line ${line.slice(0, 200)}`)); return; }
          if (msg.error) { reject(new Error(`${this.label}: hello refused: ${JSON.stringify(msg.error)}`)); return; }
          this.hello = msg.result;
          resolve(this);
        }
        this.pump();
      });
      p.stdin.write(JSON.stringify({ jsonrpc: '2.0', id: 0, method: 'hello', params: { framed: true } }) + '\n');
    });
  }

  pump() {
    while (this.buf.length >= 9) {
      const channel = this.buf.readUInt32LE(0), kind = this.buf[4], len = this.buf.readUInt32LE(5);
      if (this.buf.length < 9 + len) return;
      const payload = Buffer.from(this.buf.subarray(9, 9 + len));
      this.buf = this.buf.subarray(9 + len);
      this.frame(channel, kind, payload);
    }
  }

  frame(channel, kind, payload) {
    if (channel === 0) {
      if (kind !== DATA) return;
      let msg;
      try { msg = JSON.parse(payload.toString()); } catch { return; }
      const w = msg.id !== undefined ? this.pending.get(msg.id) : undefined;
      if (w) {
        this.pending.delete(msg.id);
        if (msg.error) w.reject(Object.assign(new Error(msg.error.message ?? 'rpc error'), { rpc: msg.error }));
        else w.resolve(msg.result);
      } else this.unsolicited.push(msg);
      return;
    }
    // Credit back exactly what arrived: this reader never falls behind.
    if (kind === DATA && payload.length) this.send(channel, CREDIT, u32(payload.length));
    const h = this.handlers.get(channel);
    if (h) h(kind, payload);
    else {
      if (!this.early.has(channel)) this.early.set(channel, []);
      this.early.get(channel).push([kind, payload]);
    }
  }

  send(channel, kind, payload = Buffer.alloc(0)) {
    if (!this.proc?.stdin.writable) return;
    const h = Buffer.alloc(9);
    h.writeUInt32LE(channel, 0);
    h[4] = kind;
    h.writeUInt32LE(payload.length, 5);
    this.proc.stdin.write(Buffer.concat([h, payload]));
  }

  call(method, params = {}, timeoutMs = 15000) {
    const id = this.nextId++;
    return new Promise((resolve, reject) => {
      const t = setTimeout(() => { this.pending.delete(id); reject(new Error(`${this.label}: ${method} gave no reply in ${timeoutMs} ms`)); }, timeoutMs);
      this.pending.set(id, { resolve: (v) => { clearTimeout(t); resolve(v); }, reject: (e) => { clearTimeout(t); reject(e); } });
      this.send(0, DATA, Buffer.from(JSON.stringify({ jsonrpc: '2.0', id, method, params })));
    });
  }

  /** Never throws: {ok, result, ms} or {ok:false, error, ms} (error is the raw JSON-RPC error). */
  async try(method, params = {}, timeoutMs = 15000) {
    const t0 = now();
    try {
      const result = await this.call(method, params, timeoutMs);
      return { ok: true, result, ms: round(now() - t0) };
    } catch (e) {
      return { ok: false, error: e.rpc ?? { message: e.message }, ms: round(now() - t0) };
    }
  }

  on(channel, handler) {
    this.handlers.set(channel, handler);
    for (const [k, p] of this.early.get(channel) ?? []) handler(k, p);
    this.early.delete(channel);
  }

  async subscribe(label, params) {
    const result = await this.call('events.subscribe', params);
    return new Sub(label, this, params, result);
  }

  async attach(label, params) {
    const result = await this.call('terminal.attach', params);
    return new View(label, this, params, result);
  }

  async close() {
    if (!this.proc || this.exited) return;
    this.proc.stdin.end();
    const done = await until(() => this.exited, 3000, 50);
    if (!done) { this.proc.kill('SIGTERM'); await until(() => this.exited, 2000, 50); }
    if (!this.exited) this.proc.kill('SIGKILL');
  }
}

/** An events.subscribe stream: JSON lines reassembled across DATA frames. */
class Sub {
  constructor(label, core, params, result) {
    Object.assign(this, { label, core, params, result, channel: result.channel, events: [], rest: Buffer.alloc(0), closed: null });
    core.on(this.channel, (kind, p) => {
      if (kind === DATA) {
        this.rest = this.rest.length ? Buffer.concat([this.rest, p]) : p;
        let nl;
        while ((nl = this.rest.indexOf(10)) >= 0) {
          const line = this.rest.subarray(0, nl).toString();
          this.rest = this.rest.subarray(nl + 1);
          if (!line.trim()) continue;
          try { this.events.push({ at: now(), msg: JSON.parse(line) }); } catch { this.events.push({ at: now(), bad: line.slice(0, 200) }); }
        }
      } else if (kind === CLOSE) this.closed = p.toString();
    });
  }
  find(pred) { return this.events.find((e) => e.msg && pred(e.msg)); }
  filter(pred) { return this.events.filter((e) => e.msg && pred(e.msg)).map((e) => e.msg); }
  waitFor(pred, ms = 5000) { return until(() => this.find(pred), ms, 20); }
  close() { this.core.send(this.channel, CLOSE); }
  summary() {
    const kinds = {};
    for (const e of this.events) {
      const k = e.msg?.method === 'event' ? `event:${e.msg.params?.type}` : (e.msg?.method ?? 'unparsed');
      kinds[k] = (kinds[k] ?? 0) + 1;
    }
    return { label: this.label, params: this.params, channel: this.channel, snapshot_terminals: (this.result.terminals ?? []).length,
      seq_at_subscribe: this.result.seq, received: kinds };
  }
}

/** A terminal.attach stream. */
class View {
  constructor(label, core, params, result) {
    Object.assign(this, { label, core, params, result, channel: result.channel, data: Buffer.alloc(0), kinds: {}, resizes: [], closed: null });
    core.on(this.channel, (kind, p) => {
      this.kinds[KIND[kind] ?? kind] = (this.kinds[KIND[kind] ?? kind] ?? 0) + 1;
      if (kind === DATA) this.data = Buffer.concat([this.data, p]);
      else if (kind === RESIZE && p.length === 4) this.resizes.push({ cols: p.readUInt16LE(0), rows: p.readUInt16LE(2), at: round(now()) });
      else if (kind === CLOSE) this.closed = p.toString();
    });
  }
  type(text) { this.core.send(this.channel, DATA, Buffer.from(text)); }
  automatic(text) { this.core.send(this.channel, AUTOMATIC_INPUT, Buffer.from(text)); }
  resize(cols, rows) {
    const p = Buffer.alloc(4);
    p.writeUInt16LE(cols, 0);
    p.writeUInt16LE(rows, 2);
    this.core.send(this.channel, RESIZE, p);
  }
  detach() { this.core.send(this.channel, CLOSE); }
  summary() {
    return { label: this.label, attach_params: this.params, channel: this.channel,
      attach_result: { channel: this.result.channel, resize_notifications: this.result.resize_notifications, automatic_input: this.result.automatic_input,
        terminal_address: this.result.terminal?.address, terminal_name: this.result.terminal?.name, cols: this.result.terminal?.cols, rows: this.result.terminal?.rows },
      frames_received: this.kinds, data_bytes: this.data.length, resize_frames: this.resizes };
  }
}

async function screen(core, terminal) {
  const r = await core.call('terminal.read', { terminal, lines: 200 });
  return r.text ?? '';
}

async function waitScreen(core, terminal, re, ms = 10000) {
  let last = '';
  const ok = await until(async () => { last = await screen(core, terminal); return re.test(last); }, ms, 150);
  return { ok: !!ok, text: last };
}

// ---------------------------------------------------------------------------------------------
// the spike

const FALLBACK = {
  'a': 'Contract S1: poll doc.get every 2 s (connector and Hub) instead of relying on doc events.',
  'a-remote': 'Do not rely on doc events forwarded by a core that added a machine: every connector subscribes on its own local core (the design already does this); for Hub-SSH machines the Hub polls doc.get{on} every 2 s.',
  'b': 'Contract S1: enforce controller/observer only at the endpoint (connector/Hub drop observer input and resize), make the desktop gate advisory, and expect gate 17 at most PARTIAL.',
  'c': 'Contract S1: observers follow `size` events from events.subscribe instead of core RESIZE frames.',
  'd': 'Not in the contract: clear a label by writing a sentinel value and filter it in readers (needs an ADR).',
  'e': 'Not in the contract: resolve every name with terminal.get first and key streams and leases by the returned address only.',
  'f': 'Not in the contract: open two subscriptions per core (terminals unfiltered, docs by name).',
  'g': 'Not in the contract: rename the lease document, never write null (write {} instead), and detect conflicts by re-reading the version.',
  'h': 'Not in the contract: refuse to start (the explicit-session guard) and report the core as unusable for M08.',
  'i': 'Not in the contract: rate-limit and coalesce doc writes at the endpoint (lease writes are already rare).',
  'j': 'Not applicable: if the core refused send/keys during an attach, the Hub would need less gating.',
  'k': 'Not in the contract: identify processes by (core id, address, server.status pid) only.',
};

async function main() {
  const opts = parseArgs(process.argv.slice(2));
  RUN = opts.run;
  fs.mkdirSync(opts.root, { recursive: true });
  SB_ROOT = fs.realpathSync(opts.root);
  if (!SB_ROOT.startsWith(path.join(ROOT, '.tools', 'm08') + path.sep)) throw new Error(`--root must be inside .tools/m08 (got ${SB_ROOT})`);

  const out = {
    schema: 'rea-m08-spike.v1', slice: 'S1', title: 'Core-fact spike against the real herdr-core 0.1.22',
    started_at: new Date().toISOString(), finished_at: null,
    host: { platform: `${os.type()} ${os.release()} ${os.arch()}`, node: process.version, loadavg_at_start: os.loadavg().map(round) },
    core: { binary: path.relative(ROOT, CORE_BIN), sha256: sha256(CORE_BIN) },
    sandbox: { root: path.relative(ROOT, SB_ROOT), run: RUN, script: 'scripts/m08-sandbox.sh' },
    checks: [], observations: [], summary: null, fallback_decisions: [], cleanup: {}, errors: [],
  };
  const record = (id, title, result, evidence) => {
    const entry = { id, title, result, evidence };
    if (result !== 'confirmed' && FALLBACK[id]) entry.fallback = FALLBACK[id];
    out.checks.push(entry);
    process.stderr.write(`spike: ${id} ${result}: ${title}\n`);
  };
  const conns = [];
  const devices = [];
  let coreNameSeen = null;
  let fixturePort = null;
  let fixtureUp = false;

  try {
    // A fresh run folder (only this run's devices are stopped and deleted).
    const d0 = sandbox(['destroy', RUN]);
    out.sandbox.fresh = d0.stdout.trim() || d0.stderr.trim();

    const A_dev = device('a');
    devices.push('a');
    out.sandbox.device_a = { session: A_dev.session, runtime_dir: path.relative(ROOT, A_dev.runtime), state_home: path.relative(ROOT, A_dev.state) };

    // ---------------- (h) hc connect with an explicit session starts only that session --------
    const personBefore = sandboxJson(['snapshot']).json;
    const rtBefore = listDir(path.join(A_dev.runtime, 'herdr-core'));
    const stateBefore = listDir(path.join(A_dev.state, 'herdr-core'));
    const psBefore = sandbox(['ps', RUN, 'a']).stdout.trim();
    const tConnect = now();
    const A = await Core.open('a-main', A_dev);
    conns.push(A);
    const connectMs = round(now() - tConnect);
    out.core.hello = { version: A.hello.version, generation: A.hello.generation, core: { id: '<redacted 32 hex>', name: A.hello.core?.name }, framed: A.hello.framed,
      features: A.hello.features, login_session_present: !!A.hello.login_session, methods_count: (A.hello.methods ?? []).length,
      has_methods: ['events.subscribe', 'doc.get', 'doc.set', 'terminal.label', 'terminal.get', 'terminal.attach', 'terminal.send', 'terminal.keys', 'machine.add']
        .filter((m) => (A.hello.methods ?? []).includes(m)) };
    const status = await A.try('server.status');
    const rtAfter = listDir(path.join(A_dev.runtime, 'herdr-core'));
    const stateAfter = listDir(path.join(A_dev.state, 'herdr-core'));
    const verify = sandboxJson(['verify', RUN, 'a']);
    const psAfter = sandbox(['ps', RUN, 'a']).stdout.trim();
    const personAfter = sandboxJson(['snapshot']).json;
    const personSame = JSON.stringify(personBefore?.strict) === JSON.stringify(personAfter?.strict)
      && JSON.stringify(personBefore?.person_core_runtime) === JSON.stringify(personAfter?.person_core_runtime)
      && JSON.stringify(personBefore?.person_core_state) === JSON.stringify(personAfter?.person_core_state);
    const onlyThis = (rtAfter ?? []).length > 0 && rtAfter.every((n) => n.startsWith(A_dev.session + '.') || n.startsWith('ssh-'))
      && rtAfter.includes(`${A_dev.session}.sock`) && !rtAfter.some((n) => n.startsWith('default') || n.startsWith('herdr-rea'));
    record('h', 'hc connect with an explicit HC_SESSION starts only that session', onlyThis && personSame && verify.json?.ok === true && status.ok ? 'confirmed' : 'refuted', {
      hc_session: A_dev.session, connect_and_autostart_ms: connectMs,
      device_runtime_core_dir_before: rtBefore, device_runtime_core_dir_after: rtAfter,
      device_state_core_dir_before: stateBefore, device_state_core_dir_after: stateAfter,
      device_processes_before: psBefore || '(none)', device_processes_after: psAfter.split('\n').map((l) => l.replace(ROOT, '<repo>')),
      sandbox_verify: verify.json ? { ok: verify.json.ok, unix_listen: verify.json.unix_listen?.map((u) => ({ path: u.path.replace(ROOT, '<repo>'), inside: u.inside })),
        tcp_listen: verify.json.tcp_listen, problems: verify.json.problems } : verify,
      person_core_runtime_before: personBefore?.person_core_runtime, person_core_runtime_after: personAfter?.person_core_runtime,
      person_core_state_before: personBefore?.person_core_state, person_core_state_after: personAfter?.person_core_state,
      person_strict_inode_mtime_identical: personSame,
      person_strict_entries: (personAfter?.strict ?? []).map((s) => ({ path: s.path, inode: s.inode, mtime_ns: s.mtime_ns })),
    });

    // ---------------- subscriptions used by (a), (d), (f) ---------------------------------------
    const S_all = await A.subscribe('unfiltered', {});
    const S_docs = await A.subscribe('docs-filtered', { docs: ['herdr-app', 'rea.*'] });
    const S_lab = await A.subscribe('label-filtered', { labels: { 'rea.k': 'v1' } });

    // ---------------- the test terminal ----------------------------------------------------------
    const prog = 'stty size; echo READY; while IFS= read -r l; do echo "GOT:$l"; stty size; done';
    const run = await A.try('terminal.run', { argv: ['sh', '-c', prog], name: 'spk-main', cwd: A_dev.dir, size: { cols: 100, rows: 40 } }, 20000);
    if (!run.ok) throw new Error(`terminal.run failed: ${JSON.stringify(run.error)}`);
    const T = run.result.address;
    const ready = await waitScreen(A, T, /READY/, 10000);
    const hEntry = out.checks.find((c) => c.id === 'h');
    hEntry.evidence.device_runtime_core_dir_after_first_terminal = listDir(path.join(A_dev.runtime, 'herdr-core'));
    hEntry.evidence.device_processes_after_first_terminal = sandbox(['ps', RUN, 'a']).stdout.trim().split('\n').map((l) => l.replace(ROOT, '<repo>'));
    hEntry.evidence.sandbox_verify_after_first_terminal_ok = sandboxJson(['verify', RUN, 'a']).json?.ok ?? null;
    if (!hEntry.evidence.device_runtime_core_dir_after_first_terminal.every((n) => n.startsWith(A_dev.session + '.'))) hEntry.result = 'refuted';
    if (!ready.ok) throw new Error(`the test program did not print READY: ${ready.text}`);

    // ---------------- (e) attach by name: which address comes back -----------------------------
    const coreName = A.hello.core?.name, coreId = A.hello.core?.id;
    coreNameSeen = coreName;
    const aliases = ['spk-main', T, `${coreName}/${T}`, `${coreId}/${T}`, `${coreName}/spk-main`];
    const gets = {};
    for (const a of aliases) {
      const g = await A.try('terminal.get', { terminal: a });
      gets[a === coreId + '/' + T ? '<core-id>/' + T : a] = g.ok ? { address: g.result.address, name: g.result.name } : { error: g.error };
    }
    const Actl = await Core.open('a-controller', A_dev); conns.push(Actl);
    const Aobs = await Core.open('a-observer', A_dev); conns.push(Aobs);
    const Arn = await Core.open('a-observer-rn', A_dev); conns.push(Arn);
    const C = await Actl.attach('controller', { terminal: 'spk-main', cols: 80, rows: 24, history: 0, display: { fg: null, bg: null, cursor: null, cell: null } });
    const O = await Aobs.attach('observer', { terminal: T, cols: 50, rows: 20, history: 0, observe: true });
    const N = await Arn.attach('observer+resize_notifications', { terminal: `${coreName}/${T}`, cols: 40, rows: 10, history: 0, observe: true, resize_notifications: true });
    const allT = (v) => v === T;
    const eventAddrs = [...new Set(S_all.filter((m) => m.method === 'event' && m.params?.terminal).map((m) => m.params.terminal))];
    record('e', 'Attaching by name (or <core-name>/tN, <core-id>/tN) reports the canonical address tN', allT(C.result.terminal?.address) && allT(O.result.terminal?.address)
      && allT(N.result.terminal?.address) && Object.values(gets).every((g) => g.address === T) && eventAddrs.every(allT) ? 'confirmed' : 'refuted', {
      terminal_run_result: { address: run.result.address, name: run.result.name, cols: run.result.cols, rows: run.result.rows, pid: run.result.pid },
      attach_by: { 'spk-main': C.result.terminal?.address, [T]: O.result.terminal?.address, [`${coreName}/${T}`]: N.result.terminal?.address },
      terminal_get_by_alias: gets, addresses_in_events: eventAddrs,
      note: 'The core id is redacted to <core-id> and the host-derived core name (server.status core.name) to <core-name>.',
    });

    // ---------------- (b) observe:true drops DATA, AUTOMATIC_INPUT and RESIZE -------------------
    const sizeAfterCtl = await A.call('terminal.get', { terminal: T });
    await sleep(300);
    const nResizesBefore = N.resizes.length;
    O.type('OBSDATA\r');
    await sleep(600);
    O.automatic('OBSAUTO\r');
    await sleep(600);
    O.resize(61, 17);
    await sleep(800);
    const sizeAfterObs = await A.call('terminal.get', { terminal: T });
    const nResizesAfterObs = N.resizes.length;
    const sizeEventsAfterObs = S_all.filter((m) => m.params?.type === 'size').map((m) => m.params.data);
    C.type('CTLDATA\r');
    const ctlData = await waitScreen(A, T, /GOT:CTLDATA\s*\n\s*24 80/, 10000);
    C.automatic('CTLAUTO\r');
    const ctlAuto = await waitScreen(A, T, /GOT:CTLAUTO/, 10000);
    const screenB = await screen(A, T);
    const observerSawOutput = O.data.toString('latin1').includes('GOT:CTLDATA');
    const bOk = !/OBSDATA|OBSAUTO/.test(screenB) && sizeAfterObs.cols === 80 && sizeAfterObs.rows === 24 && ctlData.ok && nResizesAfterObs === nResizesBefore;
    record('b', 'observe:true viewer: its DATA and AUTOMATIC_INPUT are dropped and its RESIZE never changes the size', bOk ? 'confirmed' : 'refuted', {
      program: `sh -c '${prog}' (prints its tty size after every line it reads)`,
      size_after_controller_attach_80x24: { cols: sizeAfterCtl.cols, rows: sizeAfterCtl.rows },
      observer_sent: ['DATA "OBSDATA\\r"', 'AUTOMATIC_INPUT "OBSAUTO\\r"', 'RESIZE 61x17'],
      size_after_observer_resize: { cols: sizeAfterObs.cols, rows: sizeAfterObs.rows },
      size_events_until_then: sizeEventsAfterObs,
      resize_notifications_to_other_observer_before_after_observer_resize: [nResizesBefore, nResizesAfterObs],
      controller_typed_CTLDATA_program_printed_size_24_80: ctlData.ok,
      controller_automatic_input_CTLAUTO_delivered: ctlAuto.ok,
      screen_contains_OBSDATA_or_OBSAUTO: /OBSDATA|OBSAUTO/.test(screenB),
      observer_still_receives_output: observerSawOutput,
      screen: screenLines(screenB),
    });

    // ---------------- (c) resize_notifications: core-to-observer RESIZE frames -----------------
    C.resize(90, 30);
    const gotN = await until(() => N.resizes.find((r) => r.cols === 90 && r.rows === 30), 5000, 20);
    const sizeEv = await S_all.waitFor((m) => m.params?.type === 'size' && m.params?.data?.cols === 90, 5000);
    C.type('AFTER\r');
    const after = await waitScreen(A, T, /GOT:AFTER\s*\n\s*30 90/, 10000);
    record('c', 'resize_notifications:true makes the core send RESIZE frames to that observer (and only to it)',
      N.result.resize_notifications === true && N.resizes.length >= 1 && !!gotN && O.resizes.length === 0 && C.resizes.length === 0 ? 'confirmed' : 'refuted', {
        attach_result_resize_notifications: { observer_rn: N.result.resize_notifications, observer_plain: O.result.resize_notifications, controller: C.result.resize_notifications },
        observer_rn_resize_frames: N.resizes.map(({ cols, rows }) => ({ cols, rows })),
        observer_plain_resize_frames: O.resizes.length, controller_resize_frames: C.resizes.length,
        first_frame_is_current_size_at_attach: N.resizes[0] ? { cols: N.resizes[0].cols, rows: N.resizes[0].rows } : null,
        controller_resize_90x30_seen_by_observer_rn: !!gotN,
        size_event_also_emitted: sizeEv ? sizeEv.msg.params : null,
        program_printed_30_90_after_controller_resize: after.ok,
      });

    // ---------------- (j) terminal.send / terminal.keys bypass attach roles ---------------------
    const send = await A.try('terminal.send', { terminal: T, text: 'SENDINJECT' }, 60000);
    const sendSeen = await waitScreen(A, T, /GOT:SENDINJECT/, 15000);
    const keys = await A.try('terminal.keys', { terminal: T, keys: ['k', 'e', 'y', 'z', 'enter'] }, 60000);
    const keysSeen = await waitScreen(A, T, /GOT:keyz/, 15000);
    const viewersAttached = { controller: !C.closed, observer: !O.closed, observer_rn: !N.closed };
    record('j', 'terminal.send and terminal.keys inject input while an observer and a controller are attached (the Hub must gate them)',
      send.ok && keys.ok && sendSeen.ok && keysSeen.ok ? 'confirmed' : 'refuted', {
        attached_while_injecting: viewersAttached,
        injected_from: 'a fourth connection (a-main) that holds no attach stream at all',
        terminal_send: send.ok ? { result: send.result, ms: send.ms } : { error: send.error, ms: send.ms },
        terminal_keys: keys.ok ? { result: keys.result, ms: keys.ms } : { error: keys.error, ms: keys.ms },
        program_got_SENDINJECT: sendSeen.ok, program_got_keyz: keysSeen.ok,
        screen: screenLines(keysSeen.text).slice(-8),
      });

    // ---------------- (d) terminal.label with 'key=' (empty value) clears it -------------------
    const l1 = await A.try('terminal.label', { terminal: T, labels: { 'rea.k': 'v1', 'rea.keep': 'yes' } });
    const evSet = await S_all.waitFor((m) => m.params?.type === 'labels' && m.params?.data?.labels?.['rea.k'] === 'v1', 5000);
    const l2 = await A.try('terminal.label', { terminal: T, labels: { 'rea.k': '' } });
    const evClear = await S_all.waitFor((m) => m.params?.type === 'labels' && m.params?.data?.labels && !('rea.k' in m.params.data.labels), 5000);
    const getAfterClear = await A.try('terminal.get', { terminal: T });
    await sleep(200);
    const labFiltered = S_lab.filter((m) => m.method === 'event').map((m) => ({ type: m.params.type, terminal: m.params.terminal, labels: m.params.data?.labels,
      carries_record: !!m.params.data?.record }));
    record('d', "terminal.label with an empty value ('key=') removes the label and emits a labels event",
      l1.ok && l2.ok && !('rea.k' in (l2.result.labels ?? {})) && l2.result.labels?.['rea.keep'] === 'yes' && !!evClear ? 'confirmed' : 'refuted', {
        set: { params: { 'rea.k': 'v1', 'rea.keep': 'yes' }, result_labels: l1.result?.labels ?? l1.error },
        clear: { params: { 'rea.k': '' }, result_labels: l2.result?.labels ?? l2.error },
        terminal_get_labels_after_clear: getAfterClear.result?.labels,
        unfiltered_event_on_set: evSet?.msg.params ?? null,
        unfiltered_event_on_clear: evClear?.msg.params ?? null,
        label_filtered_subscription_rea_k_v1: labFiltered,
      });

    // ---------------- (g) 'rea.control': name accepted, null keeps the version, stale -> conflict
    const g0 = await A.try('doc.get', { name: 'rea.control' });
    const g1 = await A.try('doc.set', { name: 'rea.control', value: { schema: 'rea.control.v1', terminals: {} }, version: 0 });
    const g2 = await A.try('doc.set', { name: 'rea.control', value: null, version: 1 });
    const g3 = await A.try('doc.get', { name: 'rea.control' });
    const g4 = await A.try('doc.set', { name: 'rea.control', value: { stale: true }, version: 1 });
    const g5 = await A.try('doc.get', { name: 'rea.control' });
    const g6 = await A.try('doc.set', { name: 'rea.control', value: { schema: 'rea.control.v1', terminals: {} }, version: 2 });
    const evNull = await S_all.waitFor((m) => m.params?.type === 'doc' && m.params?.data?.name === 'rea.control' && m.params?.data?.version === 2, 5000);
    const gOk = g0.ok && g0.result.version === 0 && g1.ok && g1.result.version === 1 && g2.ok && g2.result.version === 2
      && g3.ok && g3.result.value === null && g3.result.version === 2 && !g4.ok && g4.error?.data?.kind === 'conflict'
      && g5.result?.version === 2 && g5.result?.value === null && g6.ok && g6.result.version === 3;
    record('g', "doc name 'rea.control' is accepted; a null write keeps (increments) the version; a stale version fails with kind 'conflict'", gOk ? 'confirmed' : 'refuted', {
      get_never_written: g0.result ?? g0.error, set_v0: g1.result ?? g1.error, set_null_v1: g2.result ?? g2.error,
      get_after_null: g3.result ?? g3.error, set_stale_v1: g4.ok ? g4.result : g4.error, get_after_stale: g5.result ?? g5.error,
      set_after_null_v2: g6.result ?? g6.error, doc_event_for_null_write: evNull?.msg.params ?? null,
    });

    // ---------------- (a) doc events {name, version}: unfiltered and docs-filtered --------------
    const w1 = await A.try('doc.set', { name: 'herdr-app', value: { schema: 'spike', spaces: [] }, version: 0 });
    const w2 = await A.try('doc.set', { name: 'other.doc', value: { x: 1 }, version: 0 });
    await S_all.waitFor((m) => m.params?.type === 'doc' && m.params?.data?.name === 'other.doc', 5000);
    await sleep(300);
    const docEv = (s, name) => s.filter((m) => m.params?.type === 'doc' && m.params?.data?.name === name).map((m) => m.params);
    const allApp = docEv(S_all, 'herdr-app'), allCtl = docEv(S_all, 'rea.control'), allOther = docEv(S_all, 'other.doc');
    const fApp = docEv(S_docs, 'herdr-app'), fCtl = docEv(S_docs, 'rea.control'), fOther = docEv(S_docs, 'other.doc');
    const fTerminal = S_docs.filter((m) => m.method === 'event' && m.params?.type !== 'doc');
    const shapeOk = [...allApp, ...allCtl, ...allOther, ...fApp, ...fCtl].every((p) => JSON.stringify(Object.keys(p.data).sort()) === '["name","version"]'
      && typeof p.data.version === 'number' && !('machine' in p) && typeof p.seq === 'number');
    record('a', "doc events carry {name, version} on an unfiltered subscribe and on docs:['herdr-app','rea.*'] (which narrows to those docs only)",
      w1.ok && w2.ok && allApp.length && allCtl.length && allOther.length && fApp.length && fCtl.length && !fOther.length && !fTerminal.length && shapeOk
      && S_docs.result.terminals?.length === 0 ? 'confirmed' : 'refuted', {
        unfiltered: { 'herdr-app': allApp, 'rea.control': allCtl, 'other.doc': allOther },
        docs_filtered: { params: S_docs.params, snapshot_terminals: S_docs.result.terminals?.length, 'herdr-app': fApp, 'rea.control': fCtl,
          'other.doc_events': fOther.length, terminal_events: fTerminal.length },
        data_keys_exactly_name_version_and_no_machine_field_locally: shapeOk,
        note: 'The value is NOT in the event: readers re-read it with doc.get (as the connector protocol says).',
      });

    // ---------------- (f) one unfiltered subscribe hears terminal AND doc events ---------------
    const sumAll = S_all.summary();
    const termKinds = Object.keys(sumAll.received).filter((k) => k.startsWith('event:') && k !== 'event:doc');
    record('f', 'An unfiltered events.subscribe receives both terminal and doc events', termKinds.length > 0 && sumAll.received['event:doc'] > 0 ? 'confirmed' : 'refuted', {
      unfiltered: sumAll, docs_filtered: S_docs.summary(), label_filtered: S_lab.summary(),
      first_events: S_all.events.slice(0, 6).map((e) => e.msg?.params ? { type: e.msg.params.type, terminal: e.msg.params.terminal, seq: e.msg.params.seq,
        data_keys: Object.keys(e.msg.params.data ?? {}) } : e.msg),
    });

    // ---------------- (k) process identity facts ----------------------------------------------
    const tget = await A.try('terminal.get', { terminal: T });
    const status2 = await A.try('server.status');  // now that a terminal (and so a holder) exists
    const st = status2.result ?? status.result ?? {};
    const pidAlive = (p) => typeof p === 'number' && fs.existsSync(`/proc/${p}`);
    const exeOf = (p) => { try { return fs.readlinkSync(`/proc/${p}/exe`); } catch { return null; } };
    const coreExe = exeOf(st.pid);
    const tr = tget.result ?? {};
    record('k', 'server.status and terminal.get expose process identity (core pid, terminal pid, created_ms, foreground.pid)',
      status2.ok && tget.ok && pidAlive(st.pid) && pidAlive(st.holder?.pid) && typeof st.core?.id === 'string' && pidAlive(tr.pid) && typeof tr.created_ms === 'number'
      && typeof tr.foreground?.pid === 'number' ? 'confirmed' : 'refuted', {
        server_status_keys: Object.keys(st).sort(),
        server_status_before_any_terminal: { pid: status.result?.pid, holder: status.result?.holder ?? null, live: status.result?.live },
        server_status: { version: st.version, pid: st.pid, uptime_ms: st.uptime_ms, holder: st.holder, holders_count: st.holders?.length, live: st.live, finished: st.finished,
          core_id: st.core?.id ? '<redacted 32 hex>' : null, core_id_length: st.core?.id?.length, core_name: st.core?.name,
          core_pid_alive: pidAlive(st.pid), core_pid_exe_is_vendored_core: coreExe === fs.realpathSync(CORE_BIN), holder_pid_alive: pidAlive(st.holder?.pid) },
        terminal_get_keys: Object.keys(tr).sort(),
        terminal_get: { address: tr.address, name: tr.name, pid: tr.pid, created_ms: tr.created_ms, state: tr.state, cols: tr.cols, rows: tr.rows,
          foreground: tr.foreground ? { pid: tr.foreground.pid, name: tr.foreground.name, argv: tr.foreground.argv } : null,
          terminal_pid_alive: pidAlive(tr.pid), foreground_pid_equals_pid_at_rest: tr.foreground?.pid === tr.pid },
      });

    // ---------------- (i) doc.set latency with a ~900 KiB herdr-app ----------------------------
    let ctlVersion = g6.result?.version ?? 3;
    const writeCtl = async (i) => {
      const t0 = now();
      const r = await A.call('doc.set', { name: 'rea.control', value: { schema: 'rea.control.v1', terminals: { [T]: { holder: `c${i}`, epoch: i } } }, version: ctlVersion });
      const ms = now() - t0;
      ctlVersion = r.version;
      return { ms, t0, version: r.version };
    };
    const evLatency = async (writes, name) => {
      const lat = [];
      for (const w of writes) {
        const ev = await S_all.waitFor((m) => m.params?.type === 'doc' && m.params?.data?.name === name && m.params?.data?.version === w.version, 3000);
        if (ev) lat.push(ev.at - w.t0);
      }
      return lat;
    };
    const base = [];
    for (let i = 0; i < 50; i++) base.push(await writeCtl(i));
    const baseEv = await evLatency(base, 'rea.control');
    const docsJson = (() => {
      const hits = [];
      const walk = (d) => { for (const n of listDir(d) ?? []) { const p = path.join(d, n); const s = fs.statSync(p); if (s.isDirectory()) walk(p); else if (n === 'docs.json') hits.push(p); } };
      walk(A_dev.state);
      return hits[0];
    })();
    const docsBytesBase = docsJson ? fs.statSync(docsJson).size : null;
    const items = [];
    let big = { schema: 'herdr-app-spike', version: 1, items };
    for (let i = 0; JSON.stringify(big).length < 900 * 1024 - 300; i++) {
      items.push({ id: `space-${i}`, name: `Space ${i} with a fairly long display name`, cwd: `/home/user/projects/repository-${i}/subfolder`,
        tabs: [{ id: `tab-${i}-0`, layout: { split: 'h', ratio: 0.5, a: { terminal: `t${i}` }, b: { terminal: `t${i + 1}` } } }], labels: { 'rea.k': `v${i}` } });
    }
    const bigBytes = Buffer.byteLength(JSON.stringify(big));
    const appGet = await A.call('doc.get', { name: 'herdr-app' });
    const tBig = now();
    const bigSet = await A.call('doc.set', { name: 'herdr-app', value: big, version: appGet.version }, 30000);
    const bigFirstMs = now() - tBig;
    const docsBytesBig = docsJson ? fs.statSync(docsJson).size : null;
    const withBig = [];
    for (let i = 0; i < 50; i++) withBig.push(await writeCtl(100 + i));
    const withBigEv = await evLatency(withBig, 'rea.control');
    const bigWrites = [];
    let appVersion = bigSet.version;
    for (let i = 0; i < 10; i++) {
      big = { ...big, version: 2 + i };
      const t0 = now();
      const r = await A.call('doc.set', { name: 'herdr-app', value: big, version: appVersion }, 30000);
      bigWrites.push({ ms: now() - t0, t0, version: r.version });
      appVersion = r.version;
    }
    const bigEv = await evLatency(bigWrites, 'herdr-app');
    const tGet = now();
    await A.call('doc.get', { name: 'herdr-app' }, 30000);
    const bigGetMs = now() - tGet;
    record('i', 'doc.set latency (p50/p95 over 50 writes) while a ~900 KiB herdr-app document exists', withBig.length === 50 ? 'confirmed' : 'refuted', {
      method: 'sequential awaited doc.set of a small rea.control value over one hc connect connection; event latency = doc.set sent -> doc event read on an unfiltered subscription of the same process',
      herdr_app_json_bytes: bigBytes, docs_json_path: docsJson ? path.relative(ROOT, docsJson) : null,
      docs_json_bytes: { before_big_doc: docsBytesBase, with_big_doc: docsBytesBig },
      rea_control_set_without_big_doc: stats(base.map((w) => w.ms)),
      rea_control_set_with_big_doc: stats(withBig.map((w) => w.ms)),
      rea_control_doc_event_latency_without_big_doc: stats(baseEv),
      rea_control_doc_event_latency_with_big_doc: stats(withBigEv),
      herdr_app_first_900k_set_ms: round(bigFirstMs),
      herdr_app_900k_rewrites: stats(bigWrites.map((w) => w.ms)),
      herdr_app_900k_doc_event_latency: stats(bigEv),
      herdr_app_900k_doc_get_ms: round(bigGetMs),
      loadavg_at_measure: os.loadavg().map(round),
    });

    // Observation: the last non-observe viewer leaves while observers stay attached.
    const nBefore = N.resizes.length;
    C.detach();
    const headless = await until(() => N.resizes.length > nBefore && N.resizes[N.resizes.length - 1], 5000, 20);
    const sizeNoController = await A.call('terminal.get', { terminal: T });
    out.observations.push({ id: 'obs-1', title: 'When the last non-observe viewer detaches, the PTY returns to the headless size even with observers attached',
      evidence: { observers_still_attached: 2, size_before: { cols: 90, rows: 30 }, size_after: { cols: sizeNoController.cols, rows: sizeNoController.rows },
        resize_frame_to_observer_rn: headless ? { cols: headless.cols, rows: headless.rows } : null,
        consequence: 'Demoting the only controller in place (re-attach observe:true) reflows the program to the core headless size (default 200x120) unless another non-observe viewer stays attached; S10 fit=keep / demotion must account for it.' } });
    out.observations.push({ id: 'obs-2', title: 'An observer attach result reports the terminal size, not the observer size',
      evidence: { observer_requested: { cols: 50, rows: 20 }, attach_result_size: { cols: O.result.terminal?.cols, rows: O.result.terminal?.rows } } });
    // detach everything on core a
    for (const v of [O, N]) v.detach();
    for (const s of [S_all, S_docs, S_lab]) s.close();
    out.streams = { controller: C.summary(), observer: O.summary(), observer_rn: N.summary() };
    await A.try('terminal.kill', { terminal: T }, 20000);
  } catch (e) {
    out.errors.push(`local: ${e.stack ?? e.message}`);
  }
  for (const id of ['h', 'e', 'b', 'c', 'j', 'd', 'g', 'a', 'f', 'k', 'i']) {
    if (!out.checks.some((c) => c.id === id)) record(id, 'not reached: the local spike stopped early', 'not_tested', { error: out.errors[0] ?? 'unknown' });
  }

  // ---------------- (a-remote) doc events forwarded from an added machine, with 'machine' ------
  if (!opts.remote) {
    record('a-remote', "Doc events of an added machine are forwarded with a 'machine' field", 'not_tested', {
      reason: 'run without --remote (needs scripts/m06-ssh-fixture.sh and Docker)' });
  } else {
    const ev = { fixture: opts.fixture };
    let B = null;
    try {
      const port = await freePort();
      fixturePort = port;
      ev.fixture_port = port;
      const up = sh('bash', [FIXTURE, 'up', opts.fixture, String(port)], { timeout: 600000 });
      fixtureUp = true;
      ev.fixture_up = { status: up.status, out: up.stdout.trim(), err: up.stderr.trim().slice(-500) };
      if (up.status !== 0) throw new Error(`fixture up failed: ${up.stderr.trim()}`);
      const trust = sh('bash', [FIXTURE, 'trust', opts.fixture], { timeout: 60000 });
      ev.fixture_trust = { status: trust.status, out: trust.stdout.trim() };
      if (trust.status !== 0) throw new Error(`fixture trust failed: ${trust.stderr.trim()}`);
      const sshBin = sh('bash', [FIXTURE, 'env']).stdout.trim();
      ev.ssh_wrapper = path.relative(ROOT, sshBin) + '/ssh (passes -F .tools/ssh-test/config; never ~/.ssh)';
      const B_dev = device('b', sshBin);
      devices.push('b');
      ev.device_b = { session: B_dev.session, runtime_dir: path.relative(ROOT, B_dev.runtime) };
      B = await Core.open('b-main', B_dev);
      conns.push(B);
      const remoteSession = `rea-m08-${RUN}-r`;
      const add = await B.try('machine.add', { target: opts.fixture, name: 'rmt', session: remoteSession }, 90000);
      ev.machine_add = add.ok ? { name: add.result.name, target: add.result.target, session: add.result.session, version: add.result.version, via: add.result.via,
        id_length: add.result.id?.length } : { error: add.error };
      if (!add.ok) throw new Error(`machine.add failed: ${JSON.stringify(add.error)}`);
      const conn = await B.try('machine.connect', { machine: 'rmt' }, 60000);
      ev.machine_connect = conn.ok ? { state: conn.result.state, why: conn.result.why } : { error: conn.error };
      const S_all = await B.subscribe('b-unfiltered', {});
      const S_docs = await B.subscribe('b-docs-filtered', { docs: ['herdr-app', 'rea.*'] });
      const connected = await until(async () => {
        const l = await B.try('machine.list');
        const m = (l.result?.machines ?? []).find((x) => x.name === 'rmt');
        return m?.state === 'connected' ? m : null;
      }, 30000, 300);
      ev.machine_state = connected ? connected.state : 'not connected within 30 s';
      await sleep(1000);  // the line's own events.subscribe on the machine follows its connect
      // 1) a write forwarded with doc.set{on}
      const r1 = await B.try('doc.set', { name: 'rea.control', value: { schema: 'rea.control.v1', terminals: {} }, version: 0, on: 'rmt' }, 30000);
      ev.doc_set_on_rmt = r1.ok ? r1.result : r1.error;
      const e1 = await S_all.waitFor((m) => m.params?.type === 'doc' && m.params?.data?.name === 'rea.control', 10000);
      const f1 = await S_docs.waitFor((m) => m.params?.type === 'doc' && m.params?.data?.name === 'rea.control', 10000);
      // 2) a write made on the remote core itself (its own hc connect), not through this core
      const status = JSON.stringify({ jsonrpc: '2.0', id: 1, method: 'server.status', params: {} });
      const set = JSON.stringify({ jsonrpc: '2.0', id: 2, method: 'doc.set', params: { name: 'herdr-app', value: { schema: 'spike', from: 'remote-local' }, version: 0 } });
      const line = `printf '%s\\n%s\\n' '${status}' '${set}' | HC_SESSION=${remoteSession} herdr-core connect`;
      const ex = await B.try('machine.exec', { on: 'rmt', line, timeout: 20 }, 40000);
      let exLines = [];
      if (ex.ok) {
        const raw = Buffer.from(ex.result.output ?? ex.result.stdout ?? '', 'base64').toString();
        exLines = raw.split('\n').filter(Boolean).map((l) => { try { return JSON.parse(l); } catch { return l; } });
      }
      const remoteCoreId = exLines.find((m) => m?.id === 1)?.result?.core?.id;
      ev.remote_local_write = { exec_ok: ex.ok, exec_code: ex.result?.code, error: ex.ok ? undefined : ex.error,
        exec_stderr: ex.ok ? Buffer.from(ex.result.stderr ?? '', 'base64').toString().slice(0, 500) : undefined,
        reached_the_added_core: !!remoteCoreId && remoteCoreId === add.result.id, doc_set_reply: exLines.find((m) => m?.id === 2)?.result ?? exLines.find((m) => m?.id === 2)?.error };
      const e2 = await S_all.waitFor((m) => m.params?.type === 'doc' && m.params?.data?.name === 'herdr-app' && m.params?.machine, 10000);
      const f2 = await S_docs.waitFor((m) => m.params?.type === 'doc' && m.params?.data?.name === 'herdr-app' && m.params?.machine, 10000);
      // 3) a remote doc outside the docs filter, and a local doc on core b (no machine field)
      await B.try('doc.set', { name: 'other.doc', value: { x: 1 }, version: 0, on: 'rmt' }, 30000);
      await B.try('doc.set', { name: 'rea.control', value: { local: true }, version: 0 }, 15000);
      const e3 = await S_all.waitFor((m) => m.params?.type === 'doc' && m.params?.data?.name === 'other.doc', 10000);
      const eLocal = await S_all.waitFor((m) => m.params?.type === 'doc' && m.params?.data?.name === 'rea.control' && !m.params?.machine, 10000);
      await sleep(500);
      const fOther = S_docs.filter((m) => m.params?.type === 'doc' && m.params?.data?.name === 'other.doc');
      ev.unfiltered = { via_doc_set_on: e1?.msg.params ?? null, remote_local_write: e2?.msg.params ?? null, other_doc: e3?.msg.params ?? null, local_doc_on_b: eLocal?.msg.params ?? null };
      ev.docs_filtered = { via_doc_set_on: f1?.msg.params ?? null, remote_local_write: f2?.msg.params ?? null, other_doc_events: fOther.length };
      ev.doc_get_on_rmt = (await B.try('doc.get', { name: 'herdr-app', on: 'rmt' }, 30000)).result ?? null;
      ev.subscriptions = { unfiltered: S_all.summary(), docs_filtered: S_docs.summary() };
      ev.missed_on_machine_line_connect = S_all.filter((m) => m.method === 'missed').map((m) => ({ seq: m.params?.seq, terminals: m.params?.terminals?.length }));
      const ok = e1?.msg.params?.machine === 'rmt' && f1?.msg.params?.machine === 'rmt' && e2?.msg.params?.machine === 'rmt' && f2?.msg.params?.machine === 'rmt'
        && ev.remote_local_write.reached_the_added_core && fOther.length === 0 && eLocal && !('machine' in eLocal.msg.params);
      S_all.close(); S_docs.close();
      ev.machine_rm = (await B.try('machine.rm', { machine: 'rmt' }, 30000)).result ?? null;
      record('a-remote', "Doc events of an added machine (second core in the m06 sshd fixture) are forwarded with a 'machine' field",
        connected ? (ok ? 'confirmed' : 'refuted') : 'not_tested', ev);
    } catch (e) {
      ev.error = e.message;
      record('a-remote', "Doc events of an added machine are forwarded with a 'machine' field", 'not_tested', ev);
    }
  }

  // ---------------- cleanup: every connection, every device core, the fixture ------------------
  for (const c of conns) await c.close().catch(() => {});
  out.cleanup.connections = conns.map((c) => ({ label: c.label, exited: c.exited }));
  for (const dev of devices) {
    const stop = sandboxJson(['core-stop', RUN, dev]);
    out.cleanup[`core_stop_${dev}`] = stop.json ?? stop;
    out.cleanup[`device_processes_left_${dev}`] = sandbox(['ps', RUN, dev]).stdout.trim() || '(none)';
    out.cleanup[`device_runtime_core_dir_after_stop_${dev}`] = listDir(path.join(SB_ROOT, RUN, dev, 'herdr-core'));
  }
  if (fixtureUp) {
    const down = sh('bash', [FIXTURE, 'down', opts.fixture], { timeout: 120000 });
    out.cleanup.fixture_down = { status: down.status, out: down.stdout.trim() };
    // `trust` appended this run's host key for [127.0.0.1]:<port> to the fixture's own known_hosts: take it out again.
    const kh = path.join(ROOT, '.tools', 'ssh-test', 'known_hosts');
    if (fixturePort && fs.existsSync(kh)) {
      const lines = fs.readFileSync(kh, 'utf8').split('\n');
      const keep = lines.filter((l) => !l.startsWith(`[127.0.0.1]:${fixturePort} `));
      fs.writeFileSync(kh, keep.join('\n'));
      out.cleanup.fixture_known_hosts_lines_removed = lines.length - keep.length;
    }
    // `up` wrote a Host block for this fixture into the wrapper's config; `down` only drops hosts.d.
    const cfg = path.join(ROOT, '.tools', 'ssh-test', 'config');
    if (fs.existsSync(cfg)) {
      const text = fs.readFileSync(cfg, 'utf8');
      const block = new RegExp(`^Host ${opts.fixture}\\n(?:[ \\t]+.*\\n?)*`, 'm');
      if (block.test(text)) { fs.writeFileSync(cfg, text.replace(block, '')); out.cleanup.fixture_config_block_removed = true; }
    }
    out.cleanup.fixture_container_left = sh('docker', ['ps', '-a', '--filter', `name=^${opts.fixture}$`, '--format', '{{.Names}}']).stdout.trim() || '(none)';
  }
  out.cleanup.person_snapshot_after = (() => { const s = sandboxJson(['snapshot']).json; return s ? { person_core_runtime: s.person_core_runtime, person_core_state: s.person_core_state,
    strict: (s.strict ?? []).map((x) => ({ path: x.path, inode: x.inode, mtime_ns: x.mtime_ns })) } : null; })();
  if (!opts.keep) {
    const d = sandbox(['destroy', RUN]);
    out.cleanup.destroy = d.stdout.trim() || d.stderr.trim();
  }

  const count = (r) => out.checks.filter((c) => c.result === r).map((c) => c.id);
  out.summary = { confirmed: count('confirmed'), refuted: count('refuted'), not_tested: count('not_tested') };
  out.fallback_decisions = out.checks.filter((c) => c.result !== 'confirmed').map((c) => ({ id: c.id, result: c.result, decision: c.fallback ?? 'none needed' }));
  out.finished_at = new Date().toISOString();
  // Never write the person's home path into the evidence.
  let text = JSON.stringify(out, null, 1).split(ROOT).join('<repo>').split(os.homedir()).join('~');
  // The core's name is derived from this host's hostname: shown as <core-name>.
  if (coreNameSeen && coreNameSeen.length >= 4) text = text.split(coreNameSeen).join('<core-name>');
  fs.mkdirSync(path.dirname(opts.out), { recursive: true });
  fs.writeFileSync(opts.out, text + '\n');
  process.stderr.write(`spike: wrote ${path.relative(ROOT, opts.out)}: confirmed ${out.summary.confirmed.join(',') || '-'}; refuted ${out.summary.refuted.join(',') || '-'}; not_tested ${out.summary.not_tested.join(',') || '-'}\n`);
  if (out.errors.length) process.stderr.write(`spike: errors:\n${out.errors.join('\n')}\n`);
  process.exit(out.errors.length ? 1 : 0);
}

main().catch((e) => { process.stderr.write(`spike: ${e.stack ?? e.message}\n`); process.exit(2); });
