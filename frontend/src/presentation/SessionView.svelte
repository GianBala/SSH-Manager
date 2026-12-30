<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { phaseText } from '../domain/session';
  import type { AppState } from './app-state.svelte';
  import Icon from './Icon.svelte';
  import type { IconName } from './icons';
  import LookOptions from './LookOptions.svelte';
  import type { SidePanel, Tab } from './session.svelte';
  import StatusDot from './StatusDot.svelte';
  import TerminalPane from './TerminalPane.svelte';

  let { app, tab, active }: { app: AppState; tab: Tab; active: boolean } = $props();
  let root: HTMLElement;

  const session = $derived(tab.focused);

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

<section class={{ hidden: !active }} bind:this={root} aria-label="Sessão {session.title}">
  <header>
    <StatusDot phase={session.phase} />
    <div class="who">
      <b>{session.title}</b>
      <span>{session.login}</span>
    </div>
    <span class="phase" role="status">{phaseText[session.phase]}</span>
    {@render tool('find', 'Buscar no terminal (Ctrl+F)', () => (session.searching = !session.searching), session.searching)}
    {@render tool('split', 'Dividir a tela (Ctrl+Shift+D)', () => app.askSplit())}
    {@render tool('look', 'Aparência', () => toggle('look'), tab.panel === 'look')}
    {@render tool('save', 'Salvar a saída desta sessão', save)}
  </header>
  <div class="work">
    <div class={['panes', { many: tab.sessions.length > 1 }]}>
      <!-- As sessões continuam montadas: trocar de aba não pode perder a saída. -->
      {#each tab.sessions as item (item.id)}
        <TerminalPane {app} session={item} visible={active} focused={item === session} shared={tab.sessions.length > 1} />
      {/each}
    </div>
    {#if tab.panel === 'look'}
      <aside aria-label="Aparência">
        <div class="aside-top">
          <h2>Aparência</h2>
          <button class="icon-btn" aria-label="Fechar painel" onclick={() => toggle('look')}><Icon name="close" /></button>
        </div>
        <LookOptions {app} />
      </aside>
    {/if}
  </div>
</section>

<style>
  section { position: absolute; inset: 0; display: grid; grid-template-rows: auto minmax(0, 1fr); background: var(--bg); }
  .hidden { display: none; }
  header { display: flex; align-items: center; gap: 4px; min-height: 50px; padding: 7px 12px 7px 16px; background: var(--panel); border-bottom: 1px solid var(--line); }
  .who { flex: 1; display: flex; align-items: baseline; gap: 10px; padding-left: 6px; }
  .who > * { overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  .who b { flex: 0 1 auto; }
  .who span, .phase { font-size: 14px; color: var(--dim); }
  .phase { padding-right: 8px; white-space: nowrap; }
  .on { background: var(--raised); color: var(--focus); }
  .work { display: flex; min-height: 0; }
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
