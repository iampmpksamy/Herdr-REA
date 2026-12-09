import { describe, expect, it } from 'vitest';
import snapshotFx from '../../../../protocol/rea-protocol/fixtures/sync/h2c-snapshot.json';
import { ApiError } from './api';
import { ago, basename, displayText, elapsed, mmss } from './display';
import { errorText } from './notices';
import { agentState, connectorCommand, answerOutcomeText, answerPrompt, deviceIconName, deviceNoun, deviceType, inboxButtons, isMobile, keyStoreText, roleLabel, routeText, seenTurn, worstState } from './terms';
import { CHIP } from '../ui/status-chip';
import { leaseLook } from '../ui/lease-banner';
import { codeText, fprCells } from '../pages/pair';
import { InboxItem, Machine, TerminalView } from './wire';

const item = (actions: string[]): InboxItem => ({ ...(structuredClone(snapshotFx.inbox[0]) as unknown as InboxItem), actions });
const term = (over: Partial<TerminalView> = {}): TerminalView => ({ ...(structuredClone(snapshotFx.terminals[0]) as unknown as TerminalView), ...over });
const machine = (over: Partial<Machine> = {}): Machine => ({ ...(structuredClone(snapshotFx.machines[0]) as unknown as Machine), ...over });

describe('Inbox buttons (TM-24)', () => {
  it('Open terminal and Mark seen; never an Always button', () => {
    const b = inboxButtons(item(['open', 'mark_seen']), true, false);
    expect(b.map((x) => x.label)).toEqual(['Open terminal', 'Mark seen']);
    expect(b[0].primary).toBe(true);
    for (const listed of [['open'], ['open', 'approve', 'deny', 'always'], ['always', 'approve_always', 'allow_always']]) {
      expect(inboxButtons(item(listed), true, false).some((x) => /always/i.test(x.label))).toBe(false);
    }
  });

  it('Approve and Deny only when the item lists them', () => {
    expect(inboxButtons(item(['open', 'mark_seen']), true, false).some((x) => x.action === 'approve' || x.action === 'deny')).toBe(false);
    expect(inboxButtons(item(['open', 'approve']), true, false).map((x) => x.action)).toEqual(['open', 'approve']);
    expect(inboxButtons(item(['open', 'approve', 'deny', 'mark_seen']), true, false).map((x) => x.label)).toEqual(['Open terminal', 'Approve', 'Deny', 'Mark seen']);
  });

  it('a client that does not hold the lease gets "Take control & answer"; phones confirm', () => {
    const b = inboxButtons(item(['open', 'approve', 'deny']), false, true);
    expect(b.map((x) => x.label)).toEqual(['Open terminal', 'Take control & answer']);
    expect(b[1].confirm).toBe(true);
    expect(inboxButtons(item(['open', 'approve', 'deny']), true, false).every((x) => !x.confirm)).toBe(true);
  });
});

describe('Answers in the terminal (S11, ADR-18)', () => {
  it('only listed approve/deny of that terminal, never anything else', () => {
    const it1 = item(['open', 'approve', 'deny', 'always', 'approve_always']);
    const p = answerPrompt([it1], it1.ref);
    expect(p?.answers).toEqual(['approve', 'deny']);
    expect(answerPrompt([it1], it1.ref + 'x')).toBeNull();
    expect(answerPrompt([item(['open', 'mark_seen'])], it1.ref)).toBeNull();
    expect(answerPrompt([item(['open', 'deny'])], it1.ref)?.answers).toEqual(['deny']);
    expect(answerPrompt([], it1.ref)).toBeNull();
  });

  it('"Sent" only for a delivered answer; an unknown outcome says to look first (review S11)', () => {
    expect(answerOutcomeText('Approve', 'sent')).toBe('Sent: Approve.');
    const unknown = answerOutcomeText('Deny', 'unknown');
    expect(unknown).toBe('Outcome unknown: look at the terminal before answering again.');
    expect(unknown).not.toMatch(/^Sent|^Not sent/);
  });
});

describe('Agent state from OSC 7501 reports (never from the screen)', () => {
  it('blocked needs you; done until seen; unreported for a known agent that never reported', () => {
    expect(agentState(term())).toBe('needs');
    expect(agentState(term({ status: { state: 'done' }, turn: 3, labels: { 'herdr.seen': '2' } }))).toBe('done');
    expect(agentState(term({ status: { state: 'done' }, turn: 3, labels: { 'herdr.seen': '3' } }))).toBe('idle');
    // As the Hub reads herdr.seen (review S11): missing or not a number counts as 0, so a done
    // turn 0 is not unseen, and a later turn with a garbage label is.
    expect(agentState(term({ status: { state: 'done' }, turn: 0, labels: {} }))).toBe('idle');
    expect(agentState(term({ status: { state: 'done' }, turn: 0, labels: { 'herdr.seen': 'garbage' } }))).toBe('idle');
    expect(agentState(term({ status: { state: 'done' }, turn: 2, labels: { 'herdr.seen': 'garbage' } }))).toBe('done');
    expect(agentState(term({ status: { state: 'done' }, turn: 2, labels: { 'herdr.seen': '' } }))).toBe('done');
    expect(agentState(term({ status: { state: 'done' }, turn: 1, labels: { 'herdr.seen': '0x10' } }))).toBe('done');
    for (const [raw, n] of [['7', 7], ['+7', 7], [' 7', 0], ['7.5', 0], ['-1', 0], ['1e3', 0], ['', 0]] as const) {
      expect(seenTurn({ labels: { 'herdr.seen': raw } })).toBe(n);
    }
    expect(seenTurn({ labels: {} })).toBe(0);
    expect(agentState(term({ status: null, argv0: '/usr/bin/codex', foreground: null }))).toBe('unreported');
    expect(agentState(term({ status: null, argv0: '/bin/bash', foreground: { pid: 1, name: 'bash' } }))).toBeNull();
    expect(worstState(['idle', 'working', 'needs', null])).toBe('needs');
  });
});

describe('Machines: honest route texts', () => {
  it('role labels and route texts', () => {
    expect(roleLabel(machine())).toBe('Desktop · Linux');
    expect(roleLabel(machine({ role: 'hub-container' }))).toBe('Hub container');
    expect(routeText(machine())).toBe('');
    expect(routeText(machine({ state: 'pending_review' }))).toBe('Pending review');
    expect(routeText(machine({ state: 'revoked' }))).toBe('Revoked');
    expect(routeText(machine({ route: 'none', state: 'offline' }))).toBe('No route from the Hub');
    expect(routeText(machine({ lease_enforced: false }))).toBe('Shared input');
  });
});

describe('displayText (TM-15)', () => {
  it('strips controls, bidi overrides and invisible characters; keeps ZWNJ; cuts by code points', () => {
    expect(displayText('a\u001b[31mb\u0007c')).toBe('a [31mb c');
    expect(displayText('evil\u202Etxt.exe')).toBe('eviltxt.exe');
    expect(displayText('\u2066x\u2069\u200Fy\u200B\uFEFF')).toBe('xy');
    expect(displayText('می\u200Cخواهم')).toBe('می\u200Cخواهم');
    expect(displayText('line1\nline2\r\n  line3')).toBe('line1 line2 line3');
    expect(displayText('😀'.repeat(10), 4)).toBe('😀😀😀…');
    expect(displayText(null)).toBe('');
    expect(displayText('<img src=x onerror=alert(1)>')).toBe('<img src=x onerror=alert(1)>');
  });

  it('times and names', () => {
    expect(ago(null)).toBe('never');
    expect(ago(1000, 1000)).toBe('now');
    expect(ago(0 + 1, 1 + 45_000)).toBe('45 s ago');
    expect(ago(1, 1 + 4 * 60_000)).toBe('4 min ago');
    expect(elapsed(1, 1 + 4 * 60_000)).toBe('4m');
    expect(mmss(521_000)).toBe('08:41');
    expect(basename('/home/u/src/api/')).toBe('api');
    expect(basename('C:\\Users\\me\\work')).toBe('work');
  });
});

describe('status chip, lease banner, pairing display', () => {
  it('one chip vocabulary for the whole app', () => {
    expect(Object.fromEntries(Object.entries(CHIP).map(([k, v]) => [k, v.label]))).toEqual({
      connected: 'Connected',
      online: 'Online',
      connecting: 'Connecting…',
      synchronizing: 'Synchronizing…',
      up_to_date: 'Up to date',
      offline: 'Offline',
      conflict: 'Conflict',
      revoked: 'Revoked device',
      auth_required: 'Authentication required',
    });
  });

  it('lease looks', () => {
    expect(leaseLook(null, null)).toBe('unknown');
    expect(leaseLook({ holder: null, epoch: null, enforced: true }, 'observe')).toBe('free');
    expect(leaseLook({ holder: { label: 'Desk', kind: 'desktop', you: false }, epoch: 1, enforced: true }, 'observe')).toBe('watching');
    expect(leaseLook({ holder: { label: 'Chrome', kind: 'remote', you: true }, epoch: 1, enforced: true }, 'control')).toBe('mine');
    expect(leaseLook({ holder: { label: 'Chrome', kind: 'remote', you: true }, epoch: 1, enforced: true }, 'observe')).toBe('my-other-tab');
  });

  it('fingerprint grid and code', () => {
    expect(fprCells('3F2A-91C0-7B4E-D815').join('')).toBe('3F2A91C07B4ED815');
    expect(fprCells('nope')).toEqual([]);
    expect(codeText('K7Q2M9XA4T')).toBe('K7Q2-M9XA-4T');
    expect(codeText('K7Q2-M9XA-4T')).toBe('K7Q2-M9XA-4T');
  });
});

describe('Ops conflict texts (never claim something ran)', () => {
  it.each([
    ['conflict', /changed on another device first/],
    ['name_changed', /Your text is kept/],
    ['target_missing', /closed on another device/],
    ['read_only', /read-only/],
    ['capability_disabled', /does not allow that/],
    ['machine_offline', /Nothing was queued/],
    ['not_holder', /Take control first/],
    ['stale_prompt', /Nothing was sent/],
    ['offline', /Nothing was sent/],
    ['not_available', /does not offer this yet/],
  ])('%s', (code, re) => {
    expect(errorText(new ApiError(409, code, ''))).toMatch(re);
  });

  it('a 404 HTML fallback or 501 counts as a route the Hub does not have', () => {
    expect(new ApiError(404, 'not_available', '').unavailable).toBe(true);
    expect(new ApiError(501, 'error', '').unavailable).toBe(true);
    expect(new ApiError(409, 'conflict', '').unavailable).toBe(false);
  });
});

describe('connectorCommand (M09 S6 review: the rebind and git-write hints)', () => {
  const OLD = 'herdr-rea-connector'; // name-check: keep (0.8.x connector name under test)
  it('names the old command for 0.8.x and older machines', () => {
    expect(connectorCommand('0.8.0')).toBe(OLD);
    expect(connectorCommand('0.8.3')).toBe(OLD);
    expect(connectorCommand('v0.7.2')).toBe(OLD);
  });
  it('names the new command for 0.9.0 and later, and when the version is not known', () => {
    expect(connectorCommand('0.9.0')).toBe('optermix-connector');
    expect(connectorCommand('0.10.1')).toBe('optermix-connector');
    expect(connectorCommand('1.0.0')).toBe('optermix-connector');
    expect(connectorCommand(null)).toBe('optermix-connector');
    expect(connectorCommand('')).toBe('optermix-connector');
  });
});

describe('Devices: desktops, phones and tablets (M10)', () => {
  const tablet = { kind: 'mobile', os: 'android 14', form: 'tablet', model: 'SM-X205' };
  const request = { kind: 'mobile', os: 'android', os_version: '14', form: 'phone', model: 'SM-S911B' };
  const desktop = { kind: 'desktop', os: 'linux', arch: 'x86_64' };

  it('says what a device is: a paired one and a pairing request read the same', () => {
    expect(deviceType(tablet)).toBe('Android 14 tablet · SM-X205');
    expect(deviceType(request)).toBe('Android 14 phone · SM-S911B');
    expect(deviceType({ kind: 'mobile', os: 'android', form: 'watch' })).toBe('Android watch');
    expect(deviceType(desktop)).toBe('linux desktop');
  });

  it('uses the right word and icon', () => {
    expect([deviceNoun(tablet), deviceNoun(request), deviceNoun({ kind: 'mobile', os: 'android', form: 'x' }), deviceNoun(desktop)]).toEqual(['tablet', 'phone', 'phone', 'desktop']);
    expect([deviceIconName(tablet), deviceIconName(request), deviceIconName(desktop), deviceIconName({ kind: 'desktop', os: 'windows' })]).toEqual(['tablet', 'phone', 'laptop', 'desktop']);
    expect([isMobile(tablet), isMobile(desktop), isMobile(null)]).toEqual([true, false, false]);
  });

  it('names key stores, and shows an unknown one as text', () => {
    expect(keyStoreText('android-tee')).toBe('Device hardware (Android Keystore)');
    expect(keyStoreText('android-strongbox')).toBe('Secure chip (Android StrongBox)');
    expect(keyStoreText('secret-service')).toBe('GNOME Keyring / Secret Service');
    expect(keyStoreText('something-new')).toBe('something-new');
    expect(keyStoreText(undefined)).toBe('');
  });

  it('never shows a model as markup or with text-direction tricks', () => {
    const hostile = deviceType({ kind: 'mobile', os: 'android', os_version: '14', form: 'phone', model: 'Pixel\u202E<b>x</b>\u0007' });
    expect(hostile).not.toMatch(/[\u202E\u0007]/);
    expect(hostile.startsWith('Android 14 phone · Pixel')).toBe(true);
  });
});
