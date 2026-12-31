import { hasControl } from './paste';

const MAX_LENGTH = 1_000_000;

/**
 * Texto que o servidor pede para copiar, pela sequência OSC 52 (`destino;base64`). `null` se não
 * for uma cópia: o pedido de leitura (`?`) nunca é atendido, para nada sair deste computador.
 */
export function remoteCopy(sequence: string): string | null {
  const encoded = sequence.slice(sequence.indexOf(';') + 1);
  if (!sequence.includes(';') || !encoded || encoded === '?' || encoded.length > MAX_LENGTH) return null;
  try {
    const bytes = Uint8Array.from(atob(encoded), (c) => c.charCodeAt(0));
    const text = new TextDecoder('utf-8', { fatal: true }).decode(bytes);
    // Uma sequência de controle poderia executar o texto quando ele fosse colado.
    return hasControl(text) ? null : text;
  } catch {
    return null;
  }
}
