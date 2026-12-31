import { tr, trIfKnown } from '../domain/i18n';
import type { Edit, Entry, Direction, FileOrder, OnConflict, Transfer, TransferRequest } from '../domain/files';
import { asFailure } from '../domain/failure';
import { isMoving, transferName, transferText } from '../domain/files';
import { extensionOf, groupOf, type Program, programFor, standard } from '../domain/programs';
import type { AppState } from './app-state.svelte';
import { FolderPane, type Side } from './folder-pane.svelte';
import type { Session } from './session.svelte';

/** Transferências concluídas que continuam à vista. */
const MAX_FINISHED = 20;

export interface TransferItem {
  transfer: Transfer;
  session: Session | undefined;
}

export interface EditItem {
  edit: Edit;
  session: Session;
  /** O usuário preferiu não enviar agora. Volta a perguntar quando ele salvar de novo. */
  dismissed: boolean;
  sending: boolean;
}

/** O que está sendo arrastado, e sobre o quê. */
export interface Drag {
  from: FolderPane;
  names: string[];
  icon: 'file' | 'folder';
  x: number;
  y: number;
  /** Pasta que receberia os arquivos se fossem soltos agora. */
  target: { pane: FolderPane; folder: string } | null;
}

/** Os dois lados do gerenciador de arquivos de uma sessão. */
export class FilePanes {
  readonly local: FolderPane;
  readonly remote: FolderPane;
  /** Lado usado por último, onde o atalho de busca age. */
  current = $state<Side>('remote');

  constructor(app: AppState, session: Session) {
    const { files } = app.gateways;
    const order = () => app.settings.fileOrder;
    this.local = new FolderPane('local', files, () => null, order);
    const first = () => app.hosts.find((h) => h.id === session.host?.id)?.details.folder ?? '';
    this.remote = new FolderPane('remote', files, () => session.remoteId, order, first, (folder) =>
      app.notify(tr('A pasta inicial {0} não pôde ser aberta. Esta é a pessoal.', folder)),
    );
    void this.local.start();
    void this.remote.start();
  }

  closeSearches() {
    this.local.closeSearch();
    this.remote.closeSearch();
  }

  other = (side: Side) => (side === 'local' ? this.remote : this.local);
}

/** Transferências, edições e as demais ações com arquivos. */
export class FileWork {
  transfers = $state.raw<TransferItem[]>([]);
  edits = $state.raw<EditItem[]>([]);
  drag = $state.raw<Drag | null>(null);
  /** Arquivos de outro programa estão sobre a janela. */
  dropping = $state(false);
  readonly moving = $derived(this.transfers.filter((t) => isMoving(t.transfer)));

  constructor(private readonly app: AppState) {}

  private get gateways() {
    return this.app.gateways;
  }

  get order() {
    return this.app.settings.fileOrder;
  }
  set order(fileOrder: FileOrder) {
    this.app.changeSettings({ fileOrder });
  }

  // ------------------------------------------------------ transferências

  /** Copia o que está selecionado em um lado para a pasta aberta no outro, ou para `folder`. */
  async copy(session: Session, from: FolderPane, folder?: string, names = from.chosen.map((e) => e.name)) {
    if (!session.panes || !names.length) return;
    const to = session.panes.other(from.side);
    await this.transfer(
      session,
      from.side === 'local' ? 'upload' : 'download',
      names.map((n) => from.pathOf(n)),
      folder ?? to.path,
    );
  }

  async transfer(session: Session, direction: Direction, sources: string[], folder: string) {
    if (session.remoteId === null) return;
    const request: TransferRequest = { session: session.remoteId, direction, sources, folder, onConflict: 'replace' };
    await this.app.report(async () => {
      const names = await this.gateways.files.conflicts(request);
      if (names.length) {
        const answer: OnConflict | null = await this.app.ask('conflict', { names, total: sources.length });
        if (!answer) return;
        request.onConflict = answer;
      }
      await this.gateways.files.start(request);
    });
  }

  /** Repete uma transferência que falhou, agora na conexão atual da sessão. */
  async retry({ transfer, session }: TransferItem) {
    const id = session?.remoteId ?? null;
    if (id === null) return;
    const started = await this.app.report(async () => void (await this.gateways.files.retry(transfer.id, id)));
    if (started) this.forget(transfer.id);
  }

  canRetry = ({ transfer, session }: TransferItem) =>
    transfer.state === 'failed' && session?.phase === 'open';

  cancel(id: number) {
    void this.app.report(() => this.gateways.files.cancel(id));
  }

  forget(id: number) {
    this.transfers = this.transfers.filter((t) => t.transfer.id !== id);
  }

  forgetFinished(session: Session) {
    for (const t of this.transfers) if (t.session === session && !isMoving(t.transfer)) this.forget(t.transfer.id);
  }

  transferChanged(transfer: Transfer) {
    const known = this.transfers.find((t) => t.transfer.id === transfer.id);
    const item = { transfer, session: known?.session ?? this.app.sessions.find((s) => s.remoteId === transfer.session) };
    this.transfers = known ? this.transfers.map((t) => (t === known ? item : t)) : [item, ...this.transfers];
    if (isMoving(transfer)) return;

    this.transfers.filter((t) => !isMoving(t.transfer)).slice(MAX_FINISHED).forEach((t) => this.forget(t.transfer.id));
    const { session } = item;
    const pane = session?.panes?.[transfer.direction === 'upload' ? 'remote' : 'local'];
    if (pane?.path === transfer.folder) void pane.refresh();
    const watching = session && this.app.active?.focused === session && this.app.active.mode === 'files';
    if (!watching && transfer.state !== 'cancelled') this.app.notify(`${transferName(transfer)}: ${transferText(transfer)}`);
  }

  // ----------------------------------------------------- pastas favoritas

  /** As do host que está em um lado. `null` neste computador. */
  favorites(session: Session, pane: FolderPane): string[] | null {
    if (pane.side === 'local') return null;
    return this.app.hosts.find((h) => h.id === session.host?.id)?.favorites ?? null;
  }

  async setFavorite(session: Session, folder: string, favorite: boolean) {
    await this.app.report(async () => {
      await this.gateways.hosts.setFavorite(session.host!.id, folder, favorite);
      await this.app.refreshHosts();
    });
  }

  // ------------------------------------------------- arquivos do servidor

  async #change(session: Session, action: (id: number) => Promise<void>, focus: string | null = null) {
    const id = session.remoteId;
    if (id === null) throw new Error(tr('a sessão foi encerrada'));
    try {
      await action(id);
    } finally {
      // Mesmo quando falha, parte do trabalho pode ter sido feita.
      void session.panes?.remote.refresh(focus);
    }
  }

  async createFolder(session: Session, pane: FolderPane) {
    const data = { title: tr('Nova pasta'), label: tr('Nome'), value: '', action: tr('Criar') };
    await this.app.ask('name', data, (name) =>
      this.#change(session, (id) => this.gateways.files.createFolder(id, pane.path, name), name),
    );
  }

  async rename(session: Session, pane: FolderPane, { name }: Entry) {
    const data = { title: tr('Renomear {0}', name), label: tr('Novo nome'), value: name, action: tr('Renomear') };
    await this.app.ask('name', data, async (to) => {
      if (to !== name) await this.#change(session, (id) => this.gateways.files.rename(id, pane.pathOf(name), to), to);
    });
  }

  async remove(session: Session, pane: FolderPane) {
    const { chosen, chosenPaths } = pane;
    if (!chosen.length) return;
    const what = chosen.length === 1 ? chosen[0]!.name : tr('{0} itens', chosen.length);
    const inside = chosen.some((e) => e.kind === 'folder' && !e.link) ? tr(', com tudo o que houver nas pastas,') : '';
    const data = {
      title: tr('Excluir {0}?', what),
      text: tr('A exclusão{0} acontece direto em {1}, sem passar por uma lixeira. Não pode ser desfeita.', inside, session.title),
      action: tr('Excluir'),
    };
    await this.app.ask('confirm', data, () => this.#change(session, (id) => this.gateways.files.remove(id, chosenPaths)));
  }

  async permissions(session: Session, pane: FolderPane) {
    const { chosen, chosenPaths } = pane;
    if (!chosen.length) return;
    const data = {
      title: chosen.length === 1 ? tr('Permissões de {0}', chosen[0]!.name) : tr('Permissões de {0} itens', chosen.length),
      mode: chosen[0]!.mode ?? 0o644,
      folder: chosen.some((e) => e.kind === 'folder' && !e.link),
    };
    await this.app.ask('permissions', data, ({ mode, inside }) =>
      this.#change(session, (id) => this.gateways.files.setMode(id, chosenPaths, mode, inside)),
    );
  }

  async move(session: Session, pane: FolderPane, names: string[], folder: string) {
    const paths = names.map((n) => pane.pathOf(n));
    await this.app.report(() => this.#change(session, (id) => this.gateways.files.move(id, paths, folder)));
  }

  /** O que foi arrastado chegou: no outro lado é cópia, no mesmo é mudança de pasta. */
  drop(session: Session) {
    const { drag } = this;
    this.drag = null;
    if (!drag?.target) return;
    const { pane, folder } = drag.target;
    if (pane !== drag.from) void this.copy(session, drag.from, folder, drag.names);
    else if (pane.side === 'remote') void this.move(session, pane, drag.names, folder);
  }

  // -------------------------------------------------------------- edição

  /** Abre no programa escolhido para o tipo do arquivo, ou em `program`. */
  async edit(session: Session, pane: FolderPane, entry: Entry, program?: Program) {
    if (session.remoteId === null) return;
    const { name } = entry;
    const chosen = program ?? programFor(name, this.app.settings.programs, this.app.fileGroups);
    try {
      const edit = await this.gateways.files.edit(session.remoteId, pane.pathOf(name), chosen.path || null);
      if (!this.edits.some((e) => e.edit.id === edit.id)) {
        this.edits = [...this.edits, { edit, session, dismissed: false, sending: false }];
      }
      const where = chosen.path ? tr(' em {0}', trIfKnown(chosen.name)) : '';
      this.app.notify(tr('{0} aberto{1}. Se você salvar alterações, poderá enviá-las de volta.', name, where));
    } catch (error) {
      const failure = asFailure(error);
      if (failure.code !== 'programMissing') return void this.app.report(() => Promise.reject(error));
      this.app.notify(tr('{0} não está mais neste computador', trIfKnown(chosen.name)), {
        label: tr('Escolher outro'),
        run: () => this.openWith(session, pane, entry),
      });
    }
  }

  /** Deixa escolher o programa, só desta vez ou para todos os arquivos com a mesma extensão. */
  async openWith(session: Session, pane: FolderPane, entry: Entry) {
    const { settings, fileGroups } = this.app;
    const extension = extensionOf(entry.name);
    const answer = await this.app.chooseProgram({
      title: tr('Abrir {0} com', entry.name),
      action: tr('Abrir'),
      extensions: [extension ?? 'txt'],
      current: programFor(entry.name, settings.programs, fileGroups),
      standard: standard(groupOf(extension, fileGroups)?.opensByDefault ?? false),
      remember: extension,
    });
    if (!answer) return;
    if (extension && answer.always) this.app.setProgram({ extension }, answer.program);
    await this.edit(session, pane, entry, answer.program);
  }

  editChanged(edit: Edit) {
    const item = this.edits.find((e) => e.edit.id === edit.id);
    if (!item) return;
    this.#updateEdit(edit.id, { edit, dismissed: false });
    if (edit.changed && this.app.active?.focused !== item.session) {
      this.app.notify(tr('{0} foi salvo', edit.name), {
        label: tr('Ver'),
        run: async () => this.app.show(item.session),
      });
    }
  }

  async sendEdit({ edit, session }: EditItem) {
    this.#updateEdit(edit.id, { sending: true });
    await this.app.report(async () => {
      if (session.remoteId === null) throw new Error(tr('reconecte a sessão para enviar o arquivo'));
      let sent = await this.gateways.files.sendEdit(edit.id, session.remoteId, false);
      if (!sent) {
        const data = {
          title: tr('{0} mudou no servidor', edit.name),
          text: tr('Alguém alterou este arquivo depois que você o abriu. Enviar o seu apaga essa alteração.'),
          action: tr('Enviar mesmo assim'),
        };
        sent = (await this.app.ask('confirm', data, async () => {
          await this.gateways.files.sendEdit(edit.id, session.remoteId!, true);
        })) !== null;
      }
      if (sent) {
        this.app.notify(tr('{0} enviado', edit.name));
        void session.panes?.remote.refresh();
      }
    });
    this.#updateEdit(edit.id, { sending: false });
  }

  dismissEdit(id: number) {
    this.#updateEdit(id, { dismissed: true });
  }

  #updateEdit(id: number, change: Partial<EditItem>) {
    this.edits = this.edits.map((e) => (e.edit.id === id ? { ...e, ...change } : e));
  }

  pendingEdits = (sessions: Session[]) => this.edits.filter((e) => e.edit.changed && sessions.includes(e.session));

  /** A sessão foi fechada pelo usuário: as edições dela acabam. */
  release(session: Session) {
    session.panes?.closeSearches();
    for (const { edit } of this.edits.filter((e) => e.session === session)) {
      void this.app.report(() => this.gateways.files.closeEdit(edit.id));
    }
    this.edits = this.edits.filter((e) => e.session !== session);
  }
}
