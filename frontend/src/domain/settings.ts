export type AppTheme = 'auto' | 'light' | 'dark';

export const terminalThemes = ['preto', 'papel', 'grafite', 'ameixa'] as const;
export type TerminalThemeId = (typeof terminalThemes)[number];

export interface Settings {
  appTheme: AppTheme;
  terminalTheme: TerminalThemeId;
  /** Nome da fonte do terminal. Vazio usa a que vem com o aplicativo. */
  fontFamily: string;
  fontSize: number;
  /** Programa que abre os arquivos remotos. Vazio usa o editor de texto do sistema. */
  editor: string;
}

export const FONT_SIZE = { min: 9, standard: 14, max: 28 };

export const defaults: Settings = {
  appTheme: 'auto',
  terminalTheme: 'preto',
  fontFamily: '',
  fontSize: FONT_SIZE.standard,
  editor: '',
};

export const limitFontSize = (size: number) =>
  Math.min(FONT_SIZE.max, Math.max(FONT_SIZE.min, Math.round(size)));

const oneOf = <T extends string>(options: readonly T[], value: unknown, fallback: T): T =>
  options.includes(value as T) ? (value as T) : fallback;

/** Lê o que foi gravado. Um valor ausente ou desconhecido volta ao padrão, sem perder os demais. */
export function parseSettings(text: string | null): Settings {
  let saved: Record<string, unknown> = {};
  try {
    const parsed: unknown = JSON.parse(text ?? '{}');
    if (typeof parsed === 'object' && parsed !== null) saved = parsed as Record<string, unknown>;
  } catch {
    // Preferências ilegíveis não podem impedir o aplicativo de abrir.
  }
  return {
    appTheme: oneOf(['auto', 'light', 'dark'], saved.appTheme, defaults.appTheme),
    terminalTheme: oneOf(terminalThemes, saved.terminalTheme, defaults.terminalTheme),
    fontFamily: typeof saved.fontFamily === 'string' ? saved.fontFamily : defaults.fontFamily,
    fontSize: typeof saved.fontSize === 'number' ? limitFontSize(saved.fontSize) : defaults.fontSize,
    editor: typeof saved.editor === 'string' ? saved.editor : defaults.editor,
  };
}
