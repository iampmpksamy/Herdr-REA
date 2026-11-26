import { afterEach, describe, expect, it } from 'vitest';
import { TABS_KEY, TAB_CLAIM_TTL_MS, clientId, isClientId, resetClientIdForTests, resolveClientId } from './ids';

const A = 'cl_0123456789abcdefghjkmnpqrs';
const B = 'cl_tvwxyz0123456789abcdefghjk';
let n = 0;
const fresh = () => `cl_${String(++n).padStart(26, '0')}`;

/** A duplicated tab must not inherit the original tab's client id (review S16 F4). */
describe('client id of a tab', () => {
  afterEach(() => {
    sessionStorage.clear();
    localStorage.clear();
    resetClientIdForTests();
  });

  it('keeps the stored id when no other document claims it (first load, reload after pagehide)', () => {
    const r = resolveClientId(A, {}, 'me', 'navigate', 1000, fresh);
    expect(r).toEqual({ id: A, claims: { [A]: { owner: 'me', at: 1000 } }, regenerated: false });
  });

  it('a duplicated tab (the stored id is claimed by another live document) takes a fresh id', () => {
    const r = resolveClientId(A, { [A]: { owner: 'original', at: 900 } }, 'dup', 'back_forward', 1000, fresh);
    expect(r.regenerated).toBe(true);
    expect(r.id).not.toBe(A);
    expect(isClientId(r.id)).toBe(true);
    // The original keeps its claim; the duplicate claims its own id.
    expect(r.claims[A]).toEqual({ owner: 'original', at: 900 });
    expect(r.claims[r.id]).toEqual({ owner: 'dup', at: 1000 });
  });

  it('a reload keeps its id even when the old document has not given it back yet', () => {
    const r = resolveClientId(A, { [A]: { owner: 'old-document', at: 900 } }, 'new-document', 'reload', 1000, fresh);
    expect(r.id).toBe(A);
    expect(r.regenerated).toBe(false);
  });

  it('forgets old and malformed claims; a missing or bad stored id gets a fresh one', () => {
    const now = TAB_CLAIM_TTL_MS + 5000;
    const r = resolveClientId('not-an-id', { [B]: { owner: 'x', at: 1 }, junk: { owner: 'y', at: now } } as never, 'me', undefined, now, fresh);
    expect(r.regenerated).toBe(false);
    expect(Object.keys(r.claims)).toEqual([r.id]);
    expect(isClientId(r.id)).toBe(true);
  });

  it('clientId(): the copied sessionStorage id of a live tab is replaced and stored', () => {
    sessionStorage.setItem('rea.client_id', A);
    localStorage.setItem(TABS_KEY, JSON.stringify({ [A]: { owner: 'original-tab', at: Date.now() } }));
    resetClientIdForTests();
    const id = clientId();
    expect(id).not.toBe(A);
    expect(isClientId(id)).toBe(true);
    expect(clientId()).toBe(id);
    expect(sessionStorage.getItem('rea.client_id')).toBe(id);
    const claims = JSON.parse(localStorage.getItem(TABS_KEY)!);
    expect(Object.keys(claims).sort()).toEqual([A, id].sort());
    // Leaving the page gives this document's id back and leaves the other tab's claim alone.
    dispatchEvent(new Event('pagehide'));
    expect(Object.keys(JSON.parse(localStorage.getItem(TABS_KEY)!))).toEqual([A]);
  });

  it('clientId(): an unclaimed stored id is kept (the same tab after a reload)', () => {
    sessionStorage.setItem('rea.client_id', B);
    resetClientIdForTests();
    expect(clientId()).toBe(B);
  });
});
