import { describe, expect, it } from 'vitest';
import { addedNotice, changedCandidates, importItem } from './machine-import';
import { ImportCandidate, ImportPreview, Machine } from './wire';

const FPR = 'SHA256:FsVT/wXdkTDnosKVBCs/A8NrGGKRnxkiSTM688/RPIk';

const cand = (id: string, target: string, core: string | null): ImportCandidate => ({
  sighting_id: id,
  alias: id,
  core_id: core,
  host: 'h',
  target,
  seen_by: 'mc_d',
  classification: 'new',
  state: 'connected',
  last_seen: 1,
  addable: true,
});
const preview = (...c: ImportCandidate[]): ImportPreview => ({ candidates: c, asked: 1, answered: 1 });

describe('import items (S13 review round 2)', () => {
  it('an add names the target and core id the preview showed, with the fingerprint shown', () => {
    expect(importItem(cand('sg_a', 'rea@nas:22', 'a'.repeat(32)), 'add_to_hub', FPR)).toEqual({
      sighting_id: 'sg_a',
      action: 'add_to_hub',
      host_key_fpr_confirmed: FPR,
      target: 'rea@nas:22',
      core_id: 'a'.repeat(32),
    });
    expect(importItem(cand('sg_b', 'rea@vps', null), 'add_to_hub', FPR).core_id).toBeNull();
    expect(importItem(cand('sg_c', 'rea@vps', null), 'link')).toEqual({ sighting_id: 'sg_c', action: 'link' });
    expect(importItem(cand('sg_c', 'rea@vps', null), 'ignore')).toEqual({ sighting_id: 'sg_c', action: 'ignore' });
  });

  it('after sighting_changed, candidates with another target or core lose the key shown for them', () => {
    const before = preview(cand('sg_a', 'rea@a', null), cand('sg_b', 'rea@b', 'b'.repeat(32)), cand('sg_c', 'rea@c', null));
    const after = preview(cand('sg_a', 'rea@a', null), cand('sg_b', 'rea@b', 'c'.repeat(32)), cand('sg_c', 'other@c', null), cand('sg_d', 'rea@d', null));
    expect([...changedCandidates(before, after)].sort()).toEqual(['sg_b', 'sg_c', 'sg_d']);
    expect(changedCandidates(before, before).size).toBe(0);
  });
});

describe('the notice after an add (S13 review round 2)', () => {
  const m = (state: Machine['state']) => ({ machine_id: 'mc_x', display_name: 'nas', state }) as Machine;
  it('says "Added." only for a machine the Hub uses', () => {
    expect(addedNotice(m('online'))).toEqual({ text: 'Added.', tone: 'ok' });
    expect(addedNotice(m('pending_review')).text).toBe('nas was forgotten before: review it before the Hub uses it.');
    expect(addedNotice(m('identity_conflict')).text).toContain('waits for you to confirm the rebind');
    expect(addedNotice(m('identity_conflict')).tone).toBe('info');
    expect(addedNotice(m('unreachable'))).toEqual({ text: 'nas was added but is unreachable now.', tone: 'info' });
  });
});
