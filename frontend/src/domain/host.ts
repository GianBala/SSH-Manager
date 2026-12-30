export type HostAuth = { kind: 'password' } | { kind: 'key'; name: string };

export interface HostDetails {
  name: string;
  group: string;
  address: string;
  port: number;
  user: string;
  auth: HostAuth;
}

export interface Host {
  id: string;
  details: HostDetails;
  /** Sistema identificado na primeira conexão. */
  os: string | null;
  /** Segundos desde 1970. */
  lastConnected: number | null;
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

export const label = ({ name, address }: HostDetails) => name || address || 'Sem nome';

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
  authKey(a) === authKey(b);

const plain = (text: string) => text.normalize('NFD').replace(/\p{M}/gu, '').toLowerCase();

/** Busca por nome, endereço, usuário e grupo, sem diferenciar acentos. Todas as palavras contam. */
export function search(hosts: Host[], query: string): Host[] {
  const words = plain(query).split(/\s+/).filter(Boolean);
  return hosts.filter(({ details: d }) => {
    const text = plain([d.name, d.address, d.user, d.group].join('\n'));
    return words.every((word) => text.includes(word));
  });
}

/** Grupos e hosts em ordem alfabética; quem não tem grupo fica por último. */
export function group(hosts: Host[]): HostGroup[] {
  const compare = (a: string, b: string) => a.localeCompare(b, 'pt-BR', { numeric: true });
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
