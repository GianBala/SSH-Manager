import type { FileGateway } from '../application/gateways';
import { asFailure, describe } from '../domain/failure';
import { arrange, childPath, type Entry } from '../domain/files';

export type Side = 'local' | 'remote';

/** Um dos lados do gerenciador de arquivos: a pasta aberta e o que está selecionado nela. */
export class FolderPane {
  path = $state('');
  parent = $state<string | null>(null);
  entries = $state.raw<Entry[]>([]);
  selected = $state.raw<ReadonlySet<string>>(new Set());
  /** Item com o foco do teclado. */
  at = $state<string | null>(null);
  loading = $state(false);
  loaded = $state(false);
  error = $state<string | null>(null);
  showHidden = $state(false);
  readonly visible = $derived(arrange(this.entries, this.showHidden));
  readonly chosen = $derived(this.visible.filter((e) => this.selected.has(e.name)));

  /** Começo da seleção com Shift. */
  #anchor: string | null = null;
  #request = 0;

  constructor(
    readonly side: Side,
    private readonly files: FileGateway,
    /** Sessão no backend, ou `null` neste computador. */
    private readonly place: () => number | null,
  ) {}

  pathOf(name: string) {
    return childPath(this.path, name);
  }

  get chosenPaths() {
    return this.chosen.map((e) => this.pathOf(e.name));
  }

  /** Abre uma pasta; sem caminho, a pasta pessoal. Se falhar, continua na atual. */
  async go(path: string | null, focus: string | null = null): Promise<boolean> {
    const request = ++this.#request;
    this.loading = true;
    try {
      const listing = await this.files.list(this.place(), path);
      // Uma resposta atrasada não pode trocar a pasta que o usuário abriu depois.
      if (request !== this.#request) return false;
      const same = listing.path === this.path && this.loaded;
      const names = new Set(listing.entries.map((e) => e.name));
      this.path = listing.path;
      this.parent = listing.parent;
      this.entries = listing.entries;
      this.selected = same ? new Set([...this.selected].filter((n) => names.has(n))) : new Set();
      if (focus !== null && names.has(focus)) this.select(focus);
      else if (!same || !this.at || !names.has(this.at)) this.at = null;
      this.error = null;
      this.loaded = true;
      return true;
    } catch (error) {
      if (request === this.#request) this.error = describe(asFailure(error));
      return false;
    } finally {
      if (request === this.#request) this.loading = false;
    }
  }

  refresh = (focus: string | null = null) => this.go(this.loaded ? this.path : null, focus);

  up() {
    if (this.parent === null) return;
    // A pasta de onde se veio fica selecionada.
    const name = this.path.split(/[/\\]/).filter(Boolean).at(-1);
    void this.go(this.parent, name ?? null);
  }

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
