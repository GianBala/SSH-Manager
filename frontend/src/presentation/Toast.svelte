<script lang="ts">
  import type { AppState } from './app-state.svelte';

  let { app }: { app: AppState } = $props();
  const toast = $derived(app.toast);

  $effect(() => {
    if (!toast) return;
    // Mensagens longas e as que podem ser desfeitas ficam mais tempo.
    const time = toast.undo ? 7000 : Math.max(3200, toast.message.length * 70);
    const timer = setTimeout(() => (app.toast = null), time);
    return () => clearTimeout(timer);
  });

  function undo() {
    const action = toast?.undo;
    app.toast = null;
    if (action) void app.report(action);
  }
</script>

<div class="area" role="status">
  {#key toast?.id}
    {#if toast}
      <div class="toast">
        <span>{toast.message}</span>
        {#if toast.undo}<button onclick={undo}>Desfazer</button>{/if}
      </div>
    {/if}
  {/key}
</div>

<style>
  .area { position: fixed; inset: auto 0 20px; z-index: 9; display: grid; justify-items: center; pointer-events: none; }
  .toast { display: flex; align-items: center; gap: 14px; max-width: min(640px, 100% - 32px); padding: 10px 16px; border-radius: 12px; background: var(--ink); color: var(--bg); font-weight: 500; box-shadow: 0 12px 32px #0005; pointer-events: auto; animation: rise 0.32s var(--ease); }
  button { font-weight: 700; text-decoration: underline; text-underline-offset: 3px; white-space: nowrap; }
</style>
