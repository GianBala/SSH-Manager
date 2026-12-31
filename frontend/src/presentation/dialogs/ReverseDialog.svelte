<script lang="ts">
  import { tr } from '../../domain/i18n';
  import { localAddress, sensitiveService, serverAddress } from '../../domain/tunnel';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'reverse'> = $props();
  const service = $derived(sensitiveService(data.details.localPort));
</script>

<Dialog title={tr('Deixar o servidor alcançar este computador?')} action={tr('Entendi, ligar')} danger {busy} {error} onsubmit={() => onsubmit(true)} {oncancel}>
  <p>{tr('Enquanto o túnel estiver ligado, quem abrir {0} em {1} chega a {2} neste computador.', serverAddress(data.details), data.host, localAddress(data.details))}</p>
  <p>{tr('Vale para qualquer pessoa ou programa daquele servidor, sem passar pelo firewall daqui. Muitos serviços não pedem senha a quem chega por localhost: confira o seu antes.')}</p>
  {#if service}
    <p class="alert" id="sensitive-port" role="alert"><b>{tr('A porta {0} costuma ser de {1}.', data.details.localPort, service)}</b> {tr('Quem chegar a ela pode controlar este computador ou ler e apagar dados. Só continue se você confia em todos que usam o servidor.')}</p>
  {/if}
  <p class="hint">{tr('A internet e os outros aparelhos da rede do servidor não devem alcançar a porta. O app confere isso ao ligar.')}</p>
</Dialog>

<style>
  .alert { padding: 10px 12px; border: 1px solid var(--bad); border-radius: 10px; }
</style>
