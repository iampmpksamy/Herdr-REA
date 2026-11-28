import { ChangeDetectionStrategy, Component, ElementRef, Injectable, computed, effect, inject, signal, untracked, viewChild } from '@angular/core';
import { Router } from '@angular/router';
import { Api } from '../core/api';
import { displayText } from '../core/display';
import { SyncService } from '../core/sync';
import { terminalLabel } from '../core/terms';
import { WorkspaceStore } from '../core/workspace-store';
import { Launcher } from './launcher';

export interface PaletteItem {
  label: string;
  hint: string;
  group: string;
  run: () => void;
}

/** The command palette (Ctrl+K). Pages add their own commands while shown. */
@Injectable({ providedIn: 'root' })
export class Palette {
  readonly open = signal(false);
  readonly context = signal<PaletteItem[]>([]);
  toggle() {
    this.open.update((v) => !v);
  }
}

@Component({
  selector: 'rea-palette',
  changeDetection: ChangeDetectionStrategy.OnPush,
  styles: [
    `
      .dialog { padding: 10px; gap: 6px; width: min(600px, 100%); }
      ul { list-style: none; margin: 0; padding: 0; max-height: 52vh; overflow: auto; }
      li button { display: flex; width: 100%; align-items: center; gap: 10px; text-align: left; padding: 9px 10px; border-radius: 8px; border: 0; background: none; color: var(--text2); }
      li button.sel { background: var(--control); color: var(--text); }
      .group { font-size: 11px; color: var(--label); width: 72px; flex: 0 0 auto; }
      .lbl { flex: 1 1 auto; min-width: 0; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
      kbd, .hint2 { font: 11px var(--mono); color: var(--muted); }
      input { width: 100%; }
    `,
  ],
  template: `
    @if (palette.open()) {
      <div class="dialog-backdrop" (click)="close()">
        <div class="dialog" role="dialog" aria-label="Commands" (click)="$event.stopPropagation()">
          <input #q autofocus placeholder="Type a command, a space or a terminal" [value]="query()" (input)="setQuery($any($event.target).value)"
                 (keydown)="keys($event)" aria-label="Command" role="combobox" aria-controls="palette-list" [attr.aria-activedescendant]="'pi-' + sel()" />
          <ul id="palette-list" role="listbox">
            @for (i of items(); track $index) {
              <li role="option" [id]="'pi-' + $index" [attr.aria-selected]="sel() === $index">
                <button type="button" [class.sel]="sel() === $index" (click)="run($index)" (mousemove)="sel.set($index)">
                  <span class="group">{{ i.group }}</span><span class="lbl">{{ i.label }}</span><kbd>{{ i.hint }}</kbd>
                </button>
              </li>
            } @empty { <li class="empty">Nothing matches.</li> }
          </ul>
        </div>
      </div>
    }
  `,
})
export class PaletteView {
  protected palette = inject(Palette);
  private router = inject(Router);
  private api = inject(Api);
  private sync = inject(SyncService);
  private store = inject(WorkspaceStore);
  private launcher = inject(Launcher);
  protected query = signal('');
  protected sel = signal(0);
  private input = viewChild<ElementRef<HTMLInputElement>>('q');

  constructor() {
    effect(() => {
      if (this.palette.open()) untracked(() => (this.query.set(''), this.sel.set(0)));
    });
    // autofocus is not applied to elements inserted later: focus the field once it exists.
    effect(() => this.input()?.nativeElement.focus());
  }

  private all = computed<PaletteItem[]>(() => {
    const go = (url: string) => () => this.router.navigateByUrl(url);
    const items: PaletteItem[] = [
      ...this.palette.context(),
      { group: 'Create', label: 'New terminal', hint: 'Ctrl+Shift+T', run: () => this.launcher.open({ kind: 'shell' }) },
      { group: 'Create', label: 'Start an agent', hint: '', run: () => this.launcher.open({ kind: 'agent' }) },
      { group: 'Go to', label: 'Home', hint: '', run: go('/') },
      { group: 'Go to', label: 'Spaces', hint: '', run: go('/spaces') },
      { group: 'Go to', label: 'Agents', hint: '', run: go('/agents') },
      { group: 'Go to', label: 'Machines', hint: '', run: go('/machines') },
      { group: 'Go to', label: 'Settings', hint: '', run: go('/settings/account') },
      { group: 'Go to', label: 'Pair a device', hint: '', run: go('/pair') },
      { group: 'Go to', label: 'Sync health', hint: '', run: go('/settings/sync') },
    ];
    for (const m of this.store.tree())
      for (const s of m.spaces)
        items.push({ group: 'Space', label: `${s.name} · ${displayText(m.machine.display_name, 40)}`, hint: '', run: go(`/spaces/${m.machine.machine_id}/${s.id}`) });
    for (const t of this.sync.terminals())
      if (t.state === 'live')
        items.push({ group: 'Terminal', label: terminalLabel(t), hint: t.address, run: () => this.router.navigate(['/t', t.core_id, t.address]) });
    items.push({ group: 'Account', label: 'Sign out', hint: '', run: () => this.api.logout() });
    return items;
  });

  protected items = computed(() => {
    const f = this.query().trim().toLowerCase();
    return this.all()
      .filter((i) => !f || i.label.toLowerCase().includes(f) || i.group.toLowerCase().includes(f) || i.hint.toLowerCase().includes(f))
      .slice(0, 40);
  });

  protected setQuery(v: string) {
    this.query.set(v);
    this.sel.set(0);
  }

  protected keys(e: KeyboardEvent) {
    const n = this.items().length;
    if (e.key === 'ArrowDown') {
      e.preventDefault();
      this.sel.set(n ? (this.sel() + 1) % n : 0);
    } else if (e.key === 'ArrowUp') {
      e.preventDefault();
      this.sel.set(n ? (this.sel() - 1 + n) % n : 0);
    } else if (e.key === 'Enter') {
      e.preventDefault();
      this.run(this.sel());
    } else if (e.key === 'Escape') {
      this.close();
    }
  }

  protected run(i: number) {
    const item = this.items()[i];
    this.close();
    item?.run();
  }

  protected close() {
    this.palette.open.set(false);
  }
}
