import { TestBed } from '@angular/core/testing';
import { afterEach, beforeEach, describe, expect, it, vi } from 'vitest';
import basic from '../../../../protocol/rea-protocol/fixtures/herdr-app/desktop-basic.json';
import empty from '../../../../protocol/rea-protocol/fixtures/herdr-app/empty.json';
import { Api } from './api';
import { SyncService } from './sync';
import { Machine, TerminalView, WorkspaceSummary } from './wire';
import { CATCH_UP_READS, UNPLACED_GRACE_MS, WorkspaceStore } from './workspace-store';

const M = 'mc_01hzx4p0a8m3k6r9t2w5y7z1c6';
const CORE = '0f1e2d3c4b5a69788796a5b4c3d2e1f0';

const summary = (version: number): Record<string, WorkspaceSummary> => ({
  [M]: { machine_id: M, core_id: CORE, version, stale: false, editable: true } as WorkspaceSummary,
});
const answer = (version: number) => ({ status: 200, etag: `"v${version}"`, body: { core_id: CORE, version, editable: true, value: null } });

/** WorkspaceStore reads of `GET /machines/{id}/workspace` against the sync summary (review S16 F2). */
describe('WorkspaceStore', () => {
  let reads: ((v: unknown) => void)[];
  let store: WorkspaceStore;
  let sync: SyncService;

  beforeEach(() => {
    reads = [];
    const api = {
      v2raw: () => new Promise((resolve) => reads.push(resolve)),
      issuedAt: () => 0,
    };
    TestBed.configureTestingModule({ providers: [{ provide: Api, useValue: api }] });
    sync = TestBed.inject(SyncService);
    store = TestBed.inject(WorkspaceStore);
  });

  it('a version event during a pending read is read again once that read ends', async () => {
    sync.workspaces.set(summary(8));
    const done = store.refresh(M);
    expect(reads.length).toBe(1);
    // A rename lands while the read of v8 runs: the summary moves to v9.
    sync.workspaces.set(summary(9));
    reads[0](answer(8));
    await vi.waitFor(() => expect(reads.length).toBe(2));
    // The same machine asked again meanwhile joins the running read (no third request).
    void store.refresh(M);
    expect(reads.length).toBe(2);
    reads[1](answer(9));
    await done;
    expect(store.docs()[M].version).toBe(9);
    expect(store.docs()[M].loading).toBe(false);
    expect(reads.length).toBe(2);
  });

  it('no second read when the read answered the summary version (or a newer one)', async () => {
    sync.workspaces.set(summary(8));
    const done = store.refresh(M);
    reads[0](answer(9));
    await done;
    expect(store.docs()[M].version).toBe(9);
    expect(reads.length).toBe(1);
  });

  it('a summary that turns read-only at the same version is read again, once (review S8)', async () => {
    sync.machines.set([{ machine_id: M, core_id: CORE, state: 'online' } as Machine]);
    sync.workspaces.set(summary(5));
    TestBed.flushEffects();
    await vi.waitFor(() => expect(reads.length).toBe(1));
    reads[0](answer(5));
    await vi.waitFor(() => expect(store.docs()[M]?.loading).toBe(false));
    expect(store.docs()[M].editable).toBe(true);
    // policy.changed layout_edit:false on the desktop: same version, editable false.
    sync.workspaces.set({ [M]: { machine_id: M, core_id: CORE, version: 5, stale: false, editable: false } as WorkspaceSummary });
    TestBed.flushEffects();
    await vi.waitFor(() => expect(reads.length).toBe(2));
    reads[1]({ status: 200, etag: '"v5ro"', body: { core_id: CORE, version: 5, editable: false, read_only_reason: 'capability_disabled', value: null } });
    await vi.waitFor(() => expect(store.docs()[M].editable).toBe(false));
    expect(store.machine(M)?.editable).toBe(false);
    // Another summary event with the same state reads nothing more.
    sync.workspaces.set({ [M]: { machine_id: M, core_id: CORE, version: 5, stale: false, editable: false } as WorkspaceSummary });
    TestBed.flushEffects();
    await new Promise((r) => setTimeout(r, 20));
    expect(reads.length).toBe(2);
  });

  it('a Hub that keeps answering an older version is read at most CATCH_UP_READS more times', async () => {
    sync.workspaces.set(summary(12));
    const done = store.refresh(M);
    for (let i = 0; i <= CATCH_UP_READS; i++) {
      await vi.waitFor(() => expect(reads.length).toBe(i + 1));
      reads[i](answer(11));
    }
    await done;
    expect(reads.length).toBe(1 + CATCH_UP_READS);
    expect(store.docs()[M].version).toBe(11);
  });
});

/** S19 (performance run, the CI Firefox wait at m08-sync.spec.ts:72): a terminal that just appeared
 *  is not an "Unplaced" row until UNPLACED_GRACE_MS have passed, so a split made elsewhere no longer
 *  flashes a row (and moves the list under the pointer) while this browser reads the layout. */
describe('WorkspaceStore unplaced grace', () => {
  let reads: ((v: unknown) => void)[];
  let store: WorkspaceStore;
  let sync: SyncService;
  const term = (address: string): TerminalView => ({ ref: `${CORE}/${address}`, machine_id: M, core_id: CORE, address, state: 'live', labels: {} }) as unknown as TerminalView;
  const unplaced = () => (store.machine(M)?.unplaced ?? []).map((t) => t.address);
  const layout = async (value: unknown, version: number) => {
    sync.workspaces.set(summary(version));
    TestBed.flushEffects();
    await vi.waitFor(() => expect(reads.length).toBeGreaterThan(0));
    reads.splice(0).forEach((r) => r({ status: 200, etag: `"v${version}"`, body: { core_id: CORE, version, editable: true, value } }));
    await vi.waitFor(() => expect(store.docs()[M]?.version).toBe(version));
  };

  beforeEach(async () => {
    vi.useFakeTimers({ shouldAdvanceTime: true });
    reads = [];
    const api = { v2raw: () => new Promise((resolve) => reads.push(resolve)), issuedAt: () => 0 };
    TestBed.configureTestingModule({ providers: [{ provide: Api, useValue: api }] });
    sync = TestBed.inject(SyncService);
    store = TestBed.inject(WorkspaceStore);
    sync.machines.set([{ machine_id: M, core_id: CORE, state: 'online' } as Machine]);
    await layout(empty, 1);
  });
  afterEach(() => vi.useRealTimers());

  it('a new terminal the layout does not place is listed only once the grace period has passed', () => {
    sync.terminals.set([term('t1')]);
    TestBed.flushEffects();
    expect(unplaced()).toEqual([]);
    vi.advanceTimersByTime(UNPLACED_GRACE_MS - 100);
    expect(unplaced()).toEqual([]);
    vi.advanceTimersByTime(200);
    expect(unplaced()).toEqual(['t1']);
  });

  it('a terminal the layout places within the grace period is never listed (no row appears and goes)', async () => {
    sync.terminals.set([term('t1')]);
    TestBed.flushEffects();
    vi.advanceTimersByTime(200);
    await layout(basic, 2);
    vi.advanceTimersByTime(UNPLACED_GRACE_MS * 2);
    expect(unplaced()).toEqual([]);
    expect(store.machine(M)?.spaces[0].terminals).toEqual(['t1']);
  });

  it('a terminal that leaves its pane later is listed at once; one that ends and comes back new waits again', async () => {
    sync.terminals.set([term('t1')]);
    TestBed.flushEffects();
    await layout(basic, 2);
    vi.advanceTimersByTime(UNPLACED_GRACE_MS + 10);
    expect(unplaced()).toEqual([]);
    await layout(empty, 3);
    expect(unplaced()).toEqual(['t1']);
    sync.terminals.set([]);
    TestBed.flushEffects();
    sync.terminals.set([term('t1')]);
    TestBed.flushEffects();
    expect(unplaced()).toEqual([]);
    vi.advanceTimersByTime(UNPLACED_GRACE_MS + 10);
    expect(unplaced()).toEqual(['t1']);
  });
});
