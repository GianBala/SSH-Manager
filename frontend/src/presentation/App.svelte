<script lang="ts">
  import { fade, scale } from 'svelte/transition';
  import type { TerminalGateway } from '../application/terminal-gateway';
  import type { Connection } from '../domain/session';
  import ConnectForm from './ConnectForm.svelte';
  import TerminalView from './TerminalView.svelte';

  let { gateway }: { gateway: TerminalGateway } = $props();
  let connection = $state.raw<Connection | null>(null);
</script>

{#if connection}
  <main in:scale={{ start: 0.97, duration: 260 }}>
    <TerminalView {gateway} {connection} onleave={() => (connection = null)} />
  </main>
{:else}
  <main in:fade={{ duration: 180 }}>
    <ConnectForm onconnect={(c) => (connection = c)} />
  </main>
{/if}

<style>
  main { height: 100%; }
</style>
