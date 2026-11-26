import { ChangeDetectionStrategy, Component, Injectable, computed, effect, inject, signal, untracked } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { Router } from '@angular/router';
import { ApiError, isPhone } from '../core/api';
import { DisplayTextPipe } from '../core/display';
import { HubApi } from '../core/hub';
import { newDocId } from '../core/ids';
import { Notices, errorText } from '../core/notices';
import { SyncService } from '../core/sync';
import { Machine, Place } from '../core/wire';
import { WorkspaceStore } from '../core/workspace-store';

export type Where = 'new_space' | 'new_tab' | 'split' | 'none';

export interface LaunchTarget {
  machineId?: string;
  kind?: 'shell' | 'agent';
  where?: Where;
  spaceId?: string;
  tabId?: string;
  paneId?: string;
  direction?: 'right' | 'down';
  agentId?: string;
}

/** Why a machine cannot start programs from the web, or '' (contract: Start agent disabled with
 *  the reason when the capability is off). The Hub's own core and Hub-SSH lines need no grant. */
export function startBlocked(m: Machine | null | undefined): string {
  if (!m) return 'Choose a machine';
  if (m.state !== 'online') return `${m.display_name} is ${m.state.replace(/_/g, ' ')}`;
  if (m.route === 'connector' && m.capabilities?.start !== true) return `Starting programs from the web is off on ${m.display_name} (its owner can turn it on in the desktop's Ecosystem settings)`;
  if (m.route === 'none') return `There is no route from the Hub to ${m.display_name}`;
  return '';
}

/** Opens the launcher from anywhere (palette, home, panes, phones). */
@Injectable({ providedIn: 'root' })
export class Launcher {
  readonly target = signal<LaunchTarget | null>(null);
  open(t: LaunchTarget = {}) {
    this.target.set({ kind: 'shell', where: 'new_space', ...t });
  }
  close() {
    this.target.set(null);
  }
}

/**
 * New terminal / Start an agent (contract SpacePage "Launcher targets a machine, space and tab,
 * or a split"). Every new pane holds a live terminal: creating spaces, tabs and splits goes
 * through `POST /machines/{id}/terminals` with `place`.
 */
@Component({
  selector: 'rea-launcher',
  imports: [FormsModule, DisplayTextPipe],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styles: [`.grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(140px, 1fr)); gap: 8px; } .grid .btn { justify-content: flex-start; } .grid .btn.on { border-color: var(--accent); background: var(--accent-bg); color: var(--accent-text); }`],
  template: `
    @if (launcher.target(); as t) {
      <div class="dialog-backdrop" (click)="launcher.close()">
        <form class="dialog" role="dialog" [attr.aria-label]="kind() === 'agent' ? 'Start an agent' : 'New terminal'" (click)="$event.stopPropagation()" (ngSubmit)="start()">
          <h3>{{ kind() === 'agent' ? 'Start an agent' : 'New terminal' }}</h3>
          <div class="seg" role="group" aria-label="Kind">
            <button type="button" [class.on]="kind() === 'shell'" (click)="kind.set('shell')">Terminal</button>
            <button type="button" [class.on]="kind() === 'agent'" (click)="kind.set('agent')">Agent</button>
          </div>
          <label class="field"><span>Machine</span>
            <select name="machine" [ngModel]="machineId()" (ngModelChange)="pickMachine($event)" aria-label="Machine">
              @for (m of sync.machines(); track m.machine_id) { <option [value]="m.machine_id">{{ m.display_name | displayText: 40 }}</option> }
            </select>
          </label>
          @if (blocked()) { <div class="notice-box attn">{{ blocked() }}</div> }
          <label class="field"><span>Where</span>
            <select name="where" [ngModel]="where()" (ngModelChange)="where.set($event)" aria-label="Where">
              <option value="new_space">A new space</option>
              @if (spaces().length) { <option value="new_tab">A new tab in a space</option> }
              @if (t.paneId) { <option value="split">Split the focused pane</option> }
              <option value="none">Unplaced (no space)</option>
            </select>
          </label>
          @if (where() === 'new_tab') {
            <label class="field"><span>Space</span>
              <select name="space" [ngModel]="spaceId()" (ngModelChange)="spaceId.set($event)" aria-label="Space">
                @for (s of spaces(); track s.id) { <option [value]="s.id">{{ s.name }}</option> }
              </select>
            </label>
          }
          @if (where() === 'split') {
            <div class="seg" role="group" aria-label="Direction">
              <button type="button" [class.on]="direction() === 'right'" (click)="direction.set('right')">Split right</button>
              <button type="button" [class.on]="direction() === 'down'" (click)="direction.set('down')">Split down</button>
            </div>
          }
          @if (kind() === 'agent') {
            <div class="field"><span>Agent</span>
              @if (agentsError()) { <div class="hint">{{ agentsError() }}</div> }
              <div class="grid" role="group" aria-label="Agent">
                @for (a of agents(); track a.id) {
                  <button type="button" class="btn" [class.on]="agentId() === a.id" [disabled]="a.installed === false" (click)="agentId.set(a.id)"
                    [attr.title]="a.installed === false ? 'Not installed on this machine' : a.installed === null ? 'Not checked' : null">{{ a.name }}</button>
                } @empty { @if (!agentsError()) { <span class="hint">Checking which agents are installed…</span> } }
              </div>
            </div>
            <label class="field"><span>First message (optional)</span><textarea name="task" rows="3" [(ngModel)]="task" maxlength="4000"></textarea></label>
            <p class="hint">The agent asks in its terminal before trusting a folder or running tools; answer it there.</p>
          }
          @if (where() === 'new_space') {
            <label class="field"><span>Space name (optional)</span><input name="sname" [(ngModel)]="spaceName" maxlength="64" /></label>
          }
          <label class="field"><span>Folder (optional, absolute)</span><input name="cwd" [(ngModel)]="cwd" placeholder="the machine's default folder" /></label>
          <label class="field"><span>Terminal name (optional)</span><input name="name" [(ngModel)]="name" maxlength="64" /></label>
          @if (error()) { <div class="notice-box bad" role="alert">{{ error() }}</div> }
          <div class="actions">
            <button type="button" class="btn" (click)="launcher.close()">Cancel</button>
            <button class="btn primary" type="submit" [disabled]="busy() || !!blocked() || (kind() === 'agent' && !agentId())">{{ busy() ? 'Starting…' : 'Start' }}</button>
          </div>
        </form>
      </div>
    }
  `,
})
export class LauncherDialog {
  protected launcher = inject(Launcher);
  protected sync = inject(SyncService);
  private store = inject(WorkspaceStore);
  private hub = inject(HubApi);
  private notices = inject(Notices);
  private router = inject(Router);

  protected kind = signal<'shell' | 'agent'>('shell');
  protected machineId = signal('');
  protected where = signal<Where>('new_space');
  protected spaceId = signal('');
  protected direction = signal<'right' | 'down'>('right');
  protected agentId = signal('');
  protected agents = signal<{ id: string; name: string; installed: boolean | null }[]>([]);
  protected agentsError = signal('');
  protected busy = signal(false);
  protected error = signal('');
  protected task = '';
  protected cwd = '';
  protected name = '';
  protected spaceName = '';
  protected machine = computed(() => this.sync.machineById().get(this.machineId()) ?? null);
  protected blocked = computed(() => startBlocked(this.machine()));
  protected spaces = computed(() => this.store.machine(this.machineId())?.spaces ?? []);

  constructor() {
    effect(() => {
      const t = this.launcher.target();
      if (!t) return;
      untracked(() => {
        const first = this.sync.machines().find((m) => m.state === 'online') ?? this.sync.machines()[0];
        this.kind.set(t.kind ?? 'shell');
        this.machineId.set(t.machineId ?? first?.machine_id ?? '');
        this.where.set(t.where ?? 'new_space');
        this.spaceId.set(t.spaceId ?? this.spaces()[0]?.id ?? '');
        this.direction.set(t.direction ?? 'right');
        this.agentId.set(t.agentId ?? '');
        this.task = this.cwd = this.name = this.spaceName = '';
        this.error.set('');
        this.loadAgents();
      });
    });
    effect(() => {
      if (this.kind() === 'agent' && this.launcher.target()) untracked(() => this.loadAgents());
    });
    // Opened before the machine list arrived (a slow link, a fresh reload): pick the first online
    // machine once the list is in, instead of leaving Start disabled with "Choose a machine".
    effect(() => {
      const machines = this.sync.machines();
      if (!this.launcher.target()) return;
      untracked(() => {
        if (this.machineId()) return;
        const first = machines.find((m) => m.state === 'online') ?? machines[0];
        if (!first) return;
        this.machineId.set(first.machine_id);
        if (!this.spaceId()) this.spaceId.set(this.spaces()[0]?.id ?? '');
        this.loadAgents();
      });
    });
  }

  protected pickMachine(id: string) {
    this.machineId.set(id);
    this.spaceId.set(this.spaces()[0]?.id ?? '');
    if (this.where() === 'split') this.where.set('new_space');
    this.agentId.set('');
    this.loadAgents();
  }

  private async loadAgents() {
    const m = this.machine();
    if (!m || this.kind() !== 'agent') return;
    this.agents.set([]);
    this.agentsError.set('');
    try {
      const r = await this.hub.agents(m.machine_id, m.route === 'hub-core');
      const list = Object.entries(r.installed).map(([id, installed]) => ({ id, name: r.names[id] ?? id, installed: r.checked ? installed : null }));
      this.agents.set(list);
      if (!this.agentId()) this.agentId.set(list.find((a) => a.installed)?.id ?? '');
      if (!r.checked) this.agentsError.set('Could not check which agents are installed on this machine.');
    } catch (e) {
      this.agentsError.set((e as ApiError).unavailable ? 'This Hub cannot list agents for this machine yet.' : errorText(e));
    }
  }

  private place(): Place {
    const t = this.launcher.target()!;
    switch (this.where()) {
      case 'new_tab':
        return { new_tab: { space_id: this.spaceId(), tab_id: newDocId('tb'), tab_name: '', pane_id: newDocId('p') } };
      case 'split':
        return { split: { tab_id: t.tabId!, target_pane_id: t.paneId!, direction: this.direction(), pane_id: newDocId('p'), container_id: newDocId('s') } };
      case 'none':
        return { none: {} };
      default:
        return { new_space: { space_id: newDocId('sp'), name: this.spaceName.trim(), folder: this.cwd.trim(), tab_id: newDocId('tb'), tab_name: '', pane_id: newDocId('p') } };
    }
  }

  async start() {
    const m = this.machine();
    if (!m || this.blocked()) return;
    this.busy.set(true);
    this.error.set('');
    try {
      const phone = isPhone();
      const r = await this.store.start(m.machine_id, {
        kind: this.kind(),
        agent_id: this.kind() === 'agent' ? this.agentId() : undefined,
        task: this.task,
        cwd: this.cwd,
        name: this.name,
        cols: phone ? 60 : 120,
        rows: phone ? 30 : 36,
        place: this.place(),
      });
      this.launcher.close();
      if ('unknown' in r) {
        this.notices.show('The Hub could not confirm that the terminal started. It is not started again automatically: look for it under Unplaced before trying again.', 'warn', 12000);
        return;
      }
      const [coreId, address] = splitRef(r.ref);
      if (r.space_id && r.tab_id) this.router.navigate(['/spaces', m.machine_id, r.space_id, r.tab_id], { queryParams: { focus: address } });
      else this.router.navigate(['/t', coreId, address]);
    } catch (e) {
      this.error.set(errorText(e));
    } finally {
      this.busy.set(false);
    }
  }
}

export function splitRef(ref: string): [string, string] {
  const i = ref.indexOf('/');
  return i < 0 ? ['', ref] : [ref.slice(0, i), ref.slice(i + 1)];
}
