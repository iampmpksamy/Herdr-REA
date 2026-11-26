#!/usr/bin/env node
// HERDR REA M08: cutproxy, a loopback TCP proxy whose connections can be paused, cut and resumed,
// to simulate network interruptions with no firewall change. Optionally it terminates TLS
// (a stand-in for Caddy / the Cloudflare edge in front of a loopback Hub).
//
// CLI:
//   node scripts/m08/cutproxy.mjs --target 127.0.0.1:<port> [--listen 127.0.0.1:0] [--control 127.0.0.1:0]
//        [--tls-cert leaf.pem --tls-key leaf.key] [--state-file <file.json>]
//   Prints one JSON line when ready: {"listen":{"host","port"},"control":{"host","port"},"token","pid"}
//   (--state-file writes the same JSON with mode 0600; it holds the control token).
//
// Control over HTTP on loopback, header `x-cutproxy-token: <token>` (or ?token=):
//   GET  /status                    connections, byte counts, held bytes, state
//   GET  /events?since=<seq>        accept/close/pause/resume/cut/down/up events with timestamps
//   POST /pause                     hold bytes both ways; connections stay open; new ones are held too
//   POST /resume                    deliver held bytes in order and carry on
//   POST /cut?mode=rst|fin          end every open connection (rst: reset, the default; fin: close)
//   POST /down[?cut=1]              stop accepting (connection refused), optionally cutting too
//   POST /up                        listen again on the same port
//   POST /delay?ms=<n>              add n ms to every chunk in both directions (0 clears)
// Signals: SIGUSR1 pause, SIGUSR2 resume, SIGTERM/SIGINT stop. Stdin lines: pause, resume,
// cut [fin], down, up, delay <ms>, status, quit.
//
// Library: import { startCutProxy } from './cutproxy.mjs'
//   const p = await startCutProxy({ target: '127.0.0.1:8792' });
//   p.port; p.pause(); p.resume(); p.cut('rst'); await p.down(); await p.up(); p.setDelay(200);
//   p.status(); p.events; await p.close();
//
// Only loopback addresses are accepted for --listen, --control and --target.
import crypto from 'node:crypto';
import fs from 'node:fs';
import http from 'node:http';
import net from 'node:net';
import readline from 'node:readline';
import tls from 'node:tls';
import { pathToFileURL } from 'node:url';

const LOOPBACK = new Set(['127.0.0.1', '::1', 'localhost']);
const HIGH_WATER = 64; // queued chunks per direction before the reading side is paused

export function parseHostPort(s, what) {
  const m = /^\[([^\]]+)\]:(\d+)$/.exec(s) || /^([^:]+):(\d+)$/.exec(s);
  if (!m) throw new Error(`${what}: expected host:port, got ${s}`);
  const host = m[1];
  const port = Number(m[2]);
  if (!LOOPBACK.has(host)) throw new Error(`${what}: only loopback is allowed (got ${host})`);
  if (port < 0 || port > 65535) throw new Error(`${what}: bad port ${port}`);
  return { host, port };
}

export async function startCutProxy({
  target,
  listen = '127.0.0.1:0',
  control = null,
  tls: tlsOptions = null,
  token = crypto.randomBytes(16).toString('hex'),
  maxEvents = 5000,
} = {}) {
  const T = parseHostPort(target, 'target');
  const L = parseHostPort(listen, 'listen');
  const state = { paused: false, down: false, delayMs: 0 };
  const conns = new Map();
  const totals = { accepted: 0, closed: 0, cut: 0, upstream_errors: 0 };
  const events = [];
  let seq = 0;
  let nextId = 1;
  const event = (kind, extra = {}) => {
    events.push({ seq: ++seq, ts: Date.now(), kind, ...extra });
    if (events.length > maxEvents) events.splice(0, events.length - maxEvents);
  };

  // One direction of one connection: an ordered queue drained unless paused or not yet due.
  function lane(conn, from, name) {
    const q = [];
    let timer = null;
    let waitingDrain = false;
    const ln = { q, to: null, bytes: 0, ended: false };
    const drain = () => {
      timer = null;
      if (state.paused || waitingDrain || !ln.to || conn.closed) return;
      while (q.length) {
        const head = q[0];
        const wait = head.at - Date.now();
        if (wait > 0) { timer = setTimeout(drain, wait); return; }
        q.shift();
        if (head.end) { ln.to.end(); ln.ended = true; continue; }
        if (!ln.to.write(head.chunk)) {
          waitingDrain = true;
          ln.to.once('drain', () => { waitingDrain = false; drain(); });
          break;
        }
      }
      if (q.length < HIGH_WATER / 2 && !state.paused && from.isPaused()) from.resume();
    };
    from.on('data', (chunk) => {
      ln.bytes += chunk.length;
      q.push({ chunk, at: Date.now() + state.delayMs });
      if (state.paused || q.length >= HIGH_WATER) from.pause();
      if (!timer) drain();
    });
    from.on('end', () => { q.push({ end: true, at: Date.now() + state.delayMs }); if (!timer) drain(); });
    ln.drain = () => { if (timer) { clearTimeout(timer); timer = null; } drain(); };
    ln.held = () => q.reduce((n, x) => n + (x.chunk ? x.chunk.length : 0), 0);
    ln.name = name;
    return ln;
  }

  function onClient(client) {
    const id = nextId++;
    totals.accepted++;
    const conn = { id, client, upstream: null, opened: Date.now(), closed: false, upstreamClosed: false };
    conns.set(id, conn);
    event('accept', { id, paused: state.paused });
    client.setNoDelay(true);
    const up = lane(conn, client, 'up');
    conn.up = up;
    // hard: destroy both sockets now; otherwise send FIN both ways and destroy after 1 s.
    const close = (why, hard = true) => {
      if (conn.closed) return;
      conn.closed = true;
      conns.delete(id);
      totals.closed++;
      event('close', { id, why, up_bytes: up.bytes, down_bytes: conn.down ? conn.down.bytes : 0 });
      for (const s of [client, conn.upstream]) {
        if (!s) continue;
        if (hard) s.destroy();
        else { s.end(); setTimeout(() => s.destroy(), 1000).unref(); }
      }
    };
    conn.close = close;
    // A cleanly closed upstream closes the client only once everything queued for it is written.
    const maybeFinish = () => {
      if (conn.upstreamClosed && conn.down && conn.down.q.length === 0 && (client.writableFinished || client.destroyed)) {
        close('upstream_closed');
      }
    };
    conn.maybeFinish = maybeFinish;
    client.on('finish', maybeFinish);
    client.on('error', () => close('client_error'));
    client.on('close', () => close('client_closed'));
    const connectUpstream = () => {
      if (conn.closed) return;
      const u = net.connect({ host: T.host, port: T.port, allowHalfOpen: true });
      conn.upstream = u;
      u.setNoDelay(true);
      conn.down = lane(conn, u, 'down');
      conn.down.to = client;
      u.on('connect', () => { up.to = u; up.drain(); });
      u.on('error', (e) => { totals.upstream_errors++; event('upstream_error', { id, code: e.code }); close('upstream_error'); });
      u.on('close', (hadError) => {
        if (hadError) return close('upstream_error');
        conn.upstreamClosed = true;
        maybeFinish();
      });
    };
    // While paused a new connection is accepted but not forwarded: it hangs, like a dead link.
    if (state.paused) { client.pause(); conn.pending = connectUpstream; } else connectUpstream();
  }

  // A fresh server per `up`, so `down` never waits for open connections. Every raw socket is
  // tracked, including TLS handshakes that never reach onClient, so close() always finishes.
  const raw = new Set();
  const servers = new Set();
  const tlsCtx = tlsOptions ? { cert: fs.readFileSync(tlsOptions.cert), key: fs.readFileSync(tlsOptions.key) } : null;
  let server = null;
  const makeServer = () => {
    // TLS: no half-open sockets (a client that refuses the certificate must not linger).
    const srv = tlsCtx ? tls.createServer({ ...tlsCtx, allowHalfOpen: false }, onClient) : net.createServer({ allowHalfOpen: true }, onClient);
    srv.on('connection', (sock) => { raw.add(sock); sock.on('close', () => raw.delete(sock)); });
    if (tlsCtx) srv.on('tlsClientError', (e, sock) => { event('tls_error', { code: e.code || String(e.message).slice(0, 80) }); sock.destroy(); });
    return srv;
  };
  const listenOn = (port) => new Promise((resolve, reject) => {
    const srv = makeServer();
    const fail = (e) => reject(e);
    srv.once('error', fail);
    srv.listen({ host: L.host, port, exclusive: true }, () => {
      srv.off('error', fail);
      servers.add(srv);
      server = srv;
      resolve(srv.address().port);
    });
  });
  const closeServer = (srv) => Promise.race([
    new Promise((r) => srv.close(() => r())),
    new Promise((r) => setTimeout(r, 1000).unref()),
  ]);
  const port = await listenOn(L.port);

  const api = {
    token,
    port,
    host: L.host,
    target: T,
    events,
    pause() {
      if (state.paused) return api.status();
      state.paused = true;
      for (const c of conns.values()) { c.client.pause(); if (c.upstream) c.upstream.pause(); }
      event('pause', { open: conns.size });
      return api.status();
    },
    resume() {
      if (!state.paused) return api.status();
      state.paused = false;
      event('resume', { open: conns.size });
      for (const c of conns.values()) {
        if (c.pending) { const go = c.pending; c.pending = null; c.client.resume(); go(); continue; }
        c.up.drain(); if (c.down) c.down.drain();
        c.client.resume(); if (c.upstream) c.upstream.resume();
      }
      return api.status();
    },
    cut(mode = 'rst') {
      if (mode !== 'rst' && mode !== 'fin') throw new Error('mode must be rst or fin');
      const n = conns.size;
      for (const c of [...conns.values()]) {
        totals.cut++;
        if (mode === 'rst') {
          for (const s of [c.client, c.upstream]) {
            if (!s) continue;
            try {
              if (typeof s.resetAndDestroy === 'function' && !(s instanceof tls.TLSSocket)) s.resetAndDestroy();
              else s.destroy();
            } catch { s.destroy(); }
          }
        }
        c.close(`cut_${mode}`, mode === 'rst');
      }
      event('cut', { mode, connections: n });
      return api.status();
    },
    async down({ cut = false } = {}) {
      if (!state.down) {
        state.down = true;
        server.close(); // stops accepting now; open connections carry on
        await new Promise((r) => setImmediate(r));
        event('down');
      }
      if (cut) api.cut('rst');
      return api.status();
    },
    async up() {
      if (state.down) { await listenOn(port); state.down = false; event('up'); }
      return api.status();
    },
    setDelay(ms) {
      const n = Number(ms);
      if (!Number.isFinite(n) || n < 0 || n > 600000) throw new Error('delay must be 0..600000 ms');
      state.delayMs = n;
      event('delay', { ms: n });
      return api.status();
    },
    status() {
      const now = Date.now();
      return {
        listen: { host: L.host, port }, target: T, tls: !!tlsOptions,
        paused: state.paused, down: state.down, delay_ms: state.delayMs, totals: { ...totals },
        connections: [...conns.values()].map((c) => ({
          id: c.id, age_ms: now - c.opened, forwarding: !c.pending,
          up_bytes: c.up.bytes, down_bytes: c.down ? c.down.bytes : 0,
          held_up: c.up.held(), held_down: c.down ? c.down.held() : 0,
        })),
        last_seq: seq,
      };
    },
    async close() {
      api.cut('rst');
      state.down = true;
      const all = [...servers];
      for (const srv of all) srv.close();
      for (const sock of raw) sock.destroy();
      await Promise.all(all.map(closeServer));
      if (api.controlServer) {
        api.controlServer.closeAllConnections();
        await closeServer(api.controlServer);
      }
    },
  };

  if (control) {
    const C = parseHostPort(control, 'control');
    const expected = Buffer.from(token);
    const authorized = (req, url) => {
      const given = Buffer.from(String(req.headers['x-cutproxy-token'] || url.searchParams.get('token') || ''));
      return given.length === expected.length && crypto.timingSafeEqual(given, expected);
    };
    const cs = http.createServer(async (req, res) => {
      const url = new URL(req.url, 'http://control');
      const send = (code, body) => {
        res.writeHead(code, { 'content-type': 'application/json', 'cache-control': 'no-store' });
        res.end(JSON.stringify(body));
      };
      if (!authorized(req, url)) return send(403, { error: 'bad token' });
      try {
        const p = url.pathname;
        if (req.method === 'GET' && p === '/status') return send(200, api.status());
        if (req.method === 'GET' && p === '/events') {
          const since = Number(url.searchParams.get('since') || 0);
          return send(200, { events: events.filter((e) => e.seq > since), last_seq: seq });
        }
        if (req.method !== 'POST') return send(405, { error: 'use POST' });
        if (p === '/pause') return send(200, api.pause());
        if (p === '/resume') return send(200, api.resume());
        if (p === '/cut') return send(200, api.cut(url.searchParams.get('mode') || 'rst'));
        if (p === '/down') return send(200, await api.down({ cut: url.searchParams.get('cut') === '1' }));
        if (p === '/up') return send(200, await api.up());
        if (p === '/delay') return send(200, api.setDelay(url.searchParams.get('ms') || 0));
        return send(404, { error: 'unknown' });
      } catch (e) {
        return send(400, { error: String(e.message || e) });
      }
    });
    await new Promise((resolve, reject) => {
      cs.once('error', reject);
      cs.listen({ host: C.host, port: C.port }, () => resolve());
    });
    cs.keepAliveTimeout = 1000;
    api.controlServer = cs;
    api.controlPort = cs.address().port;
    api.controlHost = C.host;
  }
  return api;
}

function parseArgs(argv) {
  const out = {};
  for (let i = 0; i < argv.length; i++) {
    const a = argv[i];
    if (!a.startsWith('--')) throw new Error(`unexpected argument ${a}`);
    const key = a.slice(2);
    const val = argv[i + 1];
    if (val === undefined || val.startsWith('--')) throw new Error(`--${key} needs a value`);
    out[key] = val;
    i++;
  }
  return out;
}

async function main() {
  let args;
  try {
    args = parseArgs(process.argv.slice(2));
    if (!args.target) throw new Error('--target host:port is required');
    if (!!args['tls-cert'] !== !!args['tls-key']) throw new Error('--tls-cert and --tls-key go together');
  } catch (e) {
    process.stderr.write(`cutproxy: ${e.message}\n`);
    process.stderr.write('usage: node scripts/m08/cutproxy.mjs --target 127.0.0.1:<port> [--listen 127.0.0.1:0] [--control 127.0.0.1:0] [--tls-cert f --tls-key f] [--state-file f]\n');
    process.exit(2);
  }
  const p = await startCutProxy({
    target: args.target,
    listen: args.listen || '127.0.0.1:0',
    control: args.control || '127.0.0.1:0',
    tls: args['tls-cert'] ? { cert: args['tls-cert'], key: args['tls-key'] } : null,
  });
  const ready = {
    listen: { host: p.host, port: p.port }, control: { host: p.controlHost, port: p.controlPort },
    target: p.target, tls: !!args['tls-cert'], token: p.token, pid: process.pid,
  };
  if (args['state-file']) fs.writeFileSync(args['state-file'], JSON.stringify(ready) + '\n', { mode: 0o600 });
  process.stdout.write(JSON.stringify(ready) + '\n');
  const stop = async () => { await p.close(); process.exit(0); };
  process.on('SIGTERM', stop);
  process.on('SIGINT', stop);
  process.on('SIGUSR1', () => p.pause());
  process.on('SIGUSR2', () => p.resume());
  if (!process.stdin.isTTY) {
    const rl = readline.createInterface({ input: process.stdin });
    rl.on('line', async (line) => {
      const [cmd, arg] = line.trim().split(/\s+/);
      try {
        let r;
        if (cmd === 'pause') r = p.pause();
        else if (cmd === 'resume') r = p.resume();
        else if (cmd === 'cut') r = p.cut(arg || 'rst');
        else if (cmd === 'down') r = await p.down();
        else if (cmd === 'up') r = await p.up();
        else if (cmd === 'delay') r = p.setDelay(arg || 0);
        else if (cmd === 'status') r = p.status();
        else if (cmd === 'quit') return stop();
        else if (!cmd) return;
        else r = { error: `unknown command ${cmd}` };
        process.stdout.write(JSON.stringify(r) + '\n');
      } catch (e) {
        process.stdout.write(JSON.stringify({ error: String(e.message || e) }) + '\n');
      }
    });
  }
}

if (process.argv[1] && import.meta.url === pathToFileURL(process.argv[1]).href) {
  main().catch((e) => { process.stderr.write(`cutproxy: ${e.stack || e}\n`); process.exit(1); });
}
