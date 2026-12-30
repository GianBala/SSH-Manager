import { expect, test } from 'vitest';
import { asFailure, describe as text } from './failure';
import { ART_HEIGHT, ART_WIDTH, fingerprintArt } from './fingerprint-art';
import { group, type Host, type HostDetails, label, login, recent, sameDetails, search } from './host';
import { hostsUsing, suggestName } from './key';
import { since } from './time';

function host(details: Partial<HostDetails>, lastConnected: number | null = null): Host {
  const empty = { name: '', group: '', address: '', port: 22, user: '', auth: { kind: 'password' as const } };
  return { id: details.name ?? '', details: { ...empty, ...details }, os: null, lastConnected };
}

const names = (hosts: Host[]) => hosts.map((h) => label(h.details));

test('mostra um nome mesmo sem o usuário dar um', () => {
  expect(names([host({ address: '10.0.0.1' }), host({})])).toEqual(['10.0.0.1', 'Sem nome']);
  expect(login(host({ address: 'a', user: 'u' }).details)).toBe('u@a');
  expect(login(host({ address: 'a', port: 2222 }).details)).toBe('a:2222');
});

test('compara cadastros campo a campo, em qualquer ordem', () => {
  const a = host({ name: 'a', auth: { kind: 'key', name: 'k' } }).details;
  const { name, ...rest } = a;
  expect(sameDetails(a, { ...rest, name })).toBe(true);
  expect(sameDetails(a, { ...a, auth: { kind: 'key', name: 'outra' } })).toBe(false);
  expect(sameDetails(a, { ...a, auth: { kind: 'password' } })).toBe(false);
  expect(sameDetails(a, { ...a, port: 23 })).toBe(false);
});

test('busca sem acentos e por todas as palavras', () => {
  const hosts = [host({ name: 'Web produção', group: 'Trabalho' }), host({ name: 'Web testes', user: 'ana' })];
  expect(names(search(hosts, 'PRODUCAO'))).toEqual(['Web produção']);
  expect(names(search(hosts, 'web trab'))).toEqual(['Web produção']);
  expect(names(search(hosts, ' ana '))).toEqual(['Web testes']);
  expect(search(hosts, '')).toHaveLength(2);
});

test('agrupa em ordem, com os sem grupo no fim', () => {
  const hosts = [
    host({ name: 'solto' }),
    host({ name: 'srv10', group: 'Trabalho' }),
    host({ name: 'srv2', group: 'Trabalho' }),
    host({ name: 'pi', group: 'Água' }),
  ];
  expect(group(hosts).map((g) => [g.name, ...names(g.hosts)])).toEqual([
    ['Água', 'pi'],
    ['Trabalho', 'srv2', 'srv10'],
    ['', 'solto'],
  ]);
});

test('recentes vêm do mais novo e ignoram quem nunca conectou', () => {
  const hosts = [host({ name: 'a' }, 1), host({ name: 'b' }), host({ name: 'c' }, 3), host({ name: 'd' }, 2)];
  expect(names(recent(hosts, 2))).toEqual(['c', 'd']);
});

test('sabe quais hosts usam uma chave', () => {
  const hosts = [host({ name: 'a', auth: { kind: 'key', name: 'k' } }), host({ name: 'b' })];
  expect(names(hostsUsing('k', hosts))).toEqual(['a']);
});

test('sugere um nome de chave a partir do arquivo', () => {
  expect(suggestName('C:\\Baixados\\minha chave.pem')).toBe('minha_chave');
  expect(suggestName('/home/eu/.servidor.PPK')).toBe('servidor');
});

test('desenha a impressão digital como o ssh-keygen', () => {
  // `ssh-keygen -lv` começa no centro; 0xFF anda na diagonal até o canto e fica lá.
  const corner = fingerprintArt(`SHA256:${btoa('\xff'.repeat(3))}`);
  expect(corner.at(0)).toEqual({ x: 9, y: 5, visits: 1 });
  expect(corner.at(-1)).toEqual({ x: ART_WIDTH - 1, y: ART_HEIGHT - 1, visits: 5 });
  expect(fingerprintArt('não é base64!')).toEqual([]);
});

test('descreve o tempo passado', () => {
  const now = 1_800_000_000;
  expect(since(now + 5, now)).toBe('agora');
  expect(since(now - 720, now)).toBe('há 12 minutos');
  expect(since(now - 90_000, now)).toBe('ontem');
  expect(since(now - 90 * 86_400, now)).toMatch(/\d{4}$/);
});

test('todo erro vira uma mensagem', () => {
  expect(text(asFailure({ code: 'failed', message: 'este host não existe' }))).toBe('Este host não existe');
  expect(text(asFailure('quebrou'))).toBe('Quebrou');
  expect(text(asFailure(new Error('x')))).toBe('X');
});
