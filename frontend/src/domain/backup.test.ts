import { expect, test } from 'vitest';
import { countText } from './backup';

test('conta só o que há', () => {
  expect(countText({ hosts: 2, keys: 1, snippets: 0, tunnels: 3 })).toBe('2 hosts, 1 chave e 3 túneis');
  expect(countText({ hosts: 0, keys: 0, snippets: 0, tunnels: 0 })).toBe('');
});
