import { locale, tr } from './i18n';
import { matches } from './matches';

export type HostAuth = { kind: 'password' } | { kind: 'key'; name: string };

export interface HostDetails {
  name: string;
  group: string;
  address: string;
  port: number;
  user: string;
  auth: HostAuth;
  /** Executado assim que a sessão abre. */
  snippet: string | null;
  /** Pasta em que os arquivos do servidor abrem. Vazia, é a pessoal. */
  folder: string;
}

export interface Host {
  id: string;
  details: HostDetails;
  /** Sistema identificado na primeira conexão. */
  os: string | null;
  /** Segundos desde 1970. */
  lastConnected: number | null;
  /** Pastas do servidor a que se vai direto. */
  favorites: string[];
}

export interface ImportCandidate {
  alias: string;
  details: HostDetails;
  alreadySaved: boolean;
  keyNotFound: boolean;
  needsProxy: boolean;
}

export interface HostGroup {
  name: string;
  hosts: Host[];
}

export const label = ({ name, address }: HostDetails) => name || address || tr('Sem nome');

/** `usuário@endereço`, com a porta só quando não é a padrão. */
export function login({ user, address, port }: HostDetails): string {
  const place = port === 22 ? address : `${address}:${port}`;
  return user ? `${user}@${place}` : place;
}

const authKey = ({ auth }: HostDetails) => (auth.kind === 'key' ? `key:${auth.name}` : 'password');

export const sameDetails = (a: HostDetails, b: HostDetails) =>
  a.name === b.name &&
  a.group === b.group &&
  a.address === b.address &&
  a.port === b.port &&
  a.user === b.user &&
  a.snippet === b.snippet &&
  a.folder === b.folder &&
  authKey(a) === authKey(b);

/** Busca por nome, endereço, usuário e grupo. */
export const search = (hosts: Host[], query: string): Host[] =>
  hosts.filter(({ details: d }) => matches(query, [d.name, d.address, d.user, d.group].join('\n')));

/** Grupos e hosts em ordem alfabética; quem não tem grupo fica por último. */
export function group(hosts: Host[]): HostGroup[] {
  const compare = (a: string, b: string) => a.localeCompare(b, locale(), { numeric: true });
  const sorted = hosts.toSorted((a, b) => compare(label(a.details), label(b.details)));
  const groups = new Map<string, Host[]>();
  for (const host of sorted) {
    const name = host.details.group;
    groups.set(name, [...(groups.get(name) ?? []), host]);
  }
  return [...groups]
    .map(([name, members]) => ({ name, hosts: members }))
    .sort((a, b) => Number(!a.name) - Number(!b.name) || compare(a.name, b.name));
}

export function recent(hosts: Host[], count: number): Host[] {
  return hosts
    .filter((h) => h.lastConnected !== null)
    .sort((a, b) => b.lastConnected! - a.lastConnected!)
    .slice(0, count);
}
