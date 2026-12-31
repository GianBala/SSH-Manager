import { asFailure, describe } from '../domain/failure';
import { tr } from '../domain/i18n';
import { type AuthorizedKey, hasWayIn, type Incoming, isLastWayIn, type KeyLimits, keyName, type Overview, stateOf } from '../domain/this-computer';
import type { AppState } from './app-state.svelte';

const EVERY = 3000;
/** O resto muda pouco, e lê-lo custa mais. */
const OVERVIEW_EVERY = 15_000;

/** O que está em andamento, para o botão certo mostrar. */
export type Work = 'on' | 'off' | 'public' | 'inspect' | 'passwords' | 'authorize' | 'revoke' | 'active' | 'limits' | 'end';

export interface KeyLimitsRequest {
  name: string;
  limits: KeyLimits;
  hardware: boolean;
  /** O servidor do Windows não tem agente, janelas X11 nem `~/.ssh/rc`. */
  windows: boolean;
  /** Em quantas linhas a chave aparece. Depois de salvar, fica uma. */
  copies: number;
  /** Senhas estão bloqueadas, e só esta chave garante a entrada. */
  lastWayIn: boolean;
}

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
    if (!(await this.#run('on', () => this.#gateway.turnOn())) || !this.overview) return;
    const { passwords, keys } = this.overview;
    // A tela explica o que falta.
    if (stateOf(this.overview) !== 'on') return;
    // Ligar com senhas deixa o computador aberto a quem tentar adivinhar uma.
    if (passwords !== false && keys && hasWayIn(keys)) {
      return this.app.notify(tr('Outros aparelhos da rede já podem entrar, também com senha'), {
        label: tr('Aceitar só chaves'),
        run: () => this.setPasswords(false),
      });
    }
    this.app.notify(tr('Outros aparelhos da rede já podem entrar'));
  }

  async allowPublic(allowed: boolean) {
    if (allowed) {
      const confirmed = await this.app.ask('confirm', {
        title: tr('Liberar em redes públicas?'),
        text: tr('Em redes como as de cafés, hotéis e aeroportos, qualquer pessoa conectada poderá tentar entrar neste computador.'),
        action: tr('Liberar'),
      });
      if (!confirmed) return;
    }
    const done = await this.#run('public', () => this.#gateway.allowPublic(allowed));
    if (done) this.app.notify(allowed ? tr('Redes públicas liberadas') : tr('Redes públicas bloqueadas'));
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
    if (!done) return;
    if (allowed) this.app.notify(tr('Senhas voltaram a ser aceitas'));
    // Com exceções, a tela diz o que ainda é aceito.
    else this.app.notify(this.overview?.passwordExceptions ? tr('Senhas bloqueadas, mas com exceções') : tr('Agora só entra quem tem uma chave autorizada'));
  }

  async authorize() {
    const note = this.overview?.keysProtected
      ? tr('A chave vai valer para todas as contas de administrador deste computador.')
      : tr('Quem tiver a chave privada correspondente entra na sua conta sem digitar a senha.');
    // Com a janela aberta, para corrigir o que foi colado.
    let inactive = false;
    const line = await this.app.ask('authorize', { note, pick: () => this.#gateway.pickPublicKey() }, async (text) => {
      inactive = false;
      try {
        await this.#gateway.authorize(text);
      } catch (error) {
        if (asFailure(error).code !== 'keyInactive') throw error;
        inactive = true;
      }
    });
    await this.refresh();
    if (!line) return;
    if (inactive) return this.#offerActivation(line.trim());
    // A chave em si, que não muda com o comentário nem com os limites.
    const material = line.match(/AAAA[\w+/=]+/)?.[0];
    const added = material && this.overview?.keys?.find((k) => k.line.includes(material));
    this.app.notify(tr('Chave autorizada'), added && added.limits ? { label: tr('Editar limites'), run: () => this.editLimits(added) } : undefined);
  }

  async #offerActivation(line: string) {
    const wanted = await this.app.ask('confirm', {
      title: tr('Essa chave está desativada'),
      text: tr('Ela já está na lista. Reativada, volta a entrar com os limites que tinha.'),
      safe: true,
      action: tr('Reativar'),
    });
    if (wanted && (await this.#run('active', () => this.#gateway.setActive(line, true)))) this.app.notify(tr('Chave reativada'));
  }

  /** Desativa ou reativa uma chave, que continua na lista. */
  async setActive(key: AuthorizedKey, active: boolean) {
    if (!active && this.overview && isLastWayIn(this.overview, key)) {
      const confirmed = await this.app.ask('confirm', {
        title: tr('Desativar {0}?', keyName(key)),
        text: tr('Este computador só aceita chaves, e esta é a última com acesso completo. Sem ela, você pode não conseguir entrar de outro aparelho.'),
        action: tr('Desativar'),
      });
      if (!confirmed) return;
    }
    const change = (to: boolean) => this.#run('active', () => this.#gateway.setActive(key.line, to));
    if (!(await change(active))) return;
    const text = active ? tr('{0} voltou a entrar', keyName(key)) : tr('{0} não entra até ser reativada', keyName(key));
    this.app.notify(text, { label: tr('Desfazer'), run: async () => void (await change(!active)) });
  }

  async editLimits(key: AuthorizedKey) {
    const { overview } = this;
    const before = key.limits;
    if (!overview || !before) return;
    const same = (k: AuthorizedKey) => k.fingerprint === key.fingerprint;
    const request: KeyLimitsRequest = {
      name: keyName(key),
      limits: before,
      hardware: key.hardware,
      windows: overview.windows,
      copies: overview.keys?.filter(same).length ?? 1,
      lastWayIn: isLastWayIn(overview, key),
    };
    // Com a janela aberta, para corrigir o que foi digitado.
    const done = await this.app.ask('keyLimits', request, (limits) => this.#gateway.setLimits(key.line, limits));
    await this.refresh();
    if (!done) return;
    this.app.notify(tr('Limites de {0} alterados', keyName(key)), {
      label: tr('Desfazer'),
      run: async () => {
        const line = this.overview?.keys?.find(same)?.line;
        if (line) await this.#run('limits', () => this.#gateway.setLimits(line, before));
      },
    });
  }

  async revoke(key: AuthorizedKey) {
    if (!(await this.#run('revoke', () => this.#gateway.revoke(key.line)))) return;
    this.app.notify(tr('{0} não entra mais', keyName(key)), {
      label: tr('Desfazer'),
      run: async () => void (await this.#run('authorize', () => this.#gateway.authorize(key.line))),
    });
  }

  /** Encerra uma conexão, ou várias da mesma pessoa. */
  async end(connections: [Incoming, ...Incoming[]]) {
    const [{ user, address }] = connections;
    const { length } = connections;
    const who = user ? `${user} (${address})` : address;
    const several = length > 1;
    const confirmed = await this.app.ask('confirm', {
      title: several ? tr('Encerrar as {0} conexões de {1}?', length, who) : tr('Encerrar a conexão de {0}?', who),
      text: several
        ? tr('O que estiver em andamento nelas será interrompido. A pessoa ainda poderá entrar de novo.')
        : tr('O que estiver em andamento nela será interrompido. A pessoa ainda poderá entrar de novo.'),
      action: several ? tr('Encerrar todas') : tr('Encerrar'),
    });
    if (confirmed) await this.#run('end', () => this.#gateway.end(connections));
  }

  async copyKey({ publicLine }: AuthorizedKey) {
    await this.app.report(async () => {
      await this.app.gateways.system.copy(publicLine);
      this.app.notify(tr('Chave pública copiada'));
    });
  }

  async copy(command: string) {
    await this.app.report(async () => {
      await this.app.gateways.system.copy(command);
      this.app.notify(tr('Comando copiado'));
    });
  }
}
