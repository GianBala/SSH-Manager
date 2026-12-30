<script lang="ts">
  import { FONT_SIZE, terminalThemes } from '../domain/settings';
  import type { AppState } from './app-state.svelte';
  import { installedFonts, themes } from './terminal-themes';

  let { app }: { app: AppState } = $props();
  const settings = $derived(app.settings);
  const fonts = $derived([...new Set([...installedFonts(), settings.fontFamily].filter(Boolean))]);
</script>

<div class="field">
  <span>Tamanho da fonte</span>
  <div class="size">
    <button class="btn" aria-label="Diminuir a fonte" title="Diminuir (Ctrl+−)" disabled={settings.fontSize <= FONT_SIZE.min} onclick={() => app.zoom(-1)}>A−</button>
    <b role="status">{settings.fontSize} px</b>
    <button class="btn" aria-label="Aumentar a fonte" title="Aumentar (Ctrl++)" disabled={settings.fontSize >= FONT_SIZE.max} onclick={() => app.zoom(1)}>A+</button>
  </div>
</div>

<label class="field">
  Fonte
  <select id="terminal-font" value={settings.fontFamily} onchange={(event) => app.changeSettings({ fontFamily: event.currentTarget.value })}>
    <option value="">JetBrains Mono</option>
    {#each fonts as font}<option value={font}>{font}</option>{/each}
  </select>
</label>

<div class="field">
  <span>Tema do terminal</span>
  <div class="themes">
    {#each terminalThemes as id}
      {const { name, scheme, window: look, colors } = $derived(themes[id])}
      <button
        aria-pressed={settings.terminalTheme === id}
        style:background={look.bg}
        style:color={look.ink}
        style:color-scheme={scheme}
        onclick={() => app.changeSettings({ terminalTheme: id })}
      >
        <b>{name}</b>
        <span><i style:color={colors.yellow}>ana@web</i> <i style:color={colors.blue}>~</i> $ ls</span>
      </button>
    {/each}
  </div>
</div>

<style>
  .size { display: flex; align-items: center; gap: 10px; }
  .size b { min-width: 52px; text-align: center; }
  .themes { display: grid; grid-template-columns: repeat(auto-fill, minmax(132px, 1fr)); gap: 10px; max-width: 610px; margin-top: 2px; }
  .themes button { display: grid; gap: 4px; padding: 12px; border: 1px solid var(--line); border-radius: 12px; font: 400 13px/1.5 var(--mono); transition: transform 0.2s var(--ease); }
  .themes button:hover { transform: scale(1.02); }
  .themes button[aria-pressed='true'] { outline: 2px solid var(--focus); outline-offset: 1px; }
  .themes b { font: 600 15px 'Hanken Grotesk Variable', sans-serif; }
  .themes span { overflow: hidden; white-space: nowrap; }
  i { font-style: normal; }
  .field { margin-bottom: 18px; }
  .field > span { font-size: 14px; color: var(--dim); }
</style>
