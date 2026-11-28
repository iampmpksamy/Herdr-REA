import { Injectable, signal } from '@angular/core';
import { ApiError } from './api';

export interface Notice {
  id: number;
  kind: 'info' | 'ok' | 'warn' | 'error';
  text: string;
}

/** Short messages at the bottom of the screen (ui/notices.ts). Text only. */
@Injectable({ providedIn: 'root' })
export class Notices {
  readonly list = signal<Notice[]>([]);
  private next = 1;

  show(text: string, kind: Notice['kind'] = 'info', ms = 6000): number {
    const id = this.next++;
    this.list.update((l) => [...l.slice(-3), { id, kind, text }]);
    if (ms > 0) setTimeout(() => this.dismiss(id), ms);
    return id;
  }

  error(e: unknown, what = '') {
    this.show((what ? what + ': ' : '') + errorText(e), 'error', 9000);
  }

  dismiss(id: number) {
    this.list.update((l) => l.filter((n) => n.id !== id));
  }
}

/**
 * The person-facing text for a refused request (contract WORKSPACES results, terminal start,
 * leases, inbox answers). Never claims something ran when it did not.
 */
export function errorText(e: unknown): string {
  if (!(e instanceof ApiError)) return e instanceof Error ? e.message : String(e);
  switch (e.code) {
    case 'conflict':
      return 'The layout changed on another device first. The current layout is shown; nothing of yours was applied.';
    case 'name_changed':
      return 'It was renamed on another device meanwhile. Your text is kept: save again to use it.';
    case 'target_missing':
      return 'That space, tab or pane is gone: it was closed on another device.';
    case 'id_exists_different':
      return 'That id is already used for something else. Nothing was changed.';
    case 'read_only':
      return 'This layout is read-only on the web: it holds something this version does not understand.';
    case 'capability_disabled':
      return `This machine does not allow that from the web${e.message ? ' (' + e.message + ')' : ''}.`;
    case 'machine_offline':
      return 'The machine is offline. Nothing was queued: try again when it is back.';
    case 'expired':
      return 'That took too long and was not done (the Hub refuses old requests). Try again.';
    case 'not_holder':
      return 'Another device is in control now. Take control first.';
    case 'stale_prompt':
      return 'The agent is no longer asking that question. Nothing was sent.';
    case 'pending_review':
      return 'This machine is waiting for your review in Machines.';
    case 'identity_conflict':
      return 'Two machines claim the same core. Resolve it in Machines.';
    case 'reauth_cancelled':
      return 'Not done: your password was not confirmed.';
    case 'not_available':
    case 'not_implemented':
      return 'This Hub does not offer this yet.';
    case 'offline':
      return 'Cannot reach the Hub. Nothing was sent.';
    case 'rate_limited':
      return 'Too many attempts: wait a moment.';
    default:
      return e.message || `HTTP ${e.status}`;
  }
}
