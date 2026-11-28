import { Injectable, signal } from '@angular/core';

export interface StepUpPrompt {
  /** Why it is asked ("Approving a device needs your password"). */
  reason: string;
  error: string;
  busy: boolean;
}

/**
 * The step-up prompt (contract client_sync_api: `403 reauth_required` → password →
 * `POST /api/v2/auth/reauth` → the request once more). The dialog is `ui/stepup-dialog.ts`;
 * the password lives only in that dialog's field and the one request that sends it.
 */
@Injectable({ providedIn: 'root' })
export class StepUp {
  readonly prompt = signal<StepUpPrompt | null>(null);
  private pending: ((password: string | null) => void) | null = null;

  /** Asks for the password; null when the person cancels. */
  ask(reason: string, error = ''): Promise<string | null> {
    this.pending?.(null);
    this.prompt.set({ reason, error, busy: false });
    return new Promise((resolve) => (this.pending = resolve));
  }

  submit(password: string) {
    const p = this.prompt();
    if (p) this.prompt.set({ ...p, busy: true, error: '' });
    const r = this.pending;
    this.pending = null;
    r?.(password);
  }

  cancel() {
    const r = this.pending;
    this.pending = null;
    this.prompt.set(null);
    r?.(null);
  }

  done() {
    this.prompt.set(null);
  }
}
