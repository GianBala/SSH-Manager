<script lang="ts">
  import { tr } from '../../domain/i18n';
  import { untrack } from 'svelte';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'snippet'> = $props();
  let name = $state(untrack(() => data?.name ?? ''));
  let command = $state(untrack(() => data?.command ?? ''));
</script>

<Dialog
  title={data ? tr('Editar snippet') : tr('Novo snippet')}
  action={tr('Salvar')}
  {busy}
  {error}
  disabled={!name.trim() || !command.trim()}
  onsubmit={() => onsubmit({ name, command })}
  {oncancel}
>
  <label class="field">{tr('Nome')}<input id="snippet-name" bind:value={name} autocomplete="off" /></label>
  <label class="field">{tr('Comando')}<textarea id="snippet-command" class="mono" rows="4" bind:value={command} autocomplete="off" spellcheck="false"></textarea></label>
  <p class="hint">{tr('Escreva {0} no que muda a cada vez. O valor é pedido na hora de usar.', '{{' + tr('nome') + '}}')}</p>
</Dialog>
