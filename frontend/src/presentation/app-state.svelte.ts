import type { Gateways } from '../application/gateways';
import { withTrust } from '../application/with-trust';
import { asFailure, describe, type IdentityFailure } from '../domain/failure';
import { type Host, type ImportCandidate, label } from '../domain/host';
import { type NewKey, type SshKey, suggestName } from '../domain/key';
import type { Answer, Question } from '../domain/question';
import type { SessionPhase } from '../domain/session';

export type View = 'hosts' | 'keys';

/** Janelas do aplicativo: o que cada uma recebe e o que devolve. */
export interface Dialogs {
  question: { data: Question; answer: Answer };
  trust: { data: { host: string; failure: IdentityFailure }; answer: true };
  importHosts: { data: ImportCandidate[]; answer: string[] };
  generateKey: { data: null; answer: NewKey };
  importKey: { data: { name: string }; answer: { name: string; passphrase: string } };
  renameKey: { data: { name: string }; answer: string };
  installKey: { data: { key: string; hosts: Host[] }; answer: string };
  confirm: { data: { title: string; text: string; action: string }; answer: true };
}
export type DialogKind = keyof Dialogs;

export interface OpenDialog<K extends DialogKind = DialogKind> {
  id: number;
  kind: K;
  data: Dialogs[K]['data'];
  /** Executado com a janela aberta; se falhar, ela mostra o erro e continua aberta. */
  attempt: (answer: Dialogs[K]['answer']) => Promise<void>;
  close: (answer: Dialogs[K]['answer'] | null) => void;
}

export interface Toast {
  id: number;
  message: string;
  undo?: () => Promise<void>;
}

/** Uma aba com um terminal aberto. */
export class Session {
  phase = $state<SessionPhase>('connecting');
  readonly title: string;

  constructor(
    readonly id: number,
    readonly host: Host,
    /** De onde o terminal nasce na animação de abertura. */
    readonly origin: DOMRect | null,
  ) {
    this.title = label(host.details);
  }
}

let nextId = 1;

/** Estado da janela e as ações que envolvem mais de uma tela. */
export class AppState {
  hosts = $state.raw<Host[]>([]);
  keys = $state.raw<SshKey[]>([]);
  loaded = $state(false);
  view = $state<View>('hosts');
  sessions = $state.raw<Session[]>([]);
  activeId = $state<number | null>(null);
  toast = $state.raw<Toast | null>(null);
  /** Em fila, uma por vez: uma pergunta nova nunca rouba o foco de quem está digitando. */
  dialogs = $state.raw<OpenDialog[]>([]);
  /** Chave recém-criada, para a tela animar o desenho dela. */
  newKey = $state<string | null>(null);

  readonly active = $derived(this.sessions.find((s) => s.id === this.activeId) ?? null);

  constructor(readonly gateways: Gateways) {}

  async start() {
    await this.report(async () => {
      await this.gateways.system.listen({
        hostsChanged: () => void this.report(() => this.refreshHosts()),
        question: (question, answer) => void this.ask('question', question).then(answer),
      });
      await Promise.all([this.refreshHosts(), this.refreshKeys()]);
    });
    this.loaded = true;
  }

  async refreshHosts() {
    this.hosts = await this.gateways.hosts.list();
  }

  async refreshKeys() {
    this.keys = await this.gateways.keys.list();
  }

  notify(message: string, undo?: () => Promise<void>) {
    this.toast = { id: nextId++, message, undo };
  }

  /** Executa uma ação e avisa se ela falhar. Devolve se deu certo. */
  async report(action: () => Promise<unknown>): Promise<boolean> {
    try {
      await action();
      return true;
    } catch (error) {
      const failure = asFailure(error);
      if (failure.code !== 'cancelled') this.notify(describe(failure));
      return false;
    }
  }

  /** Abre uma janela e espera a resposta; `null` se o usuário desistir. */
  ask<K extends DialogKind>(
    kind: K,
    data: Dialogs[K]['data'],
    attempt: (answer: Dialogs[K]['answer']) => Promise<void> = async () => {},
  ): Promise<Dialogs[K]['answer'] | null> {
    return new Promise((resolve) => {
      const id = nextId++;
      const close = (answer: Dialogs[K]['answer'] | null) => {
        this.dialogs = this.dialogs.filter((d) => d.id !== id);
        resolve(answer);
      };
      const dialog: OpenDialog<K> = { id, kind, data, attempt, close };
      this.dialogs = [...this.dialogs, dialog as unknown as OpenDialog];
    });
  }

  go(view: View) {
    this.view = view;
    this.activeId = null;
  }

  // ------------------------------------------------------------- conexões

  /** Conecta pedindo a confirmação da identidade do servidor quando preciso. */
  connecting<T>(host: Host, attempt: () => Promise<T>, onconfirm = (_waiting: boolean) => {}) {
    return withTrust(
      attempt,
      async (failure) => {
        onconfirm(true);
        const accepted = await this.ask('trust', { host: label(host.details), failure });
        onconfirm(false);
        return accepted !== null;
      },
      (fingerprint, replace) => this.gateways.connections.trust(host.id, fingerprint, replace),
    );
  }

  openSession(host: Host, origin: DOMRect | null = null) {
    const session = new Session(nextId++, host, origin);
    this.sessions = [...this.sessions, session];
    this.activeId = session.id;
  }

  closeSession(id: number) {
    const at = this.sessions.findIndex((s) => s.id === id);
    if (at < 0) return;
    this.sessions = this.sessions.filter((s) => s.id !== id);
    if (this.activeId === id) this.activeId = (this.sessions[at] ?? this.sessions[at - 1])?.id ?? null;
  }

  // ---------------------------------------------------------------- hosts

  async removeHost(host: Host) {
    await this.report(async () => {
      await this.gateways.hosts.remove(host.id);
      await this.refreshHosts();
      this.notify(`${label(host.details)} excluído`, async () => {
        await this.gateways.hosts.restore(host.id);
        await this.refreshHosts();
      });
    });
  }

  async importHosts() {
    await this.report(async () => {
      const found = await this.gateways.hosts.previewImport();
      let count = 0;
      const chosen = await this.ask('importHosts', found, async (aliases) => {
        count = await this.gateways.hosts.import(aliases);
      });
      if (!chosen) return;
      await this.refreshHosts();
      this.notify(count === 1 ? '1 host importado' : `${count} hosts importados`);
    });
  }

  // --------------------------------------------------------------- chaves

  private async keyAdded(key: SshKey) {
    await this.refreshKeys();
    this.newKey = key.name;
    this.notify(`${key.name} e ${key.name}.pub salvas em ~/.ssh`);
  }

  async generateKey() {
    let created: SshKey | undefined;
    await this.ask('generateKey', null, async (key) => {
      created = await this.gateways.keys.generate(key);
    });
    if (created) await this.report(() => this.keyAdded(created!));
  }

  async importKey() {
    await this.report(async () => {
      const path = await this.gateways.system.pickFile('Escolha a chave privada');
      if (!path) return;
      let created: SshKey | undefined;
      await this.ask('importKey', { name: suggestName(path) }, async ({ name, passphrase }) => {
        created = await this.gateways.keys.import(path, name, passphrase);
      });
      if (created) await this.keyAdded(created);
    });
  }

  async renameKey(key: SshKey) {
    const name = await this.ask('renameKey', { name: key.name }, (to) => this.gateways.keys.rename(key.name, to));
    if (name) await this.report(() => Promise.all([this.refreshKeys(), this.refreshHosts()]));
  }

  async deleteKey(key: SshKey, users: Host[]) {
    const names = users.map((h) => label(h.details)).join(', ');
    const effect =
      users.length === 0 ? 'Nenhum host usa esta chave.'
      : users.length === 1 ? `${names} usa esta chave e passará a pedir senha.`
      : `${names} usam esta chave e passarão a pedir senha.`;
    const confirmed = await this.ask('confirm', {
      title: `Excluir a chave ${key.name}?`,
      text: `${effect} Os arquivos serão apagados de ~/.ssh, e isso não pode ser desfeito.`,
      action: 'Excluir',
    });
    if (!confirmed) return;
    await this.report(async () => {
      await this.gateways.keys.delete(key.name);
      this.notify(`Chave ${key.name} excluída`);
    });
    await this.report(() => Promise.all([this.refreshKeys(), this.refreshHosts()]));
  }

  async copyKey(key: SshKey) {
    await this.report(async () => {
      await this.gateways.system.copy(key.publicLine ?? '');
      this.notify('Chave pública copiada');
    });
  }

  async installKey(key: SshKey) {
    const hostId = await this.ask('installKey', { key: key.name, hosts: this.hosts });
    const host = this.hosts.find((h) => h.id === hostId);
    if (!host) return;
    const name = label(host.details);
    this.notify(`Instalando a chave em ${name}…`);
    await this.report(async () => {
      const { added, inUse } = await this.connecting(host, () => this.gateways.keys.install(key.name, host.id));
      await this.refreshHosts();
      const done = added ? `Chave instalada em ${name}` : `A chave já estava em ${name}`;
      this.notify(inUse ? done : `${done}, mas o servidor não aceitou entrar com ela. O host continua como estava`);
    });
  }
}
