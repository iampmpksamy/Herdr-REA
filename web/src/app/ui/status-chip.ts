import { ChangeDetectionStrategy, Component, computed, input } from '@angular/core';

/**
 * One status pill for the whole app (UI/UX v1 GUIDE "Sync / connection status chip"): Connected,
 * Online, Synchronizing, Up to date, Offline, Conflict, Revoked device, Authentication required.
 * "Local mode" exists only on the desktop.
 */
export type ChipStatus = 'connected' | 'online' | 'connecting' | 'synchronizing' | 'up_to_date' | 'offline' | 'conflict' | 'revoked' | 'auth_required';

export const CHIP: Record<ChipStatus, { label: string; tone: 'ok' | 'info' | 'off' | 'attn' | 'bad' }> = {
  connected: { label: 'Connected', tone: 'ok' },
  online: { label: 'Online', tone: 'ok' },
  connecting: { label: 'Connecting…', tone: 'info' },
  synchronizing: { label: 'Synchronizing…', tone: 'info' },
  up_to_date: { label: 'Up to date', tone: 'ok' },
  offline: { label: 'Offline', tone: 'off' },
  conflict: { label: 'Conflict', tone: 'attn' },
  revoked: { label: 'Revoked device', tone: 'bad' },
  auth_required: { label: 'Authentication required', tone: 'attn' },
};

const DOT: Record<string, string> = { ok: 'ok', info: 'info', off: 'off', attn: 'attn', bad: 'bad' };

@Component({
  selector: 'rea-status-chip',
  changeDetection: ChangeDetectionStrategy.OnPush,
  template: `<span class="chip" [class]="'chip ' + tone()" role="status" [attr.aria-label]="'Status: ' + text()"
    ><span class="dot" [class]="'dot ' + dot()"></span>{{ text() }}</span>`,
})
export class StatusChip {
  readonly status = input.required<ChipStatus>();
  /** Replaces the label (e.g. "Online · 18 ms"). */
  readonly label = input<string>('');
  protected tone = computed(() => CHIP[this.status()]?.tone ?? 'off');
  protected dot = computed(() => DOT[this.tone()]);
  protected text = computed(() => this.label() || CHIP[this.status()]?.label || this.status());
}
