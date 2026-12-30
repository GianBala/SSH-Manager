<script lang="ts">
  import type { OnConflict } from '../../domain/files';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'conflict'> = $props();
  const SHOWN = 5;
  let choice = $state<OnConflict>('keepBoth');
  const one = $derived(data.names.length === 1);
  const options: { value: OnConflict; name: string; detail: string }[] = $derived([
    { value: 'keepBoth', name: one ? 'Manter os dois' : 'Manter todos', detail: 'O que chega ganha um número no nome' },
    { value: 'replace', name: 'Substituir', detail: 'Pastas são mescladas, trocando os arquivos de mesmo nome' },
    ...(data.total > data.names.length
      ? [{ value: 'skip' as const, name: 'Pular', detail: 'Copia só o que ainda não existe no destino' }]
      : []),
  ]);
</script>

<Dialog
  title={one ? `${data.names[0]} já existe no destino` : `${data.names.length} itens já existem no destino`}
  action="Continuar"
  {busy}
  {error}
  onsubmit={() => onsubmit(choice)}
  {oncancel}
>
  {#if !one}
    <p class="hint">{data.names.slice(0, SHOWN).join(', ')}{data.names.length > SHOWN ? ` e mais ${data.names.length - SHOWN}` : ''}</p>
  {/if}
  <div class="options" role="radiogroup" aria-label="O que fazer">
    {#each options as { value, name, detail }}
      <label class={{ chosen: choice === value }}>
        <input type="radio" name="conflict" {value} bind:group={choice} />
        <span><b>{name}</b><small>{detail}</small></span>
      </label>
    {/each}
  </div>
</Dialog>

<style>
  .options { display: grid; gap: 8px; margin-top: 12px; }
  label { display: flex; align-items: center; gap: 12px; padding: 10px 14px; border: 1px solid var(--line); border-radius: 12px; cursor: pointer; transition: border-color 0.15s, background-color 0.15s; }
  .chosen { border-color: var(--focus); background: var(--raised); }
  input[type='radio'] { flex: none; width: 18px; min-height: 18px; margin: 0; padding: 0; accent-color: var(--focus); }
  b, small { display: block; }
  small { font-size: 14px; color: var(--dim); }
</style>
