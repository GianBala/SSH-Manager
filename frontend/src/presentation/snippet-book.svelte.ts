import type { Snippet } from '../domain/snippet';
import type { AppState } from './app-state.svelte';
import type { Session } from './session.svelte';

/** Comandos salvos, e o envio deles às sessões. */
export class SnippetBook {
  list = $state.raw<Snippet[]>([]);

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
      this.app.notify(`${name} excluído`, {
        label: 'Desfazer',
        run: async () => {
          await this.gateway.restore(id);
          await this.refresh();
        },
      });
    });
  }

  /** Escreve o comando no terminal, para o usuário conferir ou completar. */
  paste(session: Session, { command }: Snippet) {
    if (session.phase !== 'open' || !session.screen) {
      this.app.notify('A sessão não está conectada');
      return false;
    }
    const tab = this.app.tabs.find((t) => t.sessions.includes(session));
    if (tab) this.app.showMode(tab, 'terminal');
    session.screen.paste(command);
    session.screen.focus();
    return true;
  }

  run(session: Session, snippet: Snippet) {
    if (this.paste(session, snippet)) session.send('\r');
  }

  /** Executa o snippet que o host pede ao conectar. Em uma reconexão, só se o usuário confirmar. */
  async connected(session: Session) {
    const host = this.app.hosts.find((h) => h.id === session.host?.id);
    const snippet = this.list.find((s) => s.id === host?.details.snippet);
    if (!snippet) return;
    if (session.snippetRan) {
      const confirmed = await this.app.ask('confirm', {
        title: 'Executar o snippet de novo?',
        text: `${session.title} executa ${snippet.name} ao conectar. Como é uma reconexão, confirme antes de repetir.`,
        command: snippet.command,
        action: 'Executar',
        cancel: 'Não executar',
      });
      if (!confirmed || session.phase !== 'open') return;
    }
    session.snippetRan = true;
    this.run(session, snippet);
  }
}
