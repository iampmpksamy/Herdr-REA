// HERDR REA M08 S0: tests for scripts/m08/cutproxy.mjs (node --test; run through scripts/heavy.sh).
// Everything listens on 127.0.0.1 ephemeral ports and is closed at the end.
import assert from 'node:assert/strict';
import { spawn, spawnSync } from 'node:child_process';
import fs from 'node:fs';
import net from 'node:net';
import path from 'node:path';
import test from 'node:test';
import tls from 'node:tls';
import { fileURLToPath } from 'node:url';
import { startCutProxy } from './cutproxy.mjs';

const HERE = path.dirname(fileURLToPath(import.meta.url));
const ROOT = path.resolve(HERE, '../..');
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

function echoServer() {
  const sockets = new Set();
  const srv = net.createServer((s) => { sockets.add(s); s.on('close', () => sockets.delete(s)); s.on('error', () => {}); s.pipe(s); });
  return new Promise((resolve) => srv.listen(0, '127.0.0.1', () => resolve({
    port: srv.address().port,
    close: () => new Promise((r) => { for (const s of sockets) s.destroy(); srv.close(() => r()); }),
  })));
}

// A client that collects what it receives and how it ended.
function client(port, { secure = null } = {}) {
  return new Promise((resolve, reject) => {
    const s = secure ? tls.connect({ host: '127.0.0.1', port, ...secure }) : net.connect({ host: '127.0.0.1', port });
    const c = { s, data: '', ended: null, error: null };
    s.setEncoding('utf8');
    s.on('data', (d) => { c.data += d; });
    s.on('error', (e) => { c.error = e.code || e.message; });
    s.on('close', () => { c.ended = c.ended || 'close'; });
    s.on('end', () => { c.ended = 'end'; });
    s.once(secure ? 'secureConnect' : 'connect', () => resolve(c));
    s.once('error', reject);
  });
}
async function until(pred, ms = 2000) {
  const t0 = Date.now();
  while (Date.now() - t0 < ms) { if (pred()) return Date.now() - t0; await sleep(10); }
  throw new Error(`condition not met in ${ms} ms`);
}

test('pass-through, pause holds bytes on an open connection, resume delivers them in order', async () => {
  const echo = await echoServer();
  const p = await startCutProxy({ target: `127.0.0.1:${echo.port}` });
  try {
    const c = await client(p.port);
    c.s.write('a');
    await until(() => c.data === 'a');
    p.pause();
    c.s.write('b'); c.s.write('c');
    await sleep(300);
    assert.equal(c.data, 'a', 'nothing passes while paused');
    assert.equal(c.ended, null, 'the connection stays open while paused');
    const st = p.status();
    assert.equal(st.paused, true);
    assert.equal(st.connections.length, 1);
    const resumedAt = Date.now();
    p.resume();
    const took = await until(() => c.data === 'abc');
    assert.ok(Date.now() - resumedAt < 1000, `held bytes arrive soon after resume (${took} ms)`);
    assert.equal(c.ended, null, 'same connection after resume');
    assert.equal(p.status().totals.accepted, 1, 'no reconnect was needed');
    c.s.destroy();
  } finally { await p.close(); await echo.close(); }
});

test('a new connection while paused is accepted but hangs until resume', async () => {
  const echo = await echoServer();
  const p = await startCutProxy({ target: `127.0.0.1:${echo.port}` });
  try {
    p.pause();
    const c = await client(p.port);
    c.s.write('x');
    await sleep(300);
    assert.equal(c.data, '');
    assert.equal(p.status().connections[0].forwarding, false);
    p.resume();
    await until(() => c.data === 'x');
    c.s.destroy();
  } finally { await p.close(); await echo.close(); }
});

test('cut rst resets every open connection; cut fin closes it cleanly', async () => {
  const echo = await echoServer();
  const p = await startCutProxy({ target: `127.0.0.1:${echo.port}` });
  try {
    const a = await client(p.port);
    a.s.write('1'); await until(() => a.data === '1');
    p.cut('rst');
    await until(() => a.ended !== null);
    assert.equal(a.error, 'ECONNRESET', `rst gives ECONNRESET (got ${a.error})`);
    const b = await client(p.port);
    b.s.write('2'); await until(() => b.data === '2');
    p.cut('fin');
    await until(() => b.ended !== null);
    assert.equal(b.error, null, 'fin is a clean close');
    assert.equal(p.status().connections.length, 0);
    const ev = p.events.map((e) => e.kind);
    assert.ok(ev.includes('cut') && ev.includes('close'));
  } finally { await p.close(); await echo.close(); }
});

test('down refuses new connections (ECONNREFUSED) while open ones carry on; up listens again on the same port', async () => {
  const echo = await echoServer();
  const p = await startCutProxy({ target: `127.0.0.1:${echo.port}` });
  try {
    const open = await client(p.port);
    open.s.write('o'); await until(() => open.data === 'o');
    const t0 = Date.now();
    await p.down();
    assert.ok(Date.now() - t0 < 500, 'down does not wait for open connections');
    await assert.rejects(client(p.port), (e) => e.code === 'ECONNREFUSED');
    open.s.write('k'); await until(() => open.data === 'ok');
    await p.up();
    const c = await client(p.port);
    c.s.write('back'); await until(() => c.data === 'back');
    c.s.destroy(); open.s.destroy();
  } finally { await p.close(); await echo.close(); }
});

test('delay adds latency both ways, and data queued behind a delay survives a clean upstream close', async () => {
  const p0 = await echoServer();
  const p = await startCutProxy({ target: `127.0.0.1:${p0.port}` });
  // An upstream that answers and closes at once (like an HTTP "Connection: close" reply).
  const once = net.createServer((s) => { s.end('bye'); });
  await new Promise((r) => once.listen(0, '127.0.0.1', r));
  const q = await startCutProxy({ target: `127.0.0.1:${once.address().port}` });
  try {
    p.setDelay(150);
    const c = await client(p.port);
    const t0 = Date.now();
    c.s.write('d');
    await until(() => c.data === 'd', 3000);
    assert.ok(Date.now() - t0 >= 290, `round trip through two delayed lanes >= 300 ms (got ${Date.now() - t0})`);
    c.s.destroy();
    q.setDelay(200);
    const d = await client(q.port);
    await until(() => d.ended !== null, 3000);
    assert.equal(d.data, 'bye', 'the delayed reply is delivered before the close');
  } finally { await p.close(); await q.close(); await p0.close(); await new Promise((r) => once.close(r)); }
});

test('control API needs the token; CLI mode pauses and resumes through it and stops on SIGTERM', async () => {
  const echo = await echoServer();
  const child = spawn(process.execPath, [path.join(HERE, 'cutproxy.mjs'), '--target', `127.0.0.1:${echo.port}`], { stdio: ['pipe', 'pipe', 'inherit'] });
  try {
    const ready = await new Promise((resolve, reject) => {
      let buf = '';
      child.stdout.on('data', (d) => { buf += d; const i = buf.indexOf('\n'); if (i >= 0) resolve(JSON.parse(buf.slice(0, i))); });
      child.once('exit', (code) => reject(new Error(`exited ${code}`)));
    });
    assert.equal(ready.listen.host, '127.0.0.1');
    const base = `http://127.0.0.1:${ready.control.port}`;
    const bad = await fetch(`${base}/status`, { headers: { 'x-cutproxy-token': 'nope' } });
    assert.equal(bad.status, 403);
    const H = { 'x-cutproxy-token': ready.token };
    const c = await client(ready.listen.port);
    c.s.write('p'); await until(() => c.data === 'p');
    assert.equal((await (await fetch(`${base}/pause`, { method: 'POST', headers: H })).json()).paused, true);
    c.s.write('q'); await sleep(250);
    assert.equal(c.data, 'p');
    const held = (await (await fetch(`${base}/status`, { headers: H })).json()).connections[0];
    assert.ok(held.held_up + held.held_down >= 0);
    await fetch(`${base}/resume`, { method: 'POST', headers: H });
    await until(() => c.data === 'pq');
    const ev = (await (await fetch(`${base}/events?since=0`, { headers: H })).json()).events.map((e) => e.kind);
    assert.deepEqual(ev.filter((k) => k === 'pause' || k === 'resume'), ['pause', 'resume']);
    c.s.destroy();
    const exited = new Promise((r) => child.once('exit', (code, sig) => r({ code, sig })));
    child.kill('SIGTERM');
    assert.deepEqual(await exited, { code: 0, sig: null });
  } finally { child.kill('SIGKILL'); await echo.close(); }
});

test('only loopback addresses are accepted', async () => {
  await assert.rejects(startCutProxy({ target: '10.0.0.1:80' }), /loopback/);
  await assert.rejects(startCutProxy({ target: '127.0.0.1:80', listen: '0.0.0.0:0' }), /loopback/);
});

test('TLS termination with the sandbox CA (ca-init), verified by the client', async (t) => {
  const has = spawnSync('openssl', ['version']).status === 0;
  if (!has) { t.skip('openssl not installed'); return; }
  const sbRoot = path.join(ROOT, '.tools/m08/s0');
  const r = spawnSync('bash', [path.join(ROOT, 'scripts/m08-sandbox.sh'), 'ca-init', 'cpt'], {
    env: { ...process.env, M08_SANDBOX_ROOT: sbRoot }, encoding: 'utf8',
  });
  assert.equal(r.status, 0, r.stderr);
  const ca = JSON.parse(r.stdout.trim().split('\n').pop());
  const echo = await echoServer();
  const p = await startCutProxy({ target: `127.0.0.1:${echo.port}`, tls: { cert: ca.cert, key: ca.key } });
  try {
    const c = await client(p.port, { secure: { ca: fs.readFileSync(ca.ca), servername: 'localhost' } });
    assert.equal(c.s.authorized, true, 'the leaf verifies against the sandbox CA');
    c.s.write('tls'); await until(() => c.data === 'tls');
    p.pause(); c.s.write('!'); await sleep(200); assert.equal(c.data, 'tls');
    p.resume(); await until(() => c.data === 'tls!');
    c.s.destroy();
    await assert.rejects(client(p.port, { secure: { servername: 'localhost' } }), /self[- ]signed|unable to verify|UNABLE_TO_GET_ISSUER/i,
      'without the CA the certificate is refused (verification is never skipped)');
  } finally {
    await p.close(); await echo.close();
    spawnSync('bash', [path.join(ROOT, 'scripts/m08-sandbox.sh'), 'destroy', 'cpt'], { env: { ...process.env, M08_SANDBOX_ROOT: sbRoot } });
  }
});
