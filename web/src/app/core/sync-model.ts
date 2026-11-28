import { Device, HubInfo, HubMsg, InboxItem, LeaseView, Machine, MachineSync, PairingState, PrefsState, Snapshot, SyncEvent, TerminalView, Topic, WorkspaceSummary } from './wire';

/**
 * The client's copy of the Hub state for rea-sync.v1, as plain data (no Angular, no socket):
 * a snapshot replaces everything; an event applies only when it is exactly the next one
 * (`seq == last + 1`, same epoch); an event at or below the last seq is dropped (a duplicate);
 * a gap, another epoch or a newer heartbeat asks for a resync (rea-protocol `cursor_step`: the
 * web subscribes to every topic, so the Hub's seq has no holes on this socket).
 */
export type Step = 'applied' | 'dropped' | 'resync' | 'snapshot' | 'heartbeat' | 'resync-requested';

export class SyncModel {
  epoch: string | null = null;
  seq = 0;
  /** server_time_ms - local time at the snapshot. */
  clockOffset = 0;
  hub: HubInfo | null = null;
  machines = new Map<string, Machine>();
  devices = new Map<string, Device>();
  workspaces = new Map<string, WorkspaceSummary>();
  terminals = new Map<string, TerminalView>();
  leases = new Map<string, LeaseView>();
  inbox = new Map<string, InboxItem>();
  prefs: PrefsState = { values: {}, revs: {} };
  pairing: PairingState = { window: null, requests: [] };
  /** Per-machine sync health, and `hub_core_online` (the snapshot's free-form `sync`). */
  sync = new Map<string, unknown>();
  /** Topics changed by the last step (for the signals). */
  changed = new Set<Topic | 'hub'>();

  get synced(): boolean {
    return this.epoch !== null;
  }

  clear() {
    this.epoch = null;
    this.seq = 0;
    this.hub = null;
    for (const m of [this.machines, this.devices, this.workspaces, this.terminals, this.leases, this.inbox, this.sync]) m.clear();
    this.prefs = { values: {}, revs: {} };
    this.pairing = { window: null, requests: [] };
  }

  /** One message from the Hub. */
  step(m: HubMsg, now = Date.now()): Step {
    this.changed.clear();
    switch (m.type) {
      case 'snapshot':
        this.applySnapshot(m, now);
        return 'snapshot';
      case 'event':
        return this.applyEvent(m);
      case 'resync':
        // The Hub sends a fresh snapshot next; until then nothing more applies.
        this.epoch = null;
        return 'resync-requested';
      case 'heartbeat':
        if (this.epoch === null) return 'heartbeat';
        if (m.epoch !== this.epoch || m.seq > this.seq) return 'resync';
        return 'heartbeat';
      default:
        return 'dropped';
    }
  }

  applySnapshot(s: Snapshot, now = Date.now()) {
    this.epoch = s.epoch;
    this.seq = s.seq;
    this.clockOffset = s.server_time_ms - now;
    this.hub = s.hub ?? null;
    const fill = <T>(map: Map<string, T>, items: T[] | undefined, key: (t: T) => string) => {
      map.clear();
      for (const i of items ?? []) map.set(key(i), i);
    };
    fill(this.machines, s.machines, (m) => m.machine_id);
    fill(this.devices, s.devices, (d) => d.device_id);
    this.workspaces.clear();
    for (const [k, v] of Object.entries(s.workspaces ?? {})) this.workspaces.set(k, v);
    fill(this.terminals, s.terminals, (t) => t.ref);
    fill(this.leases, s.leases, (l) => l.ref);
    fill(this.inbox, s.inbox, (i) => i.id);
    this.prefs = s.prefs ?? { values: {}, revs: {} };
    this.pairing = normalizePairing(s.pairing);
    this.sync.clear();
    for (const [k, v] of Object.entries(s.sync ?? {})) this.sync.set(k, v);
    for (const t of ['machines', 'devices', 'workspaces', 'terminals', 'leases', 'inbox', 'prefs', 'pairing', 'sync', 'hub'] as const) this.changed.add(t);
  }

  applyEvent(e: SyncEvent): Step {
    if (this.epoch === null) return 'dropped';
    if (e.epoch !== this.epoch) return 'resync';
    if (e.seq <= this.seq) return 'dropped';
    if (e.seq !== this.seq + 1) return 'resync';
    this.seq = e.seq;
    const del = e.op === 'delete';
    const v = e.value as any;
    switch (e.topic) {
      case 'machines':
        del ? this.machines.delete(e.key) : this.machines.set(e.key, v as Machine);
        break;
      case 'devices':
        del ? this.devices.delete(e.key) : this.devices.set(e.key, v as Device);
        break;
      case 'workspaces':
        del ? this.workspaces.delete(e.key) : this.workspaces.set(e.key, v as WorkspaceSummary);
        break;
      case 'terminals':
        del ? this.terminals.delete(e.key) : this.terminals.set(e.key, v as TerminalView);
        break;
      case 'leases':
        del ? this.leases.delete(e.key) : this.leases.set(e.key, v as LeaseView);
        if (!del) this.patchTerminalLease(e.key, v as LeaseView);
        break;
      case 'inbox':
        del ? this.inbox.delete(e.key) : this.inbox.set(e.key, v as InboxItem);
        break;
      case 'prefs':
        if (del) {
          // New objects: the prefs signal compares by reference, so an in-place delete would not show.
          const { [e.key]: _v, ...values } = this.prefs.values;
          const { [e.key]: _r, ...revs } = this.prefs.revs;
          this.prefs = { values, revs };
        } else if ((e.rev ?? 0) >= (this.prefs.revs[e.key] ?? 0)) {
          // S12: the event's value is the preference itself (null: not set) and `rev` its rev. An
          // older rev than the one shown is never taken (S12 review: defence in depth; the Hub
          // publishes in commit order).
          this.prefs = { values: { ...this.prefs.values, [e.key]: v ?? null }, revs: { ...this.prefs.revs, [e.key]: e.rev ?? 0 } };
        }
        break;
      case 'pairing':
        this.pairing = del ? { window: null, requests: [] } : normalizePairing(v);
        break;
      case 'sync':
        if (e.key === 'hub' && v && typeof v === 'object' && 'hub_id' in v) {
          this.hub = v as HubInfo;
          this.changed.add('hub');
        } else del ? this.sync.delete(e.key) : this.sync.set(e.key, v);
        break;
    }
    this.changed.add(e.topic);
    return 'applied';
  }

  /** A lease event also changes the lease shown with that terminal. */
  private patchTerminalLease(ref: string, l: LeaseView) {
    const t = this.terminals.get(ref);
    if (t) {
      this.terminals.set(ref, { ...t, lease: { holder: l.holder, epoch: l.epoch, enforced: l.enforced } });
      this.changed.add('terminals');
    }
  }

  machineSync(machineId: string): MachineSync | null {
    const v = this.sync.get(machineId);
    return v && typeof v === 'object' ? (v as MachineSync) : null;
  }
}

function normalizePairing(p: any): PairingState {
  return { window: p?.window ?? null, requests: Array.isArray(p?.requests) ? p.requests : [] };
}
