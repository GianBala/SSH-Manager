<script lang="ts">
  import { tr } from '../../domain/i18n';
  import { untrack } from 'svelte';
  import { modeDigits } from '../../domain/files';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'permissions'> = $props();
  let mode = $state(untrack(() => data.mode));
  let inside = $state(false);
  let digits = $state(untrack(() => modeDigits(data.mode)));
  const valid = $derived(/^[0-7]{3,4}$/.test(digits));

  const who = [{ name: tr('Dono'), shift: 6 }, { name: tr('Grupo'), shift: 3 }, { name: tr('Outros'), shift: 0 }];
  const what = [{ name: tr('Ler'), bit: 4 }, { name: tr('Gravar'), bit: 2 }, { name: tr('Executar|permissão'), bit: 1 }];

  function flip(bit: number) {
    mode ^= bit;
    digits = modeDigits(mode);
  }
</script>

<Dialog title={data.title} action={tr('Aplicar')} {busy} {error} disabled={!valid} onsubmit={() => onsubmit({ mode, inside })} {oncancel}>
  <div class="grid">
    <span></span>
    {#each what as { name }}<span class="head">{name}</span>{/each}
    {#each who as person}
      <b>{person.name}</b>
      {#each what as action}
        {const bit = $derived(action.bit << person.shift)}
        <input type="checkbox" checked={(mode & bit) !== 0} onchange={() => flip(bit)} aria-label="{person.name}: {action.name.toLowerCase()}" />
      {/each}
    {/each}
  </div>
  <label class="code">
    {tr('Código')}
    <input
      id="mode"
      class="mono"
      maxlength="4"
      autocomplete="off"
      bind:value={digits}
      oninput={() => valid && (mode = Number.parseInt(digits, 8))}
    />
  </label>
  {#if data.folder}
    <label class="check">
      <input type="checkbox" bind:checked={inside} />
      <span>{tr('Aplicar também ao que está dentro')}<br /><small>{tr('Arquivos só mantêm “executar” se já o tinham.')}</small></span>
    </label>
  {/if}
</Dialog>

<style>
  .grid { display: grid; grid-template-columns: 1fr repeat(3, 72px); align-items: center; justify-items: center; gap: 12px; margin: 14px 0; }
  .grid b { justify-self: start; font-weight: 600; }
  .head { font-size: 14px; color: var(--dim); }
  .code { display: flex; align-items: center; gap: 12px; margin-bottom: 14px; color: var(--dim); }
  .code input { width: 90px; font-size: 16px; color: var(--ink); }
  small { font-size: 14px; color: var(--dim); }
</style>
