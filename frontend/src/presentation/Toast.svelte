<script lang="ts">
  import type { AppState } from './app-state.svelte';

  let { app }: { app: AppState } = $props();
  const toast = $derived(app.toast);

  $effect(() => {
    if (!toast) return;
    // Mensagens longas e as que têm uma ação ficam mais tempo.
    const time = toast.action ? 7000 : Math.max(3200, toast.message.length * 70);
    const timer = setTimeout(() => (app.toast = null), time);
    return () => clearTimeout(timer);
  });

  function act() {
    const action = toast?.action;
    app.toast = null;
    if (action) void app.report(action.run);
  }
</script>

<div class="area" role="status">
  {#key toast?.id}
    {#if toast}
      <div class="toast">
        <span>{toast.message}</span>
        {#if toast.action}<button onclick={act}>{toast.action.label}</button>{/if}
      </div>
    {/if}
  {/key}
</div>

<style>
  .area { position: fixed; inset: auto 0 20px; z-index: 9; display: grid; justify-items: center; pointer-events: none; }
  span { min-width: 0; overflow-wrap: anywhere; }
  button { flex: none; }
  .toast { display: flex; align-items: center; gap: 14px; max-width: min(640px, 100% - 32px); padding: 10px 16px; border-radius: 12px; background: var(--ink); color: var(--bg); font-weight: 500; box-shadow: 0 12px 32px #0005; pointer-events: auto; animation: rise 0.32s var(--ease); }
  button { font-weight: 700; text-decoration: underline; text-underline-offset: 3px; white-space: nowrap; }
</style>
