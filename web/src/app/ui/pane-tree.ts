import { ChangeDetectionStrategy, Component, TemplateRef, computed, input, linkedSignal } from '@angular/core';
import { NgTemplateOutlet } from '@angular/common';
import { NodeSize, PaneNode } from '../core/workspace-doc';

/** A child's flex in a row or column: weights share the space (missing = 1, as layout.rs),
 *  px sizes are fixed. */
export function flexOf(size: NodeSize | null | undefined): string {
  if (size && typeof size.px === 'number') return `0 0 ${Math.round(size.px)}px`;
  const w = size && typeof size.weight === 'number' ? size.weight : 1;
  return `${+w.toFixed(4)} 1 0px`;
}

/** The shown layout of a node (for the golden tests): what pane-tree renders. */
export interface PaneBox {
  id: string;
  kind: PaneNode['kind'];
  flex: string;
  axis?: 'row' | 'column' | 'stack';
  children?: PaneBox[];
  address?: string;
  label?: string;
}

export function paneLayout(node: PaneNode): PaneBox {
  const flex = flexOf(node.size);
  switch (node.kind) {
    case 'split': {
      // A stack shows one child: the active one, else the first.
      const kids = node.axis === 'stack' ? [node.children.find((c) => c.id === node.active) ?? node.children[0]].filter(Boolean) : node.children;
      return { id: node.id, kind: 'split', flex, axis: node.axis, children: kids.map(paneLayout) };
    }
    case 'terminal':
      return { id: node.id, kind: 'terminal', flex, address: node.address };
    case 'desktop':
      return { id: node.id, kind: 'desktop', flex, label: `Desktop pane: ${node.label}` };
    default:
      return { id: node.id, kind: 'unsupported', flex, label: 'Unsupported pane' };
  }
}

/**
 * A tab's pane tree (contract web_changes ui/pane-tree.ts): row, column and stack with the
 * document's weights and px sizes. Leaves are drawn by the page's template (a terminal, or a
 * placeholder for desktop-only and unsupported panes). Which stack child is shown is local to
 * this browser.
 */
@Component({
  selector: 'rea-pane-tree',
  imports: [NgTemplateOutlet],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styles: [
    `
      :host { display: flex; min-width: 0; min-height: 0; flex: 1 1 auto; }
      .split { display: flex; flex: 1 1 auto; min-width: 0; min-height: 0; gap: 8px; }
      .split { align-items: stretch; }
      .split.across { flex-direction: row; }
      .split.down, .split.stacked { flex-direction: column; }
      .cell { display: flex; min-width: 0; min-height: 0; }
      .stack-head { display: flex; gap: 4px; flex: 0 0 auto; flex-wrap: wrap; }
      .stack-head button { height: 28px; padding: 0 10px; border-radius: 7px; border: 1px solid transparent; background: none; color: var(--nav); font-size: 12.5px; }
      .stack-head button.on { background: var(--tab); border-color: var(--line2); color: var(--text); }
      @media (max-width: 760px) { .split.across { flex-direction: column; } }
      @media (max-width: 760px), (pointer: coarse) { .stack-head button { min-height: 44px; } }
    `,
  ],
  template: `
    @let n = node();
    @if (n.kind === 'split') {
      <!-- Not .row/.column: the global .row helper would centre the panes. -->
      <div class="split" [class.across]="n.axis === 'row'" [class.down]="n.axis === 'column'" [class.stacked]="n.axis === 'stack'" [attr.data-axis]="n.axis">
        @if (n.axis === 'stack' && n.children.length > 1) {
          <div class="stack-head" role="tablist" aria-label="Stacked panes">
            @for (c of n.children; track c.id; let i = $index) {
              <button type="button" role="tab" [class.on]="shown()?.id === c.id" [attr.aria-selected]="shown()?.id === c.id" (click)="active.set(c.id)">Pane {{ i + 1 }}</button>
            }
          </div>
        }
        @for (c of kids(); track c.id) {
          <div class="cell" [style.flex]="n.axis === 'stack' ? '1 1 0px' : flex(c)">
            <rea-pane-tree [node]="c" [leaf]="leaf()" />
          </div>
        }
      </div>
    } @else {
      <ng-container *ngTemplateOutlet="leaf(); context: { $implicit: n }" />
    }
  `,
})
export class PaneTree {
  readonly node = input.required<PaneNode>();
  readonly leaf = input.required<TemplateRef<{ $implicit: PaneNode }>>();
  protected active = linkedSignal(() => {
    const n = this.node();
    return n.kind === 'split' ? n.active : null;
  });
  protected shown = computed(() => {
    const n = this.node();
    if (n.kind !== 'split' || n.axis !== 'stack') return null;
    return n.children.find((c) => c.id === this.active()) ?? n.children[0] ?? null;
  });
  protected kids = computed(() => {
    const n = this.node();
    if (n.kind !== 'split') return [];
    if (n.axis === 'stack') return this.shown() ? [this.shown()!] : [];
    return n.children;
  });
  protected flex = (c: PaneNode) => flexOf(c.size);
}
