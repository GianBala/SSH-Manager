/** Todos os caracteres de controle, menos tabulação e quebras de linha. */
const CONTROL = /[\u0000-\u0008\u000b\u000c\u000e-\u001f\u007f-\u009f]/g;

export const hasControl = (text: string) => text.search(CONTROL) >= 0;

/**
 * O texto sem o que o terminal trataria como tecla. Uma sequência escondida nele poderia encerrar a
 * proteção de colagem do shell, e o resto seria executado.
 */
export const cleanPaste = (text: string) => text.replace(CONTROL, '');

/** Sem a proteção do shell, cada quebra de linha vale por um Enter. */
export const runsOnPaste = (text: string, isProtected: boolean) => !isProtected && /[\r\n]/.test(text);

/** O começo de um texto, em uma linha, para um aviso. */
export function excerpt(text: string, max = 60): string {
  const line = text.replace(/\s+/g, ' ').trim();
  return line.length > max ? `${line.slice(0, max).trimEnd()}…` : line;
}
