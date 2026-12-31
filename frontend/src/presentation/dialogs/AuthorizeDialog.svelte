<script lang="ts">
  import { asFailure, describe } from '../../domain/failure';
  import { tr } from '../../domain/i18n';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'authorize'> = $props();
  let text = $state('');
  let problem = $state<string | null>(null);

  async function pick() {
    try {
      text = (await data.pick()) ?? text;
      problem = null;
    } catch (failure) {
      problem = describe(asFailure(failure));
    }
  }
</script>

<Dialog
  title={tr('Autorizar uma chave')}
  action={tr('Autorizar')}
  {busy}
  error={problem ?? error}
  disabled={!text.trim()}
  onsubmit={() => onsubmit(text)}
  {oncancel}
>
  <p>{data.note}</p>
  <label class="field">
    {tr('Chave pública do outro aparelho')}
    <textarea id="public-key" class="mono" rows="4" bind:value={text} placeholder="ssh-ed25519 AAAA…" autocomplete="off" spellcheck="false"></textarea>
  </label>
  <button type="button" class="btn" id="pick-public-key" onclick={pick}>{tr('Escolher arquivo .pub')}</button>
</Dialog>
