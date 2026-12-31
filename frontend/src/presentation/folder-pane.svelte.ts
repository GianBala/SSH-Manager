import type { FileGateway } from '../application/gateways';
import { asFailure, describe, isDisconnection } from '../domain/failure';
import { advance, arrange, childPath, type Entry, type FileOrder, type Found, type Listing, type NameSearch } from '../domain/files';
import { matchesName } from '../domain/matches';
import { tr } from '../domain/i18n';
import type { Session } from './session.svelte';

export type Side = 'left' | 'right';

/** Um dos lados do gerenciador de arquivos: a pasta aberta e o que está selecionado nela. */
export class FolderPane {
  /** De qual servidor são os arquivos. `null` é este computador. */
  session = $state.raw<Session | null>(null);
  path = $state('');
  parent = $state<string | null>(null);
  entries = $state.raw<Entry[]>([]);
  selected = $state.raw<ReadonlySet<string>>(new Set());
  /** Item com o foco do teclado. */
  at = $state<string | null>(null);
  loading = $state(false);
  loaded = $state(false);
  error = $state<string | null>(null);
  /** O erro é da conexão com o servidor. */
  disconnected = $state(false);
  showHidden = $state(false);
  /** O que se busca nesta pasta. `null` com o campo de busca fechado. */
  query = $state<string | null>(null);
  /** Busca também nas subpastas. Enquanto existe, os resultados tomam o lugar da lista. */
  search = $state.raw<NameSearch | null>(null);
  readonly visible = $derived.by(() => {
    const query = this.query?.trim();
    const entries = query ? this.entries.filter((e) => matchesName(query, e.name)) : this.entries;
    return arrange(entries, this.showHidden, this.order());
  });
  readonly chosen = $derived(this.visible.filter((e) => this.selected.has(e.name)));

  /** Começo da seleção com Shift. */
  #anchor: string | null = null;
  #request = 0;
  #cancel: (() => void) | null = null;
  /** Distingue uma busca da seguinte. */
  #run = 0;

  constructor(
    readonly side: Side,
    private readonly files: FileGateway,
    session: Session | null,
    private readonly order: () => FileOrder,
    /** Onde começar, e o que fazer se não der. Vazia, é a pasta pessoal. */
    private readonly first: () => string = () => '',
    private readonly onfallback: (folder: string) => void = () => {},
  ) {
    this.session = session;
  }

  /** Os arquivos são de um servidor. */
  get remote() {
    return this.session !== null;
  }

  /** Sessão no backend, ou `null` neste computador. */
  #place(): number | null {
    if (!this.session) return null;
    // Sem ela, o pedido seria entendido como um deste computador.
    if (this.session.remoteId === null) throw new Error(tr('a sessão foi encerrada'));
    return this.session.remoteId;
  }

  /** Passa a mostrar outro computador, ainda sem nada aberto. */
  change(session: Session | null) {
    // Uma resposta atrasada do anterior é ignorada.
    this.#request++;
    this.closeSearch();
    this.session = session;
    this.path = '';
    this.parent = null;
    this.entries = [];
    this.clearSelection();
    this.at = null;
    this.loaded = this.loading = false;
    this.fail(null);
  }

  fail(error: unknown) {
    const failure = error === null ? null : asFailure(error);
    this.error = failure && describe(failure);
    this.disconnected = failure !== null && isDisconnection(failure);
  }

  pathOf(name: string) {
    return childPath(this.path, name);
  }

  get chosenPaths() {
    return this.chosen.map((e) => this.pathOf(e.name));
  }

  /** Abre uma pasta; sem caminho, a pasta pessoal. Se falhar, continua na atual. */
  go(path: string | null, focus: string | null = null): Promise<boolean> {
    return this.#open(() => this.files.list(this.#place(), path), focus);
  }

  /** Abre a pasta em que este lado começa. */
  async start(): Promise<boolean> {
    const folder = this.first();
    if (!folder || !this.session) return this.go(null);
    let fallback = false;
    const opened = await this.#open(async () => {
      const start = await this.files.startIn(this.#place()!, folder);
      fallback = start.fallback;
      return start.listing;
    }, null);
    if (opened && fallback) this.onfallback(folder);
    return opened;
  }

  async #open(read: () => Promise<Listing>, focus: string | null): Promise<boolean> {
    const request = ++this.#request;
    this.loading = true;
    try {
      const listing = await read();
      // Uma resposta atrasada não pode trocar a pasta que o usuário abriu depois.
      if (request !== this.#request) return false;
      const same = listing.path === this.path && this.loaded;
      if (!same) this.closeSearch();
      const names = new Set(listing.entries.map((e) => e.name));
      this.path = listing.path;
      this.parent = listing.parent;
      this.entries = listing.entries;
      this.selected = same ? new Set([...this.selected].filter((n) => names.has(n))) : new Set();
      if (focus !== null && names.has(focus)) this.select(focus);
      else if (!same || !this.at || !names.has(this.at)) this.at = null;
      this.fail(null);
      this.loaded = true;
      return true;
    } catch (error) {
      if (request === this.#request) this.fail(error);
      return false;
    } finally {
      if (request === this.#request) this.loading = false;
    }
  }

  refresh = (focus: string | null = null) => (this.loaded ? this.go(this.path, focus) : this.start());

  up() {
    if (this.parent === null) return;
    // A pasta de onde se veio fica selecionada.
    const name = this.path.split(/[/\\]/).filter(Boolean).at(-1);
    void this.go(this.parent, name ?? null);
  }

  // --------------------------------------------------------------- busca

  openSearch() {
    this.query ??= '';
  }

  closeSearch() {
    this.query = null;
    this.#dropSearch();
  }

  /** O texto mudou: volta a filtrar só esta pasta. */
  changeQuery(text: string) {
    this.query = text;
    this.#dropSearch();
  }

  /** Interrompe a busca, mas mantém o que ela já achou. */
  stopSearch() {
    this.#cancel?.();
    this.#cancel = null;
  }

  #dropSearch() {
    this.stopSearch();
    this.#run++;
    this.search = null;
  }

  async searchBelow() {
    const text = this.query?.trim();
    if (!text || !this.loaded) return;
    this.#dropSearch();
    this.clearSelection();
    const run = this.#run;
    // Um aviso atrasado de uma busca abandonada é ignorado.
    const update = (change: (search: NameSearch) => NameSearch) => {
      if (run === this.#run && this.search) this.search = change(this.search);
    };
    // O usuário pode desistir antes de a busca ter como ser interrompida.
    let given = false;
    this.#cancel = () => (given = true);
    this.search = { text, folder: this.path, found: [], folders: 0, unread: 0, end: null, error: null };
    try {
      const request = { session: this.#place(), folder: this.path, query: text, hidden: this.showHidden };
      const cancel = await this.files.search(request, (event) => update((search) => advance(search, event)));
      if (given || run !== this.#run) void cancel();
      else this.#cancel = () => void cancel();
    } catch (error) {
      update((search) => ({ ...search, end: 'failed', error: describe(asFailure(error)) }));
    }
  }

  /** Vai à pasta de um resultado, com ele selecionado. */
  show = ({ folder, entry }: Found) => {
    if (folder === this.path) {
      this.closeSearch();
      this.select(entry.name);
    } else void this.go(folder, entry.name);
  };

  select(name: string, { toggle = false, range = false } = {}) {
    if (range && this.#anchor) {
      const names = this.visible.map((e) => e.name);
      const ends = [names.indexOf(this.#anchor), names.indexOf(name)].sort((a, b) => a - b);
      if (ends[0]! >= 0) this.selected = new Set(names.slice(ends[0], ends[1]! + 1));
    } else {
      const next = new Set(toggle ? this.selected : []);
      if (toggle && next.has(name)) next.delete(name);
      else next.add(name);
      this.selected = next;
      this.#anchor = name;
    }
    this.at = name;
  }

  selectAll() {
    this.selected = new Set(this.visible.map((e) => e.name));
  }

  clearSelection() {
    this.selected = new Set();
  }

  /** Vai para outro item da lista, contando a partir do atual. */
  step(by: number, range: boolean) {
    const { visible } = this;
    if (!visible.length) return;
    const now = visible.findIndex((e) => e.name === this.at);
    const next = now < 0 ? 0 : Math.min(visible.length - 1, Math.max(0, now + by));
    this.select(visible[next]!.name, { range });
  }
}
