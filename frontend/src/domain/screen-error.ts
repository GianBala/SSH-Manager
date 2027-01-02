/** Um trecho do próprio aplicativo na pilha, como `index-abc.js:1:234`. */
const PLACE = /\/assets\/([\w-]+\.js:\d+:\d+)/g;
const MAX_PLACES = 10;

const isCode = (value: unknown): value is string => typeof value === 'string' && /^\w+$/.test(value);

/** Os lugares citados em `trace`, menos os que vieram do texto do erro, que a pilha pode repetir. */
function placesIn(trace: string, message = ''): string[] {
  const places = [...trace.matchAll(PLACE)].map(([, place = '']) => place);
  return places.filter((place) => !message.includes(place)).slice(0, MAX_PLACES);
}

/**
 * O que um erro inesperado da tela deixa no registro de diagnóstico: o tipo dele e onde aconteceu.
 * O texto fica de fora, porque pode citar um endereço, um arquivo ou o que um servidor respondeu.
 * `where` é o lugar informado pelo navegador, para quando o erro não diz o dele.
 */
export function reportOf(error: unknown, where = ''): string {
  if (error instanceof Error) {
    const places = placesIn(error.stack ?? '', error.message);
    return [isCode(error.name) ? error.name : 'Error', ...(places.length ? places : placesIn(where))].join(' ');
  }
  if (typeof error === 'object' && error !== null && 'code' in error && isCode(error.code)) return `comando recusado: ${error.code}`;
  return ['erro sem detalhes', ...placesIn(where)].join(' ');
}
