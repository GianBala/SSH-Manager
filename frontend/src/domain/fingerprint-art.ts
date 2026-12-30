export interface ArtDot {
  x: number;
  y: number;
  /** Quantas vezes o caminho passou por aqui. */
  visits: number;
}

export const ART_WIDTH = 17;
export const ART_HEIGHT = 9;

/**
 * Desenho da impressão digital, com o mesmo caminho do `ssh-keygen -lv`. Os pontos vêm na ordem
 * em que o caminho os alcança. Vazio se o texto não for uma impressão digital.
 */
export function fingerprintArt(fingerprint: string): ArtDot[] {
  let bytes: string;
  try {
    bytes = atob(fingerprint.replace(/^SHA256:/, ''));
  } catch {
    return [];
  }
  const dots = new Map<number, ArtDot>();
  const clamp = (value: number, size: number) => Math.min(size - 1, Math.max(0, value));
  let x = ART_WIDTH >> 1;
  let y = ART_HEIGHT >> 1;
  for (const char of bytes) {
    for (let shift = 0; shift < 8; shift += 2) {
      const move = char.charCodeAt(0) >> shift;
      x = clamp(x + (move & 1 ? 1 : -1), ART_WIDTH);
      y = clamp(y + (move & 2 ? 1 : -1), ART_HEIGHT);
      const at = y * ART_WIDTH + x;
      const dot = dots.get(at);
      if (dot) dot.visits += 1;
      else dots.set(at, { x, y, visits: 1 });
    }
  }
  return [...dots.values()];
}
