import { AfterViewInit, ChangeDetectionStrategy, Component, ElementRef, OnDestroy, effect, inject, input, output, signal, viewChild } from '@angular/core';
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { SearchAddon } from '@xterm/addon-search';
import { Unicode11Addon } from '@xterm/addon-unicode11';
import { DisplayTextPipe } from '../core/display';
import { clientId } from '../core/ids';
import { SyncService } from '../core/sync';
import { State, TerminalSocket } from '../core/terminal-socket';
import { Fit, LeaseInfo, StreamMode } from '../core/wire';

/** The desktop's graphite palette (src/settings.rs GRAPHITE). */
const GRAPHITE = ['#45484f', '#dc8c95', '#a6bd91', '#d8be87', '#96b2d7', '#b5a2ce', '#8cbdc3', '#d2d4d9',
  '#818793', '#f0a5ad', '#bad5a2', '#ead2a1', '#b0cbef', '#cbb7e6', '#a4d5db', '#f0f0f2'];
const NAMES = ['black', 'red', 'green', 'yellow', 'blue', 'magenta', 'cyan', 'white'] as const;

function theme() {
  const t: Record<string, string> = { background: '#121316', foreground: '#d4d6db', cursor: '#d4d6db', selectionBackground: '#394454' };
  NAMES.forEach((n, i) => {
    t[n] = GRAPHITE[i];
    t['bright' + n[0].toUpperCase() + n.slice(1)] = GRAPHITE[i + 8];
  });
  return t;
}

/** Keys of the touch key bar, as the bytes a terminal sends. */
const KEYS: Record<string, string> = {
  Esc: '\x1b', Tab: '\t', '↑': '\x1b[A', '↓': '\x1b[B', '←': '\x1b[D', '→': '\x1b[C',
};
const KEY_LABELS: Record<string, string> = { '↑': 'Up', '↓': 'Down', '←': 'Left', '→': 'Right' };

/**
 * One live terminal (rea-terminal.v2). Controllers with fit=reflow size the PTY to this pane;
 * observers (and fit=keep, the phone default) render at the PTY's own size from `size` messages
 * and are scaled down to fit. Typing goes out only while this stream controls; otherwise it is
 * dropped with a notice, never queued.
 */
@Component({
  selector: 'rea-terminal',
  imports: [DisplayTextPipe],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styleUrl: './terminal-view.css',
  templateUrl: './terminal-view.html',
})
export class TerminalView implements AfterViewInit, OnDestroy {
  readonly coreId = input.required<string>();
  readonly address = input.required<string>();
  readonly focused = input(false);
  /** Phones: fit=keep by default, and the key bar. */
  readonly phone = input(false);
  readonly touch = input(false);
  readonly closed = output<void>();
  readonly titleChange = output<string>();
  readonly modeChange = output<{ mode: StreamMode; lease: LeaseInfo | null }>();
  readonly splitRequest = output<void>();
  readonly focusRequest = output<void>();

  private sync = inject(SyncService);
  private host = viewChild.required<ElementRef<HTMLDivElement>>('host');
  private box = viewChild.required<ElementRef<HTMLDivElement>>('box');
  readonly state = signal<State>('connecting');
  readonly detail = signal('');
  readonly mode = signal<StreamMode | null>(null);
  readonly lease = signal<LeaseInfo | null>(null);
  readonly fit = signal<Fit>('reflow');
  readonly notice = signal('');
  readonly pty = signal<{ cols: number; rows: number } | null>(null);
  protected readonly searching = signal(false);
  protected readonly ctrl = signal(false);
  protected readonly alt = signal(false);
  protected readonly pendingLink = signal<string | null>(null);
  protected readonly scale = signal(1);
  protected readonly keys = Object.keys(KEYS);
  protected readonly keyLabels = KEY_LABELS;
  private term?: Terminal;
  private fitter = new FitAddon();
  private search = new SearchAddon();
  private socket?: TerminalSocket;
  private observer?: ResizeObserver;
  private noticeTimer?: ReturnType<typeof setTimeout>;
  /** After a resumed attach the core paints at the PTY's own size: render that paint at that
   *  size first, then fit the pane (the PTY reflows and the program repaints). */
  private holdFit = false;
  private holdTimer?: ReturnType<typeof setTimeout>;

  constructor() {
    effect(() => {
      if (this.focused()) this.term?.focus();
    });
  }

  ngAfterViewInit() {
    const term = new Terminal({
      fontFamily: '"JetBrains Mono", ui-monospace, monospace',
      fontSize: this.phone() ? 12.5 : 13.5,
      theme: theme(),
      scrollback: 10000,
      allowProposedApi: true,
      // OSC 8 links open only after a confirm that shows the whole address (TM-16).
      linkHandler: { activate: (_e, uri) => this.pendingLink.set(uri), allowNonHttpProtocols: false },
      macOptionIsMeta: true,
    });
    term.loadAddon(this.fitter);
    term.loadAddon(this.search);
    term.loadAddon(new Unicode11Addon());
    term.unicode.activeVersion = '11';
    term.open(this.host().nativeElement);
    this.term = term;
    this.fit.set(this.phone() ? 'keep' : 'reflow');
    this.layout();
    this.socket = new TerminalSocket(
      {
        coreId: this.coreId(),
        address: this.address(),
        clientId: clientId(),
        fit: this.fit(),
        size: (resumed) => (resumed ? (this.ptySize() ?? this.proposed()) : this.proposed()),
        heldEpoch: () => {
          const ref = `${this.coreId()}/${this.address()}`;
          const l = this.sync.leases()[ref] ?? this.sync.terminalByRef().get(ref)?.lease;
          return l?.holder?.you && typeof l.epoch === 'number' ? l.epoch : null;
        },
      },
      {
        data: (b) => term.write(b),
        state: (s, d) => {
          this.state.set(s);
          this.detail.set(d ?? '');
          if (s === 'open') this.layout();
        },
        mode: (m, lease, reason) => {
          this.mode.set(m);
          this.lease.set(lease);
          this.modeChange.emit({ mode: m, lease });
          if (m === 'observe' && (reason === 'taken' || reason === 'local_take')) this.flash(`Watching: ${lease?.holder?.label ?? 'another device'} took control.`);
          if (m === 'control') this.flash('');
          this.layout();
        },
        size: (cols, rows) => {
          this.pty.set({ cols, rows });
          this.layout();
        },
        hello: (t, resumed) => {
          if (!resumed || !this.term) return;
          this.holdFit = true;
          if (t.cols >= 2 && t.rows >= 1) this.term.resize(t.cols, t.rows);
          clearTimeout(this.holdTimer);
          this.holdTimer = setTimeout(() => {
            this.holdFit = false;
            this.layout();
            if (this.term && this.followsPane()) this.socket?.activate(this.term.cols, this.term.rows);
          }, 400);
        },
        error: (_c, msg) => this.flash(msg),
      },
    );
    term.onData((d) => this.send(d));
    term.onBinary((d) => this.send(Uint8Array.from(d, (c) => c.charCodeAt(0))));
    term.onResize(({ cols, rows }) => {
      if (this.followsPane()) this.socket?.resize(cols, rows);
    });
    term.onTitleChange((t) => this.titleChange.emit(t));
    this.observer = new ResizeObserver(() => this.layout());
    this.observer.observe(this.box().nativeElement);
    if (this.focused()) term.focus();
  }

  /** The PTY follows this pane: control with fit=reflow. */
  private followsPane(): boolean {
    return this.mode() === 'control' && this.fit() === 'reflow';
  }

  /** The PTY's size as last known (a `size` message, else the synced terminal row). */
  private ptySize(): { cols: number; rows: number } | null {
    const p = this.pty();
    if (p) return p;
    const t = this.sync.terminalByRef().get(`${this.coreId()}/${this.address()}`);
    return t && t.cols >= 10 && t.rows >= 4 ? { cols: t.cols, rows: t.rows } : null;
  }

  /** The size this pane would hold (the attach request, and fit=reflow). */
  private proposed(): { cols: number; rows: number } {
    const d = this.fitter.proposeDimensions();
    return { cols: d?.cols && isFinite(d.cols) ? d.cols : 100, rows: d?.rows && isFinite(d.rows) ? d.rows : 30 };
  }

  /** Reflow to the pane, or render at the PTY's size scaled to fit. */
  private layout() {
    const term = this.term;
    if (!term) return;
    const pty = this.pty();
    if (this.holdFit) return;
    if (this.followsPane() || !pty) {
      this.scale.set(1);
      // Hidden or not laid out yet (a kept tab, a closed panel): no size to take.
      const d = this.fitter.proposeDimensions();
      if (!d || !isFinite(d.cols) || !isFinite(d.rows) || d.cols < 10 || d.rows < 4) return;
      try {
        this.fitter.fit();
      } catch {}
      return;
    }
    if (term.cols !== pty.cols || term.rows !== pty.rows) term.resize(pty.cols, pty.rows);
    const el = term.element;
    const host = this.host().nativeElement;
    if (!el) return;
    requestAnimationFrame(() => {
      // The terminal sits inside the host's padding: scale it to the content box, so the last
      // column and row stay visible (review S16 F8).
      const cs = getComputedStyle(host);
      const aw = host.clientWidth - (parseFloat(cs.paddingLeft) || 0) - (parseFloat(cs.paddingRight) || 0);
      const ah = host.clientHeight - (parseFloat(cs.paddingTop) || 0) - (parseFloat(cs.paddingBottom) || 0);
      // Hidden or not laid out (a kept tab): keep the last scale; never a zero or negative one.
      if (aw < 30 || ah < 10) return;
      const w = el.scrollWidth || 1;
      const h = el.scrollHeight || 1;
      this.scale.set(Math.max(0.2, Math.min(1, aw / w, ah / h)));
    });
  }

  private flash(text: string) {
    clearTimeout(this.noticeTimer);
    this.notice.set(text);
    if (text) this.noticeTimer = setTimeout(() => this.notice.set(''), 6000);
  }

  /** Typing goes out only when connected and in control; it is never queued for later. */
  private send(data: string | Uint8Array) {
    if (typeof data === 'string' && (this.ctrl() || this.alt())) {
      let d = data;
      if (this.ctrl() && d.length === 1) {
        const c = d.toUpperCase().charCodeAt(0);
        if (c >= 64 && c <= 95) d = String.fromCharCode(c - 64);
      }
      if (this.alt()) d = '\x1b' + d;
      this.ctrl.set(false);
      this.alt.set(false);
      data = d;
    }
    if (this.socket?.input(data)) return;
    if (this.state() !== 'open') this.flash('Not sent: not connected. Type it again once the terminal is back.');
    else this.flash('Not sent: you are watching. Take control to type.');
  }

  protected key(name: string) {
    this.send(KEYS[name]);
    this.term?.focus();
  }

  /** Paste only on the person's action, through bracketed paste when the program asked for it. */
  protected async paste() {
    try {
      const text = await navigator.clipboard.readText();
      if (text) this.term?.paste(text);
    } catch {
      this.flash('The browser did not allow reading the clipboard: use Ctrl+Shift+V or the keyboard.');
    }
    this.term?.focus();
  }

  protected find(text: string, back = false) {
    if (!text) return;
    if (back) this.search.findPrevious(text);
    else this.search.findNext(text);
  }

  protected openLink(uri: string) {
    this.pendingLink.set(null);
    try {
      const u = new URL(uri);
      if (u.protocol === 'https:' || u.protocol === 'http:') window.open(u.href, '_blank', 'noopener,noreferrer');
    } catch {}
  }

  /** Takes control in place over this stream (no reconnect). */
  take() {
    if (!this.socket?.take()) this.flash('Not connected: try again once the terminal is back.');
  }

  release() {
    this.socket?.release();
  }

  setFit(fit: Fit) {
    this.fit.set(fit);
    this.socket?.setFit(fit);
    this.layout();
    if (fit === 'reflow' && this.term) this.socket?.resize(this.term.cols, this.term.rows);
  }

  focus() {
    this.term?.focus();
  }

  toggleSearch() {
    this.searching.update((v) => !v);
  }

  ngOnDestroy() {
    clearTimeout(this.noticeTimer);
    clearTimeout(this.holdTimer);
    this.observer?.disconnect();
    // Detach only: the program keeps running in herdr-core.
    this.socket?.close();
    this.term?.dispose();
  }
}
