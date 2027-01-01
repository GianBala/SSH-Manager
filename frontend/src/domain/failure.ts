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
  /** O sistema não tem como pedir a permissão; o usuário pode executar o comando. */
  | { code: 'needsTerminal'; command: string }
  /** A chave a autorizar já está na lista, desativada. */
  | { code: 'keyInactive' }
  /** O servidor abriria a porta do túnel reverso para a rede dele. */
  | { code: 'exposed' }
  | { code: 'cancelled' }
  /** Não há conexão com o servidor, e uma nova tentativa pode funcionar. */
  | { code: 'unavailable'; message: string }
  | { code: 'failed'; message: string };

/** Dá forma conhecida a qualquer erro lançado, inclusive os inesperados. */
export function asFailure(error: unknown): Failure {
  if (typeof error === 'object' && error !== null && 'code' in error) return error as Failure;
  return { code: 'failed', message: error instanceof Error ? error.message : String(error) };
}

/** O problema é a conexão, e não o que se pediu ao servidor. */
export const isDisconnection = ({ code }: Failure) => ['unavailable', 'unknownServer', 'serverChanged', 'cancelled'].includes(code);

/** Uma mensagem do backend, pronta para a tela. */
export function sentence(text: string): string {
  const message = fromBackend(text);
  return message.charAt(0).toUpperCase() + message.slice(1);
}

export function describe(failure: Failure): string {
  switch (failure.code) {
    case 'unknownServer': return tr('A identidade do servidor ainda não foi confirmada');
    case 'serverChanged': return tr('A identidade do servidor mudou');
    case 'changedOnServer': return tr('O arquivo mudou no servidor');
    case 'programMissing': return tr('O programa escolhido não está mais neste computador');
    case 'needsTerminal': return tr('Este sistema não tem como pedir a senha de administrador');
    case 'keyInactive': return tr('Essa chave está desativada');
    case 'exposed': return tr('O servidor abriu a porta para outros aparelhos, e não só para ele');
    case 'cancelled': return tr('Cancelado');
    default: return sentence(failure.message);
  }
}
