import { NgTemplateOutlet } from '@angular/common';
import { ChangeDetectionStrategy, Component, OnDestroy, computed, effect, inject, signal, untracked } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, Router, RouterLink } from '@angular/router';
import { ApiError } from '../core/api';
import { DisplayTextPipe, ago, displayText } from '../core/display';
import { HubApi } from '../core/hub';
import { Notices, errorText } from '../core/notices';
import { SyncService } from '../core/sync';
import { hostKeyCells, keyTypeLabel } from '../core/hostkey';
import { ImportItemBody, addedNotice, changedCandidates, importItem } from '../core/machine-import';
import { connectorCommand, isAgent, machineDot, roleLabel, routeName, routeText } from '../core/terms';
import { HostKeyPreview, ImportAction, ImportCandidate, ImportPreview, Machine, MergePreview, ReviewPreview } from '../core/wire';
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

/** A host key check of one target: not asked, under way, shown, or failed (its message). */
type KeyState = { state: 'none' } | { state: 'checking' } | { state: 'shown'; key: HostKeyPreview } | { state: 'failed'; error: string };

/** What the owner picked for one import candidate (`later`: not in this commit). */
type Pick = ImportAction | 'later';

type MDialog =
  | { kind: 'rename'; m: Machine; name: string; error: string }
  | { kind: 'review'; m: Machine; preview: ReviewPreview | null; note: string }
  | { kind: 'rebind'; m: Machine; coreId: string; note: string; error: string }
  | { kind: 'merge'; m: Machine; into: string; preview: MergePreview | null; note: string }
  | { kind: 'forget'; m: Machine; error: string }
  | { kind: 'add'; target: string; name: string; key: KeyState; confirmed: boolean; error: string; busy: boolean }
  | {
      kind: 'import';
      preview: ImportPreview | null;
      note: string;
      picks: Record<string, Pick>;
      keys: Record<string, KeyState>;
      confirmed: Record<string, boolean>;
      errors: Record<string, string>;
      error: string;
      busy: boolean;
    };

/** The key shown for a check, if one is. */
function shownKey(k: KeyState | undefined): HostKeyPreview | null {
  return k?.state === 'shown' ? k.key : null;
}

/**
 * Machines (contract PAGES MachinesPage; FigCraft "Mobile · Machines"): every machine with its
 * route, owner device, roots, capabilities, lease enforcement and versions; review, import,
 * merge, rebind, rename, forget, and adding an SSH machine on the Hub. Routes that later slices
 * add (S13) sit behind HubApi; a Hub without them says so instead of pretending.
 */
@Component({
  selector: 'rea-machines',
  imports: [FormsModule, NgTemplateOutlet, RouterLink, DisplayTextPipe, Icon, StatusChip],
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
      .hk { display: flex; flex-direction: column; gap: 8px; }
      .hk .fpr { width: 236px; font-size: 17px; }
      .hk .fpr span { height: 40px; }
      .hk .full { font: 500 12px var(--mono); overflow-wrap: anywhere; color: var(--text2); }
      .tick { display: flex; align-items: center; gap: 10px; min-height: 44px; padding: 0 12px; border-radius: 10px; border: 1px solid var(--line2); background: var(--app); }
      .tick.on { border-color: var(--accent); background: var(--accent-bg); color: var(--accent-text); }
      .tick.off { opacity: .6; }
      ul.plain { margin: 0; padding-left: 18px; display: flex; flex-direction: column; gap: 4px; }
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
          <button type="button" class="btn primary" (click)="dialog.set({ kind: 'add', target: '', name: '', key: { state: 'none' }, confirmed: false, error: '', busy: false })"><rea-icon name="plus" [size]="14" />Add SSH machine</button>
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
                @if (m.state === 'identity_conflict') { <button type="button" class="btn attn" (click)="openRebind(m)">Rebind…</button> }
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
              <p class="hint">{{ d.m.display_name | displayText: 40 }} waits for your review before the Hub shows its spaces and routes to it. Accepting changes nothing on the machine.</p>
              @if (d.preview; as p) {
                <dl class="facts" aria-label="What accepting brings in">
                  <dt>Spaces</dt>
                  <dd>@if (p.spaces.length) { <ul class="plain">@for (s of p.spaces.slice(0, 12); track s.space_id) { <li>{{ (s.name || 'Unnamed space') | displayText: 40 }} · {{ s.tabs }} tab{{ s.tabs === 1 ? '' : 's' }} · {{ s.terminals }} terminal{{ s.terminals === 1 ? '' : 's' }}</li> }</ul>
                      @if (p.spaces.length > 12) { <span class="hint">and {{ p.spaces.length - 12 }} more</span> } } @else { {{ p.source === 'live' ? 'None' : 'Not known' }} }</dd>
                  <dt>Live terminals</dt><dd>{{ p.source === 'live' ? p.terminals_live : 'Not known' }}</dd>
                  <dt>Possible duplicates</dt>
                  <dd>@if (p.duplicates.length) { @for (x of p.duplicates; track x.machine_id) { <div>{{ machineName(x.machine_id) | displayText: 40 }} ({{ x.reason === 'same_core_id' ? 'same core: it may be an older record of this machine' : 'same host name, another core: never merged automatically' }})</div> } } @else { None }</dd>
                  @if (p.conflicting_space_names.length) { <dt>Space names used elsewhere</dt><dd>{{ p.conflicting_space_names.join(', ') | displayText: 120 }}</dd> }
                  <dt>Shared preferences</dt>
                  <dd>@if (!p.prefs_known) { Not known (this machine does not share preferences, or did not say) }
                    @else if (!p.prefs_differences.length) { The same as the Hub }
                    @else { <ul class="plain">@for (x of p.prefs_differences; track x.key) { <li><span class="mono">{{ x.key }}</span>: here {{ prefText(x.here) | displayText: 40 }}, Hub {{ prefText(x.hub) | displayText: 40 }}</li> }</ul>
                      <span class="hint">After you accept, a key set only here goes to the Hub; one set differently on both is listed on that desktop to choose. Nothing is chosen silently.</span> }</dd>
                </dl>
                @if (p.read_only_reason) { <p class="hint">Its layout holds something this version does not understand: it shows read-only on the web.</p> }
                @if (p.note) { <p class="hint">{{ p.note | displayText: 200 }}</p> }
              }
              @if (d.note) { <p class="hint">{{ d.note }}</p> }
              <div class="actions"><button type="button" class="btn" (click)="dialog.set(null)">Later</button><button type="button" class="btn primary" (click)="accept(d.m)">Accept</button></div>
            }
            @case ('rebind') {
              @if (d.m.route === 'hub-ssh') {
                <p class="hint">Another core answers at {{ d.m.display_name | displayText: 40 }} now (its core was wiped or reinstalled). If it is the same server, rebind it: the Hub adds
                  its SSH name again on the Hub core and follows the new core. Its host key must still be the one the Hub trusts; a changed key is refused.
                  Otherwise forget it and add the server again.</p>
              } @else {
                <p class="hint">{{ d.m.display_name | displayText: 40 }} came back with another core id (a reinstalled or wiped core). If it is the same computer, enter the core id it shows
                  (desktop: Settings › Ecosystem; or <span class="mono">{{ connectorCmd(d.m.app_version) }} status</span>). Otherwise forget it and pair the new one.</p>
              }
              <label class="field"><span>New core id</span><input [ngModel]="d.coreId" (ngModelChange)="dialog.set({ kind: 'rebind', m: d.m, coreId: $event, note: '', error: d.error })" class="mono" aria-label="New core id" autocomplete="off" /></label>
              @if (d.note) { <p class="hint">{{ d.note }}</p> }
              @if (d.error) { <div class="notice-box attn" role="alert">{{ d.error }}</div> }
              <div class="actions"><button type="button" class="btn" (click)="dialog.set(null)">Cancel</button><button type="button" class="btn primary" [disabled]="!d.coreId.trim()" (click)="rebind(d)">Rebind</button></div>
            }
            @case ('merge') {
              <p class="hint">For an old record of the same machine (re-added under another name, or a desktop paired again): the machine you merge into keeps its name, route and core; this record is forgotten and its core history moves there. Nothing on either machine changes.</p>
              <label class="field"><span>Merge into</span>
                <select [(ngModel)]="d.into" (ngModelChange)="mergePreview(d)" aria-label="Merge into">
                  @for (o of others(d.m); track o.machine_id) { <option [value]="o.machine_id">{{ o.display_name | displayText: 40 }}</option> }
                </select></label>
              @if (d.preview; as p) {
                @if (p.refused; as r) { <div class="notice-box attn" role="alert">{{ r.message | displayText: 200 }}</div> }
                @else {
                  <dl class="facts" aria-label="What merging does">
                    <dt>Forgotten</dt><dd>{{ p.machine.display_name | displayText: 40 }}</dd>
                    <dt>Kept</dt><dd>{{ p.into.display_name | displayText: 40 }} ({{ routeName(p.into) }})</dd>
                    <dt>Core history moved</dt><dd class="mono">@for (c of p.cores_moved; track c) { {{ c.slice(0, 12) }}… } @empty { — }</dd>
                    @if (p.alias_removed) { <dt>Hub SSH name removed</dt><dd class="mono">{{ p.alias_removed | displayText: 40 }}</dd> }
                    @if (p.sightings_dropped || p.sightings_relinked) { <dt>Sightings</dt><dd>{{ p.sightings_dropped }} dropped · {{ p.sightings_relinked }} relinked</dd> }
                  </dl>
                }
              }
              @if (d.note) { <p class="hint">{{ d.note }}</p> }
              <div class="actions"><button type="button" class="btn" (click)="dialog.set(null)">Cancel</button><button type="button" class="btn primary" [disabled]="!d.preview?.allowed" (click)="merge(d)">Merge</button></div>
            }
            @case ('forget') {
              <div class="notice-box bad">{{ d.m.display_name | displayText: 40 }} leaves this Hub's list. Nothing on the machine changes and its terminals keep running there.
                @if (d.m.route === 'connector') { Its desktop stays paired: if it connects again, this machine comes back for your review. Revoke its device in Settings › Devices to remove it for good. }
                @if (d.m.route === 'hub-ssh') { The Hub's core forgets its SSH name. }</div>
              @if (d.error) { <div class="notice-box attn" role="alert">{{ d.error }}</div> }
              <div class="actions"><button type="button" class="btn" (click)="dialog.set(null)">Cancel</button><button type="button" class="btn danger-fill" (click)="forget(d)">Forget</button></div>
            }
            @case ('add') {
              <p class="hint">The Hub's own OpenSSH reaches the machine (its config, keys and known_hosts). Check its host key, compare the fingerprint with what the machine shows (<span class="mono">ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub</span>), then confirm it.</p>
              <label class="field"><span>SSH target</span><input [ngModel]="d.target" (ngModelChange)="setTarget(d, $event)" placeholder="ssh alias, user@host or user@host:port" aria-label="SSH target" /></label>
              <label class="field"><span>Name (optional)</span><input [(ngModel)]="d.name" maxlength="32" aria-label="Name" placeholder="a-z, 0-9, . _ -" /></label>
              <div><button type="button" class="btn sm" [disabled]="!d.target.trim() || d.key.state === 'checking'" (click)="checkKey(d)">{{ d.key.state === 'checking' ? 'Reading its host key…' : 'Check host key' }}</button></div>
              <ng-container *ngTemplateOutlet="hostKeyTpl; context: { k: d.key }" />
              <label class="tick" [class.on]="d.confirmed" [class.off]="!confirmable(d.key)">
                <input type="checkbox" [checked]="d.confirmed" [disabled]="!confirmable(d.key)" (change)="setConfirmed(d, $any($event.target).checked)" aria-label="The machine shows the same fingerprint" />
                The machine shows the same fingerprint
              </label>
              @if (d.error) { <div class="notice-box attn" role="alert">{{ d.error }}</div> }
              <div class="actions"><button type="button" class="btn" (click)="dialog.set(null)">Cancel</button>
                <button type="button" class="btn primary" [disabled]="!d.target.trim() || d.busy || !(d.confirmed && confirmable(d.key))" (click)="add(d)">{{ d.busy ? 'Connecting…' : 'Add machine' }}</button></div>
            }
            @case ('import') {
              @if (d.note) { <p class="hint">{{ d.note }}</p> }
              @if (d.preview; as p) { <p class="hint">{{ p.answered }} of {{ p.asked }} online desktop{{ p.asked === 1 ? '' : 's' }} answered. Machines are matched by core id only; a host name match is a hint, never merged automatically.</p> }
              @for (c of d.preview?.candidates ?? []; track c.sighting_id) {
                <div class="cand" [attr.aria-label]="'Candidate ' + c.alias">
                  <div class="row"><b>{{ c.alias || c.host | displayText: 40 }}</b><span class="spacer"></span>
                    <span class="chip" [class.attn]="c.classification === 'possible'" [class.ok]="c.classification === 'certain'">{{ classText(c) }}</span></div>
                  <span class="hint"><span class="mono">{{ c.target | displayText: 80 }}</span> · host {{ c.host | displayText: 40 }} · listed by {{ machineName(c.seen_by) | displayText: 40 }}</span>
                  @if (c.classification === 'certain' && c.match_machine_id) { <span class="hint">The same core as {{ machineName(c.match_machine_id) | displayText: 40 }}: the same machine, seen from that desktop.</span> }
                  @if (c.classification === 'possible' && c.match_machine_id) { <span class="hint">Same host name as {{ machineName(c.match_machine_id) | displayText: 40 }}, but another core: it is a different core on that host, or that machine was reinstalled. It stays separate unless you merge it later.</span> }
                  <select [ngModel]="d.picks[c.sighting_id]" (ngModelChange)="setPick(d, c.sighting_id, $event)" aria-label="What to do">
                    <option value="later">Decide later</option>
                    @if (c.classification === 'certain' && c.match_machine_id) { <option value="link">It is {{ machineName(c.match_machine_id) | displayText: 40 }}</option> }
                    @if (c.classification !== 'certain' && c.addable) { <option value="add_to_hub">Add to the Hub</option> }
                    <option value="ignore">Ignore</option>
                  </select>
                  @if (d.picks[c.sighting_id] === 'add_to_hub') {
                    <div><button type="button" class="btn sm" [disabled]="d.keys[c.sighting_id]?.state === 'checking'" (click)="checkCandidateKey(d, c)">{{ d.keys[c.sighting_id]?.state === 'checking' ? 'Reading its host key…' : 'Check host key' }}</button></div>
                    <ng-container *ngTemplateOutlet="hostKeyTpl; context: { k: d.keys[c.sighting_id] ?? { state: 'none' } }" />
                    <label class="tick" [class.on]="d.confirmed[c.sighting_id]" [class.off]="!confirmable(d.keys[c.sighting_id])">
                      <input type="checkbox" [checked]="!!d.confirmed[c.sighting_id]" [disabled]="!confirmable(d.keys[c.sighting_id])" (change)="setCandidateConfirmed(d, c.sighting_id, $any($event.target).checked)" aria-label="The machine shows the same fingerprint" />
                      The machine shows the same fingerprint
                    </label>
                  }
                  @if (d.errors[c.sighting_id]) { <div class="notice-box attn" role="alert">{{ d.errors[c.sighting_id] | displayText: 300 }}</div> }
                </div>
              }
              @if (d.error) { <div class="notice-box attn" role="alert">{{ d.error }}</div> }
              <div class="actions"><button type="button" class="btn" (click)="dialog.set(null)">Close</button>
                <button type="button" class="btn primary" [disabled]="!picked(d) || d.busy" (click)="commitImport(d)">{{ d.busy ? 'Working…' : 'Apply' }}</button></div>
            }
          }
        </div>
      </div>
    }

    <ng-template #hostKeyTpl let-k="k">
      @if (k.state === 'shown') {
        <div class="hk" aria-label="Host key">
          <div class="hint">{{ keyType(k.key.key_type) }} host key of <span class="mono">{{ k.key.known_as | displayText: 60 }}</span></div>
          <div class="fpr" role="img" [attr.aria-label]="'Fingerprint ' + k.key.fingerprint">@for (c of cells(k.key.fingerprint); track $index) { <span>{{ c }}</span> }</div>
          <div class="full">{{ k.key.fingerprint }}</div>
          @switch (k.key.trust) {
            @case ('trusted') { <span class="hint">The Hub already trusts this key.</span> }
            @case ('unknown') { <span class="hint">New to the Hub: confirming it adds this key to the Hub's known_hosts.</span> }
            @case ('changed') { <div class="notice-box bad" role="alert">The Hub already trusts another key for this machine (@for (x of k.key.known; track x.fingerprint) {<span class="mono">{{ x.fingerprint }}</span> }). A changed host key is refused and never replaced from here.</div> }
          }
        </div>
      } @else if (k.state === 'failed') {
        <div class="notice-box attn" role="alert">{{ k.error | displayText: 300 }}</div>
      }
    </ng-template>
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
  protected connectorCmd = connectorCommand;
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
    return [m.core_version ? `herdr-core ${m.core_version}` : '', m.app_version ? `OpTermix ${m.app_version}` : ''].filter(Boolean).join(' · ') || '—';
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

  protected cells = hostKeyCells;
  protected keyType = keyTypeLabel;

  /** A fingerprint is shown and the Hub would take it (not a changed key). */
  protected confirmable(k: KeyState | undefined): boolean {
    const key = shownKey(k);
    return !!key && key.trust !== 'changed';
  }

  protected prefText(v: unknown): string {
    return v === null || v === undefined ? 'not set' : typeof v === 'string' ? v : JSON.stringify(v);
  }

  protected classText(c: ImportCandidate): string {
    return c.classification === 'certain' ? 'Same core' : c.classification === 'possible' ? 'Possible duplicate' : 'New';
  }

  protected picked(d: Extract<MDialog, { kind: 'import' }>): boolean {
    return Object.values(d.picks).some((p) => p !== 'later');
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

  /** The Rebind dialog starts with the core id the machine waits for (the Hub knows it). */
  protected async openRebind(m: Machine) {
    this.dialog.set({ kind: 'rebind', m, coreId: '', note: 'Reading the core id it waits for…', error: '' });
    let core: string | null = null;
    try {
      core = await this.hub.pendingCoreId(m.machine_id);
    } catch {
      core = null;
    }
    const cur = this.dialog();
    if (cur?.kind !== 'rebind' || cur.m.machine_id !== m.machine_id) return;
    this.dialog.set({
      ...cur,
      coreId: cur.coreId || core || '',
      note: core ? 'This is the core id that answers there now: the Hub read it from the machine.' : 'The Hub does not know the new core id: enter it.',
    });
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
    if (!d.preview?.allowed) return;
    try {
      await this.hub.merge(d.m.machine_id, d.into, d.preview.machine.rev);
      this.dialog.set(null);
      this.notices.show('Merged.', 'ok');
    } catch (e) {
      this.dialog.set({ ...d, note: errorText(e) });
    }
  }

  protected async forget(d: Extract<MDialog, { kind: 'forget' }>) {
    try {
      const r = await this.hub.forgetMachine(d.m.machine_id);
      this.dialog.set(null);
      this.notices.show(r?.returns_on_connect ? `${displayText(d.m.display_name, 40)} forgotten. Its desktop is still paired: it comes back for review when it connects.` : `${displayText(d.m.display_name, 40)} forgotten.`, 'ok');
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

  /** A new target: the key shown was another target's, so nothing is confirmed any more. (Every
   *  change goes through the dialog signal: the page is zoneless and OnPush.) */
  protected setTarget(d: Extract<MDialog, { kind: 'add' }>, target: string) {
    const other = target.trim() !== d.target.trim();
    this.dialog.set(other ? { ...d, target, key: { state: 'none' }, confirmed: false } : { ...d, target });
  }

  protected setConfirmed(d: Extract<MDialog, { kind: 'add' }>, on: boolean) {
    this.dialog.set({ ...d, confirmed: on && this.confirmable(d.key) });
  }

  protected setPick(d: Extract<MDialog, { kind: 'import' }>, id: string, pick: Pick) {
    this.dialog.set({ ...d, picks: { ...d.picks, [id]: pick } });
  }

  protected setCandidateConfirmed(d: Extract<MDialog, { kind: 'import' }>, id: string, on: boolean) {
    this.dialog.set({ ...d, confirmed: { ...d.confirmed, [id]: on && this.confirmable(d.keys[id]) } });
  }

  protected async checkKey(d: Extract<MDialog, { kind: 'add' }>) {
    const target = d.target.trim();
    this.dialog.set({ ...d, key: { state: 'checking' }, confirmed: false, error: '' });
    try {
      const key = await this.hub.hostKey(target);
      const cur = this.dialog();
      if (cur?.kind === 'add' && cur.target.trim() === target) this.dialog.set({ ...cur, key: { state: 'shown', key }, confirmed: false });
    } catch (e) {
      const cur = this.dialog();
      if (cur?.kind !== 'add') return;
      this.dialog.set({ ...cur, key: { state: 'failed', error: this.unavailable(e, 'Checking host keys (and so adding SSH machines)') } });
    }
  }

  protected async add(d: Extract<MDialog, { kind: 'add' }>) {
    const key = shownKey(d.key);
    if (!(key && d.confirmed && key.trust !== 'changed')) return;
    this.dialog.set({ ...d, busy: true, error: '' });
    try {
      const machine = await this.hub.addSshMachine(d.name.trim(), d.target.trim(), key.fingerprint);
      this.dialog.set(null);
      // S13 review round 2: "Added." only for a machine the Hub uses now; a held one says why.
      const n = addedNotice(machine);
      this.notices.show(n.text, n.tone);
    } catch (e) {
      const err = e as ApiError;
      const msg = errorText(e);
      // The key changed since it was shown: it must be checked (and confirmed) again.
      const again = err?.code === 'fingerprint_mismatch' || err?.code === 'host_key_changed';
      this.dialog.set({
        ...d,
        busy: false,
        key: again ? { state: 'none' } : d.key,
        confirmed: again ? false : d.confirmed,
        error: /Host key verification failed/i.test(msg) ? "The machine's host key is not trusted by the Hub, or it changed. Check its host key again." : msg,
      });
    }
  }

  protected async openImport() {
    const d: MDialog = { kind: 'import', preview: null, note: 'Asking your desktops which machines they know…', picks: {}, keys: {}, confirmed: {}, errors: {}, error: '', busy: false };
    this.dialog.set(d);
    try {
      const p = await this.hub.importPreview();
      const picks: Record<string, Pick> = {};
      // Nothing is chosen for the owner: every candidate starts at "Decide later" (a same-core match
      // is offered as "It is <machine>", one pick away).
      for (const c of p?.candidates ?? []) picks[c.sighting_id] = 'later';
      this.dialog.set({ ...d, preview: p, picks, note: p?.candidates?.length ? '' : 'Your desktops reported no other machines.' });
    } catch (e) {
      this.dialog.set({ ...d, note: this.unavailable(e, 'Importing machines from desktops') });
    }
  }

  protected async checkCandidateKey(d: Extract<MDialog, { kind: 'import' }>, c: ImportCandidate) {
    const set = (k: KeyState) => {
      const cur = this.dialog();
      if (cur?.kind === 'import') this.dialog.set({ ...cur, keys: { ...cur.keys, [c.sighting_id]: k }, confirmed: { ...cur.confirmed, [c.sighting_id]: false } });
    };
    set({ state: 'checking' });
    try {
      set({ state: 'shown', key: await this.hub.hostKey(c.target) });
    } catch (e) {
      set({ state: 'failed', error: this.unavailable(e, 'Checking host keys') });
    }
  }

  protected async commitImport(d: Extract<MDialog, { kind: 'import' }>) {
    const items: ImportItemBody[] = [];
    for (const [sighting_id, action] of Object.entries(d.picks)) {
      if (action === 'later') continue;
      const c = d.preview?.candidates.find((x) => x.sighting_id === sighting_id);
      if (!c) continue;
      if (action === 'add_to_hub') {
        const key = shownKey(d.keys[sighting_id]);
        // The key was checked for this candidate's target (checkCandidateKey): the item names that
        // target and core, so the Hub adds exactly what was checked.
        if (!key || !d.confirmed[sighting_id] || key.trust === 'changed' || key.target !== c.target) {
          this.dialog.set({ ...d, error: 'Check the host key of every machine you add to the Hub and confirm its fingerprint.' });
          return;
        }
        items.push(importItem(c, action, key.fingerprint));
      } else items.push(importItem(c, action));
    }
    this.dialog.set({ ...d, busy: true, error: '', errors: {} });
    try {
      const r = await this.hub.importCommit(items);
      const failed = (r?.results ?? []).filter((x) => !x.ok);
      if (!failed.length) {
        this.dialog.set(null);
        this.notices.show(items.length === 1 ? 'Done.' : `Done: ${items.length} machines.`, 'ok');
        return;
      }
      const errors: Record<string, string> = {};
      for (const f of failed) errors[f.sighting_id] = f.error?.message ?? 'Not done';
      // What went through is no longer a candidate; the rest stay with their reasons.
      const done = new Set((r?.results ?? []).filter((x) => x.ok).map((x) => x.sighting_id));
      const preview = d.preview ? { ...d.preview, candidates: d.preview.candidates.filter((c) => !done.has(c.sighting_id)) } : null;
      const picks = Object.fromEntries(Object.entries(d.picks).filter(([k]) => !done.has(k)));
      this.dialog.set({ ...d, preview, picks, errors, busy: false, error: `${failed.length} of ${items.length} not done.` });
    } catch (e) {
      const err = e as ApiError;
      const sid = (err?.body as any)?.sighting_id as string | undefined;
      if (err?.code === 'sighting_changed') {
        await this.reloadImport(d, sid);
        return;
      }
      this.dialog.set({ ...d, busy: false, error: errorText(e), errors: sid ? { [sid]: errorText(e) } : {} });
    }
  }

  /** S13 review round 2: a desktop names another target or core for a candidate than the preview
   *  showed (`409 sighting_changed`, nothing done). The preview is read again; every candidate whose
   *  target or core changed loses the host key shown for it and its confirmation. */
  private async reloadImport(d: Extract<MDialog, { kind: 'import' }>, sid: string | undefined) {
    let preview = d.preview;
    try {
      preview = await this.hub.importPreview();
    } catch {
      // Keep the old list; the changed candidate still loses its key below.
    }
    const changed = changedCandidates(d.preview, preview);
    if (sid) changed.add(sid);
    const keys: Record<string, KeyState> = {};
    const confirmed: Record<string, boolean> = {};
    const picks: Record<string, Pick> = {};
    for (const c of preview?.candidates ?? []) {
      picks[c.sighting_id] = d.picks[c.sighting_id] ?? 'later';
      if (!changed.has(c.sighting_id)) {
        if (d.keys[c.sighting_id]) keys[c.sighting_id] = d.keys[c.sighting_id];
        if (d.confirmed[c.sighting_id]) confirmed[c.sighting_id] = true;
      }
    }
    const errors: Record<string, string> = sid ? { [sid]: 'This machine changed since you checked it (another target or core): check its host key again.' } : {};
    this.dialog.set({ ...d, preview, picks, keys, confirmed, errors, busy: false, error: 'Nothing was done: a machine changed since the preview.' });
  }
}
