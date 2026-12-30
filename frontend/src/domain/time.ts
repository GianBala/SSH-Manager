import { localized, tr } from './i18n';

const relative = localized((locale) => new Intl.RelativeTimeFormat(locale, { numeric: 'auto' }));
const date = localized((locale) => new Intl.DateTimeFormat(locale, { dateStyle: 'medium' }));

/** "agora", "há 12 minutos", "ontem"; depois de um mês, a data. */
export function since(seconds: number, now = Date.now() / 1000): string {
  const elapsed = Math.max(0, now - seconds);
  if (elapsed < 60) return tr('agora');
  if (elapsed < 3600) return relative().format(-Math.floor(elapsed / 60), 'minute');
  if (elapsed < 86_400) return relative().format(-Math.floor(elapsed / 3600), 'hour');
  if (elapsed < 30 * 86_400) return relative().format(-Math.floor(elapsed / 86_400), 'day');
  return day(seconds);
}

/** Tempo decorrido, com as duas maiores unidades: "12 s", "47 min", "2 h 5 min". */
export function duration(milliseconds: number): string {
  const seconds = Math.max(0, Math.floor(milliseconds / 1000));
  const minutes = Math.floor(seconds / 60) % 60;
  const hours = Math.floor(seconds / 3600);
  if (hours) return minutes ? `${hours} h ${minutes} min` : `${hours} h`;
  return minutes ? `${minutes} min` : `${seconds} s`;
}

/** Data e hora locais em um formato que ordena bem e serve em nomes de arquivo. */
export function stamp(date: Date): string {
  const two = (n: number) => String(n).padStart(2, '0');
  const day = [date.getFullYear(), two(date.getMonth() + 1), two(date.getDate())].join('-');
  return `${day} ${two(date.getHours())}h${two(date.getMinutes())}`;
}

export const day = (seconds: number) => date().format(seconds * 1000);
