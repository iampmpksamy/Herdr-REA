import { NgTemplateOutlet } from '@angular/common';
import { ChangeDetectionStrategy, Component, OnDestroy, computed, effect, inject, signal, untracked, viewChildren } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { ApiError, isPhone } from '../core/api';
import { DisplayTextPipe, basename, displayText } from '../core/display';
import { newDocId } from '../core/ids';
import { LeaseService } from '../core/lease';
import { viewGet, viewSet } from '../core/local-view';
import { Notices, errorText } from '../core/notices';
import { SyncService } from '../core/sync';
import { STATE_TEXT, agentState, terminalAgent, terminalLabel } from '../core/terms';
import { LeaseInfo, Place, StreamMode, Terminals, TerminalView as TerminalRow, WorkspaceEdit } from '../core/wire';
import { PaneNode, leaves, terminalsUnder } from '../core/workspace-doc';
import { TabVM, WorkspaceStore } from '../core/workspace-store';
import { NameDialog, RemoveDialog } from '../ui/dialogs';
import { Icon } from '../ui/icon';
import { Launcher, splitRef, startBlocked } from '../ui/launcher';
import { LeaseBanner } from '../ui/lease-banner';
import { Palette } from '../ui/palette';
import { ChangesPanel, FilesPanel } from '../ui/panels';
import { PaneTree } from '../ui/pane-tree';
import { SpaceTree } from '../ui/space-tree';
import { ChipStatus, StatusChip } from '../ui/status-chip';
import { TerminalView } from '../ui/terminal-view';

/** A tab left behind keeps its sockets this long (contract: hidden tabs detach after 30 s). */
export const KEEP_HIDDEN_MS = 30_000;

type Dialog =
  | { kind: 'rename-space' | 'rename-tab' | 'set-folder'; title: string; initial: string; error: string; busy: boolean }
  | { kind: 'close-pane' | 'close-tab' | 'remove-space'; title: string; count: number; paneId?: string; tabId?: string }
  | { kind: 'move-tab'; title: string };

/**
 * One space, native-style (contract PAGES SpacePage; FigCraft "Web · Workspace", "Tablet",
 * "Mobile · Terminal"): the document's tabs and pane tree, a live terminal per visible pane,
 * the lease banner, edits as intents, Files and Changes. Focus and zoom stay in this browser.
 */
@Component({
  selector: 'rea-space',
  imports: [RouterLink, NgTemplateOutlet, DisplayTextPipe, Icon, PaneTree, TerminalView, LeaseBanner, NameDialog, RemoveDialog, FilesPanel, ChangesPanel, SpaceTree, StatusChip],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styleUrl: './space.css',
  templateUrl: './space.html',
})
export class SpacePage implements OnDestroy {
  private route = inject(ActivatedRoute);
  private router = inject(Router);
  protected sync = inject(SyncService);
  protected store = inject(WorkspaceStore);
  private leases = inject(LeaseService);
  private notices = inject(Notices);
  private launcher = inject(Launcher);
  private palette = inject(Palette);

  private params = toSignal(this.route.paramMap, { requireSync: true });
  private query = toSignal(this.route.queryParamMap, { requireSync: true });
  protected machineId = computed(() => this.params().get('machineId') ?? '');
  protected spaceId = computed(() => this.params().get('spaceId') ?? '');
  private tabParam = computed(() => this.params().get('tabId'));

  protected vm = computed(() => this.store.machine(this.machineId()));
  protected machine = computed(() => this.vm()?.machine ?? null);
  protected space = computed(() => this.vm()?.spaces.find((s) => s.id === this.spaceId()) ?? null);
  protected tab = computed<TabVM | null>(() => {
    const s = this.space();
    if (!s) return null;
    const want = this.tabParam() ?? viewGet<string>(`tab:${this.machineId()}:${s.id}`);
    return s.tabs.find((t) => t.id === want) ?? s.tabs[0] ?? null;
  });
  protected spaceIndex = computed(() => this.vm()?.spaces.findIndex((s) => s.id === this.spaceId()) ?? -1);
  protected terminals = computed(() => new Map((this.vm()?.terminals ?? []).map((t) => [t.address, t])));
  protected loading = computed(() => {
    const d = this.vm()?.doc;
    return !d || (d.loading && d.version < 0);
  });

  /** Why edits are off here, or '' (read-only document, offline machine, capability). */
  protected editBlocked = computed(() => {
    const vm = this.vm();
    if (!vm) return 'Unknown machine';
    const m = vm.machine;
    if (m.state !== 'online') return `${m.display_name} is ${m.state.replace(/_/g, ' ')}: the layout is shown as last synced`;
    if (!vm.doc) return 'The layout is not loaded yet';
    if (!vm.doc.decoded.understood) return 'This layout holds something this version does not understand, so the web leaves it as it is';
    if (!vm.doc.editable) return vm.doc.readOnlyReason === 'machine_offline' ? 'The machine is offline' : 'This layout is read-only on the web';
    if (m.route === 'connector' && m.capabilities?.layout_edit !== true) return `Layout edits from the web are off on ${m.display_name}`;
    return '';
  });
  protected startBlocked = computed(() => startBlocked(this.machine()));

  // ---- device-local view state ------------------------------------------------------------------
  protected phone = signal(isPhone());
  private focusByTab = signal<Record<string, string>>({});
  protected zoomed = signal(false);
  /** Tabs left behind, with the time they were left (kept mounted for 30 s). */
  private kept = signal<Record<string, number>>({});
  private keepTimer = setInterval(() => this.prune(), 5000);
  protected panel = signal<'files' | 'changes' | null>(null);
  protected menu = signal(false);
  protected dialog = signal<Dialog | null>(null);
  /** Stream modes reported by the mounted terminals (by address). */
  protected modes = signal<Record<string, { mode: StreamMode; lease: LeaseInfo | null }>>({});
  private terms = viewChildren(TerminalView);
  private media?: MediaQueryList;
  private onMedia = () => this.phone.set(isPhone());

  /** The tabs with mounted terminals: the shown one and those left less than 30 s ago. */
  protected mounted = computed(() => {
    const cur = this.tab()?.id;
    const kept = this.kept();
    return (this.space()?.tabs ?? []).filter((t) => t.id === cur || kept[t.id]);
  });

  protected focusId = computed(() => {
    const t = this.tab();
    return t ? this.focusOf(t) : null;
  });
  /** A tab's focused pane: as this browser left it, else its first terminal. */
  protected focusOf(t: TabVM): string | null {
    const ls = leaves(t.doc.root);
    const want = this.focusByTab()[t.id];
    return (ls.find((l) => l.id === want) ?? ls.find((l) => l.kind === 'terminal') ?? ls[0])?.id ?? null;
  }
  protected focusLeaf = computed<PaneNode | null>(() => {
    const t = this.tab();
    const id = this.focusId();
    return t ? (leaves(t.doc.root).find((l) => l.id === id) ?? null) : null;
  });
  protected focusTerminal = computed<TerminalRow | null>(() => {
    const l = this.focusLeaf();
    return l?.kind === 'terminal' ? (this.terminals().get(l.address) ?? null) : null;
  });
  protected focusMode = computed(() => {
    const t = this.focusTerminal();
    return t ? (this.modes()[t.address]?.mode ?? null) : null;
  });
  protected focusLease = computed(() => {
    const t = this.focusTerminal();
    if (!t) return null;
    return this.sync.leases()[t.ref] ?? t.lease ?? this.modes()[t.address]?.lease ?? null;
  });
  /** Phones and zoom show one pane at a time. */
  protected single = computed(() => this.phone() || this.zoomed());
  protected tabLeaves = (t: TabVM) => leaves(t.doc.root);

  protected needsHere = computed(() => (this.vm()?.terminals ?? []).filter((t) => agentState(t) === 'needs').length);
  protected workingHere = computed(() => (this.vm()?.terminals ?? []).filter((t) => agentState(t) === 'working').length);
  protected chip = computed<ChipStatus>(() => this.sync.state());
  protected agentsHere = computed(() =>
    this.sync
      .terminals()
      .filter((t) => t.state === 'live' && agentState(t) !== null)
      .map((t) => ({ t, state: agentState(t)!, where: this.store.locate(t.core_id, t.address) })),
  );
  protected stateText = STATE_TEXT;
  protected base = basename;

  constructor() {
    try {
      this.media = matchMedia('(max-width: 760px)');
      this.media.addEventListener('change', this.onMedia);
    } catch {}
    // Leaving a tab keeps its terminals for 30 s; remember the tab for this space.
    let last: string | null = null;
    effect(() => {
      const t = this.tab();
      const s = this.space();
      untracked(() => {
        if (last && last !== t?.id) this.kept.update((k) => ({ ...k, [last!]: Date.now() }));
        if (t) this.kept.update((k) => (k[t.id] ? Object.fromEntries(Object.entries(k).filter(([id]) => id !== t.id)) : k));
        last = t?.id ?? null;
        if (t && s) viewSet(`tab:${this.machineId()}:${s.id}`, t.id);
        if (t) this.zoomed.set(viewGet<boolean>(`zoom:${this.machineId()}:${t.id}`) === true);
      });
    });
    // ?focus=<address> (the launcher, deep links): focus that pane once, when it appears.
    let applied = '';
    effect(() => {
      const a = this.query().get('focus');
      const t = this.tab();
      if (!a || !t || applied === `${t.id}/${a}`) return;
      const leaf = leaves(t.doc.root).find((l) => l.kind === 'terminal' && l.address === a);
      if (leaf)
        untracked(() => {
          applied = `${t.id}/${a}`;
          this.focus(leaf.id);
        });
    });
    // The focused pane of each tab, as this browser last left it.
    effect(() => {
      const t = this.tab();
      if (t && !(t.id in untracked(this.focusByTab))) {
        const f = viewGet<string>(`focus:${this.machineId()}:${t.id}`);
        if (f) untracked(() => this.focusByTab.update((x) => ({ ...x, [t.id]: f })));
      }
    });
    // Commands of this page in the palette.
    effect(() => {
      const t = this.tab();
      const s = this.space();
      untracked(() =>
        this.palette.context.set(
          !s
            ? []
            : [
                { group: 'Space', label: 'Split right', hint: '', run: () => this.split('right') },
                { group: 'Space', label: 'Split down', hint: '', run: () => this.split('down') },
                { group: 'Space', label: 'New tab', hint: '', run: () => this.newTab() },
                { group: 'Space', label: 'Rename space', hint: '', run: () => this.ask('rename-space') },
                ...(t ? [{ group: 'Space', label: 'Rename tab', hint: '', run: () => this.ask('rename-tab') }] : []),
                { group: 'Space', label: 'Close pane', hint: '', run: () => this.ask('close-pane') },
                { group: 'Space', label: this.zoomed() ? 'Unzoom pane' : 'Zoom pane', hint: '', run: () => this.toggleZoom() },
                { group: 'Space', label: 'Files', hint: '', run: () => this.panel.set('files') },
                { group: 'Space', label: 'Changes', hint: '', run: () => this.panel.set('changes') },
              ],
        ),
      );
    });
  }

  ngOnDestroy() {
    clearInterval(this.keepTimer);
    this.media?.removeEventListener('change', this.onMedia);
    this.palette.context.set([]);
  }

  private prune() {
    const now = Date.now();
    const k = this.kept();
    if (Object.values(k).some((at) => now - at >= KEEP_HIDDEN_MS)) this.kept.set(Object.fromEntries(Object.entries(k).filter(([, at]) => now - at < KEEP_HIDDEN_MS)));
  }

  // ---- panes ------------------------------------------------------------------------------------

  protected focus(paneId: string) {
    const t = this.tab();
    if (!t) return;
    this.focusByTab.update((f) => ({ ...f, [t.id]: paneId }));
    viewSet(`focus:${this.machineId()}:${t.id}`, paneId);
  }

  protected toggleZoom() {
    const t = this.tab();
    if (!t) return;
    this.zoomed.update((z) => !z);
    viewSet(`zoom:${this.machineId()}:${t.id}`, this.zoomed() || null);
  }

  protected terminal(address: string): TerminalRow | null {
    return this.terminals().get(address) ?? null;
  }

  protected paneLabel(address: string): string {
    const t = this.terminal(address);
    return t ? terminalLabel(t) : address;
  }

  protected paneSub(address: string): string {
    const t = this.terminal(address);
    if (!t) return '';
    const a = terminalAgent(t);
    const st = agentState(t);
    return [a && st ? STATE_TEXT[st] : '', displayText(t.cwd ? basename(t.cwd) : '', 40)].filter(Boolean).join(' · ');
  }

  protected paneState(address: string) {
    const t = this.terminal(address);
    return t ? agentState(t) : null;
  }

  /** The control pill of a pane: "You control", "Observing · X controls", "Control is free". */
  protected control(address: string): { look: 'mine' | 'watch' | 'free' | 'none'; text: string } {
    const t = this.terminal(address);
    const m = this.modes()[address];
    const lease = (t && this.sync.leases()[t.ref]) ?? t?.lease ?? m?.lease ?? null;
    if (!m) return { look: 'none', text: '' };
    if (m.mode === 'control') return { look: 'mine', text: 'You control' };
    if (!lease?.holder) return { look: 'free', text: 'Control is free' };
    return { look: 'watch', text: `Observing · ${displayText(lease.holder.you ? 'your other window' : lease.holder.label, 40)} controls` };
  }

  protected onMode(address: string, e: { mode: StreamMode; lease: LeaseInfo | null }) {
    this.modes.update((m) => ({ ...m, [address]: e }));
  }

  private termView(address: string): TerminalView | undefined {
    return this.terms().find((v) => v.address() === address);
  }

  /** Take control in place over the pane's stream (REST when it has none). */
  protected async take(address?: string) {
    const t = address ? this.terminal(address) : this.focusTerminal();
    if (!t) return;
    const v = this.termView(t.address);
    if (v && v.state() === 'open') {
      v.take();
      return;
    }
    try {
      await this.leases.take(t.core_id, t.address);
    } catch (e) {
      this.notices.error(e, 'Not taken');
    }
  }

  protected release(address?: string) {
    const t = address ? this.terminal(address) : this.focusTerminal();
    if (t) this.termView(t.address)?.release();
  }

  protected setFit(f: 'keep' | 'reflow') {
    const t = this.focusTerminal();
    if (t) this.termView(t.address)?.setFit(f);
  }

  protected focusFit = computed(() => {
    const t = this.focusTerminal();
    return t ? (this.termView(t.address)?.fit() ?? 'reflow') : 'reflow';
  });

  // ---- edits (intents) ------------------------------------------------------------------------

  protected ask(kind: Dialog['kind'], paneId?: string) {
    const s = this.space();
    const t = this.tab();
    if (!s) return;
    this.menu.set(false);
    if (kind !== 'move-tab' && kind !== 'set-folder' && kind !== 'rename-space' && kind !== 'rename-tab' && this.editBlocked()) {
      this.notices.show(this.editBlocked(), 'warn');
      return;
    }
    switch (kind) {
      case 'rename-space':
        return this.dialog.set({ kind, title: 'Rename space', initial: this.rawSpaceName(), error: '', busy: false });
      case 'rename-tab':
        return t && this.dialog.set({ kind, title: 'Rename tab', initial: t.doc.name, error: '', busy: false });
      case 'set-folder':
        return this.dialog.set({ kind, title: 'Space folder', initial: s.folder, error: '', busy: false });
      case 'move-tab':
        return this.dialog.set({ kind, title: 'Move tab to another space' });
      case 'close-pane': {
        const leaf = paneId ? leaves(t!.doc.root).find((l) => l.id === paneId) : this.focusLeaf();
        if (!leaf || !t) return;
        return this.dialog.set({ kind, title: 'Close pane', count: leaf.kind === 'terminal' && this.terminal(leaf.address) ? 1 : 0, paneId: leaf.id, tabId: t.id });
      }
      case 'close-tab':
        return t && this.dialog.set({ kind, title: `Close tab ${t.name}`, count: this.liveCount(terminalsUnder(t.doc.root)), tabId: t.id });
      case 'remove-space':
        return this.dialog.set({ kind, title: `Remove space ${s.name}`, count: this.liveCount(s.terminals) });
    }
  }

  private liveCount(addresses: string[]): number {
    return addresses.filter((a) => this.terminal(a)).length;
  }

  private rawSpaceName(): string {
    const raw = this.vm()?.doc?.decoded.spaces.find((x) => x.id === this.spaceId());
    return raw?.name ?? '';
  }

  /** Name dialogs keep what was typed when the Hub refuses (name_changed, conflict). */
  protected async saveName(value: string) {
    const d = this.dialog();
    const s = this.space();
    const t = this.tab();
    if (!d || !s || !('initial' in d)) return;
    if (this.editBlocked()) {
      this.dialog.set({ ...d, initial: value, error: this.editBlocked() });
      return;
    }
    let edit: WorkspaceEdit;
    if (d.kind === 'rename-space') edit = { op: 'space.rename', space_id: s.id, name: value.trim(), expect_name: this.rawSpaceName() };
    else if (d.kind === 'rename-tab' && t) edit = { op: 'tab.rename', tab_id: t.id, name: value.trim(), expect_name: t.doc.name };
    else edit = { op: 'space.set_folder', space_id: s.id, folder: value.trim() };
    this.dialog.set({ ...d, initial: value, busy: true, error: '' });
    try {
      await this.store.edit(this.machineId(), [edit]);
      this.dialog.set(null);
    } catch (e) {
      this.dialog.set({ ...d, initial: value, busy: false, error: errorText(e) });
    }
  }

  protected async remove(how: Terminals) {
    const d = this.dialog();
    const s = this.space();
    if (!d || !s || !('count' in d)) return;
    this.dialog.set(null);
    let edit: WorkspaceEdit;
    if (d.kind === 'close-pane') edit = { op: 'pane.close', tab_id: d.tabId!, pane_id: d.paneId!, terminals: how };
    else if (d.kind === 'close-tab') edit = { op: 'tab.remove', tab_id: d.tabId!, terminals: how };
    else edit = { op: 'space.remove', space_id: s.id, terminals: how };
    try {
      await this.store.edit(this.machineId(), [edit], how === 'end' ? 'Ending terminals from this device needs your password' : undefined);
      this.notices.show(how === 'end' ? 'Ended.' : 'Closed. Its terminals keep running under Unplaced.', 'ok');
      if (d.kind === 'remove-space') this.router.navigateByUrl('/spaces');
      else if (d.kind === 'close-tab') this.router.navigate(['/spaces', this.machineId(), s.id]);
    } catch (e) {
      this.notices.error(e, 'Not changed');
    }
  }

  protected async moveTab(delta: number) {
    const s = this.space();
    const t = this.tab();
    if (!s || !t) return;
    this.menu.set(false);
    const i = s.tabs.findIndex((x) => x.id === t.id);
    const to = Math.max(0, Math.min(s.tabs.length - 1, i + delta));
    if (to === i) return;
    await this.apply([{ op: 'tab.move', tab_id: t.id, space_id: s.id, index: to }]);
  }

  protected async moveTabTo(spaceId: string) {
    const t = this.tab();
    if (!t || !spaceId) return;
    this.dialog.set(null);
    if (await this.apply([{ op: 'tab.move', tab_id: t.id, space_id: spaceId, index: 9999 }])) this.router.navigate(['/spaces', this.machineId(), spaceId, t.id]);
  }

  protected async moveSpace(delta: number) {
    const s = this.space();
    const vm = this.vm();
    if (!s || !vm) return;
    this.menu.set(false);
    const i = this.spaceIndex();
    const to = Math.max(0, Math.min(vm.spaces.length - 1, i + delta));
    if (to !== i) await this.apply([{ op: 'space.move', space_id: s.id, index: to }]);
  }

  private async apply(edits: WorkspaceEdit[]): Promise<boolean> {
    if (this.editBlocked()) {
      this.notices.show(this.editBlocked(), 'warn');
      return false;
    }
    try {
      await this.store.edit(this.machineId(), edits);
      return true;
    } catch (e) {
      this.notices.error(e, 'Not changed');
      return false;
    }
  }

  // ---- new terminals: splits and tabs start a shell where the space lives ----------------------

  protected async split(direction: 'right' | 'down', paneId?: string) {
    const t = this.tab();
    const target = paneId ?? this.focusId();
    if (!t || !target) return;
    this.menu.set(false);
    await this.startShell({ split: { tab_id: t.id, target_pane_id: target, direction, pane_id: newDocId('p'), container_id: newDocId('s') } });
  }

  protected async newTab() {
    const s = this.space();
    if (!s) return;
    this.menu.set(false);
    await this.startShell({ new_tab: { space_id: s.id, tab_id: newDocId('tb'), tab_name: '', pane_id: newDocId('p') } });
  }

  protected startAgent() {
    const t = this.tab();
    this.launcher.open({ kind: 'agent', machineId: this.machineId(), where: 'new_tab', spaceId: this.spaceId(), tabId: t?.id, paneId: this.focusId() ?? undefined });
  }

  private async startShell(place: Place) {
    const why = this.startBlocked() || this.editBlocked();
    if (why) {
      this.notices.show(why, 'warn');
      return;
    }
    const phone = this.phone();
    try {
      const r = await this.store.start(this.machineId(), { kind: 'shell', cwd: this.space()?.folder || undefined, cols: phone ? 60 : 100, rows: phone ? 30 : 30, place });
      if ('unknown' in r) {
        this.notices.show('The Hub could not confirm that the terminal started. It is not started again automatically: check Unplaced before trying again.', 'warn', 12000);
        return;
      }
      const [, address] = splitRef(r.ref);
      if (r.tab_id) this.router.navigate(['/spaces', this.machineId(), r.space_id ?? this.spaceId(), r.tab_id], { queryParams: { focus: address } });
    } catch (e) {
      this.notices.error(e, 'Not started');
    }
  }

  protected closed(address: string) {
    // The program ended: its pane stays in the layout until someone closes it.
    this.modes.update((m) => Object.fromEntries(Object.entries(m).filter(([a]) => a !== address)));
  }

  protected launcherOpen() {
    this.launcher.open({ kind: 'shell', machineId: this.machineId() });
  }

  protected paneLabel2(t: TerminalRow): string {
    const a = terminalAgent(t) || terminalLabel(t);
    const where = this.store.locate(t.core_id, t.address);
    const space = where ? this.store.space(where.machineId, where.spaceId)?.name : '';
    return space ? `${a} · ${space}` : a;
  }

  protected otherSpaces = computed(() => (this.vm()?.spaces ?? []).filter((s) => s.id !== this.spaceId()));

  protected errorText(e: unknown) {
    return e instanceof ApiError ? errorText(e) : String(e);
  }
}
