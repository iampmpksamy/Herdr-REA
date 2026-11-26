import { TestBed } from '@angular/core/testing';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import snapshotFx from '../../../../protocol/rea-protocol/fixtures/sync/h2c-snapshot.json';
import eventFx from '../../../../protocol/rea-protocol/fixtures/sync/h2c-event.json';
import { Api } from './api';
import { SyncService } from './sync';

class FakeWs {
  static all: FakeWs[] = [];
  readyState = 0;
  sent: any[] = [];
  closed: number[] = [];
  onopen?: (() => void) | null;
  onmessage?: ((e: { data: unknown }) => void) | null;
  onclose?: ((e: { code: number }) => void) | null;
  constructor(
    public url: string,
    public protocols: string[],
  ) {
    FakeWs.all.push(this);
  }
  send(d: string) {
    this.sent.push(JSON.parse(d));
  }
  close(code?: number) {
    this.closed.push(code ?? 1005);
  }
  open() {
    this.readyState = 1;
    this.onopen?.();
  }
  msg(m: object) {
    this.onmessage?.({ data: JSON.stringify(m) });
  }
  drop(code: number) {
    this.readyState = 3;
    this.onclose?.({ code });
  }
}

/** SyncService over a fake socket (contract web_changes TESTS: SyncService). */
describe('SyncService', () => {
  let sync: SyncService;
  let api: Api;
  beforeEach(() => {
    FakeWs.all = [];
    vi.useFakeTimers();
    vi.stubGlobal('WebSocket', FakeWs);
    TestBed.configureTestingModule({});
    sync = TestBed.inject(SyncService);
    api = TestBed.inject(Api);
    api.me.set({ username: 'owner', csrf: 'x' });
  });
  afterEach(() => {
    sync.stop();
    vi.useRealTimers();
    vi.unstubAllGlobals();
  });

  it('subscribes to every topic, applies the snapshot and learns the clock offset', () => {
    sync.start();
    const ws = FakeWs.all[0];
    expect(new URL(ws.url).pathname).toBe('/api/v2/events');
    expect(ws.protocols).toEqual(['rea-sync.v1']);
    ws.open();
    expect(ws.sent[0]).toEqual({ type: 'subscribe', since: null, topics: ['machines', 'devices', 'workspaces', 'terminals', 'leases', 'inbox', 'prefs', 'pairing', 'sync'] });
    expect(sync.state()).toBe('synchronizing');
    vi.setSystemTime(1764000000000);
    ws.msg(snapshotFx);
    expect(sync.state()).toBe('up_to_date');
    expect(sync.machines().map((m) => m.display_name)).toEqual(['Desk']);
    expect(sync.inbox().length).toBe(1);
    expect(api.clockOffset).toBe(500);
    expect(api.issuedAt()).toBe(1764000000500);
  });

  it('reconnects with since after a drop (0.5 s backoff), and resyncs on a gap', () => {
    sync.start();
    FakeWs.all[0].open();
    FakeWs.all[0].msg(snapshotFx);
    FakeWs.all[0].msg(eventFx);
    FakeWs.all[0].drop(1006);
    expect(sync.state()).toBe('offline');
    vi.advanceTimersByTime(700);
    expect(FakeWs.all.length).toBe(2);
    FakeWs.all[1].open();
    expect(FakeWs.all[1].sent[0].since).toEqual({ epoch: 'e8b1c2d3', seq: 42 });
    // A gap: ask for a fresh snapshot on the same socket.
    FakeWs.all[1].msg({ ...eventFx, seq: 50 });
    expect(FakeWs.all[1].sent.at(-1)).toMatchObject({ type: 'subscribe', since: null });
    expect(sync.state()).toBe('synchronizing');
  });

  it('a revoked or ended session stops: auth_required, no reconnect', () => {
    sync.start();
    FakeWs.all[0].open();
    FakeWs.all[0].drop(4401);
    expect(sync.state()).toBe('auth_required');
    expect(api.me()).toBeNull();
    vi.advanceTimersByTime(60_000);
    expect(FakeWs.all.length).toBe(1);
  });

  it('40 s of silence is a dead socket; 4429 waits at least 5 s', () => {
    sync.start();
    FakeWs.all[0].open();
    FakeWs.all[0].msg(snapshotFx);
    vi.advanceTimersByTime(46_000);
    expect(sync.state()).toBe('offline');
    vi.advanceTimersByTime(1_000);
    expect(FakeWs.all.length).toBe(2);
    FakeWs.all[1].drop(4429);
    vi.advanceTimersByTime(4_000);
    expect(FakeWs.all.length).toBe(2);
    vi.advanceTimersByTime(2_000);
    expect(FakeWs.all.length).toBe(3);
  });

  it('a wake-up while a retry is still connecting closes that socket: one live socket (review S16 F1)', () => {
    sync.start();
    FakeWs.all[0].open();
    FakeWs.all[0].msg(snapshotFx);
    FakeWs.all[0].drop(1006);
    vi.advanceTimersByTime(700);
    expect(FakeWs.all.length).toBe(2);
    expect(sync.state()).toBe('offline');
    // The retry socket is still connecting when the network comes back.
    dispatchEvent(new Event('online'));
    expect(FakeWs.all.length).toBe(3);
    expect(FakeWs.all[1].closed).toEqual([1000]);
    // The replaced socket opening late neither subscribes nor counts.
    FakeWs.all[1].open();
    expect(FakeWs.all[1].sent).toEqual([]);
    FakeWs.all[2].open();
    expect(FakeWs.all[2].sent[0]).toMatchObject({ type: 'subscribe', since: { epoch: 'e8b1c2d3', seq: 41 } });
    // Live: neither dropped by the server nor closed by the client.
    expect(FakeWs.all.filter((w) => w.readyState !== 3 && w.closed.length === 0)).toEqual([FakeWs.all[2]]);
    // stop() closes the live one too.
    sync.stop();
    expect(FakeWs.all[2].closed).toEqual([1000]);
  });

  it('a prefs delete reaches the prefs signal (a new object)', () => {
    sync.start();
    FakeWs.all[0].open();
    FakeWs.all[0].msg(snapshotFx);
    const before = sync.prefs();
    expect(before.values['theme']).toBe('ink');
    FakeWs.all[0].msg({ type: 'event', epoch: 'e8b1c2d3', seq: 42, ts: 1, topic: 'prefs', op: 'delete', key: 'theme' });
    const after = sync.prefs();
    expect(after).not.toBe(before);
    expect('theme' in after.values).toBe(false);
    expect('theme' in after.revs).toBe(false);
    expect(after.values['favorites']).toEqual(before.values['favorites']);
  });

  it('stop() forgets everything (sign-out)', () => {
    sync.start();
    FakeWs.all[0].open();
    FakeWs.all[0].msg(snapshotFx);
    sync.stop();
    expect(sync.machines()).toEqual([]);
    expect(sync.terminals()).toEqual([]);
    expect(sync.model.synced).toBe(false);
  });
});
