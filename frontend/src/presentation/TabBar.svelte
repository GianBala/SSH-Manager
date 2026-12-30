<script lang="ts">
  import type { AppState } from './app-state.svelte';
  import Icon from './Icon.svelte';
  import StatusDot from './StatusDot.svelte';

  let { app }: { app: AppState } = $props();

  function closeOnMiddleClick(event: MouseEvent, id: number) {
    if (event.button === 1) app.closeSession(id);
  }
</script>

<header>
  <nav aria-label="Sessões abertas">
    {#each app.sessions as session (session.id)}
      {const active = $derived(session.id === app.activeId)}
      <div class={['tab', { active }]}>
        <button
          class="name"
          aria-current={active ? 'true' : undefined}
          onclick={() => (app.activeId = session.id)}
          onauxclick={(event) => closeOnMiddleClick(event, session.id)}
        >
          <StatusDot phase={session.phase} />{session.title}
        </button>
        <button class="close" aria-label="Fechar {session.title}" onclick={() => app.closeSession(session.id)}>
          <Icon name="close" size={14} />
        </button>
      </div>
    {:else}
      <span class="brand">SSH Manager</span>
    {/each}
  </nav>
  {#if app.sessions.length}
    <button class="icon-btn" aria-label="Nova sessão" title="Nova sessão" onclick={() => app.go('hosts')}><Icon name="plus" /></button>
  {/if}
</header>

<style>
  header { grid-column: 1 / -1; display: flex; align-items: center; gap: 6px; padding: 0 8px 0 14px; background: var(--panel); border-bottom: 1px solid var(--line); }
  nav { flex: 1; display: flex; align-items: center; align-self: stretch; gap: 4px; overflow-x: auto; scrollbar-width: none; }
  .brand { font-weight: 700; letter-spacing: -0.01em; }
  .tab { flex: none; display: flex; align-items: center; height: 34px; border-radius: 9px; color: var(--dim); animation: arrive 0.32s var(--ease); transition: background-color 0.2s, color 0.2s; }
  .tab:hover, .active { color: var(--ink); }
  .active { background: var(--raised); }
  .name { display: flex; align-items: center; gap: 8px; height: 100%; max-width: 260px; padding: 0 6px 0 12px; overflow: hidden; font-weight: 500; text-overflow: ellipsis; white-space: nowrap; }
  .close { display: grid; place-items: center; width: 26px; height: 26px; margin-right: 4px; border-radius: 7px; opacity: 0.7; }
  .close:hover { background: var(--line); opacity: 1; }
  @keyframes arrive { from { opacity: 0; transform: translateY(14px) scale(0.9); } }
</style>
