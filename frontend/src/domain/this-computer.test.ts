import { expect, test } from 'vitest';
import { type AuthorizedKey, hasWayIn, keyName, type Overview, stateOf } from './this-computer';

const overview = (change: Partial<Overview>): Overview => ({
  windows: false, manageable: true, installed: true, running: true, automatic: true, ports: [22], firewall: 'open',
  passwords: true, keysProtected: false, entrances: [], keys: [], keysError: null, ...change,
});
const key = (change: Partial<AuthorizedKey>): AuthorizedKey => ({
  kind: 'Ed25519', fingerprint: 'SHA256:abcdefghijklmnop', comment: 'ana@notebook', limited: false, line: '', ...change,
});

test('resume se outros aparelhos conseguem entrar', () => {
  expect(stateOf(overview({ installed: false, running: false }))).toBe('missing');
  expect(stateOf(overview({ running: false, firewall: 'closed' }))).toBe('off');
  expect(stateOf(overview({ firewall: 'closed' }))).toBe('blocked');
  expect(stateOf(overview({ firewall: 'partial' }))).toBe('partial');
  // O que não dá para ver não vira um problema na tela.
  expect((['open', 'off', 'unknown'] as const).map((firewall) => stateOf(overview({ firewall })))).toEqual(['on', 'on', 'on']);
});

test('reconhece as chaves', () => {
  expect([keyName(key({})), keyName(key({ comment: '' }))]).toEqual(['ana@notebook', 'abcdefghijkl']);
  expect([hasWayIn(null), hasWayIn([]), hasWayIn([key({ limited: true })]), hasWayIn([key({})])]).toEqual([false, false, false, true]);
});
