<script lang="ts">
  import { onDestroy, untrack } from 'svelte';
  import { createAutosave, type SaveStatus } from '../application/autosave';
  import { describe } from '../domain/failure';
  import { type Host, type HostDetails, label, sameDetails } from '../domain/host';
  import type { AppState } from './app-state.svelte';
  import Icon from './Icon.svelte';
  import OsIcon from './OsIcon.svelte';

  let {
    app,
    host,
    oncreated,
    onclose,
  }: {
    app: AppState;
    /** `null` para um host novo, gravado assim que tiver um endereço. */
    host: Host | null;
    oncreated: (id: string) => void;
    onclose: () => void;
  } = $props();

  const gateway = untrack(() => app.gateways.hosts);
  const initial = untrack(() => host);
  const PASSWORD = 'password';

  let id = $state(initial?.id ?? null);
  // Campos soltos, porque nem todo texto digitado é um cadastro válido.
  let name = $state(initial?.details.name ?? '');
  let address = $state(initial?.details.address ?? '');
  let user = $state(initial?.details.user ?? '');
  let groupName = $state(initial?.details.group ?? '');
  let port = $state<number | null>(initial?.details.port ?? 22);
  let snippet = $state(initial?.details.snippet ?? '');
  let auth = $state(untrack(() => authValue(initial?.details)));

  let status = $state.raw<SaveStatus>({ state: 'idle' });
  let canUndo = $state(false);
  /** `null` enquanto não se sabe, ou com o cofre bloqueado. */
  let hasPassword = $state<boolean | null>(null);
  let password = $state('');

  const validPort = $derived(port !== null && Number.isInteger(port) && port >= 1 && port <= 65535);
  const groups = $derived([...new Set(app.hosts.map((h) => h.details.group).filter(Boolean))]);
  const missingKey = $derived(auth !== PASSWORD && !app.keys.some((k) => `key:${k.name}` === auth));

  function authValue(details: HostDetails | undefined): string {
    if (details) return details.auth.kind === 'key' ? `key:${details.auth.name}` : PASSWORD;
    return app.keys[0] ? `key:${app.keys[0].name}` : PASSWORD;
  }

  const autosave = createAutosave<HostDetails>(
    initial?.details ?? null,
    async (details) => {
      if (id === null) {
        id = (await gateway.create(details)).id;
        oncreated(id);
      } else {
        await gateway.update(id, details);
      }
      await app.refreshHosts();
    },
    (next) => {
      status = next;
      canUndo = autosave.canUndo();
    },
    sameDetails,
  );

  function changed() {
    if (!validPort || (id === null && !address.trim())) return;
    autosave.change({
      name,
      address,
      user,
      group: groupName,
      port: port!,
      snippet: snippet || null,
      auth: auth === PASSWORD ? { kind: 'password' } : { kind: 'key', name: auth.slice('key:'.length) },
    });
  }

  /** O campo foi concluído. As listas só atualizam o valor neste evento, não no `input`. */
  function committed() {
    changed();
    void autosave.flush();
  }

  async function undo() {
    const previous = await autosave.undo();
    canUndo = autosave.canUndo();
    if (!previous) return;
    ({ name, address, user, port, group: groupName } = previous);
    snippet = previous.snippet ?? '';
    auth = authValue(previous);
  }

  let savingPassword = Promise.resolve();

  /** Guarda o que foi digitado e limpa o campo na hora, para um segundo evento não repetir. */
  function saveTyped() {
    if (!password) return;
    const typed = password;
    password = '';
    savePassword(typed);
  }

  function savePassword(value: string | null) {
    if (id === null) return;
    const hostId = id;
    savingPassword = savingPassword.then(async () => {
      if (await app.report(() => gateway.setPassword(hostId, value))) {
        app.notify(value === null ? 'Senha apagada do cofre' : 'Senha guardada no cofre');
      }
      hasPassword = await gateway.hasPassword(hostId).catch(() => null);
    });
  }

  $effect(() => {
    if (id !== null && auth === PASSWORD) {
      gateway.hasPassword(id).then((saved) => (hasPassword = saved), () => {});
    }
  });

  let removed = false;
  onDestroy(() => {
    if (!removed) void autosave.flush();
  });

  async function connect(event: MouseEvent) {
    const from = (event.currentTarget as HTMLElement).closest('aside')!.getBoundingClientRect();
    saveTyped();
    await Promise.all([savingPassword, autosave.flush()]);
    const saved = app.hosts.find((h) => h.id === id);
    if (saved && status.state !== 'failed') app.openSession(saved, from);
  }

  async function remove() {
    // Uma edição pendente gravada depois da exclusão falharia.
    await autosave.flush();
    removed = true;
    const saved = app.hosts.find((h) => h.id === id);
    onclose();
    if (saved) await app.removeHost(saved);
  }

  /** Um host novo já começa pelo endereço. */
  function focusNew(element: HTMLInputElement) {
    if (initial === null) element.focus();
  }
</script>

<aside aria-label="Editar host">
  <header>
    <OsIcon os={app.hosts.find((h) => h.id === id)?.os ?? null} small />
    <b>{id === null && !name && !address ? 'Novo host' : label({ name, address } as HostDetails)}</b>
    <button class="icon-btn" aria-label="Fechar painel" onclick={onclose}><Icon name="close" /></button>
  </header>

  <div oninput={changed} onchange={committed}>
    <label class="field">Endereço<input id="host-address" bind:value={address} {@attach focusNew} autocomplete="off" spellcheck="false" /></label>
    <label class="field">Usuário<input id="host-user" bind:value={user} autocomplete="off" spellcheck="false" /></label>
    <label class="field">
      Entrar com
      <select id="host-auth" bind:value={auth}>
        <option value={PASSWORD}>Senha</option>
        {#each app.keys as key (key.name)}<option value="key:{key.name}">Chave {key.name}</option>{/each}
        {#if missingKey}<option value={auth}>{auth.slice(4)} (não está em ~/.ssh)</option>{/if}
      </select>
    </label>
  </div>

  {#if auth === PASSWORD}
    <form
      class="password"
      onsubmit={(event) => {
        event.preventDefault();
        saveTyped();
      }}
    >
      <label class="field">
        Senha
        <input
          id="host-password"
          type="password"
          bind:value={password}
          onchange={saveTyped}
          disabled={id === null}
          placeholder={hasPassword ? 'Guardada no cofre' : 'Será pedida ao conectar'}
          autocomplete="off"
        />
      </label>
      {#if hasPassword}<button type="button" class="link" onclick={() => savePassword(null)}>Apagar do cofre</button>{/if}
    </form>
  {/if}

  <div oninput={changed} onchange={committed}>
    <label class="field">Nome<input id="host-name" bind:value={name} placeholder={address} autocomplete="off" /></label>
    <details>
      <summary>Opções avançadas</summary>
      <label class="field">
        Grupo
        <input id="host-group" bind:value={groupName} list="groups" autocomplete="off" />
      </label>
      <datalist id="groups">{#each groups as option}<option value={option}></option>{/each}</datalist>
      <label class="field">Porta<input id="host-port" type="number" min="1" max="65535" bind:value={port} /></label>
      {#if !validPort}<p class="hint">A porta vai de 1 a 65535.</p>{/if}
      <label class="field">
        Snippet ao conectar
        <select id="host-snippet" bind:value={snippet}>
          <option value="">Nenhum</option>
          {#each app.snippets.list as option (option.id)}<option value={option.id}>{option.name}</option>{/each}
          {#if snippet && !app.snippets.list.some((s) => s.id === snippet)}<option value={snippet}>Snippet excluído</option>{/if}
        </select>
      </label>
    </details>
  </div>

  <p class={['status', { failed: status.state === 'failed' }]} aria-live="polite">
    {#if status.state === 'failed'}
      Não foi salvo. {describe(status.failure)}
    {:else if id === null}
      Será salvo assim que tiver um endereço
    {:else if status.state === 'saving'}
      Salvando…
    {:else}
      <Icon name="check" size={16} />{status.state === 'saved' ? 'Salvo' : 'Alterações são salvas automaticamente'}
    {/if}
    {#if canUndo}<button class="link" id="undo-edit" onclick={undo}>Desfazer</button>{/if}
  </p>

  <div class="actions">
    <button class="btn primary" id="connect" disabled={!address.trim()} onclick={connect}>Conectar</button>
    {#if id !== null}<button class="btn danger" id="delete-host" onclick={remove}>Excluir</button>{/if}
  </div>
</aside>

<style>
  aside { flex: none; width: 340px; padding: 20px; overflow: auto; background: var(--panel); border-left: 1px solid var(--line); animation: slide 0.34s var(--ease); }
  header { display: flex; align-items: center; gap: 12px; margin-bottom: 16px; }
  header b { flex: 1; overflow: hidden; font-size: 18px; text-overflow: ellipsis; white-space: nowrap; }
  summary { padding: 10px 0; font-weight: 600; cursor: pointer; }
  .password { margin-bottom: 12px; }
  .password .field { margin-bottom: 4px; }
  .link { font-size: 14px; font-weight: 600; text-decoration: underline; text-underline-offset: 3px; }
  .status { display: flex; flex-wrap: wrap; align-items: center; gap: 6px; min-height: 24px; font-size: 14px; color: var(--live); }
  .status .link { margin-left: auto; color: var(--ink); }
  .failed { color: var(--bad); }
  .actions { display: flex; gap: 8px; margin-top: 14px; }
  @media (max-width: 1000px) {
    aside { position: absolute; inset: 0 0 0 auto; z-index: 4; box-shadow: -20px 0 50px #0005; }
  }
</style>
