import { expect, test } from 'vitest';
import { extensionOf, type FileGroup, parseExtension, type ProgramChoices, programAt, programFor } from './programs';
import { defaults, parseSettings } from './settings';

const groups: FileGroup[] = [
  { id: 'text', extensions: ['txt'], opensByDefault: false },
  { id: 'image', extensions: ['png', 'svg'], opensByDefault: true },
];
const code = { name: 'Code', path: '/bin/code' };
const gimp = { name: 'GIMP', path: '/bin/gimp' };

test('reconhece extensões', () => {
  expect(['a.PNG', '.bashrc', 'Makefile', 'fim.', 'a.tar.gz'].map(extensionOf)).toEqual(['png', null, null, null, 'gz']);
  expect(['.svg', '*.SVG', ' svg ', 'tar.gz', '', 'a b', '../x'].map(parseExtension)).toEqual(['svg', 'svg', 'svg', null, null, null, null]);
});

test('a exceção vale mais que o grupo, e o grupo mais que o sistema', () => {
  const choices: ProgramChoices = { groups: { text: code, image: gimp }, extensions: { svg: code, gif: { name: 'Padrão', path: '' } } };
  const name = (file: string) => programFor(file, choices, groups).name;
  expect(['a.png', 'a.svg', 'a.gif', 'a.txt', 'a.xyz', 'Makefile'].map(name)).toEqual(['GIMP', 'Code', 'Padrão', 'Code', 'Code', 'Code']);
  const none = { groups: {}, extensions: {} };
  expect(programFor('a.png', none, groups).name).toBe('Programa padrão do sistema');
  // Um formato desconhecido pode ser um programa: nunca abre pelo padrão do sistema.
  expect(['a.exe', 'a.constructor'].map((n) => programFor(n, none, groups).name)).toEqual(Array(2).fill('Editor de texto do sistema'));
});

test('dá nome a um executável escolhido', () => {
  expect(programAt('C:\\Apps\\Bloco 2\\editor.EXE').name).toBe('editor');
  expect(programAt('/usr/bin/gvim').name).toBe('gvim');
});

test('aproveita o editor escolhido na versão 1.0', () => {
  const old = parseSettings('{"editor":"C:\\\\Code.exe","fontSize":15}');
  expect(old.programs).toEqual({ groups: { text: { name: 'Code', path: 'C:\\Code.exe' } }, extensions: {} });
  expect(old.fontSize).toBe(15);
  expect(parseSettings('{"editor":""}').programs).toEqual(defaults.programs);
});

test('escolhas ilegíveis são descartadas sem perder as demais', () => {
  const saved = {
    fileOrder: { by: 'tamanho', descending: true },
    programs: { groups: { image: gimp, pdf: 3, outro: gimp }, extensions: { svg: code, '../x': code, md: { name: 1 } } },
  };
  const { programs, fileOrder } = parseSettings(JSON.stringify(saved));
  expect(programs).toEqual({ groups: { image: gimp }, extensions: { svg: code } });
  expect(fileOrder).toEqual({ by: 'name', descending: true });
  expect(parseSettings(JSON.stringify({ ...defaults, programs })).programs).toEqual(programs);
});
