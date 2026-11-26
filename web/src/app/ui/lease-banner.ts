import { ChangeDetectionStrategy, Component, computed, input, output } from '@angular/core';
import { DisplayTextPipe, displayText } from '../core/display';
import { Fit, LeaseInfo, StreamMode } from '../core/wire';

export type LeaseLook = 'shared' | 'free' | 'mine' | 'my-other-tab' | 'watching' | 'unknown';

/** What the lease means for this tab (pure, for the banner and its tests). */
export function leaseLook(l: LeaseInfo | null | undefined, mode: StreamMode | null): LeaseLook {
  if (!l) return 'unknown';
  if (!l.holder) return 'free';
  if (l.holder.you) return mode === 'observe' ? 'my-other-tab' : 'mine';
  return 'watching';
}

/**
 * The controller lease, said plainly (contract web_changes ui/lease-banner.ts):
 * 'Watching · <label> is in control · Take control', 'Control is free · Take control',
 * 'You're in control · Release', 'Shared input: this machine's desktop does not enforce control',
 * the phone resize warning, and 'Local programs on <machine> can still type' (at every width,
 * for a machine with a desktop; panes show a 'You control' chip instead of the full bar).
 */
@Component({
  selector: 'rea-lease-banner',
  imports: [DisplayTextPipe],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styles: [
    `
      :host { display: block; }
      .bar { display: flex; align-items: center; gap: 10px; padding: 8px 12px; font-size: 12.5px; border-bottom: 1px solid var(--line); color: var(--text2); flex-wrap: wrap; }
      .bar.watching { background: var(--info-bg); color: var(--info-text); }
      .bar.mine { background: transparent; }
      .bar.shared { background: var(--attn-bg); color: var(--attn-text); }
      .grow { flex: 1 1 200px; min-width: 0; }
      .note { color: var(--muted); font-size: 12px; }
      .bar.slim { padding: 4px 12px; }
      .btn { height: 28px; font-size: 12.5px; padding: 0 10px; }
      /* Phones and touch screens: 44 px targets (contract web_changes). */
      @media (max-width: 760px), (pointer: coarse) { .btn { min-height: 44px; } }
    `,
  ],
  template: `
    @if (lease()?.enforced === false) {
      <div class="bar shared" role="status">
        <span class="dot attn"></span>
        <span class="grow">Shared input: this machine's desktop does not enforce control. Anyone attached there can type too.</span>
      </div>
    }
    @switch (look()) {
      @case ('watching') {
        <div class="bar watching" role="status">
          <span class="dot info"></span>
          <span class="grow">Watching · {{ lease()?.holder?.label | displayText: 60 }} is in control</span>
          <button type="button" class="btn" (click)="take.emit()">Take control</button>
        </div>
      }
      @case ('free') {
        <div class="bar" role="status">
          <span class="dot off"></span>
          <span class="grow">Control is free</span>
          <button type="button" class="btn" (click)="take.emit()">Take control</button>
        </div>
      }
      @case ('my-other-tab') {
        <div class="bar watching" role="status">
          <span class="dot info"></span>
          <span class="grow">Another window of yours is in control</span>
          <button type="button" class="btn" (click)="take.emit()">Take control</button>
        </div>
      }
      @case ('mine') {
        @if (showMine()) {
          <div class="bar mine" role="status">
            <span class="dot accent"></span>
            <span class="grow">You're in control @if (localNote()) { <span class="note">· {{ localNote() }}</span> }</span>
            <button type="button" class="btn outline" (click)="release.emit()">Release</button>
          </div>
        } @else if (localNote()) {
          <div class="bar mine slim" role="note"><span class="note">{{ localNote() }}</span></div>
        }
      }
    }
    @if (phone() && mode() === 'control') {
      <div class="bar" role="status">
        @if (fit() === 'keep') {
          <span class="grow note">Shown at the terminal's own size. Fitting it to this screen resizes it on every device.</span>
          <button type="button" class="btn" (click)="fitChange.emit('reflow')">Fit to this screen</button>
        } @else {
          <span class="grow note">This phone sets the terminal's size for every device.</span>
          <button type="button" class="btn" (click)="fitChange.emit('keep')">Keep its size</button>
        }
      </div>
    }
  `,
})
export class LeaseBanner {
  readonly lease = input<LeaseInfo | null>(null);
  /** This tab's stream mode (null: no stream). */
  readonly mode = input<StreamMode | null>(null);
  readonly machine = input<string>('');
  /** Programs on that machine can type outside the lease (a desktop: its own app and local
   *  programs). False for the Hub's own container core, where no desktop exists. */
  readonly localTyping = input(false);
  readonly phone = input(false);
  readonly fit = input<Fit>('reflow');
  /** Show the "You're in control" bar (panes show a chip instead). */
  readonly showMine = input(true);
  readonly take = output<void>();
  readonly release = output<void>();
  readonly fitChange = output<Fit>();
  protected look = computed(() => leaseLook(this.lease(), this.mode()));
  protected localNote = computed(() =>
    this.localTyping() && this.machine() ? `Local programs on ${displayText(this.machine(), 40)} can still type` : '',
  );
}
