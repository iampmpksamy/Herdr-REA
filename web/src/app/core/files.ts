import { Injectable, inject } from '@angular/core';
import { Api, ApiError } from './api';
import { newOpId } from './ids';
import { Machine } from './wire';

/**
 * Files and Changes of a machine. The M08 routes are `/api/v2/machines/{id}/files|git/...`
 * (slice S14, routed to the owning endpoint). Until a Hub offers them, the Hub's own core keeps
 * the M07 routes (`/api/v1/files|git`, roots from REA_GW_ROOTS); other machines show an honest
 * "not available" state. Paths are relative to a root on v2 and absolute on v1.
 */
export interface FsRoot {
  key: string;
  label: string;
  v2?: { machineId: string; root: string };
  v1?: { machine: string | null; path: string };
}

export interface FsEntry {
  name: string;
  kind: 'folder' | 'file' | 'link';
  size: number;
}

export interface GitFile {
  path: string;
  index: string;
  worktree: string;
  unmerged?: boolean;
}

const enc = encodeURIComponent;
const q = (o: Record<string, string | null | undefined | boolean>) =>
  '?' + new URLSearchParams(Object.entries(o).filter(([, v]) => v !== null && v !== undefined && v !== '').map(([k, v]) => [k, String(v)])).toString();

function join(base: string, rel: string): string {
  return rel ? base.replace(/\/$/, '') + '/' + rel.replace(/^\//, '') : base;
}

@Injectable({ providedIn: 'root' })
export class FilesService {
  private api = inject(Api);

  /** The roots of a machine: v2 first, the M07 roots for the Hub's own core. */
  async roots(m: Machine): Promise<FsRoot[]> {
    try {
      const r = await this.api.v2<any>('GET', `/machines/${enc(m.machine_id)}/files/roots`);
      const list = Array.isArray(r) ? r : (r?.roots ?? []);
      return list.map((x: any) => ({ key: `v2:${x.id}`, label: x.label ?? x.id, v2: { machineId: m.machine_id, root: x.id } }));
    } catch (e) {
      if (!(e instanceof ApiError) || !e.unavailable || m.route !== 'hub-core') throw e;
      const r = await this.api.get<any>('/files/roots');
      return (r?.roots ?? [])
        .filter((x: any) => x.machine === null || x.machine === undefined)
        .map((x: any) => ({ key: `v1:${x.path}`, label: x.path, v1: { machine: null, path: x.path } }));
    }
  }

  async list(root: FsRoot, rel: string): Promise<FsEntry[]> {
    if (root.v2) return (await this.api.v2<any>('GET', `/machines/${enc(root.v2.machineId)}/files/list${q({ root: root.v2.root, path: rel })}`))?.entries ?? [];
    return (await this.api.get<any>(`/files/list${q({ machine: root.v1!.machine, path: join(root.v1!.path, rel) })}`))?.entries ?? [];
  }

  async preview(root: FsRoot, rel: string): Promise<{ text: string; binary: boolean; truncated: boolean }> {
    if (root.v2) return this.api.v2('GET', `/machines/${enc(root.v2.machineId)}/files/preview${q({ root: root.v2.root, path: rel })}`);
    return this.api.get(`/files/preview${q({ machine: root.v1!.machine, path: join(root.v1!.path, rel) })}`);
  }

  async change(root: FsRoot, op: string, rel: string, toRel?: string): Promise<void> {
    if (root.v2) {
      await this.api.v2('POST', `/machines/${enc(root.v2.machineId)}/files/change`, { op_id: newOpId(), issued_at: this.api.issuedAt(), op, root: root.v2.root, path: rel, to: toRel });
      return;
    }
    await this.api.post('/files/change', { machine: root.v1!.machine, op, path: join(root.v1!.path, rel), to: toRel === undefined ? undefined : join(root.v1!.path, toRel) });
  }

  async gitStatus(root: FsRoot): Promise<{ branch: string; files: GitFile[] }> {
    const r = root.v2
      ? await this.api.v2<any>('GET', `/machines/${enc(root.v2.machineId)}/git/status${q({ root: root.v2.root })}`)
      : await this.api.get<any>(`/git/status${q({ machine: root.v1!.machine, path: root.v1!.path })}`);
    return { branch: r?.branch ?? '', files: r?.files ?? [] };
  }

  async gitDiff(root: FsRoot, file: string, staged: boolean): Promise<string> {
    const r = root.v2
      ? await this.api.v2<any>('GET', `/machines/${enc(root.v2.machineId)}/git/diff${q({ root: root.v2.root, path: file, staged })}`)
      : await this.api.get<any>(`/git/diff${q({ machine: root.v1!.machine, path: root.v1!.path, file, staged })}`);
    return r?.diff ?? '';
  }

  async gitStage(root: FsRoot, file: string, stage: boolean): Promise<void> {
    if (root.v2) {
      await this.api.v2('POST', `/machines/${enc(root.v2.machineId)}/git/${stage ? 'stage' : 'unstage'}`, { op_id: newOpId(), issued_at: this.api.issuedAt(), root: root.v2.root, paths: [file] });
      return;
    }
    await this.api.post('/git/stage', { machine: root.v1!.machine, root: root.v1!.path, file, stage });
  }

  async gitCommit(root: FsRoot, message: string): Promise<string> {
    const r = root.v2
      ? await this.api.v2<any>('POST', `/machines/${enc(root.v2.machineId)}/git/commit`, { op_id: newOpId(), issued_at: this.api.issuedAt(), root: root.v2.root, message })
      : await this.api.post<any>('/git/commit', { machine: root.v1!.machine, root: root.v1!.path, message });
    return r?.commit ?? '';
  }
}
