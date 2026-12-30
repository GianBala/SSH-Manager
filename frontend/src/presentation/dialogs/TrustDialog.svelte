<script lang="ts">
  import FingerprintArt from '../FingerprintArt.svelte';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'trust'> = $props();
  const failure = $derived(data.failure);
  const presented = $derived(failure.presented.fingerprint);
</script>

{#if failure.code === 'unknownServer'}
  <Dialog title="Primeira conexão com este servidor" action="Confiar e conectar" {busy} {error} onsubmit={() => onsubmit(true)} {oncancel}>
    <div class="one">
      <FingerprintArt fingerprint={presented} draw />
      <div>
        <p>Confira se a impressão digital de <b>{data.host}</b> é a que você espera.</p>
        <p class="mono">{presented}</p>
      </div>
    </div>
  </Dialog>
{:else}
  <Dialog title="A identidade deste servidor mudou" action="Confiar na nova" cancel="Não conectar" danger {busy} {error} onsubmit={() => onsubmit(true)} {oncancel}>
    <p>
      A conexão com <b>{data.host}</b> foi bloqueada. Pode ser uma reinstalação do servidor ou alguém interceptando a
      conexão. Só confie se você souber o motivo da mudança.
    </p>
    <div class="two">
      <figure>
        <FingerprintArt fingerprint={failure.recorded[0]?.fingerprint ?? ''} />
        <figcaption>Conhecida</figcaption>
      </figure>
      <figure>
        <FingerprintArt fingerprint={presented} />
        <figcaption>Recebida agora</figcaption>
      </figure>
    </div>
    <p class="mono">{presented}</p>
  </Dialog>
{/if}

<style>
  .one { display: grid; grid-template-columns: 130px 1fr; gap: 16px; align-items: center; }
  .two { display: grid; grid-template-columns: 1fr 1fr; gap: 14px; margin: 14px 0; }
  figure { margin: 0; }
  figcaption { margin-top: 6px; font-size: 14px; }
</style>
