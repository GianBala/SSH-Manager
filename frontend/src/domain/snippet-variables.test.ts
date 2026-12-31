import { expect, test } from 'vitest';
import { allFilled, fillVariables, variablesOf } from './snippet-variables';

test('reconhece só os nomes, na ordem e sem repetir', () => {
  expect(variablesOf('docker logs -f --tail {{linhas}} {{container}} # {{linhas}}')).toEqual(['linhas', 'container']);
  expect(variablesOf('echo {{ação}} {{_a-1}}')).toEqual(['ação', '_a-1']);
  const docker = `docker ps --format '{{.Names}} {{json .}} {{ .ID }} {{if .State}}x{{else}}y{{end}}' {{1a}} {{}} {x}`;
  expect(variablesOf(docker)).toEqual([]);
  expect(fillVariables(docker, { end: 'x' }, 'posix')).toBe(docker);
});

const fill = (command: string, value: string) => fillVariables(command, { x: value }, 'posix');

test('põe aspas só quando o valor precisa', () => {
  expect(fill('cat {{x}}', '/var/log/nginx-1.log')).toBe('cat /var/log/nginx-1.log');
  expect(fill('cat {{x}}', 'maçã.txt')).toBe('cat maçã.txt');
  expect(fill('cat {{x}}', 'minha pasta')).toBe("cat 'minha pasta'");
  expect(fill('cat {{x}}', 'a; rm -r /')).toBe("cat 'a; rm -r /'");
  expect(fill('echo {{x}}', "d'água")).toBe(`echo 'd'\\''água'`);
  expect(fill('ls {{x}}/*', 'a b')).toBe("ls 'a b'/*");
  expect(fill('ls {{x}}', '~/meus logs')).toBe("ls ~/'meus logs'");
  expect(fill('ls {{x}}', '~/logs')).toBe('ls ~/logs');
});

test('respeita as aspas que já estão no comando', () => {
  expect(fill('echo "oi {{x}}"', 'a "b" $HOME `id` \\ fim!')).toBe(`echo "oi a \\"b\\" \\$HOME \\\`id\\\` \\\\ fim"'!'""`);
  expect(fill("grep '{{x}}' a", "d'água $x")).toBe(`grep 'd'\\''água $x' a`);
  // Dentro de $( ), as aspas de fora não valem.
  expect(fill('echo "$(cat {{x}}) {{x}}"', 'a b')).toBe(`echo "$(cat 'a b') a b"`);
  expect(fill('echo \\" {{x}}', 'a b')).toBe(`echo \\" 'a b'`);
  expect(fill("# don't\ncat {{x}}", 'a b')).toBe("# don't\ncat 'a b'");
  expect(fill("echo a#'{{x}}'", 'a b')).toBe("echo a#'a b'");
});

test('o valor entra uma vez só, mesmo que pareça outra variável', () => {
  expect(fillVariables('echo {{a}} {{b}}', { a: '{{b}}', b: 'c' }, 'posix')).toBe("echo '{{b}}' c");
});

test('no Windows, o valor entra como foi digitado', () => {
  expect(fillVariables('type "{{x}}"', { x: 'C:\\Meus dados\\a.txt' }, 'windows')).toBe('type "C:\\Meus dados\\a.txt"');
});

test('valores vazios e teclas escondidas não passam', () => {
  expect(allFilled(['x'], {})).toBe(false);
  expect(allFilled(['x'], { x: '  ' })).toBe(false);
  expect(allFilled(['x'], { x: '\u0003' })).toBe(false);
  expect(allFilled(['x', 'y'], { x: 'a', y: 'b' })).toBe(true);
  expect(fill('rm -r {{x}}/*', ' ')).toBe('rm -r {{x}}/*');
  expect(fill('echo {{x}}', 'a\r\u001bb')).toBe('echo ab');
  expect(variablesOf('echo {{constructor}}')).toEqual(['constructor']);
  expect(fillVariables('echo {{constructor}}', {}, 'posix')).toBe('echo {{constructor}}');
});
