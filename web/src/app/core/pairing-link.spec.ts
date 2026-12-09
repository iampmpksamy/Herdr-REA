import { describe, expect, it } from 'vitest';
import fx from '../../../../protocol/rea-protocol/fixtures/pairing-link/links.json';
import { qrModules, qrPath } from '../ui/qr';
import { pairingLink } from './pairing-link';

describe('the pairing link of a QR code', () => {
  it('is exactly what the fixtures say for an address, a code and a fingerprint', () => {
    expect(fx.valid.length).toBeGreaterThan(0);
    for (const v of fx.valid) expect(pairingLink(v.address, v.code, v.hub_fpr)).toBe(v.text);
  });

  it('carries nothing but the address, the code and the fingerprint', () => {
    const link = pairingLink('https://hub.example.com', 'K7QP2-M9XRD', '3F2A-91C0-7B4E-D815');
    expect([...new URLSearchParams(link.split('?')[1]).keys()]).toEqual(['v', 'h', 'c', 'k']);
  });

  it('is drawn as a square of modules with the three finder patterns and a quiet zone', () => {
    const m = qrModules(fx.valid[0].text);
    const n = m.length;
    expect(n).toBeGreaterThanOrEqual(21);
    expect(m.every((row) => row.length === n)).toBe(true);
    // A finder pattern: a dark 7 by 7 ring around a dark 3 by 3 centre, in three corners.
    for (const [r, c] of [[0, 0], [0, n - 7], [n - 7, 0]]) {
      expect(m[r][c] && m[r][c + 6] && m[r + 6][c] && m[r + 6][c + 6] && m[r + 3][c + 3]).toBe(true);
      expect(m[r + 1][c + 1]).toBe(false);
    }
    const { d, size } = qrPath(m);
    expect(size).toBe(n + 8);
    expect(d.startsWith('M')).toBe(true);
    // No dark module is drawn in the quiet zone (4 modules on every side).
    for (const [, x, y, w] of d.matchAll(/M(\d+) (\d+)h(\d+)/g)) {
      expect(+x).toBeGreaterThanOrEqual(4);
      expect(+y).toBeGreaterThanOrEqual(4);
      expect(+x + +w).toBeLessThanOrEqual(n + 4);
      expect(+y).toBeLessThan(n + 4);
    }
  });
});
