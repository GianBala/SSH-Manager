<script lang="ts">
  import { untrack } from 'svelte';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'name'> = $props();
  let name = $state(untrack(() => data.value));
</script>

<Dialog title={data.title} action={data.action} {busy} {error} disabled={!name.trim()} onsubmit={() => onsubmit(name)} {oncancel}>
  <label class="field">{data.label}<input bind:value={name} autocomplete="off" spellcheck="false" /></label>
</Dialog>
