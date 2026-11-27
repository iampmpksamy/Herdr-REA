import { TestBed } from '@angular/core/testing';
import { beforeEach, describe, expect, it } from 'vitest';
import { Api } from './api';
import { LeaseService, TAKEN_TTL_MS } from './lease';
import { SyncService } from './sync';
import { LeaseView } from './wire';

const REF = '0f1e2d3c4b5a69788796a5b4c3d2e1f0/t1';
const [CORE, ADDRESS] = REF.split('/');

/** The epoch of a take is offered once, briefly, and never over a newer lease (review S11: it
 *  was kept for good, and every later attach of that terminal in the tab claimed a resume). */
describe('LeaseService.claimTaken', () => {
  let leases: LeaseService;
  let sync: SyncService;
  let epoch: number;

  beforeEach(() => {
    epoch = 7;
    const api = { v2: async () => ({ epoch }), issuedAt: () => 0 };
    TestBed.configureTestingModule({ providers: [{ provide: Api, useValue: api }] });
    sync = TestBed.inject(SyncService);
    leases = TestBed.inject(LeaseService);
  });

  const lease = (l: Partial<LeaseView>) => sync.leases.set({ [REF]: { ref: REF, holder: null, epoch: null, enforced: true, ...l } as LeaseView });

  it('offered once to the next attach, before the sync state shows it', async () => {
    expect(await leases.take(CORE, ADDRESS)).toBe(7);
    expect(leases.claimTaken(REF)).toBe(7);
    expect(leases.claimTaken(REF)).toBeNull();
  });

  it('only within the TTL of the take', async () => {
    await leases.take(CORE, ADDRESS);
    expect(leases.claimTaken(REF, Date.now() + TAKEN_TTL_MS + 1)).toBeNull();
    expect(leases.claimTaken(REF)).toBeNull();
  });

  it('never when the sync state already shows another holder at that epoch or later, or none since', async () => {
    await leases.take(CORE, ADDRESS);
    lease({ holder: { label: 'Phone', kind: 'remote', you: false }, epoch: 8 });
    expect(leases.claimTaken(REF)).toBeNull();
    await leases.take(CORE, ADDRESS);
    lease({ holder: { label: 'Phone', kind: 'remote', you: false }, epoch: null });
    expect(leases.claimTaken(REF)).toBeNull();
    await leases.take(CORE, ADDRESS);
    lease({ holder: null, epoch: 7 });
    expect(leases.claimTaken(REF), 'released or expired since').toBeNull();
    // The sync state is behind (the previous holder, an older epoch): the take is offered.
    await leases.take(CORE, ADDRESS);
    lease({ holder: { label: 'Phone', kind: 'remote', you: false }, epoch: 6 });
    expect(leases.claimTaken(REF)).toBe(7);
  });

  it('forgotten on a release', async () => {
    await leases.take(CORE, ADDRESS);
    await leases.release(CORE, ADDRESS, 7);
    expect(leases.claimTaken(REF)).toBeNull();
  });
});
