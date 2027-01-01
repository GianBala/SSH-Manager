<script lang="ts">
  import { fromBackend } from '../domain/backend-text';
  import { tr } from '../domain/i18n';
  import { isMoving, progress, transferName, transferText } from '../domain/files';
  import type { FileWork, TransferItem } from './file-work.svelte';
  import Icon from './Icon.svelte';

  let { work, item, showHost = false }: { work: FileWork; item: TransferItem; showHost?: boolean } = $props();
  const { transfer } = $derived(item);
  const name = $derived(transferName(transfer));
  const servers = $derived([item.from, item.to].flatMap((side) => (side ? side.title : [])).join(' → '));
  const icon = $derived(transfer.state === 'done' ? 'check' : item.from === null ? 'up' : item.to === null ? 'down' : 'right');
</script>

<li class={transfer.state}>
  <Icon name={icon} size={18} />
  <div class="about" title={transfer.error && fromBackend(transfer.error)}>
    <b>{name}</b>
    <small>{(showHost || (item.from && item.to)) && servers ? `${servers}, ` : ''}{transferText(transfer)}</small>
    {#if isMoving(transfer)}
      <span class="bar" role="progressbar" aria-label={name} aria-valuenow={Math.round(progress(transfer) * 100)}><i style:transform="scaleX({progress(transfer)})"></i></span>
    {/if}
  </div>
  {#if isMoving(transfer)}
    <button class="btn" onclick={() => work.cancel(transfer.id)}>{tr('Cancelar')}</button>
  {:else}
    {#if work.canRetry(item)}<button class="btn" onclick={() => void work.retry(item)}>{tr('Tentar de novo')}</button>{/if}
    <button class="icon-btn" aria-label={tr('Tirar {0} da lista', name)} onclick={() => work.forget(transfer.id)}><Icon name="close" size={16} /></button>
  {/if}
</li>

<style>
  li { display: flex; align-items: center; gap: 12px; min-height: 44px; padding: 4px 12px 4px 16px; animation: rise 0.3s var(--ease); }
  .about { flex: 1; }
  b { font-weight: 600; margin-right: 8px; }
  small { font-size: 14px; color: var(--dim); }
  .about > * { overflow-wrap: anywhere; }
  .done > :global(svg) { color: var(--live); }
  .failed small, .failed > :global(svg) { color: var(--bad); }
  .bar { display: block; height: 4px; margin-top: 5px; overflow: hidden; border-radius: 2px; background: var(--raised); }
  .bar i { display: block; height: 100%; background: var(--accent); transform-origin: left; transition: transform 0.12s linear; }
</style>
