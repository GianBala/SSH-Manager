import type { Text } from './i18n';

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

/** O servidor negou o terminal, mas a sessão continua para os arquivos. */
export interface TerminalRefused {
  refused: true;
}

export type SessionPhase = 'connecting' | 'confirming' | 'open' | 'ended' | 'lost' | 'failed';

export const phaseText: Record<SessionPhase, Text> = {
  connecting: 'Conectando',
  confirming: 'Aguardando sua confirmação',
  open: 'Conectada',
  ended: 'Sessão encerrada',
  lost: 'Conexão perdida',
  failed: 'Não conectou',
};
