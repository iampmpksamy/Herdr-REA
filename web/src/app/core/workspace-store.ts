import { Injectable, computed, effect, inject, signal, untracked } from '@angular/core';
import { Api, ApiError } from './api';
import { basename, displayText } from './display';
import { clientId, newOpId } from './ids';
import { SyncService } from './sync';
import { AgentState, agentState, terminalLabel, worstState } from './terms';
import { DecodedDoc, DocSpace, DocTab, decodeDoc } from './workspace-doc';
import { Machine, Place, StartedTerminal, TerminalView, WorkspaceEdit } from './wire';

/** A machine's layout as this browser last read it (`GET /machines/{id}/workspace`). */
export interface MachineDoc {
  machineId: string;
  coreId: string | null;
  version: number;
  etag: string | null;
  /** The Hub's verdict (validation, machine online, capability layout_edit). */
  editable: boolean;
  readOnlyReason: string | null;
  stale: boolean;
  source: 'live' | 'cache' | null;
  decoded: DecodedDoc;
  /** Why there is no layout (offline, not shared yet, an error). */
  error: string | null;
  unavailable: boolean;
  loading: boolean;
}

export interface TabVM {
  id: string;
  name: string;
  doc: DocTab;
  state: AgentState;
  terminals: string[];
}

export interface SpaceVM {
  machineId: string;
  id: string;
  name: string;
  folder: string;
  tile: string;
  initial: string;
  tabs: TabVM[];
  state: AgentState;
  terminals: string[];
  lastActive: number;
}

export interface MachineVM {
  machine: Machine;
  doc: MachineDoc | null;
  spaces: SpaceVM[];
  /** Live terminals in no pane of this machine's layout. */
  unplaced: TerminalView[];
  terminals: TerminalView[];
  editable: boolean;
}

/** Extra reads after one that ended behind the Hub's summary (a burst of quick edits). */
export const CATCH_UP_READS = 3;

/** A terminal this browser saw appear less than this long ago is not listed as Unplaced yet. The
 *  Hub announces a new terminal before the layout that places it can be read, so a split made in
 *  another browser (or on a desktop) used to flash an "Unplaced" row (123-267 ms in 100 measured
 *  Firefox rounds), and at page load every terminal did until the layout arrived. On a list scrolled to its end that row moved
 *  the rows under the pointer: a press on one space and the release on the next went to no link
 *  (S19 performance run; the CI Firefox wait at m08-sync.spec.ts:72). A terminal that really stays
 *  unplaced is listed once this has passed; one that was placed before is listed at once when it
 *  leaves its pane. */
export const UNPLACED_GRACE_MS = 1500;

const TILES = ['#4f7ee8', '#8b5cf6', '#e07a3f', '#13a89e'];
const NAMED: Record<string, string> = { blue: '#4f7ee8', violet: '#8b5cf6', purple: '#8b5cf6', orange: '#e07a3f', teal: '#13a89e' };

/** The space tile colour: the space's own colour when it names one of the four, else by id. */
export function tileColor(id: string, color: string | null = null): string {
  if (color && NAMED[color.toLowerCase()]) return NAMED[color.toLowerCase()];
  let h = 0;
  for (const c of id) h = (h * 31 + c.charCodeAt(0)) >>> 0;
  return TILES[h % TILES.length];
}

/** Space and tab names as the desktop shows them: the name, else the folder or a number. */
export function spaceName(s: DocSpace, index: number): string {
  return displayText(s.name, 64) || displayText(basename(s.folder), 64) || `Space ${index + 1}`;
}

export function tabName(t: DocTab, index: number, first?: TerminalView): string {
  return displayText(t.name, 64) || (first ? terminalLabel(first) : '') || `Tab ${index + 1}`;
}

/** One workspace op's result, or why it was not done (the caller shows `errorText`). */
export interface OpResult {
  applied_version: number;
  results: { edit_index: number; outcome: 'applied' | 'noop' }[];
}

export interface StartRequest {
  kind: 'shell' | 'agent';
  agent_id?: string;
  task?: string;
  cwd?: string;
  name?: string;
  cols?: number;
  rows?: number;
  place: Place;
}

/**
 * Workspaces of every machine (contract web_changes core/workspace-store.ts):
 * - on a `workspaces` version event the machine's `herdr-app` is fetched again (ETag), decoded
 *   tolerantly and grouped by document ids (never by the `where` label text);
 * - terminals in no pane are 'Unplaced';
 * - edits and starts are intents with an `op_id` and `issued_at`; a refused one throws an
 *   ApiError (409/422/423/503 …) and the current layout is read again, so a dialog can keep what
 *   the person typed and show why.
 */
@Injectable({ providedIn: 'root' })
export class WorkspaceStore {
  private api = inject(Api);
  private sync = inject(SyncService);
  readonly docs = signal<Record<string, MachineDoc>>({});
  private inflight = new Map<string, Promise<void>>();
  /** The summary state (editable, stale) each machine was last read for. */
  private readFor = new Map<string, string>();
  /** When this browser first saw each live terminal (by ref), for {@link UNPLACED_GRACE_MS}. */
  private firstSeen = new Map<string, number>();
  /** The clock `tree` compares against; moved forward when a grace period ends. */
  private readonly graceClock = signal(Date.now());
  private graceTimer: ReturnType<typeof setTimeout> | null = null;

  constructor() {
    // First sightings of live terminals, and a wake-up when the earliest grace period ends.
    effect(() => {
      const live = this.sync.terminals().filter((t) => t.state === 'live');
      untracked(() => this.noteSeen(live.map((t) => t.ref), Date.now()));
    });
    // A workspace summary with a version this browser has not read, or whose editable/stale
    // state changed at the same version (the desktop turned layout edits off, the Hub fell back
    // to its cache): read it.
    effect(() => {
      const summaries = this.sync.workspaces();
      const machines = this.sync.machines();
      untracked(() => {
        for (const m of machines) {
          const s = summaries[m.machine_id];
          const d = this.docs()[m.machine_id];
          if (!s || d?.loading) continue;
          const stateChanged = !!d && this.readFor.get(m.machine_id) !== summaryState(s) && (s.editable !== d.editable || s.stale !== d.stale);
          if (!d || d.version !== s.version || d.coreId !== s.core_id || stateChanged) this.refresh(m.machine_id);
        }
      });
    });
  }

  /** Reads a machine's layout now (deduplicated; If-None-Match with the last ETag). A version
   *  event that arrives while a read is running (the effect skips a loading machine) is caught
   *  up when that read ends: the read repeats while the Hub's summary is ahead of what it
   *  answered, at most {@link CATCH_UP_READS} more times. */
  refresh(machineId: string): Promise<void> {
    const running = this.inflight.get(machineId);
    if (running) return running;
    const p = (async () => {
      await this.fetch(machineId);
      for (let i = 0; i < CATCH_UP_READS && this.behind(machineId); i++) await this.fetch(machineId);
    })().finally(() => this.inflight.delete(machineId));
    this.inflight.set(machineId, p);
    return p;
  }

  /** The Hub's summary names a newer version (or another core) than the layout read last. A read
   *  that failed is not repeated here: the next event retries it. */
  private behind(machineId: string): boolean {
    const s = this.sync.workspaces()[machineId];
    const d = this.docs()[machineId];
    if (!s || !d || d.error) return false;
    return d.coreId !== s.core_id || s.version > d.version;
  }

  private patch(machineId: string, d: Partial<MachineDoc>) {
    this.docs.update((all) => {
      const old = all[machineId] ?? emptyDoc(machineId);
      return { ...all, [machineId]: { ...old, ...d } };
    });
  }

  private async fetch(machineId: string) {
    const old = this.docs()[machineId];
    const s = this.sync.workspaces()[machineId];
    if (s) this.readFor.set(machineId, summaryState(s));
    this.patch(machineId, { loading: true });
    try {
      const r = await this.api.v2raw<any>('GET', `/machines/${encodeURIComponent(machineId)}/workspace`, undefined, { etag: old?.etag ?? undefined });
      if (r.status === 304 && old) {
        this.patch(machineId, { loading: false });
        return;
      }
      const w = r.body ?? {};
      this.patch(machineId, {
        coreId: w.core_id ?? null,
        version: Number(w.version ?? 0),
        etag: r.etag,
        editable: !!w.editable,
        readOnlyReason: w.read_only_reason ?? null,
        stale: !!w.stale,
        source: w.source ?? null,
        decoded: decodeDoc(w.value ?? null),
        error: null,
        unavailable: false,
        loading: false,
      });
    } catch (e) {
      const err = e as ApiError;
      this.patch(machineId, {
        loading: false,
        unavailable: err.unavailable,
        error: err.unavailable ? 'This machine does not share its layout with the Hub yet.' : err.code === 'machine_offline' ? 'The machine is offline: its layout cannot be read now.' : err.message,
        // The Hub's last summary still says which version exists; keep it so the next event retries.
        version: -1,
      });
    }
  }

  /** Records first sightings (refs no longer live are forgotten) and arms the grace wake-up. */
  noteSeen(refs: string[], now: number) {
    const live = new Set(refs);
    for (const r of this.firstSeen.keys()) if (!live.has(r)) this.firstSeen.delete(r);
    for (const r of refs) if (!this.firstSeen.has(r)) this.firstSeen.set(r, now);
    const pending = [...this.firstSeen.values()].map((t) => t + UNPLACED_GRACE_MS).filter((t) => t > this.graceClock());
    if (this.graceTimer) clearTimeout(this.graceTimer);
    this.graceTimer = null;
    if (pending.length) {
      const at = Math.min(...pending);
      this.graceTimer = setTimeout(() => {
        this.graceTimer = null;
        this.graceClock.set(Math.max(this.graceClock(), at, Date.now()));
        this.noteSeen([...this.firstSeen.keys()], Date.now());
      }, Math.max(0, at - Date.now()));
    }
  }

  /** Unplaced for the lists: not in the layout, and seen for at least {@link UNPLACED_GRACE_MS}. */
  private settled(ref: string, clock: number): boolean {
    const seen = this.firstSeen.get(ref);
    return seen !== undefined && clock - seen >= UNPLACED_GRACE_MS;
  }

  /** Every machine with its spaces (document order), unplaced terminals and states. */
  readonly tree = computed<MachineVM[]>(() => {
    const clock = this.graceClock();
    const docs = this.docs();
    const byMachine = new Map<string, TerminalView[]>();
    for (const t of this.sync.terminals()) {
      if (t.state !== 'live') continue;
      const l = byMachine.get(t.machine_id) ?? [];
      l.push(t);
      byMachine.set(t.machine_id, l);
    }
    return this.sync.machines().map((machine) => {
      const doc = docs[machine.machine_id] ?? null;
      const terminals = byMachine.get(machine.machine_id) ?? [];
      const byAddress = new Map(terminals.map((t) => [t.address, t]));
      const spaces = (doc?.decoded.spaces ?? []).map((s, si): SpaceVM => {
        const tabs = s.tabs.map((t, ti): TabVM => {
          const live = t.terminals.map((a) => byAddress.get(a)).filter((x): x is TerminalView => !!x);
          return { id: t.id, name: tabName(t, ti, live[0]), doc: t, state: worstState(live.map(agentState)), terminals: t.terminals };
        });
        const all = tabs.flatMap((t) => t.terminals);
        const live = all.map((a) => byAddress.get(a)).filter((x): x is TerminalView => !!x);
        const name = spaceName(s, si);
        return {
          machineId: machine.machine_id,
          id: s.id,
          name,
          folder: s.folder,
          tile: tileColor(s.id, s.color),
          initial: (Array.from(name)[0] ?? '?').toUpperCase(),
          tabs,
          state: worstState(live.map(agentState)),
          terminals: all,
          lastActive: Math.max(0, ...live.map((t) => t.status_ms ?? t.created_ms ?? 0)),
        };
      });
      const placed = doc?.decoded.terminals ?? new Set<string>();
      const unplaced = terminals.filter((t) => !placed.has(t.address) && this.settled(t.ref, clock));
      // The Hub's summary is the latest word on whether edits are allowed (it changes with the
      // desktop's policy without a new version).
      const summary = this.sync.workspaces()[machine.machine_id];
      const editable = !!doc && doc.editable && doc.decoded.understood && machine.state === 'online' && (summary?.editable ?? true);
      return { machine, doc, spaces, unplaced, terminals, editable };
    });
  });

  machine(id: string): MachineVM | null {
    return this.tree().find((m) => m.machine.machine_id === id) ?? null;
  }

  space(machineId: string, spaceId: string): SpaceVM | null {
    return this.machine(machineId)?.spaces.find((s) => s.id === spaceId) ?? null;
  }

  /** Where a terminal is placed: its space and tab (by document ids). */
  locate(coreId: string, address: string): { machineId: string; spaceId: string; tabId: string } | null {
    for (const m of this.tree()) {
      if (m.machine.core_id !== coreId) continue;
      for (const s of m.spaces) for (const t of s.tabs) if (t.terminals.includes(address)) return { machineId: m.machine.machine_id, spaceId: s.id, tabId: t.id };
    }
    return null;
  }

  // ---- ops -------------------------------------------------------------------------------------

  /** Applies edits to a machine's layout (all or nothing). Throws ApiError when refused; the
   *  layout is read again either way. */
  async edit(machineId: string, edits: WorkspaceEdit[], reason = 'Ending terminals from this device needs your password'): Promise<OpResult> {
    try {
      return await this.api.v2<OpResult>(
        'POST',
        `/machines/${encodeURIComponent(machineId)}/workspace/ops`,
        { op_id: newOpId(), issued_at: this.api.issuedAt(), base_version: null, edits },
        { reason },
      );
    } finally {
      this.refresh(machineId);
    }
  }

  /** Starts a terminal (shell or agent) and places it. A `202 {status:'unknown'}` (the Hub could
   *  not confirm it) is returned as `{unknown:true}`: it is never sent again automatically. */
  async start(machineId: string, req: StartRequest): Promise<StartedTerminal | { unknown: true; op_id: string }> {
    const op_id = newOpId();
    const body = { op_id, issued_at: this.api.issuedAt(), client_id: clientId(), cols: req.cols ?? 100, rows: req.rows ?? 30, ...stripEmpty(req) };
    try {
      const r = await this.api.v2raw<any>('POST', `/machines/${encodeURIComponent(machineId)}/terminals`, body);
      if (r.status === 202) return { unknown: true, op_id };
      return r.body as StartedTerminal;
    } finally {
      this.refresh(machineId);
    }
  }
}

function summaryState(s: { editable: boolean; stale: boolean }): string {
  return `${s.editable}:${s.stale}`;
}

function emptyDoc(machineId: string): MachineDoc {
  return {
    machineId,
    coreId: null,
    version: -1,
    etag: null,
    editable: false,
    readOnlyReason: null,
    stale: false,
    source: null,
    decoded: decodeDoc(null),
    error: null,
    unavailable: false,
    loading: false,
  };
}

function stripEmpty(r: StartRequest): Partial<StartRequest> {
  const out: any = { kind: r.kind, place: r.place };
  if (r.kind === 'agent' && r.agent_id) out.agent_id = r.agent_id;
  if (r.kind === 'agent' && r.task?.trim()) out.task = r.task;
  if (r.cwd?.trim()) out.cwd = r.cwd.trim();
  if (r.name?.trim()) out.name = r.name.trim();
  return out;
}
