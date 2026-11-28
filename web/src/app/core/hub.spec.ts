import { TestBed } from '@angular/core/testing';
import { beforeEach, describe, expect, it } from 'vitest';
import snapshotFx from '../../../../protocol/rea-protocol/fixtures/sync/h2c-snapshot.json';
import { Api, ApiError, V2Raw } from './api';
import { ANSWER_REFUSALS, HubApi } from './hub';
import { InboxItem } from './wire';

const item = structuredClone(snapshotFx.inbox[0]) as unknown as InboxItem;

/** HubApi.answer (S11, TM-24): only `200 {sent:true}` is "sent"; a lost reply or a request
 *  that failed on the way is "unknown"; a refusal throws (nothing was sent). Never retried. */
describe('HubApi.answer outcome (review S11)', () => {
  let calls: { method: string; path: string; body: any }[];
  let reply: () => Promise<V2Raw<any>>;
  let hub: HubApi;

  beforeEach(() => {
    calls = [];
    const api = {
      v2raw: (method: string, path: string, body: any) => {
        calls.push({ method, path, body });
        return reply();
      },
      issuedAt: () => 1_795_000_000_000,
    };
    TestBed.configureTestingModule({ providers: [{ provide: Api, useValue: api }] });
    hub = TestBed.inject(HubApi);
  });

  it('200 {sent:true} is sent, bound to the prompt and the epoch', async () => {
    reply = async () => ({ status: 200, body: { sent: true }, etag: null });
    expect(await hub.answer(item, 'approve', 5, item.since)).toBe('sent');
    expect(calls).toHaveLength(1);
    expect(calls[0].method).toBe('POST');
    expect(calls[0].path).toBe(`/inbox/${item.id}/answer`);
    expect(calls[0].body).toMatchObject({ action: 'approve', epoch: 5, turn: item.turn, status_ms: item.since });
  });

  it('202 {status:"unknown"} is unknown, never "sent", and is not sent again', async () => {
    reply = async () => ({ status: 202, body: { status: 'unknown', op_id: 'op_x' }, etag: null });
    expect(await hub.answer(item, 'deny', 5, item.since)).toBe('unknown');
    expect(calls).toHaveLength(1);
    // A 200 without sent:true is not a delivery either.
    reply = async () => ({ status: 200, body: {}, etag: null });
    expect(await hub.answer(item, 'deny', 5, item.since)).toBe('unknown');
  });

  it('a network failure (status 0) is unknown: the request may have reached the Hub', async () => {
    reply = async () => {
      throw new ApiError(0, 'offline', 'Cannot reach the Hub');
    };
    expect(await hub.answer(item, 'approve', 5, item.since)).toBe('unknown');
    expect(calls).toHaveLength(1);
  });

  /** As Api.send builds it from a Hub JSON error body. */
  const hubError = (status: number, code: string) => new ApiError(status, code, `${code} message`, { error: { code, message: `${code} message` } });

  it('a refusal throws: nothing was sent', async () => {
    reply = async () => {
      throw hubError(409, 'stale_prompt');
    };
    await expect(hub.answer(item, 'approve', 5, item.since)).rejects.toMatchObject({ status: 409, code: 'stale_prompt' });
    expect(calls).toHaveLength(1);
  });

  it('every definite Hub refusal throws, and a cancelled password step-up too', async () => {
    for (const [status, code] of [[403, 'not_holder'], [409, 'expired'], [403, 'capability_disabled'], [503, 'machine_offline'], [429, 'busy'], [422, 'invalid'], [404, 'not_found'], [401, 'unauthenticated'],
      // The change guard's and the route's real codes (S11-S14 integration review).
      [403, 'bad_csrf'], [403, 'bad_origin'], [401, 'device_credential_refused'], [409, 'pending_review'], [410, 'gone'], [409, 'identity_conflict']] as const) {
      reply = async () => {
        throw hubError(status, code);
      };
      await expect(hub.answer(item, 'approve', 5, item.since), code).rejects.toMatchObject({ status, code });
    }
    reply = async () => {
      throw new ApiError(403, 'reauth_cancelled', 'Not done: your password was not confirmed');
    };
    await expect(hub.answer(item, 'approve', 5, item.since)).rejects.toMatchObject({ code: 'reauth_cancelled' });
  });

  /** S11-S14 integration review: `ANSWER_REFUSALS` holds only codes the gateway really sends
   *  (`csrf` never was one: the change guard says `bad_csrf`). */
  it('the refusal set names the gateway codes, not a code it never sends', () => {
    expect(ANSWER_REFUSALS.has('csrf')).toBe(false);
    for (const code of ['bad_csrf', 'bad_origin', 'device_credential_refused', 'pending_review', 'gone']) expect(ANSWER_REFUSALS.has(code)).toBe(true);
  });

  /** Review S11 round 2: production runs browser -> proxy -> Hub. A proxy's error page while the
   *  Hub restarts, or the Hub's 500 internal after the connector already answered, may follow a
   *  delivered answer: never "Not sent". */
  it('a proxy error page (502, no JSON) and a Hub 500 internal are unknown, never a refusal', async () => {
    reply = async () => {
      throw new ApiError(502, 'error', 'HTTP 502', null);
    };
    expect(await hub.answer(item, 'approve', 5, item.since)).toBe('unknown');
    reply = async () => {
      throw hubError(500, 'internal');
    };
    expect(await hub.answer(item, 'approve', 5, item.since)).toBe('unknown');
    reply = async () => {
      throw hubError(409, 'duplicate');
    };
    expect(await hub.answer(item, 'approve', 5, item.since)).toBe('unknown');
    reply = async () => {
      throw new ApiError(504, 'error', 'HTTP 504', null);
    };
    expect(await hub.answer(item, 'approve', 5, item.since)).toBe('unknown');
    expect(calls).toHaveLength(4);
  });
});

/** S13: adding an SSH machine names the fingerprint the owner confirmed (never a boolean), only
 *  through /api/v2 (S13 review: never the M07 route, which checks no key and asks no password). */
describe('HubApi.addSshMachine (S13)', () => {
  let calls: { kind: string; method?: string; path: string; body: any; reason?: string }[];
  let hub: HubApi;
  let status: any = null;
  beforeEach(() => {
    calls = [];
    const api = {
      v2: async (method: string, path: string, body: any, opts?: { reason?: string }) => {
        calls.push({ kind: 'v2', method, path, body, reason: opts?.reason });
        if (path === '/sync/status') return status;
        return { machine_id: 'mc_x', state: 'online' };
      },
      post: async (path: string, body: any) => {
        calls.push({ kind: 'v1', path, body });
        return {};
      },
    };
    TestBed.configureTestingModule({ providers: [{ provide: Api, useValue: api }] });
    hub = TestBed.inject(HubApi);
  });

  it('sends the confirmed SHA256 fingerprint to POST /machines with a step-up reason', async () => {
    const fpr = 'SHA256:FsVT/wXdkTDnosKVBCs/A8NrGGKRnxkiSTM688/RPIk';
    const r = await hub.addSshMachine('nas', 'rea@nas:2222', fpr);
    expect(r.machine_id).toBe('mc_x');
    expect(calls).toEqual([{ kind: 'v2', method: 'POST', path: '/machines', body: { name: 'nas', target: 'rea@nas:2222', host_key_fpr_confirmed: fpr }, reason: 'Adding a machine needs your password' }]);
    expect(calls.some((c) => c.kind === 'v1')).toBe(false);
  });

  it('reads the core id a held machine waits for from GET /sync/status', async () => {
    const want = 'a'.repeat(32);
    status = { hub_id: 'hb_x', machines: [{ machine_id: 'mc_a', pending_core_id: null }, { machine_id: 'mc_b', pending_core_id: want }] };
    expect(await hub.pendingCoreId('mc_b')).toBe(want);
    expect(await hub.pendingCoreId('mc_a')).toBeNull();
    expect(await hub.pendingCoreId('mc_none')).toBeNull();
    status = { machines: [{ machine_id: 'mc_b', pending_core_id: 'not a core id' }] };
    expect(await hub.pendingCoreId('mc_b')).toBeNull();
    status = [{ machine_id: 'mc_b', pending_core_id: want }];
    expect(await hub.pendingCoreId('mc_b')).toBe(want);
    expect(calls.every((c) => c.kind === 'v2' && c.method === 'GET' && c.path === '/sync/status')).toBe(true);
  });

  it('checks a host key with POST /machines/host-key', async () => {
    await hub.hostKey('rea@nas:2222');
    expect(calls[0]).toMatchObject({ kind: 'v2', method: 'POST', path: '/machines/host-key', body: { target: 'rea@nas:2222' } });
  });
});
