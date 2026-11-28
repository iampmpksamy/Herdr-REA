import { describe, expect, it } from 'vitest';
import split from '../../../../protocol/rea-protocol/fixtures/herdr-app/desktop-split.json';
import looks from '../../../../protocol/rea-protocol/fixtures/herdr-app/looks.json';
import unknownType from '../../../../protocol/rea-protocol/fixtures/malicious/herdr-app-unknown-node-type.json';
import { decodeDoc } from '../core/workspace-doc';
import { flexOf, paneLayout } from './pane-tree';

/** Golden documents (contract web_changes TESTS: pane-tree): what the web draws for a layout. */
describe('pane-tree layout', () => {
  it('weights share the space (missing = 1, as layout.rs); px sizes are fixed', () => {
    expect(flexOf(null)).toBe('1 1 0px');
    expect(flexOf({ weight: 0.5 })).toBe('0.5 1 0px');
    expect(flexOf({ weight: 1 / 3 })).toBe('0.3333 1 0px');
    expect(flexOf({ px: 320.4 })).toBe('0 0 320px');
  });

  it('desktop-split, tab "server": a row of a pane and a column of two', () => {
    const d = decodeDoc(split);
    expect(paneLayout(d.spaces[0].tabs[0].root)).toEqual({
      id: 'tb3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c3c',
      kind: 'split',
      flex: '1 1 0px',
      axis: 'row',
      children: [
        { id: 'p6f6f6f6f6f6f6f6f6f6f6f6f6f6f6f6f', kind: 'terminal', flex: '0.5 1 0px', address: 't1' },
        {
          id: 'sa3a3a3a3a3a3a3a3a3a3a3a3a3a3a3a3',
          kind: 'split',
          flex: '0.5 1 0px',
          axis: 'column',
          children: [
            { id: 'p70707070707070707070707070707070', kind: 'terminal', flex: '1 1 0px', address: 't2' },
            { id: 'p81818181818181818181818181818181', kind: 'terminal', flex: '1 1 0px', address: 't3' },
          ],
        },
      ],
    });
  });

  it('desktop-split, tab "notes": a desktop-only mod shows as "Desktop pane: viewer"', () => {
    const d = decodeDoc(split);
    expect(paneLayout(d.spaces[0].tabs[1].root).children).toEqual([{ id: 'p92929292929292929292929292929292', kind: 'desktop', flex: '1 1 0px', label: 'Desktop pane: viewer' }]);
  });

  it('looks: a 320 px pane beside a stack that shows only its active child', () => {
    const d = decodeDoc(looks);
    const box = paneLayout(d.spaces[0].tabs[0].root);
    expect(box.children?.[0]).toEqual({ id: 'p6f6f6f6f6f6f6f6f6f6f6f6f6f6f6f6f', kind: 'terminal', flex: '0 0 320px', address: 't9' });
    expect(box.children?.[1]).toMatchObject({ kind: 'split', axis: 'stack', children: [{ kind: 'terminal', address: 't10' }] });
  });

  it('an unknown node type is drawn as "Unsupported pane", never as a terminal', () => {
    const d = decodeDoc(unknownType);
    expect(paneLayout(d.spaces[0].tabs[0].root).children).toEqual([{ id: 'p6f6f6f6f6f6f6f6f6f6f6f6f6f6f6f6f', kind: 'unsupported', flex: '1 1 0px', label: 'Unsupported pane' }]);
  });
});
