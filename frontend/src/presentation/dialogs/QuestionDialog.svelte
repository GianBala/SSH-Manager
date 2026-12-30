<script lang="ts">
  import { tr } from '../../domain/i18n';
  import { untrack } from 'svelte';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'question'> = $props();
  let values = $state(untrack(() => (data.kind === 'challenge' ? data.prompts.map(() => '') : [''])));
  let repeated = $state('');
  let remember = $state(true);

  const title = $derived.by(() => {
    switch (data.kind) {
      case 'password': return tr('Senha de {0}', data.host);
      case 'passphrase': return tr('Passphrase da chave {0}', data.key);
      case 'challenge': return data.title || tr('{0} pede uma confirmação', data.host);
      case 'masterPassword': return data.create ? tr('Crie uma senha mestra') : tr('Desbloqueie suas senhas');
    }
  });
  const wrong = $derived.by(() => {
    if (!('retry' in data) || !data.retry) return null;
    if (data.kind === 'password') return tr('O servidor recusou a senha. Tente de novo.');
    if (data.kind === 'passphrase') return tr('Passphrase incorreta. Tente de novo.');
    return tr('Senha mestra incorreta. Tente de novo.');
  });
  const creating = $derived(data.kind === 'masterPassword' && data.create);
  const disabled = $derived(
    data.kind !== 'challenge' && !values[0] ? true : creating && values[0] !== repeated,
  );
  const canRemember = $derived(data.kind === 'password' || data.kind === 'passphrase');
</script>

<Dialog
  {title}
  action={creating ? tr('Criar') : data.kind === 'masterPassword' ? tr('Desbloquear') : tr('Continuar')}
  cancel={data.kind === 'masterPassword' ? tr('Agora não') : tr('Cancelar')}
  {busy}
  {disabled}
  error={error ?? wrong}
  onsubmit={() => onsubmit({ values: $state.snapshot(values), remember: canRemember && remember })}
  {oncancel}
>
  {#if data.kind === 'challenge'}
    {#if data.instructions}<p>{data.instructions}</p>{/if}
    {#each data.prompts as prompt, i}
      <label class="field">
        {prompt.text}
        <input type={prompt.visible ? 'text' : 'password'} bind:value={values[i]} autocomplete="off" spellcheck="false" />
      </label>
    {/each}
  {:else}
    {#if data.kind === 'masterPassword'}
      <p>
        {data.create
          ? tr('Este computador não tem um cofre de senhas ativo. Suas senhas ficarão em um arquivo cifrado com esta senha mestra, que não pode ser recuperada.')
          : tr('A senha mestra abre o arquivo cifrado em que suas senhas estão guardadas.')}
      </p>
    {/if}
    <label class="field">
      {data.kind === 'passphrase' ? tr('Passphrase') : data.kind === 'masterPassword' ? tr('Senha mestra') : tr('Senha')}
      <input id="answer" type="password" bind:value={values[0]} autocomplete="off" />
    </label>
    {#if creating}
      <label class="field">{tr('Repita a senha mestra')}<input id="answer-repeat" type="password" bind:value={repeated} autocomplete="off" /></label>
    {/if}
    {#if canRemember}
      <label class="check"><input id="remember" type="checkbox" bind:checked={remember} /> {tr('Guardar no cofre depois que for aceita')}</label>
    {/if}
  {/if}
</Dialog>
