import { Injectable, NgZone, computed, inject, signal } from '@angular/core';
import { Api } from './api';
import { SyncModel } from './sync-model';
import { Device, HubInfo, HubMsg, InboxItem, LeaseView, Machine, MachineSync, PairingState, PrefsState, TOPICS, TerminalView, WorkspaceSummary } from './wire';

export type SyncState = 'connecting' | 'synchronizing' | 'up_to_date' | 'offline' | 'auth_required';

/** Reconnect delays: 0.5 s doubling to 30 s, ±20 %. 40 s without any message is a dead socket
 *  (the Hub sends a heartbeat every 15 s). */
export const BACKOFF_MIN_MS = 500;
export const BACKOFF_MAX_MS = 30_000;
export const SILENCE_MS = 40_000;

export function backoff(attempt: number, random = Math.random()): number {
  const base = Math.min(BACKOFF_MAX_MS, BACKOFF_MIN_MS * 2 ** attempt);
  return Math.round(base * (0.8 + 0.4 * random));
}

const MACHINE_ORDER: Record<string, number> = { 'hub-core': 0, connector: 1, 'hub-ssh': 2, none: 3 };

/**
 * rea-sync.v1 over `GET /api/v2/events` (contract client_sync_api REALTIME): one socket for the
 * whole app. Keeps `{epoch, seq}`, applies the snapshot, drops events at or below the last seq,
 * resyncs on a gap or another epoch, reconnects with `since` (0.5 s → 30 s backoff) and treats
 * 40 s of silence as a dead socket. Learns the clock offset for `issued_at`. Memory only: a
 * sign-out reloads the page, which drops all of it.
 */
@Injectable({ providedIn: 'root' })
export class SyncService {
  private api = inject(Api);
  private zone = inject(NgZone);
  readonly model = new SyncModel();

  readonly state = signal<SyncState>('connecting');
  readonly hub = signal<HubInfo | null>(null);
  readonly machines = signal<Machine[]>([]);
  readonly devices = signal<Device[]>([]);
  readonly workspaces = signal<Record<string, WorkspaceSummary>>({});
  readonly terminals = signal<TerminalView[]>([]);
  readonly leases = signal<Record<string, LeaseView>>({});
  readonly inbox = signal<InboxItem[]>([]);
  readonly prefs = signal<PrefsState>({ values: {}, revs: {} });
  readonly pairing = signal<PairingState>({ window: null, requests: [] });
  readonly syncInfo = signal<Record<string, unknown>>({});
  /** Local time of the last message (any kind). */
  readonly lastMessageAt = signal(0);
  /** The last close code (for diagnostics). */
  readonly lastClose = signal<number | null>(null);

  readonly hubCoreOnline = computed(() => this.syncInfo()['hub_core_online'] !== false);
  readonly machineById = computed(() => new Map(this.machines().map((m) => [m.machine_id, m])));
  readonly machineByCore = computed(() => new Map(this.machines().filter((m) => m.core_id).map((m) => [m.core_id!, m])));
  readonly terminalByRef = computed(() => new Map(this.terminals().map((t) => [t.ref, t])));

  private ws?: WebSocket;
  private started = false;
  private stopped = false;
  private attempts = 0;
  private retryTimer?: ReturnType<typeof setTimeout>;
  private watchdog?: ReturnType<typeof setInterval>;
  private minDelay = 0;

  machineSync(id: string): MachineSync | null {
    const v = this.syncInfo()[id];
    return v && typeof v === 'object' ? (v as MachineSync) : null;
  }

  /** Opens the socket once (idempotent). */
  start() {
    if (this.started) return;
    this.started = true;
    this.stopped = false;
    this.zone.runOutsideAngular(() => {
      this.open();
      this.watchdog = setInterval(() => this.checkSilence(), 5000);
      try {
        addEventListener('online', this.wake);
        document.addEventListener('visibilitychange', this.wake);
      } catch {}
    });
  }

  /** Closes the socket and forgets everything (sign-out, tests). */
  stop() {
    this.stopped = true;
    this.started = false;
    clearTimeout(this.retryTimer);
    clearInterval(this.watchdog);
    try {
      removeEventListener('online', this.wake);
      document.removeEventListener('visibilitychange', this.wake);
    } catch {}
    this.detach(1000);
    this.model.clear();
    this.publishAll();
  }

  /** Back from the background or the network: reconnect now instead of waiting. */
  private wake = () => {
    if (this.stopped || this.state() !== 'offline') return;
    if (typeof document !== 'undefined' && document.visibilityState === 'hidden') return;
    clearTimeout(this.retryTimer);
    this.open();
  };

  /** Forgets the current socket and closes it: its handlers are cleared first, so a socket that
   *  is still connecting can never subscribe later or hold one of the session's sync sockets. */
  private detach(code: number) {
    const old = this.ws;
    this.ws = undefined;
    if (!old) return;
    old.onopen = old.onmessage = old.onclose = null;
    try {
      old.close(code);
    } catch {}
  }

  private open() {
    clearTimeout(this.retryTimer);
    // One socket at a time: a wake-up while a retry is still connecting replaces it.
    this.detach(1000);
    const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
    let ws: WebSocket;
    try {
      ws = new WebSocket(`${proto}//${location.host}/api/v2/events`, ['rea-sync.v1']);
    } catch {
      this.scheduleRetry();
      return;
    }
    this.ws = ws;
    this.lastMessageAt.set(Date.now());
    // 'connecting' until the first open; a reconnect stays 'offline' until the socket opens.
    ws.onopen = () => {
      if (this.ws !== ws) return;
      const since = this.model.synced ? { epoch: this.model.epoch, seq: this.model.seq } : null;
      ws.send(JSON.stringify({ type: 'subscribe', since, topics: TOPICS }));
      // The Hub answers a ping with a heartbeat after the replay: then this client is current.
      ws.send(JSON.stringify({ type: 'ping' }));
      this.set('synchronizing');
    };
    ws.onmessage = (e) => {
      if (this.ws !== ws || typeof e.data !== 'string') return;
      this.lastMessageAt.set(Date.now());
      let m: HubMsg;
      try {
        m = JSON.parse(e.data);
      } catch {
        return;
      }
      this.handle(m, ws);
    };
    ws.onclose = (e) => {
      if (this.ws !== ws) return;
      this.ws = undefined;
      this.lastClose.set(e.code);
      if (this.stopped) return;
      if (e.code === 4401 || e.code === 4403) {
        // The session ended (or this browser is not allowed): sign in again; no retry.
        this.set('auth_required');
        if (e.code === 4401) this.api.me.set(null);
        return;
      }
      this.minDelay = e.code === 4429 ? 5000 : 0;
      this.set('offline');
      this.scheduleRetry();
    };
  }

  private handle(m: HubMsg, ws: WebSocket) {
    const step = this.model.step(m);
    switch (step) {
      case 'snapshot':
        this.api.clockOffset = this.model.clockOffset;
        this.attempts = 0;
        this.publish();
        this.set('up_to_date');
        break;
      case 'applied':
        this.publish();
        break;
      case 'resync':
        // A gap, another epoch or a heartbeat ahead of us: ask for a snapshot.
        this.model.epoch = null;
        this.set('synchronizing');
        ws.send(JSON.stringify({ type: 'subscribe', since: null, topics: TOPICS }));
        break;
      case 'resync-requested':
        this.set('synchronizing');
        break;
      case 'heartbeat':
        if (this.model.synced) {
          this.attempts = 0;
          this.set('up_to_date');
        }
        break;
    }
  }

  private scheduleRetry() {
    const delay = Math.max(this.minDelay, backoff(this.attempts++));
    this.retryTimer = setTimeout(() => !this.stopped && this.open(), delay);
  }

  private checkSilence() {
    if (!this.ws || this.stopped) return;
    if (Date.now() - this.lastMessageAt() > SILENCE_MS) {
      // Dead: no heartbeat for 40 s. Reconnect with `since`.
      this.detach(4000);
      this.set('offline');
      this.scheduleRetry();
    }
  }

  private set(s: SyncState) {
    if (this.state() !== s) this.zone.run(() => this.state.set(s));
  }

  private publish() {
    const c = this.model.changed;
    this.zone.run(() => {
      if (c.has('hub')) this.hub.set(this.model.hub);
      if (c.has('machines'))
        this.machines.set(
          [...this.model.machines.values()].sort(
            (a, b) => (MACHINE_ORDER[a.route] ?? 9) - (MACHINE_ORDER[b.route] ?? 9) || a.display_name.localeCompare(b.display_name),
          ),
        );
      if (c.has('devices')) this.devices.set([...this.model.devices.values()].sort((a, b) => a.name.localeCompare(b.name)));
      if (c.has('workspaces')) this.workspaces.set(Object.fromEntries(this.model.workspaces));
      if (c.has('terminals')) this.terminals.set([...this.model.terminals.values()]);
      if (c.has('leases')) this.leases.set(Object.fromEntries(this.model.leases));
      if (c.has('inbox')) this.inbox.set([...this.model.inbox.values()].sort((a, b) => b.since - a.since));
      if (c.has('prefs')) this.prefs.set(this.model.prefs);
      if (c.has('pairing')) this.pairing.set(this.model.pairing);
      if (c.has('sync')) this.syncInfo.set(Object.fromEntries(this.model.sync));
    });
  }

  private publishAll() {
    for (const t of [...TOPICS, 'hub' as const]) this.model.changed.add(t);
    this.publish();
  }
}
