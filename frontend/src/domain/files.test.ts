import { expect, test } from 'vitest';
import { advance, arrange, below, childPath, type Entry, type FileOrder, modeDigits, modeText, type NameSearch, nextOrder, progress, searchText, sizeText, type Transfer, transferText } from './files';

const entry = (name: string, kind: Entry['kind'] = 'file', hidden = false): Entry =>
  ({ name, kind, hidden, link: false, size: 0, modified: null, mode: null });

test('organiza como o usuário espera', () => {
  const entries = [entry('foto 10'), entry('foto 2'), entry('Área', 'folder'), entry('.git', 'folder', true), entry('avisos')];
  const byName: FileOrder = { by: 'name', descending: false };
  expect(arrange(entries, false, byName).map((e) => e.name)).toEqual(['Área', 'avisos', 'foto 2', 'foto 10']);
  expect(arrange(entries, true, byName)).toHaveLength(5);
  // Pastas continuam primeiro, mesmo de trás para a frente.
  expect(arrange(entries, false, { ...byName, descending: true }).map((e) => e.name)).toEqual(['Área', 'foto 10', 'foto 2', 'avisos']);
});

test('ordena por data, com os sem data no fim', () => {
  const dated = (name: string, modified: number | null, kind: Entry['kind'] = 'file') => ({ ...entry(name, kind), modified });
  const entries = [dated('b', 5), dated('sem', null), dated('novo', 9), dated('a', 5), dated('pasta', 1, 'folder')];
  const names = (descending: boolean) => arrange(entries, true, { by: 'modified', descending }).map((e) => e.name);
  expect(names(true)).toEqual(['pasta', 'novo', 'a', 'b', 'sem']);
  expect(names(false)).toEqual(['pasta', 'a', 'b', 'novo', 'sem']);
});

test('clicar no título troca ou inverte a ordem', () => {
  const first = nextOrder({ by: 'name', descending: false }, 'modified');
  expect(first).toEqual({ by: 'modified', descending: true });
  expect(nextOrder(first, 'modified')).toEqual({ by: 'modified', descending: false });
  expect(nextOrder(first, 'name')).toEqual({ by: 'name', descending: false });
});

test('acompanha uma busca', () => {
  let search: NameSearch = { text: 'a', folder: '/srv', found: [], folders: 0, unread: 0, end: null, error: null };
  expect(searchText(search)).toBe('Buscando em 0 pastas, nada ainda');
  search = advance(search, { kind: 'found', found: [{ folder: '/srv/x', entry: entry('a') }], folders: 1200, unread: 1 });
  expect(searchText(search)).toBe('Buscando em 1.200 pastas, 1 resultado');
  expect(searchText(advance(search, { kind: 'ended', end: 'complete', error: null }))).toBe('1 resultado. 1 pasta não pôde ser lida');
  expect(searchText(advance(search, { kind: 'ended', end: 'failed', error: 'a conexão caiu' }))).toBe('Interrompida: a conexão caiu');
  expect([below('/srv', '/srv/x/y'), below('/', '/etc'), below('/srv', '/srv'), below('C:\\', 'C:\\a')]).toEqual(['x/y', 'etc', '', 'a']);
});

test('monta caminhos dos dois sistemas', () => {
  expect(childPath('/', 'etc')).toBe('/etc');
  expect(childPath('/srv', 'com\\barra')).toBe('/srv/com\\barra');
  expect(childPath('C:\\', 'Users')).toBe('C:\\Users');
  expect(childPath('C:\\Users', 'ana')).toBe('C:\\Users\\ana');
  expect(childPath('', 'C:\\')).toBe('C:\\');
});

test('tamanhos e permissões', () => {
  expect([0, 999, 1500, 14_200, 999_999, 5e9].map(sizeText)).toEqual(['0 B', '999 B', '1,5 kB', '14 kB', '1 MB', '5 GB']);
  expect(modeText(0o754)).toBe('rwxr-xr--');
  expect(modeDigits(0o44)).toBe('044');
});

const transfer = (change: Partial<Transfer>): Transfer => ({
  id: 1, session: 1, direction: 'upload', name: 'site', items: 1, folder: '/srv', state: 'running', totalBytes: 0,
  doneBytes: 0, totalFiles: 0, doneFiles: 0, skipped: 0, failedFiles: 0, error: null, ...change,
});

test('descreve o andamento', () => {
  const half = transfer({ totalBytes: 2000, doneBytes: 1000, totalFiles: 4, doneFiles: 1 });
  expect(transferText(half)).toBe('50% de 2 kB, 1 de 4 arquivos');
  // Só arquivos vazios: conta por arquivo.
  expect(progress(transfer({ totalFiles: 4, doneFiles: 1 }))).toBe(0.25);
  // Um arquivo que cresce durante a cópia não passa de 100%.
  expect(progress(transfer({ totalBytes: 10, doneBytes: 12 }))).toBe(1);
  expect(transferText(transfer({ state: 'failed', failedFiles: 3, error: 'a: sem permissão' }))).toBe('3 falharam. a: sem permissão');
});
