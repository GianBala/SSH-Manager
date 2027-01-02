import { tr } from '../domain/i18n';
import { type Host, label, login } from '../domain/host';
import type { SessionPhase } from '../domain/session';
import type { Snippet } from '../domain/snippet';
import type { FilePanes } from './file-work.svelte';
import type { TerminalScreen } from './terminal';

/**
 * Um terminal aberto, em um servidor ou, sem `host`, neste computador. Também é o servidor aberto ao
 * lado, nos arquivos, que não tem terminal nem aba.
 */
export class Session {
  /** O nome de quando a sessão abriu. */
  readonly #title: string | null;
  phase = $state<SessionPhase>('connecting');
  /** Quando a fase atual começou, em milissegundos. */
  since = $state(Date.now());
  searching = $state(false);
  /** Quando será a próxima tentativa de reconexão. `null` durante uma. */
  retryAt = $state<number | null>(null);
  /** Por que a última tentativa de conectar falhou. */
  error = $state<string | null>(null);
  /** O servidor negou o terminal. Os arquivos ainda podem estar liberados. */
  refused = $state(false);
  /** Há um terminal pronto para receber comandos. */
  readonly takesCommands = $derived(this.phase === 'open' && !this.refused);
  /** Sessão no backend, enquanto está aberta. */
  remoteId = $state<number | null>(null);
  /** O snippet que o host pede ao conectar já foi executado aqui. */
  snippetRan = false;
  /** O mesmo snippet, à espera de que o usuário decida. Vale só para a conexão atual. */
  offer = $state.raw<Snippet | null>(null);
  /** Criado na primeira vez que o usuário vai aos arquivos. */
  panes = $state.raw<FilePanes | null>(null);
  /** Existe enquanto o terminal está na tela. */
  screen: TerminalScreen | null = null;
  /** Envia ao shell como se tivesse sido digitado. */
  send: (data: string) => void = () => {};
  /** Conecta de novo ou, se já está reconectando, tenta na hora. */
  reconnect: () => void = () => {};

  constructor(
    readonly id: number,
    readonly host: Host | null,
  ) {
    this.#title = host && label(host.details);
  }

  get title() {
    return this.#title ?? tr('Terminal local');
  }

  get login() {
    return this.host ? login(this.host.details) : tr('este computador');
  }

  become(phase: SessionPhase) {
    this.phase = phase;
    this.offer = null;
    this.since = Date.now();
  }
}

export type SidePanel = 'look' | 'snippets';

/** Uma aba, com uma ou mais sessões lado a lado. */
export class Tab {
  sessions = $state.raw<Session[]>([]);
  focusedId = $state(0);
  panel = $state<SidePanel | null>(null);
  mode = $state<'terminal' | 'files'>('terminal');
  readonly focused = $derived(this.sessions.find((s) => s.id === this.focusedId) ?? this.sessions[0]!);

  constructor(
    readonly id: number,
    first: Session,
    /** De onde a aba nasce na animação de abertura. */
    readonly origin: DOMRect | null,
  ) {
    this.sessions = [first];
    this.focusedId = first.id;
  }
}
