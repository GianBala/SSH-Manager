<script lang="ts">
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'backup'> = $props();
  const MIN = 8;
  let password = $state('');
  let repeated = $state('');
  const exporting = $derived(data === 'export');
</script>

<Dialog
  title={exporting ? 'Exportar backup' : 'Restaurar backup'}
  action={exporting ? 'Exportar' : 'Restaurar'}
  {busy}
  {error}
  disabled={exporting ? password.length < MIN || password !== repeated : !password}
  onsubmit={() => onsubmit(password)}
  {oncancel}
>
  <p>
    {exporting
      ? 'O arquivo leva hosts, chaves, snippets e túneis, e só abre com esta senha, que não pode ser recuperada. As senhas dos servidores não vão junto.'
      : 'O que falta neste computador será acrescentado. O que já existe fica como está.'}
  </p>
  <label class="field">
    Senha do backup{exporting ? `, com pelo menos ${MIN} caracteres` : ''}
    <input id="backup-password" type="password" bind:value={password} autocomplete="off" />
  </label>
  {#if exporting}
    <label class="field">Repita a senha<input id="backup-repeat" type="password" bind:value={repeated} autocomplete="off" /></label>
  {/if}
</Dialog>
