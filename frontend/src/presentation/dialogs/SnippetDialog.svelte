<script lang="ts">
  import { untrack } from 'svelte';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'snippet'> = $props();
  let name = $state(untrack(() => data?.name ?? ''));
  let command = $state(untrack(() => data?.command ?? ''));
</script>

<Dialog
  title={data ? 'Editar snippet' : 'Novo snippet'}
  action="Salvar"
  {busy}
  {error}
  disabled={!name.trim() || !command.trim()}
  onsubmit={() => onsubmit({ name, command })}
  {oncancel}
>
  <label class="field">Nome<input id="snippet-name" bind:value={name} autocomplete="off" /></label>
  <label class="field">Comando<textarea id="snippet-command" class="mono" rows="4" bind:value={command} autocomplete="off" spellcheck="false"></textarea></label>
</Dialog>
