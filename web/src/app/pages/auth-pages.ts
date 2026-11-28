import { Component, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { Router } from '@angular/router';
import { Api, ApiError } from '../core/api';

/** First run: the owner account, created with the setup token the gateway wrote to its data folder. */
@Component({
  selector: 'rea-setup',
  imports: [FormsModule],
  template: `
    <div class="card">
      <h1><img class="logo" src="/icons/icon-72x72.png" alt="" />Set up Herdr REA</h1>
      <p class="dim">Create the owner account. The setup token is in the gateway's data folder
        (<span class="mono">setup-token</span>), readable only by the account the gateway runs as. It works once.</p>
      <form (ngSubmit)="submit()">
        <label>Setup token <input name="token" [(ngModel)]="token" autocomplete="off" required /></label>
        <label>Name <input name="username" [(ngModel)]="username" autocomplete="username" required /></label>
        <label>Password (12 characters or more)
          <input name="password" type="password" [(ngModel)]="password" autocomplete="new-password" required /></label>
        @if (error()) { <div class="error">{{ error() }}</div> }
        <button class="primary" type="submit" [disabled]="busy()">Create owner</button>
      </form>
    </div>`,
})
export class SetupPage {
  private api = inject(Api);
  private router = inject(Router);
  token = '';
  username = '';
  password = '';
  error = signal('');
  busy = signal(false);

  async submit() {
    this.busy.set(true);
    this.error.set('');
    try {
      await this.api.post('/setup', { token: this.token.trim(), username: this.username.trim(), password: this.password });
      await this.api.login(this.username.trim(), this.password);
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
  imports: [FormsModule],
  template: `
    <div class="card">
      <h1><img class="logo" src="/icons/icon-72x72.png" alt="" />Herdr REA</h1>
      <p class="dim">Sign in to your terminals and agents.</p>
      <form (ngSubmit)="submit()">
        <label>Name <input name="username" [(ngModel)]="username" autocomplete="username" required /></label>
        <label>Password <input name="password" type="password" [(ngModel)]="password" autocomplete="current-password" required /></label>
        @if (error()) { <div class="error" role="alert">{{ error() }}</div> }
        <button class="primary" type="submit" [disabled]="busy()">Sign in</button>
      </form>
    </div>`,
})
export class LoginPage {
  private api = inject(Api);
  private router = inject(Router);
  username = '';
  password = '';
  error = signal('');
  busy = signal(false);

  async submit() {
    this.busy.set(true);
    this.error.set('');
    try {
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
