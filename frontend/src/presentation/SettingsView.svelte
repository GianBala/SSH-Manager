<script lang="ts">
  import { groupNames, standard } from '../domain/programs';
  import type { AppTheme } from '../domain/settings';
  import type { AppState } from './app-state.svelte';
  import Icon from './Icon.svelte';
  import LookOptions from './LookOptions.svelte';

  let { app }: { app: AppState } = $props();
  const exceptions = $derived(Object.entries(app.settings.programs.extensions).sort(([a], [b]) => a.localeCompare(b)));
  const choices: { theme: AppTheme; name: string }[] = [
    { theme: 'auto', name: 'Automático' },
    { theme: 'light', name: 'Claro' },
    { theme: 'dark', name: 'Escuro' },
  ];
</script>

<div class="page">
  <div class="page-top"><h1>Ajustes</h1></div>

  <section>
    <h2>Aplicativo</h2>
    <div class="box row">
      <div>
        <b>Tema</b>
        <p>No automático, acompanha o sistema</p>
      </div>
      <div class="segments" role="group" aria-label="Tema do aplicativo">
        {#each choices as { theme, name }}
          <button aria-pressed={app.settings.appTheme === theme} onclick={() => app.changeSettings({ appTheme: theme })}>{name}</button>
        {/each}
      </div>
    </div>
  </section>

  <section>
    <h2>Abrir arquivos com</h2>
    <ul class="box programs">
      {#each app.fileGroups as group (group.id)}
        {const { name, detail } = $derived(groupNames[group.id])}
        {const program = $derived(app.settings.programs.groups[group.id] ?? standard(group.opensByDefault))}
        <li>
          <div>
            <b>{name}</b>
            <p>{detail}</p>
          </div>
          <span title={program.path}>{program.name}</span>
          <button class="btn" aria-label="Trocar o programa de {name}" onclick={() => void app.chooseForGroup(group)}>Trocar</button>
        </li>
      {/each}
      {#each exceptions as [extension, program] (extension)}
        <li>
          <div><b>.{extension}</b><p>Exceção</p></div>
          <span title={program.path}>{program.name}</span>
          <button class="btn" aria-label="Trocar o programa de .{extension}" onclick={() => void app.chooseForExtension(extension)}>Trocar</button>
          <button class="icon-btn" aria-label="Remover a exceção de .{extension}" title="Remover a exceção" onclick={() => app.forgetExtension(extension)}><Icon name="close" size={18} /></button>
        </li>
      {/each}
      <li><p>Uma extensão pode ter um programa só dela, que vale mais que o do grupo</p><button class="btn" id="add-exception" onclick={() => void app.chooseForExtension()}>Adicionar exceção</button></li>
    </ul>
  </section>

  <section>
    <h2>Segurança</h2>
    <div class="box row">
      <div>
        <b>Backup criptografado</b>
        <p>Hosts, chaves, snippets e túneis em um arquivo protegido por senha</p>
      </div>
      <div class="buttons">
        <button class="btn" id="restore-backup" onclick={() => void app.restoreBackup()}>Restaurar</button>
        <button class="btn" id="export-backup" onclick={() => void app.exportBackup()}>Exportar</button>
      </div>
    </div>
  </section>

  <section>
    <h2>Terminal</h2>
    <div class="box"><LookOptions {app} /></div>
  </section>

  <section>
    <h2>Diagnóstico</h2>
    <div class="box row">
      <div>
        <b>Registro do que aconteceu</b>
        <p>Conexões, túneis, transferências e erros. Não guarda senhas, comandos, endereços nem nomes de arquivos</p>
      </div>
      <button class="btn" id="open-logs" onclick={() => void app.report(() => app.gateways.system.openLogs())}>Abrir pasta</button>
    </div>
  </section>
</div>

<style>
  .page { height: 100%; }
  section { max-width: 760px; margin-bottom: 24px; animation: rise 0.42s var(--ease) backwards; }
  section:nth-of-type(2) { animation-delay: 0.04s; }
  section:nth-of-type(n + 3) { animation-delay: 0.08s; }
  h2 { margin-bottom: 8px; font-size: 15px; font-weight: 600; color: var(--dim); }
  .box { padding: 16px; border: 1px solid var(--line); border-radius: 14px; background: var(--panel); }
  .row { display: flex; flex-wrap: wrap; align-items: center; justify-content: space-between; gap: 12px 20px; }
  .buttons { display: flex; flex-wrap: wrap; gap: 8px; }
  .programs { padding: 4px 16px; }
  li { display: flex; flex-wrap: wrap; align-items: center; gap: 6px 14px; padding: 12px 0; }
  li + li { border-top: 1px solid var(--line); }
  li > :first-child { flex: 1 1 220px; }
  li > span { overflow: hidden; max-width: 240px; font-size: 14px; text-overflow: ellipsis; white-space: nowrap; }
  p { font-size: 14px; color: var(--dim); }
</style>
