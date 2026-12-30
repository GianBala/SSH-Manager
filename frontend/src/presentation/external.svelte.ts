import { tr } from '../domain/i18n';
import { destinationText, type ExternalConnection } from '../domain/external';
import { asFailure, describe } from '../domain/failure';
import type { AppState } from './app-state.svelte';

const EVERY = 3000;

/** Conexões SSH de outros programas, acompanhadas só enquanto a tela que as mostra está aberta. */
export class ExternalConnections {
  /** `null` até a primeira leitura. */
  list = $state.raw<ExternalConnection[] | null>(null);
  error = $state<string | null>(null);

  constructor(private readonly app: AppState) {}

  /** Lê agora e de tempos em tempos. Devolve como parar. */
  watch(): () => void {
    let timer: ReturnType<typeof setTimeout>;
    let stopped = false;
    const next = async () => {
      if (!document.hidden) await this.refresh();
      if (!stopped) timer = setTimeout(next, EVERY);
    };
    void next();
    return () => {
      stopped = true;
      clearTimeout(timer);
    };
  }

  async refresh() {
    try {
      this.list = await this.app.gateways.external.list();
      this.error = null;
    } catch (error) {
      this.error = describe(asFailure(error));
    }
  }

  async end(connection: ExternalConnection) {
    const { program, windowed, pid, started } = connection;
    const name = connection.host ?? destinationText(connection);
    const text = windowed
      ? tr('O {0} inteiro será fechado, com o que estiver aberto nele.', program)
      : tr('Comandos e transferências em andamento nela serão interrompidos.');
    await this.app.ask('confirm', { title: tr('Encerrar a conexão com {0}?', name), text, action: tr('Encerrar') }, () =>
      this.app.gateways.external.end(pid, started),
    );
    await this.refresh();
  }
}
