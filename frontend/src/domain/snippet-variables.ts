/** Valores que se preenchem ao usar um snippet, escritos no comando como `{{nome}}`. */

/**
 * Só um nome, sem ponto nem espaço: `{{.Names}}` e `{{json .}}` são do `docker --format` e parecidos, e
 * chegam ao servidor como foram escritos.
 */
const VARIABLE = /\{\{([\p{L}_][\p{L}\p{N}_-]*)\}\}/gu;
/** Palavras daqueles modelos, que também aparecem sozinhas entre as chaves. */
const RESERVED = new Set(['end', 'else', 'break', 'continue']);

interface Mark {
  name: string;
  from: number;
  to: number;
}

const marks = (command: string): Mark[] =>
  [...command.matchAll(VARIABLE)]
    .filter((found) => !RESERVED.has(found[1]!))
    .map((found) => ({ name: found[1]!, from: found.index, to: found.index + found[0].length }));

/** Os nomes, na ordem em que aparecem e sem repetir. */
export const variablesOf = (command: string): string[] => [...new Set(marks(command).map((m) => m.name))];

/** O shell que recebe o comando. Em um servidor Windows não dá para saber qual é. */
export type Shell = 'posix' | 'windows';

/** Um texto que nenhum shell interpreta. */
const PLAIN = /^[\p{L}\p{N}_@%+=:,./-]+$/u;
export const isPlain = (value: string) => PLAIN.test(value);

/** Onde uma variável está: solta, ou dentro de aspas que quem escreveu o comando já abriu. */
type Place = 'bare' | 'single' | 'double';

/** Acompanha as aspas de um comando de shell até cada ponto pedido. */
function placesIn(command: string, points: number[]): Place[] {
  const places: Place[] = [];
  /** O que está aberto. `$( )` dentro de aspas duplas volta a ser um comando sem aspas. */
  const open: ('single' | 'double' | 'group' | 'tick')[] = [];
  const top = () => open.at(-1);
  for (let i = 0, next = 0; next < points.length; i++) {
    if (i >= points[next]!) {
      const inside = top();
      places.push(inside === 'single' || inside === 'double' ? inside : 'bare');
      next++;
      // O nome da variável não abre nem fecha nada.
      i--;
      continue;
    }
    const char = command[i]!;
    const inside = top();
    if (inside === 'single') {
      if (char === "'") open.pop();
    } else if (char === '\\') i++;
    else if (char === '`') inside === 'tick' ? open.pop() : open.push('tick');
    else if (char === '"') inside === 'double' ? open.pop() : open.push('double');
    else if (char === '(' && (inside !== 'double' || command[i - 1] === '$')) open.push('group');
    else if (inside === 'double') continue;
    else if (char === ')' && inside === 'group') open.pop();
    else if (char === "'") open.push('single');
    else if (char === '#' && /^$|[\s;&|(]/.test(command[i - 1] ?? '')) {
      // Um apóstrofo em um comentário não abre aspas.
      const end = command.indexOf('\n', i);
      const stop = Math.min(end < 0 ? command.length : end, points[next]!);
      i = stop - 1;
    }
  }
  return places;
}

/** O valor como um texto só, sem que o shell execute ou separe nada dele. */
function quoted(value: string, place: Place): string {
  if (place === 'single') return value.replaceAll("'", `'\\''`);
  // O bash troca `!` pelo histórico até dentro de aspas duplas.
  if (place === 'double') return value.replace(/[\\"$`]/g, '\\$&').replaceAll('!', `"'!'"`);
  if (isPlain(value)) return value;
  // Entre aspas, o til deixaria de ser a pasta pessoal.
  const home = /^~\//.exec(value)?.[0] ?? '';
  const rest = value.slice(home.length);
  return home + (!rest || isPlain(rest) ? rest : `'${rest.replaceAll("'", `'\\''`)}'`);
}

/** Teclas escondidas em um valor colado fariam algo que não se vê no texto. */
const CONTROL = /[\u0000-\u001f\u007f-\u009f]/g;

/** O comando com os valores no lugar. Uma variável sem valor continua como está escrita. */
export function fillVariables(command: string, values: Record<string, string>, shell: Shell): string {
  const found = marks(command);
  const places = shell === 'posix' ? placesIn(command, found.map((m) => m.from)) : [];
  let filled = '';
  let from = 0;
  found.forEach((mark, i) => {
    const value = Object.hasOwn(values, mark.name) ? values[mark.name]!.replace(CONTROL, '') : '';
    filled += command.slice(from, mark.from);
    if (!value.trim()) filled += command.slice(mark.from, mark.to);
    else filled += shell === 'posix' ? quoted(value, places[i]!) : value;
    from = mark.to;
  });
  return filled + command.slice(from);
}

/** Sem um valor, o comando faria outra coisa: `rm -r {{pasta}}/*` apagaria tudo. */
export const allFilled = (names: string[], values: Record<string, string>) =>
  names.every((name) => values[name]?.replace(CONTROL, '').trim());
