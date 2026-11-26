import { basename, displayText } from './display';
import { InboxItem, Machine, TerminalView } from './wire';

/**
 * What a terminal's agent reports (OSC 7501 through the core; never read from the screen,
 * docs/AGENT-INTEGRATION.md): needs (blocked), error, working, done (turn not seen), idle;
 * 'unreported' for a known agent that never reported; null for a program that is not an agent.
 */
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

export function agentState(t: TerminalView): AgentState {
  const s = t.status?.state;
  if (s === 'blocked') return 'needs';
  if (s === 'error') return 'error';
  if (s === 'working') return 'working';
  if (s === 'done') {
    const seen = Number(t.labels?.['herdr.seen'] ?? NaN);
    return Number.isFinite(seen) && seen >= t.turn ? 'idle' : 'done';
  }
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
 * The buttons of a Needs-you card (contract AGENTS PAGE): Open terminal and Mark seen always;
 * Approve/Deny only when the item lists them, labelled "Take control & answer" for a client
 * that does not hold the lease, and never an "Always" button (TM-24).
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
