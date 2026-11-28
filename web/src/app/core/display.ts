import { Pipe, PipeTransform } from '@angular/core';

/**
 * Display strings from cores, agents and devices (TM-15). The Hub sanitizes them already
 * (rea-protocol sanitize.rs); the web does it again before showing them, as text only (Angular
 * interpolation, never innerHTML):
 * - C0 and C1 controls and DEL become a space (a newline too: one line of text);
 * - bidi embeddings, overrides and isolates (U+202A-U+202E, U+2066-U+2069), the marks U+200E,
 *   U+200F and U+061C, and invisible characters (U+200B, U+200D, U+2060-U+2064, U+FEFF,
 *   U+180E, U+00AD) are removed; ZWNJ (U+200C) is kept, as in sanitize.rs (Persian, Kurdish,
 *   Indic spelling);
 * - runs of spaces collapse, the ends are trimmed and the text is cut at `max` characters with
 *   an ellipsis (code points, so a surrogate pair is never split).
 */
const CONTROLS = /[\u0000-\u001f\u007f-\u009f]/g;
const INVISIBLE = /[\u202a-\u202e\u2066-\u2069\u200e\u200f\u061c\u200b\u200d\u2060-\u2064\ufeff\u180e\u00ad]/g;

export function displayText(value: unknown, max = 200): string {
  if (value === null || value === undefined) return '';
  let s = String(value).replace(CONTROLS, ' ').replace(INVISIBLE, '').replace(/\s+/g, ' ').trim();
  const chars = Array.from(s);
  if (chars.length > max) s = chars.slice(0, Math.max(1, max - 1)).join('') + '…';
  return s;
}

@Pipe({ name: 'displayText' })
export class DisplayTextPipe implements PipeTransform {
  transform(value: unknown, max = 200): string {
    return displayText(value, max);
  }
}

/** "now", "12 s ago", "4 min ago", "3 h ago", "yesterday", "3 days ago". */
export function ago(ms: number | null | undefined, now = Date.now()): string {
  if (!ms) return 'never';
  const s = Math.max(0, Math.round((now - ms) / 1000));
  if (s < 5) return 'now';
  if (s < 60) return `${s} s ago`;
  const m = Math.round(s / 60);
  if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h} h ago`;
  const d = Math.round(h / 24);
  return d === 1 ? 'yesterday' : `${d} days ago`;
}

/** Elapsed time for running agents: "45s", "4m", "2h 5m". */
export function elapsed(ms: number | null | undefined, now = Date.now()): string {
  if (!ms) return '';
  const s = Math.max(0, Math.floor((now - ms) / 1000));
  if (s < 60) return `${s}s`;
  const m = Math.floor(s / 60);
  if (m < 60) return `${m}m`;
  const h = Math.floor(m / 60);
  return `${h}h ${m % 60}m`;
}

/** "08:41" for a countdown. */
export function mmss(ms: number): string {
  const s = Math.max(0, Math.ceil(ms / 1000));
  return `${String(Math.floor(s / 60)).padStart(2, '0')}:${String(s % 60).padStart(2, '0')}`;
}

/** The last path component of a folder, for a space without a name. */
export function basename(path: string | null | undefined): string {
  if (!path) return '';
  const p = path.replace(/[\\/]+$/, '');
  return p.slice(Math.max(p.lastIndexOf('/'), p.lastIndexOf('\\')) + 1);
}
