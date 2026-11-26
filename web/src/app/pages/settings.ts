import { ChangeDetectionStrategy, Component, OnDestroy, computed, effect, inject, signal, untracked } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { DatePipe } from '@angular/common';
import { FormsModule } from '@angular/forms';
import { ActivatedRoute, RouterLink } from '@angular/router';
import { Api, ApiError, isPhone } from '../core/api';
import { DisplayTextPipe, ago, displayText } from '../core/display';
import { AuditRow, HubApi } from '../core/hub';
import { viewClear } from '../core/local-view';
import { Notices, errorText } from '../core/notices';
import { SyncService } from '../core/sync';
import { machineDot, roleLabel, routeName } from '../core/terms';
import { Device, MachineSync } from '../core/wire';
import { Icon, IconName } from '../ui/icon';
import { CHIP, ChipStatus, StatusChip } from '../ui/status-chip';

export const SECTIONS: { id: string; label: string; icon: IconName }[] = [
  { id: 'account', label: 'Account', icon: 'key' },
  { id: 'server', label: 'Server connection', icon: 'hub' },
  { id: 'devices', label: 'My devices', icon: 'laptop' },
  { id: 'machines', label: 'Machines', icon: 'machines' },
  { id: 'sync', label: 'Synchronization', icon: 'refresh' },
  { id: 'prefs', label: 'Shared preferences', icon: 'settings' },
  { id: 'security', label: 'Security', icon: 'shield' },
  { id: 'audit', label: 'Audit history', icon: 'clock' },
  { id: 'diagnostics', label: 'Connection diagnostics', icon: 'plug' },
  { id: 'privacy', label: 'Privacy', icon: 'lock' },
];

/** The shared preferences the Hub syncs (contract data_model PREFS allow-list); every other
 *  setting stays on its device. */
export const PREF_LABELS: Record<string, string> = {
  theme: 'Theme',
  appearance: 'Appearance',
  colors: 'Colours',
  font: 'Terminal font',
  font_weight: 'Font weight',
  font_weight_bold: 'Bold font weight',
  font_ligatures: 'Font ligatures',
  terminal_line_height: 'Line height',
  terminal_cell_width: 'Cell width',
  ui_font: 'Interface font',
  copy_on_select: 'Copy on select',
  pane_scrollbars: 'Pane scrollbars',
  minimum_contrast: 'Minimum contrast',
  favorites: 'Favourite spaces',
};

/**
 * Settings (contract PAGES Settings; FigCraft "Mobile · Settings", "Admin · Devices",
 * "Admin · Audit", "Admin · Security"). Absorbs the M07 admin page. Single owner: no users or
 * invitations (design only). Routes later slices add sit behind HubApi with honest states.
 */
@Component({
  selector: 'rea-settings',
  imports: [FormsModule, RouterLink, DatePipe, DisplayTextPipe, Icon, StatusChip],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styleUrl: './settings.css',
  templateUrl: './settings.html',
})
export class SettingsPage implements OnDestroy {
  protected api = inject(Api);
  protected sync = inject(SyncService);
  private hub = inject(HubApi);
  private notices = inject(Notices);
  private route = inject(ActivatedRoute);
  private params = toSignal(this.route.paramMap, { requireSync: true });
  /** `menu` is the phone's list of sections; a wide screen shows the list beside Account. */
  protected section = computed(() => {
    const s = this.params().get('section') ?? 'account';
    return s === 'menu' && !isPhone() ? 'account' : s;
  });
  protected menuOnly = computed(() => this.params().get('section') === 'menu' && isPhone());
  protected sections = SECTIONS;
  protected current = computed(() => SECTIONS.find((s) => s.id === this.section()) ?? null);
  protected now = signal(Date.now());
  private tick = setInterval(() => this.now.set(Date.now()), 15000);
  protected chip = computed<ChipStatus>(() => this.sync.state());
  protected chipText = CHIP;
  protected phone = isPhone();

  // account
  protected sessions = signal<Awaited<ReturnType<HubApi['sessions']>>>([]);
  protected pw = { current: '', next: '' };
  protected pwMsg = signal('');
  // server
  protected eco = signal<any>(null);
  protected ecoError = signal('');
  protected hubName = '';
  // devices
  protected renaming = signal<{ d: Device; name: string; error: string } | null>(null);
  protected revoking = signal<Device | null>(null);
  // sync
  protected status = signal<Record<string, MachineSync & { display_name?: string; streams?: number }> | null>(null);
  protected statusNote = signal('');
  protected repairOut = signal('');
  // prefs
  protected prefsNote = signal('');
  protected prefEdits: Record<string, string> = {};
  protected prefConflicts = signal<Record<string, unknown>>({});
  // audit, diagnostics
  protected audit = signal<{ rows: AuditRow[]; legacy: boolean } | null>(null);
  protected auditFilter = '';
  protected diag = signal<{ data: any; legacy: boolean } | null>(null);
  protected sectionError = signal('');
  protected swState = signal('');

  protected paired = computed(() => this.sync.devices().filter((d) => !d.revoked));
  protected revoked = computed(() => this.sync.devices().filter((d) => !!d.revoked));
  protected prefKeys = computed(() => Object.keys(this.sync.prefs().values).sort());
  protected auditRows = computed(() => {
    const f = this.auditFilter.trim().toLowerCase();
    return (this.audit()?.rows ?? []).filter((r) => !f || `${r.event} ${r.detail} ${r.actor ?? ''}`.toLowerCase().includes(f));
  });

  constructor() {
    effect(() => {
      const s = this.section();
      untracked(() => this.load(s));
    });
  }

  ngOnDestroy() {
    clearInterval(this.tick);
  }

  protected ago(ms: number | null | undefined) {
    return ago(ms, this.now());
  }

  /** v1 audit timestamps are seconds; v2 ones are milliseconds. */
  protected ms(ts: number): number {
    return ts < 1e12 ? ts * 1000 : ts;
  }

  private async load(s: string) {
    this.sectionError.set('');
    try {
      switch (s) {
        case 'account':
          this.sessions.set(await this.hub.sessions());
          break;
        case 'server':
        case 'security':
          await this.loadEco();
          break;
        case 'sync':
          await this.loadStatus();
          break;
        case 'audit':
          this.audit.set(await this.hub.audit());
          break;
        case 'diagnostics':
          this.diag.set(await this.hub.diagnostics());
          this.swState.set(await swInfo());
          break;
      }
    } catch (e) {
      this.sectionError.set(errorText(e));
    }
  }

  private async loadEco() {
    try {
      const e = await this.hub.ecosystem();
      this.eco.set(e);
      this.hubName = e?.hub_name ?? '';
      this.ecoError.set('');
    } catch (e) {
      this.ecoError.set(errorText(e));
    }
  }

  private async loadStatus() {
    try {
      this.status.set(await this.hub.syncStatus());
      this.statusNote.set('');
    } catch (e) {
      this.status.set(null);
      this.statusNote.set((e as ApiError).unavailable ? 'This Hub does not report per-machine sync figures yet; the list shows what the live connection knows.' : errorText(e));
    }
  }

  // ---- account ----------------------------------------------------------------------------------

  protected async endSession(id: string) {
    try {
      await this.hub.endSession(id);
      this.sessions.set(await this.hub.sessions());
    } catch (e) {
      this.notices.error(e, 'Not ended');
    }
  }

  protected async changePassword() {
    this.pwMsg.set('');
    try {
      await this.hub.changePassword(this.pw.current, this.pw.next);
      this.pw = { current: '', next: '' };
      this.pwMsg.set('Password changed. Every other browser was signed out.');
    } catch (e) {
      this.pwMsg.set(errorText(e));
    }
  }

  // ---- server -------------------------------------------------------------------------------------

  protected async setConnectors(on: boolean) {
    try {
      this.eco.set(await this.hub.putEcosystem({ connectors_enabled: on }));
      this.notices.show(on ? 'Desktop connections are allowed.' : 'Desktop connections are off. Open pairing windows were closed.', 'ok');
    } catch (e) {
      this.notices.error(e, 'Not changed');
      await this.loadEco();
    }
  }

  protected async saveHubName() {
    try {
      this.eco.set(await this.hub.putEcosystem({ hub_name: this.hubName.trim() }));
      this.notices.show('Hub renamed.', 'ok');
    } catch (e) {
      const err = e as ApiError;
      this.notices.show(err.code === 'set_by_environment' ? 'REA_HUB_NAME sets this Hub\'s name; change it there.' : errorText(e), 'error');
    }
  }

  // ---- devices ------------------------------------------------------------------------------------

  protected async renameDevice() {
    const r = this.renaming();
    if (!r) return;
    try {
      await this.hub.renameDevice(r.d.device_id, r.name.trim(), r.d.rev);
      this.renaming.set(null);
    } catch (e) {
      const err = e as ApiError;
      this.renaming.set({ ...r, error: err.status === 409 ? 'It was changed meanwhile. Your text is kept: save again to use it.' : errorText(e) });
    }
  }

  protected async revoke() {
    const d = this.revoking();
    if (!d) return;
    this.revoking.set(null);
    try {
      await this.hub.revokeDevice(d.device_id);
      this.notices.show(`${displayText(d.name, 40)} revoked. Its terminals keep running on its machine.`, 'ok');
    } catch (e) {
      this.notices.error(e, 'Not revoked');
    }
  }

  protected deviceIcon(d: Device): IconName {
    return d.kind === 'browser' ? 'browser' : d.kind === 'phone' ? 'phone' : d.os === 'linux' ? 'laptop' : 'desktop';
  }

  protected keyStore(k: string): string {
    const n: Record<string, string> = { 'secret-service': 'GNOME Keyring / Secret Service', 'windows-credential-manager': 'Windows Credential Manager', dpapi: 'Windows DPAPI', keychain: 'macOS Keychain', file: 'Protected file' };
    return n[k] ?? displayText(k, 40);
  }

  // ---- machines, sync -----------------------------------------------------------------------------

  protected machineDot = machineDot;
  protected roleLabel = roleLabel;
  protected routeName = routeName;

  protected syncRow(id: string): (MachineSync & { streams?: number }) | null {
    return this.status()?.[id] ?? this.sync.machineSync(id);
  }

  protected async syncNow() {
    try {
      await this.hub.syncNow();
      this.notices.show('Asked every machine for a fresh snapshot.', 'ok');
      await this.loadStatus();
    } catch (e) {
      this.notices.show((e as ApiError).unavailable ? 'This Hub cannot do that yet. Reloading this page reads everything again.' : errorText(e), 'warn');
    }
  }

  protected async repair() {
    this.repairOut.set('');
    try {
      this.repairOut.set(displayText(JSON.stringify(await this.hub.repair(true)), 2000));
    } catch (e) {
      this.repairOut.set((e as ApiError).unavailable ? 'Repair is not available on this Hub yet.' : errorText(e));
    }
  }

  protected async exportHub() {
    try {
      const data = await this.hub.exportHub();
      const blob = new Blob([JSON.stringify(data, null, 2)], { type: 'application/json' });
      const a = document.createElement('a');
      a.href = URL.createObjectURL(blob);
      a.download = 'herdr-rea-hub-export.json';
      a.click();
      setTimeout(() => URL.revokeObjectURL(a.href), 5000);
    } catch (e) {
      this.notices.show((e as ApiError).unavailable ? 'Export is not available on this Hub yet.' : errorText(e), 'warn');
    }
  }

  // ---- prefs ---------------------------------------------------------------------------------------

  protected prefLabel(k: string) {
    return PREF_LABELS[k] ?? k;
  }

  protected prefValue(k: string): string {
    return displayText(JSON.stringify(this.sync.prefs().values[k]), 80);
  }

  protected async savePref(k: string) {
    const raw = this.prefEdits[k];
    if (raw === undefined) return;
    let value: unknown;
    try {
      value = JSON.parse(raw);
    } catch {
      value = raw;
    }
    try {
      const r = await this.hub.patchPrefs([{ key: k, value, base_rev: this.sync.prefs().revs[k] ?? 0 }]);
      const res = r?.results?.find((x) => x.key === k);
      if (res && !res.ok) this.prefConflicts.update((c) => ({ ...c, [k]: res.current }));
      else {
        delete this.prefEdits[k];
        this.prefConflicts.update((c) => Object.fromEntries(Object.entries(c).filter(([x]) => x !== k)));
      }
    } catch (e) {
      this.prefsNote.set((e as ApiError).unavailable ? 'Shared preferences cannot be changed through this Hub yet.' : errorText(e));
    }
  }

  // ---- privacy -------------------------------------------------------------------------------------

  protected clearView() {
    viewClear();
    this.notices.show('This browser forgot its view state (last space, focused panes).', 'ok');
  }

  protected json(v: unknown): string {
    return displayText(JSON.stringify(v, null, 1), 4000);
  }
}

async function swInfo(): Promise<string> {
  try {
    const r = await navigator.serviceWorker?.getRegistration();
    return r ? (r.active ? 'Installed: caches the app itself, never API data' : 'Installing') : 'Not installed';
  } catch {
    return 'Not available in this browser';
  }
}
