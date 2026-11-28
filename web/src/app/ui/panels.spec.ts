import { TestBed } from '@angular/core/testing';
import { describe, expect, it, vi } from 'vitest';
import { FilesService } from '../core/files';
import { Machine } from '../core/wire';
import { ChangesPanel, FilesPanel, panelKey } from './panels';

const machine = (over: Partial<Machine> = {}): Machine =>
  ({ machine_id: 'mc_01hzx4p0a8m3k6r9t2w5y7z1c6', display_name: 'Desk', route: 'connector', state: 'online', role: 'desktop', rev: 1, ...over }) as Machine;

/** A machines upsert or a resync snapshot (a new Machine object) keeps the place in the folder
 *  tree (review S16 F16). */
describe('FilesPanel', () => {
  it('panelKey: id, route, online-or-not and what the machine shares matter, nothing else', () => {
    expect(panelKey(machine())).toBe(panelKey(machine({ display_name: 'Renamed', rev: 9 })));
    expect(panelKey(machine())).not.toBe(panelKey(machine({ state: 'offline' })));
    expect(panelKey(machine())).not.toBe(panelKey(machine({ machine_id: 'mc_other' })));
    // S14: a desktop turning Files or Git on (or sharing another folder) reloads the roots.
    const caps = { view: true, layout_edit: true, control: false, start: false, end: false, files: false, git: false, agent_answer: false };
    expect(panelKey(machine({ capabilities: caps } as any))).not.toBe(panelKey(machine({ capabilities: { ...caps, files: true } } as any)));
    expect(panelKey(machine({ capabilities: caps } as any))).not.toBe(panelKey(machine({ capabilities: caps, roots: [{ id: 'r1', label: 'W' }] } as any)));
    expect(panelKey(machine({ capabilities: { ...caps, control: true } } as any))).toBe(panelKey(machine({ capabilities: caps } as any)));
    // S14 narrowing: turning git_write on reloads the roots too.
    expect(panelKey(machine({ capabilities: { ...caps, git: true } } as any))).not.toBe(panelKey(machine({ capabilities: { ...caps, git: true, git_write: true } } as any)));
  });

  it('a new object for the same machine does not reload the roots or reset the folder', async () => {
    const roots = vi.fn(async () => [{ key: 'v2:r1', label: 'r1', machineId: 'mc', root: 'r1', files: true, git: true, gitWrite: false, transfers: true, route: 'connector' }]);
    const list = vi.fn(async () => []);
    await TestBed.configureTestingModule({ imports: [FilesPanel], providers: [{ provide: FilesService, useValue: { roots, list } }] }).compileComponents();
    const f = TestBed.createComponent(FilesPanel);
    f.componentRef.setInput('machine', machine());
    f.detectChanges();
    await f.whenStable();
    expect(roots).toHaveBeenCalledTimes(1);
    await vi.waitFor(() => expect((f.componentInstance as any).rootKey()).toBe('v2:r1'));
    // The person opened a folder.
    (f.componentInstance as any).rel.set('src');
    // A machines upsert (rename, policy) and a resync snapshot: new objects, same machine.
    f.componentRef.setInput('machine', machine({ display_name: 'Desk 2', rev: 2 }));
    f.detectChanges();
    await f.whenStable();
    f.componentRef.setInput('machine', machine({ display_name: 'Desk 2', rev: 2 }));
    f.detectChanges();
    await f.whenStable();
    expect(roots).toHaveBeenCalledTimes(1);
    expect((f.componentInstance as any).rel()).toBe('src');
    // Back online after being offline: roots read again, the folder kept.
    f.componentRef.setInput('machine', machine({ state: 'offline' }));
    f.detectChanges();
    await f.whenStable();
    f.componentRef.setInput('machine', machine());
    f.detectChanges();
    await f.whenStable();
    await vi.waitFor(() => expect(roots).toHaveBeenCalledTimes(3));
    await vi.waitFor(() => expect(list).toHaveBeenCalledTimes(3));
    expect((f.componentInstance as any).rel()).toBe('src');
  });

  it('S14 narrowing: dotfiles and dot-folders are read-only: their actions are disabled and say why', async () => {
    const roots = vi.fn(async () => [{ key: 'v2:r1', label: 'r1', machineId: 'mc', root: 'r1', files: true, git: true, gitWrite: false, transfers: true, route: 'connector' }]);
    const list = vi.fn(async () => [
      { name: '.gitattributes', kind: 'file', size: 1 },
      { name: 'notes.txt', kind: 'file', size: 1 },
    ]);
    const change = vi.fn(async () => ({ status: 'done', value: {} }));
    await TestBed.configureTestingModule({ imports: [FilesPanel], providers: [{ provide: FilesService, useValue: { roots, list, change, downloadUrl: () => '#' } }] }).compileComponents();
    const f = TestBed.createComponent(FilesPanel);
    f.componentRef.setInput('machine', machine());
    f.detectChanges();
    await f.whenStable();
    await vi.waitFor(() => expect(list).toHaveBeenCalled());
    f.detectChanges();
    const c = f.componentInstance as any;
    c.selected.set('.gitattributes');
    f.detectChanges();
    const el: HTMLElement = f.nativeElement;
    const acts = () => [...el.querySelectorAll('.acts button')] as HTMLButtonElement[];
    expect(acts().map((b) => b.textContent?.trim())).toEqual(['Rename', 'Duplicate', 'Delete']);
    expect(acts().every((b) => b.disabled)).toBe(true);
    expect(acts()[0].title).toContain("starting with '.'");
    expect(el.textContent).toContain('Read-only from the Hub');
    c.selected.set('notes.txt');
    f.detectChanges();
    expect(acts().some((b) => b.disabled)).toBe(false);
    // Inside a dot-folder: New and Upload are disabled too.
    c.rel.set('.config');
    f.detectChanges();
    const header = [...el.querySelectorAll('header button')] as HTMLButtonElement[];
    expect(header.filter((b) => ['New file', 'New folder', 'Upload'].includes(b.textContent?.trim() ?? '')).every((b) => b.disabled)).toBe(true);
    expect(el.textContent).toContain('This folder is read-only from the Hub');
    expect(change).not.toHaveBeenCalled();
  });

  it('S14 narrowing review F9: a shared folder the desktop keeps read-only disables every write and says why', async () => {
    const why = 'this shared folder is or lies in a dot-folder of the home folder (~/.config, ~/.local and the like)';
    const roots = vi.fn(async () => [{ key: 'v2:r2', label: 'Cfg', machineId: 'mc', root: 'r2', files: true, git: true, gitWrite: false, transfers: true, route: 'connector', readOnly: why }]);
    const list = vi.fn(async () => [{ name: 'notes.txt', kind: 'file', size: 1 }]);
    const change = vi.fn(async () => ({ status: 'done', value: {} }));
    await TestBed.configureTestingModule({ imports: [FilesPanel], providers: [{ provide: FilesService, useValue: { roots, list, change, downloadUrl: () => '#' } }] }).compileComponents();
    const f = TestBed.createComponent(FilesPanel);
    f.componentRef.setInput('machine', machine());
    f.detectChanges();
    await f.whenStable();
    await vi.waitFor(() => expect(list).toHaveBeenCalled());
    f.detectChanges();
    const c = f.componentInstance as any;
    c.selected.set('notes.txt');
    f.detectChanges();
    const el: HTMLElement = f.nativeElement;
    const acts = [...el.querySelectorAll('.acts button')] as HTMLButtonElement[];
    expect(acts.length).toBe(3);
    expect(acts.every((b) => b.disabled && b.title.includes('dot-folder of the home folder'))).toBe(true);
    const header = [...el.querySelectorAll('header button')] as HTMLButtonElement[];
    expect(header.filter((b) => ['New file', 'New folder', 'Upload'].includes(b.textContent?.trim() ?? '')).every((b) => b.disabled)).toBe(true);
    expect(el.querySelector('.read-only-root')?.textContent).toContain('This shared folder is read-only from the Hub');
    expect(el.textContent).not.toContain("names starting with '.' are changed on the machine itself");
    expect(change).not.toHaveBeenCalled();
  });
});

describe('ChangesPanel (S14 narrowing)', () => {
  const status = vi.fn(async () => ({ branch: 'main', files: [{ path: 'a.txt', index: '.', worktree: 'M' }] }));

  async function panel(gitWrite: boolean, route = 'connector') {
    const roots = vi.fn(async () => [{ key: 'v2:r1', label: 'r1', machineId: 'mc', root: 'r1', files: true, git: true, gitWrite, transfers: route === 'connector', route }]);
    const gitStage = vi.fn(async () => ({ status: 'done', value: {} }));
    TestBed.resetTestingModule();
    await TestBed.configureTestingModule({ imports: [ChangesPanel], providers: [{ provide: FilesService, useValue: { roots, gitStatus: status, gitStage } }] }).compileComponents();
    const f = TestBed.createComponent(ChangesPanel);
    f.componentRef.setInput('machine', machine({ route } as any));
    f.detectChanges();
    await f.whenStable();
    await vi.waitFor(() => expect(status).toHaveBeenCalled());
    await f.whenStable();
    f.detectChanges();
    return { f, el: f.nativeElement as HTMLElement, gitStage };
  }

  it('git writes off: "Commits are off on <machine>" with how to turn them on; stage and commit disabled; status still shown', async () => {
    const { el } = await panel(false);
    expect(el.querySelector('.git-write-off')?.textContent).toContain('Commits are off on Desk');
    expect(el.querySelector('.git-write-off')?.textContent).toContain('Settings › Ecosystem');
    expect(el.textContent).toContain('a.txt');
    const stage = el.querySelector('li button') as HTMLButtonElement;
    expect(stage.disabled).toBe(true);
    const commit = [...el.querySelectorAll('footer button')].find((b) => b.textContent?.trim() === 'Commit') as HTMLButtonElement;
    expect(commit.disabled).toBe(true);
    const hub = await panel(false, 'hub-core');
    expect(hub.el.querySelector('.git-write-off')?.textContent).toContain('REA_GW_GIT_WRITE');
  });

  it('git writes on: no notice, staging is offered', async () => {
    const { el } = await panel(true);
    expect(el.querySelector('.git-write-off')).toBeNull();
    expect((el.querySelector('li button') as HTMLButtonElement).disabled).toBe(false);
  });
});
