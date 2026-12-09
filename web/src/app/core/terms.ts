import { basename, displayText } from './display';
import { InboxItem, Machine, TerminalView } from './wire';

/**
 * What a terminal's agent reports (OSC 7501 through the core; never read from the screen,
 * docs/AGENT-INTEGRATION.md): needs (blocked), error, working, done (turn not seen), idle;
 * 'unreported' for a known agent that never reported; null for a program that is not an agent.
 */
/**
 * The connector command a machine of this OpTermix version has: 0.8.x and older desktops only ship
 * the old name (the 0.9.0 deb compat link covers the other direction only); 0.9.0 and later, or a
 * version the Hub did not hear, get the new one.
 */
export function connectorCommand(appVersion: string | null | undefined): string {
  const m = /^\s*v?(\d+)\.(\d+)/.exec(appVersion ?? '');
  const legacy = !!m && (Number(m[1]) === 0 && Number(m[2]) < 9);
  return legacy ? 'herdr-rea-connector' : 'optermix-connector'; // name-check: keep (0.8.x machines only have the old connector name)
}

/** What the lists need of a paired device or of a pairing request. */
export interface DeviceLike {
  kind: string;
  os: string;
  arch?: string;
  form?: string | null;
  model?: string | null;
  os_version?: string;
}

/** A phone, tablet or watch (M10, ADR-21): kind `mobile`. It has no connector and no machine. */
export function isMobile(d: Pick<DeviceLike, 'kind'> | null | undefined): boolean {
  return d?.kind === 'mobile';
}

/** The word for a device in a sentence: `phone`, `tablet`, `watch`, else `desktop`. */
export function deviceNoun(d: DeviceLike): string {
  if (!isMobile(d)) return 'desktop';
  return d.form === 'tablet' || d.form === 'watch' ? d.form : 'phone';
}

/** The icon of a device row. */
export function deviceIconName(d: DeviceLike): 'phone' | 'tablet' | 'browser' | 'laptop' | 'desktop' {
  if (isMobile(d)) return d.form === 'tablet' ? 'tablet' : 'phone';
  return d.kind === 'browser' ? 'browser' : d.kind === 'phone' ? 'phone' : d.os === 'linux' ? 'laptop' : 'desktop';
}

/**
 * What a device is, for a list or a pairing request: `linux desktop`, or for a mobile device
 * `Android 14 tablet · SM-X205` (a paired device carries the version inside `os`, a request
 * beside it).
 */
export function deviceType(d: DeviceLike): string {
  if (!isMobile(d)) return [displayText(d.os, 20), displayText(d.kind, 20)].filter(Boolean).join(' ');
  const os = displayText([d.os, d.os_version].filter(Boolean).join(' '), 30).replace(/^android\b/i, 'Android');
  const what = [os, deviceNoun(d)].filter(Boolean).join(' ');
  const model = displayText(d.model ?? '', 40);
  return model ? `${what} · ${model}` : what;
}

const KEY_STORES: Record<string, string> = {
  'secret-service': 'GNOME Keyring / Secret Service',
  'windows-credential-manager': 'Windows Credential Manager',
  dpapi: 'Windows DPAPI',
  keychain: 'macOS Keychain',
  file: 'Protected file',
  'android-tee': 'Device hardware (Android Keystore)',
  'android-strongbox': 'Secure chip (Android StrongBox)',
};

/** Where a device says its key lives. */
export function keyStoreText(k: string | null | undefined): string {
  return KEY_STORES[k ?? ''] ?? displayText(k ?? '', 40);
}

export type AgentState = 'needs' | 'error' | 'working' | 'done' | 'idle' | 'unreported' | null;

const KNOWN_AGENTS: Record<string, string> = {
  claude: 'Claude Code',
  codex: 'Codex',
  opencode: 'OpenCode',
  agy: 'Antigravity',
  antigravity: 'Antigravity',
  gemini: 'Gemini CLI',
  copilot: 'Copilot CLI',
  pi: 'Pi',
};

const APP_NAMES: Record<string, string> = { 'claude-code': 'Claude Code', ...KNOWN_AGENTS };

export function agentName(app: string | null | undefined): string {
  if (!app) return '';
  return APP_NAMES[app.toLowerCase()] ?? displayText(app, 40);
}

function knownAgentProgram(t: TerminalView): string | null {
  for (const p of [t.foreground?.name, basename(t.argv0)]) {
    const k = (p ?? '').toLowerCase().replace(/\.exe$/, '');
    if (k && KNOWN_AGENTS[k]) return k;
  }
  return null;
}

/**
 * The turn the person has seen (`herdr.seen`), read as the Hub reads it (rea-protocol
 * labels::seen): a decimal number, anything else (missing, empty, garbage) counts as 0. So a
 * `done` at turn 0 is not unseen, here as in the Hub's inbox (review S11).
 */
export function seenTurn(t: Pick<TerminalView, 'labels'>): number {
  const raw = t.labels?.['herdr.seen'];
  return typeof raw === 'string' && /^\+?\d{1,19}$/.test(raw) ? Number(raw) : 0;
}

export function agentState(t: TerminalView): AgentState {
  const s = t.status?.state;
  if (s === 'blocked') return 'needs';
  if (s === 'error') return 'error';
  if (s === 'working') return 'working';
  if (s === 'done') return seenTurn(t) >= t.turn ? 'idle' : 'done';
  if (s === 'idle') return 'idle';
  if (s) return 'idle';
  return knownAgentProgram(t) ? 'unreported' : null;
}

export function isAgent(t: TerminalView): boolean {
  return agentState(t) !== null;
}

/** The agent's display name ("Claude Code"), or '' for a plain program. */
export function terminalAgent(t: TerminalView): string {
  if (t.status?.app) return agentName(t.status.app);
  const k = knownAgentProgram(t);
  return k ? KNOWN_AGENTS[k] : '';
}

/** A terminal's short label: its name, the agent, the foreground program, the shell. */
export function terminalLabel(t: TerminalView | undefined | null, fallback = ''): string {
  if (!t) return fallback;
  return displayText(t.name || terminalAgent(t) || t.foreground?.name || basename(t.argv0) || t.title || t.address, 60);
}

/** For dots and sorting: needs and error first. */
export const STATE_RANK: Record<string, number> = { needs: 0, error: 1, working: 2, done: 3, unreported: 4, idle: 5 };

/** The most urgent state of several terminals (a tab or a space). */
export function worstState(states: AgentState[]): AgentState {
  let best: AgentState = null;
  for (const s of states) if (s && (best === null || STATE_RANK[s] < STATE_RANK[best])) best = s;
  return best;
}

export const STATE_TEXT: Record<string, string> = {
  needs: 'waiting',
  error: 'error',
  working: 'working',
  done: 'done',
  idle: 'idle',
  unreported: 'unreported',
};

/** The role label of a machine card (contract HOME). */
export function roleLabel(m: Machine): string {
  const os = (m.os ?? '').toLowerCase();
  const osName = os === 'linux' ? 'Linux' : os === 'windows' ? 'Windows' : os === 'macos' || os === 'darwin' ? 'macOS' : displayText(m.os ?? '', 20);
  switch (m.role) {
    case 'hub-container':
      return 'Hub container';
    case 'desktop':
      return osName ? `Desktop · ${osName}` : 'Desktop';
    case 'ssh-server':
      return 'SSH server';
    case 'nas-host':
      return 'NAS host';
    case 'server':
      return 'Server';
    default:
      return 'Machine';
  }
}

/** The honest route text of a machine (contract HOME: 'No route from the Hub', 'Pending review',
 *  'Revoked', 'Shared input'), or '' when it is simply reachable. */
export function routeText(m: Machine): string {
  switch (m.state) {
    case 'pending_review':
      return 'Pending review';
    case 'revoked':
      return 'Revoked';
    case 'identity_conflict':
      return 'Identity conflict';
    case 'no_route':
      return 'No route from the Hub';
    case 'needs_login':
      return 'Needs sign-in on the Hub';
    case 'unreachable':
      return displayText(m.why, 80) || 'Unreachable';
  }
  if (m.route === 'none') return 'No route from the Hub';
  if (!m.lease_enforced) return 'Shared input';
  return '';
}

export function routeName(m: Machine): string {
  switch (m.route) {
    case 'hub-core':
      return 'on the Hub';
    case 'connector':
      return 'connector';
    case 'hub-ssh':
      return 'SSH';
    default:
      return 'no route';
  }
}

export type Dot = 'ok' | 'warn' | 'off' | 'bad' | 'busy';

export function machineDot(m: Machine): Dot {
  switch (m.state) {
    case 'online':
      return 'ok';
    case 'connecting':
      return 'busy';
    case 'pending_review':
    case 'needs_login':
    case 'identity_conflict':
      return 'warn';
    case 'revoked':
    case 'unreachable':
      return 'bad';
    default:
      return 'off';
  }
}

export const INBOX_KIND_TEXT: Record<string, string> = {
  permission: 'wants permission',
  question: 'has a question',
  auth: 'needs a sign-in',
  error: 'stopped with an error',
  done: 'finished',
};

/**
 * The buttons of a Needs-you card (contract AGENTS PAGE): Open terminal always, Mark seen when
 * the item lists it (a done turn); Approve/Deny only when the item lists them, and only for a
 * client that answers from its own control stream of that terminal (`holderIsYou`); otherwise
 * "Take control & answer", which takes the lease and opens the terminal, where the answer is
 * given (S11: the Agents page holds no stream, so it always shows that). Never an "Always" (TM-24).
 */
export interface InboxButton {
  action: 'open' | 'mark_seen' | 'approve' | 'deny' | 'take';
  label: string;
  primary: boolean;
  /** Ask before sending (phones; an answer cannot be taken back). */
  confirm: boolean;
}

export function inboxButtons(item: InboxItem, holderIsYou: boolean, phone: boolean): InboxButton[] {
  const out: InboxButton[] = [{ action: 'open', label: 'Open terminal', primary: true, confirm: false }];
  const listed = new Set(item.actions ?? []);
  const answerable = (['approve', 'deny'] as const).filter((a) => listed.has(a));
  if (answerable.length && !holderIsYou) {
    // Only the holder's own control stream may answer: take control first, then answer.
    out.push({ action: 'take', label: 'Take control & answer', primary: false, confirm: phone });
  } else {
    for (const a of answerable) out.push({ action: a, label: a === 'approve' ? 'Approve' : 'Deny', primary: false, confirm: phone });
  }
  if (listed.has('mark_seen')) out.push({ action: 'mark_seen', label: 'Mark seen', primary: false, confirm: false });
  return out;
}

/**
 * The Needs-you prompt of one terminal that a verified adapter can answer (ADR-18), with the
 * answers its item lists (approve and/or deny; never anything else, never an "Always"). Null when
 * the terminal has no such item. The terminal view offers these only while its own stream controls
 * the terminal: an answer is written on the asking tab's control stream (S11).
 */
/**
 * The Needs-you bar's text for an answer that was not refused (S11, TM-24): "Sent" only when the
 * answer was delivered; when its outcome is unknown, the person looks at the terminal before
 * answering again (nothing is sent again by itself).
 */
export function answerOutcomeText(label: string, outcome: 'sent' | 'unknown'): string {
  return outcome === 'sent' ? `Sent: ${label}.` : 'Outcome unknown: look at the terminal before answering again.';
}

export function answerPrompt(inbox: readonly InboxItem[], ref: string): { item: InboxItem; answers: ('approve' | 'deny')[] } | null {
  const item = inbox.find((i) => i.ref === ref);
  if (!item) return null;
  const answers = (['approve', 'deny'] as const).filter((a) => (item.actions ?? []).includes(a));
  return answers.length ? { item, answers } : null;
}
