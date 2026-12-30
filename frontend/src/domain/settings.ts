import type { FileOrder } from './files';
import { type Language, languages } from './i18n';
import { groupIds, parseExtension, type Program, programAt, type ProgramChoices } from './programs';

/** `auto` acompanha o sistema. */
export type LanguageChoice = 'auto' | Language;
export type AppTheme = 'auto' | 'light' | 'dark';

export const terminalThemes = ['preto', 'papel', 'grafite', 'ameixa'] as const;
export type TerminalThemeId = (typeof terminalThemes)[number];

export interface Settings {
  language: LanguageChoice;
  appTheme: AppTheme;
  terminalTheme: TerminalThemeId;
  /** Nome da fonte do terminal. Vazio usa a que vem com o aplicativo. */
  fontFamily: string;
  fontSize: number;
  fileOrder: FileOrder;
  /** O que abre cada tipo de arquivo. */
  programs: ProgramChoices;
}

export const FONT_SIZE = { min: 9, standard: 14, max: 28 };

export const defaults: Settings = {
  language: 'auto',
  appTheme: 'auto',
  terminalTheme: 'preto',
  fontFamily: '',
  fontSize: FONT_SIZE.standard,
  fileOrder: { by: 'name', descending: false },
  programs: { groups: {}, extensions: {} },
};

export const limitFontSize = (size: number) =>
  Math.min(FONT_SIZE.max, Math.max(FONT_SIZE.min, Math.round(size)));

const oneOf = <T extends string>(options: readonly T[], value: unknown, fallback: T): T =>
  options.includes(value as T) ? (value as T) : fallback;

type Loose = Record<string, unknown>;
const asObject = (value: unknown): Loose => (typeof value === 'object' && value !== null ? (value as Loose) : {});

function asProgram(value: unknown): Program | null {
  const { name, path } = asObject(value);
  return typeof name === 'string' && typeof path === 'string' ? { name, path } : null;
}

function parsePrograms(saved: Loose): ProgramChoices {
  const programs = asObject(saved.programs);
  const groups = asObject(programs.groups);
  const choices: ProgramChoices = { groups: {}, extensions: {} };
  for (const id of groupIds) {
    const program = asProgram(groups[id]);
    if (program?.path) choices.groups[id] = program;
  }
  for (const [extension, value] of Object.entries(asObject(programs.extensions))) {
    const program = asProgram(value);
    if (program && parseExtension(extension) === extension) choices.extensions[extension] = program;
  }
  // Até a versão 1.0 havia um só editor, para qualquer arquivo.
  if (!saved.programs && typeof saved.editor === 'string' && saved.editor) choices.groups.text = programAt(saved.editor);
  return choices;
}

/** Lê o que foi gravado. Um valor ausente ou desconhecido volta ao padrão, sem perder os demais. */
export function parseSettings(text: string | null): Settings {
  let saved: Loose = {};
  try {
    saved = asObject(JSON.parse(text ?? '{}'));
  } catch {
    // Preferências ilegíveis não podem impedir o aplicativo de abrir.
  }
  const fileOrder = asObject(saved.fileOrder);
  return {
    language: oneOf(['auto', ...languages], saved.language, defaults.language),
    appTheme: oneOf(['auto', 'light', 'dark'], saved.appTheme, defaults.appTheme),
    terminalTheme: oneOf(terminalThemes, saved.terminalTheme, defaults.terminalTheme),
    fontFamily: typeof saved.fontFamily === 'string' ? saved.fontFamily : defaults.fontFamily,
    fontSize: typeof saved.fontSize === 'number' ? limitFontSize(saved.fontSize) : defaults.fontSize,
    fileOrder: { by: oneOf(['name', 'modified'], fileOrder.by, defaults.fileOrder.by), descending: fileOrder.descending === true },
    programs: parsePrograms(saved),
  };
}
