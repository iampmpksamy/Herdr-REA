/**
 * One terminal stream (protocol rea-terminal.v1, docs/PROTOCOL-SPECIFICATION.md).
 *
 * Binary from the gateway is terminal output (passed to xterm as bytes, so UTF-8 split across
 * messages decodes correctly); text is JSON control. Typing is sent at once and only while
 * connected: nothing is queued while offline, so nothing is ever replayed after a reconnect.
 */
export type Mode = 'control' | 'observe';

/** The core's reasons, in the desktop's words (src/rea_lost.rs). Nothing was run again. */
const WHY: Record<string, string> = {
  server_stop: 'herdr-core was stopped; a fresh shell is in its place and nothing was run again',
  host_shutdown: 'the computer ended the session; nothing was run again',
  holder_lost: 'the process holding it ended unexpectedly; nothing was run again',
  signaled: 'it was killed by a signal',
  stopped_by_restart: 'herdr-core restarted; nothing was run again',
};
export type State = 'connecting' | 'open' | 'reconnecting' | 'ended' | 'signed-out' | 'error';

export interface SocketEvents {
  data(bytes: Uint8Array): void;
  state(state: State, detail?: string): void;
  mode(mode: Mode, reason?: string): void;
}

export class TerminalSocket {
  private ws?: WebSocket;
  private attempts = 0;
  private stopped = false;
  private timer?: ReturnType<typeof setTimeout>;
  private ping?: ReturnType<typeof setInterval>;
  mode: Mode = 'control';
  state: State = 'connecting';

  constructor(
    private address: string,
    private size: () => { cols: number; rows: number },
    private on: SocketEvents,
    private wanted: 'auto' | 'observe' | 'take' = 'auto',
  ) {
    this.open(false);
  }

  private set(state: State, detail?: string) {
    this.state = state;
    this.on.state(state, detail);
  }

  private open(resumed: boolean) {
    const { cols, rows } = this.size();
    const q = new URLSearchParams({ cols: String(cols), rows: String(rows) });
    if (this.wanted === 'observe') q.set('mode', 'observe');
    if (this.wanted === 'take') q.set('mode', 'take');
    if (resumed) q.set('resumed', 'true');
    const proto = location.protocol === 'https:' ? 'wss:' : 'ws:';
    const ws = new WebSocket(`${proto}//${location.host}/api/v1/attach/${this.address}?${q}`, ['rea-terminal.v1']);
    ws.binaryType = 'arraybuffer';
    this.ws = ws;
    this.set(resumed ? 'reconnecting' : 'connecting');
    ws.onmessage = (e) => {
      if (typeof e.data !== 'string') {
        this.on.data(new Uint8Array(e.data as ArrayBuffer));
        return;
      }
      let m: any;
      try {
        m = JSON.parse(e.data);
      } catch {
        return;
      }
      switch (m.type) {
        case 'hello':
          this.attempts = 0;
          this.mode = m.mode;
          // A take-over happens once; later reconnects don't take control back from others.
          if (this.wanted === 'take') this.wanted = 'auto';
          this.on.mode(m.mode);
          this.set('open');
          break;
        case 'control':
          this.mode = 'observe';
          this.on.mode('observe', m.reason);
          break;
        case 'exit':
          this.stopped = true;
          this.set('ended', m.exit_code != null ? `exited with ${m.exit_code}` : (WHY[m.reason] ?? m.reason ?? 'ended'));
          break;
        case 'lost':
          this.set('reconnecting', m.reason);
          break;
        case 'error':
          this.on.state(this.state, m.message);
          break;
      }
    };
    ws.onclose = (e) => {
      clearInterval(this.ping);
      if (this.stopped) return;
      if (e.code === 4401) {
        this.stopped = true;
        this.set('signed-out', 'Your session ended');
        return;
      }
      if (e.code === 4000) {
        this.stopped = true;
        this.set('ended', e.reason || 'ended');
        return;
      }
      if (e.code === 4001) {
        // Another device took control: come back as an observer.
        this.wanted = 'observe';
      }
      this.retry();
    };
    this.ping = setInterval(() => this.ws?.readyState === WebSocket.OPEN && this.ws.send('{"type":"ping"}'), 25000);
  }

  private retry() {
    this.set('reconnecting');
    const delay = Math.min(15000, 500 * 2 ** this.attempts++);
    this.timer = setTimeout(() => !this.stopped && this.open(true), delay);
  }

  /** Typed bytes: sent now if connected and in control, otherwise dropped (never queued). */
  input(bytes: Uint8Array<ArrayBuffer> | string): boolean {
    if (this.ws?.readyState !== WebSocket.OPEN || this.mode !== 'control') return false;
    this.ws.send(typeof bytes === 'string' ? new TextEncoder().encode(bytes) : bytes);
    return true;
  }

  resize(cols: number, rows: number) {
    if (this.ws?.readyState === WebSocket.OPEN && this.mode === 'control') this.ws.send(JSON.stringify({ type: 'resize', cols, rows }));
  }

  takeControl() {
    this.wanted = 'take';
    this.ws?.close(1000);
  }

  /** Detach (the program keeps running). */
  close() {
    this.stopped = true;
    clearTimeout(this.timer);
    clearInterval(this.ping);
    this.ws?.close(1000);
  }
}
