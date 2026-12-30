<script lang="ts">
  import { untrack } from 'svelte';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'renameKey'> = $props();
  let name = $state(untrack(() => data.name));
</script>

<Dialog title="Renomear chave" action="Renomear" {busy} {error} disabled={!name.trim()} onsubmit={() => onsubmit(name.trim())} {oncancel}>
  <label class="field">Novo nome<input bind:value={name} autocomplete="off" spellcheck="false" /></label>
  <p class="hint">Os hosts que usam esta chave acompanham a mudança.</p>
</Dialog>
