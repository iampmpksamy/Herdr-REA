import { TestBed } from '@angular/core/testing';
import { describe, expect, it } from 'vitest';
import { LeaseInfo } from '../core/wire';
import { LeaseBanner } from './lease-banner';

const MINE: LeaseInfo = { holder: { label: 'This browser', kind: 'remote', you: true }, epoch: 7, enforced: true };

async function render(inputs: Record<string, unknown>) {
  await TestBed.configureTestingModule({ imports: [LeaseBanner] }).compileComponents();
  const f = TestBed.createComponent(LeaseBanner);
  for (const [k, v] of Object.entries({ lease: MINE, mode: 'control', machine: 'Desk', ...inputs })) f.componentRef.setInput(k, v);
  f.detectChanges();
  await f.whenStable();
  return (f.nativeElement as HTMLElement).textContent!.replace(/\s+/g, ' ');
}

/** 'Local programs on <machine> can still type' (contract web_changes; review S16 F9). */
describe('LeaseBanner', () => {
  it('a controller on a wide screen (pane chip, no full bar) still sees the local-typing note for a desktop', async () => {
    const text = await render({ showMine: false, localTyping: true });
    expect(text).toContain('Local programs on Desk can still type');
    expect(text).not.toContain("You're in control");
  });

  it('the phone bar says it too, and has Release', async () => {
    const text = await render({ showMine: true, localTyping: true, phone: true });
    expect(text).toContain("You're in control");
    expect(text).toContain('Local programs on Desk can still type');
    expect(text).toContain('Release');
  });

  it('no note for the Hub container core (no desktop there), at any width', async () => {
    expect(await render({ showMine: true, localTyping: false })).not.toContain('Local programs');
    TestBed.resetTestingModule();
    expect(await render({ showMine: false, localTyping: false })).not.toContain('Local programs');
  });
});
