<script lang="ts">
  import { tr } from '../../domain/i18n';
  import { untrack } from 'svelte';
  import { citation } from '../app-state.svelte';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'renameKey'> = $props();
  let name = $state(untrack(() => data.name));
</script>

<Dialog title={tr('Renomear chave')} action={tr('Renomear')} {busy} {error} disabled={!name.trim()} onsubmit={() => onsubmit(name.trim())} {oncancel}>
  <label class="field">{tr('Novo nome')}<input bind:value={name} autocomplete="off" spellcheck="false" /></label>
  <p class="hint">{tr('Os hosts que usam esta chave acompanham a mudança.')}</p>
  {#if data.cited.length}<p class="hint">{citation(data.cited)}</p>{/if}
</Dialog>
