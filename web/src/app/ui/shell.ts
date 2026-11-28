import { ChangeDetectionStrategy, Component, HostListener, OnDestroy, OnInit, computed, effect, inject, signal } from '@angular/core';
import { toSignal } from '@angular/core/rxjs-interop';
import { NavigationEnd, Router, RouterLink, RouterLinkActive, RouterOutlet } from '@angular/router';
import { filter, map } from 'rxjs';
import { Api } from '../core/api';
import { DisplayTextPipe } from '../core/display';
import { viewSet } from '../core/local-view';
import { SyncService } from '../core/sync';
import { WorkspaceStore } from '../core/workspace-store';
import { BottomTabs } from './bottom-tabs';
import { NoticesView, StepUpDialog } from './dialogs';
import { Icon } from './icon';
import { Launcher, LauncherDialog } from './launcher';
import { Palette, PaletteView } from './palette';
import { SpaceTree } from './space-tree';
import { ChipStatus, StatusChip } from './status-chip';

/**
 * The signed-in frame (contract SHELL AND LAYOUT):
 * - 1181 px and wider: the top nav (logo, Home, Spaces, Agents, Machines, Ctrl+K, sync chip,
 *   avatar menu);
 * - 761-1180 px: a docked 300 px sidebar (the FigCraft tablet frame is 1180x820), no drawer;
 * - 760 px and narrower: bottom tabs (Spaces, Agents, Machines, Settings), safe-area padding;
 *   hidden while a space or terminal fills the screen.
 */
@Component({
  selector: 'rea-shell',
  imports: [RouterOutlet, RouterLink, RouterLinkActive, Icon, StatusChip, BottomTabs, SpaceTree, StepUpDialog, NoticesView, LauncherDialog, PaletteView, DisplayTextPipe],
  changeDetection: ChangeDetectionStrategy.OnPush,
  styleUrl: './shell.css',
  templateUrl: './shell.html',
})
export class Shell implements OnInit, OnDestroy {
  protected api = inject(Api);
  protected sync = inject(SyncService);
  protected store = inject(WorkspaceStore);
  protected palette = inject(Palette);
  protected launcher = inject(Launcher);
  private router = inject(Router);
  protected menu = signal(false);

  protected url = toSignal(
    this.router.events.pipe(
      filter((e) => e instanceof NavigationEnd),
      map(() => this.router.url),
    ),
    { initialValue: this.router.url },
  );
  /** A space or a single terminal fills the phone screen (no bottom tabs). */
  protected immersive = computed(() => /^\/(spaces\/[^/?]+\/|t\/)/.test(this.url()));
  protected route = computed(() => {
    const m = /^\/spaces\/([^/?]+)\/([^/?]+)(?:\/([^/?]+))?/.exec(this.url());
    return { machine: m?.[1] ?? null, space: m?.[2] ?? null, tab: m?.[3] ?? null };
  });
  protected chip = computed<ChipStatus>(() => {
    const s = this.sync.state();
    return s === 'up_to_date' ? 'up_to_date' : s;
  });
  protected needs = computed(() => this.sync.inbox().filter((i) => i.kind !== 'done'));
  protected initial = computed(() => (Array.from(this.api.me()?.username ?? '?')[0] ?? '?').toUpperCase());

  constructor() {
    // Signed out elsewhere (401, 4401): go to the sign-in page.
    effect(() => {
      if (!this.api.me()) this.router.navigateByUrl('/login');
    });
    // "Resume workspace": the last space this browser showed (device-local view state).
    effect(() => {
      const u = this.url();
      if (/^\/(spaces\/[^/]+\/[^/]+|t\/)/.test(u)) viewSet('lastView', u.split('?')[0]);
    });
  }

  ngOnInit() {
    this.sync.start();
  }

  ngOnDestroy() {
    this.sync.stop();
  }

  @HostListener('window:keydown', ['$event'])
  protected keys(e: KeyboardEvent) {
    const mod = e.ctrlKey || e.metaKey;
    const k = e.key.toLowerCase();
    if ((mod && k === 'k') || (mod && e.shiftKey && k === 'p')) {
      e.preventDefault();
      this.palette.toggle();
    } else if (mod && e.shiftKey && k === 't') {
      e.preventDefault();
      this.launcher.open({ kind: 'shell' });
    } else if (e.key === 'Escape') {
      if (this.palette.open()) this.palette.open.set(false);
      else if (this.launcher.target()) this.launcher.close();
      this.menu.set(false);
    }
  }

  protected openNeeds() {
    const i = this.needs()[0];
    if (!i) return this.router.navigateByUrl('/agents');
    const [core, address] = [i.ref.slice(0, i.ref.indexOf('/')), i.ref.slice(i.ref.indexOf('/') + 1)];
    return this.router.navigate(['/t', core, address]);
  }
}
