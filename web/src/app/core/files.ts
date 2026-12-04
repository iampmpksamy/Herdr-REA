import { Injectable, inject } from '@angular/core';
import { Api, ApiError } from './api';
import { newOpId } from './ids';
import { connectorCommand } from './terms';
import { Machine } from './wire';

/**
 * Files and Changes of a machine, through `/api/v2/machines/{id}/files|git/...` for every machine
 * (slice S14): the Hub routes each request to the machine that owns the files (a desktop's
 * connector, or the M07 scripts for the Hub's own core and its SSH machines). Paths are relative
 * to a root. Every change carries an `op_id` and an `issued_at` and is sent once: a lost answer is
 * "outcome unknown", never retried (a commit included).
 */
export interface FsRoot {
  key: string;
  label: string;
  machineId: string;
  root: string;
  /** The machine's policy lets the Hub use its files / its git (a desktop can turn them off). */
  files: boolean;
  git: boolean;
  /** S14 narrowing: Git writes (stage, unstage, commit) are on there; off when the Hub does not
   *  say so (a desktop's `git_write`, a Hub-owned machine named in the Hub's REA_GW_GIT_WRITE). */
  gitWrite: boolean;
  /** Uploads and downloads (desktops reached through their connector). */
  transfers: boolean;
  /** How the Hub reaches the machine: `connector`, `hub-core` or `hub-ssh`. */
  route?: string;
  /** S14 narrowing review F9: why no Files write goes into this shared folder (the desktop keeps it
   *  read-only: it lies in a dot-folder of the home folder, in AppData, or the desktop could not
   *  look at every dotfile link); absent when it is writable. */
  readOnly?: string;
}

export interface FsEntry {
  name: string;
  kind: 'folder' | 'file' | 'link' | 'other';
  size: number;
  mtime_ms?: number;
}

export interface GitFile {
  path: string;
  index: string;
  worktree: string;
  unmerged?: boolean;
  from?: string;
}

/** A change's outcome: done, or unknown (its answer was lost: look before doing it again). */
export type Outcome<T> = { status: 'done'; value: T } | { status: 'unknown' };

/** The UI's change names and the Hub's. */
export const CHANGE_OPS: Record<string, string> = { 'new-file': 'create', 'new-folder': 'mkdir', rename: 'rename', move: 'move', duplicate: 'duplicate', delete: 'trash' };

/** Upload chunks: 256 KiB, sent as base64url without padding. */
export const CHUNK = 256 * 1024;
export const UPLOAD_MAX = 25 * 1024 * 1024;

const enc = encodeURIComponent;
const q = (o: Record<string, string | null | undefined | boolean>) =>
  '?' + new URLSearchParams(Object.entries(o).filter(([, v]) => v !== null && v !== undefined).map(([k, v]) => [k, String(v)])).toString();

/** base64url without padding (the crate's `b64u`). */
export function b64u(bytes: Uint8Array): string {
  let bin = '';
  for (let i = 0; i < bytes.length; i += 0x8000) bin += String.fromCharCode(...bytes.subarray(i, i + 0x8000));
  return btoa(bin).replace(/\+/g, '-').replace(/\//g, '_').replace(/=+$/, '');
}

/** Whether a path component is git's own folder in a spelling some file system takes for it
 *  (the crate's `is_git_dir_name`: `.git` in any case, with the code points HFS+ ignores and
 *  trailing dots or spaces dropped, or the NTFS short name `git~1`). */
export function isGitDirName(component: string): boolean {
  const s = component.replace(/[\u200c-\u200f\u202a-\u202e\u206a-\u206f\ufeff]/g, '').replace(/[. ]+$/, '').toLowerCase();
  return s === '.git' || s === 'git~1';
}

/** Whether `s` (a name, the code points HFS+ ignores removed) has the shape of an NTFS 8.3 short
 *  name (the crate's `is_short_name`: a stem of 0 to 6 characters, the last `~`, digits, 8 at most,
 *  an extension of 3 or fewer): Windows opens a long name through it (`GITIGN~1` is `.gitignore`
 *  there; `~LOCKX~1.ODT` and `A~B~1` too, S14 narrowing review B8). */
function isShortName(s: string): boolean {
  const i = s.lastIndexOf('.');
  const [base, ext] = i > 0 ? [s.slice(0, i), s.slice(i + 1)] : [s, ''];
  const t = base.lastIndexOf('~');
  if (t < 0) return false;
  const digits = base.slice(t + 1);
  return [...base.slice(0, t)].length <= 6 && /^[0-9]+$/.test(digits) && base.length <= 8 && [...ext].length <= 3 && !ext.includes('~');
}

/** Whether a path component is protected from every Files write (S14 narrowing, the crate's
 *  `is_protected_component`): it starts with '.' (dotfiles and dot-folders: .git, .gitattributes,
 *  .config, .ssh, .bashrc...), is git's own folder in any spelling, or is an 8.3 short name. */
export function isProtectedName(component: string): boolean {
  const s = component.replace(/[\u200c-\u200f\u202a-\u202e\u206a-\u206f\ufeff]/g, '');
  return s.startsWith('.') || isGitDirName(component) || isShortName(s);
}

/** What the Files panel says about a protected name (the Hub answers `protected_path`). */
export const PROTECTED_TEXT = "Names starting with '.' (dotfiles and dot-folders such as .git, .gitattributes, .config, .ssh, .bashrc) are never created, changed, moved, copied or deleted from the Hub: change them on the machine itself";

/** Whether a relative path names a protected component anywhere (the crate's
 *  `check_protected_path`): every write naming it is refused. */
export function protectedPath(rel: string): boolean {
  return rel.split(/[\\/]/).filter((c) => c !== '' && c !== '.').some(isProtectedName);
}

/** Whether a relative path names something in git's own folder: the Hub and the machines refuse
 *  every write there (S14 review: git would trust a planted config or gitdir file). */
export function inGitDir(rel: string): boolean {
  return rel.split(/[\\/]/).some(isGitDirName);
}

/** Whether a name is `HEAD` in a spelling some file system takes for it (the crate's
 *  `is_head_name`): with it any folder is a git repository, so no write creates or renames one
 *  (S14 review round 2). */
export function isHeadName(component: string): boolean {
  return component.replace(/[\u200c-\u200f\u202a-\u202e\u206a-\u206f\ufeff]/g, '').replace(/[. ]+$/, '').toLowerCase() === 'head';
}

/** Whether a name is `commondir` in a spelling some file system takes for it (the crate's
 *  `is_commondir_name`): it points a git repository's folder at another one (S14 review round 3). */
export function isCommondirName(component: string): boolean {
  return component.replace(/[\u200c-\u200f\u202a-\u202e\u206a-\u206f\ufeff]/g, '').replace(/[. ]+$/, '').toLowerCase() === 'commondir';
}

/** Names holding an upload's temporary mark are reserved (the crate's `is_upload_temp_name`). */
export function isUploadTempName(component: string): boolean {
  return component.toLowerCase().includes('.rea-upload-');
}

/** Names holding a copy's temporary mark are reserved (the crate's `is_dup_temp_name`: a copy is
 *  built under such a name until it is complete, S14 review round 3). */
export function isDupTempName(component: string): boolean {
  return component.toLowerCase().includes('.rea-dup-');
}

/** Why the Hub would refuse a write naming `rel` (the crate's `check_write_path`), or null:
 *  nothing in `.git`, no `HEAD` or `commondir` as the last name, no upload or copy temporary
 *  name. */
export function writeRefusal(rel: string): string | null {
  const comps = rel.split(/[\\/]/).filter((c) => c !== '' && c !== '.');
  if (comps.some(isProtectedName)) return PROTECTED_TEXT;
  if (comps.some(isGitDirName)) return "Nothing in .git is created, changed, moved or deleted from here (it is git's own folder)";
  if (comps.length && isHeadName(comps[comps.length - 1])) return 'A file or folder named HEAD would make a folder a git repository: not from here';
  if (comps.length && isCommondirName(comps[comps.length - 1])) return 'A file or folder named commondir would point a git repository elsewhere: not from here';
  if (comps.some(isUploadTempName)) return "Names holding '.rea-upload-' are reserved for uploads under way";
  if (comps.some(isDupTempName)) return "Names holding '.rea-dup-' are reserved for copies under way";
  return null;
}

/** A name a person typed for a new entry: one component, no separators, nothing the Hub's path
 *  rules refuse on any machine (`..`, `:`, control characters, a trailing dot or space, a
 *  Windows device name, git's own `.git`, `HEAD`, `commondir`, an upload's or a copy's temporary
 *  mark). */
export function badName(name: string): string | null {
  const n = name.trim();
  if (!n || n === '.' || n === '..') return 'Type a name';
  if (/[\\/]/.test(n)) return 'Use one name without / or \\';
  if (/[\u0000-\u001f\u007f:]/.test(n)) return 'A name cannot hold : or control characters';
  if (/[. ]$/.test(name)) return 'A name cannot end with a dot or a space';
  const base = n.split('.')[0].replace(/[ .]+$/, '');
  if (/^(con|prn|aux|nul|com[0-9¹²³]|lpt[0-9¹²³]|conin\$|conout\$)$/i.test(base)) return 'That name is reserved on Windows';
  if (isProtectedName(n)) return "Names starting with '.' (and Windows short names such as GIT~1) are never written from the Hub: make them on the machine itself";
  if (isGitDirName(n)) return "That name is git's own folder";
  if (isHeadName(n)) return 'HEAD would make this folder a git repository';
  if (isCommondirName(n)) return 'commondir would point a git repository elsewhere';
  if (isUploadTempName(n)) return 'That name is reserved for uploads';
  if (isDupTempName(n)) return 'That name is reserved for copies';
  return null;
}

/** A write the Hub would refuse, before anything is sent (`protected_path` for a protected name,
 *  as the Hub answers it). */
function refusal(message: string): ApiError {
  return new ApiError(422, message === PROTECTED_TEXT ? 'protected_path' : 'invalid', message);
}

/** How Git writes are turned on for a machine (the Changes panel says so while they are off). */
export function gitWriteHelp(root: Pick<FsRoot, 'route'>, machineName: string, appVersion?: string | null): string {
  return root.route === 'hub-core' || root.route === 'hub-ssh'
    ? `Commits are off on ${machineName}: Git is read-only there until the Hub's REA_GW_GIT_WRITE names this machine (${root.route === 'hub-core' ? '@hub' : 'its SSH alias'}) and the Hub restarts.`
    : `Commits are off on ${machineName}: its owner can turn on "Git: commits and branches" in the desktop's Settings › Ecosystem (or run ${connectorCommand(appVersion)} policy set capabilities.git_write=true).`;
}

/** A definite refusal by the Hub or the machine (its JSON error, nothing ran). */
export function hubRefusal(e: ApiError): boolean {
  const code = e.body?.error?.code;
  return typeof code === 'string' && !['internal', 'unknown', 'duplicate'].includes(code) && e.status !== 0;
}

@Injectable({ providedIn: 'root' })
export class FilesService {
  private api = inject(Api);

  private base(machineId: string): string {
    return `/machines/${enc(machineId)}`;
  }

  /** The machine's shared folders (none when it shares none). */
  async roots(m: Machine): Promise<FsRoot[]> {
    const r = await this.api.v2<any>('GET', `${this.base(m.machine_id)}/files/roots`);
    const list: any[] = Array.isArray(r) ? r : (r?.roots ?? []);
    const files = r?.files !== false;
    const git = r?.git !== false;
    // S14 narrowing: off unless the Hub says it is on.
    const gitWrite = git && r?.git_write === true;
    const route: string = r?.route ?? m.route;
    const transfers = route === 'connector';
    return list.map((x) => {
      const root: FsRoot = { key: `v2:${x.id}`, label: x.label ?? x.id, machineId: m.machine_id, root: x.id, files, git, gitWrite, transfers, route };
      if (typeof x.read_only === 'string' && x.read_only) root.readOnly = x.read_only;
      return root;
    });
  }

  async list(root: FsRoot, rel: string): Promise<FsEntry[]> {
    return (await this.api.v2<any>('GET', `${this.base(root.machineId)}/files/list${q({ root: root.root, path: rel })}`))?.entries ?? [];
  }

  async preview(root: FsRoot, rel: string): Promise<{ text: string | null; binary: boolean; truncated: boolean }> {
    return this.api.v2('GET', `${this.base(root.machineId)}/files/preview${q({ root: root.root, path: rel })}`);
  }

  /** The URL a download link opens (same origin, the session cookie; the Hub streams the file). */
  downloadUrl(root: FsRoot, rel: string): string {
    return `/api/v2${this.base(root.machineId)}/files/download${q({ root: root.root, path: rel })}`;
  }

  /** One change, sent once. `op` is a UI name (new-file, new-folder, rename, move, duplicate,
   *  delete: to the trash) or the Hub's. */
  async change(root: FsRoot, op: string, rel: string, toRel?: string): Promise<Outcome<any>> {
    const why = writeRefusal(rel) ?? (toRel !== undefined ? writeRefusal(toRel) : null);
    if (why) throw refusal(why);
    const body: any = { op_id: newOpId(), issued_at: this.api.issuedAt(), op: CHANGE_OPS[op] ?? op, root: root.root, path: rel };
    if (toRel !== undefined) body.to = toRel;
    return this.once('POST', `${this.base(root.machineId)}/files/change`, body);
  }

  /** Uploads `file` as `rel` (25 MiB or less) in 256 KiB chunks; never over an existing name.
   *  A step that fails ends the upload (abort, best effort). */
  async upload(root: FsRoot, rel: string, file: Blob, progress?: (done: number, total: number) => void): Promise<Outcome<any>> {
    if (file.size > UPLOAD_MAX) throw new ApiError(413, 'too_large', 'Uploads are 25 MiB or less');
    const why = writeRefusal(rel);
    if (why) throw refusal(why);
    const url = `${this.base(root.machineId)}/files/upload`;
    const step = (s: string, extra: Record<string, unknown> = {}) => this.once('POST', url, { op_id: newOpId(), issued_at: this.api.issuedAt(), step: s, root: root.root, path: rel, ...extra });
    const begin = await step('begin');
    if (begin.status !== 'done') return begin;
    const transfer = begin.value?.transfer as string;
    try {
      for (let offset = 0; offset < file.size; offset += CHUNK) {
        const bytes = new Uint8Array(await file.slice(offset, offset + CHUNK).arrayBuffer());
        const r = await step('chunk', { transfer, offset, data: b64u(bytes) });
        if (r.status !== 'done') {
          await step('abort', { transfer }).catch(() => undefined);
          return r;
        }
        progress?.(Math.min(offset + CHUNK, file.size), file.size);
      }
      return await step('finish', { transfer });
    } catch (e) {
      await step('abort', { transfer }).catch(() => undefined);
      throw e;
    }
  }

  async gitStatus(root: FsRoot): Promise<{ branch: string; files: GitFile[] }> {
    const r = await this.api.v2<any>('GET', `${this.base(root.machineId)}/git/status${q({ root: root.root })}`);
    return { branch: r?.branch ?? '', files: r?.files ?? [] };
  }

  async gitDiff(root: FsRoot, file: string, staged: boolean): Promise<string> {
    const r = await this.api.v2<any>('GET', `${this.base(root.machineId)}/git/diff${q({ root: root.root, path: file, staged })}`);
    return (r?.diff ?? '') + (r?.truncated ? '\n… (shortened)' : '');
  }

  async gitStage(root: FsRoot, file: string, stage: boolean): Promise<Outcome<any>> {
    return this.once('POST', `${this.base(root.machineId)}/git/${stage ? 'stage' : 'unstage'}`, { op_id: newOpId(), issued_at: this.api.issuedAt(), root: root.root, paths: [file] });
  }

  /** A commit of what is staged, only on the person's explicit action: sent once, never
   *  retried; a lost answer is "unknown" (look at the repository before committing again). */
  async gitCommit(root: FsRoot, message: string): Promise<Outcome<string>> {
    const r = await this.once('POST', `${this.base(root.machineId)}/git/commit`, { op_id: newOpId(), issued_at: this.api.issuedAt(), root: root.root, message });
    return r.status === 'done' ? { status: 'done', value: r.value?.commit ?? '' } : r;
  }

  /** One request, never repeated: 202 `{status:'unknown'}`, a request lost on the network and an
   *  error without the Hub's own refusal (a proxy's error page, `internal`, `unknown`, a
   *  `duplicate` without its first answer) are "unknown"; a Hub refusal throws (nothing ran). */
  private async once(method: string, path: string, body: unknown): Promise<Outcome<any>> {
    try {
      const r = await this.api.v2raw<any>(method, path, body);
      if (r.status === 202 || r.body?.status === 'unknown') return { status: 'unknown' };
      return { status: 'done', value: r.body };
    } catch (e) {
      if (!(e instanceof ApiError) || !hubRefusal(e)) return { status: 'unknown' };
      throw e;
    }
  }
}
