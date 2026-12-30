import type { ITheme } from '@xterm/xterm';
import type { TerminalThemeId } from '../domain/settings';

export interface TerminalTheme {
  name: string;
  scheme: 'light' | 'dark';
  /** Cores da janela em volta do terminal, para ela acompanhar o tema. */
  window: { bg: string; panel: string; raised: string; line: string; ink: string; dim: string };
  colors: ITheme;
  /** Fundo dos trechos encontrados em uma busca. O atual usa `selectionInactiveBackground`. */
  match: string;
}

const bright = {
  red: '#ff9c86', green: '#a5d490', yellow: '#f4dc4f', blue: '#8cc7f0', magenta: '#e3a6d3', cyan: '#86d5d0', white: '#d8d8dc',
  brightRed: '#ffb8a7', brightGreen: '#c0e6af', brightYellow: '#fbeb99', brightBlue: '#b5dcf8', brightMagenta: '#f1c8e6', brightCyan: '#b0e8e4', brightWhite: '#ffffff',
};
const deep = {
  red: '#b3321f', green: '#3c6e1f', yellow: '#8a5a00', blue: '#0b5f8a', magenta: '#8a3d78', cyan: '#0a6b66', white: '#8d8a84',
  brightRed: '#c9442f', brightGreen: '#4d8729', brightYellow: '#a26c05', brightBlue: '#1676a8', brightMagenta: '#a34f90', brightCyan: '#15827c', brightWhite: '#5c5a55',
};

function theme(name: string, scheme: 'light' | 'dark', [bg, panel, raised, line, ink, dim]: [string, string, string, string, string, string]): TerminalTheme {
  const dark = scheme === 'dark';
  const cursor = dark ? '#f4dc4f' : ink;
  return {
    name,
    scheme,
    window: { bg, panel, raised, line, ink, dim },
    colors: {
      background: bg, foreground: ink, cursor, cursorAccent: bg,
      selectionInactiveBackground: dark ? '#a85f00' : '#ffb938',
      selectionBackground: dark ? '#f4dc4f4d' : '#16161833',
      black: dark ? line : ink, brightBlack: dim,
      ...(dark ? bright : deep),
    },
    match: dark ? '#5e5620' : '#f7e9a0',
  };
}

export const themes: Record<TerminalThemeId, TerminalTheme> = {
  preto: theme('Preto', 'dark', ['#0c0c0d', '#161618', '#252529', '#35353a', '#ededf0', '#a8a8b0']),
  papel: theme('Papel', 'light', ['#fdfcfa', '#f3f2ef', '#e6e4e0', '#d2cfc9', '#1f1e1c', '#5c5a55']),
  grafite: theme('Grafite', 'dark', ['#1b1c1f', '#24262a', '#30333a', '#3d414a', '#ececef', '#adb1ba']),
  ameixa: theme('Ameixa', 'dark', ['#25131f', '#301a29', '#42273a', '#55364b', '#f7e8f0', '#cba9bd']),
};

export const BUILT_IN_FONT = 'JetBrains Mono Variable';

/** Fontes de código comuns no Windows e no Linux; só aparecem as que estiverem instaladas. */
const KNOWN_FONTS = [
  'Cascadia Mono', 'Cascadia Code', 'Consolas', 'Fira Code', 'Fira Mono', 'Hack', 'IBM Plex Mono',
  'Source Code Pro', 'Ubuntu Mono', 'Ubuntu Sans Mono', 'DejaVu Sans Mono', 'Liberation Mono', 'Noto Sans Mono',
];

let installed: string[] | undefined;

/** Uma fonte existe se o texto muda de largura em relação às duas fontes de reserva. */
export function installedFonts(): string[] {
  if (installed) return installed;
  const context = document.createElement('canvas').getContext('2d');
  if (!context) return [];
  const width = (family: string) => {
    context.font = `72px ${family}`;
    return context.measureText('mmmmWWli10@').width;
  };
  const reserves = ['monospace', 'serif'];
  installed = KNOWN_FONTS.filter((font) => reserves.some((r) => width(`'${font}', ${r}`) !== width(r)));
  return installed;
}

export const fontStack = (family: string) =>
  [family, BUILT_IN_FONT].filter(Boolean).map((f) => `'${f.replace(/['\\]/g, '')}'`).join(', ') + ', ui-monospace, monospace';
