import { ChangeDetectionStrategy, Component, OnDestroy, computed, effect, inject, signal, untracked } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { Router, RouterLink } from '@angular/router';
import { ApiError, isPhone } from '../core/api';
import { DisplayTextPipe, ago, basename, elapsed } from '../core/display';
import { HubApi } from '../core/hub';
import { LeaseService, leaseSide } from '../core/lease';
import { Notices, errorText } from '../core/notices';
import { SyncService } from '../core/sync';
import { INBOX_KIND_TEXT, InboxButton, STATE_TEXT, agentName, agentState, inboxButtons, isAgent, terminalAgent } from '../core/terms';
import { InboxItem, TerminalView } from '../core/wire';
import { WorkspaceStore } from '../core/workspace-store';
import { Icon } from '../ui/icon';
import { Launcher, startBlocked } from '../ui/launcher';

interface Card {
  item: InboxItem;
  /** Derived from a terminal that reports "blocked" while the Hub has no inbox item for it. */
  derived: boolean;
  /** This browser session holds the terminal's lease (answers go out only from the holder). */
  you: boolean;
  agent: string;
  where: string;
  kind: string;
  buttons: InboxButton[];
  term: TerminalView | null;
}

/**
 * Agents (contract PAGES AgentsPage; FigCraft "Mobile · Agents"): Needs-you cards, running
 * agents, and starting one. Answers go once, never queued; no "Always" button exists (TM-24).
 */
@Component({
  selector: 'rea-agents',
  imports: [FormsModule, RouterLink, DisplayTextPipe, Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styles: [
    `
      .page-inner { max-width: 960px; }
      h1 + p { margin-top: 6px; }
      .lbl { font-size: 12px; font-weight: 600; letter-spacing: .06em; color: var(--label); text-transform: uppercase; margin: 0 4px 10px; }
      .cards { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(420px, 100%), 1fr)); gap: 12px; }
      .ncard { border-color: var(--attn-line); background: var(--attn-bg); padding: 14px 16px; display: flex; flex-direction: column; gap: 10px; }
      .ncard.done { border-color: var(--ok-line); background: var(--ok-bg); }
      .top { display: flex; align-items: center; gap: 8px; }
      .top b { color: var(--attn-text); flex: 1 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      .ncard.done .top b { color: var(--ok-text); }
      .since { font-size: 12px; color: var(--attn-soft); white-space: nowrap; }
      .where { font-size: 13px; color: var(--attn-soft); }
      .msg { font: 13px/1.5 var(--mono); color: var(--text); background: rgb(0 0 0 / 22%); border-radius: 8px; padding: 10px 12px; overflow-wrap: anywhere; }
      .acts { display: flex; gap: 8px; flex-wrap: wrap; }
      .acts .btn { flex: 0 1 auto; }
      .list { border-radius: 12px; border: 1px solid var(--line-card); background: var(--card); overflow: hidden; }
      .run { display: flex; align-items: center; gap: 12px; padding: 12px 14px; min-height: 60px; color: var(--text); border-top: 1px solid var(--line); }
      .run:first-child { border-top: 0; }
      .run:hover { background: var(--hover); color: var(--text); }
      .rt { flex: 1 1 auto; min-width: 0; }
      .rt b { display: block; font-weight: 600; }
      .rt span { display: block; font-size: 13px; color: var(--muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      .st { font-size: 12.5px; white-space: nowrap; color: var(--muted); }
      .st.working { color: var(--info-text); } .st.needs, .st.error { color: var(--attn-text); } .st.done { color: var(--ok-text); }
      .start { display: flex; flex-direction: column; gap: 12px; padding: 16px; }
      .provs { display: grid; grid-template-columns: repeat(auto-fill, minmax(150px, 1fr)); gap: 8px; }
      .provs .btn { justify-content: flex-start; height: 44px; }
    `,
  ],
  template: `
    <div class="page">
      <div class="page-inner">
        <div class="page-title">
          <div class="grow"><h1>Agents</h1>
            <p class="muted">{{ running().length }} running on {{ machinesWithAgents() }} machine{{ machinesWithAgents() === 1 ? '' : 's' }}</p></div>
        </div>

        <section aria-labelledby="nh">
          <h2 class="lbl" id="nh">Needs you</h2>
          <div class="cards">
            @for (c of cards(); track c.item.id) {
              <article class="card ncard" [class.done]="c.item.kind === 'done'" [attr.aria-label]="c.agent + ' ' + c.kind"
                       [attr.data-actions]="(c.item.actions ?? []).join(' ')" [attr.data-you]="c.you" [attr.data-derived]="c.derived">
                <div class="top"><span class="dot" [class]="c.item.kind === 'done' ? 'dot ok' : 'dot attn'"></span><b>{{ c.agent }} {{ c.kind }}</b><span class="since">{{ ago(c.item.since) }}</span></div>
                <div class="where">{{ c.where | displayText: 80 }}</div>
                @if (c.item.msg) { <div class="msg">{{ c.item.msg | displayText: 200 }}</div> }
                <div class="acts">
                  @for (b of c.buttons; track b.action) {
                    <button type="button" class="btn" [class.attn]="b.primary" [class.outline]="!b.primary" [disabled]="busy() === c.item.id" (click)="act(c, b)">{{ b.label }}</button>
                  }
                </div>
                @if (c.derived) { <p class="hint">Answer it in its terminal.</p> }
              </article>
            } @empty {
              <div class="card empty">Nothing needs you. Agents that ask for permission or have a question appear here.</div>
            }
          </div>
        </section>

        <section aria-labelledby="rh">
          <h2 class="lbl" id="rh">Running</h2>
          <div class="list">
            @for (t of running(); track t.ref) {
              <a class="run" [routerLink]="['/t', t.core_id, t.address]">
                <span class="dot" [class]="'dot ' + st(t)"></span>
                <span class="rt"><b>{{ name(t) }}</b><span>{{ sub(t) | displayText: 120 }}</span></span>
                <span class="st" [class]="'st ' + st(t)">{{ stText(t) }}</span>
                <rea-icon name="next" />
              </a>
            } @empty { <div class="empty">No agents are running.</div> }
          </div>
        </section>

        <section aria-labelledby="ah">
          <h2 class="lbl" id="ah">Start an agent</h2>
          <div class="card start">
            <label class="field"><span>Machine</span>
              <select [ngModel]="machineId()" (ngModelChange)="machineId.set($event)" aria-label="Machine">
                @for (m of sync.machines(); track m.machine_id) { <option [value]="m.machine_id">{{ m.display_name | displayText: 40 }}</option> }
              </select>
            </label>
            @if (blocked()) { <div class="notice-box attn">{{ blocked() }}</div> }
            @if (agentsNote()) { <p class="hint">{{ agentsNote() }}</p> }
            <div class="provs" role="group" aria-label="Agents installed on this machine">
              @for (a of installed(); track a.id) {
                <button type="button" class="btn" [disabled]="!!blocked()" (click)="start(a.id)"><rea-icon name="agents" [size]="15" />{{ a.name }}</button>
              } @empty { @if (!agentsNote()) { <span class="hint">Checking which agents are installed…</span> } }
            </div>
          </div>
        </section>
      </div>
    </div>
  `,
})
export class AgentsPage implements OnDestroy {
  protected sync = inject(SyncService);
  private store = inject(WorkspaceStore);
  private hub = inject(HubApi);
  private leases = inject(LeaseService);
  private notices = inject(Notices);
  private launcher = inject(Launcher);
  private router = inject(Router);
  protected now = signal(Date.now());
  private tick = setInterval(() => this.now.set(Date.now()), 15000);
  protected busy = signal<string | null>(null);
  protected machineId = signal('');
  protected installed = signal<{ id: string; name: string }[]>([]);
  protected agentsNote = signal('');
  protected blocked = computed(() => startBlocked(this.sync.machineById().get(this.machineId())));

  protected running = computed(() =>
    this.sync
      .terminals()
      .filter((t) => t.state === 'live' && isAgent(t))
      .sort((a, b) => (b.status_ms ?? b.created_ms) - (a.status_ms ?? a.created_ms)),
  );
  protected machinesWithAgents = computed(() => new Set(this.running().map((t) => t.machine_id)).size);

  protected cards = computed<Card[]>(() => {
    const phone = isPhone();
    const byRef = this.sync.terminalByRef();
    const out: Card[] = this.sync.inbox().map((item) => {
      const term = byRef.get(item.ref) ?? null;
      const you = leaseSide(term ? (this.sync.leases()[term.ref] ?? term.lease) : null) === 'you';
      return { item, derived: false, you, agent: agentName(item.app) || (term ? terminalAgent(term) : '') || 'An agent', where: this.where(item.machine_id, item.space_id, term), kind: INBOX_KIND_TEXT[item.kind] ?? item.kind, buttons: inboxButtons(item, you, phone), term };
    });
    const listed = new Set(out.map((c) => c.item.ref));
    // A blocked agent the Hub has no inbox item for (yet): still shown, with Open only.
    for (const t of this.sync.terminals()) {
      if (t.state !== 'live' || agentState(t) !== 'needs' || listed.has(t.ref)) continue;
      const where = this.store.locate(t.core_id, t.address);
      const item: InboxItem = { id: 'derived:' + t.ref, ref: t.ref, machine_id: t.machine_id, space_id: where?.spaceId ?? null, app: t.status?.app ?? null, kind: 'question', msg: t.status?.msg ?? '', title: t.status?.title ?? '', since: t.status_ms ?? t.created_ms, turn: t.turn, actions: ['open'] };
      out.push({ item, derived: true, you: false, agent: terminalAgent(t) || 'An agent', where: this.where(t.machine_id, item.space_id, t), kind: 'needs you', buttons: inboxButtons(item, false, phone), term: t });
    }
    return out;
  });

  constructor() {
    effect(() => {
      const ms = this.sync.machines();
      if (!this.machineId() && ms.length) untracked(() => this.machineId.set((ms.find((m) => !startBlocked(m)) ?? ms[0]).machine_id));
    });
    effect(() => {
      const id = this.machineId();
      if (id) untracked(() => this.loadAgents(id));
    });
  }

  ngOnDestroy() {
    clearInterval(this.tick);
  }

  private where(machineId: string, spaceId: string | null, t: TerminalView | null): string {
    const m = this.sync.machineById().get(machineId);
    const space = spaceId ? this.store.space(machineId, spaceId)?.name : '';
    return [space || (t?.cwd ? basename(t.cwd) : ''), m?.display_name].filter(Boolean).join(' · ');
  }

  private async loadAgents(id: string) {
    const m = this.sync.machineById().get(id);
    if (!m) return;
    this.installed.set([]);
    this.agentsNote.set('');
    try {
      const r = await this.hub.agents(m.machine_id, m.route === 'hub-core');
      if (this.machineId() !== id) return;
      this.installed.set(Object.entries(r.installed).filter(([, v]) => v === true).map(([aid]) => ({ id: aid, name: r.names[aid] || agentName(aid) || aid })));
      if (!r.checked) this.agentsNote.set('Could not check which agents are installed on this machine.');
      else if (!this.installed().length) this.agentsNote.set('No supported agent is installed on this machine.');
    } catch (e) {
      if (this.machineId() === id) this.agentsNote.set((e as ApiError).unavailable ? 'This Hub cannot list agents for this machine yet.' : errorText(e));
    }
  }

  protected ago(ms: number) {
    return ago(ms, this.now());
  }

  protected st(t: TerminalView) {
    return agentState(t) ?? 'idle';
  }

  protected stText(t: TerminalView): string {
    const s = agentState(t);
    if (s === 'working') return elapsed(t.status_ms ?? t.created_ms, this.now()) || 'working';
    if (s === 'unreported') return 'no status';
    return STATE_TEXT[s ?? ''] ?? '';
  }

  protected name(t: TerminalView) {
    return terminalAgent(t) || 'Agent';
  }

  protected sub(t: TerminalView): string {
    const where = this.store.locate(t.core_id, t.address);
    const space = where ? this.store.space(where.machineId, where.spaceId)?.name : basename(t.cwd);
    const m = this.sync.machineById().get(t.machine_id)?.display_name;
    const what = t.status?.msg || t.status?.title || '';
    return [space, m, what].filter(Boolean).join(' · ');
  }

  protected start(agentId: string) {
    this.launcher.open({ kind: 'agent', machineId: this.machineId(), agentId, where: 'new_space' });
  }

  protected async act(c: Card, b: InboxButton) {
    const [core, address] = [c.item.ref.slice(0, c.item.ref.indexOf('/')), c.item.ref.slice(c.item.ref.indexOf('/') + 1)];
    if (b.action === 'open') {
      this.router.navigate(['/t', core, address]);
      return;
    }
    if (b.confirm && !confirm(b.action === 'take' ? `Take control of ${c.agent} on ${c.where}? Then answer it in its terminal.` : `${b.label}: send this answer to ${c.agent} now? It cannot be taken back.`)) return;
    this.busy.set(c.item.id);
    try {
      if (b.action === 'mark_seen') {
        await this.hub.markSeen(c.item.id);
      } else if (b.action === 'take') {
        await this.leases.take(core, address);
        this.notices.show('You are in control. Answer it in its terminal or here.', 'ok');
        this.router.navigate(['/t', core, address]);
      } else {
        const epoch = c.term ? (this.sync.leases()[c.term.ref]?.epoch ?? c.term.lease?.epoch) : null;
        if (epoch === null || epoch === undefined) throw new Error('Take control first.');
        await this.hub.answer(c.item, b.action, epoch, c.item.since);
        this.notices.show(`Sent: ${b.label}.`, 'ok');
      }
    } catch (e) {
      this.notices.show(`Not sent: ${errorText(e)}`, 'error', 9000);
    } finally {
      this.busy.set(null);
    }
  }
}
