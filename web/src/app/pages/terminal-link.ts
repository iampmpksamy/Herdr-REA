import { ChangeDetectionStrategy, Component, OnDestroy, computed, effect, inject, signal, untracked, viewChild } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { isPhone } from '../core/api';
import { DisplayTextPipe, basename } from '../core/display';
import { HubApi } from '../core/hub';
import { LeaseService } from '../core/lease';
import { Notices, errorText } from '../core/notices';
import { SyncService } from '../core/sync';
import { STATE_TEXT, agentState, terminalAgent, terminalLabel } from '../core/terms';
import { LeaseInfo, StreamMode } from '../core/wire';
import { WorkspaceStore } from '../core/workspace-store';
import { Icon } from '../ui/icon';
import { LeaseBanner } from '../ui/lease-banner';
import { TerminalView } from '../ui/terminal-view';

/** How long a deep link waits for the layouts before showing the terminal on its own. */
const WAIT_FOR_LAYOUT_MS = 4000;

/**
 * `t/:coreId/:address` (contract ROUTES): opens the space that holds the terminal, or shows it
 * on its own when no space holds it (Unplaced). Inbox "Open terminal" and the palette use it.
 */
@Component({
  selector: 'rea-terminal-link',
  imports: [RouterLink, DisplayTextPipe, Icon, LeaseBanner, TerminalView],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styles: [
    `
      :host { display: flex; flex-direction: column; min-height: 0; height: 100%; }
      header { display: flex; align-items: center; gap: 8px; padding: 8px 12px; min-height: 52px; background: var(--app); border-bottom: 1px solid var(--line); }
      .t { flex: 1 1 auto; min-width: 0; display: flex; flex-direction: column; }
      .t b { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      .t span { font-size: 12.5px; color: var(--muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      .body { flex: 1 1 auto; min-height: 0; display: flex; padding: 8px; }
      rea-terminal { flex: 1 1 auto; border: 1px solid var(--line-card); border-radius: 10px; overflow: hidden; }
      .msg { margin: auto; text-align: center; display: flex; flex-direction: column; gap: 12px; align-items: center; padding: 32px 20px; max-width: 460px; }
      @media (max-width: 760px) { .body { padding: 0; } rea-terminal { border: 0; border-radius: 0; } .wide { display: none; } }
    `,
  ],
  template: `
    <header>
      <a routerLink="/spaces" class="icon-btn" aria-label="Back to spaces"><rea-icon name="back" [size]="20" /></a>
      <div class="t">
        <b>{{ label() }}</b>
        <span>{{ machine()?.display_name | displayText: 40 }} · Unplaced@if (term(); as t) { · {{ t.address }}@if (t.cwd) { · {{ base(t.cwd) | displayText: 40 }} } }</span>
      </div>
      @if (state(); as st) { <span class="chip" [class.attn]="st === 'needs'" [class.info]="st === 'working'" [class.ok]="st === 'done'"><span class="dot" [class]="'dot ' + st"></span>{{ stateText[st] }}</span> }
      @if (term()) { <button type="button" class="btn danger sm wide" (click)="askEnd.set(true)">End terminal</button> }
    </header>
    @if (shown(); as t) {
      <rea-lease-banner [lease]="lease()" [mode]="mode()" [machine]="machine()?.display_name ?? ''" [phone]="phone" [fit]="view()?.fit() ?? 'reflow'"
                        [localTyping]="machine()?.route === 'connector' || machine()?.role === 'desktop'"
                        (take)="take()" (release)="view()?.release()" (fitChange)="view()?.setFit($event)" />
      <div class="body">
        <rea-terminal [coreId]="t.core_id" [address]="t.address" [focused]="true" [phone]="phone" [touch]="phone" (modeChange)="onMode($event)" (closed)="ended()" />
      </div>
    } @else {
      <div class="msg">
        @if (waiting() || term()) { <h2>Opening…</h2> } @else {
          <h2>This terminal is not running</h2>
          <p class="hint">It ended, or its machine is not connected to the Hub right now. Nothing was started again.</p>
          <a routerLink="/spaces" class="btn">All spaces</a>
        }
      </div>
    }
    @if (askEnd()) {
      <div class="dialog-backdrop" (click)="askEnd.set(false)">
        <div class="dialog" role="dialog" aria-label="End terminal" (click)="$event.stopPropagation()">
          <h3>End this terminal?</h3>
          <div class="notice-box bad">Its program is stopped on {{ machine()?.display_name | displayText: 40 }} and cannot be brought back.</div>
          <div class="actions"><button type="button" class="btn" (click)="askEnd.set(false)">Cancel</button>
            <button type="button" class="btn danger-fill" (click)="end()">End terminal</button></div>
        </div>
      </div>
    }
  `,
})
export class TerminalLinkPage implements OnDestroy {
  private route = inject(ActivatedRoute);
  private router = inject(Router);
  private sync = inject(SyncService);
  private store = inject(WorkspaceStore);
  private hub = inject(HubApi);
  private leases = inject(LeaseService);
  private notices = inject(Notices);
  private params = toSignal(this.route.paramMap, { requireSync: true });
  protected coreId = computed(() => this.params().get('coreId') ?? '');
  protected address = computed(() => this.params().get('address') ?? '');
  protected term = computed(() => this.sync.terminals().find((t) => t.core_id === this.coreId() && t.address === this.address() && t.state === 'live') ?? null);
  protected machine = computed(() => this.sync.machineByCore().get(this.coreId()) ?? null);
  protected label = computed(() => {
    const t = this.term();
    return t ? terminalAgent(t) || terminalLabel(t) : this.address();
  });
  protected state = computed(() => (this.term() ? agentState(this.term()!) : null));
  protected lease = computed(() => {
    const t = this.term();
    return t ? (this.sync.leases()[t.ref] ?? t.lease ?? null) : null;
  });
  /** The terminal on its own, once its machine's layout is read and no space holds it. */
  protected shown = computed(() => {
    const t = this.term();
    if (!t) return null;
    const doc = this.store.machine(t.machine_id)?.doc;
    const read = !!doc && !doc.loading && (doc.version >= 0 || !!doc.error);
    return read || !this.waiting() ? t : null;
  });
  protected mode = signal<StreamMode | null>(null);
  protected view = viewChild(TerminalView);
  protected waiting = signal(true);
  protected askEnd = signal(false);
  protected phone = isPhone();
  protected stateText = STATE_TEXT;
  protected base = basename;
  private timer = setTimeout(() => this.waiting.set(false), WAIT_FOR_LAYOUT_MS);

  constructor() {
    // Placed in a space: open the space with this pane focused (once the layouts are read).
    effect(() => {
      const where = this.store.locate(this.coreId(), this.address());
      if (where) untracked(() => this.router.navigate(['/spaces', where.machineId, where.spaceId, where.tabId], { queryParams: { focus: this.address() }, replaceUrl: true }));
    });
  }

  ngOnDestroy() {
    clearTimeout(this.timer);
  }

  protected onMode(e: { mode: StreamMode; lease: LeaseInfo | null }) {
    this.mode.set(e.mode);
  }

  protected async take() {
    const v = this.view();
    if (v && v.state() === 'open') return void v.take();
    try {
      await this.leases.take(this.coreId(), this.address());
    } catch (e) {
      this.notices.error(e, 'Not taken');
    }
  }

  protected ended() {
    this.router.navigateByUrl('/spaces');
  }

  protected async end() {
    this.askEnd.set(false);
    try {
      await this.hub.endTerminal(this.coreId(), this.address(), this.machine()?.route === 'hub-core');
      this.notices.show('Ended.', 'ok');
      this.router.navigateByUrl('/spaces');
    } catch (e) {
      this.notices.show('Not ended: ' + errorText(e), 'error');
    }
  }
}
