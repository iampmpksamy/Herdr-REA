/**
 * Client-made ids (rea-protocol src/ids.rs): `op_` / `cl_` + 26 lowercase Crockford base32 from
 * `crypto.getRandomValues`, and new workspace ids `sp|tb|p|s` + 32 lowercase hex.
 */
const CROCKFORD = '0123456789abcdefghjkmnpqrstvwxyz';

function random(n: number): Uint8Array {
  const b = new Uint8Array(n);
  crypto.getRandomValues(b);
  return b;
}

export function crockford26(): string {
  return Array.from(random(26), (x) => CROCKFORD[x & 31]).join('');
}

export const newOpId = () => 'op_' + crockford26();
export const newClientIdValue = () => 'cl_' + crockford26();

export type DocIdKind = 'sp' | 'tb' | 'p' | 's';
export function newDocId(kind: DocIdKind): string {
  return kind + Array.from(random(16), (x) => x.toString(16).padStart(2, '0')).join('');
}

export const isOpId = (s: string) => /^op_[0-9abcdefghjkmnpqrstvwxyz]{26}$/.test(s);
export const isClientId = (s: string) => /^cl_[0-9abcdefghjkmnpqrstvwxyz]{26}$/.test(s);
export const isNewDocId = (kind: DocIdKind, s: string) => new RegExp(`^${kind}[0-9a-f]{32}$`).test(s);
/** A canonical terminal address (`t` + 1-9 + up to 6 more address symbols). */
export const isTerminalAddress = (s: string) => /^t[1-9][0-9bcdfghjkmnpqrstvwxyz]{0,6}$/.test(s);
/** A document id as the desktop writes it (`^[A-Za-z0-9_.:-]{1,80}$`). */
export const isDocId = (s: string) => /^[A-Za-z0-9_.:-]{1,80}$/.test(s);

const CLIENT_KEY = 'rea.client_id';
/** Which document uses which client id (localStorage, shared by the tabs of this browser). */
export const TABS_KEY = 'rea.tabs.v1';
/** A claim older than this is forgotten (a tab that crashed or a browser that was killed). */
export const TAB_CLAIM_TTL_MS = 30 * 24 * 3600 * 1000;

export interface TabClaim {
  owner: string;
  at: number;
}
export type TabClaims = Record<string, TabClaim>;

/**
 * Picks this document's client id (pure; review S16 F4). `stored` is the sessionStorage value,
 * `claims` the ids other documents of this browser use now, `owner` this document's own random
 * marker. Browsers copy sessionStorage into a duplicated tab, so a stored id that another live
 * document claims is a duplicate: it gets a fresh id (and so never resumes the other tab's
 * lease). A reload keeps its id even when the old document's claim is still there (its pagehide
 * may run after the new document starts).
 */
export function resolveClientId(
  stored: string | null,
  claims: TabClaims,
  owner: string,
  navType: string | undefined,
  now: number,
  fresh: () => string = newClientIdValue,
): { id: string; claims: TabClaims; regenerated: boolean } {
  const kept: TabClaims = {};
  for (const [k, c] of Object.entries(claims ?? {})) {
    if (isClientId(k) && c && typeof c.owner === 'string' && typeof c.at === 'number' && now - c.at < TAB_CLAIM_TTL_MS) kept[k] = c;
  }
  let id = stored && isClientId(stored) ? stored : fresh();
  let regenerated = false;
  const other = kept[id];
  if (other && other.owner !== owner && navType !== 'reload') {
    id = fresh();
    regenerated = true;
  }
  kept[id] = { owner, at: now };
  return { id, claims: kept, regenerated };
}

function readClaims(): TabClaims {
  try {
    const v = JSON.parse(localStorage.getItem(TABS_KEY) ?? '{}');
    return v && typeof v === 'object' && !Array.isArray(v) ? v : {};
  } catch {
    return {};
  }
}

function writeClaims(c: TabClaims) {
  try {
    if (Object.keys(c).length) localStorage.setItem(TABS_KEY, JSON.stringify(c));
    else localStorage.removeItem(TABS_KEY);
  } catch {}
}

function navigationType(): string | undefined {
  try {
    return (performance.getEntriesByType('navigation')[0] as PerformanceNavigationTiming | undefined)?.type;
  } catch {
    return undefined;
  }
}

/** This document's marker: not in sessionStorage, so a duplicated tab has another one. */
const OWNER = crockford26();
let current: string | null = null;
let hooked = false;

function claim(navType: string | undefined): string {
  let stored: string | null = null;
  try {
    stored = sessionStorage.getItem(CLIENT_KEY);
  } catch {}
  const r = resolveClientId(current ?? stored, readClaims(), OWNER, navType, Date.now());
  writeClaims(r.claims);
  try {
    sessionStorage.setItem(CLIENT_KEY, r.id);
  } catch {}
  return r.id;
}

/** Tests only: forget the id picked by this document. */
export function resetClientIdForTests() {
  current = null;
}

/**
 * This tab's client id (`cl_` + 26): kept in sessionStorage so a reload keeps the same id (and
 * resumes its lease), while another tab is another client. A duplicated tab (the browser copies
 * sessionStorage) notices that another live document claims the copied id and takes a fresh one.
 * Not a secret. Memory only when storage is not available.
 */
export function clientId(): string {
  if (current) return current;
  try {
    current = claim(navigationType());
  } catch {
    current = newClientIdValue();
  }
  if (!hooked && typeof window !== 'undefined') {
    hooked = true;
    try {
      // Leaving (reload, navigation, close): give the id back so the next document of this tab
      // keeps it. Back from the back/forward cache: claim it again (a duplicate may hold it now).
      addEventListener('pagehide', () => {
        const c = readClaims();
        if (current && c[current]?.owner === OWNER) {
          delete c[current];
          writeClaims(c);
        }
      });
      addEventListener('pageshow', (e) => {
        if ((e as PageTransitionEvent).persisted && current) current = claim('back_forward');
      });
    } catch {}
  }
  return current;
}
