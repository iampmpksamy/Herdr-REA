import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import helloFx from '../../../../protocol/rea-protocol/fixtures/sync/terminal-s2c-hello.json';
import controlFx from '../../../../protocol/rea-protocol/fixtures/sync/terminal-s2c-control.json';
import { SocketEvents, TerminalSocket } from './terminal-socket';

/** A WebSocket stand-in that records what the client sends and lets tests drive events. */
class FakeSocket {
  static OPEN = 1;
  static all: FakeSocket[] = [];
  readyState = 0;
  sent: unknown[] = [];
  binaryType = '';
  onmessage?: (e: { data: unknown }) => void;
  onclose?: (e: { code: number; reason?: string }) => void;
  constructor(
    public url: string,
    public protocols?: string[],
  ) {
    FakeSocket.all.push(this);
  }
  send(d: unknown) {
    this.sent.push(d);
  }
  close() {}
  msg(m: object) {
    this.onmessage?.({ data: JSON.stringify(m) });
  }
  open(mode: 'control' | 'observe' = 'control', you = true) {
    this.readyState = 1;
    this.msg({
      ...helloFx,
      mode,
      lease: mode === 'control' ? { holder: { label: 'This browser', kind: 'remote', you }, epoch: 77, enforced: true } : helloFx.lease,
      fit: 'reflow',
    });
  }
  drop(code: number) {
    this.readyState = 3;
    this.onclose?.({ code });
  }
  typed() {
    return this.sent.filter((d) => ArrayBuffer.isView(d));
  }
  json() {
    return this.sent.filter((d): d is string => typeof d === 'string').map((d) => JSON.parse(d));
  }
}

describe('TerminalSocket (rea-terminal.v2)', () => {
  let events: SocketEvents & { [k: string]: any };
  beforeEach(() => {
    FakeSocket.all = [];
    vi.useFakeTimers();
    vi.stubGlobal('WebSocket', FakeSocket);
    events = { data: vi.fn(), state: vi.fn(), mode: vi.fn(), size: vi.fn(), error: vi.fn() };
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });
  const make = (mode: 'auto' | 'observe' | 'take' = 'auto') =>
    new TerminalSocket({ coreId: '0f1e2d3c4b5a69788796a5b4c3d2e1f0', address: 't1', clientId: 'cl_0123456789abcdefghjkmnpqrs', size: (_resumed: boolean) => ({ cols: 80, rows: 24 }), fit: 'reflow', mode }, events);

  it('attaches on the v2 path with mode, fit, resumed and the client id', () => {
    make();
    const u = new URL(FakeSocket.all[0].url);
    expect(u.pathname).toBe('/api/v2/attach/0f1e2d3c4b5a69788796a5b4c3d2e1f0/t1');
    expect(Object.fromEntries(u.searchParams)).toEqual({ cols: '80', rows: '24', mode: 'auto', fit: 'reflow', resumed: '0', client_id: 'cl_0123456789abcdefghjkmnpqrs' });
    expect(FakeSocket.all[0].protocols).toEqual(['rea-terminal.v2']);
  });

  it('observers never send input or resize', () => {
    const s = make();
    FakeSocket.all[0].open('observe');
    expect(events.size).toHaveBeenCalledWith(120, 32);
    expect(s.input('rm -rf build\r')).toBe(false);
    s.resize(200, 60);
    expect(FakeSocket.all[0].typed()).toEqual([]);
    expect(FakeSocket.all[0].json().filter((m) => m.type === 'resize')).toEqual([]);
    expect(s.dropped).toBe(1);
  });

  it('a controller types and resizes; fit=keep does not resize the PTY', () => {
    const s = make();
    FakeSocket.all[0].open('control');
    expect(s.input('ls\r')).toBe(true);
    s.resize(100, 30);
    expect(FakeSocket.all[0].typed().length).toBe(1);
    expect(FakeSocket.all[0].json().filter((m) => m.type === 'resize')).toEqual([{ type: 'resize', cols: 100, rows: 30 }]);
    // Sizes the Hub would refuse (it closes the stream) are never sent.
    s.resize(2, 1);
    s.resize(100, 3);
    expect(FakeSocket.all[0].json().filter((m) => m.type === 'resize').length).toBe(1);
    s.setFit('keep');
    s.resize(50, 20);
    expect(FakeSocket.all[0].json().filter((m) => m.type === 'resize').length).toBe(1);
  });

  it('a take and a demotion switch the mode in place, without a reconnect', () => {
    const s = make();
    FakeSocket.all[0].open('observe');
    expect(s.take()).toBe(true);
    expect(FakeSocket.all[0].json()).toContainEqual({ type: 'take' });
    FakeSocket.all[0].msg(controlFx);
    expect(s.mode).toBe('control');
    expect(s.epoch).toBe(1764000009999);
    expect(s.input('x')).toBe(true);
    // Another device takes control: this stream is demoted in place.
    FakeSocket.all[0].msg({ type: 'control', mode: 'observe', lease: { holder: { label: 'Desk desktop', kind: 'desktop', you: false }, epoch: null, enforced: true }, reason: 'taken' });
    expect(s.mode).toBe('observe');
    expect(s.input('y')).toBe(false);
    expect(FakeSocket.all.length).toBe(1);
    expect(events.mode).toHaveBeenLastCalledWith('observe', expect.objectContaining({ holder: expect.objectContaining({ label: 'Desk desktop' }) }), 'taken');
  });

  it('never queues typing while disconnected, so nothing is replayed after a reconnect', () => {
    const s = make();
    expect(s.input('typed before open\r')).toBe(false);
    FakeSocket.all[0].open('control');
    expect(s.input('ls\r')).toBe(true);
    FakeSocket.all[0].drop(1006);
    expect(s.input('typed while offline\r')).toBe(false);
    vi.advanceTimersByTime(1000);
    expect(FakeSocket.all.length).toBe(2);
    const u = new URL(FakeSocket.all[1].url);
    expect(u.searchParams.get('resumed')).toBe('1');
    // The holder resumes with its epoch (keeps control without a new take).
    expect(u.searchParams.get('epoch')).toBe('77');
    FakeSocket.all[1].open('control');
    expect(FakeSocket.all[1].typed()).toEqual([]);
    expect(FakeSocket.all[0].typed().length).toBe(1);
  });

  it('a reload resumes the lease this client holds (resumed=1 with its epoch)', () => {
    new TerminalSocket({ coreId: 'c0', address: 't1', clientId: 'cl_0123456789abcdefghjkmnpqrs', size: (_resumed: boolean) => ({ cols: 80, rows: 24 }), fit: 'reflow', heldEpoch: () => 42 }, events);
    const u = new URL(FakeSocket.all[0].url);
    expect([u.searchParams.get('resumed'), u.searchParams.get('epoch'), u.searchParams.get('mode')]).toEqual(['1', '42', 'auto']);
    new TerminalSocket({ coreId: 'c0', address: 't1', clientId: 'cl_0123456789abcdefghjkmnpqrs', size: (_resumed: boolean) => ({ cols: 80, rows: 24 }), fit: 'reflow', heldEpoch: () => null }, events);
    expect(new URL(FakeSocket.all[1].url).searchParams.get('resumed')).toBe('0');
  });

  it('a "take" attach takes once; a reconnect never takes control back', () => {
    make('take');
    expect(new URL(FakeSocket.all[0].url).searchParams.get('mode')).toBe('take');
    FakeSocket.all[0].open('control');
    FakeSocket.all[0].drop(1006);
    vi.advanceTimersByTime(1000);
    expect(new URL(FakeSocket.all[1].url).searchParams.get('mode')).toBe('auto');
  });

  it('a long paste goes out in chunks of 32 KiB, at once', () => {
    const s = make();
    FakeSocket.all[0].open('control');
    s.input('a'.repeat(70 * 1024));
    expect(FakeSocket.all[0].typed().map((b) => (b as Uint8Array).length)).toEqual([32768, 32768, 6144]);
  });

  it('sign-out, revocation, a gone terminal and an exit do not reconnect', () => {
    for (const code of [4401, 4403, 4404, 4000]) {
      FakeSocket.all = [];
      make();
      FakeSocket.all[0].open();
      FakeSocket.all[0].drop(code);
      vi.advanceTimersByTime(60000);
      expect(FakeSocket.all.length).toBe(1);
    }
    FakeSocket.all = [];
    make();
    FakeSocket.all[0].open();
    FakeSocket.all[0].msg({ type: 'exit', code: 0 });
    FakeSocket.all[0].drop(1000);
    vi.advanceTimersByTime(60000);
    expect(FakeSocket.all.length).toBe(1);
    expect(events.state).toHaveBeenCalledWith('ended', 'exited with 0');
  });

  it('a lost machine reconnects and says why; 4429 waits at least 5 s', () => {
    make();
    FakeSocket.all[0].open();
    FakeSocket.all[0].msg({ type: 'lost', reason: 'machine_offline' });
    expect(events.state).toHaveBeenCalledWith('reconnecting', expect.stringContaining('offline'));
    FakeSocket.all[0].drop(4429);
    vi.advanceTimersByTime(4000);
    expect(FakeSocket.all.length).toBe(1);
    vi.advanceTimersByTime(1500);
    expect(FakeSocket.all.length).toBe(2);
  });
});
