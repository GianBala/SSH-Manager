<script lang="ts">
  import { tr } from '../domain/i18n';
  import { untrack } from 'svelte';
  import type { AppState, PaletteMode } from './app-state.svelte';
  import Icon from './Icon.svelte';
  import { filterItems, type PaletteItem, paletteItems } from './palette-items';
  import { shortcut } from './shortcuts';

  let { app, mode }: { app: AppState; mode: PaletteMode } = $props();
  const placeholder = { all: tr('Buscar host, sessão ou ação'), new: tr('Conectar a…'), split: tr('Dividir a tela com…') };

  let query = $state('');
  let at = $state(0);
  const items = $derived(filterItems(paletteItems(app, mode), query));
  const sessionBehind = $derived(mode === 'all' && app.active?.focused.phase === 'open' ? app.active.focused : null);

  let list: HTMLElement;
  $effect(() => {
    void at;
    list.querySelector('[aria-selected="true"]')?.scrollIntoView({ block: 'nearest' });
  });

  function run(item: PaletteItem) {
    app.palette = null;
    item.run();
  }

  function key(event: KeyboardEvent) {
    const step = { ArrowDown: 1, ArrowUp: -1 }[event.key];
    const chosen = items[at];
    if (step && items.length) at = (at + step + items.length) % items.length;
    else if (event.key === 'Enter' && chosen) run(chosen);
    else if (shortcut(event) === 'palette') {
      // O shell também usa Ctrl+K, então a segunda vez vai para ele.
      sessionBehind?.send('\x0b');
      app.palette = null;
    } else return;
    event.preventDefault();
    event.stopPropagation();
  }

  function show(dialog: HTMLDialogElement) {
    dialog.showModal();
    untrack(() => dialog.querySelector('input')?.focus());
  }
</script>

<dialog
  {@attach show}
  aria-label={tr('Paleta de comandos')}
  oncancel={(event) => {
    event.preventDefault();
    app.palette = null;
  }}
  onclick={(event) => event.target === event.currentTarget && (app.palette = null)}
>
  <input
    id="palette"
    role="combobox"
    aria-expanded="true"
    aria-controls="palette-list"
    aria-activedescendant={items.length ? `palette-${at}` : undefined}
    aria-label={placeholder[mode]}
    placeholder={placeholder[mode]}
    autocomplete="off"
    spellcheck="false"
    bind:value={query}
    oninput={() => (at = 0)}
    onkeydown={key}
  />
  <div id="palette-list" role="listbox" aria-label={tr('Resultados')} bind:this={list}>
    {#each items as item, i}
      <button id="palette-{i}" role="option" aria-selected={i === at} tabindex="-1" onmousemove={() => (at = i)} onclick={() => run(item)}>
        <Icon name={item.icon} /><span>{item.name}</span><small>{item.detail}</small>
      </button>
    {:else}
      <p>{tr('Nada encontrado para “{0}”.', query.trim())}</p>
    {/each}
  </div>
  {#if sessionBehind}<footer>{tr('Ctrl+K de novo envia Ctrl+K ao terminal')}</footer>{/if}
</dialog>

<style>
  dialog { width: min(600px, 100vw - 32px); margin-top: 12dvh; padding: 0; overflow: hidden; border: 1px solid var(--line); border-radius: 18px; background: var(--panel); color: var(--ink); box-shadow: 0 30px 80px #0008; animation: pop 0.2s var(--ease); }
  dialog::backdrop { background: #00000080; animation: fade 0.15s; }
  input { padding: 16px 20px; border: 0; border-bottom: 1px solid var(--line); border-radius: 0; outline: 0; background: none; font-size: 18px; }
  #palette-list { max-height: min(380px, 54dvh); padding: 8px; overflow: auto; }
  button { display: flex; align-items: center; gap: 12px; width: 100%; padding: 9px 12px; border-radius: 10px; }
  button[aria-selected='true'] { background: var(--raised); }
  button :global(svg) { color: var(--dim); }
  button[aria-selected='true'] :global(svg) { color: var(--focus); }
  span { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  small { flex: 0 1 auto; margin-left: auto; overflow: hidden; font-size: 14px; color: var(--dim); text-overflow: ellipsis; white-space: nowrap; }
  p { padding: 14px 12px; color: var(--dim); }
  footer { padding: 8px 20px; border-top: 1px solid var(--line); font-size: 13px; color: var(--dim); }
</style>
