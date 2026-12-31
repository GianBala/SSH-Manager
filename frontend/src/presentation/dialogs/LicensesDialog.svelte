<script lang="ts">
  import { tr } from '../../domain/i18n';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, onsubmit, oncancel }: DialogProps<'licenses'> = $props();
  /** Os textos somam centenas de kB: cada um só entra na página quando é aberto. */
  let opened = $state<Record<string, boolean>>({});
</script>

{#snippet entry(name: string, license: string, link: string | null, texts: string[])}
  <details ontoggle={(event) => (opened[name] = event.currentTarget.open)}>
    <summary><b>{name}</b> <small>{license}</small></summary>
    {#if opened[name]}
      <div class="mono">
        {#if link}<p class="mono">{link}</p>{/if}
        {#each texts as text}<pre>{text}</pre>{:else}<p class="mono">{tr('O componente informa só o nome da licença')}</p>{/each}
      </div>
    {/if}
  </details>
{/snippet}

<Dialog title={tr('Licenças')} action={tr('Fechar')} cancel={null} wide onsubmit={() => onsubmit(true)} {oncancel}>
  <p>{tr('A licença do SSH Manager e as dos componentes que ele inclui')}</p>
  <div class="list">
    {#await data then { own, components }}
      {@render entry('SSH Manager', tr('Todos os direitos reservados'), null, [own])}
      {#each components as { name, license, link, texts } (name)}{@render entry(name, license, link, texts)}{/each}
    {:catch}{tr('Não foi possível abrir as licenças')}{/await}
  </div>
</Dialog>

<style>
  .list { height: min(420px, 50dvh); overflow: auto; border: 1px solid var(--line); border-radius: 10px; }
  details + details { border-top: 1px solid var(--line); }
  summary { padding: 9px 14px; font-size: 14px; overflow-wrap: anywhere; cursor: pointer; }
  small { color: var(--dim); }
  div.mono { padding: 10px 14px; background: var(--bg); }
  pre { margin-top: 12px; font: inherit; white-space: pre-wrap; }
  pre + pre { padding-top: 12px; border-top: 1px solid var(--line); }
</style>
