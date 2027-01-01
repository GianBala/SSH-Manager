import { fromBackend } from '../domain/backend-text';
import { asFailure } from '../domain/failure';
import { type Host, label } from '../domain/host';
import { tr } from '../domain/i18n';
import { localAddress, serverAddress, type Tunnel, type TunnelStatus } from '../domain/tunnel';
import type { AppState } from './app-state.svelte';

/** Regras de túnel, e quais estão abertas. */
export class TunnelBoard {
  list = $state.raw<Tunnel[]>([]);
  readonly live = $derived(this.list.filter((t) => t.status.state !== 'stopped'));
  /** Os hosts que alcançam este computador agora, ou que voltarão a alcançar. */
  readonly reachedFrom = $derived([
    ...new Set(this.live.filter((t) => t.details.way === 'reverse' && t.status.state !== 'starting').map((t) => t.details.host)),
  ]);

  constructor(private readonly app: AppState) {}

  private get gateway() {
    return this.app.gateways.tunnels;
  }

  async refresh() {
    this.list = await this.gateway.list();
  }

  /** Cria um túnel ou, com `current`, muda um existente. */
  async edit(current: Tunnel | null) {
    if (!this.app.hosts.length) return this.app.notify(tr('Cadastre um host antes: o túnel passa por ele'));
    await this.app.ask('tunnel', { current: current?.details ?? null, hosts: this.app.hosts }, async (details) => {
      if (current) await this.gateway.update(current.id, details);
      else await this.gateway.create(details);
      await this.refresh();
    });
  }

  async remove({ id, details }: Tunnel) {
    await this.app.report(async () => {
      await this.gateway.remove(id);
      await this.refresh();
      this.app.notify(tr('{0} excluído', details.name), {
        label: tr('Desfazer'),
        run: async () => {
          await this.gateway.restore(id);
          await this.refresh();
        },
      });
    });
  }

  async toggle(tunnel: Tunnel) {
    const { id, details, status } = tunnel;
    await this.app.report(async () => {
      if (status.state !== 'stopped') return this.gateway.stop(id);
      const host = this.app.hosts.find((h) => h.id === details.host);
      if (!host) throw new Error(tr('o host deste túnel foi excluído; edite o túnel e escolha outro'));
      if (details.way === 'local') {
        await this.app.connecting(host, () => this.gateway.start(id, false));
        return this.app.notify(tr('{0} aberto em {1}', details.name, localAddress(details)));
      }
      if (!(await this.#startReverse(tunnel, host))) return;
      this.app.notify(tr('{0} aberto: {1} no servidor chega a este computador', details.name, serverAddress(details)));
    });
  }

  /** Liga um túnel reverso, com os avisos dele. Devolve `false` se o usuário desistir. */
  async #startReverse({ id, details, acknowledged }: Tunnel, host: Host): Promise<boolean> {
    if (details.way !== 'reverse') return false;
    const name = label(host.details);
    if (!acknowledged) {
      const accepted = await this.app.ask('reverse', { host: name, details }, async () => {
        await this.gateway.acknowledge(id);
        await this.refresh();
      });
      if (!accepted) return false;
    }
    const start = (allowNetwork: boolean) => this.app.connecting(host, () => this.gateway.start(id, allowNetwork));
    try {
      await start(false);
      return true;
    } catch (error) {
      if (asFailure(error).code !== 'exposed') throw error;
    }
    const accepted = await this.app.ask('confirm', {
      title: tr('Este servidor abre a porta para a rede'),
      text: tr(
        'A configuração de {0} (GatewayPorts) abre os túneis para outros aparelhos, e não só para ele. O túnel já foi fechado. Se você continuar, quem alcançar a porta {1} desse servidor chega a este computador, talvez até pela internet.',
        name,
        details.serverPort,
      ),
      action: tr('Ligar mesmo assim'),
    });
    if (accepted) await start(true);
    return accepted !== null;
  }

  /** Não espera pela próxima tentativa de reconexão. */
  hurry({ id }: Tunnel) {
    void this.app.report(() => this.gateway.start(id, false));
  }

  changed(status: TunnelStatus) {
    const tunnel = this.list.find((t) => t.id === status.id);
    if (!tunnel) return;
    this.list = this.list.map((t) => (t === tunnel ? { ...t, status } : t));
    const watching = !this.app.active && this.app.view === 'tunnels';
    if (watching) return;
    const { name } = tunnel.details;
    const { state, error } = tunnel.status;
    if (status.state === 'reconnecting') this.app.notify(tr('{0}: a conexão caiu. Reconectando…', name));
    else if (status.error && status.error !== error) this.app.notify(`${name}: ${fromBackend(status.error)}`);
    else if (status.state === 'open' && state === 'reconnecting') this.app.notify(tr('{0} reconectado', name));
  }
}
