import { type Host, label, login } from '../domain/host';
import type { SessionPhase } from '../domain/session';
import type { FilePanes } from './file-work.svelte';
import type { TerminalScreen } from './terminal';

/** Um terminal aberto, em um servidor ou, sem `host`, neste computador. */
export class Session {
  phase = $state<SessionPhase>('connecting');
  /** Quando a fase atual começou, em milissegundos. */
  since = $state(Date.now());
  searching = $state(false);
  /** Sessão no backend, enquanto está aberta. */
  remoteId = $state<number | null>(null);
  /** O snippet que o host pede ao conectar já foi executado aqui. */
  snippetRan = false;
  /** Criado na primeira vez que o usuário vai aos arquivos. */
  panes = $state.raw<FilePanes | null>(null);
  /** Existe enquanto o terminal está na tela. */
  screen: TerminalScreen | null = null;
  /** Envia ao shell como se tivesse sido digitado. */
  send: (data: string) => void = () => {};
  reconnect: () => void = () => {};

  readonly title: string;
  readonly login: string;

  constructor(
    readonly id: number,
    readonly host: Host | null,
  ) {
    this.title = host ? label(host.details) : 'Terminal local';
    this.login = host ? login(host.details) : 'este computador';
  }

  become(phase: SessionPhase) {
    this.phase = phase;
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
