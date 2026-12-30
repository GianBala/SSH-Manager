<script lang="ts">
  import type { AppState, View } from './app-state.svelte';
  import Icon from './Icon.svelte';
  import type { IconName } from './icons';

  let { app }: { app: AppState } = $props();
  const sections: { view: View; icon: IconName; name: string }[] = [
    { view: 'hosts', icon: 'host', name: 'Hosts' },
    { view: 'keys', icon: 'key', name: 'Chaves' },
  ];
  const at = $derived(sections.findIndex((s) => s.view === app.view));
</script>

<nav aria-label="Seções">
  <div class={['marker', { hidden: app.active }]} style:transform="translateY({at * 44}px)"></div>
  {#each sections as { view, icon, name }}
    {const current = $derived(!app.active && app.view === view)}
    <button class={{ current }} aria-current={current ? 'page' : undefined} title={name} onclick={() => app.go(view)}>
      <Icon name={icon} /><span>{name}</span>
    </button>
  {/each}
</nav>

<style>
  nav { position: relative; display: flex; flex-direction: column; gap: 2px; padding: 12px 10px; background: var(--panel); border-right: 1px solid var(--line); }
  button { position: relative; display: flex; align-items: center; gap: 12px; height: 42px; padding: 0 12px; border-radius: 10px; color: var(--dim); font-weight: 500; transition: color 0.2s; }
  button:hover, .current { color: var(--ink); }
  .marker { position: absolute; top: 12px; left: 10px; right: 10px; height: 42px; border-radius: 10px; background: var(--raised); transition: transform 0.34s var(--ease), opacity 0.2s; }
  .hidden { opacity: 0; }
  @media (max-width: 900px) {
    button { justify-content: center; padding: 0; }
    span { position: absolute; opacity: 0; pointer-events: none; }
  }
</style>
