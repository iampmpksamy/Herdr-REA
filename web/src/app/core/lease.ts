import { Injectable, inject } from '@angular/core';
import { Api } from './api';
import { clientId, newOpId } from './ids';
import { SyncService } from './sync';
import { LeaseInfo } from './wire';

export type LeaseSide = 'free' | 'you' | 'other' | 'unknown';

/** How a lease looks from this browser session. */
export function leaseSide(l: LeaseInfo | null | undefined): LeaseSide {
  if (!l) return 'unknown';
  if (!l.holder) return 'free';
  return l.holder.you ? 'you' : 'other';
}

/** How long the epoch of this tab's take is offered to the next attach of that terminal. */
export const TAKEN_TTL_MS = 10_000;

/**
 * Controller leases (contract controller_lease; `POST /api/v2/terminals/{core}/{address}/lease`).
 * The take names this tab's client id, so this tab's observing stream is promoted in place (no
 * reconnect); the previous holder is demoted in place. A release needs the holder's epoch.
 */
@Injectable({ providedIn: 'root' })
export class LeaseService {
  private api = inject(Api);
  private sync = inject(SyncService);
  /** ref → the epoch this tab's last take returned, and when (S11: "Take control & answer" takes
   *  on the Agents page, then the terminal opens with that epoch and controls at once, before the
   *  sync state has shown the new lease). */
  private taken = new Map<string, { epoch: number; at: number }>();

  /**
   * The epoch of this tab's take of `ref`, offered once to the next attach of that terminal: only
   * within TAKEN_TTL_MS of the take, and never when the sync state already shows a lease that is
   * not this tab's at that epoch or a later one (taken over, released or expired since), or names
   * another holder without an epoch. Forgotten once read and on a release (review S11: it was
   * kept for good, so every later attach of that terminal claimed a stale resume).
   */
  claimTaken(ref: string, now = Date.now()): number | null {
    const t = this.taken.get(ref);
    this.taken.delete(ref);
    if (!t || now - t.at > TAKEN_TTL_MS || now < t.at) return null;
    const l = this.lease(ref);
    if (l && !l.holder?.you) {
      const newer = typeof l.epoch === 'number' && l.epoch >= t.epoch;
      if (newer || (l.holder && typeof l.epoch !== 'number')) return null;
    }
    return t.epoch;
  }

  /** The lease of a terminal as the sync state knows it. */
  lease(ref: string): LeaseInfo | null {
    return this.sync.leases()[ref] ?? this.sync.terminalByRef().get(ref)?.lease ?? null;
  }

  async take(coreId: string, address: string): Promise<number | null> {
    const r = await this.api.v2<{ epoch: number | null }>('POST', `/terminals/${encodeURIComponent(coreId)}/${encodeURIComponent(address)}/lease`, {
      action: 'take',
      client_id: clientId(),
      op_id: newOpId(),
      issued_at: this.api.issuedAt(),
    });
    const epoch = r?.epoch ?? null;
    if (typeof epoch === 'number') this.taken.set(`${coreId}/${address}`, { epoch, at: Date.now() });
    return epoch;
  }

  async release(coreId: string, address: string, epoch: number): Promise<void> {
    this.taken.delete(`${coreId}/${address}`);
    await this.api.v2('POST', `/terminals/${encodeURIComponent(coreId)}/${encodeURIComponent(address)}/lease`, {
      action: 'release',
      client_id: clientId(),
      op_id: newOpId(),
      issued_at: this.api.issuedAt(),
      epoch,
    });
  }
}
