import { isDocId, isTerminalAddress } from './ids';

/**
 * A machine's `herdr-app` layout document, decoded tolerantly for display (the desktop owns the
 * shape: src/mirror.rs, src/layout.rs; the Hub validates it with rea-protocol herdr_app.rs).
 * Nothing here ever writes a document: edits go to the Hub as intents (`workspace/ops`).
 *
 * - A node type or block content this build does not know becomes an "Unsupported pane"
 *   placeholder, and the document counts as read-only (the Hub says the same: `editable:false`).
 * - Desktop-only content (a mod, a nested tab, an agent panel) shows as "Desktop pane: <name>".
 * - Ids are never trusted for anything but lookups; display strings go through displayText.
 * - Deeper than 64 levels, the rest is a placeholder (the Hub refuses such documents anyway).
 */
export interface NodeSize {
  weight?: number;
  px?: number;
}

export type PaneNode =
  | { kind: 'terminal'; id: string; address: string; size: NodeSize | null; title: string | null }
  | { kind: 'desktop'; id: string; label: string; size: NodeSize | null }
  | { kind: 'unsupported'; id: string; why: string; size: NodeSize | null }
  | { kind: 'split'; id: string; axis: 'row' | 'column' | 'stack'; children: PaneNode[]; active: string | null; size: NodeSize | null };

export interface DocTab {
  id: string;
  name: string;
  root: PaneNode;
  /** Floating blocks (layout.rs `floating`), shown apart from the tree. */
  floating: PaneNode[];
  /** Terminal addresses in this tab, in document order. */
  terminals: string[];
}

export interface DocSpace {
  id: string;
  name: string;
  folder: string;
  color: string | null;
  tabs: DocTab[];
}

export interface DecodedDoc {
  spaces: DocSpace[];
  /** False when anything was not understood (the web then edits nothing). */
  understood: boolean;
  problems: string[];
  /** Every terminal address placed in a pane or floating block. */
  terminals: Set<string>;
}

const MAX_DEPTH = 64;
const NODE_TYPES = new Set(['block', 'row', 'column', 'stack']);

function str(v: unknown): string {
  return typeof v === 'string' ? v : '';
}

function size(v: unknown): NodeSize | null {
  if (!v || typeof v !== 'object') return null;
  const o = v as Record<string, unknown>;
  if (typeof o['px'] === 'number' && isFinite(o['px']) && o['px'] >= 0) return { px: o['px'] };
  if (typeof o['weight'] === 'number' && isFinite(o['weight']) && o['weight'] >= 0) return { weight: o['weight'] };
  return null;
}

class Decoder {
  problems: string[] = [];
  terminals = new Set<string>();
  seen = new Set<string>();

  fail(path: string, why: string) {
    if (this.problems.length < 20) this.problems.push(`${path}: ${why}`);
  }

  id(v: unknown, path: string): string {
    const id = str(v);
    if (!isDocId(id)) {
      this.fail(path, 'an id outside ^[A-Za-z0-9_.:-]{1,80}$');
      return '';
    }
    return id;
  }

  content(c: unknown, id: string, sz: NodeSize | null, title: string | null, path: string): PaneNode {
    if (!c || typeof c !== 'object' || Array.isArray(c)) {
      this.fail(path, 'unknown block content');
      return { kind: 'unsupported', id, why: 'Unknown pane content', size: sz };
    }
    const o = c as Record<string, unknown>;
    const keys = Object.keys(o);
    if ('terminal' in o && keys.length === 1) {
      const a = str(o['terminal']);
      if (!isTerminalAddress(a)) {
        this.fail(path, 'a terminal address that is not canonical');
        return { kind: 'unsupported', id, why: 'Terminal with an unknown address', size: sz };
      }
      this.terminals.add(a);
      return { kind: 'terminal', id, address: a, size: sz, title };
    }
    if ('mod' in o && keys.every((k) => k === 'mod' || k === 'props')) return { kind: 'desktop', id, label: str(o['mod']) || 'mod', size: sz };
    if (('tab' in o || 'context' in o) && keys.every((k) => k === 'tab' || k === 'context' || k === 'pane'))
      return { kind: 'desktop', id, label: 'tab view', size: sz };
    if ('agent' in o && keys.length === 1) return { kind: 'desktop', id, label: `agent ${str(o['agent'])}`.trim(), size: sz };
    this.fail(path, 'unknown block content');
    return { kind: 'unsupported', id, why: 'Unknown pane content', size: sz };
  }

  floats(o: Record<string, unknown>, path: string, floating: PaneNode[]) {
    if (!Array.isArray(o['floating'])) return;
    o['floating'].forEach((f, i) => {
      const fo = (f ?? {}) as Record<string, unknown>;
      if (fo['hidden'] === true) return;
      floating.push(this.content(fo['content'], this.id(fo['id'], `${path}/floating/${i}`), null, null, `${path}/floating/${i}`));
    });
  }

  /** A tab's root. The desktop reads a tab without one as an empty tab and writes it back as
   *  `{id:'', type:'row', children:[]}` (mirror.rs `empty_root`); the Hub accepts both as an
   *  empty, editable tab (rea-protocol herdr_app.rs), and so does this decoder. */
  root(r: unknown, path: string, floating: PaneNode[]): PaneNode {
    const empty: PaneNode = { kind: 'split', id: '', axis: 'row', children: [], active: null, size: null };
    if (r === undefined) return empty;
    const o = r as Record<string, unknown>;
    if (o && typeof o === 'object' && !Array.isArray(o) && o['id'] === '' && o['type'] === 'row' && Array.isArray(o['children']) && o['children'].length === 0) {
      this.floats(o, path, floating);
      return empty;
    }
    return this.node(r, path, 1, floating);
  }

  node(n: unknown, path: string, depth: number, floating: PaneNode[]): PaneNode {
    if (depth > MAX_DEPTH) {
      this.fail(path, 'nested too deep');
      return { kind: 'unsupported', id: '', why: 'Nested too deep', size: null };
    }
    if (!n || typeof n !== 'object' || Array.isArray(n)) {
      this.fail(path, 'a node is not an object');
      return { kind: 'unsupported', id: '', why: 'Not a pane', size: null };
    }
    const o = n as Record<string, unknown>;
    const type = str(o['type']);
    const id = this.id(o['id'], path);
    if (id && this.seen.has(id)) this.fail(path, `duplicate id ${id}`);
    this.seen.add(id);
    const sz = size(o['size']);
    if ('hidden' in o && typeof o['hidden'] !== 'boolean') this.fail(path, 'hidden is not true or false');
    this.floats(o, path, floating);
    if (!NODE_TYPES.has(type)) {
      this.fail(path, `unknown node type ${JSON.stringify(type).slice(0, 40)}`);
      return { kind: 'unsupported', id, why: 'Unsupported pane', size: sz };
    }
    const title = typeof o['title'] === 'string' ? o['title'] : null;
    if (type === 'block') return this.content(o['content'], id, sz, title, `${path}/content`);
    if (!Array.isArray(o['children'])) {
      this.fail(path, 'a container without children');
      return { kind: 'unsupported', id, why: 'Unsupported pane', size: sz };
    }
    const children = o['children']
      .map((c, i) => this.node(c, `${path}/children/${i}`, depth + 1, floating))
      // Hidden nodes are not shown (the desktop hides them too).
      .filter((_, i) => (o['children'] as any[])[i]?.hidden !== true);
    return { kind: 'split', id, axis: type as 'row' | 'column' | 'stack', children, active: typeof o['active'] === 'string' ? o['active'] : null, size: sz };
  }
}

/** JSON container nesting, counted without recursion (the Hub's limit is 64: herdr_app.rs). */
export function jsonDepth(value: unknown, stopAt = MAX_DEPTH + 1): number {
  let max = 0;
  const stack: [unknown, number][] = [[value, 1]];
  while (stack.length) {
    const [v, depth] = stack.pop()!;
    if (!v || typeof v !== 'object') continue;
    if (depth > max) max = depth;
    if (max >= stopAt) return max;
    for (const c of Array.isArray(v) ? v : Object.values(v)) if (c && typeof c === 'object') stack.push([c, depth + 1]);
  }
  return max;
}

/** Decodes a `herdr-app` value (null: never written, no spaces). Never throws. */
export function decodeDoc(value: unknown): DecodedDoc {
  const d = new Decoder();
  if (jsonDepth(value) > MAX_DEPTH) d.fail('', 'nested too deep (more than 64 levels)');
  const spaces: DocSpace[] = [];
  if (value !== null && value !== undefined) {
    if (typeof value !== 'object' || Array.isArray(value)) d.fail('', 'the document is not an object');
    else {
      const raw = (value as Record<string, unknown>)['spaces'];
      if (raw !== undefined && !Array.isArray(raw)) d.fail('/spaces', 'spaces is not an array');
      (Array.isArray(raw) ? raw : []).forEach((s, si) => {
        if (!s || typeof s !== 'object') return d.fail(`/spaces/${si}`, 'a space is not an object');
        const so = s as Record<string, unknown>;
        const id = d.id(so['id'], `/spaces/${si}`);
        const tabs: DocTab[] = [];
        (Array.isArray(so['tabs']) ? so['tabs'] : []).forEach((t, ti) => {
          const path = `/spaces/${si}/tabs/${ti}`;
          if (!t || typeof t !== 'object') return d.fail(path, 'a tab is not an object');
          const to = t as Record<string, unknown>;
          const before = new Set(d.terminals);
          const floating: PaneNode[] = [];
          const root = d.root(to['root'], `${path}/root`, floating);
          const terminals = [...d.terminals].filter((a) => !before.has(a));
          tabs.push({ id: d.id(to['id'], path), name: str(to['name']), root, floating, terminals });
        });
        spaces.push({ id, name: str(so['name']), folder: str(so['folder']), color: typeof so['color'] === 'string' ? so['color'] : null, tabs });
      });
    }
  }
  return { spaces, understood: d.problems.length === 0, problems: d.problems, terminals: d.terminals };
}

/** The pane that holds `address` in a tab (tree or floating). */
export function findPane(root: PaneNode, address: string): PaneNode | null {
  if (root.kind === 'terminal') return root.address === address ? root : null;
  if (root.kind === 'split') {
    for (const c of root.children) {
      const f = findPane(c, address);
      if (f) return f;
    }
  }
  return null;
}

/** Leaves in document order (for focus moves and "the first terminal"). */
export function leaves(root: PaneNode): PaneNode[] {
  if (root.kind !== 'split') return [root];
  return root.children.flatMap(leaves);
}

/** Every terminal address under a node. */
export function terminalsUnder(root: PaneNode): string[] {
  return leaves(root).flatMap((l) => (l.kind === 'terminal' ? [l.address] : []));
}
