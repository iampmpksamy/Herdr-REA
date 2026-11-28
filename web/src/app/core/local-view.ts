/**
 * Per-browser UI view state only (the last view, a focused or zoomed pane, a dismissed hint):
 * never a secret, a token, terminal output or anything a person typed. Every access is guarded,
 * since storage can be missing or throw (private windows, blocked site data); the app works
 * without it.
 */
const KEY = 'rea.view.v1';

type View = Record<string, string | number | boolean | null>;

function read(): View {
  try {
    const v = JSON.parse(localStorage.getItem(KEY) ?? '{}');
    return v && typeof v === 'object' && !Array.isArray(v) ? v : {};
  } catch {
    return {};
  }
}

export function viewGet<T extends string | number | boolean>(key: string): T | null {
  const v = read()[key];
  return v === undefined ? null : (v as T | null);
}

export function viewSet(key: string, value: string | number | boolean | null): void {
  try {
    const v = read();
    if (value === null) delete v[key];
    else v[key] = value;
    // A bounded store: the oldest focus/zoom entries go when it grows.
    const keys = Object.keys(v);
    if (keys.length > 200) for (const k of keys.slice(0, keys.length - 200)) delete v[k];
    localStorage.setItem(KEY, JSON.stringify(v));
  } catch {}
}

export function viewClear(): void {
  try {
    localStorage.removeItem(KEY);
  } catch {}
}
