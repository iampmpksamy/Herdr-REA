import { inject } from '@angular/core';
import { CanActivateFn, Router, Routes } from '@angular/router';
import { Api } from './core/api';
import { LoginPage, SetupPage } from './pages/auth-pages';
import { WorkspacePage } from './pages/workspace';
import { AdminPage } from './pages/admin';

/** First run → setup; no session → login; otherwise the page. */
const signedIn: CanActivateFn = async () => {
  const api = inject(Api);
  const router = inject(Router);
  try {
    if ((await api.get('/setup')).needs_setup) return router.parseUrl('/setup');
  } catch {}
  return (api.me() ?? (await api.restore())) ? true : router.parseUrl('/login');
};

export const routes: Routes = [
  { path: 'setup', component: SetupPage, title: 'Set up · Herdr REA' },
  { path: 'login', component: LoginPage, title: 'Sign in · Herdr REA' },
  { path: 'admin', component: AdminPage, canActivate: [signedIn], title: 'Settings · Herdr REA' },
  { path: '', component: WorkspacePage, canActivate: [signedIn], title: 'Herdr REA' },
  { path: '**', redirectTo: '' },
];
