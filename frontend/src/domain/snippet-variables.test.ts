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

test('em um heredoc, aspas seriam parte do texto', () => {
  const value = 'a "b" $HOME `id` \\ d\'água';
  const escaped = 'a "b" \\$HOME \\`id\\` \\\\ d\'água';
  expect(fill('cat <<FIM > {{x}}\nv={{x}}\nFIM\ncat {{x}}', 'a b')).toBe("cat <<FIM > 'a b'\nv=a b\nFIM\ncat 'a b'");
  expect(fill('cat <<-FIM\n\t{{x}}\n\tFIM', value)).toBe(`cat <<-FIM\n\t${escaped}\n\tFIM`);
  // Com aspas no delimitador, o shell não interpreta nada do texto.
  for (const word of ["'FIM'", '"FIM"', '\\FIM']) {
    expect(fill(`cat << ${word}\n{{x}}\nFIM\necho {{x}}`, '$HOME \\')).toBe(`cat << ${word}\n$HOME \\\nFIM\necho '$HOME \\'`);
  }
  // As aspas do texto não contam, e um comando dentro dele continua a ser um comando.
  expect(fill("cat <<A\nit's {{x}} $(cat {{x}}) \"{{x}}\"\nA\necho {{x}}", 'a b')).toBe("cat <<A\nit's a b $(cat 'a b') \"a b\"\nA\necho 'a b'");
  expect(fill('cat <<A <<B\n{{x}}\nA\n{{x}}\nB\necho {{x}}', 'a b')).toBe("cat <<A <<B\na b\nA\na b\nB\necho 'a b'");
  expect(fill('x="$(cat <<A\n{{x}}\nA\n)" {{x}}', 'a b')).toBe(`x="$(cat <<A\na b\nA\n)" 'a b'`);
});

test('o que só parece um heredoc não muda as aspas', () => {
  for (const command of ['cat <<< {{x}}', 'echo $((1<<2))\necho {{x}}', 'cat <<FIM\n{{x}}', 'echo "<<A"\n{{x}}\nA']) {
    expect(fill(command, 'a b'), command).toBe(command.replace('{{x}}', "'a b'"));
  }
});

test("dentro de $'…', a barra também é do shell", () => {
  expect(fill("printf %s $'{{x}}' {{x}}", "d'água \\n")).toBe(`printf %s $'d\\'água \\\\n' 'd'\\''água \\n'`);
  expect(fill("echo $'it\\'s {{x}}' {{x}}", 'a b')).toBe("echo $'it\\'s a b' 'a b'");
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
