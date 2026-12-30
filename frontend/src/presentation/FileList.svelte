<script lang="ts">
  import { tr } from '../domain/i18n';
  import { type Entry, type FileOrder, modeDigits, modeText, nextOrder, sizeText } from '../domain/files';
  import { since } from '../domain/time';
  import type { FileWork } from './file-work.svelte';
  import type { FolderPane } from './folder-pane.svelte';
  import Icon from './Icon.svelte';
  import type { Session } from './session.svelte';

  let { work, session, pane }: { work: FileWork; session: Session; pane: FolderPane } = $props();
  const remote = $derived(pane.side === 'remote');
  const target = $derived(work.drag?.target);
  const order = $derived(work.order);
  let list: HTMLElement;

  $effect(() => {
    void pane.at;
    list.querySelector('.at')?.scrollIntoView({ block: 'nearest' });
  });

  function open(entry: Entry) {
    if (entry.kind === 'folder') void pane.go(pane.pathOf(entry.name));
    else if (entry.kind === 'file' && remote) void work.edit(session, pane, entry);
  }

  function key(event: KeyboardEvent) {
    const { key, ctrlKey, shiftKey } = event;
    const current = pane.visible.find((e) => e.name === pane.at);
    const page = Math.max(1, Math.floor(list.clientHeight / 34) - 1);
    const step = { ArrowDown: 1, ArrowUp: -1, PageDown: page, PageUp: -page, Home: -Infinity, End: Infinity }[key];
    if (step) pane.step(step, shiftKey);
    else if (key === 'Enter' && current) open(current);
    else if (key === ' ' && pane.at) pane.select(pane.at, { toggle: true });
    else if (key === 'Backspace') pane.up();
    else if (key === 'Escape') pane.clearSelection();
    else if (ctrlKey && key.toLowerCase() === 'a') pane.selectAll();
    else if (key === 'F2' && remote && pane.chosen.length === 1) void work.rename(session, pane, pane.chosen[0]!);
    else if (key === 'Delete' && remote) void work.remove(session, pane);
    else return;
    event.preventDefault();
  }

  /** Arrastar começa só depois de alguns pixels, para não atrapalhar o clique. */
  const THRESHOLD = 6;

  function press(event: PointerEvent, entry: Entry) {
    if (event.button !== 0) return;
    const { clientX, clientY, currentTarget, pointerId } = event;
    const row = currentTarget as HTMLElement;
    const plain = !event.ctrlKey && !event.shiftKey;
    const wasSelected = pane.selected.has(entry.name);
    // Clicar em um dos selecionados pode ser o começo do arraste de todos; a escolha de só um
    // deles espera o botão ser solto.
    if (!plain || !wasSelected) pane.select(entry.name, { toggle: event.ctrlKey, range: event.shiftKey });
    list.focus();
    event.preventDefault();

    const move = (e: PointerEvent) => {
      if (!work.drag) {
        if (Math.hypot(e.clientX - clientX, e.clientY - clientY) < THRESHOLD || !pane.chosen.length) return;
        row.setPointerCapture(pointerId);
      }
      const names = work.drag?.names ?? pane.chosen.map((c) => c.name);
      work.drag = { from: pane, names, icon: entry.kind === 'folder' ? 'folder' : 'file', x: e.clientX, y: e.clientY, target: under(e, names) };
    };
    const finish = (e: PointerEvent) => {
      stop();
      if (work.drag) work.drop(session);
      else if (plain && wasSelected && e.type === 'pointerup') pane.select(entry.name);
    };
    const cancel = (e: KeyboardEvent) => {
      if (e.key !== 'Escape' || !work.drag) return;
      e.stopPropagation();
      work.drag = null;
      stop();
    };
    const abort = () => {
      work.drag = null;
      stop();
    };
    const stop = () => {
      window.removeEventListener('pointermove', move);
      window.removeEventListener('pointerup', finish);
      window.removeEventListener('pointercancel', abort);
      window.removeEventListener('keydown', cancel, true);
    };
    window.addEventListener('pointermove', move);
    window.addEventListener('pointerup', finish);
    window.addEventListener('pointercancel', abort);
    window.addEventListener('keydown', cancel, true);
  }

  /** Pasta sob o ponteiro: uma da lista ou, no espaço livre do outro lado, a que está aberta. */
  function under({ clientX, clientY }: PointerEvent, names: string[]) {
    const element = document.elementFromPoint(clientX, clientY);
    const side = element?.closest<HTMLElement>('[data-side]')?.dataset.side;
    const over = side === 'local' || side === 'remote' ? session.panes?.[side] : undefined;
    if (!over?.loaded || over.path === '') return null;
    const folder = element?.closest<HTMLElement>('[data-folder]')?.dataset.folder;
    if (folder && !(over === pane && names.includes(folder))) {
      // Mudar de pasta só existe no servidor.
      if (over !== pane || remote) return { pane: over, folder: over.pathOf(folder) };
    }
    return over === pane ? null : { pane: over, folder: over.path };
  }

  const describe = (e: Entry) =>
    [
      e.name,
      e.link && 'link',
      e.kind === 'file' && sizeText(e.size),
      e.modified !== null && tr('modificado {0}', since(e.modified / 1000)),
      e.mode !== null && `${modeText(e.mode)} (${modeDigits(e.mode)})`,
    ].filter(Boolean).join('\n');
</script>

{#snippet column(by: FileOrder['by'], name: string)}
  {const chosen = $derived(order.by === by)}
  {const sort = $derived(by === 'name' ? tr('Ordenar por nome') : tr('Ordenar por data de modificação'))}
  <button
    class={[by, { chosen }]}
    aria-label={!chosen ? sort : order.descending ? tr('{0}, em ordem decrescente', sort) : tr('{0}, em ordem crescente', sort)}
    title={sort}
    aria-pressed={chosen}
    onclick={() => (work.order = nextOrder(order, by))}
  >{name}{#if chosen}<span class={['arrow', { down: order.descending }]}><Icon name="up" size={14} /></span>{/if}</button>
{/snippet}

<div class="columns" role="group" aria-label={tr('Ordenar')}>
  {@render column('name', tr('Nome'))}
  {@render column('modified', tr('Modificado'))}
  {#if remote}<i class="mode"></i>{/if}
</div>
<div
  bind:this={list}
  class="list"
  role="listbox"
  tabindex="0"
  aria-label={remote ? tr('Arquivos de {0}', session.title) : tr('Arquivos deste computador')}
  aria-multiselectable="true"
  aria-activedescendant={pane.at === null ? undefined : `${pane.side}-${pane.visible.findIndex((e) => e.name === pane.at)}`}
  onkeydown={key}
>
  {#each pane.visible as entry, i (entry.name)}
    <!-- svelte-ignore a11y_click_events_have_key_events (o teclado é tratado na lista) -->
    <div
      id="{pane.side}-{i}"
      role="option"
      tabindex="-1"
      aria-selected={pane.selected.has(entry.name)}
      class={['row', entry.kind, { at: pane.at === entry.name, hidden: entry.hidden, target: target?.pane === pane && target.folder === pane.pathOf(entry.name) }]}
      data-folder={entry.kind === 'folder' ? entry.name : undefined}
      title={describe(entry)}
      onpointerdown={(event) => press(event, entry)}
      ondblclick={() => open(entry)}
    >
      <Icon name={entry.kind === 'folder' ? 'folder' : 'file'} size={18} />
      <span>{entry.name}{#if entry.link}<i aria-label="link">↗</i>{/if}</span>
      <small class="size">{entry.kind === 'file' ? sizeText(entry.size) : ''}</small>
      <small class="when">{entry.modified === null ? '' : since(entry.modified / 1000)}</small>
      {#if remote}<small class="mode">{entry.mode === null ? '' : modeText(entry.mode)}</small>{/if}
    </div>
  {:else}
    {#if pane.loaded}<p>{pane.query?.trim() ? tr('Nada com esse nome nesta pasta.') : pane.entries.length ? tr('Só há itens ocultos nesta pasta.') : tr('Pasta vazia.')}</p>{/if}
  {/each}
</div>

<style>
  .list { flex: 1; overflow: auto; padding: 4px 8px 16px; outline: 0; container-type: inline-size; }
  .row { display: flex; align-items: center; gap: 10px; height: 34px; padding: 0 10px; border-radius: 8px; content-visibility: auto; contain-intrinsic-size: auto 34px; touch-action: none; }
  .row:hover { background: color-mix(in srgb, var(--raised) 55%, transparent); }
  .row[aria-selected='true'] { background: var(--raised); }
  .list:focus-visible .at { box-shadow: inset 0 0 0 1.5px var(--focus); }
  .target { background: var(--raised); box-shadow: inset 0 0 0 2px var(--accent) !important; }
  .row :global(svg) { color: var(--dim); }
  .folder :global(svg) { color: var(--focus); }
  .hidden { opacity: 0.65; }
  .other { color: var(--dim); }
  span { flex: 1; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  i { margin-left: 5px; font-style: normal; color: var(--dim); }
  small { flex: none; overflow: hidden; font-size: 13px; color: var(--dim); text-align: right; white-space: nowrap; }
  .size { width: 62px; }
  .when { width: 118px; text-overflow: ellipsis; }
  .mode { width: 78px; font-family: var(--mono); font-size: 12px; }
  @container (max-width: 520px) { .mode { display: none; } }
  /* Sem espaço para tudo, fica a coluna que tem título. O tamanho aparece na dica do item. */
  @container (max-width: 400px) { .size { display: none; } }
  .columns { display: flex; flex: none; align-items: center; gap: 10px; padding: 0 18px 2px; container-type: inline-size; }
  .columns button { display: flex; align-items: center; gap: 4px; min-height: 28px; padding: 2px 8px; border-radius: 8px; font-size: 13px; color: var(--dim); transition: background-color 0.15s, color 0.15s; }
  .columns button:hover, .chosen { color: var(--ink); }
  .columns button:hover { background: var(--raised); }
  .name { margin: 0 auto 0 -8px; }
  .modified { margin-right: -8px; }
  .chosen { font-weight: 600; }
  .arrow { display: grid; transform: rotate(0); transition: transform 0.24s var(--ease); }
  .down { transform: rotate(180deg); }
  p { padding: 16px 10px; color: var(--dim); }
</style>
