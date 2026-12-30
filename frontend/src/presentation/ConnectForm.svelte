<script lang="ts">
  import type { Connection } from '../domain/session';

  let { onconnect }: { onconnect: (connection: Connection) => void } = $props();

  let address = $state('');
  let port = $state(22);
  let user = $state('');
  let kind = $state<'password' | 'keyFile'>('password');
  let password = $state('');
  let path = $state('');
  let passphrase = $state('');

  function submit(event: SubmitEvent) {
    event.preventDefault();
    onconnect({
      address,
      port,
      user,
      credential:
        kind === 'password'
          ? { kind, password }
          : { kind, path, passphrase: passphrase === '' ? null : passphrase },
    });
  }
</script>

<form onsubmit={submit}>
  <h1>Conectar</h1>
  <div class="row">
    <label>Endereço<input id="address" bind:value={address} required autocomplete="off" spellcheck="false" /></label>
    <label class="port">Porta<input id="port" type="number" min="1" max="65535" bind:value={port} required /></label>
  </div>
  <label>Usuário<input id="user" bind:value={user} required autocomplete="off" spellcheck="false" /></label>
  <label>
    Entrar com
    <select id="kind" bind:value={kind}>
      <option value="password">Senha</option>
      <option value="keyFile">Chave privada</option>
    </select>
  </label>
  {#if kind === 'password'}
    <label>Senha<input id="password" type="password" bind:value={password} autocomplete="off" /></label>
  {:else}
    <label>Caminho da chave<input id="path" bind:value={path} required autocomplete="off" spellcheck="false" /></label>
    <label>Passphrase, se houver<input id="passphrase" type="password" bind:value={passphrase} autocomplete="off" /></label>
  {/if}
  <button class="btn primary">Conectar</button>
</form>

<style>
  form { display: grid; gap: 14px; width: min(400px, 100% - 32px); margin: 0 auto; padding-top: 12vh; }
  h1 { font-size: 28px; line-height: 1.1; letter-spacing: -0.02em; }
  .row { display: flex; gap: 10px; }
  .row label { flex: 1; }
  .row .port { flex: 0 0 96px; }
  label { display: grid; gap: 4px; font-size: 14px; color: var(--dim); }
  input, select { width: 100%; min-height: 40px; padding: 8px 12px; border: 1px solid var(--line); border-radius: 10px; background: var(--panel); color: var(--ink); }
  option { background: var(--panel); }
</style>
