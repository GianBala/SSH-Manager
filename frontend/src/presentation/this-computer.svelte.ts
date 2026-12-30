import { asFailure, describe } from '../domain/failure';
import { tr } from '../domain/i18n';
import { type AuthorizedKey, hasWayIn, type Incoming, keyName, type Overview } from '../domain/this-computer';
import type { AppState } from './app-state.svelte';

const EVERY = 3000;
/** O resto muda pouco, e lê-lo custa mais. */
const OVERVIEW_EVERY = 15_000;

/** O que está em andamento, para o botão certo mostrar. */
export type Work = 'on' | 'off' | 'inspect' | 'passwords' | 'authorize' | 'revoke' | 'end';

/** Este computador como servidor, acompanhado só enquanto a tela dele está aberta. */
export class ThisComputer {
  /** `null` até a primeira leitura. */
  overview = $state.raw<Overview | null>(null);
  incoming = $state.raw<Incoming[]>([]);
  error = $state<string | null>(null);
  work = $state<Work | null>(null);
  /** Quando ele começou. */
  workSince = $state(0);

  constructor(private readonly app: AppState) {}

  get #gateway() {
    return this.app.gateways.computer;
  }

  /** Lê agora e de tempos em tempos. Devolve como parar. */
  watch(): () => void {
    let timer: ReturnType<typeof setTimeout>;
    let stopped = false;
    let read = -Infinity;
    const next = async () => {
      if (!document.hidden && !this.work) {
        const due = performance.now() - read >= OVERVIEW_EVERY;
        if (due) read = performance.now();
        await Promise.all([due && this.refresh(), this.refreshIncoming()]);
      }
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
      this.overview = await this.#gateway.overview();
      this.error = null;
    } catch (error) {
      this.error = describe(asFailure(error));
    }
  }

  async refreshIncoming() {
    // Uma falha aqui também aparece na leitura principal.
    this.incoming = await this.#gateway.incoming().catch(() => []);
  }

  /** Executa uma mudança, que pode pedir a permissão do sistema. Devolve se deu certo. */
  async #run(work: Work, task: () => Promise<void>): Promise<boolean> {
    if (this.work) return false;
    this.workSince = Date.now();
    this.work = work;
    let command: string | null = null;
    const done = await this.app.report(async () => {
      try {
        await task();
      } catch (error) {
        const failure = asFailure(error);
        if (failure.code !== 'needsTerminal') throw error;
        ({ command } = failure);
      }
    });
    await Promise.all([this.refresh(), this.refreshIncoming()]);
    this.work = null;
    if (command !== null) await this.#offer(command);
    return done && command === null;
  }

  /** Sem como pedir a permissão, resta ao usuário executar o comando. */
  async #offer(command: string) {
    const wanted = await this.app.ask('confirm', {
      title: tr('Execute em um terminal'),
      text: tr('Este sistema não tem uma janela para pedir a senha de administrador. O comando abaixo faz o mesmo:'),
      command,
      safe: true,
      action: tr('Copiar comando'),
      cancel: tr('Fechar'),
    });
    if (wanted) await this.app.report(() => this.app.gateways.system.copy(command));
  }

  async turnOn() {
    if (await this.#run('on', () => this.#gateway.turnOn())) this.app.notify(tr('Outros aparelhos da rede já podem entrar'));
  }

  async turnOff() {
    const count = this.incoming.length;
    const text = [
      tr('Ninguém novo conseguirá entrar, nem depois de reiniciar o computador. As chaves autorizadas continuam guardadas.'),
      count === 1 && tr('Há 1 conexão aberta, que continua até ser encerrada.'),
      count > 1 && tr('Há {0} conexões abertas, que continuam até serem encerradas.', count),
    ].filter(Boolean).join(' ');
    if (await this.app.ask('confirm', { title: tr('Desligar o acesso a este computador?'), text, action: tr('Desligar') })) {
      await this.#run('off', () => this.#gateway.turnOff());
    }
  }

  inspect = () => this.#run('inspect', () => this.#gateway.inspect());

  async setPasswords(allowed: boolean) {
    if (allowed === this.overview?.passwords) return;
    if (!allowed) {
      // As chaves escondidas são conferidas depois da permissão.
      if (this.overview?.keys && !hasWayIn(this.overview.keys)) {
        return this.app.notify(tr('Autorize uma chave antes, ou você também ficaria de fora'));
      }
      const confirmed = await this.app.ask('confirm', {
        title: tr('Aceitar só chaves?'),
        text: tr('Vale para todas as contas deste computador. Antes, entre com a chave a partir do outro aparelho para ter certeza de que ela funciona. Quem já está conectado não cai.'),
        action: tr('Aceitar só chaves'),
      });
      if (!confirmed) return;
    }
    const done = await this.#run('passwords', () => this.#gateway.setPasswords(allowed));
    if (done) this.app.notify(allowed ? tr('Senhas voltaram a ser aceitas') : tr('Agora só entra quem tem uma chave autorizada'));
  }

  async authorize() {
    const note = this.overview?.keysProtected
      ? tr('A chave vai valer para todas as contas de administrador deste computador.')
      : tr('Quem tiver a chave privada correspondente entra na sua conta sem digitar a senha.');
    // Com a janela aberta, para corrigir o que foi colado.
    const done = await this.app.ask('authorize', { note, pick: () => this.#gateway.pickPublicKey() }, (text) => this.#gateway.authorize(text));
    if (done) this.app.notify(tr('Chave autorizada'));
    await this.refresh();
  }

  async revoke(key: AuthorizedKey) {
    if (!(await this.#run('revoke', () => this.#gateway.revoke(key.line)))) return;
    this.app.notify(tr('{0} não entra mais', keyName(key)), {
      label: tr('Desfazer'),
      run: async () => void (await this.#run('authorize', () => this.#gateway.authorize(key.line))),
    });
  }

  async end({ pid, started, user, address }: Incoming) {
    const title = tr('Encerrar a conexão de {0}?', user ? `${user} (${address})` : address);
    const text = tr('O que estiver em andamento nela será interrompido. A pessoa ainda poderá entrar de novo.');
    if (await this.app.ask('confirm', { title, text, action: tr('Encerrar') })) {
      await this.#run('end', () => this.#gateway.end(pid, started));
    }
  }

  async copy(command: string) {
    await this.app.report(async () => {
      await this.app.gateways.system.copy(command);
      this.app.notify(tr('Comando copiado'));
    });
  }
}
