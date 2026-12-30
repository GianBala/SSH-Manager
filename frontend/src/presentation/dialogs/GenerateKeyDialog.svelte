<script lang="ts">
  import type { KeyKind } from '../../domain/key';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { busy, error, onsubmit, oncancel }: DialogProps<'generateKey'> = $props();
  let name = $state('nova_chave');
  let kind = $state<KeyKind>('ed25519');
  let passphrase = $state('');
  let repeated = $state('');
  const mismatch = $derived(passphrase !== repeated);
</script>

<Dialog
  title="Gerar chave SSH"
  action={busy ? 'Gerando…' : 'Gerar'}
  {busy}
  {error}
  disabled={!name.trim() || mismatch}
  onsubmit={() => onsubmit({ name: name.trim(), kind, passphrase })}
  {oncancel}
>
  <label class="field">Nome do arquivo<input id="key-name" bind:value={name} autocomplete="off" spellcheck="false" /></label>
  <label class="field">
    Tipo
    <select id="key-kind" bind:value={kind}>
      <option value="ed25519">Ed25519 (indicada)</option>
      <option value="rsa">RSA 4096 (servidores antigos)</option>
    </select>
  </label>
  <label class="field">Passphrase, opcional<input id="key-passphrase" type="password" bind:value={passphrase} autocomplete="off" /></label>
  {#if passphrase}
    <label class="field">Repita a passphrase<input id="key-repeat" type="password" bind:value={repeated} autocomplete="off" /></label>
  {/if}
  <p class="hint">
    {passphrase && repeated && mismatch
      ? 'As passphrases estão diferentes.'
      : 'A passphrase protege a chave se alguém copiar o arquivo. Ela não pode ser recuperada.'}
  </p>
</Dialog>
