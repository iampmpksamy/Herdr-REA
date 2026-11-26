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

/**
 * Controller leases (contract controller_lease; `POST /api/v2/terminals/{core}/{address}/lease`).
 * The take names this tab's client id, so this tab's observing stream is promoted in place (no
 * reconnect); the previous holder is demoted in place. A release needs the holder's epoch.
 */
@Injectable({ providedIn: 'root' })
export class LeaseService {
  private api = inject(Api);
  private sync = inject(SyncService);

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
    return r?.epoch ?? null;
  }

  async release(coreId: string, address: string, epoch: number): Promise<void> {
    await this.api.v2('POST', `/terminals/${encodeURIComponent(coreId)}/${encodeURIComponent(address)}/lease`, {
      action: 'release',
      client_id: clientId(),
      op_id: newOpId(),
      issued_at: this.api.issuedAt(),
      epoch,
    });
  }
}
