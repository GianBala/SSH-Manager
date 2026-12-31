<script lang="ts">
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'confirm'> = $props();
</script>

<Dialog
  title={data.title}
  action={data.action}
  cancel={data.cancel}
  danger={!data.safe}
  {busy}
  {error}
  onsubmit={() => onsubmit(true)}
  {oncancel}
>
  <p>{data.text}</p>
  {#if data.command}<p class="mono command">{data.command}</p>{/if}
</Dialog>

<style>
  .command { max-height: 160px; padding: 10px 12px; overflow: auto; border-radius: 10px; background: var(--bg); white-space: pre-wrap; }
</style>
