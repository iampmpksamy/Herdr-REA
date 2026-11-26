import { TestBed } from '@angular/core/testing';
import { beforeEach, describe, expect, it, vi } from 'vitest';
import { Api } from './api';
import { SyncService } from './sync';
import { WorkspaceSummary } from './wire';
import { CATCH_UP_READS, WorkspaceStore } from './workspace-store';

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
