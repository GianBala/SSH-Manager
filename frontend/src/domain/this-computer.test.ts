import { expect, test } from 'vitest';
import { type AuthorizedKey, byPerson, hasWayIn, type Incoming, isLastWayIn, isUnlisted, type KeyLimits, keyName, limitsText, listOf, type Overview, passwordsText, signInText, stateOf } from './this-computer';

const overview = (change: Partial<Overview>): Overview => ({
  windows: false, manageable: true, installed: true, running: true, automatic: true, ports: [22], portsGuessed: false, firewall: 'open',
  passwords: true, passwordExceptions: false, otherKeys: [], onBlockedPublic: false, keysProtected: false, entrances: [], keys: [], keysError: null, ...change,
});
const limits = (change: Partial<KeyLimits>): KeyLimits => ({
  access: 'full', command: '', terminal: false, tunnels: 'all', open: [], listen: [], from: [], until: null,
  agent: true, x11: true, userRc: true, verify: false, others: [], ...change,
});
const key = (change: Partial<AuthorizedKey>): AuthorizedKey => ({
  kind: 'Ed25519', fingerprint: 'SHA256:abcdefghijklmnop', comment: 'ana@notebook', active: true, limits: limits({}), options: '', hardware: false, line: '', publicLine: '', ...change,
});

test('resume se outros aparelhos conseguem entrar', () => {
  expect(stateOf(overview({ installed: false, running: false }))).toBe('missing');
  expect(stateOf(overview({ running: false, firewall: 'closed' }))).toBe('off');
  expect(stateOf(overview({ firewall: 'closed' }))).toBe('blocked');
  expect(stateOf(overview({ firewall: 'partial' }))).toBe('partial');
  // O que não dá para ver não vira um problema na tela.
  expect((['open', 'off', 'unknown'] as const).map((firewall) => stateOf(overview({ firewall })))).toEqual(['on', 'on', 'on']);
});

test('uma rede pública barrada só importa se for a atual', () => {
  expect(stateOf(overview({ firewall: 'private' }))).toBe('on');
  expect(stateOf(overview({ firewall: 'private', onBlockedPublic: true }))).toBe('public');
  expect(stateOf(overview({ firewall: 'private', onBlockedPublic: true, running: false }))).toBe('off');
});

test('não promete que as senhas são recusadas em todas as contas', () => {
  const text = (passwordExceptions: boolean | null) => passwordsText(overview({ passwords: false, passwordExceptions }));
  expect(text(false)).toContain('em todas as contas');
  expect(text(true)).toContain('ainda as aceita');
  expect(text(null)).toContain('Pode haver exceções');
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

test('diz com o que cada um entrou', () => {
  const from = (change: Partial<Incoming>): Incoming => ({ pid: 1, started: 1, address: '10.0.0.5', user: 'ana', password: false, fingerprint: null, ...change });
  const [ana, other] = [from({ fingerprint: key({}).fingerprint }), from({ fingerprint: 'SHA256:outra' })];
  const keys = [key({})];
  expect([signInText(from({ password: true }), keys), signInText(from({}), keys)]).toEqual(['Senha', null]);
  expect([signInText(ana, keys), signInText(other, keys)]).toEqual(['Chave: ana@notebook', 'Chave fora da lista']);
  expect([signInText(ana, [key({ comment: '' })]), signInText(ana, [key({ active: false })])]).toEqual(['Chave', 'Chave desativada: ana@notebook']);
  // Sem ver a lista, não dá para dizer que a chave está fora dela.
  expect([signInText(ana, null), isUnlisted(ana, null), isUnlisted(other, keys), isUnlisted(from({}), keys)]).toEqual(['Chave', false, true, false]);
});

test('junta as conexões da mesma pessoa', () => {
  const key = 'SHA256:a';
  const list: Incoming[] = [
    { pid: 1, started: 1, address: '10.0.0.5', user: 'ana', password: false, fingerprint: key },
    { pid: 2, started: 2, address: '10.0.0.5', user: 'ana', password: true, fingerprint: null },
    { pid: 3, started: 3, address: '10.0.0.5', user: 'ana', password: false, fingerprint: key },
    { pid: 4, started: 4, address: '10.0.0.6', user: 'ana', password: false, fingerprint: key },
    { pid: 5, started: 5, address: '10.0.0.5', user: 'bia', password: false, fingerprint: key },
    { pid: 6, started: 6, address: '10.0.0.5', user: 'ana', password: false, fingerprint: 'SHA256:b' },
    { pid: 7, started: 7, address: '10.0.0.5', user: 'ana', password: true, fingerprint: null },
    // Sem saber com o que entraram, podem ser acessos diferentes.
    { pid: 8, started: 8, address: '10.0.0.5', user: 'ana', password: false, fingerprint: null },
    { pid: 9, started: 9, address: '10.0.0.5', user: 'ana', password: false, fingerprint: null },
    { pid: 0, started: 0, address: '10.0.0.5', user: null, password: false, fingerprint: null },
    { pid: 0, started: 0, address: '10.0.0.5', user: null, password: false, fingerprint: null },
  ];
  expect(byPerson(list).map((c) => c.map((one) => one.pid))).toEqual([[1, 3], [2, 7], [4], [5], [6], [8], [9], [0], [0]]);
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
