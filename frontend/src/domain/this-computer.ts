import type { Text } from './i18n';

/** `partial`: só em parte das redes, como as marcadas como privadas no Windows. */
export type Firewall = 'open' | 'partial' | 'closed' | 'off' | 'unknown';

/** Endereço deste computador em uma rede. */
export interface Entrance {
  network: string;
  ip: string;
  /** O que digitar no outro computador. */
  command: string;
}

export interface AuthorizedKey {
  kind: string;
  fingerprint: string;
  comment: string;
  /** Tem limites, como só valer a partir de um endereço. */
  limited: boolean;
  line: string;
}

/** O servidor SSH deste computador. */
export interface Overview {
  windows: boolean;
  /** O app sabe ligar e desligar o servidor neste sistema. */
  manageable: boolean;
  installed: boolean;
  running: boolean;
  automatic: boolean;
  ports: number[];
  firewall: Firewall;
  /** `null` se só um administrador pode ver. */
  passwords: boolean | null;
  /** As chaves ficam em um arquivo que só um administrador vê. */
  keysProtected: boolean;
  entrances: Entrance[];
  keys: AuthorizedKey[] | null;
  keysError: string | null;
}

/** Alguém conectado a este computador. */
export interface Incoming {
  /** 0 se o sistema não informar, o que acontece com quem ainda não entrou. */
  pid: number;
  /** Segundos desde 1970, ou 0. */
  started: number;
  address: string;
  user: string | null;
}

export type State = 'missing' | 'off' | 'blocked' | 'partial' | 'on';

export function stateOf({ installed, running, firewall }: Overview): State {
  if (!installed) return 'missing';
  if (!running) return 'off';
  if (firewall === 'closed') return 'blocked';
  return firewall === 'partial' ? 'partial' : 'on';
}

export const stateText: Record<State, { title: Text; text: Text }> = {
  missing: { title: 'Ninguém consegue entrar', text: 'O servidor SSH não está instalado. Ao ligar, ele é instalado pelo próprio sistema, o que leva alguns minutos.' },
  off: { title: 'Ninguém consegue entrar', text: 'O servidor SSH está instalado, mas desligado.' },
  blocked: { title: 'O firewall barra quem tenta entrar', text: 'O servidor está ligado, mas falta liberar a porta dele na rede local.' },
  partial: { title: 'Só algumas redes conseguem entrar', text: 'O firewall libera só parte das redes, e a sua pode estar entre as barradas.' },
  on: { title: 'Outros aparelhos podem entrar', text: 'O servidor SSH está ligado e atende quem está na mesma rede.' },
};

export const firewallText: Record<Firewall, Text> = {
  open: 'Liberado',
  partial: 'Liberado em parte',
  closed: 'Fechado',
  off: 'Desligado',
  unknown: 'Não verificado',
};

/** Nome para mostrar de uma chave. */
export const keyName = ({ comment, fingerprint }: AuthorizedKey) => comment || fingerprint.replace(/^SHA256:/, '').slice(0, 12);

/** Uma chave sem limites, com que o usuário consegue entrar se as senhas forem bloqueadas. */
export const hasWayIn = (keys: AuthorizedKey[] | null) => keys?.some((k) => !k.limited) ?? false;
