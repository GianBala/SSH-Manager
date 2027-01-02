import { languageOf, tr, useLanguage } from '../domain/i18n';
import { createAutosave } from '../application/autosave';
import type { Gateways, Licenses } from '../application/gateways';
import { withTrust } from '../application/with-trust';
import { type BackupCount, countText } from '../domain/backup';
import { asFailure, describe, type IdentityFailure } from '../domain/failure';
import type { OnConflict } from '../domain/files';
import { type Host, type ImportCandidate, label } from '../domain/host';
import { type NewKey, type SshKey, suggestName } from '../domain/key';
import { type FileGroup, type GroupId, type InstalledProgram, groupNames, parseExtension, type Program, programFor, type ProgramList, standard } from '../domain/programs';
import { cleanPaste, runsOnPaste } from '../domain/paste';
import type { Answer, Question } from '../domain/question';
import { defaults, limitFontSize, parseSettings, type Settings } from '../domain/settings';
import type { SnippetDetails } from '../domain/snippet';
import type { Shell } from '../domain/snippet-variables';
import type { KeyLimits } from '../domain/this-computer';
import { stamp } from '../domain/time';
import type { ReverseTunnel, TunnelDetails } from '../domain/tunnel';
import { FilePanes, FileWork, guestOf } from './file-work.svelte';
import { Session, Tab } from './session.svelte';
import { SnippetBook } from './snippet-book.svelte';
import { ExternalConnections } from './external.svelte';
import { type KeyLimitsRequest, ThisComputer } from './this-computer.svelte';
import { TunnelBoard } from './tunnel-board.svelte';

export type View = 'hosts' | 'keys' | 'tunnels' | 'snippets' | 'live' | 'computer' | 'settings';
/** O que a paleta oferece: tudo, ou só onde conectar, em uma aba nova ou dividindo a atual. */
export type PaletteMode = 'all' | 'new' | 'split';

/** Sessões lado a lado em uma aba. */
export const MAX_SPLIT = 4;

/** Escolha do programa para um arquivo, ou para um tipo de arquivo. */
export interface ProgramRequest {
  title: string;
  action: string;
  /** Extensões que o programa precisa abrir. */
  extensions: string[];
  current: Program;
  /** O que o sistema usa quando nada foi escolhido. */
  standard: Program;
  /** Extensão para a qual a escolha pode ficar valendo. `null` não oferece. */
  remember: string | null;
}

export interface ProgramAnswer {
  program: Program;
  always: boolean;
}

/** Janelas do aplicativo: o que cada uma recebe e o que devolve. */
export interface Dialogs {
  question: { data: Question; answer: Answer };
  trust: { data: { host: string; failure: IdentityFailure }; answer: true };
  importHosts: { data: ImportCandidate[]; answer: string[] };
  generateKey: { data: null; answer: NewKey };
  licenses: { data: Promise<Licenses>; answer: true };
  importKey: { data: { name: string }; answer: { name: string; passphrase: string } };
  /** `cited` são as entradas do `~/.ssh/config` que usam o nome atual. */
  renameKey: { data: { name: string; cited: string[] }; answer: string };
  installKey: { data: { key: string; hosts: Host[] }; answer: string };
  confirm: {
    data: {
      title: string;
      text: string;
      action: string;
      cancel?: string;
      /** Nada se perde: o destaque e o Enter ficam com a ação. */
      safe?: boolean;
      /** Comando mostrado como está. */
      command?: string;
    };
    answer: true;
  };
  /** `null` para um novo. */
  snippet: { data: SnippetDetails | null; answer: SnippetDetails };
  /** Pede o que falta em um comando. `values` são os da última vez. */
  variables: {
    data: { title: string; command: string; names: string[]; values: Record<string, string>; shell: Shell; action: string };
    answer: Record<string, string>;
  };
  tunnel: { data: { current: TunnelDetails | null; hosts: Host[] }; answer: TunnelDetails };
  /** O que um túnel reverso deixa acessível, antes de ligar pela primeira vez. */
  reverse: { data: { host: string; details: ReverseTunnel }; answer: true };
  /** Pede a senha do arquivo. */
  backup: { data: 'export' | 'restore'; answer: string };
  /** Pede uma chave pública, colada ou de um arquivo. `pick` devolve `null` se o usuário desistir. */
  authorize: { data: { note: string; pick: () => Promise<string | null> }; answer: string };
  keyLimits: { data: KeyLimitsRequest; answer: KeyLimits };
  name: { data: { title: string; label: string; value: string; action: string }; answer: string };
  program: { data: ProgramRequest & { list: ProgramList; pick: () => Promise<Program | null> }; answer: ProgramAnswer };
  /** `total` é quantos itens seriam copiados. */
  conflict: { data: { names: string[]; total: number }; answer: OnConflict };
  permissions: { data: { title: string; mode: number; folder: boolean }; answer: { mode: number; inside: boolean } };
}
export type DialogKind = keyof Dialogs;

export interface OpenDialog<K extends DialogKind = DialogKind> {
  id: number;
  kind: K;
  data: Dialogs[K]['data'];
  /** Executado com a janela aberta; se falhar, ela mostra o erro e continua aberta. */
  attempt: (answer: Dialogs[K]['answer']) => Promise<void>;
  close: (answer: Dialogs[K]['answer'] | null) => void;
}

export interface Toast {
  id: number;
  message: string;
  action?: ToastAction;
}

export interface ToastAction {
  label: string;
  run: () => Promise<void>;
}

const BACKUP_EXTENSION = 'sshbackup';

/** Quanto o fechamento espera pelo que está sendo salvo, em milissegundos. */
const SAVE_LIMIT = 3000;

let nextId = 1;

export const citation = (entries: string[]) =>
  tr('O ~/.ssh/config cita esta chave em: {0}. O aplicativo não altera esse arquivo.', entries.join(', '));

/** Estado da janela e as ações que envolvem mais de uma tela. */
export class AppState {
  hosts = $state.raw<Host[]>([]);
  keys = $state.raw<SshKey[]>([]);
  loaded = $state(false);
  view = $state<View>('hosts');
  settings = $state.raw<Settings>(defaults);
  fileGroups = $state.raw<FileGroup[]>([]);
  tabs = $state.raw<Tab[]>([]);
  activeId = $state<number | null>(null);
  toast = $state.raw<Toast | null>(null);
  /** Em fila, uma por vez: uma pergunta nova nunca rouba o foco de quem está digitando. */
  dialogs = $state.raw<OpenDialog[]>([]);
  /** Chave recém-criada, para a tela animar o desenho dela. */
  newKey = $state<string | null>(null);
  palette = $state<PaletteMode | null>(null);
  /** Pedido para a tela de hosts abrir o cadastro de um host novo. */
  creatingHost = $state(false);

  /** O da tela vale até o sistema informar o dele. */
  #systemLanguage = $state(languageOf(navigator.language));
  /** Em uso, já resolvido o automático. */
  readonly language = $derived(this.settings.language === 'auto' ? this.#systemLanguage : this.settings.language);
  readonly active = $derived(this.tabs.find((t) => t.id === this.activeId) ?? null);
  readonly sessions = $derived(this.tabs.flatMap((t) => t.sessions));
  /** Servidores abertos ao lado dos arquivos de uma sessão. */
  readonly guests = $derived(this.sessions.map(guestOf).filter((guest) => guest !== null));
  readonly work = new FileWork(this);
  readonly snippets = new SnippetBook(this);
  readonly tunnels = new TunnelBoard(this);
  readonly external = new ExternalConnections(this);
  readonly computer = new ThisComputer(this);
  /** O que está ligado a algum servidor agora. */
  readonly liveCount = $derived([...this.sessions, ...this.guests].filter((s) => s.phase === 'open').length + this.work.moving.length + this.tunnels.live.length);

  readonly #saveSettings = createAutosave<Settings>(
    null,
    (settings) => this.gateways.settings.save(JSON.stringify(settings)),
    (status) => status.state === 'failed' && this.notify(describe(status.failure)),
  );

  /** O que cada tela precisa salvar antes de o aplicativo fechar. */
  readonly #pending = new Set([() => this.#saveSettings.flush()]);

  constructor(readonly gateways: Gateways) {
    useLanguage(() => this.language);
  }

  async start() {
    await this.report(async () => {
      await this.gateways.system.listen({
        hostsChanged: () => void this.report(() => this.refreshHosts()),
        question: (question, answer) => void this.ask('question', question).then(answer),
        transferChanged: (transfer) => this.work.transferChanged(transfer),
        tunnelChanged: (status) => this.tunnels.changed(status),
        editChanged: (edit) => this.work.editChanged(edit),
        dropping: (over) => (this.work.dropping = over),
        dropped: (paths) => this.dropped(paths),
        closing: () => this.#closing(),
      });
      await Promise.all([this.loadLanguage(), this.loadSettings(), this.loadFileGroups(), this.refreshAll()]);
    });
    this.loaded = true;
  }

  async loadLanguage() {
    this.#systemLanguage = languageOf((await this.gateways.system.language()) ?? '');
  }

  async loadSettings() {
    this.settings = parseSettings(await this.gateways.settings.load());
    await this.gateways.system.setWindowTheme(this.settings.appTheme);
  }

  changeSettings(change: Partial<Settings>) {
    this.settings = { ...this.settings, ...change };
    this.#saveSettings.change(this.settings);
    if (change.appTheme) void this.report(() => this.gateways.system.setWindowTheme(change.appTheme!));
  }

  async loadFileGroups() {
    this.fileGroups = await this.gateways.programs.groups();
  }

  // ------------------------------------------- programas que abrem arquivos

  /** Mostra os programas deste computador. `null` se o usuário desistir. */
  async chooseProgram(request: ProgramRequest): Promise<ProgramAnswer | null> {
    let list: ProgramList = { suited: [], others: [] as InstalledProgram[] };
    // Sem a lista, ainda dá para apontar o executável.
    await this.report(async () => (list = await this.gateways.programs.list(request.extensions)));
    return this.ask('program', { ...request, list, pick: () => this.gateways.programs.pick() });
  }

  setProgram(where: { group: GroupId } | { extension: string }, program: Program) {
    const { groups, extensions } = this.settings.programs;
    if ('extension' in where) {
      return this.changeSettings({ programs: { groups, extensions: { ...extensions, [where.extension]: program } } });
    }
    const { [where.group]: _, ...others } = groups;
    this.changeSettings({ programs: { groups: program.path ? { ...others, [where.group]: program } : others, extensions } });
  }

  forgetExtension(extension: string) {
    const { groups, extensions } = this.settings.programs;
    const { [extension]: _, ...others } = extensions;
    this.changeSettings({ programs: { groups, extensions: others } });
  }

  async chooseForGroup(group: FileGroup) {
    const name = tr(groupNames[group.id].name);
    const usual = standard(group.opensByDefault);
    const answer = await this.chooseProgram({
      title: tr('Abrir {0} com', name === 'PDF' ? name : name.toLowerCase()),
      action: tr('Usar este'),
      extensions: group.extensions,
      current: this.settings.programs.groups[group.id] ?? usual,
      standard: usual,
      remember: null,
    });
    if (answer) this.setProgram({ group: group.id }, answer.program);
  }

  /** Sem `extension`, pergunta qual é. */
  async chooseForExtension(extension?: string) {
    if (!extension) {
      const data = { title: tr('Nova exceção'), label: tr('Extensão, como .svg'), value: '', action: tr('Continuar') };
      const typed = await this.ask('name', data, async (text) => {
        if (!parseExtension(text)) throw new Error(tr('digite só a extensão, como .svg'));
      });
      if (typed === null) return;
      extension = parseExtension(typed)!;
    }
    const name = `arquivo.${extension}`;
    const answer = await this.chooseProgram({
      title: tr('Abrir .{0} com', extension),
      action: tr('Usar este'),
      extensions: [extension],
      current: programFor(name, this.settings.programs, this.fileGroups),
      standard: standard(this.fileGroups.some((g) => g.opensByDefault && g.extensions.includes(extension))),
      remember: null,
    });
    if (answer) this.setProgram({ extension }, answer.program);
  }

  zoom(step: number) {
    const fontSize = step === 0 ? defaults.fontSize : limitFontSize(this.settings.fontSize + step);
    if (fontSize !== this.settings.fontSize) this.changeSettings({ fontSize });
  }

  async refreshAll() {
    await Promise.all([this.refreshHosts(), this.refreshKeys(), this.snippets.refresh(), this.tunnels.refresh()]);
  }

  async refreshHosts() {
    this.hosts = await this.gateways.hosts.list();
  }

  async refreshKeys() {
    this.keys = await this.gateways.keys.list();
  }

  notify(message: string, action?: ToastAction) {
    this.toast = { id: nextId++, message, action };
  }

  /** Executa uma ação e avisa se ela falhar. Devolve se deu certo. */
  async report(action: () => Promise<unknown>): Promise<boolean> {
    try {
      await action();
      return true;
    } catch (error) {
      const failure = asFailure(error);
      if (failure.code !== 'cancelled') this.notify(describe(failure));
      return false;
    }
  }

  /** Abre uma janela e espera a resposta; `null` se o usuário desistir. */
  ask<K extends DialogKind>(
    kind: K,
    data: Dialogs[K]['data'],
    attempt: (answer: Dialogs[K]['answer']) => Promise<void> = async () => {},
  ): Promise<Dialogs[K]['answer'] | null> {
    return new Promise((resolve) => {
      const id = nextId++;
      const close = (answer: Dialogs[K]['answer'] | null) => {
        this.dialogs = this.dialogs.filter((d) => d.id !== id);
        resolve(answer);
      };
      const dialog: OpenDialog<K> = { id, kind, data, attempt, close };
      this.dialogs = [...this.dialogs, dialog as unknown as OpenDialog];
    });
  }

  go(view: View) {
    this.view = view;
    this.activeId = null;
  }

  // ------------------------------------------------------------- conexões

  /** Conecta pedindo a confirmação da identidade do servidor quando preciso. */
  connecting<T>(host: Host, attempt: () => Promise<T>, onconfirm = (_waiting: boolean) => {}) {
    return withTrust(
      attempt,
      async (failure) => {
        onconfirm(true);
        const accepted = await this.ask('trust', { host: label(host.details), failure });
        onconfirm(false);
        return accepted !== null;
      },
      (fingerprint, replace) => this.gateways.connections.trust(host.id, fingerprint, replace),
    );
  }

  /** O terminal da sessão está à vista e com o teclado, sem nada por cima. */
  isWatching(session: Session) {
    const tab = this.active;
    return tab?.focused === session && tab.mode === 'terminal' && !session.searching && !this.dialogs.length && !this.palette;
  }

  /** Abre uma sessão em uma aba nova. Sem `host`, é o terminal deste computador. */
  openSession(host: Host | null, origin: DOMRect | null = null) {
    const tab = new Tab(nextId++, new Session(nextId++, host), origin);
    this.tabs = [...this.tabs, tab];
    this.activeId = tab.id;
  }

  /** Abre uma sessão ao lado das que já estão na aba atual. */
  splitWith(host: Host | null) {
    const tab = this.active;
    if (!tab || tab.sessions.length >= MAX_SPLIT) return this.openSession(host);
    const session = new Session(nextId++, host);
    tab.sessions = [...tab.sessions, session];
    tab.focusedId = session.id;
  }

  askSplit() {
    if (!this.active) return;
    if (this.active.sessions.length < MAX_SPLIT) this.palette = 'split';
    else this.notify(tr('Uma aba mostra até {0} sessões lado a lado', MAX_SPLIT));
  }

  show(session: Session) {
    const tab = this.tabs.find((t) => t.sessions.includes(session));
    if (!tab) return;
    tab.focusedId = session.id;
    this.activeId = tab.id;
  }

  /** O usuário clicou em uma sessão, ou chegou nela pelo teclado. */
  focusSession(session: Session) {
    const tab = this.tabs.find((t) => t.sessions.includes(session));
    if (tab) tab.focusedId = session.id;
  }

  /** Vai para a próxima aba, ou a anterior, dando a volta nas pontas. */
  cycleTab(step: 1 | -1) {
    const count = this.tabs.length;
    if (!count) return;
    const at = this.tabs.findIndex((t) => t.id === this.activeId);
    const next = at < 0 ? (step > 0 ? 0 : count - 1) : (at + step + count) % count;
    this.activeId = this.tabs[next]!.id;
  }

  /**
   * `save` conclui o que está pendente em uma tela, antes de o aplicativo fechar, e devolve `false`
   * se não conseguir. Vale até a função devolvida ser chamada.
   */
  beforeClosing(save: () => Promise<boolean>): () => void {
    this.#pending.add(save);
    return () => void this.#pending.delete(save);
  }

  async #closing() {
    const saving = Promise.all([...this.#pending].map((save) => save())).then((all) => all.every(Boolean));
    const tooLong = async () => {
      // O cofre pode estar perguntando a senha mestra, e a resposta não tem hora.
      do await new Promise((resolve) => setTimeout(resolve, SAVE_LIMIT));
      while (this.dialogs.length);
      return false;
    };
    const saved = await Promise.race([saving, tooLong()]);
    return this.canClose(this.sessions, tr('Fechar o aplicativo'), !saved && tr('Há alterações que não foram salvas.'));
  }

  /** Pergunta antes de encerrar algo que faria o usuário perder trabalho. */
  async canClose(closing: Session[], action: string, unsaved: string | false = false): Promise<boolean> {
    const sessions = closing.flatMap((s) => [s, guestOf(s) ?? []].flat());
    const moving = this.work.moving.filter((t) => [t.from, t.to].some((side) => side && sessions.includes(side))).length;
    const edits = this.work.pendingEdits(sessions).map((e) => e.edit.name);
    if (!moving && !edits.length && !unsaved) return true;
    const text = [
      unsaved,
      moving === 1 && tr('Uma transferência em andamento será interrompida.'),
      moving > 1 && tr('{0} transferências em andamento serão interrompidas.', moving),
      edits.length && tr('Você salvou {0} e ainda não enviou ao servidor.', edits.join(', ')),
    ].filter(Boolean).join(' ');
    return (await this.ask('confirm', { title: `${action}?`, text, action })) !== null;
  }

  async closeTab(id: number) {
    const tab = this.tabs.find((t) => t.id === id);
    if (tab && (await this.canClose(tab.sessions, tr('Fechar a aba')))) this.#removeTab(id);
  }

  #removeTab(id: number) {
    const at = this.tabs.findIndex((t) => t.id === id);
    if (at < 0) return;
    for (const session of this.tabs[at]!.sessions) this.work.release(session);
    this.tabs = this.tabs.filter((t) => t.id !== id);
    if (this.activeId === id) this.activeId = (this.tabs[at] ?? this.tabs[at - 1])?.id ?? null;
  }

  async closeSession(session: Session) {
    if (await this.canClose([session], tr('Fechar a sessão'))) this.#removeSession(session);
  }

  #removeSession(session: Session) {
    const tab = this.tabs.find((t) => t.sessions.includes(session));
    if (!tab) return;
    if (tab.sessions.length === 1) return this.#removeTab(tab.id);
    this.work.release(session);
    const at = tab.sessions.indexOf(session);
    tab.sessions = tab.sessions.filter((s) => s !== session);
    if (tab.focusedId === session.id) tab.focusedId = tab.sessions[Math.max(0, at - 1)]!.id;
  }

  /** Alterna uma aba entre o terminal e os arquivos do servidor. */
  showMode(tab: Tab, mode: Tab['mode']) {
    const session = tab.focused;
    if (mode === 'files') {
      if (!session.host) return;
      session.panes ??= new FilePanes(this, session);
    }
    tab.mode = mode;
  }

  showFiles(session: Session) {
    const tab = this.tabs.find((t) => t.sessions.includes(session));
    if (!tab) return;
    tab.focusedId = session.id;
    this.showMode(tab, 'files');
  }

  /** Busca no que está à vista: a saída do terminal ou a pasta usada por último. */
  searchIn(tab: Tab) {
    const { panes } = tab.focused;
    if (tab.mode === 'files' && panes) {
      panes[panes.current].openSearch();
      // Já aberto, o campo recebe o foco de novo. As abas escondidas podem ter outro igual.
      const fields = document.querySelectorAll<HTMLInputElement>(`#${panes.current}-search`);
      [...fields].find((field) => field.offsetParent)?.select();
    } else tab.focused.searching = true;
  }

  /** Arquivos soltos na janela vão para a pasta aberta no servidor. */
  dropped(paths: string[]) {
    const tab = this.active;
    const session = tab?.focused;
    if (!tab || !session?.host || this.dialogs.length) return;
    if (tab.mode === 'files' && session.panes?.right.loaded) {
      return void this.work.transfer(null, session, paths, session.panes.right.path);
    }
    this.showMode(tab, 'files');
    this.notify(tr('Escolha a pasta no servidor e solte os arquivos de novo'));
  }

  async copySelection(session: Session) {
    const text = session.screen?.selection;
    if (text) await this.report(() => this.gateways.system.copy(text));
  }

  async pasteInto(session: Session) {
    await this.report(async () => this.pasteText(session, await this.gateways.system.clipboard()));
  }

  /** Cola no terminal. Pergunta antes se o shell for executar o texto sem esperar o Enter. */
  async pasteText(session: Session, text: string) {
    if (!text || !session.takesCommands || !session.screen) return;
    if (runsOnPaste(text, session.screen.protectsPaste)) {
      const confirmed = await this.ask('confirm', {
        title: tr('Colar mais de uma linha?'),
        text: tr('Este terminal executa cada linha assim que ela é colada. Confira o texto antes de continuar.'),
        command: cleanPaste(text),
        action: tr('Colar'),
        safe: true,
      });
      if (!confirmed) return;
    }
    session.screen?.paste(text);
  }

  async saveOutput(session: Session) {
    const text = session.screen?.text();
    if (!text?.trim()) return this.notify(tr('Ainda não há nada para salvar nesta sessão'));
    await this.report(async () => {
      await this.gateways.transcripts.save(`${session.title} ${stamp(new Date())}`, text);
      this.notify(tr('Saída salva na pasta ssh-logs, em Documentos'), {
        label: tr('Abrir pasta'),
        run: () => this.gateways.transcripts.openFolder(),
      });
    });
  }

  newHost() {
    this.go('hosts');
    this.creatingHost = true;
  }

  // ---------------------------------------------------------------- hosts

  async removeHost(host: Host) {
    await this.report(async () => {
      const clean = await this.gateways.hosts.remove(host.id);
      await this.refreshHosts();
      const name = label(host.details);
      this.notify(clean ? tr('{0} excluído', name) : tr('{0} excluído, mas a senha pode ter ficado no cofre', name), {
        label: tr('Desfazer'),
        run: async () => {
          await this.gateways.hosts.restore(host.id);
          await this.refreshHosts();
        },
      });
    });
  }

  async importHosts() {
    const group = tr('Importados');
    await this.report(async () => {
      const found = await this.gateways.hosts.previewImport(group);
      let count = 0;
      const chosen = await this.ask('importHosts', found, async (aliases) => {
        count = await this.gateways.hosts.import(aliases, group);
      });
      if (!chosen) return;
      await this.refreshHosts();
      this.notify(count === 1 ? tr('1 host importado') : tr('{0} hosts importados', count));
    });
  }

  // --------------------------------------------------------------- backup

  async exportBackup() {
    await this.report(async () => {
      const name = `ssh-manager ${stamp(new Date()).slice(0, 10)}`;
      const path = await this.gateways.system.saveFile(tr('Onde guardar o backup'), name, BACKUP_EXTENSION);
      if (!path) return;
      let count: BackupCount | undefined;
      await this.ask('backup', 'export', async (password) => {
        count = await this.gateways.backup.export(path, password);
      });
      if (count) this.notify(tr('Backup salvo com {0}', countText(count) || tr('nada ainda')));
    });
  }

  async restoreBackup() {
    await this.report(async () => {
      const path = await this.gateways.system.pickFile(tr('Escolha o backup'), BACKUP_EXTENSION);
      if (!path) return;
      let count: BackupCount | undefined;
      await this.ask('backup', 'restore', async (password) => {
        count = await this.gateways.backup.restore(path, password);
      });
      if (!count) return;
      await this.refreshAll();
      const added = countText(count);
      this.notify(added ? tr('O backup trouxe {0}', added) : tr('Tudo o que está no backup já estava aqui'));
    });
  }

  // --------------------------------------------------------------- chaves

  private async keyAdded(key: SshKey) {
    await this.refreshKeys();
    this.newKey = key.name;
    this.notify(tr('{0} e {1}.pub salvas em ~/.ssh', key.name, key.name));
  }

  async generateKey() {
    let created: SshKey | undefined;
    await this.ask('generateKey', null, async (key) => {
      created = await this.gateways.keys.generate(key);
    });
    if (created) await this.report(() => this.keyAdded(created!));
  }

  async importKey() {
    await this.report(async () => {
      const path = await this.gateways.system.pickFile(tr('Escolha a chave privada'));
      if (!path) return;
      let created: SshKey | undefined;
      await this.ask('importKey', { name: suggestName(path) }, async ({ name, passphrase }) => {
        created = await this.gateways.keys.import(path, name, passphrase);
      });
      if (created) await this.keyAdded(created);
    });
  }

  /** Quem cita a chave no `~/.ssh/config`. É só um aviso: sem conseguir ler o arquivo, segue sem ele. */
  #citing(key: SshKey) {
    return this.gateways.keys.citedBy(key.name).catch(() => []);
  }

  async renameKey(key: SshKey) {
    const cited = await this.#citing(key);
    const name = await this.ask('renameKey', { name: key.name, cited }, (to) => this.gateways.keys.rename(key.name, to));
    if (name) await this.report(() => Promise.all([this.refreshKeys(), this.refreshHosts()]));
  }

  async deleteKey(key: SshKey, users: Host[]) {
    const names = users.map((h) => label(h.details)).join(', ');
    const effect =
      users.length === 0 ? tr('Nenhum host usa esta chave.')
      : users.length === 1 ? tr('{0} usa esta chave e passará a pedir senha.', names)
      : tr('{0} usam esta chave e passarão a pedir senha.', names);
    const cited = await this.#citing(key);
    const confirmed = await this.ask('confirm', {
      title: tr('Excluir a chave {0}?', key.name),
      text: [
        tr('{0} Os arquivos serão apagados de ~/.ssh, e isso não pode ser desfeito.', effect),
        cited.length && citation(cited),
      ].filter(Boolean).join(' '),
      action: tr('Excluir'),
    });
    if (!confirmed) return;
    await this.report(async () => {
      await this.gateways.keys.delete(key.name);
      this.notify(tr('Chave {0} excluída', key.name));
    });
    await this.report(() => Promise.all([this.refreshKeys(), this.refreshHosts()]));
  }

  async copyKey(key: SshKey) {
    await this.report(async () => {
      await this.gateways.system.copy(key.publicLine ?? '');
      this.notify(tr('Chave pública copiada'));
    });
  }

  async installKey(key: SshKey) {
    const hostId = await this.ask('installKey', { key: key.name, hosts: this.hosts });
    const host = this.hosts.find((h) => h.id === hostId);
    if (!host) return;
    const name = label(host.details);
    this.notify(tr('Instalando a chave em {0}…', name));
    await this.report(async () => {
      const { added, inUse } = await this.connecting(host, () => this.gateways.keys.install(key.name, host.id));
      await this.refreshHosts();
      const done = added ? tr('Chave instalada em {0}', name) : tr('A chave já estava em {0}', name);
      this.notify(inUse ? done : tr('{0}, mas o servidor não aceitou entrar com ela. O host continua como estava', done));
    });
  }
}
