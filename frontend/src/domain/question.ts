/** Exigido só ao criar: quem já tem uma senha mestra menor continua entrando. */
export const MIN_MASTER = 8;

/** Pergunta que o backend faz enquanto trabalha. */
export type Question =
  | { kind: 'password'; host: string; retry: boolean }
  | { kind: 'passphrase'; key: string; retry: boolean }
  | {
      kind: 'challenge';
      host: string;
      title: string;
      instructions: string;
      prompts: { text: string; visible: boolean }[];
    }
  | { kind: 'masterPassword'; create: boolean; retry: boolean };

export interface Answer {
  values: string[];
  /** Guardar no cofre depois que o servidor aceitar. */
  remember: boolean;
}
