import { TestBed } from '@angular/core/testing';
import { describe, expect, it, vi } from 'vitest';
import { FilesService } from '../core/files';
import { Machine } from '../core/wire';
import { FilesPanel, panelKey } from './panels';

const machine = (over: Partial<Machine> = {}): Machine =>
  ({ machine_id: 'mc_01hzx4p0a8m3k6r9t2w5y7z1c6', display_name: 'Desk', route: 'connector', state: 'online', role: 'desktop', rev: 1, ...over }) as Machine;

/** A machines upsert or a resync snapshot (a new Machine object) keeps the place in the folder
 *  tree (review S16 F16). */
describe('FilesPanel', () => {
  it('panelKey: only id, route and online-or-not matter', () => {
    expect(panelKey(machine())).toBe(panelKey(machine({ display_name: 'Renamed', rev: 9 })));
    expect(panelKey(machine())).not.toBe(panelKey(machine({ state: 'offline' })));
    expect(panelKey(machine())).not.toBe(panelKey(machine({ machine_id: 'mc_other' })));
  });

  it('a new object for the same machine does not reload the roots or reset the folder', async () => {
    const roots = vi.fn(async () => [{ key: 'v2:r1', label: 'r1', v2: { machineId: 'mc', root: 'r1' } }]);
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
});
