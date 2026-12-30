import type { Host } from './host';

export type KeyKind = 'ed25519' | 'rsa';

export interface SshKey {
  name: string;
  kind: string;
  encrypted: boolean;
  /** Ausente quando a parte pública não pôde ser lida. */
  fingerprint: string | null;
  publicLine: string | null;
  /** Segundos desde 1970. */
  created: number | null;
}

export interface NewKey {
  name: string;
  kind: KeyKind;
  passphrase: string;
}

/** Resultado de instalar uma chave em um servidor. */
export interface Installed {
  added: boolean;
  inUse: boolean;
}

export const hostsUsing = (name: string, hosts: Host[]) =>
  hosts.filter(({ details: { auth } }) => auth.kind === 'key' && auth.name === name);

/** Sugere um nome aceito a partir do arquivo escolhido, sem a pasta e a extensão. */
export function suggestName(path: string): string {
  const file = path.split(/[\\/]/).at(-1) ?? '';
  return file.replace(/\.(pem|ppk|key)$/i, '').replace(/[^\w.-]+/g, '_').replace(/^[.-]+/, '');
}
