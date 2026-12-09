import { ChangeDetectionStrategy, Component, OnDestroy, computed, inject, signal } from '@angular/core';
import { Router, RouterLink } from '@angular/router';
import { Api } from '../core/api';
import { DisplayTextPipe, ago, basename, displayText } from '../core/display';
import { viewGet } from '../core/local-view';
import { SyncService } from '../core/sync';
import { INBOX_KIND_TEXT, STATE_TEXT, agentName, agentState, deviceIconName, deviceType, isAgent, machineDot, roleLabel, routeName, routeText, terminalAgent } from '../core/terms';
import { Machine } from '../core/wire';
import { WorkspaceStore } from '../core/workspace-store';
import { Icon } from '../ui/icon';
import { Launcher, startBlocked } from '../ui/launcher';
import { machineIcon } from '../ui/space-tree';
import { ChipStatus, StatusChip } from '../ui/status-chip';

/** Home (contract PAGES Home; FigCraft "Web Hub · Ecosystem home"). */
@Component({
  selector: 'rea-home',
  imports: [RouterLink, DisplayTextPipe, Icon, StatusChip],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styleUrl: './home.css',
  templateUrl: './home.html',
})
export class HomePage implements OnDestroy {
  protected api = inject(Api);
  protected sync = inject(SyncService);
  private store = inject(WorkspaceStore);
  private launcher = inject(Launcher);
  private router = inject(Router);
  protected now = signal(Date.now());
  private tick = setInterval(() => this.now.set(Date.now()), 15000);

  protected greeting = computed(() => {
    const h = new Date(this.now()).getHours();
    return h < 5 ? 'Good evening' : h < 12 ? 'Good morning' : h < 18 ? 'Good afternoon' : 'Good evening';
  });
  protected agents = computed(() => this.sync.terminals().filter((t) => t.state === 'live' && isAgent(t)));
  protected running = computed(() => this.agents().filter((t) => agentState(t) !== 'idle' && agentState(t) !== 'unreported'));
  protected paired = computed(() => this.sync.devices().filter((d) => !d.revoked));
  protected needs = computed(() => this.sync.inbox().filter((i) => i.kind !== 'done'));
  protected top = computed(() => {
    const i = this.needs()[0];
    if (!i) return null;
    const m = this.sync.machineById().get(i.machine_id);
    const space = i.space_id ? this.store.space(i.machine_id, i.space_id)?.name : '';
    return { item: i, agent: agentName(i.app) || 'An agent', where: [space, m?.display_name].filter(Boolean).join(' · '), kind: INBOX_KIND_TEXT[i.kind] ?? i.kind };
  });
  protected machines = computed(() =>
    this.store.tree().map((vm) => {
      const s = this.sync.machineSync(vm.machine.machine_id);
      return {
        vm,
        m: vm.machine,
        icon: machineIcon(vm.machine),
        dot: machineDot(vm.machine),
        role: roleLabel(vm.machine),
        route: routeName(vm.machine),
        honest: routeText(vm.machine),
        rtt: s?.rtt_ms ?? null,
        spaces: vm.spaces.length,
        agents: vm.terminals.filter(isAgent).length,
      };
    }),
  );
  protected onlineCount = computed(() => this.sync.machines().filter((m) => m.state === 'online').length);
  protected recent = computed(() =>
    this.store
      .tree()
      .flatMap((vm) =>
        vm.spaces.map((s) => {
          const live = s.terminals.map((a) => vm.terminals.find((t) => t.address === a)).filter((t) => !!t);
          const agent = live.find((t) => isAgent(t!));
          return { s, machine: vm.machine, agent: agent ? terminalAgent(agent) : '', state: s.state, folder: s.folder };
        }),
      )
      .sort((a, b) => b.s.lastActive - a.s.lastActive)
      .slice(0, 6),
  );
  protected startReason = computed(() => {
    const ms = this.sync.machines();
    if (!ms.length) return 'No machine yet';
    return ms.some((m) => !startBlocked(m)) ? '' : startBlocked(ms[0]);
  });
  protected lastView = viewGet<string>('lastView');
  protected chip = computed<ChipStatus>(() => this.sync.state());
  protected stateText = STATE_TEXT;

  ngOnDestroy() {
    clearInterval(this.tick);
  }

  protected ago(ms: number | null | undefined) {
    return ago(ms, this.now());
  }

  protected base = basename;
  protected text = displayText;
  /** A phone or tablet reads as one (`Android 14 phone · SM-S921B`), with its icon, as in My devices. */
  protected deviceType = deviceType;
  protected deviceIcon = deviceIconName;
  protected isOnline = (d: { online: boolean }) => d.online;

  protected newTerminal() {
    this.launcher.open({ kind: 'shell' });
  }

  protected startAgent() {
    this.launcher.open({ kind: 'agent' });
  }

  protected resume() {
    if (this.lastView) this.router.navigateByUrl(this.lastView);
  }

  protected openNeeds() {
    const i = this.needs()[0];
    if (!i) return;
    const k = i.ref.indexOf('/');
    this.router.navigate(['/t', i.ref.slice(0, k), i.ref.slice(k + 1)]);
  }

  protected machineLine(m: Machine): string {
    return [roleLabel(m), m.core_version ? `herdr-core ${m.core_version}` : '', m.app_version ? `OpTermix ${m.app_version}` : ''].filter(Boolean).join(' · ');
  }
}
