<script lang="ts">
  import { fromBackend } from '../domain/backend-text';
  import { tr } from '../domain/i18n';
  import { label } from '../domain/host';
  import { linksText, localAddress, serverAddress, type Tunnel } from '../domain/tunnel';
  import type { AppState } from './app-state.svelte';
  import Icon from './Icon.svelte';

  let { app }: { app: AppState } = $props();
  const { tunnels } = $derived(app);

  const hostName = ({ details }: Tunnel) => {
    const host = app.hosts.find((h) => h.id === details.host);
    return host ? label(host.details) : tr('Host excluído');
  };

  /** O endereço de quem usa o túnel, no lado em que ele abre a porta. */
  const entrance = ({ details }: Tunnel) => (details.way === 'local' ? localAddress(details) : serverAddress(details));

  async function copy(tunnel: Tunnel) {
    const address = entrance(tunnel);
    if (await app.report(() => app.gateways.system.copy(address))) app.notify(tr('{0} copiado', address));
  }
</script>

{#snippet wire()}<svg aria-hidden="true"><line x1="3" y1="7" x2="100%" y2="7" /></svg>{/snippet}

<div class="page">
  <div class="page-top">
    <h1>{tr('Túneis')}</h1>
    <button class="btn primary" id="new-tunnel" onclick={() => void tunnels.edit(null)}><Icon name="plus" size={18} />{tr('Novo túnel')}</button>
  </div>

  {#if tunnels.list.length}
    <ul>
      {#each tunnels.list as tunnel (tunnel.id)}
        {const { details, status } = $derived(tunnel)}
        {const reverse = $derived(details.way === 'reverse')}
        <li class={[status.state, { reverse }]}>
          <h2>{details.name}{#if reverse}<small>{tr('Reverso')}</small>{/if}</h2>
          <button class="icon-btn" aria-label={tr('Editar {0}', details.name)} title={tr('Editar')} onclick={() => void tunnels.edit(tunnel)}><Icon name="edit" size={18} /></button>
          <button class="icon-btn" aria-label={tr('Excluir {0}', details.name)} title={tr('Excluir')} onclick={() => void tunnels.remove(tunnel)}><Icon name="bin" size={18} /></button>
          <button
            class="switch"
            role="switch"
            aria-checked={status.state !== 'stopped'}
            aria-label={tr('Ligar {0}', details.name)}
            aria-busy={status.state === 'starting' || status.state === 'reconnecting'}
            onclick={() => void tunnels.toggle(tunnel)}
          ><i></i></button>
          <div class="path">
            {#if reverse}
              <span title={tr('Neste computador')}>{localAddress(details)}</span>
              {@render wire()}<span>{hostName(tunnel)}</span>{@render wire()}
              <button title={tr('Copiar o endereço no servidor')} onclick={() => void copy(tunnel)}>{entrance(tunnel)}</button>
            {:else}
              <button title={tr('Copiar')} onclick={() => void copy(tunnel)}>{entrance(tunnel)}</button>
              {@render wire()}<span>{hostName(tunnel)}</span>{@render wire()}<span>{serverAddress(details)}</span>
            {/if}
          </div>
          {#if reverse && status.state === 'open'}
            <p class="reach">
              {tr('O servidor alcança este computador')}, {linksText(status.links)}.
              {#if status.reach === 'network'}<b>{tr('A rede do servidor também alcança.')}</b>
              {:else if status.reach === 'unknown'}<b>{tr('Não deu para conferir se outros aparelhos alcançam a porta no servidor.')}</b>{/if}
            </p>
          {/if}
          {#if status.state === 'reconnecting'}
            <p role="alert">{tr('Conexão perdida')}. {tr('Reconectando')}… <button class="link" onclick={() => tunnels.hurry(tunnel)}>{tr('Tentar agora')}</button></p>
          {:else if status.error}<p role="alert">{fromBackend(status.error)}</p>{/if}
        </li>
      {/each}
    </ul>
  {:else}
    <div class="empty">
      <p>{tr('Um túnel leva uma porta deste computador até um serviço que só o servidor alcança, como um banco de dados. Só programas deste computador podem usá-lo.')}</p>
    </div>
  {/if}
</div>

<style>
  .page { height: 100%; }
  ul { display: grid; gap: 12px; max-width: 860px; }
  li { display: grid; grid-template-columns: minmax(0, 1fr) repeat(3, auto); align-items: center; gap: 4px; padding: 14px 16px; border: 1px solid var(--line); border-radius: 16px; background: var(--panel); animation: rise 0.42s var(--ease) backwards; }
  li:nth-child(2) { animation-delay: 0.04s; }
  li:nth-child(n + 3) { animation-delay: 0.08s; }
  h2 { overflow: hidden; font-size: 17px; line-height: 1.3; text-overflow: ellipsis; white-space: nowrap; }
  .switch { width: 52px; height: 30px; margin-left: 8px; padding: 3px; border-radius: 15px; background: var(--line); transition: background-color 0.25s; }
  .switch i { display: block; width: 24px; height: 24px; border-radius: 50%; background: #fff; box-shadow: 0 1px 3px #0005; transition: transform 0.28s var(--ease); }
  .switch[aria-checked='true'] { background: light-dark(#161618, #b79f16); }
  .switch[aria-checked='true'] i { transform: translateX(22px); }
  .switch[aria-busy='true'] i { animation: pulse 0.8s ease-in-out infinite alternate; }
  h2 small { margin-left: 10px; padding: 2px 8px; border-radius: 6px; background: var(--raised); font-size: 13px; font-weight: 600; color: var(--dim); }
  .reach { grid-column: 1 / -1; margin-top: 6px; font-size: 14px; color: var(--dim); }
  .reach b { font-weight: 600; color: var(--bad); }
  .path { display: flex; grid-column: 1 / -1; align-items: center; gap: 10px; margin-top: 8px; font: 400 13px var(--mono); }
  .path > :not(svg) { overflow: hidden; padding: 6px 10px; border-radius: 8px; background: var(--raised); text-overflow: ellipsis; white-space: nowrap; }
  .path button:hover { filter: brightness(1.15); }
  svg { flex: 1 0 24px; max-width: 140px; height: 14px; }
  line { stroke: var(--line); stroke-width: 3; stroke-linecap: round; }
  .open line { stroke: var(--focus); stroke-dasharray: 2 10; animation: flow 0.7s linear infinite; }
  .reverse line { animation-direction: reverse; }
  p[role='alert'] { grid-column: 1 / -1; margin-top: 6px; font-size: 14px; color: var(--bad); overflow-wrap: anywhere; }
  .link { font-weight: 600; text-decoration: underline; text-underline-offset: 3px; }
  @keyframes flow { to { stroke-dashoffset: -12; } }
  @keyframes pulse { to { opacity: 0.4; } }
</style>
