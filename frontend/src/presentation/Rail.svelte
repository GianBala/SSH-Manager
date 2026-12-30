<script lang="ts">
  import { tr } from '../domain/i18n';
  import type { AppState } from './app-state.svelte';
  import Icon from './Icon.svelte';
  import { sections } from './sections';

  let { app }: { app: AppState } = $props();
  const at = $derived(sections.findIndex((s) => s.view === app.view));
  const live = $derived(app.liveCount);
</script>

<nav aria-label={tr('Seções')}>
  <div class={['marker', { hidden: app.active }]} style:transform="translateY({at * 44}px)"></div>
  {#each sections as { view, icon, name }}
    {const current = $derived(!app.active && app.view === view)}
    <button class={{ current }} aria-current={current ? 'page' : undefined} title={tr(name)} onclick={() => app.go(view)}>
      <Icon name={icon} /><span>{tr(name)}</span>
      {#if view === 'live' && live}<b class="badge" aria-label={tr('{0} ativas', live)}>{live}</b>{/if}
    </button>
  {/each}
</nav>

<style>
  nav { position: relative; display: flex; flex-direction: column; gap: 2px; padding: 12px 10px; background: var(--panel); border-right: 1px solid var(--line); }
  button { position: relative; display: flex; align-items: center; gap: 12px; height: 42px; padding: 0 12px; border-radius: 10px; color: var(--dim); font-weight: 500; white-space: nowrap; transition: color 0.2s; }
  button:hover, .current { color: var(--ink); }
  .marker { position: absolute; top: 12px; left: 10px; right: 10px; height: 42px; border-radius: 10px; background: var(--raised); transition: transform 0.34s var(--ease), opacity 0.2s; }
  .hidden { opacity: 0; }
  .badge { min-width: 22px; margin-left: auto; padding: 0 6px; border-radius: 11px; background: var(--accent); color: var(--on-accent); font-size: 13px; text-align: center; }
  @media (max-width: 900px) {
    button { justify-content: center; padding: 0; }
    span { position: absolute; opacity: 0; pointer-events: none; }
    .badge { position: absolute; top: 0; right: -2px; }
  }
</style>
