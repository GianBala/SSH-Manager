import { expect, test } from 'vitest';
import { asFailure, describe as text } from './failure';
import { ART_HEIGHT, ART_WIDTH, fingerprintArt } from './fingerprint-art';
import { group, type Host, type HostDetails, label, login, recent, sameDetails, search } from './host';
import { hostsUsing, suggestName } from './key';
import { matches, matchesName } from './matches';
import { remoteCopy } from './remote-copy';
import { defaults, parseSettings } from './settings';
import { duration, since, stamp } from './time';

function host(details: Partial<HostDetails>, lastConnected: number | null = null): Host {
  const empty = { name: '', group: '', address: '', port: 22, user: '', auth: { kind: 'password' as const }, snippet: null, folder: '' };
  return { id: details.name ?? '', details: { ...empty, ...details }, os: null, lastConnected, favorites: [] };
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
  expect(sameDetails(a, { ...a, snippet: 's' })).toBe(false);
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

test('mede o tempo de uma sessão', () => {
  expect([0, 59_999, 60_000, 47 * 60_000, 3_600_000, 7_500_000].map(duration)).toEqual([
    '0 s', '59 s', '1 min', '47 min', '1 h', '2 h 5 min',
  ]);
  expect(stamp(new Date(2026, 0, 5, 8, 4))).toBe('2026-01-05 08h04');
});

test('busca em qualquer texto, com todas as palavras', () => {
  expect(matches('tunel nov', 'Novo túnel')).toBe(true);
  expect(matches('  ', 'x')).toBe(true);
  expect(matches('novo host', 'Novo túnel')).toBe(false);
});

test('o servidor pode copiar, mas nunca ler a área de transferência', () => {
  const encode = (text: string) => btoa(String.fromCharCode(...new TextEncoder().encode(text)));
  expect(remoteCopy(`c;${encode('olá\nmundo')}`)).toBe('olá\nmundo');
  expect(remoteCopy(`;${encode('sem destino')}`)).toBe('sem destino');
  for (const refused of ['c;?', 'c;', 'c', 'c;não é base64!', `c;${btoa('\xff\xfe')}`, `c;${'A'.repeat(2_000_000)}`]) {
    expect(remoteCopy(refused)).toBeNull();
  }
});

test('preferências estragadas voltam ao padrão, campo a campo', () => {
  expect(parseSettings(null)).toEqual(defaults);
  expect(parseSettings('{ruim')).toEqual(defaults);
  expect(parseSettings('null')).toEqual(defaults);
  expect(parseSettings('{"terminalTheme":"papel","fontSize":99,"appTheme":"roxo"}')).toEqual({
    ...defaults, terminalTheme: 'papel', fontSize: 28,
  });
});

test('busca arquivos por palavras ou por um padrão', () => {
  expect(matchesName('relatorio', 'Relatório final.pdf')).toBe(true);
  expect(matchesName(' *.log ', 'nginx.LOG')).toBe(true);
  expect(matchesName('*.log', 'nginx.log.1')).toBe(false);
  expect(matchesName('foto ?.(png)', 'foto 2.(png)')).toBe(true);
  expect(matchesName('a.b', 'axb')).toBe(false);
});
