<script lang="ts">
  import { tr } from '../../domain/i18n';
  import { untrack } from 'svelte';
  import { label } from '../../domain/host';
  import { isPort } from '../../domain/tunnel';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'tunnel'> = $props();
  const current = untrack(() => data.current);
  let name = $state(current?.name ?? '');
  let way = $state(current?.way ?? 'local');
  let localPort = $state<number | null>(current?.localPort ?? null);
  let host = $state(untrack(() => (data.hosts.some((h) => h.id === current?.host) ? current!.host : data.hosts[0]!.id)));
  let destination = $state(current?.way === 'local' ? current.destination : '');
  let serverPort = $state<number | null>(current?.way === 'reverse' ? current.serverPort : null);
  const complete = $derived(isPort(localPort) && (way === 'local' ? destination.trim() : isPort(serverPort)));

  function save() {
    const common = { name, localPort: localPort!, host };
    onsubmit(way === 'local' ? { ...common, way, destination } : { ...common, way, serverPort: serverPort! });
  }
</script>

{#snippet through()}
  <label class="field">
    {way === 'local' ? tr('Passar por') : tr('Servidor')}
    <select id="tunnel-host" bind:value={host}>
      {#each data.hosts as option (option.id)}<option value={option.id}>{label(option.details)}</option>{/each}
    </select>
  </label>
{/snippet}

<Dialog title={current ? tr('Editar túnel') : tr('Novo túnel')} action={tr('Salvar')} {busy} {error} disabled={!complete} onsubmit={save} {oncancel}>
  <label class="field">{tr('Nome')}<input id="tunnel-name" bind:value={name} placeholder={way === 'local' ? destination : localPort ? `localhost:${localPort}` : ''} autocomplete="off" /></label>
  <label class="field">
    {tr('Direção')}
    <select id="tunnel-way" bind:value={way}>
      <option value="local">{tr('Daqui para o servidor')}</option>
      <option value="reverse">{tr('Do servidor para cá (reverso, avançado)')}</option>
    </select>
  </label>
  {#if way === 'local'}
    <label class="field">{tr('Porta neste computador')}<input id="tunnel-port" type="number" min="1" max="65535" bind:value={localPort} /></label>
    {@render through()}
    <label class="field">{tr('Destino')}<input id="tunnel-destination" bind:value={destination} placeholder="localhost:5432" autocomplete="off" spellcheck="false" /></label>
    <p class="hint">{tr('O destino é como o servidor o vê: localhost é o próprio servidor.')}</p>
  {:else}
    {@render through()}
    <label class="field">{tr('Porta no servidor')}<input id="tunnel-server-port" type="number" min="1" max="65535" placeholder="8080" bind:value={serverPort} /></label>
    <label class="field">{tr('Porta do serviço neste computador')}<input id="tunnel-port" type="number" min="1" max="65535" placeholder="3000" bind:value={localPort} /></label>
    <p class="hint">{tr('Quem usa o servidor passa a alcançar esse serviço deste computador. O túnel não chega a outros aparelhos da sua rede.')}</p>
  {/if}
</Dialog>
