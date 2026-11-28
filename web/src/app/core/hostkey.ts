/**
 * Host key fingerprints of SSH machines the Hub adds (S13, open item 12; TM-18). The Hub shows
 * the key the machine offers now as OpenSSH prints it (`SHA256:` + 43 base64 characters, what
 * `ssh-keygen -lf /etc/ssh/ssh_host_ed25519_key.pub` shows on the machine) and as a 4×4 grid of
 * short groups for comparing by eye. Adding names exactly that fingerprint; the Hub reads the key
 * again and refuses another one.
 */

/** An OpenSSH `SHA256:` fingerprint (43 base64 characters, no padding). */
export function isSshFingerprint(s: string | null | undefined): s is string {
  return typeof s === 'string' && /^SHA256:[A-Za-z0-9+/]{43}$/.test(s);
}

/** The 43 characters as 16 groups for the 4×4 grid: eleven of 3, then five of 2. Empty when it
 *  is not a fingerprint (the grid is then not shown, and nothing can be confirmed). */
export function hostKeyCells(fpr: string | null | undefined): string[] {
  if (!isSshFingerprint(fpr)) return [];
  const b = fpr.slice('SHA256:'.length);
  const out: string[] = [];
  let i = 0;
  for (let cell = 0; cell < 16; cell++) {
    const n = cell < 11 ? 3 : 2;
    out.push(b.slice(i, i + n));
    i += n;
  }
  return out;
}

/** The key type as people say it (`ssh-ed25519` → `ED25519`). */
export function keyTypeLabel(t: string): string {
  if (t === 'ssh-ed25519') return 'ED25519';
  if (t.startsWith('ecdsa-sha2-')) return 'ECDSA';
  if (t === 'ssh-rsa') return 'RSA';
  return t.replace(/^ssh-/, '').toUpperCase();
}
