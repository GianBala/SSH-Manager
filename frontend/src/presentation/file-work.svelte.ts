import { tr, trIfKnown } from '../domain/i18n';
import type { Edit, Entry, FileOrder, OnConflict, Transfer, TransferRequest } from '../domain/files';
import { asFailure } from '../domain/failure';
import { isMoving, transferName, transferText } from '../domain/files';
import type { Host } from '../domain/host';
import { extensionOf, groupOf, type Program, programFor, standard } from '../domain/programs';
import type { AppState } from './app-state.svelte';
import { FolderPane, type Side } from './folder-pane.svelte';
import { Session } from './session.svelte';

/** Transferências concluídas que continuam à vista. */
const MAX_FINISHED = 20;

export interface TransferItem {
  transfer: Transfer;
  /** Dos dois lados. `null` é este computador, e `undefined`, uma sessão que já não existe. */
  from: Session | null | undefined;
  to: Session | null | undefined;
  /** A que tem a aba em que ela aparece. */
  owner: Session | undefined;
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
  /** Este computador ou outro servidor, à escolha do usuário. */
  readonly left: FolderPane;
  /** Sempre o servidor da sessão. */
  readonly right: FolderPane;
  /** Lado usado por último, onde o atalho de busca age. */
  current = $state<Side>('right');

  constructor(app: AppState, session: Session) {
    const pane = (side: Side, first: Session | null) => {
      const created: FolderPane = new FolderPane(
        side,
        app.gateways.files,
        first,
        () => app.settings.fileOrder,
        () => app.hosts.find((h) => h.id === created.session?.host?.id)?.details.folder ?? '',
        (folder) => app.notify(tr('A pasta inicial {0} não pôde ser aberta. Esta é a pessoal.', folder)),
      );
      return created;
    };
    this.left = pane('left', null);
    this.right = pane('right', session);
    void this.left.start();
    void this.right.start();
  }

  closeSearches() {
    this.left.closeSearch();
    this.right.closeSearch();
  }

  other = (side: Side) => (side === 'left' ? this.right : this.left);
}

/** O servidor aberto ao lado dos arquivos de uma sessão. */
export const guestOf = (session: Session): Session | null => session.panes?.left.session ?? null;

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

  get hosts() {
    return this.app.hosts;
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
      from.session,
      to.session,
      names.map((n) => from.pathOf(n)),
      folder ?? to.path,
    );
  }

  /** `null` é este computador. */
  async transfer(from: Session | null, to: Session | null, sources: string[], folder: string) {
    if (from?.remoteId === null || to?.remoteId === null) return;
    const request: TransferRequest = { from: from?.remoteId ?? null, to: to?.remoteId ?? null, sources, folder, onConflict: 'replace' };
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

  /** Repete uma transferência que falhou, agora nas conexões atuais. */
  async retry(item: TransferItem) {
    const { transfer, from, to } = item;
    if (!this.canRetry(item)) return;
    const again = () => this.gateways.files.retry(transfer.id, from?.remoteId ?? null, to?.remoteId ?? null);
    if (await this.app.report(again)) this.forget(transfer.id);
  }

  canRetry = ({ transfer, from, to }: TransferItem) =>
    transfer.state === 'failed' && [from, to].every((side) => side === null || (side?.phase === 'open' && side.remoteId !== null));

  cancel(id: number) {
    void this.app.report(() => this.gateways.files.cancel(id));
  }

  forget(id: number) {
    this.transfers = this.transfers.filter((t) => t.transfer.id !== id);
  }

  forgetFinished(session: Session) {
    for (const t of this.transfers) if (t.owner === session && !isMoving(t.transfer)) this.forget(t.transfer.id);
  }

  transferChanged(transfer: Transfer) {
    const known = this.transfers.find((t) => t.transfer.id === transfer.id);
    const item = known ? { ...known, transfer } : this.#newItem(transfer);
    this.transfers = known ? this.transfers.map((t) => (t === known ? item : t)) : [item, ...this.transfers];
    if (isMoving(transfer)) return;

    this.transfers.filter((t) => !isMoving(t.transfer)).slice(MAX_FINISHED).forEach((t) => this.forget(t.transfer.id));
    const { owner, to } = item;
    for (const pane of owner?.panes ? [owner.panes.left, owner.panes.right] : []) {
      if (pane.session === to && pane.path === transfer.folder) void pane.refresh();
    }
    const watching = owner && this.app.active?.focused === owner && this.app.active.mode === 'files';
    if (!watching && transfer.state !== 'cancelled') this.app.notify(`${transferName(transfer)}: ${transferText(transfer)}`);
  }

  #newItem(transfer: Transfer): TransferItem {
    const { sessions } = this.app;
    const all = [...sessions, ...this.app.guests];
    const side = (id: number | null) => (id === null ? null : all.find((s) => s.remoteId === id));
    const [from, to] = [side(transfer.from), side(transfer.to)];
    return { transfer, from, to, owner: sessions.find((s) => s === from || s === to) };
  }

  // ---------------------------------------------------- lado esquerdo

  /** Troca o computador do lado esquerdo. `null` é este. */
  async showLeft(session: Session, host: Host | null) {
    const pane = session.panes?.left;
    if (!pane || (pane.session?.host?.id ?? null) === (host?.id ?? null)) return;
    if (pane.session && !(await this.app.canClose([pane.session], tr('Fechar os arquivos de {0}', pane.session.title)))) return;
    this.#dismissGuest(pane);
    if (!host) return void (await pane.start());
    pane.change(new Session(-1, host));
    await this.#enter(pane);
  }

  /** Tenta de novo o que falhou em um lado. Se a conexão caiu, refaz a do lado esquerdo. */
  async again(pane: FolderPane) {
    if (pane.side === 'left' && pane.session && (pane.disconnected || pane.session.remoteId === null)) await this.#enter(pane);
    else await pane.refresh();
  }

  async #enter(pane: FolderPane) {
    const guest = pane.session!;
    const { files } = this.gateways;
    const old = guest.remoteId;
    guest.remoteId = null;
    guest.become('connecting');
    pane.fail(null);
    pane.loading = true;
    if (old !== null) await files.close(old).catch(() => {});
    try {
      const id = await this.app.connecting(guest.host!, () => files.open(guest.host!.id), (waiting) => guest.become(waiting ? 'confirming' : 'connecting'));
      // O usuário escolheu outro enquanto este conectava.
      if (pane.session !== guest) return void files.close(id);
      guest.remoteId = id;
      guest.become('open');
      await pane.refresh();
    } catch (error) {
      if (pane.session !== guest) return;
      pane.loading = false;
      if (asFailure(error).code === 'cancelled' && !pane.loaded) {
        pane.change(null);
        return void pane.start();
      }
      guest.become('failed');
      pane.fail(error);
    }
  }

  #dismissGuest(pane: FolderPane) {
    const guest = pane.session;
    if (!guest) return;
    this.#closeEdits(guest);
    pane.change(null);
    guest.become('ended');
    if (guest.remoteId !== null) void this.app.report(() => this.gateways.files.close(guest.remoteId!)).finally(() => (guest.remoteId = null));
  }

  // ----------------------------------------------------- pastas favoritas

  /** As do host que está em um lado. `null` neste computador. */
  favorites({ session }: FolderPane): string[] | null {
    return this.app.hosts.find((h) => h.id === session?.host?.id)?.favorites ?? null;
  }

  async setFavorite({ session }: FolderPane, folder: string, favorite: boolean) {
    await this.app.report(async () => {
      await this.gateways.hosts.setFavorite(session!.host!.id, folder, favorite);
      await this.app.refreshHosts();
    });
  }

  // ------------------------------------------------- arquivos do servidor

  async #change(pane: FolderPane, action: (id: number) => Promise<void>, focus: string | null = null) {
    const id = pane.session?.remoteId ?? null;
    if (id === null) throw new Error(tr('a sessão foi encerrada'));
    try {
      await action(id);
    } finally {
      // Mesmo quando falha, parte do trabalho pode ter sido feita.
      void pane.refresh(focus);
    }
  }

  async createFolder(pane: FolderPane) {
    const data = { title: tr('Nova pasta'), label: tr('Nome'), value: '', action: tr('Criar') };
    await this.app.ask('name', data, (name) =>
      this.#change(pane, (id) => this.gateways.files.createFolder(id, pane.path, name), name),
    );
  }

  async rename(pane: FolderPane, { name }: Entry) {
    const data = { title: tr('Renomear {0}', name), label: tr('Novo nome'), value: name, action: tr('Renomear') };
    await this.app.ask('name', data, async (to) => {
      if (to !== name) await this.#change(pane, (id) => this.gateways.files.rename(id, pane.pathOf(name), to), to);
    });
  }

  async remove(pane: FolderPane) {
    const { chosen, chosenPaths } = pane;
    if (!chosen.length) return;
    const what = chosen.length === 1 ? chosen[0]!.name : tr('{0} itens', chosen.length);
    const inside = chosen.some((e) => e.kind === 'folder' && !e.link) ? tr(', com tudo o que houver nas pastas,') : '';
    const data = {
      title: tr('Excluir {0}?', what),
      text: tr('A exclusão{0} acontece direto em {1}, sem passar por uma lixeira. Não pode ser desfeita.', inside, pane.session?.title ?? ''),
      action: tr('Excluir'),
    };
    await this.app.ask('confirm', data, () => this.#change(pane, (id) => this.gateways.files.remove(id, chosenPaths)));
  }

  async permissions(pane: FolderPane) {
    const { chosen, chosenPaths } = pane;
    if (!chosen.length) return;
    const data = {
      title: chosen.length === 1 ? tr('Permissões de {0}', chosen[0]!.name) : tr('Permissões de {0} itens', chosen.length),
      mode: chosen[0]!.mode ?? 0o644,
      folder: chosen.some((e) => e.kind === 'folder' && !e.link),
    };
    await this.app.ask('permissions', data, ({ mode, inside }) =>
      this.#change(pane, (id) => this.gateways.files.setMode(id, chosenPaths, mode, inside)),
    );
  }

  async move(pane: FolderPane, names: string[], folder: string) {
    const paths = names.map((n) => pane.pathOf(n));
    await this.app.report(() => this.#change(pane, (id) => this.gateways.files.move(id, paths, folder)));
  }

  /** O que foi arrastado chegou: no outro lado é cópia, no mesmo é mudança de pasta. */
  drop(session: Session) {
    const { drag } = this;
    this.drag = null;
    if (!drag?.target) return;
    const { pane, folder } = drag.target;
    if (pane !== drag.from) void this.copy(session, drag.from, folder, drag.names);
    else if (pane.remote) void this.move(pane, drag.names, folder);
  }

  // -------------------------------------------------------------- edição

  /** Abre no programa escolhido para o tipo do arquivo, ou em `program`. */
  async edit(pane: FolderPane, entry: Entry, program?: Program) {
    const { session } = pane;
    if (!session || session.remoteId === null) return;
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
        run: () => this.openWith(pane, entry),
      });
    }
  }

  /** Deixa escolher o programa, só desta vez ou para todos os arquivos com a mesma extensão. */
  async openWith(pane: FolderPane, entry: Entry) {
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
    await this.edit(pane, entry, answer.program);
  }

  editChanged(edit: Edit) {
    const item = this.edits.find((e) => e.edit.id === edit.id);
    if (!item) return;
    this.#updateEdit(edit.id, { edit, dismissed: false });
    const owner = this.app.sessions.find((s) => s === item.session || guestOf(s) === item.session);
    if (edit.changed && owner && this.app.active?.focused !== owner) {
      this.app.notify(tr('{0} foi salvo', edit.name), {
        label: tr('Ver'),
        run: async () => this.app.show(owner),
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
        for (const { panes } of this.app.sessions) {
          for (const pane of panes ? [panes.left, panes.right] : []) if (pane.session === session) void pane.refresh();
        }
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
    if (session.panes) this.#dismissGuest(session.panes.left);
    this.#closeEdits(session);
  }

  #closeEdits(session: Session) {
    for (const { edit } of this.edits.filter((e) => e.session === session)) {
      void this.app.report(() => this.gateways.files.closeEdit(edit.id));
    }
    this.edits = this.edits.filter((e) => e.session !== session);
  }
}
