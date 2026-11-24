import { Component, OnDestroy, OnInit, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { RouterLink } from '@angular/router';
import { DatePipe } from '@angular/common';
import { Api, ApiError } from '../core/api';

interface SessionRow {
  id: string;
  created: number;
  last_seen: number;
  expires: number;
  user_agent: string;
  address: string;
  current: boolean;
}

@Component({
  selector: 'rea-admin',
  imports: [FormsModule, RouterLink, DatePipe],
  styles: [`
    :host { display: block; height: 100dvh; overflow: auto; }
    .wrap { max-width: 860px; margin: 0 auto; padding: 18px 16px 40px; display: flex; flex-direction: column; gap: 18px; }
    section { background: var(--raised); border: 1px solid var(--border); border-radius: 10px; padding: 14px 16px; display: flex; flex-direction: column; gap: 10px; }
    h2 { font-size: 14px; }
    table { width: 100%; border-collapse: collapse; font-size: 12.5px; }
    td, th { text-align: left; padding: 6px 4px; border-bottom: 1px solid var(--border); vertical-align: top; }
    th { color: var(--dim); font-weight: 500; }
    dl { display: grid; grid-template-columns: max-content 1fr; gap: 4px 14px; margin: 0; font-size: 12.5px; }
    dt { color: var(--dim); }
    form { display: flex; flex-wrap: wrap; gap: 8px; }
    form input { flex: 1 1 200px; }
    .ua { max-width: 340px; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  `],
  template: `
    <div class="wrap">
      <div class="row"><a routerLink="/">← Workspace</a><span class="spacer"></span><button type="button" (click)="api.logout()">Sign out</button></div>
      <h1>Settings and administration</h1>
      @if (error()) { <div class="error">{{ error() }}</div> }
      @if (info(); as i) {
        <section>
          <h2>Gateway</h2>
          <dl>
            <dt>Gateway</dt><dd>{{ i.gateway }}</dd>
            <dt>herdr-core</dt><dd>{{ i.core.connected ? 'connected · ' + i.core.version + ' · session ' + i.core.session + ' · ' + i.core.live + ' live' : 'not reachable' }}</dd>
            <dt>Allowed origins</dt><dd class="mono">{{ i.origins.join(', ') }}</dd>
            <dt>Workspace folders</dt><dd class="mono">@for (r of i.roots; track $index) { <div>{{ r.machine ?? 'this computer' }}: {{ r.path }}</div> } @empty { none }</dd>
            <dt>Secure cookies</dt><dd>{{ i.cookie_secure ? 'yes (HTTPS)' : 'no — local testing only' }}</dd>
            <dt>Open terminal streams</dt><dd>{{ i.terminal_connections }}</dd>
          </dl>
          <p class="dim">Machines are reached with the gateway computer's OpenSSH (its config, keys and known_hosts). Host keys are always checked and never accepted from here.</p>
        </section>
      }
      <section>
        <h2>Machines</h2>
        <table>
          <tr><th>Name</th><th>Reached as</th><th>State</th><th>Core</th><th></th></tr>
          @for (m of machines(); track m.name) {
            <tr>
              <td>{{ m.name }}</td><td class="mono">{{ m.target }}</td>
              <td [class.error]="m.state === 'unreachable' || m.state === 'needs_login'">{{ m.state ?? 'unknown' }}</td><td>{{ m.version ?? '' }}</td>
              <td class="row"><button type="button" (click)="reconnect(m.name)">Reconnect</button>
                <button class="danger" type="button" (click)="removeMachine(m.name)">Remove</button></td>
            </tr>
          } @empty { <tr><td colspan="5" class="dim">No other machines yet.</td></tr> }
        </table>
        <form (ngSubmit)="addMachine()">
          <input name="target" [(ngModel)]="target" placeholder="ssh alias, user@host or user@host:port" aria-label="SSH target" />
          <input name="mname" [(ngModel)]="machineName" placeholder="Name (optional)" aria-label="Machine name" />
          <button type="submit" [disabled]="!target.trim() || adding()">{{ adding() ? 'Connecting…' : 'Add machine' }}</button>
        </form>
        @if (machineError()) {
          <div class="error" role="alert">{{ machineError() }}</div>
          @if (machineError().includes('Host key verification failed')) {
            <p class="dim">The machine's SSH host key is not trusted yet, or it changed. Check the key's fingerprint with the machine's
              owner, then connect once with <span class="mono">ssh</span> on the gateway's computer. Herdr REA never accepts a key for you.</p>
          }
        }
      </section>
      <section>
        <h2>Signed-in browsers and devices</h2>
        <table>
          <tr><th>Device</th><th>Address</th><th>Last active</th><th></th></tr>
          @for (s of sessions(); track s.id) {
            <tr>
              <td class="ua" [title]="s.user_agent">{{ s.user_agent || 'unknown' }}</td>
              <td class="mono">{{ s.address }}</td>
              <td>{{ s.last_seen * 1000 | date: 'short' }}</td>
              <td>@if (s.current) { <span class="dim">this one</span> } @else { <button class="danger" type="button" (click)="revoke(s)" [attr.aria-label]="'End session of ' + (s.user_agent || 'unknown device')">End session</button> }</td>
            </tr>
          }
        </table>
      </section>
      <section>
        <h2>Password</h2>
        <form (ngSubmit)="changePassword()">
          <input type="password" name="current" [(ngModel)]="current" placeholder="Current password" autocomplete="current-password" />
          <input type="password" name="next" [(ngModel)]="next" placeholder="New password (12+ characters)" autocomplete="new-password" />
          <button type="submit">Change</button>
        </form>
        @if (pwDone()) { <div class="dim">{{ pwDone() }}</div> }
      </section>
      @if (info(); as i) {
        <section>
          <h2>Recent security events</h2>
          <table>
            @for (a of i.audit; track $index) { <tr><td>{{ a.ts * 1000 | date: 'short' }}</td><td>{{ a.event }}</td><td class="mono dim">{{ a.detail }}</td></tr> }
          </table>
        </section>
      }
    </div>`,
})
export class AdminPage implements OnInit, OnDestroy {
  protected api = inject(Api);
  protected info = signal<any>(null);
  protected sessions = signal<SessionRow[]>([]);
  protected error = signal('');
  protected pwDone = signal('');
  protected current = '';
  protected next = '';
  protected machines = signal<any[]>([]);
  protected machineError = signal('');
  protected adding = signal(false);
  protected target = '';
  protected machineName = '';

  private poll?: ReturnType<typeof setInterval>;

  async ngOnInit() {
    await this.load();
    // Machine states change on their own (connecting, reconnecting): follow them while shown.
    this.poll = setInterval(async () => {
      if (this.machines().some((m) => m.state !== 'connected')) {
        try {
          this.machines.set((await this.api.get('/machines')).machines ?? []);
        } catch {}
      }
    }, 3000);
  }

  ngOnDestroy() {
    clearInterval(this.poll);
  }

  async load() {
    try {
      this.info.set(await this.api.get('/admin/info'));
      this.sessions.set((await this.api.get('/sessions')).sessions);
      this.machines.set((await this.api.get('/machines')).machines ?? []);
    } catch (e) {
      this.error.set((e as ApiError).message);
    }
  }

  async revoke(s: SessionRow) {
    if (!confirm('Sign out that browser? Its terminals keep running.')) return;
    await this.api.del(`/sessions/${s.id}`);
    this.load();
  }

  async addMachine() {
    this.adding.set(true);
    this.machineError.set('');
    try {
      await this.api.post('/machines', { target: this.target.trim(), name: this.machineName.trim() || undefined });
      this.target = this.machineName = '';
    } catch (e) {
      this.machineError.set((e as ApiError).message);
    } finally {
      this.adding.set(false);
      this.load();
    }
  }

  async reconnect(name: string) {
    this.machineError.set('');
    try {
      await this.api.post(`/machines/${encodeURIComponent(name)}/connect`);
    } catch (e) {
      this.machineError.set((e as ApiError).message);
    }
    this.load();
  }

  async removeMachine(name: string) {
    if (!confirm(`Remove ${name}? Its terminals keep running there.`)) return;
    try {
      await this.api.del(`/machines/${encodeURIComponent(name)}?confirm=remove`);
    } catch (e) {
      this.machineError.set((e as ApiError).message);
    }
    this.load();
  }

  async changePassword() {
    try {
      await this.api.post('/auth/password', { current: this.current, new: this.next });
      this.current = this.next = '';
      this.pwDone.set('Password changed. Every other browser was signed out.');
      this.load();
    } catch (e) {
      this.pwDone.set((e as ApiError).message);
    }
  }
}
