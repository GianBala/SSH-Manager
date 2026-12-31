import { STEADY, waitBefore } from '../domain/reconnection';

/**
 * Refaz uma conexão que caiu, com esperas cada vez maiores, até ela voltar ou alguém parar.
 * `attempt` devolve se vale tentar de novo.
 */
export function createReconnection(
  attempt: () => Promise<boolean>,
  on: {
    /** A próxima tentativa será em `at`, em milissegundos desde 1970. */
    waiting(at: number): void;
    trying(): void;
    gaveUp(): void;
  },
) {
  let tries = 0;
  /** Só a sequência mais recente continua. */
  let turn = 0;
  let skip = () => {};

  function leave() {
    turn++;
    skip();
  }

  return {
    /** A conexão caiu depois de `lasted` milissegundos aberta. */
    async start(lasted: number) {
      leave();
      const mine = turn;
      if (lasted >= STEADY) tries = 0;
      for (;;) {
        const wait = waitBefore(tries++);
        if (wait === null) {
          tries = 0;
          return on.gaveUp();
        }
        on.waiting(Date.now() + wait);
        await new Promise<void>((resolve) => {
          const timer = setTimeout(resolve, wait);
          skip = () => {
            clearTimeout(timer);
            resolve();
          };
        });
        if (mine !== turn) return;
        on.trying();
        const again = await attempt();
        if (mine !== turn || !again) return;
      }
    },
    /** Tenta agora, sem esperar o resto do tempo. */
    hurry: () => skip(),
    /** O usuário assumiu: a próxima queda começa a contar do zero. */
    stop() {
      leave();
      tries = 0;
    },
  };
}
