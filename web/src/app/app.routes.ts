import { inject } from '@angular/core';
import { CanActivateFn, Router, Routes, UrlMatchResult, UrlSegment } from '@angular/router';
import { Api, isPhone } from './core/api';
import { LoginPage, SetupPage } from './pages/auth-pages';
import { Shell } from './ui/shell';

/** First run → setup; no session → login; otherwise the page. */
const signedIn: CanActivateFn = async () => {
  const api = inject(Api);
  const router = inject(Router);
  try {
    if ((await api.get('/setup')).needs_setup) return router.parseUrl('/setup');
  } catch {}
  return (api.me() ?? (await api.restore())) ? true : router.parseUrl('/login');
};

/** Phones open on Spaces, the primary mobile screen. */
const phoneHome: CanActivateFn = () => (isPhone() ? inject(Router).parseUrl('/spaces') : true);

/** `spaces/:machineId/:spaceId[/:tabId]` as one route, so changing tabs keeps the page (and the
 *  sockets of the tabs just left, for 30 s). */
export function spaceMatcher(segments: UrlSegment[]): UrlMatchResult | null {
  if (segments[0]?.path !== 'spaces' || segments.length < 3 || segments.length > 4) return null;
  const posParams: Record<string, UrlSegment> = { machineId: segments[1], spaceId: segments[2] };
  if (segments[3]) posParams['tabId'] = segments[3];
  return { consumed: segments, posParams };
}

export const routes: Routes = [
  { path: 'setup', component: SetupPage, title: 'Set up · Herdr REA' },
  { path: 'login', component: LoginPage, title: 'Sign in · Herdr REA' },
  {
    path: '',
    component: Shell,
    canActivate: [signedIn],
    children: [
      { path: '', pathMatch: 'full', canActivate: [phoneHome], loadComponent: () => import('./pages/home').then((m) => m.HomePage), title: 'Herdr REA' },
      { path: 'spaces', pathMatch: 'full', loadComponent: () => import('./pages/spaces').then((m) => m.SpacesPage), title: 'Spaces · Herdr REA' },
      { matcher: spaceMatcher, loadComponent: () => import('./pages/space').then((m) => m.SpacePage), title: 'Space · Herdr REA' },
      { path: 't/:coreId/:address', loadComponent: () => import('./pages/terminal-link').then((m) => m.TerminalLinkPage), title: 'Terminal · Herdr REA' },
      { path: 'agents', loadComponent: () => import('./pages/agents').then((m) => m.AgentsPage), title: 'Agents · Herdr REA' },
      { path: 'machines', loadComponent: () => import('./pages/machines').then((m) => m.MachinesPage), title: 'Machines · Herdr REA' },
      { path: 'machines/:machineId', loadComponent: () => import('./pages/machines').then((m) => m.MachinesPage), title: 'Machine · Herdr REA' },
      { path: 'settings', pathMatch: 'full', redirectTo: () => (isPhone() ? 'settings/menu' : 'settings/account') },
      { path: 'settings/:section', loadComponent: () => import('./pages/settings').then((m) => m.SettingsPage), title: 'Settings · Herdr REA' },
      { path: 'admin', redirectTo: 'settings/account' },
      { path: 'pair', loadComponent: () => import('./pages/pair').then((m) => m.PairPage), title: 'Pair a device · Herdr REA' },
    ],
  },
  { path: '**', redirectTo: '' },
];
