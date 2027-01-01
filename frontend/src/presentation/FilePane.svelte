<script lang="ts">
  import { tr } from '../domain/i18n';
  import type { FileWork } from './file-work.svelte';
  import FileList from './FileList.svelte';
  import FavoriteFolders from './FavoriteFolders.svelte';
  import FileSearch from './FileSearch.svelte';
  import FoundList from './FoundList.svelte';
  import type { FolderPane } from './folder-pane.svelte';
  import Icon from './Icon.svelte';
  import PlaceSelect from './PlaceSelect.svelte';
  import type { Session } from './session.svelte';

  let { work, session, pane }: { work: FileWork; session: Session; pane: FolderPane } = $props();
  const remote = $derived(pane.remote);
  const only = $derived(pane.chosen.length === 1 ? pane.chosen[0] : undefined);
  const target = $derived(work.drag?.target);
  const receiving = $derived((target?.pane === pane && target.folder === pane.path) || (pane.side === 'right' && work.dropping));
  const other = $derived(session.panes?.other(pane.side));
  /** Os dois lados são servidores. */
  const between = $derived(remote && other?.remote);
  const where = $derived(!other?.path ? tr('uma pasta do outro lado') : between ? `${other.session!.title}: ${other.path}` : other.path);

  function typed(event: KeyboardEvent & { currentTarget: HTMLInputElement }) {
    const input = event.currentTarget;
    if (event.key === 'Enter') void pane.go(input.value.trim() || null);
    else if (event.key === 'Escape') input.value = pane.path;
    else return;
    event.stopPropagation();
  }
</script>

<section class={{ receiving }} data-side={pane.side} aria-busy={pane.loading} onfocusin={() => session.panes && (session.panes.current = pane.side)}>
  <header>
    {#if pane.side === 'left'}<PlaceSelect {work} {session} />{:else}<b>{session.title}</b>{/if}
    <button class="icon-btn" aria-label={tr('Pasta acima')} title={tr('Pasta acima (Backspace)')} disabled={pane.parent === null} onclick={() => pane.up()}><Icon name="up" size={18} /></button>
    <button class="icon-btn" aria-label={tr('Atualizar')} title={tr('Atualizar')} onclick={() => void pane.refresh()}><span class={['turn', { loading: pane.loading }]}><Icon name="refresh" size={18} /></span></button>
    <button class={['icon-btn', { on: pane.query !== null }]} aria-label={tr('Buscar nesta pasta')} title={tr('Buscar (Ctrl+F)')} aria-pressed={pane.query !== null} disabled={!pane.loaded} onclick={() => (pane.query === null ? pane.openSearch() : pane.closeSearch())}><Icon name="find" size={18} /></button>
    <button class={['icon-btn', { on: pane.showHidden }]} aria-label={tr('Mostrar ocultos')} title={tr('Mostrar ocultos')} aria-pressed={pane.showHidden} onclick={() => (pane.showHidden = !pane.showHidden)}><Icon name="eye" size={18} /></button>
    {#if remote}
      <button class="icon-btn" aria-label={tr('Nova pasta')} title={tr('Nova pasta')} disabled={!pane.loaded} onclick={() => void work.createFolder(pane)}><Icon name="newFolder" size={18} /></button>
    {/if}
    <div class="place">
      {#if work.favorites(pane)}<FavoriteFolders {work} {pane} />{/if}
      <input
        id="{pane.side}-path"
        class="mono"
        aria-label={tr('Caminho')}
        placeholder={pane.loaded ? tr('Unidades de disco') : ''}
        autocomplete="off"
        spellcheck="false"
        value={pane.path}
        onkeydown={typed}
        onblur={(event) => (event.currentTarget.value = pane.path)}
      />
    </div>
  </header>
  {#if pane.error}
    <p class="error" role="alert">
      {pane.error} <button class="link" onclick={() => void work.again(pane)}>{tr('Tentar de novo')}</button>
      {#if pane.side === 'right' && session.refused}<br />{tr('Se a chave só executa um comando, tentar de novo o executa outra vez.')}{/if}
    </p>
  {/if}
  {#if pane.side === 'left' && remote && !pane.error}<p class="hint through">{tr('O que é copiado entre os dois servidores passa por este computador, sem ficar gravado nele.')}</p>{/if}
  {#if pane.query !== null}<FileSearch {pane} />{/if}
  {#if pane.search}<FoundList {pane} search={pane.search} />{:else}<FileList {work} {session} {pane} />{/if}
  {#if pane.chosen.length && !pane.search}
    <footer>
      <span role="status">{pane.chosen.length === 1 ? tr('1 selecionado') : tr('{0} selecionados', pane.chosen.length)}</span>
      {#if remote}
        {#if only?.kind === 'file'}
          <button class="icon-btn" aria-label={tr('Editar')} title={tr('Abrir para editar (duplo clique)')} onclick={() => void work.edit(pane, only)}><Icon name="edit" size={18} /></button>
          <button class="icon-btn" aria-label={tr('Abrir com')} title={tr('Abrir com…')} onclick={() => void work.openWith(pane, only)}><Icon name="openWith" size={18} /></button>
        {/if}
        {#if only}
          <button class="icon-btn" aria-label={tr('Renomear')} title={tr('Renomear (F2)')} onclick={() => void work.rename(pane, only)}><Icon name="rename" size={18} /></button>
        {/if}
        <button class="icon-btn" aria-label={tr('Permissões')} title={tr('Permissões')} onclick={() => void work.permissions(pane)}><Icon name="lock" size={18} /></button>
        <button class="icon-btn" aria-label={tr('Excluir')} title={tr('Excluir (Delete)')} onclick={() => void work.remove(pane)}><Icon name="bin" size={18} /></button>
      {/if}
      <button class="btn primary" disabled={!other?.path} title={tr('Copiar para {0}', where)} onclick={() => void work.copy(session, pane)}>
        <Icon name={between ? 'right' : remote ? 'down' : 'up'} size={18} />{between ? tr('Copiar') : remote ? tr('Receber') : tr('Enviar')}
      </button>
    </footer>
  {/if}
</section>

<style>
  section { position: relative; display: flex; flex-direction: column; min-height: 0; background: var(--bg); transition: background-color 0.2s; }
  .receiving { background: color-mix(in srgb, var(--accent) 9%, var(--bg)); box-shadow: inset 0 0 0 2px var(--accent); }
  header { display: flex; flex-wrap: wrap; align-items: center; gap: 2px; padding: 8px 10px 8px 18px; }
  header b { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .place { position: relative; display: flex; flex: 1 0 100%; align-items: center; min-width: 0; margin: 4px 0 0 -8px; }
  header input { flex: 1; min-width: 0; min-height: 32px; margin-right: 8px; padding: 4px 8px; border-color: transparent; border-radius: 8px; color: var(--dim); }
  header input:hover { border-color: var(--line); }
  header input:focus { border-color: var(--line); color: var(--ink); }
  .icon-btn:disabled { opacity: 0.35; pointer-events: none; }
  .on { background: var(--raised); color: var(--focus); }
  .turn { display: grid; }
  .loading { animation: spin 0.8s 0.3s linear infinite; }
  .through { padding: 0 18px 8px; }
  .error { padding: 4px 18px 8px; color: var(--bad); }
  .link { font-weight: 600; text-decoration: underline; text-underline-offset: 3px; }
  footer { display: flex; align-items: center; gap: 4px; padding: 8px 12px 8px 18px; border-top: 1px solid var(--line); background: var(--panel); animation: rise 0.22s var(--ease); }
  footer span { flex: 1; overflow: hidden; font-size: 14px; color: var(--dim); text-overflow: ellipsis; white-space: nowrap; }
  footer .btn { margin-left: 8px; }
</style>
