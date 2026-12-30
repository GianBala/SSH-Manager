<script lang="ts">
  import { tr } from '../domain/i18n';
  import { group, type Host, label, login, recent, search } from '../domain/host';
  import { since } from '../domain/time';
  import type { AppState } from './app-state.svelte';
  import HostEditor from './HostEditor.svelte';
  import Icon from './Icon.svelte';
  import OsIcon from './OsIcon.svelte';

  let { app }: { app: AppState } = $props();
  let query = $state('');
  /** O editor recebe uma cópia: ele é o dono dos campos enquanto está aberto. */
  let editing = $state.raw<{ key: number; host: Host | null } | null>(null);
  /** Id do host em edição, que para um host novo só existe depois da primeira gravação. */
  let editingId = $state<string | null>(null);
  let editorKey = 0;

  const groups = $derived(group(search(app.hosts, query)));
  const recents = $derived(query.trim() ? [] : recent(app.hosts, 3));

  $effect(() => {
    if (!app.creatingHost) return;
    app.creatingHost = false;
    edit(null);
  });

  function edit(host: Host | null) {
    editing = { key: ++editorKey, host };
    editingId = host?.id ?? null;
  }

  function close() {
    editing = null;
    editingId = null;
  }

  function connect(event: MouseEvent, host: Host) {
    const from = (event.currentTarget as HTMLElement).closest('.card, .row');
    app.openSession(host, from?.getBoundingClientRect() ?? null);
  }
</script>

<div class="view">
  <div class="page">
    <div class="page-top">
      <h1>{tr('Hosts')}</h1>
      {#if app.hosts.length}
        <label class="find">
          <Icon name="find" />
          <input id="search" type="search" placeholder={tr('Buscar')} aria-label={tr('Buscar host')} bind:value={query} spellcheck="false" />
        </label>
      {/if}
      <button class="btn" id="import-hosts" onclick={() => app.importHosts()}>{tr('Importar ~/.ssh')}</button>
      <button class="btn primary" id="new-host" onclick={() => edit(null)}><Icon name="plus" size={18} />{tr('Novo host')}</button>
    </div>

    {#if recents.length}
      <section>
        <h2>{tr('Recentes')}</h2>
        <div class="cards">
          {#each recents as host (host.id)}
            <button class="card" onclick={(event) => connect(event, host)}>
              <OsIcon os={host.os} />
              <span>
                <b>{label(host.details)}</b>
                <small>{login(host.details)}</small>
                <small>{since(host.lastConnected!)}</small>
              </span>
            </button>
          {/each}
        </div>
      </section>
    {/if}

    {#each groups as { name, hosts } (name)}
      <section>
        {#if name || groups.length > 1 || recents.length}<h2>{name || tr('Sem grupo')}</h2>{/if}
        <ul>
          {#each hosts as host (host.id)}
            <li class={['row', { selected: host.id === editingId }]}>
              <OsIcon os={host.os} small />
              <button
                class="about"
                title={tr('Editar')}
                onclick={() => (host.id === editingId ? close() : edit(host))}
                ondblclick={(event) => connect(event, host)}
              >
                <b>{label(host.details)}</b>
                <small>{login(host.details)}</small>
              </button>
              <button class="btn connect" onclick={(event) => connect(event, host)}>{tr('Conectar')}</button>
            </li>
          {/each}
        </ul>
      </section>
    {:else}
      <div class="empty">
        {#if app.hosts.length}
          <p>{tr('Nenhum host encontrado para “{0}”.', query.trim())}</p>
        {:else}
          <p>{tr('Cadastre um servidor para conectar com um clique, ou traga os que já estão no arquivo config do SSH.')}</p>
        {/if}
      </div>
    {/each}
  </div>

  {#if editing}
    {#key editing.key}
      <HostEditor {app} host={editing.host} oncreated={(id) => (editingId = id)} onclose={close} />
    {/key}
  {/if}
</div>

<style>
  .view { display: flex; height: 100%; }
  h2 { margin: 24px 0 8px; font-size: 15px; font-weight: 600; color: var(--dim); }
  section { animation: rise 0.42s var(--ease) backwards; }
  section:nth-of-type(1) h2 { margin-top: 0; }
  section:nth-of-type(2) { animation-delay: 0.04s; }
  section:nth-of-type(3) { animation-delay: 0.08s; }
  section:nth-of-type(n + 4) { animation-delay: 0.12s; }
  .find { position: relative; flex: 1 1 120px; max-width: 280px; color: var(--dim); }
  .find :global(svg) { position: absolute; top: 10px; left: 12px; }
  .find input { padding-left: 40px; background: var(--panel); color: var(--ink); }
  .cards { display: grid; grid-template-columns: repeat(auto-fill, minmax(200px, 1fr)); gap: 12px; }
  .card { display: grid; gap: 14px; padding: 16px; border: 1px solid var(--line); border-radius: 14px; background: var(--panel); transition: transform 0.25s var(--ease), border-color 0.2s; }
  .card:hover { transform: translateY(-3px); border-color: var(--focus); }
  .card b { font-size: 17px; }
  b, small { display: block; overflow: hidden; text-overflow: ellipsis; white-space: nowrap; }
  b { font-weight: 600; }
  small { font-size: 14px; color: var(--dim); }
  ul { overflow: hidden; border: 1px solid var(--line); border-radius: 14px; background: var(--panel); }
  .row { display: flex; align-items: center; gap: 14px; padding: 10px 14px; transition: background-color 0.15s; }
  .row + .row { border-top: 1px solid var(--line); }
  .row:hover, .selected { background: var(--raised); }
  .about { flex: 1; }
  .connect { background: var(--accent); color: var(--on-accent); opacity: 0; transform: translateX(6px); transition: 0.2s var(--ease); }
  .row:hover .connect, .row:focus-within .connect, .selected .connect { opacity: 1; transform: none; }
</style>
