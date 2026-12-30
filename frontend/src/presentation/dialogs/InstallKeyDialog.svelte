<script lang="ts">
  import { tr } from '../../domain/i18n';
  import { untrack } from 'svelte';
  import { group, label } from '../../domain/host';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'installKey'> = $props();
  const groups = $derived(group(data.hosts));
  let host = $state(untrack(() => groups[0]?.hosts[0]?.id ?? ''));
</script>

<Dialog title={tr('Instalar chave no servidor')} action={tr('Instalar')} {busy} {error} disabled={!host} onsubmit={() => onsubmit(host)} {oncancel}>
  <p>
    {tr('A parte pública de')} <b>{data.key}</b> {tr('será adicionada ao authorized_keys. As chaves que já estão lá não mudam, e o host passa a usar esta chave se o servidor a aceitar.')}
  </p>
  {#if data.hosts.length}
    <label class="field">
      {tr('Servidor')}
      <select id="install-host" bind:value={host}>
        {#each groups as { name, hosts }}
          <optgroup label={name || tr('Sem grupo')}>
            {#each hosts as h}<option value={h.id}>{label(h.details)}</option>{/each}
          </optgroup>
        {/each}
      </select>
    </label>
  {:else}
    <p class="hint">{tr('Cadastre um host primeiro.')}</p>
  {/if}
</Dialog>
