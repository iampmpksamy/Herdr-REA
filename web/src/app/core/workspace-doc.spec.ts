import { describe, expect, it } from 'vitest';
import basic from '../../../../protocol/rea-protocol/fixtures/herdr-app/desktop-basic.json';
import split from '../../../../protocol/rea-protocol/fixtures/herdr-app/desktop-split.json';
import empty from '../../../../protocol/rea-protocol/fixtures/herdr-app/empty.json';
import looks from '../../../../protocol/rea-protocol/fixtures/herdr-app/looks.json';
import unknownFields from '../../../../protocol/rea-protocol/fixtures/herdr-app/unknown-fields.json';
import badId from '../../../../protocol/rea-protocol/fixtures/malicious/herdr-app-bad-id.json';
import boolNull from '../../../../protocol/rea-protocol/fixtures/malicious/herdr-app-bool-null.json';
import depth30 from '../../../../protocol/rea-protocol/fixtures/malicious/herdr-app-node-depth-30.json';
import dup from '../../../../protocol/rea-protocol/fixtures/malicious/herdr-app-duplicate-ids.json';
import lookalike from '../../../../protocol/rea-protocol/fixtures/malicious/herdr-app-lookalike-content.json';
import notObject from '../../../../protocol/rea-protocol/fixtures/malicious/herdr-app-not-an-object.json';
import oneHop from '../../../../protocol/rea-protocol/fixtures/malicious/herdr-app-one-hop-terminal.json';
import unknownContent from '../../../../protocol/rea-protocol/fixtures/malicious/herdr-app-unknown-content.json';
import unknownType from '../../../../protocol/rea-protocol/fixtures/malicious/herdr-app-unknown-node-type.json';
import { decodeDoc, leaves, terminalsUnder } from './workspace-doc';
import { spaceName, tabName, tileColor } from './workspace-store';

/** Decodes against the rea-protocol fixtures (contract web_changes TESTS: workspace-store). */
describe('decodeDoc (herdr-app, tolerant)', () => {
  it('desktop-basic: one space, one tab, one terminal, by document ids', () => {
    const d = decodeDoc(basic);
    expect(d.understood).toBe(true);
    expect(d.spaces.map((s) => s.id)).toEqual(['sp1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a1a']);
    expect(d.spaces[0].tabs[0].terminals).toEqual(['t1']);
    expect([...d.terminals]).toEqual(['t1']);
  });

  it('desktop-split: rows, columns, weights, a desktop-only mod pane, and two spaces apart', () => {
    const d = decodeDoc(split);
    expect(d.understood).toBe(true);
    expect(d.spaces.length).toBe(2);
    const [server, notes] = d.spaces[0].tabs;
    expect(server.terminals).toEqual(['t1', 't2', 't3']);
    expect(server.root.kind).toBe('split');
    expect(notes.root.kind === 'split' && notes.root.children[0]).toMatchObject({ kind: 'desktop', label: 'viewer' });
    // A space without a name shows its folder or a number, never merged with another by text.
    expect(spaceName(d.spaces[1], 1)).toBe('user');
    expect(spaceName({ ...d.spaces[1], folder: '' }, 1)).toBe('Space 2');
    expect(tabName(d.spaces[1].tabs[0], 0)).toBe('Tab 1');
  });

  it('looks: px sizes, a stack, an agent pane and a floating mod block', () => {
    const d = decodeDoc(looks);
    expect(d.understood).toBe(true);
    const tab = d.spaces[0].tabs[0];
    expect(tab.floating).toEqual([{ kind: 'desktop', id: 'fl1', label: 'team', size: null }]);
    const ls = leaves(tab.root);
    expect(ls[0]).toMatchObject({ kind: 'terminal', address: 't9', size: { px: 320 }, title: 'build' });
    expect(terminalsUnder(tab.root)).toEqual(['t9', 't10']);
    expect(ls.find((l) => l.kind === 'desktop')).toMatchObject({ label: 'agent focused' });
    // Space names are display text (emoji and accents kept).
    expect(spaceName(d.spaces[0], 0)).toBe('looks éè 😀');
  });

  it('unknown fields are tolerated (forward compatible)', () => {
    const d = decodeDoc(unknownFields);
    expect(d.understood).toBe(true);
    expect(tileColor(d.spaces[0].id, d.spaces[0].color)).toBe('#13a89e');
  });

  it('empty and never written', () => {
    expect(decodeDoc(empty).spaces).toEqual([]);
    expect(decodeDoc(null)).toMatchObject({ spaces: [], understood: true });
  });

  it("a tab without a root, and the desktop's empty root, are empty tabs (editable, as on the Hub; review S8)", () => {
    const doc = (tab: Record<string, unknown>) => ({ spaces: [{ id: 'sp1', name: 'a', folder: '', tabs: [tab] }] });
    for (const tab of [{ id: 'tb1', name: 'x' }, { id: 'tb1', name: '', root: { id: '', type: 'row', children: [] } }]) {
      const d = decodeDoc(doc(tab));
      expect(d.understood).toBe(true);
      expect(d.problems).toEqual([]);
      expect(d.spaces[0].tabs[0]).toMatchObject({ id: 'tb1', terminals: [], floating: [], root: { kind: 'split', children: [] } });
    }
    // An empty root's floating blocks are read like any node's.
    const f = decodeDoc(doc({ id: 'tb1', name: '', root: { id: '', type: 'row', children: [], floating: [{ id: 'f1', content: { terminal: 't3' } }] } }));
    expect(f.understood).toBe(true);
    expect(f.spaces[0].tabs[0].floating[0]).toMatchObject({ kind: 'terminal', address: 't3' });
    // A root with an empty id that is not the desktop's empty root is still refused.
    expect(decodeDoc(doc({ id: 'tb1', name: '', root: { id: '', type: 'column', children: [] } })).understood).toBe(false);
  });

  it.each([
    ['unknown content', unknownContent, 'Unknown pane content'],
    ['unknown node type', unknownType, 'Unsupported pane'],
    ['look-alike terminal content', lookalike, 'Unknown pane content'],
    ['one-hop terminal address', oneHop, 'Terminal with an unknown address'],
  ])('%s becomes an Unsupported placeholder and the document is read-only', (_n, fx, why) => {
    const d = decodeDoc(fx);
    expect(d.understood).toBe(false);
    const l = leaves(d.spaces[0].tabs[0].root)[0];
    expect(l).toMatchObject({ kind: 'unsupported', why });
    // Nothing unsupported is ever treated as a terminal.
    expect(d.terminals.size).toBe(0);
  });

  it('bad ids, duplicate ids, a non-boolean hidden and a non-object are refused for editing', () => {
    for (const fx of [badId, dup, boolNull, notObject]) {
      const d = decodeDoc(fx);
      expect(d.understood).toBe(false);
      expect(d.problems.length).toBeGreaterThan(0);
    }
  });

  it('documents nested deeper than 64 levels never recurse past the limit, never throw and are read-only', () => {
    // fixtures/malicious/herdr-app-deep-10000.json, built here: TypeScript cannot import JSON
    // nested 10000 levels deep (its parser recurses), which is the point of the fixture.
    let x: unknown = [];
    for (let i = 0; i < 9999; i++) x = [x];
    const deep = { spaces: [{ id: 's', tabs: [], x }] };
    for (const fx of [deep, depth30]) {
      const d = decodeDoc(fx);
      expect(d.understood).toBe(false);
      expect(d.problems.some((p) => p.includes('nested too deep'))).toBe(true);
    }
  });
});
