export interface BackupCount {
  hosts: number;
  keys: number;
  snippets: number;
  tunnels: number;
}

const list = new Intl.ListFormat('pt-BR', { type: 'conjunction' });

/** "2 hosts, 1 chave e 3 snippets". Vazio se não há nada. */
export function countText({ hosts, keys, snippets, tunnels }: BackupCount): string {
  const parts: [number, string, string][] = [
    [hosts, 'host', 'hosts'],
    [keys, 'chave', 'chaves'],
    [snippets, 'snippet', 'snippets'],
    [tunnels, 'túnel', 'túneis'],
  ];
  return list.format(parts.filter(([n]) => n > 0).map(([n, one, many]) => `${n} ${n === 1 ? one : many}`));
}
