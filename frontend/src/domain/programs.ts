import type { Text } from './i18n';

/** Um programa deste computador. Com `path` vazio, é o padrão do sistema. */
export interface Program {
  name: string;
  /** Executável ou, no Linux, um atalho `.desktop`. */
  path: string;
}

export interface InstalledProgram extends Program {
  /** O sistema o isola, e ele pode não enxergar os arquivos abertos por aqui. */
  confined: boolean;
}

export interface ProgramList {
  /** Os que declaram abrir o tipo de arquivo pedido. */
  suited: InstalledProgram[];
  others: InstalledProgram[];
}

export const groupIds = ['text', 'image', 'pdf', 'media', 'document'] as const;
export type GroupId = (typeof groupIds)[number];

/** Definido no backend, que decide o que é seguro abrir pelo padrão do sistema. */
export interface FileGroup {
  id: GroupId;
  extensions: string[];
  /** Sem um programa escolhido, abre no padrão do sistema, e não em um editor de texto. */
  opensByDefault: boolean;
}

/** O que o usuário escolheu. A extensão vale mais que o grupo. */
export interface ProgramChoices {
  groups: Partial<Record<GroupId, Program>>;
  extensions: Record<string, Program>;
}

export const groupNames: Record<GroupId, { name: Text; detail: Text }> = {
  text: { name: 'Textos e códigos', detail: 'E formatos sem um grupo próprio' },
  image: { name: 'Imagens', detail: 'PNG, JPG, GIF, WebP, SVG e outras' },
  pdf: { name: 'PDF', detail: 'Documentos em PDF' },
  media: { name: 'Áudio e vídeo', detail: 'MP4, MKV, MP3, WAV e outros' },
  document: { name: 'Documentos e planilhas', detail: 'Word, Excel, LibreOffice, CSV e outros' },
};

/** Em minúsculas e sem o ponto. `.bashrc` não tem extensão. */
export function extensionOf(name: string): string | null {
  const dot = name.lastIndexOf('.');
  return dot > 0 && dot < name.length - 1 ? name.slice(dot + 1).toLowerCase() : null;
}

/** Entende `.svg`, `svg` e `*.SVG`. `null` se não for uma extensão. */
export function parseExtension(text: string): string | null {
  const extension = text.trim().replace(/^\*?\./, '').toLowerCase();
  return /^[^\s./\\*?]{1,20}$/.test(extension) ? extension : null;
}

export function groupOf(extension: string | null, groups: FileGroup[]): FileGroup | undefined {
  return groups.find((g) => extension !== null && g.extensions.includes(extension)) ?? groups.find((g) => g.id === 'text');
}

/** O que abre um arquivo quando nada foi escolhido. O nome é traduzido só ao ser mostrado. */
export const standard = (opensByDefault: boolean): Program => ({
  name: (opensByDefault ? 'Programa padrão do sistema' : 'Editor de texto do sistema') satisfies Text,
  path: '',
});

export function programFor(name: string, choices: ProgramChoices, groups: FileGroup[]): Program {
  const extension = extensionOf(name);
  const group = groupOf(extension, groups);
  const exception = extension !== null && Object.hasOwn(choices.extensions, extension) ? choices.extensions[extension] : undefined;
  return exception ?? (group && choices.groups[group.id]) ?? standard(group?.opensByDefault ?? false);
}

/** Nome para um executável escolhido pelo caminho. */
export function programAt(path: string): Program {
  const file = path.split(/[/\\]/).at(-1) || path;
  return { name: file.replace(/\.(exe|desktop)$/i, ''), path };
}
