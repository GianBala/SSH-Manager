const plain = (text: string) => text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();

/** Diz se todas as palavras da busca aparecem no texto, sem diferenciar acentos e maiúsculas. */
export function matches(query: string, text: string): boolean {
  const target = plain(text);
  return plain(query).split(/\s+/).every((word) => target.includes(word));
}

/** Busca pelo nome de um arquivo. Com `*` ou `?`, a busca descreve o nome inteiro. */
export function matchesName(query: string, name: string): boolean {
  const text = query.trim();
  if (!/[*?]/.test(text)) return matches(text, name);
  const pattern = plain(text)
    .replace(/[.+^${}()|[\]\\]/g, '\\$&')
    .replace(/\*+/g, '.*')
    .replace(/\?/g, '.');
  return new RegExp(`^${pattern}$`, 'su').test(plain(name));
}
