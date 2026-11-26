import { ChangeDetectionStrategy, Component, OnDestroy, computed, effect, inject, signal, untracked } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { ApiError } from '../core/api';
import { DisplayTextPipe, ago, displayText } from '../core/display';
import { HubApi } from '../core/hub';
import { Notices, errorText } from '../core/notices';
import { SyncService } from '../core/sync';
import { isAgent, machineDot, roleLabel, routeName, routeText } from '../core/terms';
import { Machine } from '../core/wire';
import { WorkspaceStore } from '../core/workspace-store';
import { Icon } from '../ui/icon';
import { machineIcon } from '../ui/space-tree';
import { ChipStatus, StatusChip } from '../ui/status-chip';

const CAPS: [string, string][] = [
  ['view', 'View'],
  ['layout_edit', 'Edit layout'],
  ['control', 'Control'],
  ['start', 'Start programs'],
  ['end', 'End terminals'],
  ['files', 'Files'],
  ['git', 'Git'],
  ['agent_answer', 'Answer agents'],
];

type MDialog =
  | { kind: 'rename'; m: Machine; name: string; error: string }
  | { kind: 'review'; m: Machine; preview: any; note: string }
  | { kind: 'rebind'; m: Machine; coreId: string; error: string }
  | { kind: 'merge'; m: Machine; into: string; preview: any; note: string }
  | { kind: 'forget'; m: Machine; error: string }
  | { kind: 'add'; target: string; name: string; confirmed: boolean; error: string; busy: boolean }
  | { kind: 'import'; preview: any; note: string; picks: Record<string, 'link' | 'add_to_hub' | 'ignore'>; fpr: Record<string, boolean>; error: string };

/**
 * Machines (contract PAGES MachinesPage; FigCraft "Mobile · Machines"): every machine with its
 * route, owner device, roots, capabilities, lease enforcement and versions; review, import,
 * merge, rebind, rename, forget, and adding an SSH machine on the Hub. Routes that later slices
 * add (S13) sit behind HubApi; a Hub without them says so instead of pretending.
 */
@Component({
  selector: 'rea-machines',
  imports: [FormsModule, RouterLink, DisplayTextPipe, Icon, StatusChip],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styles: [
    `
      .page-inner { max-width: 1100px; }
      .grid { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(340px, 100%), 1fr)); gap: 12px; }
      .m { padding: 16px; display: flex; flex-direction: column; gap: 12px; }
      .m.sel { border-color: var(--accent); }
      .m.attn { border-color: var(--attn-line); }
      .mrow { display: flex; align-items: center; gap: 10px; }
      .ic { width: 36px; height: 36px; border-radius: 9px; background: var(--control); color: var(--text2); display: inline-flex; align-items: center; justify-content: center; flex: 0 0 auto; }
      .nm { flex: 1 1 auto; min-width: 0; }
      .nm b { display: block; font-weight: 600; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      .nm span { display: block; font-size: 12.5px; color: var(--muted); overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      .caps { display: flex; flex-wrap: wrap; gap: 6px; }
      .caps .chip { height: 22px; font-size: 11.5px; }
      .acts { display: flex; flex-wrap: wrap; gap: 8px; }
      .honest { font-size: 13px; color: var(--attn-text); }
      .foot { color: var(--muted); font-size: 12.5px; }
      table.list td.mono { font-size: 12px; }
      .cand { display: flex; flex-direction: column; gap: 8px; padding: 10px 12px; border: 1px solid var(--line-card); border-radius: 10px; }
    `,
  ],
  template: `
    <div class="page">
      <div class="page-inner">
        <div class="page-title">
          <div class="grow"><h1>Machines</h1>
            <p class="muted" style="margin-top:6px">{{ online() }} online · {{ sync.machines().length }} in all · Hub {{ sync.hub()?.name | displayText: 40 }}</p></div>
          <rea-status-chip [status]="chip()" />
          <button type="button" class="btn" (click)="openImport()">Import from desktops…</button>
          <button type="button" class="btn primary" (click)="dialog.set({ kind: 'add', target: '', name: '', confirmed: false, error: '', busy: false })"><rea-icon name="plus" [size]="14" />Add SSH machine</button>
        </div>

        <div class="grid">
          @for (m of sync.machines(); track m.machine_id) {
            <article class="card m" [class.sel]="m.machine_id === selected()" [class.attn]="dot(m) === 'warn'" [attr.aria-label]="m.display_name">
              <div class="mrow">
                <span class="ic"><rea-icon [name]="icon(m)" /></span>
                <span class="nm"><b>{{ m.display_name | displayText: 40 }}</b><span>{{ roleLabel(m) }} · {{ routeName(m) }}@if (m.hostname) { · {{ m.hostname | displayText: 40 }} }</span></span>
                <span class="chip" [class]="'chip ' + chipTone(m)"><span class="dot" [class]="'dot ' + dot(m)"></span>{{ stateLabel(m) }}</span>
              </div>
              @if (routeText(m); as rt) { <div class="honest">{{ rt }}@if (m.why && m.state !== 'unreachable') { · {{ m.why | displayText: 80 }} }</div> }
              <dl class="facts">
                <dt>Last seen</dt><dd>{{ m.state === 'online' ? 'now' : ago(m.last_seen) }}@if (rtt(m); as r) { · {{ r }} ms }</dd>
                <dt>Spaces</dt><dd>{{ spaces(m) }} · {{ agents(m) }} agent{{ agents(m) === 1 ? '' : 's' }} running</dd>
                @if (m.owner_device) { <dt>Owner device</dt><dd>{{ deviceName(m.owner_device) | displayText: 40 }}</dd> }
                <dt>Control</dt><dd>{{ m.lease_enforced ? 'Enforced: one device at a time' : 'Shared input: its desktop does not enforce control' }}</dd>
                <dt>Versions</dt><dd class="mono">{{ versions(m) }}</dd>
                @if (m.roots.length) { <dt>Folders</dt><dd>@for (r of m.roots; track r.id) { <span class="mono">{{ r.label | displayText: 60 }}</span>@if (!$last) {, } }</dd> }
                @if (m.core_id) { <dt>Core id</dt><dd class="mono">{{ m.core_id.slice(0, 12) }}…</dd> }
              </dl>
              @if (m.route === 'connector') {
                <div class="caps" aria-label="What this desktop allows from the web">
                  @for (c of caps; track c[0]) { <span class="chip" [class.ok]="m.capabilities[c[0]] === true">{{ m.capabilities[c[0]] === true ? '' : 'No ' }}{{ c[1] }}</span> }
                </div>
              }
              <div class="acts">
                @if (m.state === 'pending_review') { <button type="button" class="btn attn" (click)="openReview(m)">Review…</button> }
                @if (m.state === 'identity_conflict') { <button type="button" class="btn attn" (click)="dialog.set({ kind: 'rebind', m, coreId: '', error: '' })">Rebind…</button> }
                <a class="btn sm" [routerLink]="['/spaces']">Spaces</a>
                @if (m.route === 'hub-ssh' && m.state !== 'online') { <button type="button" class="btn sm" (click)="reconnect(m)">Reconnect</button> }
                <button type="button" class="btn sm" (click)="dialog.set({ kind: 'rename', m, name: m.display_name, error: '' })">Rename</button>
                @if (others(m).length) { <button type="button" class="btn sm" (click)="openMerge(m)">Merge…</button> }
                @if (m.route !== 'hub-core') { <button type="button" class="btn danger sm" (click)="dialog.set({ kind: 'forget', m, error: '' })">Forget…</button> }
              </div>
            </article>
          } @empty {
            <div class="card empty">No machines yet. The Hub's own core appears once it is reachable. <a routerLink="/pair">Pair a desktop</a> or add an SSH machine.</div>
          }
        </div>
        <p class="foot">Paired desktops only dial out to the Hub; nothing on them listens for connections. Terminals keep running when this page is closed.</p>
      </div>
    </div>

    @if (dialog(); as d) {
      <div class="dialog-backdrop" (click)="dialog.set(null)">
        <div class="dialog" role="dialog" [attr.aria-label]="title(d)" (click)="$event.stopPropagation()">
          <h3>{{ title(d) }}</h3>
          @switch (d.kind) {
            @case ('rename') {
              <label class="field"><span>Name</span><input [(ngModel)]="d.name" maxlength="64" aria-label="Machine name" /></label>
              @if (d.error) { <div class="notice-box attn" role="alert">{{ d.error }}</div> }
              <div class="actions"><button type="button" class="btn" (click)="dialog.set(null)">Cancel</button><button type="button" class="btn primary" (click)="rename(d)">Save</button></div>
            }
            @case ('review') {
              <p class="hint">{{ d.m.display_name | displayText: 40 }} paired and waits for your review before the Hub shows its spaces and routes to it.</p>
              @if (d.preview; as p) {
                <dl class="facts">
                  <dt>Spaces</dt><dd>{{ p.spaces?.length ?? 0 }}@for (s of (p.spaces ?? []).slice(0, 6); track $index) { · {{ s.name | displayText: 30 }} }</dd>
                  <dt>Live terminals</dt><dd>{{ p.terminals_live ?? 0 }}</dd>
                  @if (p.duplicates?.length) { <dt>Possible duplicates</dt><dd>@for (x of p.duplicates; track $index) { <div>{{ machineName(x.machine_id) | displayText: 40 }} ({{ x.reason === 'same_core_id' ? 'same core' : 'same host name' }})</div> }</dd> }
                  @if (p.conflicting_space_names?.length) { <dt>Same space names</dt><dd>{{ p.conflicting_space_names.join(', ') | displayText: 120 }}</dd> }
                </dl>
              }
              @if (d.note) { <p class="hint">{{ d.note }}</p> }
              <div class="actions"><button type="button" class="btn" (click)="dialog.set(null)">Later</button><button type="button" class="btn primary" (click)="accept(d.m)">Accept</button></div>
            }
            @case ('rebind') {
              <p class="hint">{{ d.m.display_name | displayText: 40 }} came back with another core id (a reinstalled or wiped core). If it is the same computer, enter the core id it shows
                (desktop: Settings › Ecosystem; or <span class="mono">herdr-rea-connector status</span>). Otherwise forget it and pair the new one.</p>
              <label class="field"><span>New core id</span><input [(ngModel)]="d.coreId" class="mono" aria-label="New core id" autocomplete="off" /></label>
              @if (d.error) { <div class="notice-box attn" role="alert">{{ d.error }}</div> }
              <div class="actions"><button type="button" class="btn" (click)="dialog.set(null)">Cancel</button><button type="button" class="btn primary" [disabled]="!d.coreId.trim()" (click)="rebind(d)">Rebind</button></div>
            }
            @case ('merge') {
              <label class="field"><span>Merge into</span>
                <select [(ngModel)]="d.into" (ngModelChange)="mergePreview(d)" aria-label="Merge into">
                  @for (o of others(d.m); track o.machine_id) { <option [value]="o.machine_id">{{ o.display_name | displayText: 40 }}</option> }
                </select></label>
              @if (d.preview; as p) { <pre class="mono hint">{{ previewText(p) }}</pre> }
              @if (d.note) { <p class="hint">{{ d.note }}</p> }
              <div class="actions"><button type="button" class="btn" (click)="dialog.set(null)">Cancel</button><button type="button" class="btn primary" [disabled]="!d.preview" (click)="merge(d)">Merge</button></div>
            }
            @case ('forget') {
              <div class="notice-box bad">{{ d.m.display_name | displayText: 40 }} leaves this Hub's list. Nothing on the machine changes and its terminals keep running there.
                @if (d.m.route === 'connector') { Its desktop stays paired until you revoke its device in Settings › Devices. }</div>
              @if (d.error) { <div class="notice-box attn" role="alert">{{ d.error }}</div> }
              <div class="actions"><button type="button" class="btn" (click)="dialog.set(null)">Cancel</button><button type="button" class="btn danger-fill" (click)="forget(d)">Forget</button></div>
            }
            @case ('add') {
              <p class="hint">The Hub's own OpenSSH reaches the machine (its config, keys and known_hosts). Host keys are never accepted from here.</p>
              <label class="field"><span>SSH target</span><input [(ngModel)]="d.target" placeholder="ssh alias, user@host or user@host:port" aria-label="SSH target" /></label>
              <label class="field"><span>Name (optional)</span><input [(ngModel)]="d.name" maxlength="64" aria-label="Name" /></label>
              <label class="row"><input type="checkbox" [(ngModel)]="d.confirmed" /> I checked the machine's host key fingerprint with its owner</label>
              @if (d.error) { <div class="notice-box attn" role="alert">{{ d.error }}</div> }
              <div class="actions"><button type="button" class="btn" (click)="dialog.set(null)">Cancel</button>
                <button type="button" class="btn primary" [disabled]="!d.target.trim() || !d.confirmed || d.busy" (click)="add(d)">{{ d.busy ? 'Connecting…' : 'Add machine' }}</button></div>
            }
            @case ('import') {
              @if (d.note) { <p class="hint">{{ d.note }}</p> }
              @for (c of d.preview?.candidates ?? []; track c.sighting_id) {
                <div class="cand">
                  <div class="row"><b>{{ c.alias || c.host | displayText: 40 }}</b><span class="spacer"></span>
                    <span class="chip" [class.attn]="c.classification === 'possible'" [class.ok]="c.classification === 'certain'">{{ c.classification === 'certain' ? 'Same machine' : c.classification === 'possible' ? 'Possible duplicate' : 'New' }}</span></div>
                  <span class="hint mono">{{ c.target | displayText: 80 }} · seen by {{ c.seen_by | displayText: 40 }}</span>
                  <select [(ngModel)]="d.picks[c.sighting_id]" aria-label="What to do">
                    @if (c.match_machine_id) { <option value="link">Link to {{ machineName(c.match_machine_id) | displayText: 40 }}</option> }
                    <option value="add_to_hub">Add to the Hub</option>
                    <option value="ignore">Ignore</option>
                  </select>
                  @if (d.picks[c.sighting_id] === 'add_to_hub') { <label class="row"><input type="checkbox" [(ngModel)]="d.fpr[c.sighting_id]" /> I checked its host key fingerprint</label> }
                </div>
              }
              @if (d.error) { <div class="notice-box attn" role="alert">{{ d.error }}</div> }
              <div class="actions"><button type="button" class="btn" (click)="dialog.set(null)">Cancel</button>
                <button type="button" class="btn primary" [disabled]="!d.preview?.candidates?.length" (click)="commitImport(d)">Import</button></div>
            }
          }
        </div>
      </div>
    }
  `,
})
export class MachinesPage implements OnDestroy {
  protected sync = inject(SyncService);
  private store = inject(WorkspaceStore);
  private hub = inject(HubApi);
  private notices = inject(Notices);
  private route = inject(ActivatedRoute);
  private router = inject(Router);
  private params = toSignal(this.route.paramMap, { requireSync: true });
  protected selected = computed(() => this.params().get('machineId'));
  protected dialog = signal<MDialog | null>(null);
  protected now = signal(Date.now());
  private tick = setInterval(() => this.now.set(Date.now()), 15000);
  protected chip = computed<ChipStatus>(() => this.sync.state());
  protected online = computed(() => this.sync.machines().filter((m) => m.state === 'online').length);
  protected caps = CAPS;
  protected icon = machineIcon;
  protected dot = machineDot;
  protected roleLabel = roleLabel;
  protected routeName = routeName;
  protected routeText = routeText;

  constructor() {
    // /machines/:id scrolls to that card.
    effect(() => {
      const id = this.selected();
      if (id) untracked(() => setTimeout(() => document.querySelector('.m.sel')?.scrollIntoView({ block: 'center' }), 50));
    });
  }

  ngOnDestroy() {
    clearInterval(this.tick);
  }

  protected ago(ms: number | null) {
    return ago(ms, this.now());
  }

  protected rtt(m: Machine) {
    return this.sync.machineSync(m.machine_id)?.rtt_ms ?? null;
  }

  protected spaces(m: Machine) {
    return this.store.machine(m.machine_id)?.spaces.length ?? 0;
  }

  protected agents(m: Machine) {
    return (this.store.machine(m.machine_id)?.terminals ?? []).filter(isAgent).length;
  }

  protected deviceName(id: string) {
    return this.sync.devices().find((d) => d.device_id === id)?.name ?? id;
  }

  protected machineName(id: string) {
    return this.sync.machineById().get(id)?.display_name ?? id;
  }

  protected others(m: Machine) {
    return this.sync.machines().filter((o) => o.machine_id !== m.machine_id);
  }

  protected versions(m: Machine): string {
    return [m.core_version ? `herdr-core ${m.core_version}` : '', m.app_version ? `Herdr REA ${m.app_version}` : ''].filter(Boolean).join(' · ') || '—';
  }

  protected stateLabel(m: Machine): string {
    return m.state === 'online' ? 'Online' : displayText(m.state.replace(/_/g, ' '), 30).replace(/^./, (c) => c.toUpperCase());
  }

  protected chipTone(m: Machine): string {
    const d = machineDot(m);
    return d === 'ok' ? 'ok' : d === 'warn' ? 'attn' : d === 'bad' ? 'bad' : d === 'busy' ? 'info' : 'off';
  }

  protected title(d: MDialog): string {
    switch (d.kind) {
      case 'rename':
        return 'Rename machine';
      case 'review':
        return `Review ${displayText(d.m.display_name, 40)}`;
      case 'rebind':
        return 'Rebind to a new core';
      case 'merge':
        return `Merge ${displayText(d.m.display_name, 40)}`;
      case 'forget':
        return `Forget ${displayText(d.m.display_name, 40)}?`;
      case 'add':
        return 'Add an SSH machine to the Hub';
      case 'import':
        return 'Import machines your desktops know';
    }
  }

  protected previewText(p: unknown): string {
    return displayText(JSON.stringify(p, null, 1), 1200);
  }

  private unavailable(e: unknown, what: string): string {
    return e instanceof ApiError && e.unavailable ? `${what} is not available on this Hub yet.` : errorText(e);
  }

  protected async rename(d: Extract<MDialog, { kind: 'rename' }>) {
    try {
      await this.hub.renameMachine(d.m.machine_id, d.name.trim(), d.m.rev);
      this.dialog.set(null);
    } catch (e) {
      const err = e as ApiError;
      this.dialog.set({ ...d, error: err.code === 'rev_mismatch' ? 'It was changed on another device meanwhile. Your text is kept: save again to use it.' : errorText(e) });
    }
  }

  protected async openReview(m: Machine) {
    this.dialog.set({ kind: 'review', m, preview: null, note: 'Loading the preview…' });
    try {
      const p = await this.hub.reviewPreview(m.machine_id);
      this.dialog.set({ kind: 'review', m, preview: p, note: '' });
    } catch (e) {
      this.dialog.set({ kind: 'review', m, preview: null, note: this.unavailable(e, 'A preview of its spaces') + ' You can still accept it.' });
    }
  }

  protected async accept(m: Machine) {
    try {
      await this.hub.acceptReview(m.machine_id);
      this.dialog.set(null);
      this.notices.show(`${displayText(m.display_name, 40)} accepted.`, 'ok');
    } catch (e) {
      this.notices.error(e, 'Not accepted');
    }
  }

  protected async rebind(d: Extract<MDialog, { kind: 'rebind' }>) {
    try {
      await this.hub.rebind(d.m.machine_id, d.coreId.trim());
      this.dialog.set(null);
      this.notices.show('Rebound. Its link resumes with a fresh snapshot.', 'ok');
    } catch (e) {
      const err = e as ApiError;
      this.dialog.set({ ...d, error: err.code === 'not_held' ? 'That is not the core id this machine came back with.' : err.code === 'identity_conflict' ? 'Another machine holds that core id.' : errorText(e) });
    }
  }

  protected openMerge(m: Machine) {
    const into = this.others(m)[0]?.machine_id ?? '';
    const d: MDialog = { kind: 'merge', m, into, preview: null, note: '' };
    this.dialog.set(d);
    this.mergePreview(d);
  }

  protected async mergePreview(d: Extract<MDialog, { kind: 'merge' }>) {
    this.dialog.set({ ...d, preview: null, note: 'Loading the preview…' });
    try {
      const p = await this.hub.mergePreview(d.m.machine_id, d.into);
      this.dialog.set({ ...d, preview: p, note: '' });
    } catch (e) {
      this.dialog.set({ ...d, preview: null, note: this.unavailable(e, 'Merging machines') });
    }
  }

  protected async merge(d: Extract<MDialog, { kind: 'merge' }>) {
    try {
      await this.hub.merge(d.m.machine_id, d.into, d.m.rev);
      this.dialog.set(null);
      this.notices.show('Merged.', 'ok');
    } catch (e) {
      this.dialog.set({ ...d, note: errorText(e) });
    }
  }

  protected async forget(d: Extract<MDialog, { kind: 'forget' }>) {
    try {
      await this.hub.forgetMachine(d.m.machine_id);
      this.dialog.set(null);
      this.router.navigateByUrl('/machines');
    } catch (e) {
      this.dialog.set({ ...d, error: this.unavailable(e, 'Forgetting a machine') });
    }
  }

  protected async reconnect(m: Machine) {
    try {
      await this.hub.connectMachine(m.machine_id, m.core_name);
      this.notices.show('Reconnecting…', 'info');
    } catch (e) {
      this.notices.error(e, 'Not reconnected');
    }
  }

  protected async add(d: Extract<MDialog, { kind: 'add' }>) {
    this.dialog.set({ ...d, busy: true, error: '' });
    try {
      const r = await this.hub.addSshMachine(d.name.trim(), d.target.trim(), d.confirmed);
      this.dialog.set(null);
      this.notices.show(r.legacy ? 'Added through the Hub core. Its host key had to be trusted by the Hub already.' : 'Added.', 'ok');
    } catch (e) {
      const msg = errorText(e);
      this.dialog.set({ ...d, busy: false, error: /Host key verification failed/i.test(msg) ? "The machine's host key is not trusted by the Hub yet, or it changed. Check its fingerprint with the machine's owner, then connect once with ssh on the Hub's computer." : msg });
    }
  }

  protected async openImport() {
    const d: MDialog = { kind: 'import', preview: null, note: 'Loading what your desktops know…', picks: {}, fpr: {}, error: '' };
    this.dialog.set(d);
    try {
      const p = await this.hub.importPreview();
      const picks: Record<string, 'link' | 'add_to_hub' | 'ignore'> = {};
      for (const c of p?.candidates ?? []) picks[c.sighting_id] = c.match_machine_id ? 'link' : 'ignore';
      this.dialog.set({ ...d, preview: p, picks, note: p?.candidates?.length ? '' : 'Your desktops reported no other machines.' });
    } catch (e) {
      this.dialog.set({ ...d, note: this.unavailable(e, 'Importing machines from desktops') });
    }
  }

  protected async commitImport(d: Extract<MDialog, { kind: 'import' }>) {
    const items = Object.entries(d.picks).map(([sighting_id, action]) => ({ sighting_id, action, host_key_fpr_confirmed: action === 'add_to_hub' ? !!d.fpr[sighting_id] : undefined }));
    if (items.some((i) => i.action === 'add_to_hub' && !i.host_key_fpr_confirmed)) {
      this.dialog.set({ ...d, error: 'Confirm the host key fingerprint of every machine you add to the Hub.' });
      return;
    }
    try {
      await this.hub.importCommit(items);
      this.dialog.set(null);
      this.notices.show('Imported.', 'ok');
    } catch (e) {
      this.dialog.set({ ...d, error: errorText(e) });
    }
  }
}
