<script lang="ts">
  import Icon from './Icon.svelte';

  let {
    results,
    onfind,
    onclose,
  }: {
    results: { at: number; count: number };
    onfind: (query: string, direction: 'next' | 'previous' | 'typing') => void;
    onclose: () => void;
  } = $props();

  let query = $state('');
  const summary = $derived.by(() => {
    if (!query) return '';
    if (!results.count) return 'Nada';
    return results.at < 0 ? `${results.count}` : `${results.at + 1} de ${results.count}`;
  });

  function key(event: KeyboardEvent) {
    if (event.key === 'Escape') onclose();
    else if (event.key === 'Enter') onfind(query, event.shiftKey ? 'next' : 'previous');
    else return;
    event.preventDefault();
  }
</script>

<div class="search" role="search">
  <input
    id="terminal-search"
    placeholder="Buscar na saída"
    aria-label="Buscar na saída"
    autocomplete="off"
    spellcheck="false"
    bind:value={query}
    oninput={() => onfind(query, 'typing')}
    onkeydown={key}
    {@attach (input: HTMLInputElement) => input.focus()}
  />
  <span role="status">{summary}</span>
  <!-- O mais recente fica embaixo, então a busca começa por ele e sobe. -->
  <button class="icon-btn" aria-label="Resultado acima" title="Resultado acima (Enter)" onclick={() => onfind(query, 'previous')}><Icon name="up" size={18} /></button>
  <button class="icon-btn" aria-label="Resultado abaixo" title="Resultado abaixo (Shift+Enter)" onclick={() => onfind(query, 'next')}><Icon name="down" size={18} /></button>
  <button class="icon-btn" aria-label="Fechar busca" title="Fechar busca (Esc)" onclick={onclose}><Icon name="close" size={18} /></button>
</div>

<style>
  .search { position: absolute; top: 10px; right: 18px; z-index: 3; display: flex; align-items: center; gap: 2px; padding: 6px; border: 1px solid var(--line); border-radius: 12px; background: var(--panel); box-shadow: 0 10px 30px #0004; font-size: 14px; animation: drop 0.24s var(--ease); }
  input { width: 190px; min-height: 34px; }
  span { min-width: 72px; text-align: center; color: var(--dim); }
  @keyframes drop { from { opacity: 0; transform: translateY(-10px); } }
</style>
