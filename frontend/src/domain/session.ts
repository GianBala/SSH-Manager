import type { Text } from './i18n';

export interface TerminalSize {
  cols: number;
  rows: number;
}

export interface ServerKey {
  algorithm: string;
  fingerprint: string;
}

/** Por que a sessão acabou. */
export interface SessionEnd {
  /** `null` se a conexão caiu ou se o servidor encerrou a sessão. */
  exitCode: number | null;
  /** A conexão caiu, sem ninguém pedir. */
  lost: boolean;
}

/** O servidor negou o terminal, mas a sessão continua para os arquivos. */
export interface TerminalRefused {
  refused: true;
}

export type SessionPhase = 'connecting' | 'confirming' | 'open' | 'reconnecting' | 'ended' | 'lost' | 'failed';

export const phaseText: Record<SessionPhase, Text> = {
  connecting: 'Conectando',
  confirming: 'Aguardando sua confirmação',
  open: 'Conectada',
  reconnecting: 'Reconectando',
  ended: 'Sessão encerrada',
  lost: 'Conexão perdida',
  failed: 'Não conectou',
};
