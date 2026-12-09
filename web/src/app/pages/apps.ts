import { ChangeDetectionStrategy, Component, OnInit, computed, inject, signal } from '@angular/core';
import { RouterLink } from '@angular/router';
import { LATEST, downloadUrl } from '../core/apps';
import { HubApi } from '../core/hub';
import { Icon } from '../ui/icon';

/**
 * Get the apps (0.11.0): OpTermix for every kind of device, in one place. The files are those of
 * this Hub's own release on GitHub (the desktop apps, the Android app); the web app is this page.
 * Nothing is fetched from GitHub by this page: they are plain links.
 */
@Component({
  selector: 'rea-apps',
  imports: [RouterLink, Icon],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styles: [
    `
      .page-inner { max-width: 900px; }
      .apps { display: grid; grid-template-columns: repeat(auto-fit, minmax(250px, 1fr)); gap: 16px; }
      .app { padding: 18px 20px; display: flex; flex-direction: column; gap: 12px; }
      .app h2 { font-size: 16px; display: flex; align-items: center; gap: 10px; }
      .app .ico { width: 36px; height: 36px; border-radius: 10px; background: var(--raised); display: inline-flex; align-items: center; justify-content: center; color: var(--text2); }
      .app p { margin: 0; color: var(--text2); font-size: 13px; line-height: 1.5; flex: 1; }
      .files { display: flex; flex-wrap: wrap; gap: 8px; }
      .foot { margin-top: 16px; color: var(--muted); font-size: 13px; line-height: 1.5; }
    `,
  ],
  template: `
    <div class="page"><div class="page-inner">
      <div class="page-head">
        <div><h1>Get the apps</h1>
          <p class="muted" style="margin-top:6px">OpTermix for your computers, your phone and your tablet. A desktop app works by itself; paired with this Hub, its terminals are reachable from every device.</p></div>
        <a routerLink="/pair" class="btn"><rea-icon name="plus" [size]="14" />Pair a device</a>
      </div>
      <div class="apps">
        <section class="card app" aria-labelledby="aw" data-testid="app-windows">
          <h2 id="aw"><span class="ico"><rea-icon name="desktop" /></span>Windows</h2>
          <p>The desktop app for Windows x64: spaces, tabs and panes of terminals that keep running.</p>
          <div class="files"><a class="btn primary" [href]="url('windows_msi')" rel="noopener">Installer (.msi)</a><a class="btn" [href]="url('windows_zip')" rel="noopener">Portable (.zip)</a></div>
        </section>
        <section class="card app" aria-labelledby="al" data-testid="app-linux">
          <h2 id="al"><span class="ico"><rea-icon name="laptop" /></span>Linux</h2>
          <p>The desktop app for Ubuntu 24.04 (x86-64).</p>
          <div class="files"><a class="btn primary" [href]="url('linux_deb')" rel="noopener">Package (.deb)</a><a class="btn" [href]="url('linux_tar')" rel="noopener">Portable (.tar.gz)</a></div>
        </section>
        <section class="card app" aria-labelledby="aa" data-testid="app-android">
          <h2 id="aa"><span class="ico"><rea-icon name="phone" /></span>Android</h2>
          <p>Phones and tablets with Android 13 or later. Pair it by scanning the QR code on Pair a device. Not on Google Play: open the file on the device.</p>
          <div class="files"><a class="btn primary" [href]="url('android_apk')" rel="noopener">App (.apk)</a></div>
        </section>
        <section class="card app" aria-labelledby="ab" data-testid="app-web">
          <h2 id="ab"><span class="ico"><rea-icon name="browser" /></span>Web app</h2>
          <p>This page, in any browser, on any device: nothing to install. On an iPhone or iPad use it in Safari (there is no iOS app).</p>
          <div class="files"><span class="chip">You are using it</span></div>
        </section>
      </div>
      <p class="foot">
        The files are those of {{ version() ? 'release ' + version() : 'the newest release' }} on the project's
        <a [href]="latest" rel="noopener">release page on GitHub</a>, which also has the release notes and the SHA-256 checksums.
        The desktop builds are not code-signed yet: compare the checksums.
      </p>
    </div></div>
  `,
})
export class AppsPage implements OnInit {
  private hub = inject(HubApi);
  /** This Hub's version: the apps of the same release are offered. */
  protected version = signal('');
  protected latest = LATEST;
  protected url = (file: Parameters<typeof downloadUrl>[0]) => downloadUrl(file, this.version());
  protected ready = computed(() => !!this.version());

  async ngOnInit() {
    try {
      this.version.set(String((await this.hub.ecosystem())?.version ?? ''));
    } catch {
      // Without the version the links go to the newest release's page.
    }
  }
}
