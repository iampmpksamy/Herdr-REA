import { TestBed } from '@angular/core/testing';
import { describe, expect, it } from 'vitest';
import { NameDialog, RemoveDialog } from './dialogs';

/** Ops conflict UI: a refused rename keeps what was typed and says why; ending terminals needs a
 *  second, explicit confirmation. */
describe('dialogs', () => {
  it('NameDialog keeps the typed text when the Hub refuses it', async () => {
    await TestBed.configureTestingModule({ imports: [NameDialog] }).compileComponents();
    const f = TestBed.createComponent(NameDialog);
    f.componentRef.setInput('title', 'Rename space');
    f.componentRef.setInput('initial', 'api');
    f.detectChanges();
    await f.whenStable();
    const input: HTMLInputElement = f.nativeElement.querySelector('input');
    input.value = 'api server';
    input.dispatchEvent(new Event('input'));
    f.detectChanges();
    const saved: string[] = [];
    f.componentInstance.save.subscribe((v) => saved.push(v));
    (f.nativeElement.querySelector('form') as HTMLFormElement).dispatchEvent(new Event('submit'));
    expect(saved).toEqual(['api server']);
    // The Hub answers name_changed: the dialog shows why and the text stays.
    f.componentRef.setInput('error', 'It was renamed on another device meanwhile. Your text is kept: save again to use it.');
    f.detectChanges();
    await f.whenStable();
    expect(f.nativeElement.querySelector('[role=alert]').textContent).toContain('Your text is kept');
    expect((f.nativeElement.querySelector('input') as HTMLInputElement).value).toBe('api server');
  });

  it('RemoveDialog: detach is the default; ending asks once more', async () => {
    await TestBed.configureTestingModule({ imports: [RemoveDialog] }).compileComponents();
    const f = TestBed.createComponent(RemoveDialog);
    f.componentRef.setInput('title', 'Close tab');
    f.componentRef.setInput('count', 2);
    f.detectChanges();
    const chosen: string[] = [];
    f.componentInstance.choose.subscribe((v) => chosen.push(v));
    const buttons = () => Array.from(f.nativeElement.querySelectorAll('button')) as HTMLButtonElement[];
    expect(buttons().map((b) => b.textContent!.trim())).toEqual(['Cancel', 'End terminals', 'Keep terminals running (detach)']);
    buttons()[1].click();
    f.detectChanges();
    expect(chosen).toEqual([]);
    expect(f.nativeElement.textContent).toContain('cannot be brought back');
    buttons().find((b) => b.textContent!.includes('End terminals'))!.click();
    expect(chosen).toEqual(['end']);
  });
});
