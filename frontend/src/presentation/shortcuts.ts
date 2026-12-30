export type Shortcut =
  | 'palette' | 'search' | 'copy' | 'paste' | 'zoomIn' | 'zoomOut' | 'zoomReset'
  | 'nextTab' | 'previousTab' | 'closePane' | 'split'
  /** Teclas do navegador embutido, como recarregar, que derrubariam as sessões. */
  | 'blocked';

const withControl: Record<string, Shortcut> = {
  k: 'palette', f: 'search', '=': 'zoomIn', '+': 'zoomIn', '-': 'zoomOut', '0': 'zoomReset', Tab: 'nextTab',
  r: 'blocked', p: 'blocked', g: 'blocked', j: 'blocked', s: 'blocked', u: 'blocked', o: 'blocked', h: 'blocked',
};
const withControlAndShift: Record<string, Shortcut> = {
  c: 'copy', v: 'paste', w: 'closePane', d: 'split', '+': 'zoomIn', Tab: 'previousTab',
  r: 'blocked', p: 'blocked', g: 'blocked', i: 'blocked', j: 'blocked',
};
const alone: Record<string, Shortcut> = { F3: 'blocked', F5: 'blocked', F7: 'blocked' };

export function shortcut(event: KeyboardEvent): Shortcut | null {
  if (event.altKey || event.metaKey) return null;
  const key = event.key.length === 1 ? event.key.toLowerCase() : event.key;
  const table = !event.ctrlKey ? alone : event.shiftKey ? withControlAndShift : withControl;
  return table[key] ?? null;
}
