import { asFailure, type Failure } from '../domain/failure';

export type SaveStatus =
  | { state: 'idle' | 'saving' | 'saved' }
  | { state: 'failed'; failure: Failure };

export interface Autosave<T> {
  change(value: T): void;
  /** Grava já o que estiver pendente. Devolve `false` se algo continua sem gravar. */
  flush(): Promise<boolean>;
  /** Volta ao estado gravado anterior e o devolve, ou `null` se não houver. */
  undo(): Promise<T | null>;
  canUndo(): boolean;
}

/**
 * Grava cada edição depois de uma pausa curta na digitação. As gravações acontecem uma por vez e
 * na ordem, para uma antiga nunca vencer uma nova. `initial` é `null` se nada foi gravado ainda, e
 * `same` diz se dois valores são iguais, para não gravar à toa.
 */
export function createAutosave<T>(
  initial: T | null,
  save: (value: T) => Promise<void>,
  onstatus: (status: SaveStatus) => void,
  same: (a: T, b: T) => boolean = Object.is,
  delay = 400,
): Autosave<T> {
  let saved = initial;
  let pending: { value: T } | null = null;
  let timer: ReturnType<typeof setTimeout> | undefined;
  let queue = Promise.resolve();
  const history: T[] = [];
  const isSaved = (value: T) => saved !== null && same(saved, value);

  async function savePending() {
    if (!pending) return;
    const { value } = pending;
    pending = null;
    if (isSaved(value)) return;
    onstatus({ state: 'saving' });
    try {
      await save(value);
      if (saved !== null) history.push(saved);
      saved = value;
      onstatus({ state: 'saved' });
    } catch (error) {
      // Fica pendente para a próxima tentativa, a não ser que já exista algo mais novo.
      pending ??= { value };
      onstatus({ state: 'failed', failure: asFailure(error) });
    }
  }

  function flush() {
    clearTimeout(timer);
    queue = queue.then(savePending);
    return queue.then(() => pending === null);
  }

  return {
    change(value) {
      pending = { value };
      clearTimeout(timer);
      timer = setTimeout(flush, delay);
    },
    flush,
    async undo() {
      await flush();
      const previous = history.pop();
      if (previous === undefined) return null;
      pending = { value: previous };
      await flush();
      // A volta também é uma gravação, mas não deve virar algo a desfazer.
      if (isSaved(previous)) history.pop();
      return previous;
    },
    canUndo: () => history.length > 0,
  };
}
