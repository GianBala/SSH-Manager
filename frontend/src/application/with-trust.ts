import { asFailure, type IdentityFailure } from '../domain/failure';

/**
 * Executa algo que conecta a um servidor e, se a identidade dele for desconhecida ou tiver
 * mudado, só tenta de novo depois que o usuário confirmar.
 */
export async function withTrust<T>(
  attempt: () => Promise<T>,
  confirm: (failure: IdentityFailure) => Promise<boolean>,
  trust: (fingerprint: string, replace: boolean) => Promise<void>,
): Promise<T> {
  for (;;) {
    try {
      return await attempt();
    } catch (error) {
      const failure = asFailure(error);
      if (failure.code !== 'unknownServer' && failure.code !== 'serverChanged') throw failure;
      if (!(await confirm(failure))) throw { code: 'cancelled' };
      await trust(failure.presented.fingerprint, failure.code === 'serverChanged');
    }
  }
}
