import { describe, expect, it } from 'vitest';
// The rea-protocol crate's own fixtures: the web reads the same wire shapes the Hub writes.
import snapshotFx from '../../../../protocol/rea-protocol/fixtures/sync/h2c-snapshot.json';
import eventFx from '../../../../protocol/rea-protocol/fixtures/sync/h2c-event.json';
import heartbeatFx from '../../../../protocol/rea-protocol/fixtures/sync/h2c-heartbeat.json';
import resyncFx from '../../../../protocol/rea-protocol/fixtures/sync/h2c-resync.json';
import { SyncModel } from './sync-model';
import { backoff, BACKOFF_MAX_MS, BACKOFF_MIN_MS } from './sync';
import { Snapshot, SyncEvent } from './wire';

const snap = () => structuredClone(snapshotFx) as unknown as Snapshot;
const ev = (over: Partial<SyncEvent> = {}) => ({ ...(structuredClone(eventFx) as unknown as SyncEvent), ...over });
const MACHINE = 'mc_01hzx4p0a8m3k6r9t2w5y7z1c6';
const REF = '0f1e2d3c4b5a69788796a5b4c3d2e1f0/t1';

describe('SyncModel (rea-sync.v1)', () => {
  it('a snapshot replaces everything and learns the clock offset', () => {
    const m = new SyncModel();
    expect(m.step(snap(), 1764000000000)).toBe('snapshot');
    expect(m.epoch).toBe('e8b1c2d3');
    expect(m.seq).toBe(41);
    expect(m.clockOffset).toBe(500);
    expect(m.machines.get(MACHINE)?.display_name).toBe('Desk');
    expect(m.terminals.get(REF)?.status?.state).toBe('blocked');
    expect(m.inbox.size).toBe(1);
    expect(m.machineSync(MACHINE)?.rtt_ms).toBe(30);
    // A second snapshot (resync) drops what the first one had.
    const s2 = snap();
    s2.terminals = [];
    s2.seq = 90;
    m.step(s2);
    expect(m.terminals.size).toBe(0);
    expect(m.seq).toBe(90);
  });

  it('applies exactly the next event and drops duplicates (seq at or below the last)', () => {
    const m = new SyncModel();
    m.step(snap());
    expect(m.step(ev())).toBe('applied');
    expect(m.workspaces.get(MACHINE)?.version).toBe(8);
    expect(m.seq).toBe(42);
    // The same event again (a reconnect replay overlap) changes nothing.
    expect(m.step(ev({ value: { ...(eventFx.value as object), version: 99 } }))).toBe('dropped');
    expect(m.workspaces.get(MACHINE)?.version).toBe(8);
    expect(m.step(ev({ seq: 30 }))).toBe('dropped');
  });

  it('a gap asks for a resync instead of applying', () => {
    const m = new SyncModel();
    m.step(snap());
    expect(m.step(ev({ seq: 43 }))).toBe('resync');
    expect(m.seq).toBe(41);
    expect(m.workspaces.get(MACHINE)?.version).toBe(7);
  });

  it('another epoch (a Hub restart) asks for a resync', () => {
    const m = new SyncModel();
    m.step(snap());
    expect(m.step(ev({ epoch: 'ffff0000' }))).toBe('resync');
    expect(m.step({ type: 'heartbeat', epoch: 'ffff0000', seq: 1 })).toBe('resync');
  });

  it('a heartbeat ahead of us means events were missed', () => {
    const m = new SyncModel();
    m.step(snap());
    expect(m.step({ ...(heartbeatFx as any), seq: 41 })).toBe('heartbeat');
    expect(m.step(heartbeatFx as any)).toBe('resync');
  });

  it('resync from the Hub (gap, epoch, overflow) stops applying until the next snapshot', () => {
    for (const reason of ['gap', 'epoch', 'overflow', 'schema'] as const) {
      const m = new SyncModel();
      m.step(snap());
      expect(m.step({ ...(resyncFx as any), reason })).toBe('resync-requested');
      expect(m.synced).toBe(false);
      expect(m.step(ev())).toBe('dropped');
      m.step(snap());
      expect(m.step(ev())).toBe('applied');
    }
  });

  it('deletes, lease events patch the terminal, pairing and prefs', () => {
    const m = new SyncModel();
    m.step(snap());
    m.step({ type: 'event', epoch: 'e8b1c2d3', seq: 42, ts: 1, topic: 'leases', op: 'upsert', key: REF, value: { ref: REF, holder: null, epoch: null, enforced: true } });
    expect(m.terminals.get(REF)?.lease.holder).toBeNull();
    m.step({ type: 'event', epoch: 'e8b1c2d3', seq: 43, ts: 1, topic: 'inbox', op: 'delete', key: 'ib00000000000000000000000000000000' });
    expect(m.inbox.size).toBe(0);
    m.step({ type: 'event', epoch: 'e8b1c2d3', seq: 44, ts: 1, topic: 'pairing', op: 'upsert', key: 'pairing', value: { window: { window_id: 'pw_x', expires_at: 5 }, requests: [] } });
    expect(m.pairing.window?.window_id).toBe('pw_x');
    // S12: the value is the preference itself (an object such as colors stays an object), rev is the event's.
    m.step({ type: 'event', epoch: 'e8b1c2d3', seq: 45, ts: 1, topic: 'prefs', op: 'upsert', key: 'theme', rev: 4, value: 'graphite' });
    expect(m.prefs.values['theme']).toBe('graphite');
    expect(m.prefs.revs['theme']).toBe(4);
    m.step({ type: 'event', epoch: 'e8b1c2d3', seq: 46, ts: 1, topic: 'prefs', op: 'upsert', key: 'colors', rev: 2, value: { value: '#000000', accent: '#ff8800' } });
    expect(m.prefs.values['colors']).toEqual({ value: '#000000', accent: '#ff8800' });
    m.step({ type: 'event', epoch: 'e8b1c2d3', seq: 47, ts: 1, topic: 'prefs', op: 'upsert', key: 'theme', rev: 5, value: null });
    expect(m.prefs.values['theme']).toBeNull();
    expect(m.prefs.revs['theme']).toBe(5);
    // An older rev arriving later is never shown over a newer one (S12 review).
    m.step({ type: 'event', epoch: 'e8b1c2d3', seq: 48, ts: 1, topic: 'prefs', op: 'upsert', key: 'theme', rev: 4, value: 'graphite' });
    expect([m.prefs.values['theme'], m.prefs.revs['theme']]).toEqual([null, 5]);
    m.step({ type: 'event', epoch: 'e8b1c2d3', seq: 49, ts: 1, topic: 'prefs', op: 'upsert', key: 'theme', rev: 6, value: 'ink' });
    expect([m.prefs.values['theme'], m.prefs.revs['theme']]).toEqual(['ink', 6]);
    m.step({ type: 'event', epoch: 'e8b1c2d3', seq: 50, ts: 1, topic: 'terminals', op: 'delete', key: REF });
    expect(m.terminals.size).toBe(0);
    expect(m.changed.has('terminals')).toBe(true);
  });

  it('clear() forgets everything (sign-out)', () => {
    const m = new SyncModel();
    m.step(snap());
    m.clear();
    expect(m.synced).toBe(false);
    expect(m.machines.size + m.terminals.size + m.inbox.size + m.devices.size).toBe(0);
  });

  it('reconnect backoff goes from 0.5 s to 30 s with jitter', () => {
    expect(backoff(0, 0.5)).toBe(BACKOFF_MIN_MS);
    expect(backoff(1, 0.5)).toBe(1000);
    expect(backoff(20, 0.5)).toBe(BACKOFF_MAX_MS);
    expect(backoff(20, 1)).toBeLessThanOrEqual(BACKOFF_MAX_MS * 1.2);
    expect(backoff(0, 0)).toBe(BACKOFF_MIN_MS * 0.8);
  });
});
