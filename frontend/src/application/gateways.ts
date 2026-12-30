// Portas para o backend. A tela depende destas interfaces, não do Tauri.
import type { Host, HostDetails, ImportCandidate } from '../domain/host';
import type { Installed, NewKey, SshKey } from '../domain/key';
import type { Answer, Question } from '../domain/question';
import type { SessionEnd, TerminalSize } from '../domain/session';
import type { AppTheme } from '../domain/settings';

/** Todas as operações rejeitam com `Failure`. */
export interface HostGateway {
  list(): Promise<Host[]>;
  create(details: HostDetails): Promise<Host>;
  update(id: string, details: HostDetails): Promise<void>;
  remove(id: string): Promise<void>;
  /** Desfaz a remoção mais recente, com a senha. */
  restore(id: string): Promise<void>;
  /** `null` se o cofre estiver bloqueado. A senha em si nunca volta para a tela. */
  hasPassword(id: string): Promise<boolean | null>;
  /** `null` apaga a senha guardada. */
  setPassword(id: string, password: string | null): Promise<void>;
  previewImport(): Promise<ImportCandidate[]>;
  import(aliases: string[]): Promise<number>;
}

export interface KeyGateway {
  list(): Promise<SshKey[]>;
  generate(key: NewKey): Promise<SshKey>;
  import(path: string, name: string, passphrase: string): Promise<SshKey>;
  rename(from: string, to: string): Promise<void>;
  delete(name: string): Promise<void>;
  install(name: string, hostId: string): Promise<Installed>;
}

export interface TerminalOutput {
  data(bytes: Uint8Array): void;
  ended(end: SessionEnd): void;
}

export interface TerminalSession {
  write(data: string): Promise<void>;
  resize(size: TerminalSize): Promise<void>;
  /** Informa quantos bytes já foram desenhados, para o servidor não atropelar a tela. */
  acknowledge(bytes: number): void;
  close(): Promise<void>;
}

export interface ConnectionGateway {
  openTerminal(hostId: string, size: TerminalSize, output: TerminalOutput): Promise<TerminalSession>;
  /** Shell do próprio computador. */
  openLocalTerminal(size: TerminalSize, output: TerminalOutput): Promise<TerminalSession>;
  trust(hostId: string, fingerprint: string, replace: boolean): Promise<void>;
}

export interface SystemGateway {
  /** Começa a receber avisos e perguntas do backend. `null` em `answer` cancela. */
  listen(handlers: {
    hostsChanged(): void;
    question(question: Question, answer: (answer: Answer | null) => void): void;
  }): Promise<void>;
  /** `null` se o usuário desistir. */
  pickFile(title: string): Promise<string | null>;
  copy(text: string): Promise<void>;
  /** Texto da área de transferência, lido só quando o usuário cola. */
  clipboard(): Promise<string>;
  /** Abre uma página no navegador. */
  openLink(url: string): Promise<void>;
  /** Cor da barra de título. */
  setWindowTheme(theme: AppTheme): Promise<void>;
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
  system: SystemGateway;
  settings: SettingsGateway;
  transcripts: TranscriptGateway;
}
