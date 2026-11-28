import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import { TerminalSocket } from './terminal-socket';

/** A WebSocket stand-in that records what the client sends and lets tests drive events. */
class FakeSocket {
  static OPEN = 1;
  static all: FakeSocket[] = [];
  readyState = 0;
  sent: unknown[] = [];
  binaryType = '';
  onmessage?: (e: { data: unknown }) => void;
  onclose?: (e: { code: number; reason?: string }) => void;
  constructor(public url: string) {
    FakeSocket.all.push(this);
  }
  send(d: unknown) {
    this.sent.push(d);
  }
  close() {}
  open(mode = 'control') {
    this.readyState = 1;
    this.onmessage?.({ data: JSON.stringify({ type: 'hello', mode }) });
  }
  drop(code: number) {
    this.readyState = 3;
    this.onclose?.({ code });
  }
}

describe('TerminalSocket', () => {
  const events = { data: vi.fn(), state: vi.fn(), mode: vi.fn() };
  beforeEach(() => {
    FakeSocket.all = [];
    vi.useFakeTimers();
    vi.stubGlobal('WebSocket', FakeSocket);
  });
  afterEach(() => {
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });
  const make = () => new TerminalSocket('t1', () => ({ cols: 80, rows: 24 }), events);

  it('never queues typing while disconnected, so nothing is replayed later', () => {
    const s = make();
    expect(s.input('rm -rf build\r')).toBe(false);
    FakeSocket.all[0].open();
    expect(FakeSocket.all[0].sent).toEqual([]);
    expect(s.input('ls\r')).toBe(true);
    FakeSocket.all[0].drop(1006);
    expect(s.input('typed while offline\r')).toBe(false);
    vi.advanceTimersByTime(1000);
    FakeSocket.all[1].open();
    const after = FakeSocket.all[1].sent.filter((d) => d instanceof Uint8Array);
    expect(after).toEqual([]);
    expect(FakeSocket.all[1].url).toContain('resumed=true');
  });

  it('observers cannot type', () => {
    const s = make();
    FakeSocket.all[0].open('observe');
    expect(s.input('x')).toBe(false);
    expect(FakeSocket.all[0].sent).toEqual([]);
  });

  it('a revoked session or an exit does not reconnect', () => {
    make();
    FakeSocket.all[0].open();
    FakeSocket.all[0].drop(4401);
    vi.advanceTimersByTime(60000);
    expect(FakeSocket.all.length).toBe(1);
    make();
    FakeSocket.all[1].open();
    FakeSocket.all[1].drop(4000);
    vi.advanceTimersByTime(60000);
    expect(FakeSocket.all.length).toBe(2);
  });
});
