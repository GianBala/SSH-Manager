<script lang="ts">
  import { tr } from '../../domain/i18n';
  import type { Snippet } from 'svelte';

  let {
    title,
    action,
    onsubmit,
    oncancel,
    cancel = tr('Cancelar'),
    danger = false,
    wide = false,
    busy = false,
    disabled = false,
    error = null,
    children,
  }: {
    title: string;
    /** Texto do botão que conclui. */
    action: string;
    onsubmit: () => void;
    oncancel: () => void;
    /** `null` em uma janela que só informa. */
    cancel?: string | null;
    /** A ação é perigosa: o destaque e o Enter ficam com o cancelar. */
    danger?: boolean;
    /** Para textos com linhas de 80 letras. */
    wide?: boolean;
    busy?: boolean;
    disabled?: boolean;
    error?: string | null;
    children: Snippet;
  } = $props();

  let element: HTMLDialogElement;
  $effect(() => {
    const before = document.activeElement;
    element.showModal();
    // Um Enter distraído não pode confirmar algo perigoso.
    if (danger) element.querySelector<HTMLButtonElement>('.primary')?.focus();
    else {
      const field = element.querySelector<HTMLInputElement>('input:not([type=checkbox], [type=radio]), select');
      field?.focus();
      field?.select?.();
    }
    // Fechada, o teclado volta para onde estava.
    return () => before instanceof HTMLElement && before.isConnected && before.focus();
  });

  function submit(event: SubmitEvent) {
    event.preventDefault();
    if (danger) oncancel();
    else if (!busy && !disabled) onsubmit();
  }
</script>

<dialog
  bind:this={element}
  class={{ wide }}
  aria-labelledby="dialog-title"
  oncancel={(event) => {
    event.preventDefault();
    if (!busy) oncancel();
  }}
>
  <!-- Cada janela confere os campos dela: no WebKitGTK, uma data apagada continua barrando o envio. -->
  <form onsubmit={submit} novalidate>
    <h2 id="dialog-title">{title}</h2>
    {@render children()}
    {#if error}<p class="error" role="alert">{error}</p>{/if}
    <div class="actions">
      {#if danger}
        <button type="button" class="btn danger" onclick={onsubmit} disabled={busy || disabled}>{action}</button>
        <button class="btn primary" disabled={busy}>{cancel}</button>
      {:else}
        {#if cancel}<button type="button" class="btn" onclick={oncancel} disabled={busy}>{cancel}</button>{/if}
        <button class="btn primary" disabled={busy || disabled}>{action}</button>
      {/if}
    </div>
  </form>
</dialog>

<style>
  dialog { width: min(480px, 100vw - 32px); max-height: 88dvh; overflow: auto; padding: 22px; border: 1px solid var(--line); border-radius: 18px; background: var(--panel); color: var(--ink); box-shadow: 0 30px 80px #0008; animation: pop 0.28s var(--ease); }
  .wide { width: min(730px, 100vw - 32px); }
  dialog::backdrop { background: #000000b0; animation: fade 0.2s; }
  h2 { margin-bottom: 8px; font-size: 21px; line-height: 1.2; }
  .actions { display: flex; flex-wrap: wrap; justify-content: flex-end; gap: 8px; margin-top: 18px; }
  .error { margin: 4px 0 0; color: var(--bad); }
</style>
