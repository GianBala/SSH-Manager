/** Um trecho do próprio aplicativo na pilha, como `index-abc.js:1:234`. */
const PLACE = /\/assets\/([\w-]+\.js:\d+:\d+)/g;
const MAX_PLACES = 10;

const isCode = (value: unknown): value is string => typeof value === 'string' && /^\w+$/.test(value);

/**
 * O que um erro inesperado da tela deixa no registro de diagnóstico: o tipo dele e onde aconteceu.
 * O texto fica de fora, porque pode citar um endereço, um arquivo ou o que um servidor respondeu.
 */
export function reportOf(error: unknown): string {
  if (error instanceof Error) {
    // A pilha pode começar repetindo o texto.
    const stack = (error.stack ?? '').replaceAll(error.message || '\n', '\n');
    const places = [...stack.matchAll(PLACE)].slice(0, MAX_PLACES).map(([, place]) => place);
    return [isCode(error.name) ? error.name : 'Error', ...places].join(' ');
  }
  if (typeof error === 'object' && error !== null && 'code' in error && isCode(error.code)) return `comando recusado: ${error.code}`;
  return 'erro sem detalhes';
}
