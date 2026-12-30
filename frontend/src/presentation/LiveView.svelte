<script lang="ts">
  import { destinationText, originText } from '../domain/external';
  import { phaseText } from '../domain/session';
  import { duration } from '../domain/time';
  import { localAddress } from '../domain/tunnel';
  import type { AppState } from './app-state.svelte';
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
  <div class="page-top"><h1>Conexões ativas</h1></div>

  <section>
    <h2>Sessões</h2>
    <ul>
      {#each app.sessions as session (session.id)}
        <li>
          <OsIcon os={session.host ? (app.hosts.find((h) => h.id === session.host?.id)?.os ?? null) : 'local'} small />
          <button class="about" title="Mostrar" onclick={() => app.show(session)}>
            <b>{session.title}</b>
            <small><StatusDot phase={session.phase} />{phaseText[session.phase]} há {duration(now - session.since)}</small>
          </button>
          <button class="btn danger" onclick={() => app.closeSession(session)}>Encerrar</button>
        </li>
      {:else}
        <li class="none">Nenhuma sessão aberta.</li>
      {/each}
    </ul>
  </section>

  <section>
    <h2>Transferências</h2>
    <ul>
      {#each app.work.moving as item (item.transfer.id)}
        <TransferRow work={app.work} {item} showHost />
      {:else}
        <li class="none">Nenhuma transferência em andamento.</li>
      {/each}
    </ul>
  </section>

  <section>
    <h2>Túneis</h2>
    <ul>
      {#each app.tunnels.live as tunnel (tunnel.id)}
        <li>
          <Icon name="tunnel" />
          <button class="about" title="Mostrar" onclick={() => app.go('tunnels')}>
            <b>{tunnel.details.name}</b>
            <small>{tunnel.status.since === null ? 'Abrindo' : `${localAddress(tunnel.details)}, aberto há ${duration(now - tunnel.status.since)}`}</small>
          </button>
          <button class="btn danger" onclick={() => void app.tunnels.toggle(tunnel)}>Encerrar</button>
        </li>
      {:else}
        <li class="none">Nenhum túnel aberto.</li>
      {/each}
    </ul>
  </section>

  <section id="external">
    <h2>Fora do app</h2>
    <ul>
      {#if app.external.error}
        <li class="none">{app.external.error}</li>
      {:else if app.external.list}
        {#each app.external.list as connection (`${connection.pid} ${connection.started}`)}
          <li>
            <Icon name="terminal" />
            <div class="about">
              <b title={destinationText(connection)}>{connection.host ?? destinationText(connection)}</b>
              <small>{originText(connection)}, há {duration(now - connection.started * 1000)}</small>
            </div>
            {#if connection.mine}<button class="btn danger" onclick={() => void app.external.end(connection)}>Encerrar</button>{/if}
          </li>
        {:else}
          <li class="none">Nenhum outro programa com conexão SSH aberta.</li>
        {/each}
      {:else}
        <li class="none">Procurando…</li>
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
