<script lang="ts">
  import { untrack } from 'svelte';
  import { tr } from '../../domain/i18n';
  import { type Access, isOpen, isoDay, type KeyLimits, listOf } from '../../domain/this-computer';
  import Dialog from './Dialog.svelte';
  import type { DialogProps } from './dialog-props';

  let { data, busy, error, onsubmit, oncancel }: DialogProps<'keyLimits'> = $props();
  const before = untrack(() => data.limits);
  let access = $state<Access>(before.access);
  let command = $state(before.command);
  let terminal = $state(before.terminal);
  let tunnels = $state(before.tunnels);
  let open = $state(before.open.join('\n'));
  let listen = $state(before.listen.join('\n'));
  let from = $state(before.from.join(', '));
  let until = $state(before.until ?? '');
  let agent = $state(before.agent);
  let x11 = $state(before.x11);
  let userRc = $state(before.userRc);
  let verify = $state(before.verify);
  let understood = $state(false);
  let day = $state<HTMLInputElement>();
  let problem = $state<string | null>(null);

  const hasTunnels = $derived(access === 'full' || access === 'tunnels');
  const limits = $derived<KeyLimits>({
    ...before,
    access,
    command,
    terminal,
    // “Nenhum” só existe no acesso completo: sem túneis, “só túneis” não faria nada.
    tunnels: access === 'tunnels' && tunnels === 'none' ? 'all' : tunnels,
    open: listOf(open),
    listen: listOf(listen),
    from: listOf(from),
    until: until || null,
    agent,
    x11,
    userRc,
    verify,
  });
  const locksOut = $derived(data.lastWayIn && !isOpen(limits));

  function save() {
    // Uma data pela metade chega vazia, e viraria uma chave sem prazo.
    problem = day?.validity.badInput ? tr('Complete o dia, ou apague-o para a chave entrar sem prazo') : null;
    if (!problem) onsubmit(limits);
  }

  function pickAccess(value: Access) {
    access = value;
    if (value === 'tunnels' && tunnels === 'none') tunnels = 'all';
  }
</script>

<Dialog title={tr('Limites de {0}', data.name)} action={tr('Salvar')} {busy} error={problem ?? error} disabled={locksOut && !understood} onsubmit={save} {oncancel}>
  <label class="field">
    {tr('O que ela pode fazer')}
    <select id="limit-access" bind:value={() => access, pickAccess}>
      <option value="full">{tr('Tudo: terminal, comandos e arquivos')}</option>
      <option value="files">{tr('Ler e gravar arquivos')}</option>
      <option value="readOnly">{tr('Só ler arquivos')}</option>
      <option value="tunnels">{tr('Só túneis')}</option>
      <option value="command">{tr('Só um comando')}</option>
    </select>
  </label>
  {#if access === 'files'}
    <p class="hint">{tr('Sem terminal, comandos e túneis. Mas quem grava arquivos pode mudar o authorized_keys e recuperar o acesso completo: use com quem você confia.')}</p>
  {:else if access === 'readOnly'}
    <p class="hint">{tr('Não grava, renomeia nem apaga nada. Ainda lê tudo o que a sua conta lê, inclusive chaves e senhas guardadas em arquivos.')}</p>
  {:else if access === 'tunnels'}
    <p class="hint">{tr('Sem terminal, comandos e arquivos.')}</p>
  {:else if access === 'command'}
    <label class="field">{tr('Comando')}<input id="limit-command" class="mono" bind:value={command} autocomplete="off" spellcheck="false" /></label>
    <label class="check"><input type="checkbox" id="limit-terminal" bind:checked={terminal} />{tr('O comando usa o terminal, como um editor ou um menu')}</label>
    <p class="hint">{tr('Ele é executado no lugar do que o outro aparelho pedir. Se abrir outros programas, a chave também os alcança.')}</p>
  {/if}

  {#if hasTunnels}
    <label class="field">
      {tr('Túneis')}
      <select id="limit-tunnels" bind:value={tunnels}>
        <option value="all">{tr('Todos')}</option>
        {#if access === 'full'}<option value="none">{tr('Nenhum|túnel')}</option>{/if}
        <option value="only">{tr('Só os destinos e portas da lista')}</option>
      </select>
    </label>
    {#if tunnels === 'only'}
      <label class="field">{tr('Destinos que ela alcança por aqui')}<textarea id="limit-open" class="mono" rows="2" bind:value={open} placeholder="localhost:5432" autocomplete="off" spellcheck="false"></textarea></label>
      <label class="field">{tr('Portas que ela abre neste computador')}<textarea id="limit-listen" class="mono" rows="2" bind:value={listen} placeholder="8080" autocomplete="off" spellcheck="false"></textarea></label>
      <p class="hint">{tr('Um por linha. O que ficar vazio é bloqueado.')}</p>
    {/if}
    {#if access === 'full' && tunnels !== 'all'}
      <p class="hint">{tr('Isso evita descuidos. Com um terminal, alguém mal-intencionado consegue contornar.')}</p>
    {/if}
  {/if}

  <label class="field">{tr('De onde entra')}<input id="limit-origin" class="mono" bind:value={from} placeholder={tr('Qualquer lugar')} autocomplete="off" spellcheck="false" /></label>
  <p class="hint">{tr('IPs ou redes, separados por vírgula, como 192.168.0.15 ou 192.168.0.0/24. Se o IP do aparelho mudar, ele deixa de entrar.')}</p>

  <div class="field">
    <label for="limit-until">{tr('Último dia em que entra')}</label>
    <div class="day">
      <input id="limit-until" type="date" bind:this={day} bind:value={until} />
      {#if until}<button type="button" class="btn" onclick={() => (until = '')}>{tr('Sem prazo')}</button>{/if}
    </div>
  </div>
  {#if !until}<p class="hint">{tr('Vazio, ela entra sem prazo.')}</p>
  {:else if until < isoDay(new Date())}<p class="hint">{tr('Esse dia já passou, então ela não entra.')}</p>{/if}

  {#if data.hardware || verify}
    <label class="check"><input type="checkbox" id="limit-verify" bind:checked={verify} />{tr('Exigir o PIN ou a biometria da chave física')}</label>
    <p class="hint">{tr('Só funciona se a chave foi criada com essa exigência. Se não foi, ela deixa de entrar.')}</p>
  {/if}

  {#if access === 'full' && !data.windows}
    <details open={!(agent && x11 && userRc)}>
      <summary>{tr('Avançado')}</summary>
      <label class="check"><input type="checkbox" id="limit-agent" bind:checked={agent} />{tr('Pode usar o agente SSH do outro aparelho')}</label>
      <label class="check"><input type="checkbox" id="limit-x11" bind:checked={x11} />{tr('Pode abrir janelas X11 no outro aparelho')}</label>
      <label class="check"><input type="checkbox" id="limit-rc" bind:checked={userRc} />{tr('Executa o arquivo ~/.ssh/rc ao entrar')}</label>
    </details>
  {/if}

  {#if before.others.length}
    <p class="hint">{tr('Estes limites continuam como estão:')} <code class="mono">{before.others.join(', ')}</code></p>
  {/if}
  {#if data.copies > 1}<p class="hint">{tr('Esta chave aparece {0} vezes na lista. Ao salvar, fica uma só, com estes limites.', data.copies)}</p>{/if}
  {#if locksOut}
    <div class="lock-out" role="alert">
      <p>{tr('Este computador só aceita chaves, e esta é a última com acesso completo. Sem ela, você pode não conseguir entrar de outro aparelho.')}</p>
      <label class="check"><input type="checkbox" id="limit-understood" bind:checked={understood} />{tr('Entendi, quero limitar mesmo assim')}</label>
    </div>
  {/if}
</Dialog>

<style>
  .hint { margin-bottom: 14px; font-size: 14px; }
  .hint code { overflow-wrap: anywhere; }
  .field > label { font-size: 14px; color: var(--dim); }
  .day { display: flex; gap: 8px; }
  .day input { flex: 1; min-width: 0; }
  details { margin-bottom: 14px; }
  summary { width: fit-content; cursor: pointer; color: var(--dim); }
  .lock-out { margin-top: 6px; padding: 12px 14px; border: 1px solid var(--bad); border-radius: 12px; }
</style>
