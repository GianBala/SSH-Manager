import { expect, test } from 'vitest';
import { cleanPaste, excerpt, runsOnPaste } from './paste';
import { remoteCopy } from './remote-copy';

const osc = (text: string) => `c;${btoa(String.fromCharCode(...new TextEncoder().encode(text)))}`;

test('o texto colado não encerra a proteção do shell', () => {
  expect(cleanPaste('\x1b[201~echo oi\n')).toBe('[201~echo oi\n');
  expect(cleanPaste('\x9b201~a\x03\x7f\x00b')).toBe('201~ab');
  expect(cleanPaste('a\tb\r\nção 🙂\n')).toBe('a\tb\r\nção 🙂\n');
});

test('só pergunta quando colar executaria', () => {
  expect([runsOnPaste('ls\n', false), runsOnPaste('a\rb', false)]).toEqual([true, true]);
  expect([runsOnPaste('ls', false), runsOnPaste('a\nb', true)]).toEqual([false, false]);
});

test('o servidor não copia sequências de controle', () => {
  expect(remoteCopy(osc('linha 1\n\tção'))).toBe('linha 1\n\tção');
  expect(remoteCopy(osc('\x1b[201~echo oi\n'))).toBeNull();
  expect(remoteCopy('c;?')).toBeNull();
});

test('mostra só o começo de um texto longo', () => {
  expect([excerpt(' a\n  b '), excerpt('x'.repeat(80), 5)]).toEqual(['a b', 'xxxxx…']);
});
