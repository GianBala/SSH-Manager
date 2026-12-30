import { fromBackend } from './backend-text';
import { tr } from './i18n';
import type { ServerKey } from './session';

export type IdentityFailure =
  | { code: 'unknownServer'; presented: ServerKey }
  | { code: 'serverChanged'; presented: ServerKey; recorded: ServerKey[] };

export type Failure =
  | IdentityFailure
  | { code: 'passphraseRequired'; message: string }
  /** O arquivo remoto mudou desde que foi aberto no editor. */
  | { code: 'changedOnServer' }
  /** O programa escolhido foi desinstalado ou mudou de lugar. */
  | { code: 'programMissing' }
  | { code: 'cancelled' }
  | { code: 'failed'; message: string };

/** Dá forma conhecida a qualquer erro lançado, inclusive os inesperados. */
export function asFailure(error: unknown): Failure {
  if (typeof error === 'object' && error !== null && 'code' in error) return error as Failure;
  return { code: 'failed', message: error instanceof Error ? error.message : String(error) };
}

export function describe(failure: Failure): string {
  switch (failure.code) {
    case 'unknownServer': return tr('A identidade do servidor ainda não foi confirmada');
    case 'serverChanged': return tr('A identidade do servidor mudou');
    case 'changedOnServer': return tr('O arquivo mudou no servidor');
    case 'programMissing': return tr('O programa escolhido não está mais neste computador');
    case 'cancelled': return tr('Cancelado');
    default: {
      const message = fromBackend(failure.message);
      return message.charAt(0).toUpperCase() + message.slice(1);
    }
  }
}
