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

export type Direction = 'upload' | 'download';
export type OnConflict = 'replace' | 'keepBoth' | 'skip';

export interface TransferRequest {
  session: number;
  direction: Direction;
  sources: string[];
  folder: string;
  onConflict: OnConflict;
}

export interface Transfer {
  id: number;
  session: number;
  direction: Direction;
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

const order = new Intl.Collator('pt-BR', { numeric: true, sensitivity: 'base' });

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

const count = new Intl.NumberFormat('pt-BR');
const several = (n: number, one: string, many: string) => `${count.format(n)} ${n === 1 ? one : many}`;

export function searchText({ found, folders, unread, end, error }: NameSearch): string {
  const results = found.length ? several(found.length, 'resultado', 'resultados') : 'Nada encontrado';
  const ignored = unread ? `. ${several(unread, 'pasta não pôde ser lida', 'pastas não puderam ser lidas')}` : '';
  switch (end) {
    case null: return `Buscando em ${several(folders, 'pasta', 'pastas')}, ${found.length ? results : 'nada ainda'}`;
    case 'limited': return `Só os primeiros ${count.format(found.length)}. Detalhe mais a busca`;
    case 'cancelled': return `Interrompida, ${found.length ? results : 'nada até aqui'}`;
    case 'failed': return `Interrompida: ${error}`;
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
const decimal = new Intl.NumberFormat('pt-BR', { maximumFractionDigits: 1 });
const whole = new Intl.NumberFormat('pt-BR', { maximumFractionDigits: 0 });

export function sizeText(bytes: number): string {
  if (bytes < 1000) return `${bytes} B`;
  let value = bytes;
  let unit = -1;
  // O limite é o que seria escrito como 1.000 depois do arredondamento.
  do {
    value /= 1000;
    unit++;
  } while (value >= 999.5 && unit < units.length - 1);
  return `${(value < 10 ? decimal : whole).format(value)} ${units[unit]}`;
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
  items > 1 ? `${name} e mais ${items - 1}` : name;

export function transferText(t: Transfer): string {
  const files = t.totalFiles > 1 ? `, ${t.doneFiles} de ${t.totalFiles} arquivos` : '';
  switch (t.state) {
    case 'preparing': return t.totalFiles ? `Preparando ${t.totalFiles} arquivos` : 'Preparando';
    case 'running': return `${Math.floor(progress(t) * 100)}% de ${sizeText(t.totalBytes)}${files}`;
    case 'cancelled': return 'Cancelada';
    case 'failed':
      return t.failedFiles > 1 ? `${t.failedFiles} falharam. ${t.error}` : `Falhou: ${t.error}`;
    case 'done': {
      if (!t.totalFiles && !t.skipped && t.items) return 'Concluída';
      const skipped = t.skipped === 1 ? ', 1 item especial ignorado' : t.skipped ? `, ${t.skipped} itens especiais ignorados` : '';
      return `Concluída, ${sizeText(t.totalBytes)}${skipped}`;
    }
  }
}
