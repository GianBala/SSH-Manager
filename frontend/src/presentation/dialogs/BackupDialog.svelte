<script lang="ts">
  import { tr } from '../../domain/i18n';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'backup'> = $props();
  const MIN = 8;
  let password = $state('');
  let repeated = $state('');
  const exporting = $derived(data === 'export');
</script>

<Dialog
  title={exporting ? tr('Exportar backup') : tr('Restaurar backup')}
  action={exporting ? tr('Exportar') : tr('Restaurar')}
  {busy}
  {error}
  disabled={exporting ? password.length < MIN || password !== repeated : !password}
  onsubmit={() => onsubmit(password)}
  {oncancel}
>
  <p>
    {exporting
      ? tr('O arquivo leva hosts, chaves, snippets e túneis, e só abre com esta senha, que não pode ser recuperada. As senhas dos servidores não vão junto.')
      : tr('O que falta neste computador será acrescentado. O que já existe fica como está.')}
  </p>
  <label class="field">
    {tr('Senha do backup{0}', exporting ? tr(', com pelo menos {0} caracteres', MIN) : '')}
    <input id="backup-password" type="password" bind:value={password} autocomplete="off" />
  </label>
  {#if exporting}
    <label class="field">{tr('Repita a senha')}<input id="backup-repeat" type="password" bind:value={repeated} autocomplete="off" /></label>
  {/if}
</Dialog>
