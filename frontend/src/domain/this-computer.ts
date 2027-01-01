import { localized, type Text, tr } from './i18n';

/** `private`: só nas redes que o Windows marca como privadas. `partial`: em outra parte das redes. */
export type Firewall = 'open' | 'partial' | 'private' | 'closed' | 'off' | 'unknown';

/** Endereço deste computador em uma rede. */
export interface Entrance {
  network: string;
  ip: string;
  /** O que digitar no outro computador. */
  command: string;
}

/** `readOnly` e os demais fecham o que não é deles; só `full` tem terminal, comandos e arquivos. */
export type Access = 'full' | 'files' | 'readOnly' | 'tunnels' | 'command';

export interface KeyLimits {
  access: Access;
  /** Só no acesso `command`. */
  command: string;
  terminal: boolean;
  /** Valem em `full` e `tunnels`. */
  tunnels: 'all' | 'none' | 'only';
  open: string[];
  listen: string[];
  /** Vazio é qualquer lugar. */
  from: string[];
  /** O último dia, como `2027-01-31`. */
  until: string | null;
  agent: boolean;
  x11: boolean;
  userRc: boolean;
  verify: boolean;
  /** Mantidos como estão no arquivo. */
  others: string[];
}

export interface AuthorizedKey {
  kind: string;
  fingerprint: string;
  comment: string;
  /** Desativada, ela continua na lista, mas não entra. */
  active: boolean;
  /** `null` se foram escritos de um jeito que o app não edita. */
  limits: KeyLimits | null;
  /** Os limites como estão no arquivo. */
  options: string;
  /** Fica em um aparelho, que pode exigir um PIN. */
  hardware: boolean;
  line: string;
  /** Só a chave, sem os limites. */
  publicLine: string;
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
  /** As portas são as de costume; só um administrador pode ver as verdadeiras. */
  portsGuessed: boolean;
  firewall: Firewall;
  /** `null` se só um administrador pode ver. */
  passwords: boolean | null;
  /** Com as senhas recusadas, alguma conta ou rede ainda as aceita. `null` se só um administrador pode ver. */
  passwordExceptions: boolean | null;
  /** As chaves ficam em um arquivo que só um administrador vê. */
  keysProtected: boolean;
  /** Outros lugares com chaves que entram, que o app não mostra. */
  otherKeys: string[];
  /** O firewall barra as redes públicas, e a rede em uso é uma delas. */
  onBlockedPublic: boolean;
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
  /** Entrou com senha. */
  password: boolean;
  /** Da chave com que entrou. `null` também se o sistema não informar. */
  fingerprint: string | null;
  /** O que a pessoa abriu. `null` se o sistema não informar. */
  activity: Activity | null;
}

/** Sem nada aberto, a conexão pode estar parada ou servir a um túnel de outro programa, que o servidor não informa. */
export interface Activity {
  terminal: boolean;
  command: boolean;
  files: boolean;
  /** Aberto por este aplicativo no outro computador. Os de outros programas não aparecem. */
  tunnel: boolean;
}

export type State = 'missing' | 'off' | 'blocked' | 'partial' | 'public' | 'on';

export function stateOf({ installed, running, firewall, onBlockedPublic }: Overview): State {
  if (!installed) return 'missing';
  if (!running) return 'off';
  if (firewall === 'closed') return 'blocked';
  if (onBlockedPublic) return 'public';
  return firewall === 'partial' ? 'partial' : 'on';
}

export const stateText: Record<State, { title: Text; text: Text }> = {
  missing: { title: 'Ninguém consegue entrar', text: 'O servidor SSH não está instalado. Ao ligar, ele é instalado pelo próprio sistema, o que leva alguns minutos.' },
  off: { title: 'Ninguém consegue entrar', text: 'O servidor SSH está instalado, mas desligado.' },
  blocked: { title: 'O firewall barra quem tenta entrar', text: 'O servidor está ligado, mas falta liberar a porta dele na rede local.' },
  partial: { title: 'Só algumas redes conseguem entrar', text: 'O firewall libera só parte das redes, e a sua pode estar entre as barradas.' },
  public: { title: 'A rede atual está bloqueada', text: 'O Windows marca esta rede como pública, e nelas ninguém entra. Se ela for da sua casa ou empresa, mude-a para privada nas configurações de rede do Windows.' },
  on: { title: 'Outros aparelhos podem entrar', text: 'O servidor SSH está ligado e atende quem está na mesma rede.' },
};

export const firewallText: Record<Firewall, Text> = {
  open: 'Liberado',
  partial: 'Liberado em parte',
  private: 'Liberado só em redes privadas',
  closed: 'Fechado',
  off: 'Desligado',
  unknown: 'Não verificado',
};

/** O que dizer de quem entra com senha. */
export function passwordsText({ passwords, passwordExceptions }: Overview): Text {
  if (passwords === null) return 'O sistema só mostra a escolha atual a um administrador.';
  if (passwords) return 'Quem souber a senha de uma conta consegue entrar. Só chaves é mais seguro.';
  if (passwordExceptions === null) return 'Senhas são recusadas na sua conta. Pode haver exceções, que o sistema só mostra a um administrador.';
  return passwordExceptions
    ? 'Senhas são recusadas na sua conta, mas a configuração do servidor ainda as aceita para outra conta ou rede. As exceções estão nos blocos Match do sshd_config, que o app não altera.'
    : 'Senhas são recusadas em todas as contas deste computador.';
}

/** Nome para mostrar de uma chave. */
export const keyName = ({ comment, fingerprint }: AuthorizedKey) => comment || fingerprint.replace(/^SHA256:/, '').slice(0, 12);

/** A chave com que alguém entrou, se ela ainda estiver na lista. */
export const keyOf = ({ fingerprint }: Incoming, keys: AuthorizedKey[] | null) =>
  (fingerprint !== null && keys?.find((k) => k.fingerprint === fingerprint)) || null;

/**
 * As conexões da mesma pessoa ficam juntas: mesmo usuário, endereço e chave, ou senha. Sem saber
 * com o que alguém entrou, ou se já entrou, cada conexão fica separada.
 */
export function byPerson(incoming: Incoming[]): [Incoming, ...Incoming[]][] {
  const people = new Map<string, [Incoming, ...Incoming[]]>();
  incoming.forEach((connection, i) => {
    const { pid, user, address, password, fingerprint } = connection;
    const known = pid !== 0 && user !== null && (password || fingerprint !== null);
    const person = known ? JSON.stringify([user, address, fingerprint]) : String(i);
    const same = people.get(person);
    if (same) same.push(connection);
    else people.set(person, [connection]);
  });
  return [...people.values()];
}

/** Entrou com uma chave que não está na lista. Uma lista que não pôde ser lida não diz nada. */
export const isUnlisted = (incoming: Incoming, keys: AuthorizedKey[] | null) =>
  incoming.fingerprint !== null && keys !== null && !keyOf(incoming, keys);

/** Com o que alguém entrou, ou `null` se o sistema não informar. */
export function signInText(incoming: Incoming, keys: AuthorizedKey[] | null): string | null {
  if (incoming.password) return tr('Senha');
  if (incoming.fingerprint === null) return null;
  if (isUnlisted(incoming, keys)) return tr('Chave fora da lista');
  const key = keyOf(incoming, keys);
  if (key && !key.active) return tr('Chave desativada: {0}', keyName(key));
  // Sem um nome, a impressão digital ao lado já basta.
  return key?.comment ? tr('Chave: {0}', key.comment) : tr('Chave');
}

/** Entrou com uma chave que só serve para túneis. */
export const isTunnelOnly = (incoming: Incoming, keys: AuthorizedKey[] | null) =>
  keyOf(incoming, keys)?.limits?.access === 'tunnels';

/** Entrou, mas não abriu nada que dê para ver. */
export const isSilent = (incoming: Incoming, keys: AuthorizedKey[] | null) =>
  incoming.activity !== null && !Object.values(incoming.activity).some(Boolean) && !isTunnelOnly(incoming, keys);

const listFormat = localized((locale) => new Intl.ListFormat(locale, { type: 'conjunction' }));

/** O que alguém abriu, ou `null` se o sistema não informar. */
export function activityText(incoming: Incoming, keys: AuthorizedKey[] | null): string | null {
  const { activity } = incoming;
  // A chave já diz tudo, mesmo sem ver os processos.
  if (isTunnelOnly(incoming, keys)) {
    const limits = keyOf(incoming, keys)?.limits;
    const allowed = limits?.tunnels === 'only' ? [...limits.open, ...limits.listen].join(', ') : '';
    return allowed ? tr('Túnel (chave só para túneis: {0})', allowed) : tr('Túnel (chave só para túneis)');
  }
  if (!activity) return null;
  if (isSilent(incoming, keys)) return tr('Sem atividade visível');
  const { terminal, command, files, tunnel } = activity;
  const opened = [terminal && tr('Terminal'), command && tr('Comando'), files && tr('Arquivos'), tunnel && tr('Túnel')].filter((text) => text !== false);
  return listFormat().format(opened.map((text, i) => (i ? text.toLocaleLowerCase() : text)));
}

/** Permite entrar a qualquer momento e de qualquer lugar, com um terminal. */
export const isOpen = ({ access, from, until, others }: KeyLimits) => access === 'full' && !from.length && !until && !others.length;

/** Uma chave com que o usuário consegue entrar se as senhas forem bloqueadas. */
export const isWayIn = ({ active, limits }: AuthorizedKey) => active && limits !== null && isOpen(limits);
export const hasWayIn = (keys: AuthorizedKey[] | null) => keys?.some(isWayIn) ?? false;

/** Senhas estão bloqueadas, e perder esta chave deixaria o usuário de fora. */
export const isLastWayIn = ({ passwords, keys }: Overview, key: AuthorizedKey) =>
  passwords === false && isWayIn(key) && !hasWayIn(keys?.filter((k) => k.fingerprint !== key.fingerprint) ?? null);

const accessText: Record<Exclude<Access, 'command'>, Text> = {
  full: 'Acesso completo',
  files: 'Lê e grava arquivos',
  readOnly: 'Só lê arquivos',
  tunnels: 'Só túneis',
};

const dayFormat = localized((locale) => new Intl.DateTimeFormat(locale, { dateStyle: 'short' }));

/** `2027-01-31` no fuso do computador, que é o que o servidor usa. */
export function isoDay(date: Date): string {
  const two = (n: number) => String(n).padStart(2, '0');
  return `${date.getFullYear()}-${two(date.getMonth() + 1)}-${two(date.getDate())}`;
}

/** Os limites em uma frase, do mais importante ao menos. */
export function limitsText({ limits, options }: AuthorizedKey, now = new Date()): string {
  if (!limits) return tr('Limites próprios: {0}', options);
  const { access, command, tunnels, open, listen, from, until, others } = limits;
  const day = until && dayFormat().format(new Date(`${until}T12:00`));
  return [
    access === 'command' ? tr('Só executa {0}', command) : tr(accessText[access]),
    access === 'full' && tunnels === 'none' && tr('sem túneis'),
    (access === 'full' || access === 'tunnels') && tunnels === 'only' && tr('túneis só para {0}', [...open, ...listen].join(', ')),
    from.length > 0 && tr('de {0}', from.join(', ')),
    day && (until < isoDay(now) ? tr('venceu em {0}', day) : tr('até {0}', day)),
    access === 'full' && !limits.agent && tr('sem agente SSH'),
    access === 'full' && !limits.x11 && tr('sem janelas X11'),
    access === 'full' && !limits.userRc && tr('sem ~/.ssh/rc'),
    limits.verify && tr('exige PIN ou biometria'),
    others.length > 0 && tr('outros limites: {0}', others.join(', ')),
  ].filter(Boolean).join(' · ');
}

/** Separa o que foi digitado em uma lista, por vírgula, espaço ou linha. */
export const listOf = (text: string) => text.split(/[\s,;]+/).filter(Boolean);
