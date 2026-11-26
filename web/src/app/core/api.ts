import { Injectable, inject, signal } from '@angular/core';
import { StepUp } from './stepup';

/**
 * A Hub error: `{"error": {"code", "message", ...}}` (the extra fields, like `current_version`
 * and `failing_edit`, are in `body.error`), a network failure (code `offline`), or a route this
 * Hub does not have yet (code `not_available`: a 404/405 without a JSON body, an HTML answer from
 * the web fallback, or 501).
 */
export class ApiError extends Error {
  constructor(
    public status: number,
    public code: string,
    message: string,
    public body: any = null,
  ) {
    super(message);
  }

  /** The Hub does not offer this route (yet): show an honest disabled or empty state. */
  get unavailable(): boolean {
    return this.code === 'not_available' || this.code === 'not_implemented' || this.status === 501 || this.status === 405;
  }
}

export interface Me {
  username: string;
  csrf: string;
}

export interface V2Options {
  /** Shown in the password prompt when the Hub asks for a step-up. */
  reason?: string;
  /** `If-None-Match` (GET): a 304 answers `{status: 304}`. */
  etag?: string;
}

export interface V2Raw<T> {
  status: number;
  body: T | null;
  etag: string | null;
}

/** Narrow screens say so (`x-rea-client-class: phone`): ending terminals then needs a step-up. */
export function isPhone(): boolean {
  try {
    return matchMedia('(max-width: 760px)').matches;
  } catch {
    return false;
  }
}

/**
 * The Hub's HTTP API. `/api/v1` keeps auth, setup and browser sessions; everything else is
 * `/api/v2`. Same-origin cookies only (HttpOnly, never readable here); the CSRF token lives in
 * memory and goes with every change. Nothing is kept in localStorage.
 */
@Injectable({ providedIn: 'root' })
export class Api {
  private step = inject(StepUp);
  readonly me = signal<Me | null>(null);
  readonly online = signal(true);
  /** server_time_ms - Date.now(), learned from the sync snapshot; used for `issued_at`. */
  clockOffset = 0;

  issuedAt(): number {
    return Math.round(Date.now() + this.clockOffset);
  }

  private async send<T>(method: string, url: string, body: unknown, opts: V2Options = {}): Promise<V2Raw<T>> {
    const headers: Record<string, string> = {};
    if (body !== undefined) headers['content-type'] = 'application/json';
    const csrf = this.me()?.csrf;
    if (method !== 'GET' && csrf) headers['x-csrf-token'] = csrf;
    if (url.startsWith('/api/v2/') && isPhone()) headers['x-rea-client-class'] = 'phone';
    if (opts.etag) headers['if-none-match'] = opts.etag;
    let r: Response;
    try {
      r = await fetch(url, {
        method,
        headers,
        body: body === undefined ? undefined : JSON.stringify(body),
        credentials: 'same-origin',
        cache: 'no-store',
      });
    } catch {
      this.online.set(false);
      throw new ApiError(0, 'offline', 'Cannot reach the Hub');
    }
    this.online.set(true);
    if (r.status === 304) return { status: 304, body: null, etag: r.headers.get('etag') };
    const isJson = (r.headers.get('content-type') ?? '').includes('application/json');
    const json = isJson ? await r.json().catch(() => null) : null;
    if (!isJson && r.status !== 204) {
      // A route this Hub does not have answers 404/405 with no JSON, or the web app's
      // index.html (the static fallback): never a success.
      if (r.ok || r.status === 404 || r.status === 405) throw new ApiError(r.status === 200 ? 404 : r.status, 'not_available', 'This Hub does not offer this yet');
    }
    if (!r.ok) {
      if (r.status === 401 && !url.endsWith('/auth/login') && !url.endsWith('/auth/reauth')) this.me.set(null);
      throw new ApiError(r.status, json?.error?.code ?? (r.status === 501 ? 'not_implemented' : 'error'), json?.error?.message ?? `HTTP ${r.status}`, json);
    }
    return { status: r.status, body: json as T, etag: r.headers.get('etag') };
  }

  // ---- /api/v1 (auth, setup, sessions, and the M07 routes the Hub core keeps) -----------------

  async call<T = any>(method: string, path: string, body?: unknown): Promise<T> {
    return (await this.send<T>(method, '/api/v1' + path, body)).body as T;
  }

  get = <T = any>(path: string) => this.call<T>('GET', path);
  post = <T = any>(path: string, body?: unknown) => this.call<T>('POST', path, body ?? {});
  del = <T = any>(path: string) => this.call<T>('DELETE', path);

  // ---- /api/v2 -------------------------------------------------------------------------------

  /** A v2 request with the step-up flow: `403 reauth_required` asks for the password once,
   *  confirms it, and sends the request once more (with a fresh `issued_at`: nothing ran). */
  async v2raw<T = any>(method: string, path: string, body?: unknown, opts: V2Options = {}): Promise<V2Raw<T>> {
    try {
      return await this.send<T>(method, '/api/v2' + path, body, opts);
    } catch (e) {
      if (!(e instanceof ApiError) || e.code !== 'reauth_required') throw e;
      if (!(await this.stepUp(opts.reason ?? e.message))) throw new ApiError(403, 'reauth_cancelled', 'Not done: your password was not confirmed');
      return this.send<T>(method, '/api/v2' + path, restamp(body, this.issuedAt()), opts);
    }
  }

  async v2<T = any>(method: string, path: string, body?: unknown, opts: V2Options = {}): Promise<T> {
    return (await this.v2raw<T>(method, path, body, opts)).body as T;
  }

  /** Asks for the password until it is confirmed or the person cancels. */
  async stepUp(reason: string): Promise<boolean> {
    let error = '';
    for (;;) {
      const password = await this.step.ask(reason, error);
      if (password === null) return false;
      try {
        await this.send('POST', '/api/v2/auth/reauth', { password });
        this.step.done();
        return true;
      } catch (e) {
        const err = e as ApiError;
        error = err.status === 401 ? 'Wrong password' : err.status === 429 ? 'Too many attempts: wait ten minutes' : err.message;
      }
    }
  }

  /** Restores the session after a reload (the cookie survives, the CSRF token is re-read). */
  async restore(): Promise<Me | null> {
    try {
      const me = await this.get<Me>('/auth/me');
      this.me.set(me);
      return me;
    } catch {
      this.me.set(null);
      return null;
    }
  }

  async login(username: string, password: string): Promise<void> {
    this.me.set(await this.post<Me>('/auth/login', { username, password }));
  }

  async logout(): Promise<void> {
    try {
      await this.post('/auth/logout');
    } finally {
      this.me.set(null);
      // A full navigation drops everything the app kept in memory (sync state, documents,
      // terminal buffers): a signed-out tab shows nothing of the session.
      location.assign('/login');
    }
  }
}

/** The same request issued now (step-up retry): only `issued_at` changes. */
function restamp(body: unknown, now: number): unknown {
  if (body && typeof body === 'object' && !Array.isArray(body) && 'issued_at' in body) return { ...(body as object), issued_at: now };
  return body;
}
