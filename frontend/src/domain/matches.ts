const plain = (text: string) => text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();

/** Diz se todas as palavras da busca aparecem no texto, sem diferenciar acentos e maiúsculas. */
export function matches(query: string, text: string): boolean {
  const target = plain(text);
  return plain(query).split(/\s+/).every((word) => target.includes(word));
}
