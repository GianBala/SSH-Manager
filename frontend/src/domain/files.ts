import { fromBackend } from './backend-text';
import { localized, tr } from './i18n';
export interface Entry {
  name: string;
  /** Em um link, o tipo é o do destino. `other` é um dispositivo ou um link quebrado. */
  kind: 'file' | 'folder' | 'other';
  link: boolean;
  size: number;
  /** Milissegundos desde 1970. */
  modified: number | null;
  /** Permissões do Unix; `null` no Windows. */
  mode: number | null;
  hidden: boolean;
}

export interface Listing {
  path: string;
  parent: string | null;
  entries: Entry[];
}

/** A primeira pasta de um servidor. */
export interface Start {
  listing: Listing;
  /** A pasta pedida não abriu, e esta é a pessoal. */
  fallback: boolean;
}

export type OnConflict = 'replace' | 'keepBoth' | 'skip';

/** `from` e `to` são sessões abertas em servidores ou, com `null`, este computador. */
export interface TransferRequest {
  from: number | null;
  to: number | null;
  sources: string[];
  folder: string;
  onConflict: OnConflict;
}

export interface Transfer {
  id: number;
  from: number | null;
  to: number | null;
  /** Primeiro item, e quantos foram pedidos. */
  name: string;
  items: number;
  folder: string;
  state: 'preparing' | 'running' | 'done' | 'cancelled' | 'failed';
  totalBytes: number;
  doneBytes: number;
  totalFiles: number;
  doneFiles: number;
  skipped: number;
  failedFiles: number;
  error: string | null;
}

/** Um arquivo do servidor aberto no editor deste computador. */
export interface Edit {
  id: number;
  name: string;
  path: string;
  /** Há algo salvo que ainda não foi enviado. */
  changed: boolean;
}

const collator = localized((locale) => new Intl.Collator(locale, { numeric: true, sensitivity: 'base' }));

export interface FileOrder {
  by: 'name' | 'modified';
  descending: boolean;
}

/** Ordem ao clicar em um título: o já escolhido inverte, e datas começam pela mais recente. */
export const nextOrder = (now: FileOrder, by: FileOrder['by']): FileOrder =>
  now.by === by ? { by, descending: !now.descending } : { by, descending: by === 'modified' };

/** Pastas primeiro, e os números na ordem que se espera: "foto 2" antes de "foto 10". */
export function arrange(entries: Entry[], showHidden: boolean, { by, descending }: FileOrder): Entry[] {
  const direction = descending ? -1 : 1;
  const order = collator();
  const byName = (a: Entry, b: Entry) => order.compare(a.name, b.name);
  const compare = (a: Entry, b: Entry) => {
    if (by === 'name') return direction * byName(a, b);
    // Sem data vai para o fim nos dois sentidos.
    if (a.modified === null || b.modified === null) return Number(a.modified === null) - Number(b.modified === null) || byName(a, b);
    return direction * (a.modified - b.modified) || byName(a, b);
  };
  return entries
    .filter((e) => showHidden || !e.hidden)
    .sort((a, b) => Number(b.kind === 'folder') - Number(a.kind === 'folder') || compare(a, b));
}

/** Algo achado em uma busca, e a pasta em que está. */
export interface Found {
  folder: string;
  entry: Entry;
}

export type SearchEvent =
  | { kind: 'found'; found: Found[]; folders: number; unread: number }
  /** Sempre a última. `limited` quando há mais resultados do que os entregues. */
  | { kind: 'ended'; end: 'complete' | 'limited' | 'cancelled' | 'failed'; error: string | null };

export interface NameSearch {
  text: string;
  /** Pasta em que a busca começou. */
  folder: string;
  found: Found[];
  folders: number;
  /** Pastas que não puderam ser lidas. */
  unread: number;
  end: (SearchEvent & { kind: 'ended' })['end'] | null;
  error: string | null;
}

export const advance = (search: NameSearch, event: SearchEvent): NameSearch =>
  event.kind === 'found'
    ? { ...search, found: event.found.length ? [...search.found, ...event.found] : search.found, folders: event.folders, unread: event.unread }
    : { ...search, end: event.end, error: event.error };

const integer = localized((locale) => new Intl.NumberFormat(locale));
const count = (n: number) => integer().format(n);

export function searchText({ found, folders, unread, end, error }: NameSearch): string {
  const results = !found.length ? tr('Nada encontrado') : found.length === 1 ? tr('1 resultado') : tr('{0} resultados', count(found.length));
  const ignored = !unread ? '' : `. ${unread === 1 ? tr('1 pasta não pôde ser lida') : tr('{0} pastas não puderam ser lidas', count(unread))}`;
  const soFar = found.length ? results : tr('nada ainda');
  switch (end) {
    case null: return folders === 1 ? tr('Buscando em 1 pasta, {0}', soFar) : tr('Buscando em {0} pastas, {1}', count(folders), soFar);
    case 'limited': return tr('Só os primeiros {0}. Detalhe mais a busca', count(found.length));
    case 'cancelled': return tr('Interrompida, {0}', found.length ? results : tr('nada até aqui'));
    case 'failed': return tr('Interrompida: {0}', fromBackend(error ?? ''));
    case 'complete': return results + ignored;
  }
}

/** Caminho de `folder` a partir de `from`, que a contém. Vazio se forem a mesma. */
export const below = (from: string, folder: string) =>
  folder.startsWith(from) ? folder.slice(from.length).replace(/^[/\\]/, '') : folder;

/** Caminho de algo dentro de uma pasta de qualquer um dos sistemas. */
export function childPath(folder: string, name: string): string {
  // No Windows, as unidades de disco ficam em uma pasta sem nome.
  if (!folder) return name;
  const separator = folder.startsWith('/') ? '/' : '\\';
  return folder.endsWith(separator) ? folder + name : folder + separator + name;
}

const units = ['kB', 'MB', 'GB', 'TB'];
const decimal = localized((locale) => new Intl.NumberFormat(locale, { maximumFractionDigits: 1 }));
const whole = localized((locale) => new Intl.NumberFormat(locale, { maximumFractionDigits: 0 }));

export function sizeText(bytes: number): string {
  if (bytes < 1000) return `${bytes} B`;
  let value = bytes;
  let unit = -1;
  // O limite é o que seria escrito como 1.000 depois do arredondamento.
  do {
    value /= 1000;
    unit++;
  } while (value >= 999.5 && unit < units.length - 1);
  return `${(value < 10 ? decimal : whole)().format(value)} ${units[unit]}`;
}

/** `rwxr-xr-x` */
export const modeText = (mode: number): string =>
  Array.from({ length: 9 }, (_, i) => (mode & (0o400 >> i) ? 'rwx'.charAt(i % 3) : '-')).join('');

/** Os três ou quatro dígitos usados com o `chmod`. */
export const modeDigits = (mode: number): string => mode.toString(8).padStart(3, '0');

export const isMoving = ({ state }: Transfer) => state === 'preparing' || state === 'running';

/** De 0 a 1. Arquivos vazios contam pelo número deles. */
export function progress(t: Transfer): number {
  if (t.state === 'done') return 1;
  if (t.state === 'preparing') return 0;
  const part = t.totalBytes ? t.doneBytes / t.totalBytes : t.totalFiles ? t.doneFiles / t.totalFiles : 0;
  return Math.min(1, part);
}

export const transferName = ({ name, items }: Transfer) =>
  items > 1 ? tr('{0} e mais {1}', name, items - 1) : name;

export function transferText(t: Transfer): string {
  const files = t.totalFiles > 1 ? tr(', {0} de {1} arquivos', t.doneFiles, t.totalFiles) : '';
  switch (t.state) {
    case 'preparing': return t.totalFiles ? tr('Preparando {0} arquivos', t.totalFiles) : tr('Preparando');
    case 'running': return tr('{0}% de {1}{2}', Math.floor(progress(t) * 100), sizeText(t.totalBytes), files);
    case 'cancelled': return tr('Cancelada');
    case 'failed': {
      const error = fromBackend(t.error ?? '');
      return t.failedFiles > 1 ? tr('{0} falharam. {1}', t.failedFiles, error) : tr('Falhou: {0}', error);
    }
    case 'done': {
      if (!t.totalFiles && !t.skipped && t.items) return tr('Concluída');
      const skipped = t.skipped === 1 ? tr(', 1 item especial ignorado') : t.skipped ? tr(', {0} itens especiais ignorados', t.skipped) : '';
      return tr('Concluída, {0}{1}', sizeText(t.totalBytes), skipped);
    }
  }
}
