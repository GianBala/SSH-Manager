<script lang="ts">
  import { tr } from '../../domain/i18n';
  import { untrack } from 'svelte';
  import { label } from '../../domain/host';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'tunnel'> = $props();
  const current = untrack(() => data.current);
  let name = $state(current?.name ?? '');
  let localPort = $state<number | null>(current?.localPort ?? null);
  let host = $state(untrack(() => (data.hosts.some((h) => h.id === current?.host) ? current!.host : data.hosts[0]!.id)));
  let destination = $state(current?.destination ?? '');
  const validPort = $derived(localPort !== null && Number.isInteger(localPort) && localPort >= 1 && localPort <= 65535);
</script>

<Dialog
  title={current ? tr('Editar túnel') : tr('Novo túnel')}
  action={tr('Salvar')}
  {busy}
  {error}
  disabled={!validPort || !destination.trim()}
  onsubmit={() => onsubmit({ name, localPort: localPort!, host, destination })}
  {oncancel}
>
  <label class="field">{tr('Nome')}<input id="tunnel-name" bind:value={name} placeholder={destination} autocomplete="off" /></label>
  <label class="field">{tr('Porta neste computador')}<input id="tunnel-port" type="number" min="1" max="65535" bind:value={localPort} /></label>
  <label class="field">
    {tr('Passar por')}
    <select id="tunnel-host" bind:value={host}>
      {#each data.hosts as option (option.id)}<option value={option.id}>{label(option.details)}</option>{/each}
    </select>
  </label>
  <label class="field">{tr('Destino')}<input id="tunnel-destination" bind:value={destination} placeholder="localhost:5432" autocomplete="off" spellcheck="false" /></label>
  <p class="hint">{tr('O destino é como o servidor o vê: localhost é o próprio servidor.')}</p>
</Dialog>
