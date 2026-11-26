/**
 * One terminal stream, rea-terminal.v2 (contract client_sync_api TERMINAL STREAM):
 * `GET /api/v2/attach/{core_id}/{address}?cols&rows&mode&fit&resumed&client_id[&epoch]`.
 *
 * Binary from the Hub is terminal output (handed to xterm as bytes, so UTF-8 split across
 * messages decodes correctly); text is JSON control. Typing is sent at once and only while the
 * socket is open and this stream is in control: nothing is ever queued, so nothing is replayed
 * after a reconnect. Observers never send input or resize. A take or a demotion changes the mode
 * in place (`{type:'control'}`), without a reconnect.
 */
import { Fit, LeaseInfo, ServerMsg, StreamMode, TerminalInfo } from './wire';

export type State = 'connecting' | 'open' | 'reconnecting' | 'ended' | 'signed-out' | 'gone';

/** The core's and the Hub's reasons, in the desktop's words (src/rea_lost.rs). */
const LOST: Record<string, string> = {
  machine_offline: 'the machine went offline; the program keeps running there',
  hub_restart: 'the Hub restarted; the program keeps running',
  core_lost: 'herdr-core on that machine stopped answering',
  program_lost: 'the program holding the terminal ended unexpectedly; nothing was run again',
  machine_revoked: 'the machine was revoked',
};

export interface SocketEvents {
  data(bytes: Uint8Array): void;
  state(state: State, detail?: string): void;
  /** The stream's mode and the lease (hello, and every in-place change). */
  mode(mode: StreamMode, lease: LeaseInfo, reason?: string): void;
  /** The PTY's size (hello, `size` messages): observers and fit=keep render at this size. */
  size(cols: number, rows: number): void;
  /** `resumed`: the core kept the PTY's size at attach and paints at that size first. */
  hello?(t: TerminalInfo, resumed: boolean): void;
  error?(code: string, message: string): void;
}

export interface SocketOptions {
  coreId: string;
  address: string;
  clientId: string;
  /** The size to attach with. `resumed`: the core keeps the PTY's size until this client is
   *  active again and paints at that size, so a resumed attach asks for the PTY's own size. */
  size: (resumed: boolean) => { cols: number; rows: number };
  fit: Fit;
  /** auto: control if free (or held by this client), else observe. */
  mode?: 'auto' | 'observe' | 'take';
  /** The lease epoch this client holds already (a page reload keeps its client id and so its
   *  lease): the first attach resumes it (`resumed=1&epoch=N`) instead of observing. */
  heldEpoch?: () => number | null;
}

/** Input frames are at most 64 KiB (TM-20); a long paste goes out as several frames at once. */
export const INPUT_CHUNK = 32 * 1024;

/** The PTY sizes the Hub accepts (rea-protocol limits.rs COLS_MIN..COLS_MAX, ROWS_MIN..ROWS_MAX);
 *  a size outside closes the stream, so the client never sends one. */
export const COLS = [10, 500] as const;
export const ROWS = [4, 300] as const;
export const sizeOk = (cols: number, rows: number) => Number.isInteger(cols) && Number.isInteger(rows) && cols >= COLS[0] && cols <= COLS[1] && rows >= ROWS[0] && rows <= ROWS[1];

export class TerminalSocket {
  private ws?: WebSocket;
  private attempts = 0;
  private stopped = false;
  private timer?: ReturnType<typeof setTimeout>;
  private ping?: ReturnType<typeof setInterval>;
  private minDelay = 0;
  mode: StreamMode = 'observe';
  fit: Fit;
  state: State = 'connecting';
  /** The lease epoch while this stream controls (sent with `resumed=1`, so a reconnect keeps it). */
  epoch: number | null = null;
  lease: LeaseInfo | null = null;
  /** Input not sent because the stream was not in control or not open (dropped, never queued). */
  dropped = 0;

  constructor(
    private opts: SocketOptions,
    private on: SocketEvents,
  ) {
    this.fit = opts.fit;
    const held = opts.mode === 'observe' ? null : (opts.heldEpoch?.() ?? null);
    if (held !== null) this.epoch = held;
    this.open(held !== null);
  }

  private set(state: State, detail?: string) {
    this.state = state;
    this.on.state(state, detail);
  }

  private url(resumed: boolean): string {
    const { cols, rows } = this.opts.size(resumed);
    const clamp = (n: number, lo: number, hi: number) => Math.max(lo, Math.min(hi, Math.round(n) || lo));
    const q = new URLSearchParams({
      cols: String(clamp(cols, COLS[0], COLS[1])),
      rows: String(clamp(rows, ROWS[0], ROWS[1])),
      mode: this.opts.mode ?? 'auto',
      fit: this.fit,
      resumed: resumed ? '1' : '0',
      client_id: this.opts.clientId,
    });
    if (resumed && this.epoch !== null) q.set('epoch', String(this.epoch));
    const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
    return `${proto}//${location.host}/api/v2/attach/${encodeURIComponent(this.opts.coreId)}/${encodeURIComponent(this.opts.address)}?${q}`;
  }

  private resumed = false;

  private open(resumed: boolean) {
    this.resumed = resumed;
    const ws = new WebSocket(this.url(resumed), ['rea-terminal.v2']);
    ws.binaryType = 'arraybuffer';
    this.ws = ws;
    this.set(resumed ? 'reconnecting' : 'connecting');
    ws.onmessage = (e) => {
      if (this.ws !== ws) return;
      if (typeof e.data !== 'string') {
        this.on.data(new Uint8Array(e.data as ArrayBuffer));
        return;
      }
      let m: ServerMsg;
      try {
        m = JSON.parse(e.data);
      } catch {
        return;
      }
      this.message(m);
    };
    ws.onclose = (e) => {
      if (this.ws !== ws) return;
      clearInterval(this.ping);
      this.ws = undefined;
      if (this.stopped) return;
      switch (e.code) {
        case 4000:
          this.stopped = true;
          this.set('ended', e.reason || 'ended');
          return;
        case 4401:
          this.stopped = true;
          this.set('signed-out', 'Your session ended');
          return;
        case 4403:
          this.stopped = true;
          this.set('gone', 'This terminal is not available to you any more (revoked or not allowed)');
          return;
        case 4404:
          this.stopped = true;
          this.set('gone', 'This terminal does not exist any more');
          return;
      }
      this.minDelay = e.code === 4429 ? 5000 : 0;
      // A dropped stream comes back as an observer unless this client still holds the lease
      // (resumed with its epoch); nothing typed meanwhile was kept.
      this.mode = 'observe';
      this.retry();
    };
    this.ping = setInterval(() => this.sendText({ type: 'ping' }), 25000);
  }

  private message(m: ServerMsg) {
    switch (m.type) {
      case 'hello':
        this.attempts = 0;
        this.mode = m.mode;
        this.fit = m.fit ?? this.fit;
        this.lease = m.lease;
        this.epoch = m.mode === 'control' ? m.lease?.epoch ?? null : null;
        // A take happens once; a later reconnect never takes control back from someone else.
        if (this.opts.mode === 'take') this.opts.mode = 'auto';
        this.on.hello?.(m.terminal, this.resumed);
        this.on.size(m.terminal.cols, m.terminal.rows);
        this.on.mode(m.mode, m.lease);
        this.set('open');
        break;
      case 'control':
        this.mode = m.mode;
        this.lease = m.lease;
        this.epoch = m.mode === 'control' ? m.lease?.epoch ?? null : null;
        this.on.mode(m.mode, m.lease, m.reason);
        break;
      case 'size':
        this.on.size(m.cols, m.rows);
        break;
      case 'exit':
        this.stopped = true;
        this.set('ended', m.code !== null && m.code !== undefined ? `exited with ${m.code}` : 'ended');
        break;
      case 'lost':
        if (m.reason === 'machine_revoked') {
          this.stopped = true;
          this.set('gone', LOST[m.reason]);
        } else this.set('reconnecting', LOST[m.reason] ?? m.reason);
        break;
      case 'error':
        this.on.error?.(m.code, m.message);
        break;
    }
  }

  private retry() {
    this.set('reconnecting');
    const delay = Math.max(this.minDelay, Math.min(15000, 500 * 2 ** this.attempts++));
    this.timer = setTimeout(() => !this.stopped && this.open(true), delay);
  }

  private sendText(m: object): boolean {
    if (this.ws?.readyState !== WebSocket.OPEN) return false;
    this.ws.send(JSON.stringify(m));
    return true;
  }

  get canType(): boolean {
    return this.ws?.readyState === WebSocket.OPEN && this.state === 'open' && this.mode === 'control';
  }

  /** Typed bytes: sent now when open and in control, otherwise dropped (never queued). */
  input(data: Uint8Array | string): boolean {
    if (!this.canType) {
      this.dropped++;
      return false;
    }
    const bytes = typeof data === 'string' ? new TextEncoder().encode(data) : data;
    for (let i = 0; i < bytes.length; i += INPUT_CHUNK) this.ws!.send(bytes.slice(i, i + INPUT_CHUNK));
    return true;
  }

  /** The PTY follows this client's size only while it controls with fit=reflow. */
  resize(cols: number, rows: number) {
    if (this.canType && this.fit === 'reflow' && sizeOk(cols, rows)) this.sendText({ type: 'resize', cols, rows });
  }

  /** After a resumed attach: say this client's size once, even when unchanged (the core applies
   *  sizes only once the resumed client is active again). */
  activate(cols: number, rows: number) {
    this.resize(cols, rows);
  }

  /** keep: render at the PTY's size; reflow: the PTY takes this client's size (control only). */
  setFit(fit: Fit) {
    this.fit = fit;
    this.sendText({ type: 'fit', mode: fit });
  }

  /** Takes control in place (the Hub promotes this stream; the previous holder is demoted). */
  take(): boolean {
    return this.sendText({ type: 'take' });
  }

  release(): boolean {
    return this.sendText({ type: 'release' });
  }

  /** Detach (the program keeps running). */
  close() {
    this.stopped = true;
    clearTimeout(this.timer);
    clearInterval(this.ping);
    const ws = this.ws;
    this.ws = undefined;
    ws?.close(1000);
  }
}
