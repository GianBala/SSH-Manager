export type Credential =
  | { kind: 'password'; password: string }
  | { kind: 'keyFile'; path: string; passphrase: string | null };

export interface Connection {
  address: string;
  port: number;
  user: string;
  credential: Credential;
}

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

export type OpenFailure =
  | { code: 'unknownServer'; presented: ServerKey }
  | { code: 'serverChanged'; presented: ServerKey; recorded: ServerKey[] }
  | { code: 'authenticationFailed'; message: string }
  | { code: 'passphraseRequired'; message: string }
  | { code: 'failed'; message: string };
