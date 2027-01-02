import { tr } from '../domain/i18n';
import type { Snippet } from '../domain/snippet';
import { fillVariables, type Shell, variablesOf } from '../domain/snippet-variables';
import type { AppState } from './app-state.svelte';
import type { Session } from './session.svelte';

/** Comandos salvos, e o envio deles às sessões. */
export class SnippetBook {
  list = $state.raw<Snippet[]>([]);
  /** Os últimos valores usados. Só até o aplicativo fechar, porque um deles pode ser uma senha. */
  readonly #values = new Map<string, Record<string, string>>();

  constructor(private readonly app: AppState) {}

  private get gateway() {
    return this.app.gateways.snippets;
  }

  async refresh() {
    this.list = await this.gateway.list();
  }

  /** Cria um snippet ou, com `current`, muda um existente. */
  async edit(current: Snippet | null) {
    await this.app.ask('snippet', current, async (details) => {
      if (current) await this.gateway.update(current.id, details);
      else await this.gateway.create(details);
      await this.refresh();
    });
  }

  async remove({ id, name }: Snippet) {
    await this.app.report(async () => {
      await this.gateway.remove(id);
      await this.refresh();
      this.app.notify(tr('{0} excluído', name), {
        label: tr('Desfazer'),
        run: async () => {
          await this.gateway.restore(id);
          await this.refresh();
        },
      });
    });
  }

  /** Escreve o comando no terminal, para o usuário conferir ou completar. */
  async paste(session: Session, snippet: Snippet) {
    await this.#write(session, snippet, tr('Colar'));
  }

  async run(session: Session, snippet: Snippet) {
    const written = await this.#write(session, snippet, tr('Executar'));
    if (!written) return false;
    session.send('\r');
    if (session.offer?.id === snippet.id) session.offer = null;
    return true;
  }

  /** Devolve se o comando chegou ao terminal. */
  async #write(session: Session, snippet: Snippet, action: string) {
    if (!this.#ready(session)) return false;
    const command = await this.#complete(session, snippet, action);
    // A sessão pode ter caído enquanto o usuário preenchia os valores.
    if (command === null || !this.#ready(session)) return false;
    const tab = this.app.tabs.find((t) => t.sessions.includes(session));
    if (tab) this.app.showMode(tab, 'terminal');
    session.screen!.paste(command);
    session.screen!.focus();
    return true;
  }

  #ready(session: Session) {
    if (session.takesCommands && session.screen) return true;
    this.app.notify(session.refused ? tr('Este acesso não inclui o terminal') : tr('A sessão não está conectada'));
    return false;
  }

  /** O comando com os valores que o usuário der. `null` se ele desistir. */
  async #complete(session: Session, { id, name, command }: Snippet, action: string): Promise<string | null> {
    const names = variablesOf(command);
    if (!names.length) return command;
    const shell = this.#shellOf(session);
    const title = session.host ? tr('{0} em {1}', name, session.title) : name;
    const values = await this.app.ask('variables', { title, command, names, values: this.#values.get(id) ?? {}, shell, action });
    if (!values) return null;
    this.#values.set(id, values);
    return fillVariables(command, values, shell);
  }

  #shellOf({ host }: Session): Shell {
    if (!host) return navigator.userAgent.includes('Windows') ? 'windows' : 'posix';
    return this.app.hosts.find((h) => h.id === host.id)?.os === 'windows' ? 'windows' : 'posix';
  }

  /**
   * Executa o snippet que o host pede ao conectar. Em uma reconexão, ou se faltam valores e o usuário
   * está em outro lugar, a sessão só o oferece: uma janela receberia o que ele digita ali, e o Enter.
   */
  async connected(session: Session, automatic: boolean) {
    const host = this.app.hosts.find((h) => h.id === session.host?.id);
    const snippet = this.list.find((s) => s.id === host?.details.snippet);
    if (!snippet) return;
    const asks = variablesOf(snippet.command).length > 0;
    if (automatic || session.snippetRan || (asks && !this.app.isWatching(session))) session.offer = snippet;
    else await this.#start(session, snippet);
  }

  /** O usuário aceitou o snippet que a sessão oferece. */
  async runOffer(session: Session) {
    if (session.offer) await this.#start(session, session.offer);
  }

  async #start(session: Session, snippet: Snippet) {
    if (await this.run(session, snippet)) session.snippetRan = true;
  }
}
