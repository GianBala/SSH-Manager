<script lang="ts">
  import { onMount } from 'svelte';
  import { label } from '../domain/host';
  import { hostsUsing } from '../domain/key';
  import { day } from '../domain/time';
  import type { AppState } from './app-state.svelte';
  import FingerprintArt from './FingerprintArt.svelte';
  import Icon from './Icon.svelte';

  let { app }: { app: AppState } = $props();

  // A pasta ~/.ssh também muda por fora do aplicativo.
  onMount(() => {
    void app.report(() => app.refreshKeys());
    return () => (app.newKey = null);
  });
</script>

<div class="page">
  <div class="page-top">
    <h1>Chaves</h1>
    <button class="btn" id="import-key" onclick={() => app.importKey()}>Importar</button>
    <button class="btn primary" id="new-key" onclick={() => app.generateKey()}><Icon name="plus" size={18} />Gerar chave</button>
  </div>

  {#if app.keys.length}
    <ul>
      {#each app.keys as key (key.name)}
        {const users = $derived(hostsUsing(key.name, app.hosts))}
        <li>
          <div class="art">{#if key.fingerprint}<FingerprintArt fingerprint={key.fingerprint} draw={key.name === app.newKey} />{/if}</div>
          <div>
            <h2>{key.name}</h2>
            <p>{key.kind}, {key.encrypted ? 'com passphrase' : 'sem passphrase'}</p>
            {#if key.created !== null}<p>Criada em {day(key.created)}</p>{/if}
            <p>{users.length ? `Usada em ${users.map((h) => label(h.details)).join(', ')}` : 'Nenhum host usa esta chave'}</p>
          </div>
          <code class="mono">{key.fingerprint ?? 'A parte pública não pôde ser lida'}</code>
          <footer>
            <button class="btn" disabled={!key.publicLine} onclick={() => app.copyKey(key)}>Copiar .pub</button>
            <button class="btn" disabled={!key.publicLine} onclick={() => app.installKey(key)}>Instalar no servidor</button>
            <button class="btn" onclick={() => app.renameKey(key)}>Renomear</button>
            <button class="btn danger" onclick={() => app.deleteKey(key, users)}>Excluir</button>
          </footer>
        </li>
      {/each}
    </ul>
  {:else}
    <div class="empty">
      <p>Uma chave SSH deixa você entrar nos servidores sem digitar a senha. As chaves ficam em ~/.ssh, na mesma pasta do comando ssh.</p>
    </div>
  {/if}
</div>

<style>
  .page { height: 100%; }
  ul { display: grid; grid-template-columns: repeat(auto-fill, minmax(min(310px, 100%), 1fr)); gap: 14px; }
  li { display: grid; grid-template: auto 1fr auto / 112px 1fr; align-items: start; gap: 14px 16px; padding: 16px; border: 1px solid var(--line); border-radius: 16px; background: var(--panel); animation: rise 0.42s var(--ease) backwards; }
  li:nth-child(2) { animation-delay: 0.04s; }
  li:nth-child(3) { animation-delay: 0.08s; }
  li:nth-child(n + 4) { animation-delay: 0.12s; }
  h2 { overflow-wrap: anywhere; font-size: 17px; line-height: 1.3; }
  p { font-size: 14px; color: var(--dim); }
  code, footer { grid-column: 1 / -1; }
  footer { display: flex; flex-wrap: wrap; gap: 6px; }
  footer .btn { min-height: 34px; padding: 4px 11px; font-size: 14px; }
</style>
