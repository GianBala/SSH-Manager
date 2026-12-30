<script lang="ts">
  import { tr } from '../domain/i18n';
  import type { AppState } from './app-state.svelte';
  import Icon from './Icon.svelte';
  import StatusDot from './StatusDot.svelte';

  let { app }: { app: AppState } = $props();

  function closeOnMiddleClick(event: MouseEvent, id: number) {
    if (event.button === 1) app.closeTab(id);
  }

  /** Com muitas abas, a atual pode estar fora da parte visível. */
  function reveal(active: boolean) {
    return (element: HTMLElement) => {
      if (active) element.scrollIntoView({ block: 'nearest', inline: 'nearest' });
    };
  }
</script>

<header>
  <nav aria-label={tr('Sessões abertas')}>
    {#each app.tabs as tab (tab.id)}
      {const active = $derived(tab.id === app.activeId)}
      {const more = $derived(tab.sessions.length - 1)}
      <div class={['tab', { active }]} {@attach reveal(active)}>
        <button
          class="name"
          aria-current={active ? 'true' : undefined}
          onclick={() => (app.activeId = tab.id)}
          onauxclick={(event) => closeOnMiddleClick(event, tab.id)}
        >
          <StatusDot phase={tab.focused.phase} /><span>{tab.focused.title}</span>{#if more}+ {more}{/if}
        </button>
        <button class="close" aria-label={tr('Fechar {0}', tab.focused.title)} onclick={() => app.closeTab(tab.id)}>
          <Icon name="close" size={14} />
        </button>
      </div>
    {:else}
      <span class="brand">SSH Manager</span>
    {/each}
  </nav>
  <button class="icon-btn" aria-label={tr('Nova sessão')} title={tr('Nova sessão')} onclick={() => (app.palette = 'new')}><Icon name="plus" /></button>
  <button class="find" aria-label={tr('Abrir a paleta de comandos')} onclick={() => (app.palette = 'all')}><Icon name="find" size={18} /><span>{tr('Buscar')}</span><kbd>Ctrl K</kbd></button>
</header>

<style>
  header { grid-column: 1 / -1; display: flex; align-items: center; gap: 6px; padding: 0 10px 0 14px; background: var(--panel); border-bottom: 1px solid var(--line); }
  nav { flex: 1; display: flex; align-items: center; align-self: stretch; gap: 4px; overflow-x: auto; scrollbar-width: none; }
  .brand { font-weight: 700; letter-spacing: -0.01em; }
  .tab { flex: none; display: flex; align-items: center; height: 34px; border-radius: 9px; color: var(--dim); animation: arrive 0.32s var(--ease); transition: background-color 0.2s, color 0.2s; }
  .tab:hover, .active { color: var(--ink); }
  .active { background: var(--raised); }
  .name { display: flex; align-items: center; gap: 8px; height: 100%; max-width: 260px; padding: 0 6px 0 12px; font-weight: 500; white-space: nowrap; }
  .name span { overflow: hidden; text-overflow: ellipsis; }
  .close { display: grid; place-items: center; width: 26px; height: 26px; margin-right: 4px; border-radius: 7px; opacity: 0.7; }
  .close:hover { background: var(--line); opacity: 1; }
  .find { display: flex; align-items: center; gap: 8px; height: 34px; padding: 0 10px; border: 1px solid var(--line); border-radius: 9px; background: var(--bg); font-size: 14px; white-space: nowrap; color: var(--dim); transition: color 0.15s; }
  .find:hover { color: var(--ink); }
  kbd { padding: 1px 6px; border-radius: 5px; background: var(--raised); font: 600 12px var(--mono); }
  @media (max-width: 900px) {
    .find span { display: none; }
  }
  @keyframes arrive { from { opacity: 0; transform: translateY(14px) scale(0.9); } }
</style>
