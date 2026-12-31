<script lang="ts">
  import { untrack } from 'svelte';
  import { tr, trIfKnown } from '../domain/i18n';
  import { groupNames, standard } from '../domain/programs';
  import type { AppTheme, LanguageChoice } from '../domain/settings';
  import type { AppState } from './app-state.svelte';
  import Icon from './Icon.svelte';
  import LookOptions from './LookOptions.svelte';

  let { app }: { app: AppState } = $props();
  const version = untrack(() => app.gateways.system.version());
  const exceptions = $derived(Object.entries(app.settings.programs.extensions).sort(([a], [b]) => a.localeCompare(b)));
  /** Cada idioma no próprio nome, para quem não entende o atual. */
  const languages: { choice: LanguageChoice; name: string }[] = $derived([
    { choice: 'auto', name: tr('Automático') },
    { choice: 'pt', name: 'Português' },
    { choice: 'en', name: 'English' },
  ]);
  const choices: { theme: AppTheme; name: string }[] = $derived([
    { theme: 'auto', name: tr('Automático') },
    { theme: 'light', name: tr('Claro') },
    { theme: 'dark', name: tr('Escuro') },
  ]);
</script>

<div class="page">
  <div class="page-top"><h1>{tr('Ajustes')}</h1></div>

  <section>
    <h2>{tr('Aplicativo')}</h2>
    <div class="box row">
      <div>
        <b>{tr('Tema')}</b>
        <p>{tr('No automático, acompanha o sistema')}</p>
      </div>
      <div class="segments" role="group" aria-label={tr('Tema do aplicativo')}>
        {#each choices as { theme, name }}
          <button aria-pressed={app.settings.appTheme === theme} onclick={() => app.changeSettings({ appTheme: theme })}>{name}</button>
        {/each}
      </div>
    </div>
    <div class="box row">
      <div>
        <b>{tr('Idioma')}</b>
        <p>{tr('No automático, acompanha o sistema')}</p>
      </div>
      <div class="segments" role="group" aria-label={tr('Idioma do aplicativo')}>
        {#each languages as { choice, name }}
          <button aria-pressed={app.settings.language === choice} onclick={() => app.changeSettings({ language: choice })}>{name}</button>
        {/each}
      </div>
    </div>
  </section>

  <section>
    <h2>{tr('Abrir arquivos com')}</h2>
    <ul class="box programs">
      {#each app.fileGroups as group (group.id)}
        {const name = $derived(tr(groupNames[group.id].name))}
        {const program = $derived(app.settings.programs.groups[group.id] ?? standard(group.opensByDefault))}
        <li>
          <div>
            <b>{name}</b>
            <p>{tr(groupNames[group.id].detail)}</p>
          </div>
          <span title={program.path}>{trIfKnown(program.name)}</span>
          <button class="btn" aria-label={tr('Trocar o programa de {0}', name)} onclick={() => void app.chooseForGroup(group)}>{tr('Trocar')}</button>
        </li>
      {/each}
      {#each exceptions as [extension, program] (extension)}
        <li>
          <div><b>.{extension}</b><p>{tr('Exceção')}</p></div>
          <span title={program.path}>{trIfKnown(program.name)}</span>
          <button class="btn" aria-label={tr('Trocar o programa de .{0}', extension)} onclick={() => void app.chooseForExtension(extension)}>{tr('Trocar')}</button>
          <button class="icon-btn" aria-label={tr('Remover a exceção de .{0}', extension)} title={tr('Remover a exceção')} onclick={() => app.forgetExtension(extension)}><Icon name="close" size={18} /></button>
        </li>
      {/each}
      <li><p>{tr('Uma extensão pode ter um programa só dela, que vale mais que o do grupo')}</p><button class="btn" id="add-exception" onclick={() => void app.chooseForExtension()}>{tr('Adicionar exceção')}</button></li>
    </ul>
  </section>

  <section>
    <h2>{tr('Segurança')}</h2>
    <div class="box row">
      <div>
        <b>{tr('Backup criptografado')}</b>
        <p>{tr('Hosts, chaves, snippets e túneis em um arquivo protegido por senha')}</p>
      </div>
      <div class="buttons">
        <button class="btn" id="restore-backup" onclick={() => void app.restoreBackup()}>{tr('Restaurar')}</button>
        <button class="btn" id="export-backup" onclick={() => void app.exportBackup()}>{tr('Exportar')}</button>
      </div>
    </div>
  </section>

  <section>
    <h2>{tr('Terminal')}</h2>
    <div class="box"><LookOptions {app} /></div>
  </section>

  <section>
    <h2>{tr('Diagnóstico')}</h2>
    <div class="box row">
      <div>
        <b>{tr('Registro do que aconteceu')}</b>
        <p>{tr('Conexões, túneis, transferências e erros. Não guarda senhas, comandos, endereços nem nomes de arquivos')}</p>
      </div>
      <button class="btn" id="open-logs" onclick={() => void app.report(() => app.gateways.system.openLogs())}>{tr('Abrir pasta')}</button>
    </div>
  </section>

  <section>
    <h2>{tr('Sobre')}</h2>
    <div class="box row" id="about">
      <div>
        <b>SSH Manager</b>
        <p class="version">{#await version then number}{tr('Versão {0}', number)}{:catch}{tr('Versão não informada')}{/await}</p>
      </div>
      <button class="btn" id="open-licenses" onclick={() => void app.ask('licenses', app.gateways.system.licenses())}>{tr('Licenças')}</button>
    </div>
  </section>
</div>

<style>
  .page { height: 100%; }
  section { max-width: 760px; margin-bottom: 24px; animation: rise 0.42s var(--ease) backwards; }
  section:nth-of-type(2) { animation-delay: 0.04s; }
  section:nth-of-type(n + 3) { animation-delay: 0.08s; }
  h2 { margin-bottom: 8px; font-size: 15px; font-weight: 600; color: var(--dim); }
  .box + .box { margin-top: 10px; }
  .box { padding: 16px; border: 1px solid var(--line); border-radius: 14px; background: var(--panel); }
  .row { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px 20px; }
  .buttons { display: flex; flex-wrap: wrap; gap: 8px; }
  .programs { padding: 4px 16px; }
  li { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 14px; padding: 12px 0; }
  li + li { border-top: 1px solid var(--line); }
  li > :first-child { flex: 1 1 220px; }
  li > span { overflow: hidden; max-width: 240px; font-size: 14px; text-overflow: ellipsis; white-space: nowrap; }
  p { font-size: 14px; color: var(--dim); }
  .version { user-select: text; }
</style>
