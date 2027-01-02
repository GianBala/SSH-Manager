<script lang="ts">
  import { onMount, untrack } from 'svelte';
  import { locale } from '../domain/i18n';
  import { reportOf } from '../domain/screen-error';
  import type { Gateways } from '../application/gateways';
  import { AppState } from './app-state.svelte';
  import DialogHost from './dialogs/DialogHost.svelte';
  import ComputerView from './ComputerView.svelte';
  import HostsView from './HostsView.svelte';
  import KeysView from './KeysView.svelte';
  import LiveView from './LiveView.svelte';
  import Palette from './Palette.svelte';
  import Rail from './Rail.svelte';
  import SessionView from './SessionView.svelte';
  import SettingsView from './SettingsView.svelte';
  import { shortcut } from './shortcuts';
  import SnippetsView from './SnippetsView.svelte';
  import TabBar from './TabBar.svelte';
  import { themes } from './terminal-themes';
  import Toast from './Toast.svelte';
  import TunnelsView from './TunnelsView.svelte';

  let { gateways }: { gateways: Gateways } = $props();
  const app = new AppState(untrack(() => gateways));
  onMount(() => void app.start());

  /** Um erro que se repete não pode encher o diagnóstico. */
  let reports = 20;
  function unexpected(reason: unknown, where?: string) {
    if (reports-- > 0) app.gateways.system.logError(reportOf(reason, where));
  }

  const views = { hosts: HostsView, keys: KeysView, tunnels: TunnelsView, snippets: SnippetsView, live: LiveView, computer: ComputerView, settings: SettingsView };
  const View = $derived(views[app.view]);

  $effect(() => {
    const { appTheme } = app.settings;
    document.documentElement.style.colorScheme = appTheme === 'auto' ? '' : appTheme;
  });

  $effect(() => {
    document.documentElement.lang = locale();
  });

  /** Com uma sessão na frente, a janela inteira assume as cores do terminal. */
  const look = $derived.by(() => {
    if (!app.active) return undefined;
    const { window: colors, scheme } = themes[app.settings.terminalTheme];
    return `color-scheme:${scheme};` + Object.entries(colors).map(([name, color]) => `--${name}:${color}`).join(';');
  });

  function key(event: KeyboardEvent) {
    const action = shortcut(event);
    if (!action) return;
    event.preventDefault();
    if (app.dialogs.length || app.palette) return;
    const session = app.active?.focused;
    if (action === 'palette') app.palette = 'all';
    else if (action === 'zoomIn') app.zoom(1);
    else if (action === 'zoomOut') app.zoom(-1);
    else if (action === 'zoomReset') app.zoom(0);
    else if (action === 'nextTab') app.cycleTab(1);
    else if (action === 'previousTab') app.cycleTab(-1);
    else if (!session) return;
    else if (action === 'search') app.searchIn(app.active!);
    else if (action === 'split') app.askSplit();
    else if (action === 'closePane') app.closeSession(session);
    else if (action === 'copy') void app.copySelection(session);
    else if (action === 'paste') void app.pasteInto(session);
  }

  /** O menu do navegador embutido tem "Recarregar"; só fica onde serve para copiar e colar. */
  function menu(event: MouseEvent) {
    if (!(event.target as Element).closest('input, textarea, .mono, .xterm')) event.preventDefault();
  }
</script>

<svelte:window
  onkeydown={key}
  oncontextmenu={menu}
  onerror={(event) => event instanceof ErrorEvent && unexpected(event.error, `${event.filename}:${event.lineno}:${event.colno}`)}
  onunhandledrejection={(event) => unexpected(event.reason)}
/>

<div class="window" style={look}>
  <TabBar {app} />
  <Rail {app} />
  <main>
    {#if !app.active && app.loaded}<View {app} />{/if}
    {#each app.tabs as tab (tab.id)}
      <SessionView {app} {tab} active={tab.id === app.activeId} />
    {/each}
  </main>
</div>
{#if app.palette}<Palette {app} mode={app.palette} />{/if}
<DialogHost {app} />
<Toast {app} />

<style>
  .window { display: grid; grid-template: 48px minmax(0, 1fr) / 198px minmax(0, 1fr); height: 100%; background: var(--bg); color: var(--ink); }
  main { position: relative; overflow: hidden; }
  @media (max-width: 900px) {
    .window { grid-template-columns: 62px minmax(0, 1fr); }
  }
</style>
