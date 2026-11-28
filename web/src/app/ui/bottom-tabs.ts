import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';
import { RouterLink, RouterLinkActive } from '@angular/router';
import { SyncService } from '../core/sync';
import { Icon } from './icon';

/** Phones (760 px and narrower): Spaces, Agents, Machines, Settings, with safe-area padding. */
@Component({
  selector: 'rea-bottom-tabs',
  imports: [RouterLink, RouterLinkActive, Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styles: [
    `
      nav { display: flex; border-top: 1px solid var(--line); background: var(--bg); padding: 6px 8px calc(8px + var(--safe-bottom)); }
      a { flex: 1; display: flex; flex-direction: column; align-items: center; gap: 4px; padding: 8px 0; min-height: 52px; color: var(--muted); font-size: 12px; position: relative; }
      a.on { color: var(--accent); }
      .badge { position: absolute; top: 4px; left: 54%; min-width: 18px; height: 18px; padding: 0 5px; border-radius: 9px; background: var(--attn); color: var(--on-attn);
        font-size: 11px; font-weight: 700; display: flex; align-items: center; justify-content: center; }
    `,
  ],
  template: `
    <nav aria-label="Tabs">
      <a routerLink="/spaces" routerLinkActive="on" [routerLinkActiveOptions]="{ exact: false }" ariaCurrentWhenActive="page"><rea-icon name="spaces" [size]="22" />Spaces</a>
      <a routerLink="/agents" routerLinkActive="on" ariaCurrentWhenActive="page"><rea-icon name="agents" [size]="22" />Agents
        @if (needs()) { <span class="badge" [attr.aria-label]="needs() + ' need you'">{{ needs() }}</span> }</a>
      <a routerLink="/machines" routerLinkActive="on" ariaCurrentWhenActive="page"><rea-icon name="machines" [size]="22" />Machines</a>
      <a routerLink="/settings" routerLinkActive="on" ariaCurrentWhenActive="page"><rea-icon name="settings" [size]="22" />Settings</a>
    </nav>
  `,
})
export class BottomTabs {
  private sync = inject(SyncService);
  protected needs = computed(() => this.sync.inbox().filter((i) => i.kind !== 'done').length);
}
