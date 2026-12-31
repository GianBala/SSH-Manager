import { expect, test } from 'vitest';
import { useLanguage } from './i18n';
import { isPort, linksText, localAddress, sensitiveService, serverAddress } from './tunnel';

test('mostra os dois lados de cada túnel', () => {
  const common = { name: 'a', localPort: 3000, host: 'h' };
  const local = { ...common, way: 'local', destination: 'bd:5432' } as const;
  const reverse = { ...common, way: 'reverse', serverPort: 8080 } as const;
  expect([localAddress(local), serverAddress(local)]).toEqual(['localhost:3000', 'bd:5432']);
  expect([localAddress(reverse), serverAddress(reverse)]).toEqual(['localhost:3000', 'localhost:8080']);
});

test('reconhece portas de serviços perigosos', () => {
  expect([22, 445, 3389, 5432].map(sensitiveService)).toEqual(['SSH', 'SMB', 'RDP', 'PostgreSQL']);
  expect([80, 3000, 8080].map(sensitiveService)).toEqual([null, null, null]);
});

test('aceita só portas que existem', () => {
  expect([1, 65535].every(isPort)).toBe(true);
  expect([null, 0, 65536, 80.5, -1, NaN].some(isPort)).toBe(false);
});

test('conta as ligações', () => {
  useLanguage(() => 'pt');
  expect([0, 1, 2].map(linksText)).toEqual(['nenhuma ligação agora', '1 ligação agora', '2 ligações agora']);
});
