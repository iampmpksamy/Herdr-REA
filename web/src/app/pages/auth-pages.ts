import { ChangeDetectionStrategy, Component, OnInit, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { Router, RouterLink } from '@angular/router';
import { Api, ApiError } from '../core/api';
import { DisplayTextPipe } from '../core/display';
import { Icon } from '../ui/icon';

const STYLES = `
  :host { display: block; height: 100dvh; overflow: auto; background: var(--app); }
  .wrap { min-height: 100%; display: flex; flex-wrap: wrap; align-items: center; justify-content: center; gap: 72px; padding: 48px 24px; }
  .col { width: 420px; max-width: 100%; display: flex; flex-direction: column; gap: 16px; }
  main { border-radius: 14px; border: 1px solid var(--line-card); background: var(--bg); padding: 32px; display: flex; flex-direction: column; gap: 22px; }
  .brand { display: flex; align-items: center; gap: 10px; }
  .brand b { font-weight: 700; font-size: 16px; }
  .logo { width: 32px; height: 32px; border-radius: 8px; background: var(--logo); color: var(--logo-mark); display: inline-flex; align-items: center; justify-content: center; }
  h1 { font-size: 22px; font-weight: 700; letter-spacing: -.01em; }
  .host { font: 13px var(--mono); color: var(--muted); }
  form { display: flex; flex-direction: column; gap: 16px; }
  .pw { display: flex; align-items: center; gap: 6px; border: 1px solid var(--line2); border-radius: 8px; background: var(--app); padding-right: 4px; }
  .pw:focus-within { border-color: var(--accent); }
  .pw input { border: 0; flex: 1 1 auto; background: transparent; }
  .pw button { height: 32px; padding: 0 10px; border-radius: 6px; border: 0; background: var(--control); color: var(--text2); font-size: 12px; }
  .submit { height: 42px; }
  .foot { display: flex; align-items: center; justify-content: center; gap: 6px; font-size: 12px; color: var(--label); text-align: center; flex-wrap: wrap; }
  aside { flex: 0 1 320px; display: flex; flex-direction: column; gap: 14px; }
  aside h2 { font-size: 13px; font-weight: 500; color: var(--label); }
  aside p { padding-bottom: 14px; border-bottom: 1px solid var(--line); color: var(--text2); line-height: 1.5; }
  aside p:last-child { border-bottom: 0; }
  .setup-link { display: flex; align-items: center; justify-content: center; text-align: center; }
  @media (max-width: 760px), (pointer: coarse) { .pw button, .setup-link { min-height: 44px; } }
  @media (max-width: 760px) { .wrap { padding: 56px 20px 24px; align-items: flex-start; gap: 24px; } main { padding: 24px 20px; border: 0; background: transparent; } aside { display: none; } }
`;

/** The Hub's public identity, shown before sign-in (`GET /api/v2/hub`). */
async function hubIdentity(api: Api): Promise<{ name: string; fpr: string } | null> {
  try {
    const h = await api.v2<any>('GET', '/hub');
    return h ? { name: h.name ?? '', fpr: h.hub_fpr ?? '' } : null;
  } catch {
    return null;
  }
}

function shortFpr(f: string): string {
  const g = f.split('-');
  return g.length >= 2 ? `${g[0]}…${g[g.length - 1]}` : f;
}

/** First run: the owner account, created with the setup token the Hub wrote to its data folder. */
@Component({
  selector: 'rea-setup',
  imports: [FormsModule, Icon, DisplayTextPipe],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styles: [STYLES],
  template: `
    <div class="wrap">
      <div class="col">
        <main>
          <div class="brand"><span class="logo"><rea-icon name="logo" [size]="17" [weight]="2.4" /></span><b>OpTermix</b></div>
          <div>
            <h1>Set up OpTermix</h1>
            <p class="hint" style="margin-top:6px">Create the owner account. The setup token is in the Hub's data folder
              (<span class="mono">setup-token</span>), readable only by the account the Hub runs as. It works once.</p>
          </div>
          <form (ngSubmit)="submit()">
            <label class="field"><span>Setup token</span><input name="token" [(ngModel)]="token" autocomplete="off" required /></label>
            <label class="field"><span>Username</span><input name="username" [(ngModel)]="username" autocomplete="username" required /></label>
            <label class="field"><span>Password (12 characters or more)</span>
              <input name="password" type="password" [(ngModel)]="password" autocomplete="new-password" required /></label>
            @if (error()) { <div class="error" role="alert">{{ error() }}</div> }
            <button class="btn primary submit" type="submit" [disabled]="busy()">Create owner</button>
          </form>
        </main>
        @if (hub(); as h) { <div class="foot"><rea-icon name="lock" [size]="13" />{{ h.name | displayText: 40 }} · identity <span class="mono">{{ fpr(h.fpr) }}</span></div> }
      </div>
    </div>`,
})
export class SetupPage implements OnInit {
  private api = inject(Api);
  private router = inject(Router);
  token = '';
  username = '';
  password = '';
  error = signal('');
  busy = signal(false);
  hub = signal<{ name: string; fpr: string } | null>(null);
  fpr = shortFpr;

  async ngOnInit() {
    this.hub.set(await hubIdentity(this.api));
  }

  async submit() {
    this.busy.set(true);
    this.error.set('');
    try {
      await this.api.post('/setup', { token: this.token.trim(), username: this.username.trim(), password: this.password });
      await this.api.login(this.username.trim(), this.password);
      this.password = '';
      this.router.navigateByUrl('/');
    } catch (e) {
      this.error.set((e as ApiError).message);
    } finally {
      this.busy.set(false);
    }
  }
}

@Component({
  selector: 'rea-login',
  imports: [FormsModule, RouterLink, Icon, DisplayTextPipe],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styles: [STYLES],
  template: `
    <div class="wrap">
      <div class="col">
        <main>
          <div class="brand"><span class="logo"><rea-icon name="logo" [size]="17" [weight]="2.4" /></span><b>OpTermix</b></div>
          <div>
            <h1>Sign in to your Hub</h1>
            <span class="host">{{ host }}</span>
          </div>
          <form (ngSubmit)="submit()">
            <label class="field"><span>Username</span><input name="username" [(ngModel)]="username" autocomplete="username" required /></label>
            <div class="field">
              <label for="login-pass">Password</label>
              <div class="pw">
                <input id="login-pass" name="password" [type]="show() ? 'text' : 'password'" [(ngModel)]="password" autocomplete="current-password" required />
                <button type="button" (click)="show.set(!show())" [attr.aria-label]="show() ? 'Hide password' : 'Show password'">{{ show() ? 'Hide' : 'Show' }}</button>
              </div>
            </div>
            @if (error()) { <div class="error" role="alert">{{ error() }}</div> }
            <button class="btn primary submit" type="submit" [disabled]="busy()">Sign in</button>
          </form>
          <a routerLink="/setup" class="hint setup-link">First run? Create the owner account with the setup token</a>
        </main>
        <div class="foot"><rea-icon name="lock" [size]="13" />
          @if (hub(); as h) { <span>{{ h.name | displayText: 40 }} · identity <span class="mono">{{ fpr(h.fpr) }}</span></span> } @else { <span>Your Hub</span> }
        </div>
      </div>
      <aside aria-labelledby="hub-gives">
        <h2 id="hub-gives">Your Hub</h2>
        <p>Every paired machine, space and agent in one list.</p>
        <p>Attach to the same live terminal from any device.</p>
        <p>Answer agents that need you, from wherever you are.</p>
      </aside>
    </div>`,
})
export class LoginPage implements OnInit {
  private api = inject(Api);
  private router = inject(Router);
  username = '';
  password = '';
  error = signal('');
  busy = signal(false);
  show = signal(false);
  hub = signal<{ name: string; fpr: string } | null>(null);
  host = location.host;
  fpr = shortFpr;

  async ngOnInit() {
    this.hub.set(await hubIdentity(this.api));
  }

  async submit() {
    this.busy.set(true);
    this.error.set('');
    try {
      await this.api.login(this.username.trim(), this.password);
      this.password = '';
      this.router.navigateByUrl('/');
    } catch (e) {
      const err = e as ApiError;
      this.error.set(err.status === 401 ? 'Wrong username or password' : err.message);
    } finally {
      this.busy.set(false);
    }
  }
}
