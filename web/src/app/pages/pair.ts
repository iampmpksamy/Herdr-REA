import { ChangeDetectionStrategy, Component, ElementRef, Injector, OnDestroy, OnInit, afterNextRender, computed, effect, inject, signal } from '@angular/core';
import { FormsModule } from '@angular/forms';
import { RouterLink } from '@angular/router';
import { Api, ApiError } from '../core/api';
import { DisplayTextPipe, ago, displayText, mmss } from '../core/display';
import { HubApi } from '../core/hub';
import { pairingLink } from '../core/pairing-link';
import { QrCode } from '../ui/qr';
import { Notices, errorText } from '../core/notices';
import { SyncService } from '../core/sync';
import { deviceIconName, deviceNoun, deviceType, isMobile, keyStoreText } from '../core/terms';
import { PairingRequest } from '../core/wire';
import { Icon } from '../ui/icon';

/** The 16 characters of a `XXXX-XXXX-XXXX-XXXX` fingerprint, for the 4×4 grid. */
export function fprCells(fpr: string): string[] {
  const c = (fpr ?? '').replace(/[^0-9A-Fa-f]/g, '').toUpperCase().slice(0, 16);
  return c.length === 16 ? Array.from(c) : [];
}

/** A pairing code for reading aloud: `K7Q2-M9XA-4T` (as the Hub sends it, else grouped). */
export function codeText(code: string): string {
  const c = (code ?? '').toUpperCase();
  if (c.includes('-')) return c;
  return c.replace(/(.{4})(?=.)/g, '$1-');
}

/**
 * Pair a device (contract ROUTES 'pair' PairApprovePage; FigCraft "Web · Pair a device",
 * Flow-Pairing): open a window, read the one-time code to the desktop (or, M10, type it into the
 * OpTermix app on a phone or tablet), compare the fingerprint on both screens, then approve with
 * the password (step-up). The code is never read from the URL and is shown only in this page's
 * memory.
 */
@Component({
  selector: 'rea-pair',
  imports: [FormsModule, RouterLink, DisplayTextPipe, Icon, QrCode],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styles: [
    `
      .page-inner { max-width: 1100px; }
      .cols { display: flex; gap: 16px; flex-wrap: wrap; align-items: flex-start; }
      .main { flex: 999 1 560px; min-width: 0; display: flex; flex-direction: column; gap: 16px; }
      .aside { flex: 1 1 280px; min-width: 0; display: flex; flex-direction: column; gap: 16px; }
      .box { padding: 18px 20px; display: flex; flex-direction: column; gap: 14px; }
      .box h2 { font-size: 15px; }
      .win { border-color: var(--accent-bg); }
      .code { font: 600 34px/1.1 var(--mono); letter-spacing: .06em; color: var(--text); overflow-wrap: anywhere; }
      .codewrap { display: flex; gap: 20px; flex-wrap: wrap; align-items: flex-start; }
      .codecol { flex: 1 1 260px; min-width: 0; display: flex; flex-direction: column; gap: 14px; }
      .qr { flex: 0 0 176px; display: flex; flex-direction: column; gap: 8px; text-align: center; }
      .count { font: 500 13px var(--mono); color: var(--accent-text); }
      .req { border-color: var(--attn-line); }
      .rt { display: flex; align-items: center; gap: 10px; flex-wrap: wrap; }
      .rt b { font-size: 16px; }
      .fprwrap { display: flex; gap: 20px; flex-wrap: wrap; align-items: center; }
      .tick { display: flex; align-items: center; gap: 10px; min-height: 44px; padding: 0 12px; border-radius: 10px; border: 1px solid var(--line2); background: var(--app); }
      .tick.on { border-color: var(--accent); background: var(--accent-bg); color: var(--accent-text); }
      .steps { margin: 0; padding-left: 20px; display: flex; flex-direction: column; gap: 10px; color: var(--text2); font-size: 13px; line-height: 1.5; }
      .dev { display: flex; align-items: center; gap: 10px; padding: 8px 0; border-top: 1px solid var(--line); font-size: 13px; }
      .dev:first-of-type { border-top: 0; }
      @media (max-width: 760px), (pointer: coarse) { .manage { display: inline-flex; align-items: center; min-height: 44px; padding: 0 4px; } }
    `,
  ],
  template: `
    <div class="page">
      <div class="page-inner">
        <div class="page-title">
          <div class="grow"><h1>Pair a device</h1>
            <p class="muted" style="margin-top:6px">The device enters this code. Compare the fingerprint on both screens, then approve.</p></div>
          <a routerLink="/settings/devices" class="btn">Back to devices</a>
        </div>
        <div class="cols">
          <div class="main">
            @if (allOff()) {
              <div class="notice-box attn">Desktop connections and phones and tablets are both off, so nothing can pair. Turn one on in <a routerLink="/settings/server">Settings › Server connection</a>.</div>
            } @else if (connectorsOff()) {
              <div class="notice-box">Only phones and tablets can pair now: desktop connections are off (<a routerLink="/settings/server">Settings › Server connection</a>).</div>
            } @else if (mobileOff()) {
              <div class="notice-box">Only desktops can pair now: phones and tablets are off (<a routerLink="/settings/server">Settings › Server connection</a>).</div>
            }
            <section class="card box win" aria-labelledby="wh">
              <div class="row"><h2 id="wh" class="grow">{{ windowOpen() ? 'Pairing window open' : 'Pairing window closed' }}</h2>
                @if (windowOpen()) { <span class="count" role="timer" aria-live="off">expires in {{ left() }}</span> }</div>
              @if (windowOpen()) {
                @if (code()) {
                  <div class="codewrap">
                    <div class="codecol">
                      <div class="code" aria-label="Pairing code">{{ code() }}</div>
                      <p class="hint">Enter it in OpTermix on the desktop you want to pair (Settings › Ecosystem › Pair), or in the OpTermix app on a phone or tablet. One device per code. It is shown only here, once.</p>
                    </div>
                    <!-- The same code for a phone's camera, with this Hub's address and key fingerprint. Only while phones may pair. -->
                    @if (qr() && !mobileOff()) {
                      <div class="qr" data-testid="pair-qr">
                        <rea-qr [text]="qr()" label="QR code for the OpTermix app: this Hub's address and the one-time code" />
                        <span class="hint">Or scan this in the OpTermix app on a phone or tablet. <a routerLink="/apps">Get the app</a></span>
                      </div>
                    }
                  </div>
                } @else {
                  <p class="hint">The code was shown when the window was opened and is not shown again. Close this window and open a new one for a new code.</p>
                }
                <div class="row wrap"><button type="button" class="btn" (click)="close()">Close window</button>
                  @if (sync.pairing().window?.failures) { <span class="hint">{{ sync.pairing().window?.failures }} wrong code{{ sync.pairing().window?.failures === 1 ? '' : 's' }} so far</span> }</div>
              } @else {
                <p class="hint">A device can pair only while a window is open. It stays open 10 minutes and pairs one device.</p>
                <div><button type="button" class="btn primary" [disabled]="busy()" (click)="open()">Open a pairing window</button></div>
              }
            </section>

            @for (r of requests(); track r.request_id) {
              <section class="card box req" [attr.data-request]="r.request_id" [attr.aria-label]="r.name + ' wants to join'">
                <div class="rt"><span class="dot attn lg"></span><b>{{ r.name | displayText: 40 }} wants to join</b><span class="spacer"></span><span class="chip attn">Waiting for you</span></div>
                @if (isMobile(r)) {
                  <p class="hint"><rea-icon [name]="icon(r)" [size]="14" /> {{ type(r) }} · OpTermix {{ r.app_version | displayText: 20 }} · key in {{ keyStore(r.key_store) }} · from {{ r.source_ip | displayText: 45 }} · requested {{ ago(r.created) }}</p>
                } @else {
                  <p class="hint">{{ r.os | displayText: 20 }} {{ r.arch | displayText: 12 }} · OpTermix {{ r.app_version | displayText: 20 }} · from {{ r.source_ip | displayText: 45 }} · requested {{ ago(r.created) }}
                    @if (r.core_name) { · core {{ r.core_name | displayText: 30 }} ({{ r.core_id_short }}) }</p>
                }
                <div class="fprwrap">
                  <div>
                    <div class="hint" style="margin-bottom:6px">Fingerprint</div>
                    @if (cells(r.fingerprint).length) {
                      <div class="fpr" role="img" [attr.aria-label]="'Fingerprint ' + r.fingerprint">@for (c of cells(r.fingerprint); track $index) { <span>{{ c }}</span> }</div>
                    } @else { <span class="mono">{{ r.fingerprint | displayText: 40 }}</span> }
                  </div>
                  <p class="hint grow">{{ r.name | displayText: 40 }} shows the same 16 characters on its pairing screen. If anything differs, deny.</p>
                </div>
                <label class="tick" [class.on]="matched()[r.request_id]">
                  <input type="checkbox" [checked]="!!matched()[r.request_id]" (change)="setMatched(r.request_id, $any($event.target).checked)" />
                  The {{ noun(r) }} shows the same fingerprint
                </label>
                <label class="field"><span>Name (optional)</span><input [(ngModel)]="names[r.request_id]" [placeholder]="r.name" maxlength="64" aria-label="Device name" /></label>
                @if (isMobile(r)) {
                  <div class="notice-box">A paired {{ noun(r) }} can see your machines and terminals and, after taking control, type into them, like a browser signed in here. Approve only a device that is yours. You can revoke it under Settings › My devices.</div>
                } @else {
                  <p class="hint">What the web may do on it (view, control, start, files…) is chosen on the desktop itself, in its Ecosystem settings.</p>
                }
                <div class="row wrap">
                  <button type="button" class="btn primary" [disabled]="!matched()[r.request_id] || busy()" (click)="approve(r)">Approve device</button>
                  <button type="button" class="btn danger" [disabled]="busy()" (click)="deny(r)">Deny</button>
                  <span class="hint">Approving asks for your password.</span>
                </div>
              </section>
            } @empty {
              @if (windowOpen()) { <div class="card empty">Waiting for a device to enter the code…</div> }
            }
          </div>

          <aside class="aside">
            <section class="card box">
              <h2>How pairing works</h2>
              <ol class="steps">
                <li>The desktop, phone or tablet enters the code while this window is open.</li>
                <li>Both screens show the same fingerprint. If they differ, deny.</li>
                <li>After you approve, a desktop's connector dials out to the Hub; nothing on the desktop listens for connections. A phone or tablet signs each request with a key that stays inside it.</li>
              </ol>
            </section>
            <section class="card box">
              <div class="row"><h2 class="grow">Paired devices · {{ paired().length }}</h2><a routerLink="/settings/devices" class="small manage">Manage</a></div>
              @for (d of paired(); track d.device_id) {
                <div class="dev"><rea-icon [name]="icon(d)" /><span class="grow">{{ d.name | displayText: 40 }}</span>
                  <span class="muted">{{ d.online ? (isMobile(d) ? 'In use' : 'Online') : ago(d.last_seen) }}</span></div>
              } @empty { <p class="hint">None yet.</p> }
            </section>
          </aside>
        </div>
      </div>
    </div>
  `,
})
export class PairPage implements OnInit, OnDestroy {
  protected sync = inject(SyncService);
  private hub = inject(HubApi);
  private notices = inject(Notices);
  private api = inject(Api);
  /** The Hub's clock (expiries are the Hub's times). */
  protected now = signal(this.api.issuedAt());
  private tick = setInterval(() => this.now.set(this.api.issuedAt()), 1000);
  /** The one-time code of the window this page opened (memory only). */
  protected code = signal('');
  /** What the QR code of that window says (memory only, like the code). */
  protected qr = signal('');
  private codeWindow = '';
  protected busy = signal(false);
  protected matched = signal<Record<string, boolean>>({});
  protected names: Record<string, string> = {};
  protected eco = signal<any>(null);
  /** The pending list as last read over REST (the sync topic updates it live). */
  private fetched = signal<PairingRequest[] | null>(null);

  protected connectorsOff = computed(() => {
    const e = this.eco();
    return !!e && !e.connectors_active;
  });
  /** M10: phones and tablets (a Hub before 0.10 has no such switch: off). */
  protected mobileOff = computed(() => {
    const e = this.eco();
    return !!e && !e.mobile_active;
  });
  protected allOff = computed(() => this.connectorsOff() && this.mobileOff());
  protected window = computed(() => this.sync.pairing().window);
  protected windowOpen = computed(() => {
    const w = this.window();
    return !!w && w.open !== false && w.expires_at > this.now();
  });
  protected left = computed(() => mmss((this.window()?.expires_at ?? 0) - this.now()));
  protected requests = computed(() => {
    const live = this.sync.pairing().requests;
    const list = live.length || !this.fetched() ? live : this.fetched()!;
    return list.filter((r) => (r.state ?? 'pending') === 'pending' && r.expires_at > this.now());
  });
  protected paired = computed(() => this.sync.devices().filter((d) => !d.revoked));
  protected cells = fprCells;
  protected isMobile = isMobile;
  protected noun = deviceNoun;
  protected type = deviceType;
  protected icon = deviceIconName;
  protected keyStore = keyStoreText;

  private host = inject<ElementRef<HTMLElement>>(ElementRef);
  private injector = inject(Injector);
  /** The requests this page has already brought into view (each once: the owner may scroll away). */
  private broughtUp = new Set<string>();

  constructor() {
    // A request that arrives is brought into view. It appears under the window's card, which
    // fills a laptop's window with its code and QR code: without this the owner sees nothing
    // change when the device has entered the code, and has to think of scrolling down.
    effect(() => {
      const fresh = this.requests().find((r) => !this.broughtUp.has(r.request_id));
      if (!fresh) return;
      for (const r of this.requests()) this.broughtUp.add(r.request_id);
      afterNextRender(
        () => {
          const card = Array.from(this.host.nativeElement.querySelectorAll<HTMLElement>('section.req')).find((s) => s.dataset['request'] === fresh.request_id);
          const calm = typeof matchMedia === 'function' && matchMedia('(prefers-reduced-motion: reduce)').matches;
          card?.scrollIntoView?.({ block: 'start', behavior: calm ? 'auto' : 'smooth' });
        },
        { injector: this.injector },
      );
    });
  }

  async ngOnInit() {
    try {
      this.eco.set(await this.hub.ecosystem());
    } catch {}
    try {
      const p = await this.hub.pairingRequests();
      this.fetched.set(Array.isArray(p?.requests) ? p.requests : []);
    } catch {}
  }

  ngOnDestroy() {
    clearInterval(this.tick);
    this.code.set('');
    this.qr.set('');
  }

  protected ago(ms: number | null) {
    return ago(ms, this.now());
  }

  protected setMatched(id: string, on: boolean) {
    this.matched.update((m) => ({ ...m, [id]: on }));
  }

  protected async open() {
    this.busy.set(true);
    try {
      const w = await this.hub.openPairingWindow();
      this.codeWindow = w.window_id;
      this.code.set(codeText(w.code));
      // The address is the one this browser reached the Hub at: the phone must reach it there too.
      this.qr.set(w.hub_fpr ? pairingLink(location.origin, w.code, w.hub_fpr) : '');
    } catch (e) {
      const err = e as ApiError;
      this.notices.show(err.code === 'connectors_disabled' ? 'Turn on desktop connections or phones and tablets first (Settings › Server connection).' : 'Not opened: ' + errorText(e), 'error', 9000);
    } finally {
      this.busy.set(false);
    }
  }

  protected async close() {
    try {
      await this.hub.closePairingWindow();
      this.code.set('');
      this.qr.set('');
    } catch (e) {
      this.notices.error(e, 'Not closed');
    }
  }

  protected async approve(r: PairingRequest) {
    if (!this.matched()[r.request_id]) return;
    this.busy.set(true);
    try {
      await this.hub.approvePairing(r.request_id, this.names[r.request_id] ?? '');
      this.code.set('');
      this.qr.set('');
      const name = displayText(this.names[r.request_id] || r.name, 40);
      this.notices.show(isMobile(r) ? `${name} paired. The app on the ${deviceNoun(r)} connects now.` : `${name} paired. Its connector dials out to the Hub now.`, 'ok', 9000);
      this.fetched.set([]);
    } catch (e) {
      const err = e as ApiError;
      this.notices.show(err.code === 'expired' ? `That request expired. Open a new window and enter the new code on the ${deviceNoun(r)}.` : 'Not approved: ' + errorText(e), 'error', 9000);
    } finally {
      this.busy.set(false);
    }
  }

  protected async deny(r: PairingRequest) {
    try {
      await this.hub.denyPairing(r.request_id);
      this.fetched.update((l) => (l ?? []).filter((x) => x.request_id !== r.request_id));
      this.notices.show('Denied.', 'ok');
    } catch (e) {
      this.notices.error(e, 'Not denied');
    }
  }
}
