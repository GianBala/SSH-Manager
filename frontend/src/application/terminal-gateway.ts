import type { Connection, SessionEnd, TerminalSize } from '../domain/session';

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

/** Porta para o backend. A tela depende disto, não do Tauri. */
export interface TerminalGateway {
  /** Rejeita com `OpenFailure`. */
  open(connection: Connection, size: TerminalSize, output: TerminalOutput): Promise<TerminalSession>;
  trust(address: string, port: number, fingerprint: string): Promise<void>;
}
