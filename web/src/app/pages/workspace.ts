import { Component, HostListener, OnDestroy, OnInit, computed, inject, signal, viewChildren } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { Router, RouterLink } from '@angular/router';
import { Api, ApiError } from '../core/api';
import { TerminalView } from '../ui/terminal-view';
import { ChangesPanel, FilesPanel, Root } from '../ui/panels';

export interface Term {
  address: string;
  name: string | null;
  cwd: string;
  state: string;
  status: { state?: string; app?: string; msg?: string } | null;
  title: string;
  argv0: string | null;
  foreground: string | null;
  labels: Record<string, string>;
  pid: number | null;
}
interface Agent {
  id: string;
  name: string;
  installed: boolean | null;
}
interface Group {
  machine: string;
  spaces: { name: string; terms: Term[] }[];
}

const POLL_MS = 4000;

@Component({
  selector: 'rea-workspace',
  imports: [FormsModule, RouterLink, TerminalView, FilesPanel, ChangesPanel],
  templateUrl: './workspace.html',
  styleUrl: './workspace.css',
})
export class WorkspacePage implements OnInit, OnDestroy {
  protected api = inject(Api);
  private router = inject(Router);
  private views = viewChildren(TerminalView);

  protected terms = signal<Term[]>([]);
  protected machines = signal<{ name: string; state?: string }[]>([]);
  protected roots = signal<Root[]>([]);
  protected tabs = signal<string[]>([]);
  protected active = signal<string | null>(null);
  protected split = signal<string | null>(null);
  protected panel = signal<'files' | 'changes' | null>(null);
  protected drawer = signal(false);
  protected error = signal('');
  protected launcher = signal(false);
  protected palette = signal(false);
  protected paletteQuery = signal('');
  protected agents = signal<Agent[]>([]);
  protected agentsChecked = signal(true);
  protected form = { kind: 'shell' as 'shell' | 'agent', machine: '', agent: '', task: '', cwd: '', name: '' };
  private timer?: ReturnType<typeof setInterval>;

  protected groups = computed<Group[]>(() => {
    const byMachine = new Map<string, Map<string, Term[]>>();
    for (const t of this.terms()) {
      const machine = t.address.includes('/') ? t.address.split('/')[0] : 'This computer';
      const space = t.labels?.['where']?.split(' / ')[0] || (t.labels?.['rea.client'] === 'web' ? 'Web' : 'Other');
      if (!byMachine.has(machine)) byMachine.set(machine, new Map());
      const spaces = byMachine.get(machine)!;
      spaces.set(space, [...(spaces.get(space) ?? []), t]);
    }
    return [...byMachine].map(([machine, spaces]) => ({ machine, spaces: [...spaces].map(([name, terms]) => ({ name, terms })) }));
  });
  /** Agents as herdr-core reports them; never inferred from the screen. */
  protected agentTerms = computed(() => this.terms().filter((t) => t.status));
  protected tabTerms = computed(() => this.tabs().map((a) => this.terms().find((t) => t.address === a) ?? ({ address: a } as Term)));
  protected paletteItems = computed(() => {
    const items: { label: string; hint: string; run: () => void }[] = [
      { label: 'New terminal', hint: 'Ctrl+Shift+T', run: () => this.openLauncher('shell') },
      { label: 'Start an agent', hint: '', run: () => this.openLauncher('agent') },
      { label: 'Toggle Files panel', hint: '', run: () => this.toggle('files') },
      { label: 'Toggle Changes panel', hint: '', run: () => this.toggle('changes') },
      { label: 'Split right', hint: '', run: () => this.splitRight() },
      { label: 'Find in terminal', hint: '', run: () => this.view(this.active())?.toggleSearch() },
      { label: 'Settings and sessions', hint: '', run: () => this.router.navigateByUrl('/admin') },
      { label: 'Sign out', hint: '', run: () => this.api.logout() },
      ...this.terms().map((t) => ({ label: `Open ${this.label(t)}`, hint: t.address, run: () => this.open(t.address) })),
    ];
    const f = this.paletteQuery().toLowerCase();
    return items.filter((i) => !f || i.label.toLowerCase().includes(f) || i.hint.toLowerCase().includes(f)).slice(0, 12);
  });

  async ngOnInit() {
    await this.refresh();
    try {
      this.roots.set((await this.api.get('/files/roots')).roots);
    } catch {}
    this.timer = setInterval(() => document.visibilityState === 'visible' && this.refresh(), POLL_MS);
  }

  ngOnDestroy() {
    clearInterval(this.timer);
  }

  async refresh() {
    try {
      const r = await this.api.get('/terminals');
      this.terms.set(r.terminals.filter((t: Term) => t.state === 'live'));
      this.machines.set(r.machines ?? []);
      this.error.set('');
      const live = new Set(this.terms().map((t) => t.address));
      // Tabs of terminals that no longer exist go away (their programs ended).
      this.tabs.update((tabs) => tabs.filter((a) => live.has(a)));
      if (this.active() && !live.has(this.active()!)) this.active.set(this.tabs()[0] ?? null);
    } catch (e) {
      const err = e as ApiError;
      if (err.status === 401) this.router.navigateByUrl('/login');
      else this.error.set(err.message);
    }
  }

  protected label(t: Term) {
    return t.name || t.status?.app || t.foreground || t.argv0?.split('/').pop() || t.address;
  }

  protected statusLabel(t: Term) {
    const s = t.status?.state;
    return s === 'blocked' ? 'Needs you' : s === 'working' ? 'Working' : s === 'done' ? 'Done' : s === 'idle' ? 'Idle' : s ? s : 'No status';
  }

  open(address: string) {
    if (!this.tabs().includes(address)) this.tabs.update((t) => [...t, address]);
    this.active.set(address);
    this.drawer.set(false);
    setTimeout(() => this.view(address)?.focus());
  }

  protected closeTab(address: string, e?: Event) {
    e?.stopPropagation();
    // Closing a tab only detaches; the program keeps running and stays in the sidebar.
    this.tabs.update((t) => t.filter((a) => a !== address));
    if (this.split() === address) this.split.set(null);
    if (this.active() === address) this.active.set(this.tabs().at(-1) ?? null);
  }

  protected async endTerminal(t: Term) {
    if (!confirm(`End ${this.label(t)}? Its program is stopped.`)) return;
    try {
      await this.api.del(`/terminals/${t.address}?confirm=end`);
      this.closeTab(t.address);
      this.refresh();
    } catch (e) {
      this.error.set((e as ApiError).message);
    }
  }

  protected splitRight() {
    const other = this.tabs().find((a) => a !== this.active());
    this.split.set(this.split() ? null : other ?? null);
  }

  protected toggle(p: 'files' | 'changes') {
    this.panel.set(this.panel() === p ? null : p);
  }

  private view(address: string | null) {
    return this.views().find((v) => v.address() === address);
  }

  protected async openLauncher(kind: 'shell' | 'agent') {
    this.form = { ...this.form, kind, task: '', name: '' };
    this.launcher.set(true);
    this.palette.set(false);
    await this.loadAgents();
  }

  protected async loadAgents() {
    try {
      const r = await this.api.get(`/agents${this.form.machine ? '?machine=' + encodeURIComponent(this.form.machine) : ''}`);
      this.agents.set(r.agents);
      this.agentsChecked.set(r.checked);
      if (!this.form.agent) this.form.agent = r.agents.find((a: Agent) => a.installed)?.id ?? '';
    } catch (e) {
      this.error.set((e as ApiError).message);
    }
  }

  protected async start() {
    const f = this.form;
    try {
      const r = await this.api.post('/terminals', {
        kind: f.kind,
        agent: f.kind === 'agent' ? f.agent : undefined,
        task: f.kind === 'agent' && f.task.trim() ? f.task : undefined,
        machine: f.machine || undefined,
        cwd: f.cwd.trim() || undefined,
        name: f.name.trim() || undefined,
      });
      this.launcher.set(false);
      await this.refresh();
      this.open(r.address);
    } catch (e) {
      this.error.set((e as ApiError).message);
    }
  }

  protected runPalette(i = 0) {
    const item = this.paletteItems()[i];
    this.palette.set(false);
    this.paletteQuery.set('');
    item?.run();
  }

  @HostListener('window:keydown', ['$event'])
  protected keys(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey;
    if ((mod && e.key.toLowerCase() === 'k') || (mod && e.shiftKey && e.key.toLowerCase() === 'p')) {
      e.preventDefault();
      this.palette.set(!this.palette());
    } else if (mod && e.shiftKey && e.key.toLowerCase() === 't') {
      e.preventDefault();
      this.openLauncher('shell');
    } else if (mod && e.shiftKey && e.key.toLowerCase() === 'f') {
      e.preventDefault();
      this.view(this.active())?.toggleSearch();
    } else if (e.key === 'Escape' && (this.palette() || this.launcher())) {
      this.palette.set(false);
      this.launcher.set(false);
    }
  }
}
