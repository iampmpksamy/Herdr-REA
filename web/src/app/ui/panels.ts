import { Component, computed, effect, inject, input, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { Api, ApiError } from '../core/api';

export interface Root {
  machine: string | null;
  path: string;
}
interface Entry {
  name: string;
  kind: 'folder' | 'file' | 'link';
  size: number;
}

const q = (o: Record<string, string | null | undefined | boolean>) =>
  '?' + new URLSearchParams(Object.entries(o).filter(([, v]) => v !== null && v !== undefined && v !== '').map(([k, v]) => [k, String(v)])).toString();

/** Files in a configured workspace root (on this computer or another machine). */
@Component({
  selector: 'rea-files',
  imports: [FormsModule],
  styleUrl: './panels.css',
  template: `
    <header>
      <h3>Files</h3>
      <span class="spacer"></span>
      <button class="ghost" type="button" title="New file" (click)="ask('new-file')">＋ File</button>
      <button class="ghost" type="button" title="New folder" (click)="ask('new-folder')">＋ Folder</button>
      <button class="ghost" type="button" title="Refresh" (click)="load()">↻</button>
    </header>
    @if (roots().length > 1) {
      <select [ngModel]="rootIndex()" (ngModelChange)="pick($event)" aria-label="Workspace">
        @for (r of roots(); track $index) { <option [ngValue]="$index">{{ r.machine ?? 'This computer' }}: {{ r.path }}</option> }
      </select>
    }
    @if (root(); as r) {
      <nav class="crumbs">
        @if (path() !== r.path) { <button class="ghost" type="button" (click)="up()" aria-label="Up">↑</button> }
        <span class="mono">{{ rel() || '/' }}</span>
      </nav>
      @if (error()) { <div class="error pad">{{ error() }}</div> }
      <ul class="list" role="listbox">
        @for (e of entries(); track e.name) {
          <li [class.sel]="selected() === e.name" (click)="open(e)" (contextmenu)="$event.preventDefault(); selected.set(e.name)" role="option">
            <span class="icon">{{ e.kind === 'folder' ? '▸' : e.kind === 'link' ? '↪' : '·' }}</span>
            <span class="name">{{ e.name }}</span>
            @if (selected() === e.name) {
              <span class="acts" (click)="$event.stopPropagation()">
                <button class="ghost" type="button" (click)="copy(e)" title="Copy full path">Copy path</button>
                <button class="ghost" type="button" (click)="ask('rename', e)">Rename</button>
                <button class="ghost" type="button" (click)="change('duplicate', e)">Duplicate</button>
                <button class="ghost danger" type="button" (click)="ask('delete', e)">Delete</button>
              </span>
            }
          </li>
        } @empty { <li class="dim">Empty folder</li> }
      </ul>
      @if (preview() !== null) {
        <section class="preview">
          <div class="row"><span class="mono dim">{{ previewName() }}</span><span class="spacer"></span><button class="ghost" type="button" (click)="preview.set(null)">✕</button></div>
          <pre>{{ preview() }}</pre>
        </section>
      }
    } @else {
      <p class="dim pad">No workspace folders are configured on the gateway (REA_GW_ROOTS).</p>
    }
    @if (dialog(); as d) {
      <div class="dialog-backdrop" (click)="dialog.set(null)">
        <form class="dialog" (click)="$event.stopPropagation()" (ngSubmit)="confirm()">
          <h3>{{ d.title }}</h3>
          @if (d.op === 'delete') {
            <p>{{ d.entry?.name }} goes to the trash on {{ root()?.machine ?? 'this computer' }}. You can restore it from there.</p>
          } @else {
            <label>Name <input name="name" [(ngModel)]="d.name" autofocus /></label>
          }
          @if (d.error) { <div class="error">{{ d.error }}</div> }
          <div class="row"><span class="spacer"></span><button type="button" (click)="dialog.set(null)">Cancel</button>
            <button class="primary" type="submit">{{ d.op === 'delete' ? 'Move to trash' : 'OK' }}</button></div>
        </form>
      </div>
    }`,
})
export class FilesPanel {
  private api = inject(Api);
  readonly roots = input<Root[]>([]);
  protected rootIndex = signal(0);
  protected root = computed(() => this.roots()[this.rootIndex()] ?? null);
  protected path = signal('');
  protected rel = computed(() => this.path().slice(this.root()?.path.length ?? 0));
  protected entries = signal<Entry[]>([]);
  protected selected = signal('');
  protected error = signal('');
  protected preview = signal<string | null>(null);
  protected previewName = signal('');
  protected dialog = signal<{ op: string; title: string; name: string; entry?: Entry; error?: string } | null>(null);

  constructor() {
    effect(() => {
      const r = this.root();
      if (r) {
        this.path.set(r.path);
        this.load();
      }
    });
  }

  protected pick(i: number) {
    this.rootIndex.set(i);
  }

  private abs(name: string) {
    return this.path().replace(/\/$/, '') + '/' + name;
  }

  async load() {
    const r = this.root();
    if (!r) return;
    try {
      const res = await this.api.get(`/files/list${q({ machine: r.machine, path: this.path() })}`);
      this.entries.set(res.entries);
      this.error.set('');
    } catch (e) {
      this.error.set((e as ApiError).message);
    }
  }

  protected async open(e: Entry) {
    this.selected.set(e.name);
    if (e.kind === 'folder') {
      this.path.set(this.abs(e.name));
      this.preview.set(null);
      return this.load();
    }
    try {
      const res = await this.api.get(`/files/preview${q({ machine: this.root()!.machine, path: this.abs(e.name) })}`);
      this.previewName.set(e.name);
      // Shown as text only (Angular escapes it); binary files are not displayed.
      this.preview.set(res.binary ? '(binary file)' : res.text + (res.truncated ? '\n… (first 1 MiB)' : ''));
    } catch (err) {
      this.error.set((err as ApiError).message);
    }
  }

  protected up() {
    const p = this.path();
    this.path.set(p.slice(0, p.lastIndexOf('/')) || this.root()!.path);
    this.preview.set(null);
    this.load();
  }

  protected async copy(e: Entry) {
    try {
      await navigator.clipboard.writeText(this.abs(e.name));
    } catch {
      this.error.set('The browser did not allow writing to the clipboard');
    }
  }

  protected ask(op: string, entry?: Entry) {
    const titles: Record<string, string> = { 'new-file': 'New file', 'new-folder': 'New folder', rename: 'Rename', delete: 'Delete' };
    this.dialog.set({ op, title: titles[op], name: entry?.name ?? '', entry });
  }

  protected async confirm() {
    const d = this.dialog();
    if (!d) return;
    const name = d.name.trim();
    if (d.op !== 'delete' && (!name || name.includes('/') || name === '.' || name === '..')) {
      this.dialog.set({ ...d, error: 'Use one name without /' });
      return;
    }
    try {
      if (d.op === 'rename') await this.change('rename', d.entry!, this.abs(name));
      else if (d.op === 'delete') await this.change('delete', d.entry!);
      else await this.api.post('/files/change', { machine: this.root()!.machine, op: d.op, path: this.abs(name) });
      this.dialog.set(null);
      this.load();
    } catch (e) {
      this.dialog.set({ ...d, error: (e as ApiError).message });
    }
  }

  protected async change(op: string, e: Entry, to?: string) {
    await this.api.post('/files/change', { machine: this.root()!.machine, op, path: this.abs(e.name), to });
    this.load();
  }
}

interface GitFile {
  path: string;
  index: string;
  worktree: string;
  /** A merge or rebase conflict: shown as C, its working-tree diff; + marks it resolved. */
  unmerged?: boolean;
}

/** Git changes of a workspace root: status, diff, stage/unstage, commit on explicit action. */
@Component({
  selector: 'rea-changes',
  imports: [FormsModule],
  styleUrl: './panels.css',
  template: `
    <header>
      <h3>Changes</h3>
      @if (branch()) { <span class="dim mono">{{ branch() }}</span> }
      <span class="spacer"></span>
      <button class="ghost" type="button" (click)="load()" title="Refresh">↻</button>
    </header>
    @if (roots().length > 1) {
      <select [ngModel]="rootIndex()" (ngModelChange)="rootIndex.set($event)" aria-label="Repository">
        @for (r of roots(); track $index) { <option [ngValue]="$index">{{ r.machine ?? 'This computer' }}: {{ r.path }}</option> }
      </select>
    }
    @if (error()) { <div class="error pad">{{ error() }}</div> }
    <ul class="list">
      @for (f of files(); track f.path) {
        <li [class.sel]="file() === f.path" (click)="diff(f)">
          <span class="badge" [class]="badge(f)" [attr.title]="f.unmerged ? 'Conflict: resolve it, then + marks it resolved' : null">{{ letter(f) }}</span>
          <span class="name">{{ f.path }}</span>
          <button class="ghost" type="button" (click)="$event.stopPropagation(); stage(f)">{{ staged(f) ? '−' : '+' }}</button>
        </li>
      } @empty { @if (!error()) { <li class="dim">No uncommitted changes</li> } }
    </ul>
    @if (diffText() !== null) { <pre class="diff">@for (l of diffLines(); track $index) {<span [class]="l.cls">{{ l.text }}
</span>}</pre> }
    <footer>
      <input [(ngModel)]="message" placeholder="Commit message" aria-label="Commit message" />
      <button type="button" [disabled]="!message.trim() || !anyStaged()" (click)="commit()">Commit</button>
    </footer>
    @if (done()) { <div class="dim pad">{{ done() }}</div> }`,
})
export class ChangesPanel {
  private api = inject(Api);
  readonly roots = input<Root[]>([]);
  protected rootIndex = signal(0);
  protected root = computed(() => this.roots()[this.rootIndex()] ?? null);
  protected files = signal<GitFile[]>([]);
  protected branch = signal('');
  protected error = signal('');
  protected file = signal('');
  protected diffText = signal<string | null>(null);
  protected done = signal('');
  protected message = '';
  protected anyStaged = computed(() => this.files().some((f) => this.staged(f)));
  protected diffLines = computed(() =>
    (this.diffText() ?? '').split('\n').map((text) => ({ text, cls: text.startsWith('+') ? 'add' : text.startsWith('-') ? 'del' : text.startsWith('@@') ? 'hunk' : '' })),
  );

  constructor() {
    effect(() => {
      if (this.root()) this.load();
    });
  }

  protected staged = (f: GitFile) => !f.unmerged && f.index !== '.' && f.index !== '?';
  protected letter = (f: GitFile) => (f.unmerged ? 'C' : f.index === '?' ? 'U' : this.staged(f) ? f.index : f.worktree);
  protected badge = (f: GitFile) =>
    'badge ' + (f.unmerged || this.letter(f) === 'D' ? 'del' : f.index === '?' || this.letter(f) === 'A' ? 'add' : 'mod');

  async load() {
    const r = this.root();
    if (!r) return;
    try {
      const s = await this.api.get(`/git/status${q({ machine: r.machine, path: r.path })}`);
      this.files.set(s.files);
      this.branch.set(s.branch ?? '');
      this.error.set('');
    } catch (e) {
      this.error.set((e as ApiError).message);
      this.files.set([]);
    }
  }

  protected async diff(f: GitFile) {
    const r = this.root()!;
    this.file.set(f.path);
    if (f.index === '?') {
      this.diffText.set('(new file, not tracked yet)');
      return;
    }
    const d = await this.api.get(`/git/diff${q({ machine: r.machine, path: r.path, file: f.path, staged: this.staged(f) })}`);
    this.diffText.set(d.diff || '(no textual changes)');
  }

  protected async stage(f: GitFile) {
    const r = this.root()!;
    try {
      await this.api.post('/git/stage', { machine: r.machine, root: r.path, file: f.path, stage: !this.staged(f) });
    } catch (e) {
      this.error.set((e as ApiError).message);
    }
    this.load();
  }

  protected async commit() {
    const r = this.root()!;
    try {
      const c = await this.api.post('/git/commit', { machine: r.machine, root: r.path, message: this.message });
      this.done.set(`Committed ${c.commit}`);
      this.message = '';
      this.diffText.set(null);
    } catch (e) {
      this.error.set((e as ApiError).message);
    }
    this.load();
  }
}
