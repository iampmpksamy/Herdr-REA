import { Injectable, signal } from '@angular/core';

/** A gateway error: `{"error": {"code", "message"}}`, or a network failure (code "offline"). */
export class ApiError extends Error {
  constructor(public status: number, public code: string, message: string) {
    super(message);
  }
}

export interface Me {
  username: string;
  csrf: string;
}

/**
 * The gateway's /api/v1. Same-origin cookies only (HttpOnly, never readable here); the CSRF
 * token lives in memory and goes with every change. Nothing is kept in localStorage.
 */
@Injectable({ providedIn: 'root' })
export class Api {
  readonly me = signal<Me | null>(null);
  readonly online = signal(true);

  async call<T = any>(method: string, path: string, body?: unknown): Promise<T> {
    const headers: Record<string, string> = {};
    if (body !== undefined) headers['content-type'] = 'application/json';
    const csrf = this.me()?.csrf;
    if (method !== 'GET' && csrf) headers['x-csrf-token'] = csrf;
    let r: Response;
    try {
      r = await fetch('/api/v1' + path, {
        method,
        headers,
        body: body === undefined ? undefined : JSON.stringify(body),
        credentials: 'same-origin',
        cache: 'no-store',
      });
    } catch {
      this.online.set(false);
      throw new ApiError(0, 'offline', 'Cannot reach the gateway');
    }
    this.online.set(true);
    const json = await r.json().catch(() => null);
    if (!r.ok) {
      if (r.status === 401 && path !== '/auth/login') this.me.set(null);
      throw new ApiError(r.status, json?.error?.code ?? 'error', json?.error?.message ?? `HTTP ${r.status}`);
    }
    return json as T;
  }

  get = <T = any>(path: string) => this.call<T>('GET', path);
  post = <T = any>(path: string, body?: unknown) => this.call<T>('POST', path, body ?? {});
  del = <T = any>(path: string) => this.call<T>('DELETE', path);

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
      // Drop anything a page kept in memory: a logged-out tab shows nothing of the session.
      location.assign('/login');
    }
  }
}
