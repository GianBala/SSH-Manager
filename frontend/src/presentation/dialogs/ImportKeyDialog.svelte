<script lang="ts">
  import { tr } from '../../domain/i18n';
  import { untrack } from 'svelte';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, failure, error, onsubmit, oncancel }: DialogProps<'importKey'> = $props();
  let name = $state(untrack(() => data.name));
  let passphrase = $state('');
  let locked = $state(false);
  $effect(() => {
    if (failure?.code === 'passphraseRequired') locked = true;
  });
</script>

<Dialog
  title={tr('Importar chave')}
  action={tr('Importar')}
  {busy}
  {error}
  disabled={!name.trim()}
  onsubmit={() => onsubmit({ name: name.trim(), passphrase })}
  {oncancel}
>
  <p>{tr('Uma cópia vai para ~/.ssh. O arquivo original continua onde está.')}</p>
  <label class="field">{tr('Nome da chave')}<input id="key-name" bind:value={name} autocomplete="off" spellcheck="false" /></label>
  {#if locked}
    <label class="field">{tr('Passphrase da chave')}<input id="key-passphrase" type="password" bind:value={passphrase} autocomplete="off" /></label>
  {/if}
</Dialog>
