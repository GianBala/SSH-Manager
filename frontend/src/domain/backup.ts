import { localized, tr } from './i18n';

export interface BackupCount {
  hosts: number;
  keys: number;
  snippets: number;
  tunnels: number;
}

const list = localized((locale) => new Intl.ListFormat(locale, { type: 'conjunction' }));

/** "2 hosts, 1 chave e 3 snippets". Vazio se não há nada. */
export function countText({ hosts, keys, snippets, tunnels }: BackupCount): string {
  const parts = [
    hosts && (hosts === 1 ? tr('1 host') : tr('{0} hosts', hosts)),
    keys && (keys === 1 ? tr('1 chave') : tr('{0} chaves', keys)),
    snippets && (snippets === 1 ? tr('1 snippet') : tr('{0} snippets', snippets)),
    tunnels && (tunnels === 1 ? tr('1 túnel') : tr('{0} túneis', tunnels)),
  ];
  return list().format(parts.filter((part) => typeof part === 'string'));
}
