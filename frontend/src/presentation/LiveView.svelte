<script lang="ts">
  import { tr } from '../domain/i18n';
  import { destinationText, originText } from '../domain/external';
  import { phaseText } from '../domain/session';
  import { duration } from '../domain/time';
  import { linksText, localAddress } from '../domain/tunnel';
  import type { AppState } from './app-state.svelte';
  import { guestOf } from './file-work.svelte';
  import Icon from './Icon.svelte';
  import OsIcon from './OsIcon.svelte';
  import StatusDot from './StatusDot.svelte';
  import TransferRow from './TransferRow.svelte';

  let { app }: { app: AppState } = $props();
  let now = $state(Date.now());
  $effect(() => {
    const timer = setInterval(() => (now = Date.now()), 1000);
    return () => clearInterval(timer);
  });
  $effect(() => app.external.watch());
</script>

<div class="page">
  <div class="page-top"><h1>{tr('Conexões ativas')}</h1></div>

  <section>
    <h2>{tr('Sessões')}</h2>
    <ul>
      {#each app.sessions as session (session.id)}
        <li>
          <OsIcon os={session.host ? (app.hosts.find((h) => h.id === session.host?.id)?.os ?? null) : 'local'} small />
          <button class="about" title={tr('Mostrar')} onclick={() => app.show(session)}>
            <b>{session.title}</b>
            <small><StatusDot phase={session.phase} />{tr('{0} há {1}', tr(phaseText[session.phase]), duration(now - session.since))}</small>
          </button>
          <button class="btn danger" onclick={() => app.closeSession(session)}>{tr('Encerrar')}</button>
        </li>
        {const guest = $derived(guestOf(session))}
        {#if guest}
          <li>
            <OsIcon os={app.hosts.find((h) => h.id === guest.host?.id)?.os ?? null} small />
            <button class="about" title={tr('Mostrar')} onclick={() => app.showFiles(session)}>
              <b>{guest.title}</b>
              <small><StatusDot phase={guest.phase} />{tr('{0} há {1}', tr(phaseText[guest.phase]), duration(now - guest.since))}, {tr('só arquivos, ao lado de {0}', session.title)}</small>
            </button>
            <button class="btn danger" onclick={() => void app.work.showLeft(session, null)}>{tr('Encerrar')}</button>
          </li>
        {/if}
      {:else}
        <li class="none">{tr('Nenhuma sessão aberta.')}</li>
      {/each}
    </ul>
  </section>

  <section>
    <h2>{tr('Transferências')}</h2>
    <ul>
      {#each app.work.moving as item (item.transfer.id)}
        <TransferRow work={app.work} {item} showHost />
      {:else}
        <li class="none">{tr('Nenhuma transferência em andamento.')}</li>
      {/each}
    </ul>
  </section>

  <section>
    <h2>{tr('Túneis')}</h2>
    <ul>
      {#each app.tunnels.live as tunnel (tunnel.id)}
        <li>
          <Icon name="tunnel" />
          <button class="about" title={tr('Mostrar')} onclick={() => app.go('tunnels')}>
            <b>{tunnel.details.name}</b>
            <small>{tunnel.status.state === 'reconnecting' ? tr('Reconectando') : tunnel.status.since === null ? tr('Abrindo') : tr('{0}, aberto há {1}', localAddress(tunnel.details), duration(now - tunnel.status.since))}</small>
            {#if tunnel.details.way === 'reverse' && tunnel.status.state === 'open'}<small class="reverse">{tr('O servidor alcança este computador')}, {linksText(tunnel.status.links)}</small>{/if}
          </button>
          <button class="btn danger" onclick={() => void app.tunnels.toggle(tunnel)}>{tr('Encerrar')}</button>
        </li>
      {:else}
        <li class="none">{tr('Nenhum túnel aberto.')}</li>
      {/each}
    </ul>
  </section>

  <section id="external">
    <h2>{tr('Fora do app')}</h2>
    <ul>
      {#if app.external.error}
        <li class="none">{app.external.error}</li>
      {:else if app.external.list}
        {#each app.external.list as connection (`${connection.pid} ${connection.started}`)}
          <li>
            <Icon name="terminal" />
            <div class="about">
              <b title={destinationText(connection)}>{connection.host ?? destinationText(connection)}</b>
              <small>{tr('{0}, há {1}', originText(connection), duration(now - connection.started * 1000))}</small>
            </div>
            {#if connection.mine}<button class="btn danger" onclick={() => void app.external.end(connection)}>{tr('Encerrar')}</button>{/if}
          </li>
        {:else}
          <li class="none">{tr('Nenhum outro programa com conexão SSH aberta.')}</li>
        {/each}
      {:else}
        <li class="none">{tr('Procurando…')}</li>
      {/if}
    </ul>
  </section>
</div>

<style>
  .page { height: 100%; }
  section { margin-bottom: 24px; animation: rise 0.42s var(--ease) backwards; }
  section:nth-of-type(2) { animation-delay: 0.04s; }
  section:nth-of-type(3) { animation-delay: 0.08s; }
  h2 { margin-bottom: 8px; font-size: 15px; font-weight: 600; color: var(--dim); }
  ul { overflow: hidden; border: 1px solid var(--line); border-radius: 14px; background: var(--panel); }
  li { display: flex; align-items: center; gap: 14px; padding: 10px 14px; }
  li + li { border-top: 1px solid var(--line); }
  section:nth-of-type(4) { animation-delay: 0.12s; }
  .about { flex: 1; min-width: 0; }
  b { display: block; overflow: hidden; font-weight: 600; text-overflow: ellipsis; white-space: nowrap; }
  small { display: flex; align-items: center; gap: 8px; font-size: 14px; color: var(--dim); }
  .none { padding: 16px; color: var(--dim); }
</style>
