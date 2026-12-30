<script lang="ts">
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'confirm'> = $props();
</script>

<Dialog title={data.title} action={data.action} danger {busy} {error} onsubmit={() => onsubmit(true)} {oncancel}>
  <p>{data.text}</p>
</Dialog>
