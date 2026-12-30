<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import type { Gateways } from '../application/gateways';
  import { AppState } from './app-state.svelte';
  import DialogHost from './dialogs/DialogHost.svelte';
  import HostsView from './HostsView.svelte';
  import KeysView from './KeysView.svelte';
  import Rail from './Rail.svelte';
  import TabBar from './TabBar.svelte';
  import TerminalView from './TerminalView.svelte';
  import Toast from './Toast.svelte';

  let { gateways }: { gateways: Gateways } = $props();
  const app = new AppState(untrack(() => gateways));
  onMount(() => void app.start());
</script>

<div class="window">
  <TabBar {app} />
  <Rail {app} />
  <main>
    {#if !app.active && app.loaded}
      {#if app.view === 'hosts'}<HostsView {app} />{:else}<KeysView {app} />{/if}
    {/if}
    <!-- As sessões continuam montadas: trocar de aba não pode perder a saída. -->
    {#each app.sessions as session (session.id)}
      <TerminalView {app} {session} active={session.id === app.activeId} />
    {/each}
  </main>
</div>
<DialogHost {app} />
<Toast {app} />

<style>
  .window { display: grid; grid-template: 48px minmax(0, 1fr) / 188px minmax(0, 1fr); height: 100%; }
  main { position: relative; overflow: hidden; }
  @media (max-width: 900px) {
    .window { grid-template-columns: 62px minmax(0, 1fr); }
  }
</style>
