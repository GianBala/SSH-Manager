<script lang="ts">
  import { tr } from '../../domain/i18n';
  import { untrack } from 'svelte';
  import { login } from '../../domain/host';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'importHosts'> = $props();
  let chosen = $state(untrack(() => data.filter((c) => !c.alreadySaved && !c.needsProxy).map((c) => c.alias)));
</script>

<Dialog title={tr('Importar de ~/.ssh')} action={tr('Importar')} {busy} {error} disabled={!chosen.length} onsubmit={() => onsubmit(chosen)} {oncancel}>
  {#if data.length}
    <p>{tr('Escolha os hosts do arquivo config que quer trazer. O arquivo não é alterado, e as chaves da pasta já aparecem em Chaves.')}</p>
    <ul>
      {#each data as candidate}
        <li>
          <label>
            <input type="checkbox" value={candidate.alias} bind:group={chosen} disabled={candidate.alreadySaved} />
            <span>
              <b>{candidate.alias}</b>
              <small>{login(candidate.details)}</small>
              <small>
                {#if candidate.alreadySaved}{tr('Já cadastrado')}
                {:else if candidate.details.auth.kind === 'key'}{tr('Entra com a chave {0}', candidate.details.auth.name)}
                {:else if candidate.keyNotFound}{tr('A chave indicada não está em ~/.ssh; vai pedir senha')}
                {:else}{tr('Vai pedir senha')}{/if}
              </small>
              {#if candidate.needsProxy}<small>{tr('Usa um servidor intermediário, que o aplicativo não oferece')}</small>{/if}
            </span>
          </label>
        </li>
      {/each}
    </ul>
  {:else}
    <p>{tr('Não há hosts no arquivo config de ~/.ssh. As chaves da pasta já aparecem em Chaves.')}</p>
  {/if}
</Dialog>

<style>
  ul { max-height: 46dvh; overflow: auto; border: 1px solid var(--line); border-radius: 12px; }
  li + li { border-top: 1px solid var(--line); }
  label { display: flex; gap: 12px; padding: 10px 14px; cursor: pointer; }
  label:has(:disabled) { opacity: 0.6; cursor: default; }
  small { display: block; overflow-wrap: anywhere; font-size: 14px; color: var(--dim); }
</style>
