export interface TunnelDetails {
  name: string;
  localPort: number;
  /** Host pelo qual o túnel passa. */
  host: string;
  /** `endereço:porta`, como o servidor o vê. */
  destination: string;
}

export interface TunnelStatus {
  id: string;
  state: 'stopped' | 'starting' | 'open' | 'reconnecting';
  /** Milissegundos desde 1970. */
  since: number | null;
  /** Por que parou sozinho ou, com ele aberto, por que a última ligação falhou. */
  error: string | null;
}

export interface Tunnel {
  id: string;
  details: TunnelDetails;
  status: TunnelStatus;
}

/** Endereço que os programas deste computador usam. */
export const localAddress = ({ localPort }: TunnelDetails) => `localhost:${localPort}`;
