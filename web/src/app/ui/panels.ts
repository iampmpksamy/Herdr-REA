import { ChangeDetectionStrategy, Component, computed, effect, inject, input, signal, untracked } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { ApiError } from '../core/api';
import { DisplayTextPipe } from '../core/display';
import { FilesService, FsEntry, FsRoot, GitFile, Outcome, PROTECTED_TEXT, badName, gitWriteHelp, isProtectedName, protectedPath } from '../core/files';
import { errorText } from '../core/notices';
import { Capabilities, Machine } from '../core/wire';
import { Autofocus } from './autofocus';

/** The machine facts the Files and Changes roots depend on: id, route, online or not, and what
 *  its owner shares (Files and Git on or off, the shared folders; a desktop's policy, S14). */
export function panelKey(m: Machine): string {
  const c: Partial<Capabilities> = m.capabilities ?? {};
  const roots = (m.roots ?? []).map((r) => r.id).join(',');
  return `${m.machine_id}|${m.route}|${m.state === 'online' ? 'online' : 'off'}|${c.files ? 'f' : '-'}${c.git ? 'g' : '-'}${c.git_write ? 'w' : '-'}|${roots}`;
}

/** What a change whose answer was lost tells the person (it is never sent again by itself). */
export const UNKNOWN = 'The outcome is unknown: refresh and look before you try again';

/**
 * Files and Changes of the machine a space lives on (contract SpacePage: "Files and Changes
 * panels go through the /api/v2/machines/{id}/files|git routes", for every machine since S14).
 * A machine whose owner turned Files or Git off says so; a Hub without the routes says that.
 * File contents and diffs are shown as text only (Angular interpolation). Uploads and downloads
 * are offered on desktops (their connector streams them).
 */
@Component({
  selector: 'rea-files',
  imports: [FormsModule, DisplayTextPipe, Autofocus],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styleUrl: './panels.css',
  template: `
    <header>
      <h3>Files</h3>
      <span class="spacer"></span>
      @if (root()?.files) {
        <button class="btn ghost sm" type="button" [disabled]="inProtected()" [attr.title]="inProtected() ? protectedText : null" (click)="ask('new-file')">New file</button>
        <button class="btn ghost sm" type="button" [disabled]="inProtected()" [attr.title]="inProtected() ? protectedText : null" (click)="ask('new-folder')">New folder</button>
        @if (root()?.transfers) {
          <button class="btn ghost sm" type="button" [disabled]="inProtected()" [attr.title]="inProtected() ? protectedText : null" (click)="picker.click()">Upload</button>
          <input #picker type="file" hidden aria-label="File to upload" (change)="upload(picker)" />
        }
        <button class="icon-btn" type="button" aria-label="Refresh" (click)="load()">↻</button>
      }
    </header>
    @if (unavailable()) {
      <p class="hint pad">{{ unavailable() }}</p>
    } @else if (root() && !root()!.files) {
      <p class="hint pad">Files are turned off on {{ machine().display_name | displayText: 40 }}: its owner can turn them on in the desktop's Settings › Ecosystem.</p>
    } @else {
      @if (roots().length > 1) {
        <select [ngModel]="rootKey()" (ngModelChange)="pick($event)" aria-label="Folder">
          @for (r of roots(); track r.key) { <option [value]="r.key">{{ r.label | displayText: 80 }}</option> }
        </select>
      }
      @if (root(); as r) {
        <nav class="crumbs">
          @if (rel()) { <button class="icon-btn" type="button" (click)="up()" aria-label="Up one folder">↑</button> }
          <span class="mono">{{ r.label | displayText: 60 }}/{{ rel() | displayText: 200 }}</span>
        </nav>
        @if (error()) { <div class="error pad" role="alert">{{ error() }}</div> }
        @if (note()) { <div class="dim pad" role="status">{{ note() }}</div> }
        @if (root()?.readOnly) { <p class="hint pad read-only-root" role="note">This shared folder is read-only from the Hub: {{ root()!.readOnly! | displayText: 400 }}</p> }
        @else if (inProtected()) { <p class="hint pad" role="note">This folder is read-only from the Hub. {{ protectedText }}</p> }
        <ul class="list" role="listbox" aria-label="Files">
          @for (e of entries(); track e.name) {
            <li [class.sel]="selected() === e.name" (click)="open(e)" role="option" [attr.aria-selected]="selected() === e.name">
              <span class="icon" aria-hidden="true">{{ e.kind === 'folder' ? '▸' : e.kind === 'link' ? '↪' : '·' }}</span>
              <span class="name">{{ e.name | displayText: 200 }}</span>
              @if (selected() === e.name) {
                <span class="acts" (click)="$event.stopPropagation()">
                  @if (e.kind === 'file' && root()?.transfers) {
                    <a class="btn ghost sm" [href]="downloadUrl(e)" download>Download</a>
                  }
                  <button class="btn ghost sm" type="button" [disabled]="locked(e)" [attr.title]="locked(e) ? protectedText : null" (click)="ask('rename', e)">Rename</button>
                  <button class="btn ghost sm" type="button" [disabled]="locked(e)" [attr.title]="locked(e) ? protectedText : null" (click)="change('duplicate', e)">Duplicate</button>
                  <button class="btn danger sm" type="button" [disabled]="locked(e)" [attr.title]="locked(e) ? protectedText : null" (click)="ask('delete', e)">Delete</button>
                </span>
                @if (locked(e) && !root()?.readOnly) { <span class="hint protected" role="note">Read-only from the Hub: names starting with '.' are changed on the machine itself.</span> }
              }
            </li>
          } @empty { <li class="dim">Empty folder</li> }
        </ul>
        @if (preview() !== null) {
          <section class="preview">
            <div class="row"><span class="mono dim">{{ previewName() | displayText: 120 }}</span><span class="spacer"></span>
              <button class="icon-btn" type="button" aria-label="Close preview" (click)="preview.set(null)">✕</button></div>
            <pre>{{ preview() }}</pre>
          </section>
        }
      } @else if (!loading()) {
        <p class="hint pad">This machine shares no folders with the Hub.</p>
      }
    }
    @if (dialog(); as d) {
      <div class="dialog-backdrop" (click)="dialog.set(null)">
        <form class="dialog" role="dialog" [attr.aria-label]="d.title" (click)="$event.stopPropagation()" (ngSubmit)="confirm()">
          <h3>{{ d.title }}</h3>
          @if (d.op === 'delete') {
            <p class="hint">Move {{ d.name | displayText: 80 }} to the trash on {{ machine().display_name | displayText: 40 }}?</p>
          } @else {
            <label class="field"><span>Name</span><input name="n" [(ngModel)]="d.name" reaAutofocus aria-label="Name" /></label>
          }
          @if (d.error) { <div class="error" role="alert">{{ d.error }}</div> }
          <div class="actions"><button class="btn" type="button" (click)="dialog.set(null)">Cancel</button>
            <button class="btn primary" type="submit">{{ d.op === 'delete' ? 'Move to trash' : 'Save' }}</button></div>
        </form>
      </div>
    }
  `,
})
export class FilesPanel {
  private files = inject(FilesService);
  readonly machine = input.required<Machine>();
  protected roots = signal<FsRoot[]>([]);
  protected rootKey = signal('');
  protected root = computed(() => this.roots().find((r) => r.key === this.rootKey()) ?? null);
  protected rel = signal('');
  protected entries = signal<FsEntry[]>([]);
  protected selected = signal('');
  protected error = signal('');
  protected unavailable = signal('');
  protected loading = signal(true);
  protected preview = signal<string | null>(null);
  protected previewName = signal('');
  protected note = signal('');
  protected dialog = signal<{ op: string; title: string; name: string; entry?: FsEntry; error?: string } | null>(null);
  /** S14 narrowing: the open folder lies in a dot-folder (every write there is refused), or (its
   *  review, F9) the shared folder itself is read-only on the desktop (the Hub says why). */
  protected inProtected = computed(() => !!this.root()?.readOnly || protectedPath(this.rel()));
  protected get protectedText(): string {
    const why = this.root()?.readOnly;
    return why ? `This shared folder is read-only from the Hub: ${why}` : PROTECTED_TEXT;
  }
  /** S14 narrowing: no write names a dotfile or dot-folder (or anything in one). */
  protected locked = (e: FsEntry) => this.inProtected() || isProtectedName(e.name);

  /** What the roots depend on. A machines upsert or a resync snapshot hands a new object with
   *  the same values: that must not reset the place in the folder tree (review S16 F16). */
  private key = computed(() => panelKey(this.machine()));
  private loadedFor = '';

  constructor() {
    effect(() => {
      const key = this.key();
      untracked(() => this.loadRoots(this.machine(), key));
    });
  }

  private async loadRoots(m: Machine, key: string) {
    const sameMachine = this.loadedFor.split('|')[0] === m.machine_id;
    this.loadedFor = key;
    this.loading.set(true);
    this.unavailable.set('');
    try {
      const r = await this.files.roots(m);
      this.roots.set(r);
      // The same machine back (online again, another route): keep the folder and the preview.
      if (sameMachine && r.some((x) => x.key === this.rootKey())) this.load();
      else this.pick(r[0]?.key ?? '');
    } catch (e) {
      this.roots.set([]);
      this.unavailable.set((e as ApiError).unavailable ? `Files on ${m.display_name} are not available through this Hub yet.` : errorText(e));
    } finally {
      this.loading.set(false);
    }
  }

  protected pick(key: string) {
    this.rootKey.set(key);
    this.rel.set('');
    this.preview.set(null);
    this.load();
  }

  private child(name: string) {
    return this.rel() ? `${this.rel()}/${name}` : name;
  }

  async load() {
    const r = this.root();
    if (!r || !r.files) return;
    try {
      this.entries.set(await this.files.list(r, this.rel()));
      this.error.set('');
    } catch (e) {
      this.error.set(errorText(e));
    }
  }

  protected async open(e: FsEntry) {
    this.selected.set(e.name);
    if (e.kind === 'folder') {
      this.rel.set(this.child(e.name));
      this.preview.set(null);
      return this.load();
    }
    try {
      const res = await this.files.preview(this.root()!, this.child(e.name));
      this.previewName.set(e.name);
      this.preview.set(res.binary ? '(binary file)' : res.text + (res.truncated ? '\n… (shortened)' : ''));
    } catch (err) {
      this.error.set(errorText(err));
    }
  }

  protected up() {
    const p = this.rel();
    this.rel.set(p.includes('/') ? p.slice(0, p.lastIndexOf('/')) : '');
    this.preview.set(null);
    this.load();
  }

  protected ask(op: string, entry?: FsEntry) {
    const titles: Record<string, string> = { 'new-file': 'New file', 'new-folder': 'New folder', rename: 'Rename', delete: 'Move to trash' };
    this.dialog.set({ op, title: titles[op], name: entry?.name ?? '', entry });
  }

  protected async confirm() {
    const d = this.dialog();
    if (!d) return;
    const name = d.name.trim();
    const bad = d.op === 'delete' ? null : badName(d.name);
    if (bad) {
      this.dialog.set({ ...d, error: bad });
      return;
    }
    try {
      let r: Outcome<any>;
      if (d.op === 'rename') r = await this.files.change(this.root()!, 'rename', this.child(d.entry!.name), this.child(name));
      else if (d.op === 'delete') r = await this.files.change(this.root()!, 'delete', this.child(d.entry!.name));
      else r = await this.files.change(this.root()!, d.op, this.child(name));
      this.dialog.set(null);
      this.note.set(r.status === 'unknown' ? UNKNOWN : '');
      this.load();
    } catch (e) {
      this.dialog.set({ ...d, error: errorText(e) });
    }
  }

  protected async change(op: string, e: FsEntry) {
    try {
      const r = await this.files.change(this.root()!, op, this.child(e.name));
      this.note.set(r.status === 'unknown' ? UNKNOWN : '');
    } catch (err) {
      this.error.set(errorText(err));
    }
    this.load();
  }

  protected downloadUrl(e: FsEntry): string {
    return this.files.downloadUrl(this.root()!, this.child(e.name));
  }

  /** Uploads the picked file into the open folder, never over an existing name. */
  protected async upload(input: HTMLInputElement) {
    const file = input.files?.[0];
    input.value = '';
    const root = this.root();
    if (!file || !root) return;
    const bad = badName(file.name);
    if (bad) {
      this.error.set(`${file.name}: ${bad}`);
      return;
    }
    this.error.set('');
    this.note.set(`Uploading ${file.name}…`);
    try {
      const r = await this.files.upload(root, this.child(file.name), file, (done, total) => this.note.set(`Uploading ${file.name}: ${Math.round((done * 100) / Math.max(total, 1))}%`));
      this.note.set(r.status === 'unknown' ? UNKNOWN : `Uploaded ${file.name}`);
    } catch (e) {
      this.note.set('');
      this.error.set(errorText(e));
    }
    this.load();
  }
}

/** Git changes of a machine's folder: status, diff, stage/unstage, commit on explicit action. */
@Component({
  selector: 'rea-changes',
  imports: [FormsModule, DisplayTextPipe],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styleUrl: './panels.css',
  template: `
    <header>
      <h3>Changes</h3>
      @if (branch()) { <span class="dim mono">{{ branch() | displayText: 60 }}</span> }
      <span class="spacer"></span>
      @if (root()) { <button class="icon-btn" type="button" aria-label="Refresh" (click)="load()">↻</button> }
    </header>
    @if (unavailable()) {
      <p class="hint pad">{{ unavailable() }}</p>
    } @else if (root() && !root()!.git) {
      <p class="hint pad">Git is turned off on {{ machine().display_name | displayText: 40 }}: its owner can turn it on in the desktop's Settings › Ecosystem.</p>
    } @else {
      @if (roots().length > 1) {
        <select [ngModel]="rootKey()" (ngModelChange)="rootKey.set($event); load()" aria-label="Repository">
          @for (r of roots(); track r.key) { <option [value]="r.key">{{ r.label | displayText: 80 }}</option> }
        </select>
      }
      @if (error()) { <div class="error pad" role="alert">{{ error() }}</div> }
      @if (root() && !root()!.gitWrite) { <p class="hint pad git-write-off" role="note">{{ gitWriteHelp(root()!, machine().display_name, machine().app_version) }}</p> }
      <ul class="list" aria-label="Changed files">
        @for (f of files(); track f.path) {
          <li [class.sel]="file() === f.path" (click)="diff(f)">
            <span [class]="badge(f)" [attr.title]="f.unmerged ? 'Conflict: resolve it, then + marks it resolved' : null">{{ letter(f) }}</span>
            <span class="name">{{ f.path | displayText: 200 }}</span>
            <button class="btn ghost sm" type="button" [disabled]="!root()?.gitWrite" [attr.title]="root()?.gitWrite ? null : 'Commits are off on this machine'" [attr.aria-label]="(staged(f) ? 'Unstage ' : 'Stage ') + f.path" (click)="$event.stopPropagation(); stage(f)">{{ staged(f) ? '−' : '+' }}</button>
          </li>
        } @empty { @if (!error() && root()) { <li class="dim">No uncommitted changes</li> } }
      </ul>
      @if (diffText() !== null) { <pre class="diff">@for (l of diffLines(); track $index) {<span [class]="l.cls">{{ l.text }}
</span>}</pre> }
      <footer>
        <input [(ngModel)]="message" placeholder="Commit message" aria-label="Commit message" [disabled]="!root()?.gitWrite" />
        <button class="btn primary sm" type="button" [disabled]="!root()?.gitWrite || !message.trim() || !anyStaged() || committing()" (click)="commit()">Commit</button>
      </footer>
      @if (done()) { <div class="dim pad">{{ done() }}</div> }
    }
  `,
})
export class ChangesPanel {
  private fs = inject(FilesService);
  readonly machine = input.required<Machine>();
  protected roots = signal<FsRoot[]>([]);
  protected rootKey = signal('');
  protected root = computed(() => this.roots().find((r) => r.key === this.rootKey()) ?? null);
  protected files = signal<GitFile[]>([]);
  protected branch = signal('');
  protected error = signal('');
  protected unavailable = signal('');
  protected file = signal('');
  protected diffText = signal<string | null>(null);
  protected done = signal('');
  protected committing = signal(false);
  protected message = '';
  protected anyStaged = computed(() => this.files().some((f) => this.staged(f)));
  protected diffLines = computed(() =>
    (this.diffText() ?? '').split('\n').map((text) => ({ text, cls: text.startsWith('+') ? 'add' : text.startsWith('-') ? 'del' : text.startsWith('@@') ? 'hunk' : '' })),
  );

  private key = computed(() => panelKey(this.machine()));
  private loadedFor = '';

  constructor() {
    effect(() => {
      const key = this.key();
      untracked(async () => {
        const m = this.machine();
        const sameMachine = this.loadedFor.split('|')[0] === m.machine_id;
        this.loadedFor = key;
        this.unavailable.set('');
        try {
          const r = await this.fs.roots(m);
          this.roots.set(r);
          // The same machine back: keep the chosen root and the open diff.
          if (!(sameMachine && r.some((x) => x.key === this.rootKey()))) this.rootKey.set(r[0]?.key ?? '');
          this.load();
        } catch (e) {
          this.roots.set([]);
          this.unavailable.set((e as ApiError).unavailable ? `Changes on ${m.display_name} are not available through this Hub yet.` : errorText(e));
        }
      });
    });
  }

  protected staged = (f: GitFile) => !f.unmerged && f.index !== '.' && f.index !== '?';
  protected readonly gitWriteHelp = gitWriteHelp;
  protected letter = (f: GitFile) => (f.unmerged ? 'C' : f.index === '?' ? 'U' : this.staged(f) ? f.index : f.worktree);
  protected badge = (f: GitFile) => 'badge ' + (f.unmerged || this.letter(f) === 'D' ? 'del' : f.index === '?' || this.letter(f) === 'A' ? 'add' : 'mod');

  async load() {
    const r = this.root();
    if (!r || !r.git) return;
    try {
      const s = await this.fs.gitStatus(r);
      this.files.set(s.files);
      this.branch.set(s.branch);
      this.error.set('');
    } catch (e) {
      this.error.set(errorText(e));
      this.files.set([]);
    }
  }

  protected async diff(f: GitFile) {
    this.file.set(f.path);
    if (f.index === '?') {
      this.diffText.set('(new file, not tracked yet)');
      return;
    }
    try {
      this.diffText.set((await this.fs.gitDiff(this.root()!, f.path, this.staged(f))) || '(no textual changes)');
    } catch (e) {
      this.error.set(errorText(e));
    }
  }

  protected async stage(f: GitFile) {
    try {
      const r = await this.fs.gitStage(this.root()!, f.path, !this.staged(f));
      if (r.status === 'unknown') this.done.set(UNKNOWN);
    } catch (e) {
      this.error.set(errorText(e));
    }
    this.load();
  }

  /** Commits only on this click: sent once, never again by itself. A lost answer keeps the
   *  message and says so (the person looks at the repository before committing again). */
  protected async commit() {
    this.committing.set(true);
    try {
      const r = await this.fs.gitCommit(this.root()!, this.message);
      if (r.status === 'done') {
        this.done.set(`Committed ${r.value}`);
        this.message = '';
        this.diffText.set(null);
      } else {
        this.done.set(UNKNOWN);
      }
    } catch (e) {
      this.error.set(errorText(e));
    } finally {
      this.committing.set(false);
    }
    this.load();
  }
}
