import { expect, test } from 'vitest';
import { arrange, childPath, type Entry, modeDigits, modeText, progress, sizeText, type Transfer, transferText } from './files';

const entry = (name: string, kind: Entry['kind'] = 'file', hidden = false): Entry =>
  ({ name, kind, hidden, link: false, size: 0, modified: null, mode: null });

test('organiza como o usuário espera', () => {
  const entries = [entry('foto 10'), entry('foto 2'), entry('Área', 'folder'), entry('.git', 'folder', true), entry('avisos')];
  expect(arrange(entries, false).map((e) => e.name)).toEqual(['Área', 'avisos', 'foto 2', 'foto 10']);
  expect(arrange(entries, true)).toHaveLength(5);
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
