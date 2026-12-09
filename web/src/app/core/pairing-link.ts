/**
 * What the pairing QR code carries (0.11.0): the address this Hub is reached at, the one-time
 * code of the open pairing window, and the fingerprint of the Hub's key. The OpTermix app reads it
 * with its camera (android core/PairLink.kt), fills its form and refuses a Hub whose key has
 * another fingerprint. The format is pinned for both sides by
 * protocol/rea-protocol/fixtures/pairing-link/links.json.
 *
 * It holds the same secret as the code on the page (one device, ten minutes), and nothing more:
 * no session, no password, no key.
 */
export function pairingLink(origin: string, code: string, hubFpr: string): string {
  return `optermix://pair?v=1&h=${encodeURIComponent(origin)}&c=${encodeURIComponent(code)}&k=${encodeURIComponent(hubFpr)}`;
}
