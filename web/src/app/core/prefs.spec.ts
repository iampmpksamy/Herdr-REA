import { describe, expect, it } from 'vitest';
import { PREF_GROUPS, PREF_INFO, isFontName, isThemeName, parsePref, prefInput, prefText, validPref } from './prefs';

// The Hub's allow-list (rea_protocol wire_sync PREFS_FROM_SETTINGS + favorites).
const ALLOW = ['theme', 'appearance', 'colors', 'font', 'font_weight', 'font_weight_bold', 'font_ligatures', 'terminal_line_height', 'terminal_cell_width', 'ui_font', 'copy_on_select', 'pane_scrollbars', 'minimum_contrast', 'favorites'];
const LOCAL = ['zoom', 'core', 'font_size', 'sounds', 'option_as_alt', 'terminal_scroll_speed', 'telemetry', 'clipboard_write'];

describe('Shared preferences (S12)', () => {
  it('lists exactly the allow-listed keys, each in one group, device-local keys never', () => {
    expect(PREF_INFO.map((p) => p.key).sort()).toEqual([...ALLOW].sort());
    for (const p of PREF_INFO) expect(PREF_GROUPS.some((g) => g.id === p.group)).toBe(true);
    for (const k of LOCAL) expect(parsePref(k, '1').ok).toBe(false);
  });

  it('reads typed values and refuses what the desktop would not accept', () => {
    expect(parsePref('theme', ' paper ')).toEqual({ ok: true, value: 'paper' });
    expect(parsePref('theme', '{"light": "paper", "dark": "ink"}')).toEqual({ ok: true, value: { light: 'paper', dark: 'ink' } });
    expect(parsePref('theme', '../x').ok).toBe(false);
    expect(parsePref('theme', '{"light": "paper"}').ok).toBe(false);
    expect(parsePref('theme', '')).toEqual({ ok: true, value: null });
    expect(parsePref('appearance', 'dark')).toEqual({ ok: true, value: 'dark' });
    expect(parsePref('appearance', 'sepia').ok).toBe(false);
    expect(parsePref('font_ligatures', 'true')).toEqual({ ok: true, value: true });
    expect(parsePref('copy_on_select', 'false')).toEqual({ ok: true, value: false });
    expect(parsePref('font_weight', '600')).toEqual({ ok: true, value: 600 });
    expect(parsePref('font_weight', '650.5').ok).toBe(false);
    expect(parsePref('font_weight', '1000').ok).toBe(false);
    expect(parsePref('terminal_line_height', '1.25')).toEqual({ ok: true, value: 1.25 });
    expect(parsePref('terminal_line_height', '3').ok).toBe(false);
    expect(parsePref('minimum_contrast', '4.5')).toEqual({ ok: true, value: 4.5 });
    expect(parsePref('colors', '{"accent": "#ff8800"}')).toEqual({ ok: true, value: { accent: '#ff8800' } });
    expect(parsePref('colors', '{"accent": "orange"}').ok).toBe(false);
    expect(parsePref('colors', '{oops').ok).toBe(false);
    expect(parsePref('font', 'JetBrains Mono')).toEqual({ ok: true, value: 'JetBrains Mono' });
    expect(parsePref('font', 'Mono‮x').ok).toBe(false);
    const ref = 'mc_0123456789abcdefghjkmnpqrs:sp0123';
    expect(parsePref('favorites', JSON.stringify([ref]))).toEqual({ ok: true, value: [ref] });
    expect(parsePref('favorites', '')).toEqual({ ok: true, value: [] });
    expect(parsePref('favorites', JSON.stringify([ref, ref])).ok).toBe(false);
    expect(validPref('favorites', null)).toBe(false);
  });

  // Review S12 round 1: the same theme-name rule as rea_protocol::prefs::is_theme_name (any script).
  it('takes theme file names in any script and refuses what a file name or the Hub would not', () => {
    for (const ok of ['ink', 'atom-one-dark', 'Rosé Pine', 'Solarized (dark) v2', '東京 night', 'x'.repeat(64)]) expect(isThemeName(ok)).toBe(true);
    for (const bad of ['', '../x', 'a/b', 'a\\b', 'c:x', 'what?', 'a|b', 'x*', '<x>', 'say "hi"', '.hidden', 'trailing.', 'trailing ', ' leading', 'a..b', 'CON', 'com1.json', 'Lpt3', 'ink\u202ex', 'ink\u200b', 'tab\tname', 'x'.repeat(65)]) {
      expect(isThemeName(bad), bad).toBe(false);
    }
    expect(parsePref('theme', 'Rosé Pine')).toEqual({ ok: true, value: 'Rosé Pine' });
    expect(parsePref('theme', '{"light": "Rosé Pine Dawn", "dark": "Rosé Pine"}').ok).toBe(true);
  });

  // Review S12 round 2: the same font-name rule as rea_protocol::prefs::is_font_name (nothing
  // sanitize strips: the invisible characters and the tag block too, not only controls and bidi).
  it('refuses font names holding anything the Hub strips, for font and ui_font', () => {
    for (const ok of ['JetBrains Mono', 'Noto Sans 日本語', 'Fira Code Retina', 'x'.repeat(128), 'Zero\u200dJoiner', 'Non\u200cJoiner']) {
      expect(isFontName(ok), ok).toBe(true);
    }
    const hidden = ['\u2060', '\ufeff', '\u00ad', '\u{e0041}', '\u2064', '\u206a', '\u0600', '\ufff9', '\u115f', '\u3164', '\u200b', '\u202e', '\u0007', '\u0085', '\u2028'];
    const bad = ['', '   ', 'x'.repeat(129), ...hidden.map((c) => `Mo${c}no`)];
    for (const key of ['font', 'ui_font']) {
      for (const b of bad) {
        expect(validPref(key, b), `${key} ${JSON.stringify(b)}`).toBe(false);
        if (b.trim()) expect(parsePref(key, b).ok, `${key} ${JSON.stringify(b)}`).toBe(false);
      }
      expect(validPref(key, 12)).toBe(false);
      expect(parsePref(key, 'Geist')).toEqual({ ok: true, value: 'Geist' });
    }
  });

  it('shows not-set and typed values, and starts the editor from them', () => {
    expect(prefText('theme', null)).toMatch(/Not set/);
    expect(prefText('font_ligatures', true)).toBe('On');
    expect(prefText('favorites', [])).toBe('None');
    expect(prefText('colors', { accent: '#ff8800' })).toBe('{"accent":"#ff8800"}');
    expect(prefInput('theme', null)).toBe('');
    expect(prefInput('copy_on_select', false)).toBe('false');
    expect(prefInput('terminal_line_height', 1.2)).toBe('1.2');
  });
});
