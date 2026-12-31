<script lang="ts">
  import { tr } from '../domain/i18n';
  import type { AppState } from './app-state.svelte';
  import type { Session } from './session.svelte';
  import SnippetCard from './SnippetCard.svelte';

  let { app, session }: { app: AppState; session: Session } = $props();
  const disabled = $derived(!session.takesCommands);
</script>

<ul>
  {#each app.snippets.list as snippet (snippet.id)}
    <SnippetCard {snippet}>
      <button class="btn primary" {disabled} onclick={() => void app.snippets.run(session, snippet)}>{tr('Executar')}</button>
      <button class="btn" {disabled} onclick={() => void app.snippets.paste(session, snippet)}>{tr('Colar')}</button>
    </SnippetCard>
  {/each}
</ul>
{#if !app.snippets.list.length}<p>{tr('Nenhum comando salvo ainda.')}</p>{/if}
<button class="btn new" onclick={() => void app.snippets.edit(null)}>{tr('Novo snippet')}</button>

<style>
  ul { display: grid; gap: 10px; }
  ul :global(li) { background: var(--bg); }
  p { color: var(--dim); }
  .new { margin-top: 12px; }
</style>
