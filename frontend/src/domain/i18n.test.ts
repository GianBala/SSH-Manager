import { afterEach, expect, test } from 'vitest';
import { backendEn, fromBackend } from './backend-text';
import { countText } from './backup';
import { en } from './en';
import { describe } from './failure';
import { sizeText } from './files';
import { languageOf, tr, useLanguage } from './i18n';
import { since } from './time';

afterEach(() => useLanguage(() => 'pt'));

const marks = (text: string) => (text.match(/\{\d\}/g) ?? []).sort().join();

test('as traduções têm os mesmos espaços para valores', () => {
  for (const [text, english] of [...Object.entries(en), ...Object.entries(backendEn)]) {
    expect(marks(english), text).toBe(marks(text));
    expect(english.trim(), text).not.toBe('');
  }
});

test('troca de idioma na hora', () => {
  expect([tr('Executar'), tr('Executar|permissão'), tr('{0} itens', 3)]).toEqual(['Executar', 'Executar', '3 itens']);
  expect([sizeText(1500), countText({ hosts: 2, keys: 1, snippets: 0, tunnels: 3 })]).toEqual(['1,5 kB', '2 hosts, 1 chave e 3 túneis']);
  useLanguage(() => 'en');
  expect([tr('Executar'), tr('Executar|permissão'), tr('{0} itens', 3)]).toEqual(['Run', 'Execute', '3 items']);
  expect([sizeText(1500), countText({ hosts: 2, keys: 1, snippets: 0, tunnels: 3 })]).toEqual(['1.5 kB', '2 hosts, 1 key, and 3 tunnels']);
  expect([since(100, 110), since(0, 7200)]).toEqual(['just now', '2 hours ago']);
});

test('escolhe pelo idioma do sistema', () => {
  expect(['pt-BR', 'pt', 'en-GB', 'es', 'ptx'].map(languageOf)).toEqual(['pt', 'pt', 'en', 'en', 'en']);
});

test('traduz mensagens do backend, inclusive uma dentro da outra', () => {
  const nested = 'não foi possível alcançar o servidor: nada responde neste endereço e porta';
  expect(fromBackend(nested)).toBe(nested);
  useLanguage(() => 'en');
  expect(describe({ code: 'failed', message: nested })).toBe('Could not reach the server: nothing answers at this address and port');
  expect(fromBackend('“web”: a porta 80 já está em uso neste computador')).toBe('“web”: port 80 is already in use on this computer');
  expect(fromBackend('o servidor recusou a operação')).toBe('the server refused the operation');
  expect(fromBackend('o servidor recusou esta chave')).toBe('the server rejected this key');
  expect(fromBackend('Permission denied')).toBe('Permission denied');
});

const sources = import.meta.glob<string>(['../../../backend/crates/*/src/**/*.rs', '../../../backend/app/src/**/*.rs'], {
  query: '?raw',
  import: 'default',
  eager: true,
});

test('toda mensagem de erro do backend tem tradução', () => {
  const messages = Object.entries(sources)
    .filter(([path]) => !/_tests\.rs$|fakes\.rs$/.test(path))
    .flatMap(([, source]) => [...source.matchAll(/#\[error\("((?:[^"\\]|\\.)*)"/g)].map((m) => m[1]!));
  expect(messages.length).toBeGreaterThan(50);
  const shape = (text: string) => text.replace(/\{[^}]*\}/g, '{}');
  const known = new Set(Object.keys(backendEn).map(shape));
  expect(messages.filter((m) => m !== '{0}' && !known.has(shape(m)))).toEqual([]);
});
