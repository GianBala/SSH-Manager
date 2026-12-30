import { en } from './en';

export const languages = ['pt', 'en'] as const;
export type Language = (typeof languages)[number];

/** Texto da interface, em português. Um que falte no dicionário não compila. */
export type Text = keyof typeof en;

const locales: Record<Language, string> = { pt: 'pt-BR', en: 'en-US' };

let current: () => Language = () => 'pt';

/** De onde vem o idioma. A leitura acontece a cada texto, para a troca valer na hora. */
export const useLanguage = (read: () => Language) => void (current = read);

/** O idioma do sistema, ou inglês se ele não for um dos disponíveis. */
export const languageOf = (locale: string): Language => (/^pt\b/i.test(locale) ? 'pt' : 'en');

export const language = () => current();
export const locale = () => locales[current()];

const fill = (text: string, values: (string | number)[]) =>
  text.replace(/\{(\d)\}/g, (_, at: string) => String(values[Number(at)]));

/**
 * O texto no idioma escolhido, com `{0}`, `{1}`… no lugar dos valores. O que vem depois de `|`
 * só distingue textos iguais em português e diferentes em outro idioma.
 */
export const tr = (text: Text, ...values: (string | number)[]): string =>
  fill(current() === 'pt' ? text.replace(/\|.*$/, '') : en[text], values);

/** Para textos que podem ou não estar no dicionário, como o nome de um programa. */
export const trIfKnown = (text: string): string => (Object.hasOwn(en, text) ? tr(text as Text) : text);

/** Um formatador do `Intl` para cada idioma, criado no primeiro uso. */
export function localized<T>(create: (locale: string) => T): () => T {
  const made = new Map<string, T>();
  return () => {
    const name = locale();
    const known = made.get(name) ?? create(name);
    made.set(name, known);
    return known;
  };
}
