import { ChangeDetectionStrategy, Component, computed, inject } from '@angular/core';
import { RouterLink } from '@angular/router';
import { DisplayTextPipe, basename, displayText } from '../core/display';
import { SyncService } from '../core/sync';
import { INBOX_KIND_TEXT, STATE_TEXT, agentName, agentState, isAgent, machineDot, routeName, routeText, terminalAgent, terminalLabel } from '../core/terms';
import { TerminalView } from '../core/wire';
import { MachineVM, SpaceVM, WorkspaceStore } from '../core/workspace-store';
import { Icon } from '../ui/icon';
import { Launcher } from '../ui/launcher';
import { machineIcon } from '../ui/space-tree';
import { ChipStatus, StatusChip } from '../ui/status-chip';

/**
 * Spaces (contract PAGES; FigCraft "Mobile · Spaces"): every machine with its spaces, grouped
 * by document ids, and its unplaced terminals. The primary phone screen.
 */
@Component({
  selector: 'rea-spaces',
  imports: [RouterLink, DisplayTextPipe, Icon, StatusChip],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styles: [
    `
      .page-inner { max-width: 880px; }
      .head { display: flex; align-items: center; gap: 10px; }
      .head h1 { font-size: 26px; font-weight: 700; flex: 1 1 auto; }
      .add { width: 44px; height: 44px; border-radius: 10px; border: 1px solid var(--line2); background: var(--control); display: inline-flex; align-items: center; justify-content: center; color: var(--text); }
      .needs-banner { display: flex; align-items: center; gap: 12px; padding: 12px 14px; border-radius: 12px; border: 1px solid var(--attn-line); background: var(--attn-bg); color: var(--attn-text); min-height: 56px; }
      .needs-banner .t { flex: 1 1 auto; min-width: 0; }
      .needs-banner b { display: block; font-weight: 600; }
      .needs-banner .m { display: block; color: var(--attn-soft); font-size: 13px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      .mh { display: flex; align-items: center; gap: 8px; color: var(--label); font-size: 12px; font-weight: 600; letter-spacing: .06em; text-transform: uppercase; margin: 6px 4px 8px; }
      .mh .n { min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      .mh .r { font-weight: 500; letter-spacing: 0; text-transform: none; }
      .group { border-radius: 12px; border: 1px solid var(--line-card); background: var(--card); overflow: hidden; }
      .item { display: flex; align-items: center; gap: 12px; padding: 12px 14px; min-height: 64px; color: var(--text); border-top: 1px solid var(--line); }
      .item:first-child { border-top: 0; }
      .item:hover { background: var(--hover); color: var(--text); }
      .tile { width: 36px; height: 36px; border-radius: 9px; font-size: 15px; }
      .txt { flex: 1 1 auto; min-width: 0; }
      .txt b { display: block; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      .txt span { display: block; font-size: 13px; color: var(--muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      .chev { color: var(--label); }
      .un { background: var(--control); color: var(--muted); font: 600 13px var(--mono); }
      .empty-row { padding: 14px; color: var(--muted); font-size: 13px; }
      .foot { color: var(--muted); font-size: 12.5px; text-align: center; }
    `,
  ],
  template: `
    <div class="page">
      <div class="page-inner">
        <div class="head">
          <h1>Spaces</h1>
          <rea-status-chip [status]="chip()" />
          <button type="button" class="add" aria-label="New terminal" (click)="launcher.open({ kind: 'shell' })"><rea-icon name="plus" [size]="20" /></button>
        </div>

        @if (top(); as t) {
          <a class="needs-banner" [routerLink]="t.link" aria-label="Open the agent that needs you">
            <span class="dot attn lg"></span>
            <span class="t"><b>{{ t.agent }} needs you</b><span class="m">{{ t.where | displayText: 60 }}@if (t.msg) { · {{ t.msg | displayText: 120 }} }</span></span>
            <rea-icon name="next" />
          </a>
        }

        @for (m of tree(); track m.machine.machine_id) {
          <section [attr.aria-label]="m.machine.display_name">
            <div class="mh">
              <rea-icon [name]="icon(m.machine)" [size]="13" />
              <span class="n">{{ m.machine.display_name | displayText: 40 }}</span>
              <span class="r">· {{ routeText(m.machine) || routeName(m.machine) }}@if (rtt(m); as r) { · {{ r }} ms }</span>
              <span class="dot" [class]="'dot ' + dot(m.machine)" [attr.aria-label]="m.machine.state"></span>
            </div>
            <div class="group">
              @for (s of m.spaces; track s.id) {
                <a class="item" [routerLink]="['/spaces', m.machine.machine_id, s.id]">
                  <span class="tile" [style.background]="s.tile" aria-hidden="true">{{ s.initial }}</span>
                  <span class="txt"><b>{{ s.name }}</b><span>{{ spaceLine(m, s) }}</span></span>
                  @if (s.state) { <span class="dot" [class]="'dot ' + s.state" [attr.aria-label]="stateText[s.state]"></span> }
                  <rea-icon class="chev" name="next" />
                </a>
              }
              @for (t of m.unplaced; track t.ref) {
                <a class="item" [routerLink]="['/t', t.core_id, t.address]">
                  <span class="tile un" aria-hidden="true">›_</span>
                  <span class="txt"><b>{{ label(t) }}</b><span>Unplaced · {{ termLine(t) }}</span></span>
                  @if (state(t); as st) { <span class="dot" [class]="'dot ' + st" [attr.aria-label]="stateText[st]"></span> }
                  <rea-icon class="chev" name="next" />
                </a>
              }
              @if (!m.spaces.length && !m.unplaced.length) {
                <div class="empty-row">{{ emptyText(m) }}</div>
              }
            </div>
          </section>
        } @empty {
          <div class="card empty">No machines yet. The Hub's own core appears here once it is reachable; pair a desktop to add yours.
            <a routerLink="/pair">Pair a device</a></div>
        }
        <p class="foot">Terminals keep running when this page is closed.</p>
      </div>
    </div>
  `,
})
export class SpacesPage {
  private sync = inject(SyncService);
  private store = inject(WorkspaceStore);
  protected launcher = inject(Launcher);
  protected tree = this.store.tree;
  protected chip = computed<ChipStatus>(() => this.sync.state());
  protected icon = machineIcon;
  protected dot = machineDot;
  protected routeText = routeText;
  protected routeName = routeName;
  protected label = (t: TerminalView) => terminalLabel(t);
  protected state = agentState;
  protected stateText = STATE_TEXT;

  protected top = computed(() => {
    const i = this.sync.inbox().find((x) => x.kind !== 'done');
    if (i) {
      const k = i.ref.indexOf('/');
      const m = this.sync.machineById().get(i.machine_id);
      const space = i.space_id ? this.store.space(i.machine_id, i.space_id)?.name : '';
      return { agent: agentName(i.app) || 'An agent', where: [space, m?.display_name].filter(Boolean).join(' · ') + ' · ' + (INBOX_KIND_TEXT[i.kind] ?? ''), msg: i.msg, link: ['/t', i.ref.slice(0, k), i.ref.slice(k + 1)] };
    }
    // No inbox item (yet): an agent that reports "blocked" still needs you.
    const t = this.sync.terminals().find((x) => x.state === 'live' && agentState(x) === 'needs');
    if (!t) return null;
    const m = this.sync.machineById().get(t.machine_id);
    return { agent: terminalAgent(t) || 'An agent', where: m?.display_name ?? '', msg: t.status?.msg ?? '', link: ['/t', t.core_id, t.address] };
  });

  protected rtt(m: MachineVM): number | null {
    return this.sync.machineSync(m.machine.machine_id)?.rtt_ms ?? null;
  }

  protected spaceLine(m: MachineVM, s: SpaceVM): string {
    const tabs = `${s.tabs.length} tab${s.tabs.length === 1 ? '' : 's'}`;
    const live = s.terminals.map((a) => m.terminals.find((t) => t.address === a)).filter((t): t is TerminalView => !!t);
    const agent = live.find(isAgent);
    if (agent) return displayText(`${terminalAgent(agent)} ${STATE_TEXT[agentState(agent) ?? ''] ?? ''}`.trim(), 120);
    if (!live.length && s.terminals.length) return `${tabs} · detached`;
    return displayText([tabs, basename(s.folder)].filter(Boolean).join(' · '), 120);
  }

  protected termLine(t: TerminalView): string {
    const a = terminalAgent(t);
    return displayText([a ? `${a} ${STATE_TEXT[agentState(t) ?? ''] ?? ''}`.trim() : t.foreground?.name || basename(t.argv0) || '', t.address].filter(Boolean).join(' · '), 120);
  }

  protected emptyText(m: MachineVM): string {
    if (m.doc?.error) return m.doc.error;
    if (m.machine.state !== 'online') return `Nothing to show while it is ${m.machine.state.replace(/_/g, ' ')}.`;
    return 'No spaces yet. A new terminal starts one.';
  }
}
