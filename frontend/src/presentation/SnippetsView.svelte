<script lang="ts">
  import { tr } from '../domain/i18n';
  import type { AppState } from './app-state.svelte';
  import Icon from './Icon.svelte';
  import SnippetCard from './SnippetCard.svelte';

  let { app }: { app: AppState } = $props();
</script>

<div class="page">
  <div class="page-top">
    <h1>{tr('Snippets')}</h1>
    <button class="btn primary" id="new-snippet" onclick={() => void app.snippets.edit(null)}><Icon name="plus" size={18} />{tr('Novo snippet')}</button>
  </div>

  {#if app.snippets.list.length}
    <ul>
      {#each app.snippets.list as snippet (snippet.id)}
        <SnippetCard {snippet}>
          <button class="btn" onclick={() => void app.snippets.edit(snippet)}>{tr('Editar')}</button>
          <button class="btn danger" onclick={() => void app.snippets.remove(snippet)}>{tr('Excluir')}</button>
        </SnippetCard>
      {/each}
    </ul>
  {:else}
    <div class="empty">
      <p>{tr('Snippets são comandos salvos para usar em qualquer sessão. Eles aparecem ao lado do terminal e na paleta (Ctrl+K), e um host pode executar um ao conectar.')}</p>
    </div>
  {/if}
</div>

<style>
  .page { height: 100%; }
  ul { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(300px, 100%), 1fr)); gap: 14px; }
</style>
