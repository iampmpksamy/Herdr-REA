import { Component, ElementRef, OnDestroy, AfterViewInit, input, signal, viewChild, output } from '@angular/core';
import { Terminal } from '@xterm/xterm';
import { FitAddon } from '@xterm/addon-fit';
import { SearchAddon } from '@xterm/addon-search';
import { Unicode11Addon } from '@xterm/addon-unicode11';
import { Mode, State, TerminalSocket } from '../core/terminal-socket';

/** The desktop's graphite palette (src/settings.rs GRAPHITE). */
const GRAPHITE = ['#45484f', '#dc8c95', '#a6bd91', '#d8be87', '#96b2d7', '#b5a2ce', '#8cbdc3', '#d2d4d9',
  '#818793', '#f0a5ad', '#bad5a2', '#ead2a1', '#b0cbef', '#cbb7e6', '#a4d5db', '#f0f0f2'];
const NAMES = ['black', 'red', 'green', 'yellow', 'blue', 'magenta', 'cyan', 'white'] as const;

function theme() {
  const t: Record<string, string> = { background: '#17191d', foreground: '#d2d4d9', cursor: '#d2d4d9', selectionBackground: '#394454' };
  NAMES.forEach((n, i) => {
    t[n] = GRAPHITE[i];
    t['bright' + n[0].toUpperCase() + n.slice(1)] = GRAPHITE[i + 8];
  });
  return t;
}

/** Keys of the touch toolbar, as the bytes a terminal sends. */
const KEYS: Record<string, string> = {
  Esc: '\x1b', Tab: '\t', '↑': '\x1b[A', '↓': '\x1b[B', '←': '\x1b[D', '→': '\x1b[C',
  Home: '\x1b[H', End: '\x1b[F', PgUp: '\x1b[5~', PgDn: '\x1b[6~',
};

@Component({
  selector: 'rea-terminal',
  templateUrl: './terminal-view.html',
  styleUrl: './terminal-view.css',
})
export class TerminalView implements AfterViewInit, OnDestroy {
  readonly address = input.required<string>();
  readonly focused = input(false);
  readonly closed = output<void>();
  private host = viewChild.required<ElementRef<HTMLDivElement>>('host');
  protected readonly state = signal<State>('connecting');
  protected readonly detail = signal('');
  protected readonly mode = signal<Mode>('control');
  protected readonly notice = signal('');
  protected readonly searching = signal(false);
  protected readonly ctrl = signal(false);
  protected readonly alt = signal(false);
  protected readonly keys = Object.keys(KEYS);
  private term?: Terminal;
  private fit = new FitAddon();
  private search = new SearchAddon();
  private socket?: TerminalSocket;
  private observer?: ResizeObserver;

  ngAfterViewInit() {
    const term = new Terminal({
      fontFamily: '"JetBrains Mono", ui-monospace, monospace',
      fontSize: 14,
      theme: theme(),
      scrollback: 10000,
      allowProposedApi: true,
      // Programs cannot open links (OSC 8) or move/resize the browser window.
      linkHandler: { activate: () => {}, allowNonHttpProtocols: false },
      macOptionIsMeta: true,
    });
    term.loadAddon(this.fit);
    term.loadAddon(this.search);
    term.loadAddon(new Unicode11Addon());
    term.unicode.activeVersion = '11';
    term.open(this.host().nativeElement);
    this.term = term;
    this.fit.fit();
    this.socket = new TerminalSocket(this.address(), () => ({ cols: term.cols, rows: term.rows }), {
      data: (b) => term.write(b),
      state: (s, d) => {
        this.state.set(s);
        this.detail.set(d ?? '');
        if (s === 'open') this.socket?.resize(term.cols, term.rows);
      },
      mode: (m, reason) => {
        this.mode.set(m);
        this.notice.set(reason ? `Watching only: control was ${reason}.` : '');
      },
    });
    term.onData((d) => this.send(d));
    term.onBinary((d) => this.send(Uint8Array.from(d, (c) => c.charCodeAt(0))));
    term.onResize(({ cols, rows }) => this.socket?.resize(cols, rows));
    this.observer = new ResizeObserver(() => this.fit.fit());
    this.observer.observe(this.host().nativeElement);
    if (this.focused()) term.focus();
  }

  /** Typing goes out only when connected and in control; it is never queued for later. */
  private send(data: string | Uint8Array<ArrayBuffer>) {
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
    if (!this.socket?.input(data) && this.state() !== 'open') {
      this.notice.set('Not sent: not connected. Type it again once the terminal is back.');
    }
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
      this.notice.set('The browser did not allow reading the clipboard: use Ctrl+Shift+V or the keyboard.');
    }
    this.term?.focus();
  }

  protected find(text: string, back = false) {
    if (!text) return;
    if (back) this.search.findPrevious(text);
    else this.search.findNext(text);
  }

  protected take() {
    this.socket?.takeControl();
  }

  focus() {
    this.term?.focus();
  }

  toggleSearch() {
    this.searching.update((v) => !v);
  }

  ngOnDestroy() {
    this.observer?.disconnect();
    // Detach only: the program keeps running in herdr-core.
    this.socket?.close();
    this.term?.dispose();
  }
}
