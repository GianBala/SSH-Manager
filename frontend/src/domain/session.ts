export interface TerminalSize {
  cols: number;
  rows: number;
}

export interface ServerKey {
  algorithm: string;
  fingerprint: string;
}

/** Por que a sessão acabou. `null` significa que a conexão caiu. */
export interface SessionEnd {
  exitCode: number | null;
}

export type SessionPhase = 'connecting' | 'confirming' | 'open' | 'ended' | 'lost' | 'failed';
