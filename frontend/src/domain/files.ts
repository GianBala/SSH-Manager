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

/** Pastas primeiro, e os números na ordem que se espera: "foto 2" antes de "foto 10". */
export const arrange = (entries: Entry[], showHidden: boolean): Entry[] =>
  entries
    .filter((e) => showHidden || !e.hidden)
    .sort((a, b) => Number(b.kind === 'folder') - Number(a.kind === 'folder') || order.compare(a.name, b.name));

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
