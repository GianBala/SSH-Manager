// Portas para o backend. A tela depende destas interfaces, não do Tauri.
import type { BackupCount } from '../domain/backup';
import type { ExternalConnection } from '../domain/external';
import type { Edit, Listing, Start, SearchEvent, Transfer, TransferRequest } from '../domain/files';
import type { Host, HostDetails, ImportCandidate } from '../domain/host';
import type { Installed, NewKey, SshKey } from '../domain/key';
import type { FileGroup, Program, ProgramList } from '../domain/programs';
import type { Notice } from '../domain/notices';
import type { Answer, Question } from '../domain/question';
import type { SessionEnd, TerminalSize } from '../domain/session';
import type { Snippet, SnippetDetails } from '../domain/snippet';
import type { AppTheme } from '../domain/settings';
import type { Incoming, KeyLimits, Overview } from '../domain/this-computer';
import type { Tunnel, TunnelDetails, TunnelStatus } from '../domain/tunnel';

/** Todas as operações rejeitam com `Failure`. */
export interface HostGateway {
  list(): Promise<Host[]>;
  create(details: HostDetails): Promise<Host>;
  update(id: string, details: HostDetails): Promise<void>;
  /** `false` se a senha pode ter ficado no cofre, que falhou. */
  remove(id: string): Promise<boolean>;
  /** Desfaz a remoção mais recente, com a senha. */
  restore(id: string): Promise<void>;
  setFavorite(id: string, folder: string, favorite: boolean): Promise<void>;
  /** `null` se o cofre estiver bloqueado. A senha em si nunca volta para a tela. */
  hasPassword(id: string): Promise<boolean | null>;
  /** O destino da senha guardada, se não for o atual. Ela só é usada nele com `keepPassword`. */
  passwordElsewhere(id: string): Promise<string | null>;
  keepPassword(id: string): Promise<void>;
  /** `null` apaga a senha guardada. */
  setPassword(id: string, password: string | null): Promise<void>;
  /** `group` é o grupo em que os hosts entram. */
  previewImport(group: string): Promise<ImportCandidate[]>;
  import(aliases: string[], group: string): Promise<number>;
}

export interface KeyGateway {
  list(): Promise<SshKey[]>;
  generate(key: NewKey): Promise<SshKey>;
  import(path: string, name: string, passphrase: string): Promise<SshKey>;
  rename(from: string, to: string): Promise<void>;
  delete(name: string): Promise<void>;
  install(name: string, hostId: string): Promise<Installed>;
  /** Entradas do `~/.ssh/config` que citam a chave, que o aplicativo não altera. */
  citedBy(name: string): Promise<string[]>;
}

export interface TerminalOutput {
  data(bytes: Uint8Array): void;
  /** O servidor negou o terminal. A sessão continua, porque os arquivos podem estar liberados. */
  refused(): void;
  ended(end: SessionEnd): void;
}

export interface TerminalSession {
  /** Identifica a sessão nas operações com arquivos. */
  readonly id: number;
  write(data: string): Promise<void>;
  resize(size: TerminalSize): Promise<void>;
  /** Informa quantos bytes já foram desenhados, para o servidor não atropelar a tela. */
  acknowledge(bytes: number): void;
  close(): Promise<void>;
}

export interface ConnectionGateway {
  openTerminal(hostId: string, size: TerminalSize, output: TerminalOutput): Promise<TerminalSession>;
  /** Refaz uma sessão que caiu, sem perguntar nada. Rejeita com `unavailable` se vale tentar mais tarde. */
  reopenTerminal(hostId: string, size: TerminalSize, output: TerminalOutput): Promise<TerminalSession>;
  /** Shell do próprio computador. */
  openLocalTerminal(size: TerminalSize, output: TerminalOutput): Promise<TerminalSession>;
  trust(hostId: string, fingerprint: string, replace: boolean): Promise<void>;
}

/** Arquivos dos dois lados. `session` é a sessão aberta no servidor. */
export interface FileGateway {
  /** Abre uma sessão só para os arquivos de um servidor, que `close` encerra. */
  open(hostId: string): Promise<number>;
  close(session: number): Promise<void>;
  /** Sem sessão, lista este computador. Sem caminho, começa pela pasta pessoal. */
  list(session: number | null, path: string | null): Promise<Listing>;
  /** Abre `folder` em um servidor ou, se ela não abrir, a pasta pessoal. */
  startIn(session: number, folder: string): Promise<Start>;
  createFolder(session: number, folder: string, name: string): Promise<void>;
  rename(session: number, path: string, name: string): Promise<void>;
  move(session: number, paths: string[], folder: string): Promise<void>;
  remove(session: number, paths: string[]): Promise<void>;
  /** Com `inside`, vale também para o que está dentro das pastas. */
  setMode(session: number, paths: string[], mode: number, inside: boolean): Promise<void>;
  /** Nomes que já existem no destino. */
  conflicts(request: TransferRequest): Promise<string[]>;
  start(request: TransferRequest): Promise<number>;
  /** Repete a que falhou, com a mesma escolha para nomes repetidos, e completa o que ela já criou. */
  retry(id: number, from: number | null, to: number | null): Promise<number>;
  cancel(transfer: number): Promise<void>;
  /** Procura pelo nome em uma pasta e nas que estão dentro dela. Devolve como interromper. */
  search(
    request: { session: number | null; folder: string; query: string; hidden: boolean },
    onevent: (event: SearchEvent) => void,
  ): Promise<() => Promise<void>>;
  /** Abre uma cópia em um programa deste computador. Sem ele, vale o padrão do sistema. */
  edit(session: number, path: string, program: string | null): Promise<Edit>;
  /** `false` se o arquivo mudou no servidor e `overwrite` não foi pedido. */
  sendEdit(edit: number, session: number, overwrite: boolean): Promise<boolean>;
  closeEdit(edit: number): Promise<void>;
}

/** Programas deste computador que podem abrir arquivos. */
export interface ProgramGateway {
  groups(): Promise<FileGroup[]>;
  /** Procura os instalados, separando os que abrem alguma das extensões. */
  list(extensions: string[]): Promise<ProgramList>;
  /** O usuário aponta o executável. `null` se desistir. */
  pick(): Promise<Program | null>;
}

export interface Licenses {
  /** A licença do aplicativo. */
  own: string;
  components: Notice[];
}

export interface SystemGateway {
  /** A versão do aplicativo, como `1.3.1`. */
  version(): Promise<string>;
  licenses(): Promise<Licenses>;
  /** Começa a receber avisos e perguntas do backend. `null` em `answer` cancela. */
  listen(handlers: {
    hostsChanged(): void;
    question(question: Question, answer: (answer: Answer | null) => void): void;
    transferChanged(transfer: Transfer): void;
    editChanged(edit: Edit): void;
    tunnelChanged(status: TunnelStatus): void;
    /** Arquivos de outro programa estão, ou deixaram de estar, sobre a janela. */
    dropping(over: boolean): void;
    dropped(paths: string[]): void;
    /** O usuário quer fechar a janela. Devolve se pode. */
    closing(): Promise<boolean>;
  }): Promise<void>;
  /** `null` se o usuário desistir. */
  pickFile(title: string, extension?: string): Promise<string | null>;
  /** Pergunta onde gravar. `null` se o usuário desistir. */
  saveFile(title: string, name: string, extension: string): Promise<string | null>;
  copy(text: string): Promise<void>;
  /** Texto da área de transferência, lido só quando o usuário cola. */
  clipboard(): Promise<string>;
  /** Abre uma página no navegador. */
  openLink(url: string): Promise<void>;
  /** Registra um erro inesperado da tela no diagnóstico. */
  logError(message: string): void;
  /** Abre a pasta do diagnóstico. */
  openLogs(): Promise<void>;
  /** Idioma do sistema, como `pt-BR`. `null` se ele não informar. */
  language(): Promise<string | null>;
  /** Cor da barra de título. */
  setWindowTheme(theme: AppTheme): Promise<void>;
}

export interface SnippetGateway {
  list(): Promise<Snippet[]>;
  create(details: SnippetDetails): Promise<Snippet>;
  update(id: string, details: SnippetDetails): Promise<void>;
  remove(id: string): Promise<void>;
  /** Desfaz a remoção mais recente. */
  restore(id: string): Promise<void>;
}

export interface TunnelGateway {
  list(): Promise<Tunnel[]>;
  create(details: TunnelDetails): Promise<string>;
  /** Um túnel aberto é encerrado. */
  update(id: string, details: TunnelDetails): Promise<void>;
  remove(id: string): Promise<void>;
  /** Desfaz a remoção mais recente. */
  restore(id: string): Promise<void>;
  /** O usuário leu o que o túnel reverso deixa acessível. */
  acknowledge(id: string): Promise<void>;
  /**
   * Em um túnel que está reconectando, tenta de novo na hora. Com `allowNetwork`, um reverso liga
   * mesmo que o servidor abra a porta para a rede dele.
   */
  start(id: string, allowNetwork: boolean): Promise<void>;
  stop(id: string): Promise<void>;
}

/** Conexões SSH abertas por outros programas. */
export interface ExternalGateway {
  list(): Promise<ExternalConnection[]>;
  /** Encerra o processo, se ele ainda for o mesmo. */
  end(pid: number, started: number): Promise<void>;
}

/** Este computador, quando outros se conectam a ele. */
export interface ComputerGateway {
  overview(): Promise<Overview>;
  /** Pede a permissão para mostrar o que o sistema esconde. */
  inspect(): Promise<void>;
  incoming(): Promise<Incoming[]>;
  /** Pede a permissão uma vez só, mesmo para várias. */
  end(connections: Incoming[]): Promise<void>;
  /** Instala o servidor, se faltar. Leva minutos. */
  turnOn(): Promise<void>;
  /** Só no Windows, que separa as redes públicas das privadas. */
  allowPublic(allowed: boolean): Promise<void>;
  turnOff(): Promise<void>;
  setPasswords(allowed: boolean): Promise<void>;
  /** Devolve a chave de um arquivo `.pub`, ou `null` se o usuário desistir. */
  pickPublicKey(): Promise<string | null>;
  authorize(text: string): Promise<void>;
  revoke(line: string): Promise<void>;
  setLimits(line: string, limits: KeyLimits): Promise<void>;
  setActive(line: string, active: boolean): Promise<void>;
}

export interface BackupGateway {
  export(path: string, password: string): Promise<BackupCount>;
  /** Devolve o que foi acrescentado. */
  restore(path: string, password: string): Promise<BackupCount>;
}

export interface SettingsGateway {
  load(): Promise<string | null>;
  save(settings: string): Promise<void>;
}

/** Saídas de terminal guardadas em arquivos. */
export interface TranscriptGateway {
  /** Devolve o caminho do arquivo criado. */
  save(name: string, text: string): Promise<string>;
  openFolder(): Promise<void>;
}

export interface Gateways {
  hosts: HostGateway;
  keys: KeyGateway;
  connections: ConnectionGateway;
  files: FileGateway;
  programs: ProgramGateway;
  snippets: SnippetGateway;
  tunnels: TunnelGateway;
  external: ExternalGateway;
  computer: ComputerGateway;
  backup: BackupGateway;
  system: SystemGateway;
  settings: SettingsGateway;
  transcripts: TranscriptGateway;
}
