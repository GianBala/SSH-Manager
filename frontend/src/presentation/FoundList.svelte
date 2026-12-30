<script lang="ts">
  import { tr } from '../domain/i18n';
  import { below, type NameSearch, sizeText } from '../domain/files';
  import { since } from '../domain/time';
  import type { FolderPane } from './folder-pane.svelte';
  import Icon from './Icon.svelte';

  let { pane, search }: { pane: FolderPane; search: NameSearch } = $props();
</script>

<ul aria-label={tr('Resultados da busca')}>
  {#each search.found as item (`${item.folder}\0${item.entry.name}`)}
    {const { entry, folder } = $derived(item)}
    {const where = $derived(below(search.folder, folder))}
    <li>
      <button title={tr('Mostrar em {0}', folder)} onclick={() => pane.show(item)}>
        <Icon name={entry.kind === 'folder' ? 'folder' : 'file'} size={18} />
        <span><b>{entry.name}</b><small>{where || tr('Nesta pasta')}</small></span>
        <small>{entry.kind === 'file' ? sizeText(entry.size) : ''}</small>
        <small class="when">{entry.modified === null ? '' : since(entry.modified / 1000)}</small>
      </button>
    </li>
  {:else}
    {#if search.end === 'complete'}<li class="none">{tr('Nada com esse nome daqui para baixo.')}</li>{/if}
  {/each}
</ul>

<style>
  ul { flex: 1; overflow: auto; padding: 4px 8px 16px; container-type: inline-size; }
  li { content-visibility: auto; contain-intrinsic-size: auto 50px; }
  button { display: flex; align-items: center; gap: 10px; width: 100%; min-height: 50px; padding: 4px 10px; border-radius: 8px; }
  button:hover { background: var(--raised); }
  button:focus-visible { outline-offset: -2px; }
  button :global(svg) { color: var(--dim); }
  span { flex: 1; }
  b, span small { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  b { font-weight: 500; }
  small { flex: none; font-size: 13px; color: var(--dim); white-space: nowrap; }
  .none { padding: 16px 10px; color: var(--dim); }
  @container (max-width: 400px) { .when { display: none; } }
</style>
