import { expect, test } from 'vitest';
import { type AuthorizedKey, hasWayIn, isLastWayIn, type KeyLimits, keyName, limitsText, listOf, type Overview, stateOf } from './this-computer';

const overview = (change: Partial<Overview>): Overview => ({
  windows: false, manageable: true, installed: true, running: true, automatic: true, ports: [22], firewall: 'open',
  passwords: true, keysProtected: false, entrances: [], keys: [], keysError: null, ...change,
});
const limits = (change: Partial<KeyLimits>): KeyLimits => ({
  access: 'full', command: '', terminal: false, tunnels: 'all', open: [], listen: [], from: [], until: null,
  agent: true, x11: true, userRc: true, verify: false, others: [], ...change,
});
const key = (change: Partial<AuthorizedKey>): AuthorizedKey => ({
  kind: 'Ed25519', fingerprint: 'SHA256:abcdefghijklmnop', comment: 'ana@notebook', active: true, limits: limits({}), options: '', hardware: false, line: '', ...change,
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
  expect([hasWayIn(null), hasWayIn([]), hasWayIn([key({})])]).toEqual([false, false, true]);
});

test('só conta como entrada uma chave ativa e sem limites que a barrem', () => {
  const barred = [{ active: false }, { limits: null }, ...([{ access: 'files' }, { from: ['10.0.0.5'] }, { until: '2030-01-01' }, { others: ['x'] }] as const).map((c) => ({ limits: limits({ ...c } as Partial<KeyLimits>) }))];
  expect(barred.map((change) => hasWayIn([key(change)]))).toEqual(barred.map(() => false));
  expect(hasWayIn([key({ limits: limits({ tunnels: 'none', agent: false }) })])).toBe(true);
  const [ana, bia] = [key({}), key({ fingerprint: 'SHA256:outra' })];
  const last = (change: Partial<Overview>) => isLastWayIn(overview({ passwords: false, keys: [ana], ...change }), ana);
  expect([last({}), last({ keys: [ana, ana] }), last({ keys: [ana, bia] }), last({ passwords: true }), last({ passwords: null })]).toEqual([true, true, false, false, false]);
});

test('resume os limites de uma chave', () => {
  const now = new Date(2027, 0, 31, 23, 59);
  const text = (change: Partial<KeyLimits>) => limitsText(key({ limits: limits(change) }), now);
  expect(text({})).toBe('Acesso completo');
  expect(text({ access: 'readOnly', from: ['10.0.0.5', '10.0.1.0/24'], until: '2027-01-31', agent: false })).toBe('Só lê arquivos · de 10.0.0.5, 10.0.1.0/24 · até 31/01/2027');
  expect(text({ until: '2027-01-30', tunnels: 'none', agent: false })).toBe('Acesso completo · sem túneis · venceu em 30/01/2027 · sem agente SSH');
  expect(text({ access: 'command', command: 'date' })).toBe('Só executa date');
  expect(text({ access: 'tunnels', tunnels: 'only', open: ['localhost:80'] })).toBe('Só túneis · túneis só para localhost:80');
  expect(limitsText(key({ limits: null, options: 'no-pty' }))).toBe('Limites próprios: no-pty');
  expect(listOf(' 10.0.0.5, 10.0.0.6\n10.0.0.7;')).toEqual(['10.0.0.5', '10.0.0.6', '10.0.0.7']);
});
