<script lang="ts">
  import { tr } from '../domain/i18n';
  import { isMoving } from '../domain/files';
  import FilePane from './FilePane.svelte';
  import type { FileWork } from './file-work.svelte';
  import Icon from './Icon.svelte';
  import type { Session } from './session.svelte';
  import TransferRow from './TransferRow.svelte';

  let { work, session }: { work: FileWork; session: Session } = $props();
  const queue = $derived(work.transfers.filter((t) => t.session === session));
  const { drag } = $derived(work);
</script>

<div class="files">
  {#if session.panes}
    <div class="panes">
      <FilePane {work} {session} pane={session.panes.local} />
      <FilePane {work} {session} pane={session.panes.remote} />
    </div>
  {/if}
  {#if queue.length}
    <div class="queue">
      {#if queue.some((t) => !isMoving(t.transfer))}
        <button class="clear" onclick={() => work.forgetFinished(session)}>{tr('Limpar concluídas')}</button>
      {/if}
      <ul aria-label={tr('Transferências')}>
        {#each queue as item (item.transfer.id)}<TransferRow {work} {item} />{/each}
      </ul>
    </div>
  {/if}
</div>

{#if drag}
  <div class={['ghost', { ok: drag.target }]} style:transform="translate({drag.x + 14}px, {drag.y + 10}px)">
    <Icon name={drag.icon} size={18} />{drag.names.length === 1 ? drag.names[0] : tr('{0} itens', drag.names.length)}
  </div>
{/if}

<style>
  .files { position: absolute; inset: 0; z-index: 4; display: flex; flex-direction: column; background: var(--bg); animation: fade 0.2s; }
  .panes { flex: 1; display: grid; grid-template: minmax(0, 1fr) / repeat(2, minmax(0, 1fr)); gap: 1px; min-height: 0; background: var(--line); }
  .queue { flex: none; max-height: min(34%, 150px); overflow: auto; border-top: 1px solid var(--line); background: var(--panel); }
  .clear { position: sticky; top: 0; z-index: 1; float: right; margin: 8px 52px 0 0; padding: 4px 8px; background: var(--panel); font-size: 14px; font-weight: 600; color: var(--dim); }
  .clear:hover { color: var(--ink); }
  .ghost { position: fixed; top: 0; left: 0; z-index: 20; display: flex; align-items: center; gap: 8px; max-width: 260px; padding: 8px 14px; overflow: hidden; border: 1px solid var(--line); border-radius: 10px; background: var(--panel); box-shadow: 0 12px 32px #0006; opacity: 0.75; white-space: nowrap; pointer-events: none; }
  .ok { border-color: var(--accent); opacity: 1; }
</style>
