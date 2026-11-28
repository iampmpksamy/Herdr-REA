import { ChangeDetectionStrategy, Component, computed, inject, input, output } from '@angular/core';
import { RouterLink } from '@angular/router';
import { DisplayTextPipe } from '../core/display';
import { SyncService } from '../core/sync';
import { STATE_TEXT, agentState, machineDot, routeName, routeText, terminalLabel } from '../core/terms';
import { Machine } from '../core/wire';
import { WorkspaceStore } from '../core/workspace-store';
import { Icon, IconName } from './icon';

export function machineIcon(m: Machine): IconName {
  switch (m.role) {
    case 'hub-container':
      return 'hub';
    case 'ssh-server':
    case 'nas-host':
    case 'server':
      return 'server';
    default:
      return m.os === 'linux' ? 'laptop' : 'desktop';
  }
}

/** Machine → Space → Tab, grouped by document ids, with status dots (sidebars). */
@Component({
  selector: 'rea-space-tree',
  imports: [RouterLink, DisplayTextPipe, Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styles: [
    `
      :host { display: flex; flex-direction: column; font-size: 13px; }
      .mh { padding: 10px 16px 4px; display: flex; align-items: center; gap: 8px; color: var(--label); font-size: 12px; }
      .mh .name { flex: 1 1 auto; min-width: 0; color: var(--text2); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      .mh .route { font-size: 11px; white-space: nowrap; }
      .list { display: flex; flex-direction: column; gap: 2px; padding: 2px 8px; }
      a.sp { display: flex; align-items: center; gap: 10px; padding: 7px 8px; border-radius: 8px; color: var(--text2); min-height: 36px; }
      a.sp:hover { background: var(--hover); color: var(--text); }
      a.sp.on { background: var(--control); color: var(--text); }
      a.sp.on .n { font-weight: 600; }
      .n { flex: 1 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      .tile { width: 20px; height: 20px; border-radius: 5px; }
      a.tb { display: flex; align-items: center; gap: 8px; padding: 5px 8px 5px 38px; border-radius: 7px; color: var(--muted); font-size: 12.5px; }
      a.tb:hover { color: var(--text); background: var(--hover); }
      a.tb.on { color: var(--text); }
      .hint { padding: 2px 16px 6px 16px; font-size: 12px; color: var(--muted); }
      .un { color: var(--label); font-size: 11px; padding: 6px 16px 2px; }
      @media (pointer: coarse), (max-width: 760px) { a.sp, a.tb { min-height: 44px; } }
    `,
  ],
  template: `
    @for (m of tree(); track m.machine.machine_id) {
      <div class="mh">
        <rea-icon [name]="icon(m.machine)" [size]="13" />
        <span class="name" [title]="m.machine.display_name">{{ m.machine.display_name | displayText: 40 }}</span>
        <span class="route">{{ routeText(m.machine) || routeName(m.machine) }}</span>
        <span class="dot" [class]="'dot ' + dot(m.machine)" [attr.aria-label]="m.machine.state"></span>
      </div>
      <div class="list">
        @for (s of m.spaces; track s.id) {
          <a class="sp" [class.on]="s.id === spaceId() && m.machine.machine_id === machineId()" [routerLink]="['/spaces', m.machine.machine_id, s.id]"
             [attr.aria-current]="s.id === spaceId() && m.machine.machine_id === machineId() ? 'page' : null" (click)="picked.emit()">
            <span class="tile" [style.background]="s.tile" aria-hidden="true">{{ s.initial }}</span>
            <span class="n">{{ s.name }}</span>
            @if (s.state) { <span class="dot" [class]="'dot ' + s.state" [attr.title]="stateText[s.state]" [attr.aria-label]="stateText[s.state]"></span> }
          </a>
          @if (showTabs() && s.id === spaceId() && m.machine.machine_id === machineId()) {
            @for (t of s.tabs; track t.id) {
              <a class="tb" [class.on]="t.id === tabId()" [routerLink]="['/spaces', m.machine.machine_id, s.id, t.id]" (click)="picked.emit()">
                <span class="n">{{ t.name }}</span>
                @if (t.state) { <span class="dot" [class]="'dot ' + t.state" [attr.aria-label]="stateText[t.state]"></span> }
              </a>
            }
          }
        }
        @if (m.unplaced.length) {
          <div class="un">Unplaced</div>
          @for (t of m.unplaced; track t.ref) {
            <a class="sp" [routerLink]="['/t', t.core_id, t.address]" (click)="picked.emit()">
              <span class="tile" style="background: var(--control); color: var(--muted)" aria-hidden="true">›_</span>
              <span class="n">{{ label(t) }}</span>
              @if (state(t); as st) { <span class="dot" [class]="'dot ' + st"></span> }
            </a>
          }
        }
        @if (!m.spaces.length && !m.unplaced.length) {
          <div class="hint">{{ m.doc?.error || (m.machine.state === 'online' ? 'No spaces yet' : 'Nothing to show while ' + m.machine.state.replace('_', ' ')) }}</div>
        }
      </div>
    } @empty {
      <div class="hint">No machines yet.</div>
    }
  `,
})
export class SpaceTree {
  private store = inject(WorkspaceStore);
  private sync = inject(SyncService);
  readonly machineId = input<string | null>(null);
  readonly spaceId = input<string | null>(null);
  readonly tabId = input<string | null>(null);
  readonly showTabs = input(false);
  readonly picked = output<void>();
  protected tree = computed(() => this.store.tree());
  protected icon = machineIcon;
  protected dot = machineDot;
  protected routeText = routeText;
  protected routeName = routeName;
  protected label = terminalLabel;
  protected state = agentState;
  protected stateText = STATE_TEXT;
}
