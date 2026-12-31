<script lang="ts">
  import { tr } from '../domain/i18n';
  import type { FileWork } from './file-work.svelte';
  import type { FolderPane } from './folder-pane.svelte';
  import Icon from './Icon.svelte';
  import type { Session } from './session.svelte';

  let { work, session, pane }: { work: FileWork; session: Session; pane: FolderPane } = $props();
  const folders = $derived(work.favorites(session, pane) ?? []);
  const marked = $derived(folders.includes(pane.path));
  let open = $state(false);
  let root: HTMLElement;
  let button = $state<HTMLButtonElement>();

  function go(folder: string) {
    open = false;
    void pane.go(folder);
  }

  function key(event: KeyboardEvent) {
    if (event.key !== 'Escape' || !open) return;
    event.stopPropagation();
    open = false;
    button?.focus();
  }

  $effect(() => {
    if (!folders.length) open = false;
  });
  $effect(() => {
    if (!open) return;
    // Os botões não recebem o foco ao serem clicados no WebKit, então a perda dele não basta.
    const away = (event: PointerEvent) => {
      if (!root.contains(event.target as Node)) open = false;
    };
    window.addEventListener('pointerdown', away, true);
    return () => window.removeEventListener('pointerdown', away, true);
  });
</script>

<!-- svelte-ignore a11y_no_static_element_interactions -->
<div
  class="favorites"
  bind:this={root}
  onkeydown={key}
  onfocusout={(event) => event.relatedTarget && !root.contains(event.relatedTarget as Node) && (open = false)}
>
  <button
    class={['icon-btn', { marked }]}
    aria-label={marked ? tr('Tirar das favoritas') : tr('Marcar como favorita')}
    title={marked ? tr('Tirar das favoritas') : tr('Marcar como favorita')}
    aria-pressed={marked}
    disabled={!pane.loaded}
    onclick={() => void work.setFavorite(session, pane.path, !marked)}
  ><Icon name="star" size={18} /></button>
  {#if folders.length}
    <button bind:this={button} class={['icon-btn', 'more', { open }]} aria-label={tr('Pastas favoritas')} title={tr('Pastas favoritas')} aria-expanded={open} onclick={() => (open = !open)}><Icon name="open" size={16} /></button>
  {/if}
  {#if open}
    <ul aria-label={tr('Pastas favoritas')}>
      {#each folders as folder (folder)}
        <li>
          <button class="folder mono" title={folder} aria-current={folder === pane.path || undefined} onclick={() => go(folder)}>{folder}</button>
          <button class="icon-btn" aria-label={tr('Tirar {0} das favoritas', folder)} title={tr('Tirar das favoritas')} onclick={() => void work.setFavorite(session, folder, false)}><Icon name="close" size={14} /></button>
        </li>
      {/each}
    </ul>
  {/if}
</div>

<style>
  .favorites { display: flex; flex: none; }
  .favorites > .icon-btn { width: 30px; height: 32px; }
  .icon-btn:disabled { opacity: 0.35; pointer-events: none; }
  .favorites > .more { width: 22px; }
  .marked { color: var(--accent); }
  .marked :global(path) { fill: currentColor; }
  ul { position: absolute; top: calc(100% + 4px); left: 0; z-index: 5; width: min(420px, calc(100% - 8px)); max-height: 300px; padding: 6px; overflow: auto; border: 1px solid var(--line); border-radius: 12px; background: var(--panel); box-shadow: 0 16px 40px #0006; animation: rise 0.18s var(--ease); }
  li { display: flex; align-items: center; border-radius: 8px; }
  li:hover, li:focus-within { background: var(--raised); }
  .folder { flex: 1; min-width: 0; padding: 8px 10px; overflow: hidden; text-align: left; text-overflow: ellipsis; white-space: nowrap; }
  .folder[aria-current] { color: var(--accent); }
  li .icon-btn { width: 30px; height: 30px; }
</style>
