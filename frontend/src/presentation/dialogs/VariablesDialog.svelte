<script lang="ts">
  import { untrack } from 'svelte';
  import { tr } from '../../domain/i18n';
  import { allFilled, fillVariables, isPlain } from '../../domain/snippet-variables';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'variables'> = $props();
  let values = $state(untrack(() => ({ ...data.values })));
  const filled = $derived(allFilled(data.names, values));
  /** Sem aspas, o Windows pode interpretar parte do valor. */
  const loose = $derived(data.shell === 'windows' && data.names.some((name) => values[name] && !isPlain(values[name])));
</script>

<Dialog title={data.title} action={data.action} {busy} {error} disabled={!filled} onsubmit={() => onsubmit($state.snapshot(values))} {oncancel}>
  {#each data.names as name, i (name)}
    <label class="field">{name}<input id="variable-{i}" class="mono" bind:value={values[name]} autocomplete="off" spellcheck="false" /></label>
  {/each}
  <div class="field">
    {tr('Comando')}
    <output class="mono" id="filled-command">{fillVariables(data.command, values, data.shell)}</output>
  </div>
  {#if loose}<p class="hint" role="status">{tr('No Windows, o valor entra no comando como foi digitado. Se ele tiver espaços ou símbolos, confira se faltam aspas.')}</p>{/if}
</Dialog>

<style>
  output { display: block; max-height: 160px; padding: 10px 12px; overflow: auto; border-radius: 10px; background: var(--bg); overflow-wrap: anywhere; white-space: pre-wrap; user-select: text; }
</style>
