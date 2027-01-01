<script lang="ts">
  import { tr } from '../domain/i18n';
  import { group, label } from '../domain/host';
  import type { FileWork } from './file-work.svelte';
  import Icon from './Icon.svelte';
  import type { Session } from './session.svelte';

  /** O computador do lado esquerdo dos arquivos. */
  let { work, session }: { work: FileWork; session: Session } = $props();
  const guest = $derived(session.panes?.left.session ?? null);
  const current = $derived(guest?.host?.id ?? '');
  const groups = $derived(group(work.hosts));

  async function pick(event: Event & { currentTarget: HTMLSelectElement }) {
    const select = event.currentTarget;
    await work.showLeft(session, work.hosts.find((h) => h.id === select.value) ?? null);
    // O usuário pode ter desistido da troca, e o campo já mostra a escolha nova.
    select.value = current;
  }
</script>

<div>
  <select id="left-place" aria-label={tr('Computador do lado esquerdo')} title={tr('Computador do lado esquerdo')} value={current} onchange={pick}>
    <option value="">{tr('Este computador')}</option>
    {#if guest && !work.hosts.some((h) => h.id === current)}<option value={current}>{guest.title}</option>{/if}
    {#each groups as { name, hosts } (name)}
      <optgroup label={name || (groups.length > 1 ? tr('Sem grupo') : tr('Hosts'))}>
        {#each hosts as host (host.id)}<option value={host.id}>{label(host.details)}</option>{/each}
      </optgroup>
    {/each}
  </select>
  <Icon name="open" size={16} />
</div>

<style>
  div { position: relative; flex: 1; min-width: 0; margin-left: -10px; }
  div > :global(svg) { position: absolute; top: 10px; right: 9px; pointer-events: none; }
  /* Sem `appearance`, o WebKitGTK desenharia a caixa cinza do sistema. */
  select { display: block; appearance: none; min-height: 36px; padding: 4px 30px 4px 10px; border-color: transparent; border-radius: 9px; background-color: transparent; font-weight: 700; text-overflow: ellipsis; }
  select:hover { border-color: var(--line); }
  option, optgroup { background: var(--panel); color: var(--ink); }
</style>
