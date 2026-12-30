import { expect, test } from 'vitest';
import { destinationText, type ExternalConnection, originText } from './external';

test('descreve uma conexão de fora do app', () => {
  const ssh: ExternalConnection = { pid: 1, started: 1, program: 'ssh', windowed: false, openedBy: null, host: null, destinations: [], mine: true };
  expect(destinationText(ssh)).toBe('destino desconhecido');
  expect(destinationText({ ...ssh, destinations: ['a', 'b:23'] })).toBe('a, b:23');
  expect(originText(ssh)).toBe('ssh');
  expect(originText({ ...ssh, openedBy: { kind: 'thisApp' } })).toBe('ssh, no terminal deste app');
  expect(originText({ ...ssh, openedBy: { kind: 'program', name: 'git' } })).toBe('ssh, aberto por git');
});
