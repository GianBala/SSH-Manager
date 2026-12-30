import { fromBackend } from '../domain/backend-text';
import { tr } from '../domain/i18n';
import type { Tunnel, TunnelStatus } from '../domain/tunnel';
import { localAddress } from '../domain/tunnel';
import type { AppState } from './app-state.svelte';

/** Regras de túnel, e quais estão abertas. */
export class TunnelBoard {
  list = $state.raw<Tunnel[]>([]);
  readonly live = $derived(this.list.filter((t) => t.status.state !== 'stopped'));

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
      await this.app.connecting(host, () => this.gateway.start(id));
      this.app.notify(tr('{0} aberto em {1}', details.name, localAddress(details)));
    });
  }

  changed(status: TunnelStatus) {
    const tunnel = this.list.find((t) => t.id === status.id);
    if (!tunnel) return;
    this.list = this.list.map((t) => (t === tunnel ? { ...t, status } : t));
    const watching = !this.app.active && this.app.view === 'tunnels';
    if (status.error && status.error !== tunnel.status.error && !watching) {
      this.app.notify(`${tunnel.details.name}: ${fromBackend(status.error)}`);
    }
  }
}
