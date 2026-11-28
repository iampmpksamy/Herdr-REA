// HERDR REA M08 (S13 review round 2): what the Machines page sends for an import and says after
// an add, as pure functions (machine-import.spec.ts).
import { displayText } from './display';
import { ImportAction, ImportCandidate, ImportPreview, Machine } from './wire';

/** One item of `POST /api/v2/machines/import/commit`. */
export interface ImportItemBody {
  sighting_id: string;
  action: ImportAction;
  host_key_fpr_confirmed?: string;
  target?: string;
  core_id?: string | null;
}

/** An `add_to_hub` names the fingerprint shown and the candidate's target and core id exactly as
 *  the preview showed them: the Hub adds that target, and answers `409 sighting_changed` when the
 *  desktop names another target or core by the commit (the key was checked for this one). */
export function importItem(c: ImportCandidate, action: ImportAction, fingerprint?: string): ImportItemBody {
  if (action !== 'add_to_hub') return { sighting_id: c.sighting_id, action };
  return { sighting_id: c.sighting_id, action, host_key_fpr_confirmed: fingerprint, target: c.target, core_id: c.core_id ?? null };
}

/** The candidates of a fresh preview whose target or core id differ from the earlier preview's (or
 *  that are new): the host key shown for them was another target's, so it and its confirmation go. */
export function changedCandidates(before: ImportPreview | null, after: ImportPreview | null): Set<string> {
  const old = new Map((before?.candidates ?? []).map((c) => [c.sighting_id, c]));
  const out = new Set<string>();
  for (const c of after?.candidates ?? []) {
    const o = old.get(c.sighting_id);
    if (!o || o.target !== c.target || (o.core_id ?? null) !== (c.core_id ?? null)) out.add(c.sighting_id);
  }
  return out;
}

/** What the page says once `POST /api/v2/machines` answered: "Added." only for a machine the Hub
 *  uses now; a held one says what it waits for (never "Added." for a row the Hub does not route). */
export function addedNotice(m: Machine | null | undefined): { text: string; tone: 'ok' | 'info' } {
  if (!m) return { text: 'Added.', tone: 'ok' };
  const name = displayText(m.display_name, 40);
  switch (m.state) {
    case 'online':
    case 'connecting':
      return { text: 'Added.', tone: 'ok' };
    case 'pending_review':
      return { text: `${name} was forgotten before: review it before the Hub uses it.`, tone: 'info' };
    case 'identity_conflict':
      return { text: `${name} is on the Hub core again and waits for you to confirm the rebind (Rebind on its card).`, tone: 'info' };
    default:
      return { text: `${name} was added but is ${displayText(m.state.replace(/_/g, ' '), 30)} now.`, tone: 'info' };
  }
}
