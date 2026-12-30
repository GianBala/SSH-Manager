const relative = new Intl.RelativeTimeFormat('pt-BR', { numeric: 'auto' });
const date = new Intl.DateTimeFormat('pt-BR', { dateStyle: 'medium' });

/** "agora", "há 12 minutos", "ontem"; depois de um mês, a data. */
export function since(seconds: number, now = Date.now() / 1000): string {
  const elapsed = Math.max(0, now - seconds);
  if (elapsed < 60) return 'agora';
  if (elapsed < 3600) return relative.format(-Math.floor(elapsed / 60), 'minute');
  if (elapsed < 86_400) return relative.format(-Math.floor(elapsed / 3600), 'hour');
  if (elapsed < 30 * 86_400) return relative.format(-Math.floor(elapsed / 86_400), 'day');
  return day(seconds);
}

export const day = (seconds: number) => date.format(seconds * 1000);
