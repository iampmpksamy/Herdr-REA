/**
 * Shared preferences (M08 S12; contract data_model "Prefs allow-list"): the keys the Hub keeps,
 * what a valid value of each looks like (the same checks as rea_protocol::prefs; the Hub decides),
 * and how a typed value is read and shown. `null` means "not set": each desktop uses its own
 * default. Every other setting (zoom, font size, sounds, keys, window layout) stays on its device.
 */
export type PrefKind = 'theme' | 'appearance' | 'bool' | 'number' | 'font' | 'weight' | 'json';
export type PrefGroup = 'theme' | 'fonts' | 'terminal' | 'hub';

export interface PrefInfo {
  key: string;
  label: string;
  kind: PrefKind;
  group: PrefGroup;
  min?: number;
  max?: number;
  step?: number;
  hint: string;
}

export const PREF_INFO: PrefInfo[] = [
  { key: 'theme', label: 'Theme', kind: 'theme', group: 'theme', hint: 'A theme name (graphite, ink, moss, paper or one in themes/), or {"light": …, "dark": …}' },
  { key: 'appearance', label: 'Appearance', kind: 'appearance', group: 'theme', hint: 'Light or dark: the system’s, or one always' },
  { key: 'colors', label: 'Colours', kind: 'json', group: 'theme', hint: 'Theme colours by name, e.g. {"accent": "#ff8800"}' },
  { key: 'font', label: 'Terminal font', kind: 'font', group: 'fonts', hint: 'A font family name' },
  { key: 'font_weight', label: 'Font weight', kind: 'weight', group: 'fonts', min: 100, max: 900, step: 100, hint: '100 to 900' },
  { key: 'font_weight_bold', label: 'Bold font weight', kind: 'weight', group: 'fonts', min: 100, max: 900, step: 100, hint: '100 to 900' },
  { key: 'font_ligatures', label: 'Font ligatures', kind: 'bool', group: 'fonts', hint: 'Programming ligatures in terminal fonts' },
  { key: 'ui_font', label: 'Interface font', kind: 'font', group: 'fonts', hint: 'The panels’ font' },
  { key: 'terminal_line_height', label: 'Line height', kind: 'number', group: 'terminal', min: 0.8, max: 2, step: 0.05, hint: '0.8 to 2' },
  { key: 'terminal_cell_width', label: 'Cell width', kind: 'number', group: 'terminal', min: 0.8, max: 2, step: 0.05, hint: '0.8 to 2' },
  { key: 'copy_on_select', label: 'Copy on select', kind: 'bool', group: 'terminal', hint: 'Copy a mouse selection when the button is released' },
  { key: 'pane_scrollbars', label: 'Pane scrollbars', kind: 'bool', group: 'terminal', hint: 'A scroll thumb at a terminal pane’s edge' },
  { key: 'minimum_contrast', label: 'Minimum contrast', kind: 'number', group: 'terminal', min: 1, max: 21, step: 0.5, hint: '1 (program colours unchanged) to 21' },
  { key: 'favorites', label: 'Favourite spaces', kind: 'json', group: 'hub', hint: 'A list of "<machine_id>:<space_id>"; kept on the Hub only' },
];

export const PREF_GROUPS: { id: PrefGroup; title: string; about: string }[] = [
  { id: 'theme', title: 'Theme', about: 'A desktop applies these with Theme on under Settings › Ecosystem › Synchronization.' },
  { id: 'fonts', title: 'Fonts', about: 'A desktop applies these with Fonts on.' },
  { id: 'terminal', title: 'Terminal look', about: 'A desktop applies these with Terminal look on.' },
  { id: 'hub', title: 'On the Hub', about: 'Kept on the Hub for every browser and desktop; never written into a desktop’s settings.' },
];

export const PRESET_THEMES = ['graphite', 'ink', 'moss', 'paper'];

export const prefInfo = (key: string): PrefInfo | undefined => PREF_INFO.find((p) => p.key === key);

// rea_protocol::prefs::is_theme_name: a file name in any script (64 characters at most) with
// nothing sanitize strips (C0/C1 controls, bidi and invisible characters), none of
// / \ : * ? " < > |, no `..`, no leading or trailing dot or space, and no DOS device name.
const STRIPPED =
  '\\u0000-\\u001f\\u007f-\\u009f\\u00ad\\u0600-\\u0605\\u061c\\u06dd\\u070f\\u0890\\u0891\\u08e2\\u115f\\u1160\\u180e' +
  '\\u200b\\u200e\\u200f\\u2028\\u2029\\u202a-\\u202e\\u2060-\\u2064\\u2066-\\u206f\\u3164\\ufeff\\ufff9-\\ufffb\\uffa0' +
  '\\u{110bd}\\u{110cd}\\u{13430}-\\u{1343f}\\u{1bca0}-\\u{1bca3}\\u{1d173}-\\u{1d17a}\\u{e0000}-\\u{e007f}';
const THEME_CHARS = new RegExp(`^(?![. ])(?!.*\\.\\.)[^${STRIPPED}/\\\\:*?"<>|]{1,64}(?<![. ])$`, 'u');
const DEVICE_NAME = /^(con|prn|aux|nul|conin\$|conout\$|com[0-9¹²³]|lpt[0-9¹²³])$/i;
export const isThemeName = (s: string): boolean => THEME_CHARS.test(s) && !DEVICE_NAME.test(s.split('.')[0].replace(/[ .]+$/, ''));
// rea_protocol::prefs::is_font_name: 1 to 128 characters, not only spaces, with nothing sanitize
// strips (the same STRIPPED class; review S12 round 2: the font rule had only the controls and the
// bidi characters, so the Hub answered 422 for a name the page let through).
const FONT_STRIPPED = new RegExp(`[${STRIPPED}]`, 'u');
export const isFontName = (v: unknown): boolean => typeof v === 'string' && v.trim().length > 0 && [...v].length <= 128 && !FONT_STRIPPED.test(v);
const HEX = /^#([0-9a-fA-F]{6}|[0-9a-fA-F]{8})$/;
const COLOR_NAME = /^[a-z][a-z0-9_]{0,63}$/;
const SPACE_REF = /^mc_[0-9a-hjkmnp-tv-z]{26}:[A-Za-z0-9_.:-]{1,80}$/;

/** Whether `v` is a value the desktop accepts for `key` (`null`: not set). */
export function validPref(key: string, v: unknown): boolean {
  if (key === 'favorites') return Array.isArray(v) && v.length <= 500 && v.every((x) => typeof x === 'string' && SPACE_REF.test(x)) && new Set(v).size === v.length;
  if (v === null) return !!prefInfo(key);
  switch (key) {
    case 'theme':
      if (typeof v === 'string') return isThemeName(v);
      return !!v && typeof v === 'object' && !Array.isArray(v) && Object.keys(v).length === 2 && ['light', 'dark'].every((k) => typeof (v as any)[k] === 'string' && isThemeName((v as any)[k]));
    case 'appearance':
      return v === 'system' || v === 'light' || v === 'dark';
    case 'colors':
      return !!v && typeof v === 'object' && !Array.isArray(v) && Object.keys(v).length <= 256 && Object.entries(v).every(([k, c]) => COLOR_NAME.test(k) && typeof c === 'string' && HEX.test(c));
    case 'font':
    case 'ui_font':
      return isFontName(v);
    case 'font_weight':
    case 'font_weight_bold':
      return Number.isInteger(v) && (v as number) >= 100 && (v as number) <= 900;
    case 'font_ligatures':
    case 'copy_on_select':
    case 'pane_scrollbars':
      return typeof v === 'boolean';
    case 'terminal_line_height':
    case 'terminal_cell_width':
      return typeof v === 'number' && Number.isFinite(v) && v >= 0.8 && v <= 2;
    case 'minimum_contrast':
      return typeof v === 'number' && Number.isFinite(v) && v >= 1 && v <= 21;
    default:
      return false;
  }
}

/** Reads what the person typed or picked for `key`: an empty field is "not set" (null). */
export function parsePref(key: string, raw: string): { ok: true; value: unknown } | { ok: false; error: string } {
  const info = prefInfo(key);
  if (!info) return { ok: false, error: `${key} is not shared` };
  const t = raw.trim();
  let value: unknown;
  if (t === '') value = info.kind === 'json' && key === 'favorites' ? [] : null;
  else
    switch (info.kind) {
      case 'bool':
        value = t === 'true' || t === 'on' ? true : t === 'false' || t === 'off' ? false : t;
        break;
      case 'number':
      case 'weight':
        value = Number(t);
        break;
      case 'json':
        try {
          value = JSON.parse(t);
        } catch {
          return { ok: false, error: `${info.label}: not valid JSON` };
        }
        break;
      case 'theme':
        if (t.startsWith('{')) {
          try {
            value = JSON.parse(t);
          } catch {
            return { ok: false, error: `${info.label}: not valid JSON` };
          }
        } else value = t;
        break;
      default:
        value = t;
    }
  return validPref(key, value) ? { ok: true, value } : { ok: false, error: `${info.label}: ${info.hint}` };
}

/** A value as the person reads it. */
export function prefText(key: string, v: unknown): string {
  if (v === null || v === undefined) return key === 'favorites' ? 'None' : 'Not set · each desktop’s own';
  const info = prefInfo(key);
  if (info?.kind === 'bool') return v ? 'On' : 'Off';
  if (typeof v === 'string') return v;
  if (key === 'favorites' && Array.isArray(v)) return v.length ? `${v.length} space${v.length === 1 ? '' : 's'}` : 'None';
  return JSON.stringify(v);
}

/** The value as the editor starts from it (empty: not set). */
export function prefInput(key: string, v: unknown): string {
  if (v === null || v === undefined) return '';
  if (typeof v === 'string') return v;
  if (typeof v === 'boolean') return v ? 'true' : 'false';
  return JSON.stringify(v);
}
