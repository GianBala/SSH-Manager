import type { Gateways } from '../application/gateways';
import { AppState } from './app-state.svelte';

/** O estado do aplicativo com um backend de mentira. Usar o que o teste não definiu é um erro. */
export function appWith(gateways: Partial<Gateways>) {
  const missing = (name: string) => () => {
    throw new Error(`o teste não esperava ${name}`);
  };
  const part = (group: string) => new Proxy({}, { get: (_, name) => missing(`${group}.${String(name)}`) });
  const app = new AppState(
    new Proxy(gateways, { get: (own, group: string) => own[group as keyof Gateways] ?? part(group) }) as Gateways,
  );
  // Os textos conferidos não podem depender do idioma de quem roda os testes.
  app.settings = { ...app.settings, language: 'pt' };
  return app;
}
