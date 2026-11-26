import { Injectable, inject } from '@angular/core';
import { Api, ApiError } from './api';
import { clientId, newOpId } from './ids';
import { agentName } from './terms';
import { Device, InboxItem, MachineSync, PrefsState } from './wire';

/**
 * Hub routes that other M08 slices deliver (agents and inbox S11, prefs S12, machine import and
 * review S13, files and git v2 S14, sync health and export S19, connector machines S7/S8).
 * Each call lives behind exactly one method here; a route this Hub does not have yet throws
 * ApiError with `unavailable` true, and the page shows an honest disabled or empty state.
 */
export interface AgentsAnswer {
  installed: Record<string, boolean | null>;
  names: Record<string, string>;
  /** Whether the machine was actually asked (false: unknown). */
  checked: boolean;
  /** The answer came from the M07 route on the Hub's own computer. */
  legacy: boolean;
}

export interface AuditRow {
  ts: number;
  event: string;
  detail: string;
  actor?: string;
  machine_id?: string | null;
  ip?: string;
}

const enc = encodeURIComponent;

@Injectable({ providedIn: 'root' })
export class HubApi {
  private api = inject(Api);

  // ---- agents and inbox (S11) ------------------------------------------------------------------

  /** Agents installed on a machine. The Hub's own core falls back to the M07 check. */
  async agents(machineId: string, hubCore: boolean): Promise<AgentsAnswer> {
    try {
      const r = await this.api.v2<any>('GET', `/agents?machine=${enc(machineId)}`);
      const installed: Record<string, boolean | null> = {};
      for (const [id, v] of Object.entries(r?.installed ?? {})) installed[id] = v === true ? true : v === false ? false : null;
      const names: Record<string, string> = {};
      for (const id of Object.keys(installed)) names[id] = agentName(id) || id;
      return { installed, names, checked: true, legacy: false };
    } catch (e) {
      if (!(e instanceof ApiError) || !e.unavailable || !hubCore) throw e;
      const r = await this.api.get<any>('/agents');
      const installed: Record<string, boolean | null> = {};
      const names: Record<string, string> = {};
      for (const a of r?.agents ?? []) {
        installed[a.id] = a.installed;
        names[a.id] = a.name;
      }
      return { installed, names, checked: !!r?.checked, legacy: true };
    }
  }

  async inbox(): Promise<InboxItem[]> {
    return (await this.api.v2<InboxItem[]>('GET', '/inbox')) ?? [];
  }

  async markSeen(id: string): Promise<void> {
    await this.api.v2('POST', `/inbox/${enc(id)}/seen`, {});
  }

  /** Answers a prompt once (never queued). Needs the holder's lease epoch. */
  async answer(item: InboxItem, action: 'approve' | 'deny', epoch: number, statusMs: number): Promise<void> {
    await this.api.v2('POST', `/inbox/${enc(item.id)}/answer`, {
      op_id: newOpId(),
      issued_at: this.api.issuedAt(),
      client_id: clientId(),
      action,
      epoch,
      turn: item.turn,
      status_ms: statusMs,
    });
  }

  // ---- terminals (S10/S11) ----------------------------------------------------------------------

  /** Ends one terminal. The Hub's own core falls back to the M07 route. */
  async endTerminal(coreId: string, address: string, hubCore: boolean): Promise<void> {
    try {
      await this.api.v2('DELETE', `/terminals/${enc(coreId)}/${enc(address)}?confirm=end&op_id=${newOpId()}&issued_at=${this.api.issuedAt()}`, undefined, {
        reason: 'Ending a terminal from this device needs your password',
      });
    } catch (e) {
      if (!(e instanceof ApiError) || !e.unavailable || !hubCore) throw e;
      await this.api.del(`/terminals/${enc(address)}?confirm=end`);
    }
  }

  // ---- prefs (S12) ------------------------------------------------------------------------------

  async prefs(): Promise<PrefsState> {
    return (await this.api.v2<PrefsState>('GET', '/prefs')) ?? { values: {}, revs: {} };
  }

  async patchPrefs(changes: { key: string; value: unknown; base_rev: number }[]): Promise<{ results: { key: string; ok: boolean; rev: number; current?: unknown }[] }> {
    return this.api.v2('PATCH', '/prefs', { op_id: newOpId(), changes });
  }

  // ---- machines (S13) ---------------------------------------------------------------------------

  renameMachine(id: string, display_name: string, base_rev: number) {
    return this.api.v2('PATCH', `/machines/${enc(id)}`, { display_name, base_rev });
  }

  forgetMachine(id: string) {
    return this.api.v2('DELETE', `/machines/${enc(id)}?confirm=forget`, undefined, { reason: 'Forgetting a machine needs your password' });
  }

  reviewPreview(id: string) {
    return this.api.v2<any>('GET', `/machines/${enc(id)}/review-preview`);
  }

  acceptReview(id: string) {
    return this.api.v2('POST', `/machines/${enc(id)}/review`, { accept: true });
  }

  importPreview() {
    return this.api.v2<any>('GET', '/machines/import/preview');
  }

  importCommit(items: { sighting_id: string; action: 'link' | 'add_to_hub' | 'ignore'; name?: string; host_key_fpr_confirmed?: boolean }[]) {
    return this.api.v2('POST', '/machines/import/commit', { items }, { reason: 'Importing machines needs your password' });
  }

  mergePreview(id: string, into: string) {
    return this.api.v2<any>('GET', `/machines/${enc(id)}/merge-preview?into=${enc(into)}`);
  }

  merge(id: string, into: string, base_rev: number) {
    return this.api.v2('POST', `/machines/${enc(id)}/merge`, { into, base_rev }, { reason: 'Merging machines needs your password' });
  }

  rebind(id: string, core_id: string) {
    return this.api.v2('POST', `/machines/${enc(id)}/rebind`, { core_id }, { reason: 'Rebinding a machine needs your password' });
  }

  /** Adds an SSH machine on the Hub core (M08 v2 with the host key confirmation; the M07 route,
   *  which only uses host keys the Hub's own OpenSSH already trusts, until the Hub has it). */
  async addSshMachine(name: string, target: string, host_key_fpr_confirmed: boolean): Promise<{ legacy: boolean }> {
    try {
      await this.api.v2('POST', '/machines', { name: name || undefined, target, host_key_fpr_confirmed }, { reason: 'Adding a machine needs your password' });
      return { legacy: false };
    } catch (e) {
      if (!(e instanceof ApiError) || !e.unavailable) throw e;
      await this.api.post('/machines', { target, name: name || undefined });
      return { legacy: true };
    }
  }

  /** Reconnects a Hub-SSH machine (v2, else the M07 route by its core alias). */
  async connectMachine(id: string, alias: string | null): Promise<void> {
    try {
      await this.api.v2('POST', `/machines/${enc(id)}/connect`, {});
    } catch (e) {
      if (!(e instanceof ApiError) || !e.unavailable || !alias) throw e;
      await this.api.post(`/machines/${enc(alias)}/connect`);
    }
  }

  // ---- account (M07 /api/v1, unchanged) -------------------------------------------------------

  async sessions(): Promise<{ id: string; created: number; last_seen: number; expires: number; user_agent: string; address: string; current?: boolean }[]> {
    return (await this.api.get<any>('/sessions'))?.sessions ?? [];
  }

  endSession(id: string) {
    return this.api.del(`/sessions/${enc(id)}`);
  }

  changePassword(current: string, next: string) {
    return this.api.post('/auth/password', { current, new: next });
  }

  // ---- Hub settings and pairing (S4) ---------------------------------------------------------

  ecosystem() {
    return this.api.v2<any>('GET', '/settings/ecosystem');
  }

  putEcosystem(body: { connectors_enabled?: boolean; hub_name?: string }) {
    return this.api.v2<any>('PUT', '/settings/ecosystem', body, { reason: 'Changing how desktops connect needs your password' });
  }

  openPairingWindow() {
    return this.api.v2<{ window_id: string; code: string; expires_at: number; hub_fpr: string }>('POST', '/pairing/windows', {}, { reason: 'Opening a pairing window needs your password' });
  }

  closePairingWindow() {
    return this.api.v2('DELETE', '/pairing/windows/current');
  }

  pairingRequests() {
    return this.api.v2<any>('GET', '/pairing/requests');
  }

  approvePairing(id: string, name: string) {
    return this.api.v2<{ request_id: string; state: string; device_id: string; machine_id: string }>(
      'POST',
      `/pairing/requests/${enc(id)}/approve`,
      { fingerprint_confirmed: true, name: name.trim() || undefined },
      { reason: 'Approving a device needs your password' },
    );
  }

  denyPairing(id: string) {
    return this.api.v2('POST', `/pairing/requests/${enc(id)}/deny`, {});
  }

  // ---- devices (S4, here for one place) --------------------------------------------------------

  devices(): Promise<Device[]> {
    return this.api.v2<Device[]>('GET', '/devices');
  }

  renameDevice(id: string, name: string, base_rev: number) {
    return this.api.v2('PATCH', `/devices/${enc(id)}`, { name, base_rev }, { reason: 'Renaming a device needs your password' });
  }

  revokeDevice(id: string) {
    return this.api.v2('POST', `/devices/${enc(id)}/revoke`, {}, { reason: 'Revoking a device needs your password' });
  }

  // ---- sync health, repair, export, audit, diagnostics (S19) ---------------------------------

  /** Per machine (the Hub answers a list with `machine_id`; an object keyed by id is read too). */
  async syncStatus(): Promise<Record<string, MachineSync & { machine_id?: string; display_name?: string }>> {
    const r = await this.api.v2<any>('GET', '/sync/status');
    if (Array.isArray(r)) return Object.fromEntries(r.filter((x) => x && typeof x.machine_id === 'string').map((x) => [x.machine_id, x]));
    return r && typeof r === 'object' ? r : {};
  }

  syncNow() {
    return this.api.v2('POST', '/sync/now', {});
  }

  repair(dryRun: boolean) {
    return this.api.v2<any>('POST', '/sync/repair', { dry_run: dryRun });
  }

  exportHub() {
    return this.api.v2<any>('GET', '/export', undefined, { reason: 'Exporting needs your password' });
  }

  /** The audit log; this Hub's M07 summary when the v2 route is not there yet. */
  async audit(): Promise<{ rows: AuditRow[]; legacy: boolean }> {
    try {
      const r = await this.api.v2<any>('GET', '/audit?limit=200');
      return { rows: Array.isArray(r) ? r : (r?.rows ?? r?.events ?? []), legacy: false };
    } catch (e) {
      if (!(e instanceof ApiError) || !e.unavailable) throw e;
      const info = await this.api.get<any>('/admin/info');
      return { rows: info?.audit ?? [], legacy: true };
    }
  }

  /** Diagnostics; this Hub's M07 admin summary when the v2 route is not there yet. */
  async diagnostics(): Promise<{ data: any; legacy: boolean }> {
    try {
      return { data: await this.api.v2<any>('GET', '/diagnostics'), legacy: false };
    } catch (e) {
      if (!(e instanceof ApiError) || !e.unavailable) throw e;
      return { data: await this.api.get<any>('/admin/info'), legacy: true };
    }
  }
}
