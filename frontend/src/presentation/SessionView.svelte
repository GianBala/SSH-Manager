<script lang="ts">
  import { type Text, tr } from '../domain/i18n';
  import { onMount, untrack } from 'svelte';
  import { phaseText } from '../domain/session';
  import type { AppState } from './app-state.svelte';
  import Icon from './Icon.svelte';
  import { guestOf } from './file-work.svelte';
  import FilesView from './FilesView.svelte';
  import type { IconName } from './icons';
  import LookOptions from './LookOptions.svelte';
  import type { SidePanel, Tab } from './session.svelte';
  import SnippetPanel from './SnippetPanel.svelte';
  import StatusDot from './StatusDot.svelte';
  import TerminalPane from './TerminalPane.svelte';

  let { app, tab, active }: { app: AppState; tab: Tab; active: boolean } = $props();
  let root: HTMLElement;
  const panelNames: Record<SidePanel, Text> = { look: 'Aparência', snippets: 'Snippets' };

  const session = $derived(tab.focused);
  const files = $derived(tab.mode === 'files' && session.panes !== null);
  const edits = $derived(app.work.edits.filter((e) => (e.session === session || e.session === guestOf(session)) && e.edit.changed && !e.dismissed));

  /** Abre ou fecha um painel. Ao fechar, o teclado volta para o terminal. */
  function toggle(panel: SidePanel) {
    tab.panel = tab.panel === panel ? null : panel;
    if (!tab.panel) session.screen?.focus();
  }

  function save() {
    void app.saveOutput(session);
    session.screen?.focus();
  }

  /** A aba cresce a partir do cartão que a abriu. */
  function reveal() {
    const from = tab.origin;
    if (!from || matchMedia('(prefers-reduced-motion: reduce)').matches) return;
    const to = root.getBoundingClientRect();
    const px = (value: number) => `${Math.max(0, value)}px`;
    const start = [from.top - to.top, to.right - from.right, to.bottom - from.bottom, from.left - to.left];
    root.animate(
      [{ clipPath: `inset(${start.map(px).join(' ')} round 14px)` }, { clipPath: 'inset(0px 0px 0px 0px round 0px)' }],
      { duration: 460, easing: 'cubic-bezier(.2,.8,.2,1)' },
    );
  }
  onMount(() => untrack(reveal));
</script>

{#snippet tool(icon: IconName, name: string, run: () => void, pressed?: boolean)}
  <button class={['icon-btn', { on: pressed }]} aria-label={name} title={name} aria-pressed={pressed} onclick={run}><Icon name={icon} /></button>
{/snippet}

<section class={{ hidden: !active }} bind:this={root} aria-label={tr('Sessão {0}', session.title)}>
  <header>
    <StatusDot phase={session.phase} />
    <div class="who">
      <b>{session.title}</b>
      <span>{session.login}</span>
    </div>
    <span class="phase" role="status">{tr(phaseText[session.phase])}</span>
    {#if session.host}
      <div class="segments" role="group" aria-label={tr('Mostrar')}>
        <button aria-pressed={tab.mode === 'terminal'} onclick={() => app.showMode(tab, 'terminal')}>{tr('Terminal')}</button>
        <button aria-pressed={tab.mode === 'files'} onclick={() => app.showMode(tab, 'files')}>{tr('Arquivos')}</button>
      </div>
    {/if}
    {#if !files}{@render tool('find', tr('Buscar no terminal (Ctrl+F)'), () => (session.searching = !session.searching), session.searching)}
    {@render tool('split', tr('Dividir a tela (Ctrl+Shift+D)'), () => app.askSplit())}
    {@render tool('snippet', tr('Snippets'), () => toggle('snippets'), tab.panel === 'snippets')}
    {@render tool('look', tr('Aparência'), () => toggle('look'), tab.panel === 'look')}
    {@render tool('save', tr('Salvar a saída desta sessão'), save)}{/if}
  </header>
  <div class="notices">
    {#each edits as item (item.edit.id)}
      <div class="edited" role="alert">
        <Icon name="edit" size={18} />
        <p><b>{item.edit.name}</b> {tr('foi salvo.')}</p>
        <button class="btn" onclick={() => app.work.dismissEdit(item.edit.id)}>{tr('Agora não')}</button>
        <button class="btn primary" disabled={item.sending} onclick={() => void app.work.sendEdit(item)}>{item.sending ? tr('Enviando') : tr('Enviar ao servidor')}</button>
      </div>
    {/each}
  </div>
  <div class="work">
    <div class={['panes', { many: tab.sessions.length > 1 }]}>
      <!-- As sessões continuam montadas: trocar de aba não pode perder a saída. -->
      {#each tab.sessions as item (item.id)}
        <TerminalPane {app} session={item} visible={active && !files} focused={item === session} shared={tab.sessions.length > 1} />
      {/each}
    </div>
    {#if files}
      {#key session}<FilesView work={app.work} {session} />{/key}
      {#if session.phase !== 'open'}
        <div class="lost" role="alert">
          <p><b>{tr(phaseText[session.phase])}</b><br />{session.phase === 'failed' && session.error ? session.error : tr('Os arquivos voltam quando a sessão reconectar.')}</p>
          {#if session.phase !== 'connecting' && session.phase !== 'confirming'}
            <button class="btn primary" onclick={() => session.reconnect()}>{session.phase === 'reconnecting' ? tr('Tentar agora') : tr('Reconectar')}</button>
          {/if}
        </div>
      {/if}
    {:else if tab.panel}
      {const panel = $derived(tab.panel)}
      <aside aria-label={tr(panelNames[panel])}>
        <div class="aside-top">
          <h2>{tr(panelNames[panel])}</h2>
          <button class="icon-btn" aria-label={tr('Fechar painel')} onclick={() => toggle(panel)}><Icon name="close" /></button>
        </div>
        {#if panel === 'look'}<LookOptions {app} />{:else}<SnippetPanel {app} {session} />{/if}
      </aside>
    {/if}
  </div>
</section>

<style>
  section { position: absolute; inset: 0; display: grid; grid-template-rows: auto auto minmax(0, 1fr); background: var(--bg); }
  .hidden { display: none; }
  header { display: flex; align-items: center; gap: 4px; min-height: 50px; padding: 7px 12px 7px 16px; background: var(--panel); border-bottom: 1px solid var(--line); }
  .who { flex: 1; display: flex; align-items: baseline; gap: 10px; padding-left: 6px; }
  .who > * { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .who b { flex: 0 1 auto; }
  .who span, .phase { font-size: 14px; color: var(--dim); }
  .phase { padding-right: 8px; white-space: nowrap; }
  .on { background: var(--raised); color: var(--focus); }
  .segments { margin-right: 8px; }
  .edited { display: flex; flex-wrap: wrap; align-items: center; gap: 10px; padding: 8px 12px 8px 18px; border-bottom: 1px solid var(--line); background: var(--raised); animation: slide-down 0.3s var(--ease); }
  .edited p { flex: 1 1 200px; }
  .edited .btn:not(.primary) { background: none; }
  .lost { position: absolute; inset: 0; z-index: 5; display: flex; flex-direction: column; align-items: center; justify-content: center; gap: 14px; background: color-mix(in srgb, var(--bg) 82%, transparent); text-align: center; animation: fade 0.2s; }
  @keyframes slide-down { from { opacity: 0; transform: translateY(-10px); } }
  .work { position: relative; display: flex; min-height: 0; }
  .panes { flex: 1; display: grid; grid-template: minmax(0, 1fr) / minmax(0, 1fr); }
  .many { grid-template-columns: repeat(2, minmax(0, 1fr)); grid-auto-rows: minmax(0, 1fr); gap: 1px; background: var(--line); }
  /* Com um número ímpar, a última ocupa a linha inteira. */
  .many > :global(:last-child:nth-child(odd)) { grid-column: 1 / -1; }
  aside { flex: none; width: 320px; padding: 14px 18px 20px; overflow: auto; background: var(--panel); border-left: 1px solid var(--line); animation: slide 0.34s var(--ease); }
  .aside-top { display: flex; align-items: center; justify-content: space-between; margin-bottom: 10px; }
  h2 { font-size: 18px; }
  @media (max-width: 820px) {
    .phase { display: none; }
    aside { width: 250px; }
  }
</style>
