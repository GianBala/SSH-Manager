<script lang="ts">
  import { tr } from '../domain/i18n';
  import { searchText } from '../domain/files';
  import type { FolderPane } from './folder-pane.svelte';
  import Icon from './Icon.svelte';

  let { pane }: { pane: FolderPane } = $props();
  const text = $derived(pane.query?.trim() ?? '');
  const running = $derived(pane.search !== null && pane.search.end === null);
  const status = $derived.by(() => {
    if (pane.search) {
      const hidden = pane.search.end === 'complete' && !pane.showHidden ? tr('. Itens ocultos ficaram de fora') : '';
      return searchText(pane.search) + hidden;
    }
    return text ? tr('{0} nesta pasta', pane.visible.length) : tr('Filtra esta pasta. Aceita * no nome, como *.log');
  });

  function key(event: KeyboardEvent) {
    if (event.key === 'Escape') pane.closeSearch();
    else if (event.key === 'Enter') void pane.searchBelow();
    else return;
    event.preventDefault();
    event.stopPropagation();
  }
</script>

<div class="search" role="search">
  <input
    id="{pane.side}-search"
    placeholder={tr('Nome do arquivo ou da pasta')}
    aria-label={tr('Buscar pelo nome')}
    autocomplete="off"
    spellcheck="false"
    value={pane.query ?? ''}
    oninput={(event) => pane.changeQuery(event.currentTarget.value)}
    onkeydown={key}
    {@attach (input: HTMLInputElement) => input.focus()}
  />
  {#if running}
    <button class="btn" onclick={() => pane.stopSearch()}>{tr('Parar')}</button>
  {:else}
    <button class="btn" disabled={!text} title={tr('Buscar também nas subpastas (Enter)')} onclick={() => void pane.searchBelow()}>{tr('Nas subpastas')}</button>
  {/if}
  <button class="icon-btn" aria-label={tr('Fechar busca')} title={tr('Fechar busca (Esc)')} onclick={() => pane.closeSearch()}><Icon name="close" size={18} /></button>
  <p role="status">{status}</p>
</div>

<style>
  .search { display: flex; flex: none; flex-wrap: wrap; align-items: center; gap: 6px; padding: 2px 10px 8px 18px; animation: drop 0.24s var(--ease); }
  input { flex: 1 1 120px; min-height: 36px; margin-left: -8px; }
  .btn { min-height: 36px; padding: 4px 12px; font-size: 14px; }
  p { flex: 1 0 100%; font-size: 13px; color: var(--dim); overflow-wrap: anywhere; }
  @keyframes drop { from { opacity: 0; transform: translateY(-8px); } }
</style>
