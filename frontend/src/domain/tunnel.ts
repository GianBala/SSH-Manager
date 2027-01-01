import { tr } from './i18n';

interface Common {
  name: string;
  /** Porta neste computador: a que o túnel abre ou, no reverso, a do serviço. */
  localPort: number;
  /** Host pelo qual o túnel passa. */
  host: string;
}

export interface LocalTunnel extends Common {
  way: 'local';
  /** `endereço:porta`, como o servidor o vê. */
  destination: string;
}

/** Quem usa a porta do servidor chega a este computador. */
export interface ReverseTunnel extends Common {
  way: 'reverse';
  serverPort: number;
}

export type TunnelDetails = LocalTunnel | ReverseTunnel;

export interface TunnelStatus {
  id: string;
  state: 'stopped' | 'starting' | 'open' | 'reconnecting';
  /** Milissegundos desde 1970. */
  since: number | null;
  /** Por que parou sozinho ou, com ele aberto, por que a última ligação falhou. */
  error: string | null;
  /** Quem alcança a porta que um túnel reverso abriu no servidor. */
  reach: 'server' | 'network' | 'unknown' | null;
  /** Ligações de agora em um túnel reverso. */
  links: number;
}

export interface Tunnel {
  id: string;
  details: TunnelDetails;
  /** O usuário leu o que este túnel reverso expõe. */
  acknowledged: boolean;
  status: TunnelStatus;
}

/** Endereço do serviço ou da porta neste computador. */
export const localAddress = ({ localPort }: TunnelDetails) => `localhost:${localPort}`;

/** O que fica do lado do servidor, como ele o vê. */
export const serverAddress = (details: TunnelDetails) =>
  details.way === 'local' ? details.destination : `localhost:${details.serverPort}`;

export const isPort = (port: number | null): port is number =>
  port !== null && Number.isInteger(port) && port >= 1 && port <= 65535;

/** Serviços que dão controle ou dados a quem chega neles. */
const sensitive: Record<number, string> = {
  22: 'SSH',
  135: 'RPC',
  139: 'SMB',
  445: 'SMB',
  1433: 'SQL Server',
  1521: 'Oracle',
  2375: 'Docker',
  2376: 'Docker',
  3306: 'MySQL',
  3389: 'RDP',
  5432: 'PostgreSQL',
  5900: 'VNC',
  5985: 'WinRM',
  5986: 'WinRM',
  6379: 'Redis',
  9200: 'Elasticsearch',
  11211: 'Memcached',
  27017: 'MongoDB',
};

/** O serviço que costuma usar esta porta, se for perigoso deixá-lo acessível. */
export const sensitiveService = (port: number): string | null => sensitive[port] ?? null;

export const linksText = (links: number) =>
  links === 0 ? tr('nenhuma ligação agora') : links === 1 ? tr('1 ligação agora') : tr('{0} ligações agora', links);
