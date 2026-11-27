import { describe, expect, it } from 'vitest';
import { hostKeyCells, isSshFingerprint, keyTypeLabel } from './hostkey';

const FPR = 'SHA256:FsVT/wXdkTDnosKVBCs/A8NrGGKRnxkiSTM688/RPIk';

describe('host key fingerprints (S13)', () => {
  it('recognises only OpenSSH SHA256 fingerprints', () => {
    expect(isSshFingerprint(FPR)).toBe(true);
    for (const bad of ['', 'SHA256:short', 'MD5:aa:bb', FPR + '=', FPR.replace('/', '-'), null, undefined, true as any]) expect(isSshFingerprint(bad), String(bad)).toBe(false);
  });

  it('splits the 43 characters into a 4x4 grid that reads back as the whole fingerprint', () => {
    const cells = hostKeyCells(FPR);
    expect(cells).toHaveLength(16);
    expect(cells.join('')).toBe(FPR.slice(7));
    expect(cells.slice(0, 11).every((c) => c.length === 3)).toBe(true);
    expect(cells.slice(11).every((c) => c.length === 2)).toBe(true);
    expect(cells[0]).toBe('FsV');
    expect(hostKeyCells('SHA256:short')).toEqual([]);
    expect(hostKeyCells(null)).toEqual([]);
  });

  it('names key types', () => {
    expect(keyTypeLabel('ssh-ed25519')).toBe('ED25519');
    expect(keyTypeLabel('ecdsa-sha2-nistp256')).toBe('ECDSA');
    expect(keyTypeLabel('ssh-rsa')).toBe('RSA');
  });
});
